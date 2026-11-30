//! Envelope budgeting. The player's stockpile is split into four banks —
//! economy (civilians, gather buildings, market), tech (research, eras, academy,
//! Capitol, tech buildings), growth (cities, wonders) and army (units,
//! military buildings, defences, line upgrades) — that each receive a share of
//! new income every think. Purchases draw from their category's bank (plus the
//! unclaimed pool), so no category can starve the others and big goals (an era,
//! a city) are saved for inside their own bank (`Ctx::hold`) without freezing
//! everything else.
//!
//! Banks are claims on the real stockpile: every think they are reconciled
//! (scaled down if spending elsewhere or rejected commands left them claiming
//! more than exists), the unclaimed rest is distributed by the current shares,
//! and a bank only fills up to its goal — the cost of the next item that
//! category could not afford (`Ctx::want`). Everything else stays in the
//! unclaimed pool that every category may draw from, so nothing is hoarded by
//! a category that has nothing to buy.

use super::view::Ctx;
use super::AiBrain;
use crate::res::{Res, Resource};
use crate::setup::Personality;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cat {
    Eco = 0,
    Tech = 1,
    Grow = 2,
    Mil = 3,
}

pub const CATS: usize = 4;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Banks {
    pub b: [Res; CATS],
    /// What each category was saving for at the end of the last think (its bank's cap).
    pub goal: [Res; CATS],
}

/// Seconds during which the Rusher favours its army over research.
const RUSH_WINDOW: f32 = 900.0;

/// Is growth (a city or a wonder) being saved for?
pub fn want_city(ctx: &Ctx) -> bool {
    let p = ctx.p;
    let owned = ctx.v.cities.len() + ctx.v.city_sites.len();
    (owned as u32) < p.mods.city_limit && ctx.v.city_sites.is_empty() && ctx.now > ctx.prm.expand_time - 60.0 && ctx.v.workers.len() >= 8
}

/// The Capitol (government seat) is unlocked but not built yet.
pub fn want_capitol(ctx: &Ctx) -> bool {
    ctx.ids.capitol.is_some_and(|c| ctx.v.count(Some(c)) == 0 && ctx.era() >= ctx.defs.building(c).era && ctx.p.mods.gov_tier >= 1)
}

fn shares(ctx: &Ctx, below_floor: bool, army_full: bool) -> [f32; CATS] {
    let pers = ctx.prm.personality;
    let target = ctx.tg.total_workers.max(1) as f32;
    let fill = ctx.v.workers.len() as f32 / target;
    let mut eco: f32 = if ctx.now < 60.0 {
        0.7
    } else if fill < 0.5 {
        0.55
    } else if fill < 0.85 {
        0.4
    } else {
        0.2
    };
    // the Rusher's early-aggression window ends after a quarter hour: then it techs up
    let rush = pers == Personality::Rusher && ctx.now < RUSH_WINDOW;
    let mut tech: f32 = match pers {
        Personality::Builder => 0.36,
        Personality::Rusher if rush => 0.24,
        Personality::Rusher => 0.31,
        _ => 0.30,
    };
    let mut grow: f32 = 0.0;
    if want_city(ctx) {
        let first = ctx.v.cities.len() < 2;
        grow += match (pers == Personality::Expansionist, first) {
            (true, true) => 0.45,
            (false, true) => 0.35,
            (true, false) => 0.32,
            (false, false) => 0.22,
        };
    }
    if ctx.prm.wonders && ctx.era() >= 1 {
        grow += if want_city(ctx) { 0.08 } else { 0.22 };
    }
    if want_capitol(ctx) {
        grow += 0.12;
    }
    let mut mil: f32 = match pers {
        Personality::Rusher if rush => 0.30,
        Personality::Rusher => 0.24,
        Personality::Builder => 0.18,
        _ => 0.22,
    };
    mil *= ctx.prm.army_mult;
    if army_full && !ctx.threatened {
        mil *= 0.5;
    }
    if ctx.now < 120.0 && pers != Personality::Rusher {
        mil *= 0.3;
    }
    if below_floor {
        mil = mil.max(0.42);
    }
    if ctx.threatened {
        mil = 0.65;
        eco *= 0.5;
        tech *= 0.5;
        grow *= 0.5;
    }
    let s = eco + tech + grow + mil;
    [eco / s, tech / s, grow / s, mil / s]
}

/// Reconcile the banks with the stockpile and hand out new income.
pub fn refill(ctx: &mut Ctx, brain: &mut AiBrain, below_floor: bool, army_full: bool) {
    let res = ctx.p.res;
    let sh = shares(ctx, below_floor, army_full);
    // a bank only fills up to its next purchase; the rest stays in the shared pool
    let cap = brain.banks.goal;
    let mut banks = brain.banks.b;
    let mut free = Res::ZERO;
    for r in Resource::ALL {
        let sum: f32 = banks.iter().map(|b| b[r].max(0.0)).sum();
        if sum > res[r] && sum > 0.0 {
            let k = (res[r] / sum).max(0.0);
            for b in banks.iter_mut() {
                b[r] = b[r].max(0.0) * k;
            }
        }
        let mut pool = res[r] - banks.iter().map(|b| b[r]).sum::<f32>();
        for (c, b) in banks.iter_mut().enumerate() {
            if b[r] > cap[c][r] {
                pool += b[r] - cap[c][r];
                b[r] = cap[c][r];
            }
        }
        for _ in 0..2 {
            let open: f32 = (0..CATS).filter(|&c| banks[c][r] < cap[c][r] - 1e-3).map(|c| sh[c]).sum();
            if open <= 0.0 || pool <= 1e-3 {
                break;
            }
            let give = pool;
            for c in 0..CATS {
                if banks[c][r] >= cap[c][r] - 1e-3 {
                    continue;
                }
                let g = (give * sh[c] / open).min(cap[c][r] - banks[c][r]);
                banks[c][r] += g;
                pool -= g;
            }
        }
        free[r] = pool.max(0.0);
    }
    ctx.bank = banks;
    ctx.free = free;
    // survival reserve: without a lumber camp, timber only returns through the
    // economy, so the other categories may not spend the last of it
    if ctx.v.count(ctx.ids.camp) == 0 && ctx.v.workers.len() > 0 {
        for c in [Cat::Tech, Cat::Grow, Cat::Mil] {
            ctx.hold[c as usize].timber = ctx.hold[c as usize].timber.max(SURVIVAL_TIMBER);
        }
    }
}

/// Timber kept for a lumber camp (and a farm) while the player has no camp.
const SURVIVAL_TIMBER: f32 = 100.0;

/// Write the banks (and this think's goals) back after the think.
pub fn store(ctx: &Ctx, brain: &mut AiBrain) {
    brain.banks.b = ctx.bank;
    for c in 0..CATS {
        // a goal not renewed this think (module skipped, brief lapse) fades out
        // instead of flushing minutes of savings at once
        brain.banks.goal[c] = if ctx.goal[c].is_zero() {
            let g = brain.banks.goal[c] * GOAL_DECAY;
            if g.total() < 5.0 {
                Res::ZERO
            } else {
                g
            }
        } else {
            ctx.goal[c]
        };
    }
}

/// Per-think decay of a goal that was not renewed.
const GOAL_DECAY: f32 = 0.93;

impl<'a> Ctx<'a> {
    /// Spendable in a category: its bank plus the unclaimed pool, minus what it holds for a goal.
    pub fn funds(&self, cat: Cat) -> Res {
        self.bank[cat as usize] + self.free - self.hold[cat as usize]
    }

    pub fn can_buy(&self, cat: Cat, cost: &Res) -> bool {
        super::view::affords(&self.funds(cat), cost)
    }

    /// Register what a category is saving for (the first, i.e. most important, wins).
    pub fn want(&mut self, cat: Cat, cost: Res) {
        let g = &mut self.goal[cat as usize];
        if g.is_zero() {
            *g = cost.max0();
        }
    }

    /// Like `can_buy`, ignoring the category's own hold.
    pub fn can_buy_held(&self, cat: Cat, cost: &Res) -> bool {
        super::view::affords(&(self.bank[cat as usize] + self.free), cost)
    }

    /// Everything but the growth bank (emergencies).
    pub fn can_buy_any(&self, cost: &Res) -> bool {
        super::view::affords(&(self.avail - self.bank[Cat::Grow as usize]), cost)
    }

    /// Pay from a category: its bank first, then the pool, then the banks in `also`.
    fn pay(&mut self, cat: Cat, cost: Res, also: &[Cat]) {
        let c = cat as usize;
        for r in Resource::ALL {
            let mut need = cost[r].max(0.0);
            let take = need.min(self.bank[c][r].max(0.0));
            self.bank[c][r] -= take;
            need -= take;
            let take = need.min(self.free[r]);
            self.free[r] -= take;
            need -= take;
            for &o in also {
                if need <= 0.0 {
                    break;
                }
                let take = need.min(self.bank[o as usize][r].max(0.0));
                self.bank[o as usize][r] -= take;
                need -= take;
            }
        }
        self.avail -= cost;
    }

    /// Pay from a category's bank and the shared pool.
    pub fn buy(&mut self, cat: Cat, cost: Res) {
        self.pay(cat, cost, &[]);
    }

    /// Emergency purchase: may also take from the other banks (never the
    /// growth bank, whose city savings take minutes to build up).
    pub fn buy_any(&mut self, cat: Cat, cost: Res) {
        self.pay(cat, cost, &[Cat::Mil, Cat::Eco, Cat::Tech]);
    }

    /// Army funds under attack: its own bank and the pool (the army's share is raised meanwhile).
    pub fn war_funds(&self) -> Res {
        let mut f = self.bank[Cat::Mil as usize] + self.free;
        f.timber -= self.hold[Cat::Mil as usize].timber.min(SURVIVAL_TIMBER);
        f
    }

    pub fn buy_war(&mut self, cost: Res) {
        self.pay(Cat::Mil, cost, &[]);
    }
}
