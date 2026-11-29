//! Strategic AI for computer empires: purchases (defend threatened capitals,
//! cards, reinforce the best staging province) and moves (attack weak
//! neighbours, hold threatened capitals, march interior armies to the front).
//! Deterministic: ties break by id; randomness only from `Campaign::rng`.

use super::battle::{self, predict_attack};
use super::map::{self, ProvinceId};
use super::{militia, role_available, Battle, BattleSide, Campaign, CampaignError, Card, EmpireId, Role, Troops, MAX_CARDS_PER_BATTLE, MAX_FORT};
use crate::defs::Defs;
use crate::setup::{Difficulty, Personality};

pub(super) enum Decision {
    Move { army: u32, to: ProvinceId, troops: Option<Troops> },
    Hold(u32),
}

/// Strategic value of taking province `q` for empire `e`.
fn value(c: &Campaign, e: EmpireId, q: ProvinceId) -> f32 {
    let d = map::province(q);
    let mut v = d.tribute as f32 + d.bonus.map_or(0.0, |b| 1.5 + b.tribute() as f32);
    if let Some(owner) = c.capital_of(q) {
        v += if owner == e { 15.0 } else { 7.0 };
    }
    v
}

/// Minimum win chance before attacking.
fn attack_threshold(c: &Campaign, e: EmpireId) -> f32 {
    let base = match c.empire(e).personality {
        Personality::Rusher => 0.5,
        Personality::Expansionist => 0.56,
        Personality::Builder => 0.68,
        Personality::Balanced | Personality::Admiral => 0.6,
    };
    let diff = match c.setup.difficulty {
        Difficulty::Easiest => 0.08,
        Difficulty::Easy => 0.04,
        Difficulty::Moderate => 0.0,
        Difficulty::Hard | Difficulty::Tough => -0.02,
        Difficulty::Toughest => -0.04,
    };
    base + diff
}

/// Role mix by personality (weights for infantry, ranged, cavalry, siege).
fn role_weights(p: Personality) -> [f32; 4] {
    match p {
        Personality::Rusher => [5.0, 2.0, 3.0, 0.5],
        Personality::Builder => [3.0, 4.0, 1.0, 1.0],
        Personality::Expansionist => [3.0, 3.0, 3.0, 1.0],
        Personality::Balanced | Personality::Admiral => [4.0, 3.0, 2.0, 1.0],
    }
}

fn own_troops_at(c: &Campaign, p: ProvinceId, e: EmpireId) -> Troops {
    c.armies.iter().filter(|a| a.province == p && a.owner == e).fold(Troops::ZERO, |t, a| t.plus(a.troops))
}

fn garrison_strength(c: &Campaign, p: ProvinceId, e: EmpireId) -> f32 {
    own_troops_at(c, p, e).raw_strength() + militia(p, c.fort(p)).raw_strength()
}

fn is_frontier(c: &Campaign, p: ProvinceId, e: EmpireId) -> bool {
    map::province(p).adj.iter().any(|&q| c.owner(q) != e)
}

/// The next role to recruit into an army so it approaches the personality mix.
fn next_role(defs: &Defs, c: &Campaign, e: EmpireId, army: Troops) -> Option<Role> {
    let w = role_weights(c.empire(e).personality);
    let avail: Vec<Role> = Role::ALL.into_iter().filter(|&r| role_available(defs, r, c.era)).collect();
    let wsum: f32 = avail.iter().map(|r| w[r.idx()]).sum();
    if wsum <= 0.0 {
        return None;
    }
    let total = army.total() as f32 + 1.0;
    avail.into_iter().max_by(|a, b| {
        let da = w[a.idx()] / wsum * total - army.get(*a) as f32;
        let db = w[b.idx()] / wsum * total - army.get(*b) as f32;
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal).then(b.idx().cmp(&a.idx()))
    })
}

/// Owned frontier province best placed to launch attacks.
fn staging_province(c: &Campaign, e: EmpireId) -> Option<ProvinceId> {
    let mut best: Option<(f32, ProvinceId)> = None;
    for p in c.provinces_of(e) {
        if !is_frontier(c, p, e) {
            continue;
        }
        let own = own_troops_at(c, p, e);
        let mut target = 0.0f32;
        for &q in map::province(p).adj {
            if c.owner(q) == e {
                continue;
            }
            let def = garrison_strength(c, q, c.owner(q)) * map::province(q).terrain.defense();
            target = target.max(value(c, e, q) / (1.0 + def) * 10.0);
        }
        let score = target + own.raw_strength() * 0.25 + c.threat(p, e) * 0.3;
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, p));
        }
    }
    best.map(|(_, p)| p)
}

fn recruit(defs: &Defs, c: &mut Campaign, e: EmpireId, p: ProvinceId, reserve: u32, until_strength: Option<f32>) -> Result<(), CampaignError> {
    for _ in 0..64 {
        if let Some(target) = until_strength {
            if garrison_strength(c, p, e) >= target {
                return Ok(());
            }
        }
        let Some(role) = next_role(defs, c, e, own_troops_at(c, p, e)) else { return Ok(()) };
        let role = if c.empire(e).treasury >= reserve + role.cost() { role } else { Role::Infantry };
        if c.empire(e).treasury < reserve + role.cost() {
            return Ok(());
        }
        c.buy_troops_for(defs, e, p, role, 1)?;
    }
    Ok(())
}

/// Spend the empire's tribute for this turn.
pub(super) fn purchase(c: &mut Campaign, defs: &Defs, e: EmpireId) {
    let cap = c.empire(e).capital;
    let personality = c.empire(e).personality;

    // 1. a threatened capital comes first
    if c.owner(cap) == e {
        let threat = c.threat(cap, e);
        let garrison = garrison_strength(c, cap, e);
        if threat > garrison * 0.8 {
            if threat > garrison && c.fort(cap) < MAX_FORT && c.era >= 1 {
                let _ = c.buy_fort_for(e, cap);
            }
            let _ = recruit(defs, c, e, cap, 0, Some(threat * 1.25));
        }
    }

    // 2. a bonus card now and then (and the odd fort for careful rulers)
    let (want_cards, card_chance) = match personality {
        Personality::Builder => (4, 0.45),
        Personality::Rusher => (1, 0.15),
        _ => (2, 0.25),
    };
    if c.empire(e).cards_held() < want_cards && c.rng.chance(card_chance) {
        let prefs: &[Card] = match personality {
            Personality::Rusher => &[Card::Veterans, Card::Outriders, Card::SupplyLines],
            Personality::Builder => &[Card::Fortify, Card::HeadStart, Card::Stockpile, Card::Scholars],
            Personality::Expansionist => &[Card::Levy, Card::Stockpile, Card::Outriders, Card::SiegeTrain],
            Personality::Balanced | Personality::Admiral => &[Card::Veterans, Card::Fortify, Card::Stockpile, Card::WarChest, Card::SiegeTrain],
        };
        let pick = prefs[c.rng.below(prefs.len() as u32) as usize];
        if c.empire(e).treasury >= pick.cost() + 4 {
            let _ = c.buy_card_for(e, pick);
        }
    }
    if personality == Personality::Builder && c.owner(cap) == e && c.fort(cap) < MAX_FORT && c.empire(e).treasury >= 24 && c.rng.chance(0.3) {
        let _ = c.buy_fort_for(e, cap);
    }

    // 3. reinforce the staging province (or the capital), keeping a small reserve
    let reserve = if personality == Personality::Builder { 6 } else { 2 };
    let mut spots: Vec<ProvinceId> = Vec::new();
    if let Some(s) = staging_province(c, e) {
        spots.push(s);
    }
    if c.owner(cap) == e && !spots.contains(&cap) {
        spots.push(cap);
    }
    if spots.is_empty() {
        if let Some(p) = c.provinces_of(e).next() {
            spots.push(p);
        }
    }
    for p in spots {
        match recruit(defs, c, e, p, reserve, None) {
            Err(CampaignError::StackFull) => continue,
            _ => break,
        }
    }
}

/// Cards an AI side plays in a battle (only when it matters).
pub(super) fn choose_cards(c: &Campaign, defs: &Defs, b: &Battle, side: BattleSide) -> Vec<Card> {
    let who = match side {
        BattleSide::Attacker => b.attacker,
        BattleSide::Defender => b.defender,
    };
    let emp = c.empire(who);
    if emp.cards_held() == 0 {
        return Vec::new();
    }
    let p = battle::odds(defs, c, b);
    let important = c.capital_of(b.province).is_some() || (0.25..=0.75).contains(&p);
    if !important {
        return Vec::new();
    }
    let attacking = side == BattleSide::Attacker;
    let mut avail: Vec<Card> = Card::ALL.iter().flat_map(|&card| std::iter::repeat_n(card, emp.card_count(card) as usize)).collect();
    avail.sort_by(|a, b| b.ai_value(attacking).partial_cmp(&a.ai_value(attacking)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b)));
    avail.dedup();
    avail.truncate(MAX_CARDS_PER_BATTLE);
    avail
}

/// Decide what the next unmoved army of `e` does. None when every army has acted.
pub(super) fn next_move(c: &Campaign, _defs: &Defs, e: EmpireId) -> Option<Decision> {
    let a = *c.armies.iter().filter(|a| a.owner == e && !a.moved).min_by_key(|a| a.id)?;
    let here = a.province;
    let cap = c.empire(e).capital;
    let threat_here = c.threat(here, e);
    let strength = a.troops.raw_strength();

    // what can leave: a threatened capital keeps enough troops to hold
    let avail = if here == cap && threat_here > 0.0 {
        let keep = (threat_here * 1.1 - militia(here, c.fort(here)).raw_strength()).max(0.0);
        if keep >= strength {
            Troops::ZERO
        } else {
            a.troops.losses(1.0 - keep / strength.max(0.01))
        }
    } else {
        a.troops
    };

    // attack the most valuable neighbour we are likely to beat
    if !avail.is_empty() {
        let need = attack_threshold(c, e);
        let mut best: Option<(f32, ProvinceId)> = None;
        for &q in map::province(here).adj {
            let owner = c.owner(q);
            if owner == e || !c.empire(owner).alive {
                continue;
            }
            let p = predict_attack(c, avail, q);
            if p < need {
                continue;
            }
            let score = p * value(c, e, q);
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, q));
            }
        }
        if let Some((_, q)) = best {
            let troops = if avail == a.troops { None } else { Some(avail) };
            return Some(Decision::Move { army: a.id, to: q, troops });
        }
    }

    // interior armies march toward the nearest frontier
    if !is_frontier(c, here, e) && !(here == cap && threat_here > 0.0) {
        let n = map::province_count();
        let mut prev = vec![u8::MAX; n];
        let mut seen = vec![false; n];
        let mut queue = std::collections::VecDeque::new();
        seen[here as usize] = true;
        queue.push_back(here);
        let mut goal = None;
        while let Some(p) = queue.pop_front() {
            if p != here && is_frontier(c, p, e) {
                goal = Some(p);
                break;
            }
            for &q in map::province(p).adj {
                if !seen[q as usize] && c.owner(q) == e {
                    seen[q as usize] = true;
                    prev[q as usize] = p;
                    queue.push_back(q);
                }
            }
        }
        if let Some(mut g) = goal {
            while prev[g as usize] != here && prev[g as usize] != u8::MAX {
                g = prev[g as usize];
            }
            if c.legal_moves(a.id).contains(&g) {
                return Some(Decision::Move { army: a.id, to: g, troops: None });
            }
        }
    }
    Some(Decision::Hold(a.id))
}
