//! Economy: gathering income (with per-minute caps), trickle income, caravans,
//! rare resources, market trading, scholars.
//!
//! Public API:
//! * `Market` — global buy/sell prices, stored in `World::market` (it also holds
//!   the economy's small per-player bookkeeping: raw gather rates and worked rares).
//! * `update(defs, world)` — per tick income accounting.
//! * `can_work_at(defs, world, unit, building) -> bool`
//! * `join_workers(defs, world, unit, building) -> bool` / `leave_workers(world, unit)`
//! * `trade_arrived(defs, world, caravan, from, to) -> f32` (called by behavior at each trip end)
//! * `market_sell / market_buy` (called by command application)
//! * `find_gather_building(defs, world, unit, near) -> Option<EntityId>` (auto-assign idle workers)
//!
//! Extra helpers (UI / AI / production):
//! * `class_can_gather(class, gather_spec)` — which unit classes may work which buildings.
//! * `building_efficiency(defs, world, building)` — lumber-camp forest factor (1.0 otherwise).
//! * `worker_count(world, building)` / `worker_capacity(gather_spec)`.
//! * `trade_value(defs, world, player, from, to)` — gold a caravan trip would earn;
//!   `is_trade_post(defs, building)` — valid route endpoint (own constructed city/market).
//! * `raw_gather_rate(world, player)` / `at_cap(world, player, res)` — HUD amber indicator.
//! * `has_market(defs, world, player)`, `Market::buy_price / sell_price`, `market_quote_*`.
//!
//! Rules (DESIGN.md §2):
//! * A worker produces only while it is listed in the building's `workers`
//!   (`join_workers`), its order is `Order::Gather { building }`, it is not
//!   following a path and it stands within `work_radius` (+ building half-size)
//!   of the building. Memberships whose order no longer matches are pruned every
//!   tick and never count toward capacity, so `leave_workers` is optional
//!   bookkeeping. A `max_workers` of 0 means "no limit" (docks).
//! * Fishing boats working a Dock produce when within 2 tiles of a Fish tile that
//!   lies within the dock's work radius.
//! * Trade routes pay only between two of the owner's constructed City Centers /
//!   Markets (`is_trade_post`), and only Caravan-class units earn trade or rare gold.
//! * A rare is worked while a caravan with `Order::WorkRare` stands within
//!   `RARE_RANGE` of it (`worked_rare`); that one rule pays its gold and (via
//!   `World::refresh_mods`) applies its effects, recomputed when the set changes.
//! * Per player and resource, raw gathering is clamped to `mods.gather_cap / 60`
//!   per second; trickle (`mods.income`), caravans, rares and
//!   `knowledge_from_buildings` are not capped.
//! * `PlayerState::income_rate` is the smoothed per-minute income actually
//!   credited (gathering after caps + trickle + trade + rares; market excluded).
//!   `Market::raw_rate[player]` is the smoothed per-minute raw gathering before caps.
//! * `PlayerState::gather_accum` holds fractional income; whole units are moved
//!   into `PlayerState::res` so stockpiles stay exact in f32.

use crate::defs::{Defs, DepositKind, GatherSpec, UnitClass, UnitStat};
use crate::entity::{Entity, EntityKind, Order};
use crate::ids::*;
use crate::map::Map;
use crate::res::{Res, Resource};
use crate::world::World;
use glam::{IVec2, Vec2};
use serde::{Deserialize, Serialize};

/// Units per market lot (prices are quoted per lot).
pub const LOT: f32 = 100.0;
/// Sale price as a fraction of the buy price (before `MarketBonus`).
pub const SELL_RATIO: f32 = 0.7;
/// Prices recover toward base by this fraction of the base price per second (1 % / 10 s).
pub const MARKET_RECOVERY_PER_SEC: f32 = 0.001;
/// Price floor / ceiling as fractions of the base price.
pub const MARKET_MIN_FRAC: f32 = 0.2;
pub const MARKET_MAX_FRAC: f32 = 5.0;
/// Idle workers look for gather buildings within this many tiles.
pub const AUTO_GATHER_RADIUS: f32 = 12.0;
/// Time constant (seconds) of the income-rate smoothing.
pub const RATE_SMOOTHING_SECS: f32 = 3.0;
/// Fishing boats must be this close (tiles) to a Fish tile.
pub const FISH_RANGE: f32 = 2.0;
/// Units working a rare must be this close (tiles) to the deposit tile.
pub const RARE_RANGE: f32 = 1.5;
/// `scholar_double`: scholars gather this much more Knowledge.
pub const SCHOLAR_DOUBLE_MULT: f32 = 1.5;
/// Lumber efficiency = forest tiles / this, clamped to `FOREST_MIN_EFF..=1`.
pub const FOREST_FULL_TILES: f32 = 8.0;
pub const FOREST_MIN_EFF: f32 = 0.5;
/// `knowledge_from_buildings`: Knowledge per minute per standing building.
pub const KNOWLEDGE_PER_BUILDING_PER_MIN: f32 = 1.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Market {
    /// Gold price to buy 100 units, per resource (Gold/Knowledge unused).
    pub buy: Res,
    /// Gold received for selling 100 units.
    pub sell: Res,
    /// Base buy prices that `buy` recovers toward (zero until first use).
    #[serde(default)]
    pub base: Res,
    /// Per player: smoothed per-minute raw gather rate before caps.
    #[serde(default)]
    pub raw_rate: Vec<Res>,
    /// Per player bitsets (`rare_words` u64s each) of rare kinds currently worked
    /// (`worked_rare`), used to flag `mods_dirty` when the set changes.
    #[serde(default)]
    pub rare_mask: Vec<u64>,
}

impl Market {
    /// Food, Timber, Ore and Fuel trade; Gold and Knowledge do not.
    pub fn tradeable(r: Resource) -> bool {
        !matches!(r, Resource::Gold | Resource::Knowledge)
    }

    /// Initialise base prices (from the current prices, or `rules.market_base_price`
    /// when prices were never set, as in `World::new_flat`).
    pub fn ensure_init(&mut self, defs: &Defs) {
        if !self.base.is_zero() {
            return;
        }
        for r in Resource::ALL {
            if !Market::tradeable(r) {
                continue;
            }
            if self.buy[r] <= 0.0 {
                self.buy[r] = defs.rules.market_base_price.max(1.0);
            }
            self.base[r] = self.buy[r];
            self.sell[r] = self.buy[r] * SELL_RATIO;
        }
    }

    pub fn buy_price(&self, r: Resource) -> f32 {
        self.buy[r]
    }

    pub fn sell_price(&self, r: Resource) -> f32 {
        self.sell[r]
    }

    fn clamp_price(&self, r: Resource, p: f32) -> f32 {
        let b = self.base[r];
        p.clamp((b * MARKET_MIN_FRAC).max(1.0), (b * MARKET_MAX_FRAC).max(1.0))
    }

    fn set_price(&mut self, r: Resource, p: f32) {
        let p = self.clamp_price(r, p);
        self.buy[r] = p;
        self.sell[r] = p * SELL_RATIO;
    }

    /// Move prices toward base by `MARKET_RECOVERY_PER_SEC × base × dt`.
    pub fn recover(&mut self, dt: f32) {
        for r in Resource::ALL {
            if !Market::tradeable(r) || self.base[r] <= 0.0 {
                continue;
            }
            let base = self.base[r];
            let step = base * MARKET_RECOVERY_PER_SEC * dt;
            let p = self.buy[r];
            let np = if p > base { (p - step).max(base) } else { (p + step).min(base) };
            if np != p {
                self.set_price(r, np);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

/// Can a unit of `class` work at a building with this gather spec?
/// Workers: any non-Knowledge resource except fishing; Scholars: Knowledge only;
/// Fishing boats: docks (buildings that need Fish) only.
pub fn class_can_gather(class: UnitClass, g: &GatherSpec) -> bool {
    let Some(res) = g.resource else { return false };
    match class {
        UnitClass::Worker => res != Resource::Knowledge && g.needs != Some(DepositKind::Fish),
        UnitClass::Scholar => res == Resource::Knowledge,
        UnitClass::FishingBoat => g.needs == Some(DepositKind::Fish),
        _ => false,
    }
}

/// Worker slots of a gather building (`max_workers == 0` means unlimited).
pub fn worker_capacity(g: &GatherSpec) -> usize {
    if g.max_workers == 0 {
        usize::MAX
    } else {
        g.max_workers as usize
    }
}

/// Live workers of a building (members whose order still targets it).
pub fn worker_count(world: &World, building: EntityId) -> usize {
    let Some(b) = world.entities.get(building) else { return 0 };
    let Some(bs) = b.building.as_ref() else { return 0 };
    bs.workers.iter().filter(|w| is_live_worker(world, **w, building)).count()
}

fn is_live_worker(world: &World, w: EntityId, building: EntityId) -> bool {
    world.entities.get(w).is_some_and(|e| {
        !e.dead && e.unit.as_ref().is_some_and(|u| u.order == Order::Gather { building })
    })
}

pub fn can_work_at(defs: &Defs, world: &World, unit: EntityId, building: EntityId) -> bool {
    let (Some(u), Some(b)) = (world.entities.get(unit), world.entities.get(building)) else { return false };
    if u.dead || b.dead || u.owner == NEUTRAL || u.owner != b.owner {
        return false;
    }
    let (Some(ut), Some(bt)) = (u.unit_type(), b.building_type()) else { return false };
    let Some(bs) = b.building.as_ref() else { return false };
    if !bs.constructed {
        return false;
    }
    let Some(g) = defs.building(bt).gather.as_ref() else { return false };
    if !class_can_gather(defs.unit(ut).class, g) {
        return false;
    }
    if bs.workers.contains(&unit) {
        return true;
    }
    worker_count(world, building) < worker_capacity(g)
}

/// Add `unit` to the building's workers. The unit's order should be
/// `Order::Gather { building }` (memberships with another order are pruned).
pub fn join_workers(defs: &Defs, world: &mut World, unit: EntityId, building: EntityId) -> bool {
    if world.entities.get(building).and_then(|b| b.building.as_ref()).is_some_and(|bs| bs.workers.contains(&unit)) {
        return can_work_at(defs, world, unit, building);
    }
    if !can_work_at(defs, world, unit, building) {
        return false;
    }
    // drop stale memberships first so the list never grows past capacity
    let b = world.entities.get(building).unwrap();
    let stale: Vec<EntityId> = b.b().workers.iter().copied().filter(|w| !is_live_worker(world, *w, building)).collect();
    let bs = world.entities.get_mut(building).unwrap().b_mut();
    if !stale.is_empty() {
        bs.workers.retain(|w| !stale.contains(w));
    }
    bs.workers.push(unit);
    true
}

/// Remove `unit` from the workers of the building its `Gather` order targets.
pub fn leave_workers(world: &mut World, unit: EntityId) {
    let target = match world.entities.get(unit).and_then(|e| e.unit.as_ref()).map(|u| &u.order) {
        Some(Order::Gather { building }) => *building,
        _ => return,
    };
    if let Some(bs) = world.entities.get_mut(target).and_then(|b| b.building.as_mut()) {
        bs.workers.retain(|w| *w != unit);
    }
}

/// Edge distance from a point to a building footprint centred at `pos`.
#[inline]
fn rect_distance(p: Vec2, pos: Vec2, half: Vec2) -> f32 {
    ((p - pos).abs() - half).max(Vec2::ZERO).length()
}

/// Distance from a point to the square of tile `t`.
#[inline]
fn tile_distance(p: Vec2, t: IVec2) -> f32 {
    rect_distance(p, Map::center(t), Vec2::splat(0.5))
}

fn footprint_half(defs: &Defs, e: &Entity) -> Vec2 {
    match e.kind {
        EntityKind::Building(bt) => {
            let f = defs.building(bt).footprint;
            Vec2::new(f.0 as f32, f.1 as f32) * 0.5
        }
        EntityKind::Unit(_) => Vec2::ZERO,
    }
}

/// Tiles whose centre lies within `radius` of a footprint edge.
fn tiles_near(world: &World, pos: Vec2, half: Vec2, radius: f32, mut f: impl FnMut(IVec2, &crate::map::Tile)) {
    let lo = Map::tile_of(pos - half - Vec2::splat(radius));
    let hi = Map::tile_of(pos + half + Vec2::splat(radius));
    for y in lo.y.max(0)..=hi.y.min(world.map.h as i32 - 1) {
        for x in lo.x.max(0)..=hi.x.min(world.map.w as i32 - 1) {
            let t = IVec2::new(x, y);
            if rect_distance(Map::center(t), pos, half) <= radius {
                f(t, world.map.tile(x, y));
            }
        }
    }
}

/// Number of forest tiles within `radius` of a footprint.
pub fn forest_tiles_near(world: &World, pos: Vec2, half: Vec2, radius: f32) -> u32 {
    let mut n = 0;
    tiles_near(world, pos, half, radius, |_, t| {
        if t.forest > 0 {
            n += 1
        }
    });
    n
}

/// Lumber efficiency for a forest count: 0 with no forest, else count/8 clamped 0.5..1.
pub fn forest_efficiency(count: u32) -> f32 {
    if count == 0 {
        0.0
    } else {
        (count as f32 / FOREST_FULL_TILES).clamp(FOREST_MIN_EFF, 1.0)
    }
}

/// Fish tiles within a dock's work radius.
fn fish_tiles_near(world: &World, pos: Vec2, half: Vec2, radius: f32) -> u32 {
    let mut n = 0;
    tiles_near(world, pos, half, radius, |_, t| {
        if t.deposit == Some(DepositKind::Fish) {
            n += 1
        }
    });
    n
}

fn entity_efficiency(defs: &Defs, world: &World, e: &Entity) -> f32 {
    let Some(bt) = e.building_type() else { return 0.0 };
    let Some(g) = defs.building(bt).gather.as_ref() else { return 0.0 };
    match g.needs {
        Some(DepositKind::Forest) => forest_efficiency(forest_tiles_near(world, e.pos, footprint_half(defs, e), g.work_radius)),
        Some(DepositKind::Fish) => {
            if fish_tiles_near(world, e.pos, footprint_half(defs, e), g.work_radius) > 0 {
                1.0
            } else {
                0.0
            }
        }
        _ => 1.0,
    }
}

/// Gather efficiency multiplier of a building: lumber camps scale with nearby
/// forest; docks are 0 without fish in range; everything else 1.0.
pub fn building_efficiency(defs: &Defs, world: &World, building: EntityId) -> f32 {
    world.entities.get(building).map_or(0.0, |e| entity_efficiency(defs, world, e))
}

pub fn find_gather_building(defs: &Defs, world: &World, unit: EntityId, near: Vec2) -> Option<EntityId> {
    let u = world.entities.get(unit)?;
    let ut = u.unit_type()?;
    let class = defs.unit(ut).class;
    let owner = u.owner;
    if owner == NEUTRAL || !class.is_civilian() {
        return None;
    }
    let mut best: Option<(f32, usize)> = None;
    let mut consider = |i: usize| {
        let Some(b) = world.entities.by_index(i) else { return };
        if b.dead || b.owner != owner {
            return;
        }
        let Some(bt) = b.building_type() else { return };
        let Some(bs) = b.building.as_ref() else { return };
        if !bs.constructed {
            return;
        }
        let Some(g) = defs.building(bt).gather.as_ref() else { return };
        if !class_can_gather(class, g) {
            return;
        }
        let d = rect_distance(near, b.pos, footprint_half(defs, b));
        if d > AUTO_GATHER_RADIUS {
            return;
        }
        if let Some((bd, bi)) = best {
            if d > bd || (d == bd && i >= bi) {
                return;
            }
        }
        if !bs.workers.contains(&unit) && worker_count(world, b.id) >= worker_capacity(g) {
            return;
        }
        if entity_efficiency(defs, world, b) <= 0.0 {
            return;
        }
        best = Some((d, i));
    };
    if world.spatial.cw > 0 {
        world.spatial.query(near, AUTO_GATHER_RADIUS + 3.0, &mut consider);
    } else {
        for i in 0..world.entities.capacity() {
            consider(i);
        }
    }
    best.and_then(|(_, i)| world.entities.by_index(i)).map(|e| e.id)
}

// ---------------------------------------------------------------------------
// Caravans
// ---------------------------------------------------------------------------

/// Can a building be a caravan route endpoint? Constructed City Centers and Markets
/// (DESIGN §2: "Caravans trading between two of your Cities/Markets").
pub fn is_trade_post(defs: &Defs, e: &Entity) -> bool {
    let Some(bt) = e.building_type() else { return false };
    !e.dead && e.is_constructed() && (defs.building(bt).is_city || defs.building_id("market") == Some(bt))
}

/// Does this unit type earn caravan income (trade routes, rare resources)?
fn is_trader(defs: &Defs, e: &Entity) -> bool {
    e.unit_type().is_some_and(|ut| defs.unit(ut).class == UnitClass::Caravan)
}

/// Gold a caravan of `player` earns for one trip between two buildings
/// (0 unless both are the player's own constructed cities/markets).
pub fn trade_value(defs: &Defs, world: &World, player: PlayerId, from: EntityId, to: EntityId) -> f32 {
    if player == NEUTRAL || player as usize >= world.players.len() || from == to {
        return 0.0;
    }
    let (Some(a), Some(b)) = (world.entities.get(from), world.entities.get(to)) else { return 0.0 };
    // both ends must still be the trader's own (a captured market stops paying)
    if a.owner != player || b.owner != player || !is_trade_post(defs, a) || !is_trade_post(defs, b) {
        return 0.0;
    }
    a.pos.distance(b.pos) * defs.rules.caravan_gold_per_tile * world.players[player as usize].mods.caravan_income
}

/// A caravan on `Order::Trade` reached `to` after leaving `from`: credit the trip's gold.
/// Called by behavior; returns the gold credited. Only Caravan-class units earn.
pub fn trade_arrived(defs: &Defs, world: &mut World, unit: EntityId, from: EntityId, to: EntityId) -> f32 {
    let Some(owner) = world.entities.get(unit).filter(|e| !e.dead && is_trader(defs, e)).map(|e| e.owner) else { return 0.0 };
    let gold = trade_value(defs, world, owner, from, to);
    if gold <= 0.0 {
        return 0.0;
    }
    let p = &mut world.players[owner as usize];
    p.res.gold += gold;
    p.stats.gathered.gold += gold;
    // a lump of A contributes A·60/τ to an exponential moving average of the per-minute rate
    p.income_rate.gold += gold * 60.0 / RATE_SMOOTHING_SECS;
    gold
}

// ---------------------------------------------------------------------------
// Market
// ---------------------------------------------------------------------------

/// Does the player own a constructed Market?
pub fn has_market(defs: &Defs, world: &World, player: PlayerId) -> bool {
    let Some(mt) = defs.building_id("market") else { return false };
    world.entities.iter().any(|e| e.owner == player && !e.dead && e.building_type() == Some(mt) && e.is_constructed())
}

/// Walk the price lot by lot. Returns (gold total, final buy price).
fn walk_lots(m: &Market, res: Resource, amount: f32, drift_sign: f32, drift: f32, ratio: f32) -> (f32, f32) {
    let mut price = m.buy[res];
    let mut remaining = amount;
    let mut gold = 0.0;
    while remaining > 1e-4 {
        let chunk = remaining.min(LOT);
        let frac = chunk / LOT;
        gold += price * ratio * frac;
        price = m.clamp_price(res, price + drift_sign * drift * frac);
        remaining -= chunk;
    }
    (gold, price)
}

/// Upper bound on a single trade so a bad command cannot stall the tick.
const MAX_TRADE: f32 = 1.0e6;

fn trade_ok(res: Resource, amount: f32) -> bool {
    Market::tradeable(res) && amount.is_finite() && amount > 0.0 && amount <= MAX_TRADE
}

/// Gold the player would receive for selling `amount` (None if not tradeable).
pub fn market_quote_sell(defs: &Defs, world: &World, player: PlayerId, res: Resource, amount: f32) -> Option<f32> {
    if !trade_ok(res, amount) || player as usize >= world.players.len() {
        return None;
    }
    let mut m = world.market.clone();
    m.ensure_init(defs);
    let (gold, _) = walk_lots(&m, res, amount, -1.0, defs.rules.market_drift, SELL_RATIO);
    Some(gold * world.players[player as usize].mods.market_bonus)
}

/// Gold the player would pay to buy `amount` (None if not tradeable).
pub fn market_quote_buy(defs: &Defs, world: &World, player: PlayerId, res: Resource, amount: f32) -> Option<f32> {
    if !trade_ok(res, amount) || player as usize >= world.players.len() {
        return None;
    }
    let mut m = world.market.clone();
    m.ensure_init(defs);
    let (gold, _) = walk_lots(&m, res, amount, 1.0, defs.rules.market_drift, 1.0);
    Some(gold / world.players[player as usize].mods.market_bonus)
}

pub fn market_sell(defs: &Defs, world: &mut World, player: PlayerId, res: Resource, amount: f32) -> bool {
    if !trade_ok(res, amount) || player as usize >= world.players.len() || !has_market(defs, world, player) {
        return false;
    }
    if world.players[player as usize].res[res] + 1e-4 < amount {
        return false;
    }
    world.market.ensure_init(defs);
    let (gold, price) = walk_lots(&world.market, res, amount, -1.0, defs.rules.market_drift, SELL_RATIO);
    world.market.set_price(res, price);
    let p = &mut world.players[player as usize];
    let gold = gold * p.mods.market_bonus;
    p.res[res] = (p.res[res] - amount).max(0.0);
    p.res.gold += gold;
    p.stats.spent[res] += amount;
    true
}

pub fn market_buy(defs: &Defs, world: &mut World, player: PlayerId, res: Resource, amount: f32) -> bool {
    if !trade_ok(res, amount) || player as usize >= world.players.len() || !has_market(defs, world, player) {
        return false;
    }
    world.market.ensure_init(defs);
    let (gold, price) = walk_lots(&world.market, res, amount, 1.0, defs.rules.market_drift, 1.0);
    let cost = gold / world.players[player as usize].mods.market_bonus;
    if world.players[player as usize].res.gold + 1e-4 < cost {
        return false;
    }
    world.market.set_price(res, price);
    let p = &mut world.players[player as usize];
    p.res.gold = (p.res.gold - cost).max(0.0);
    p.res[res] += amount;
    p.stats.spent.gold += cost;
    true
}

// ---------------------------------------------------------------------------
// Rates
// ---------------------------------------------------------------------------

/// Smoothed per-minute raw gather rate (before caps) of a player.
pub fn raw_gather_rate(world: &World, player: PlayerId) -> Res {
    world.market.raw_rate.get(player as usize).copied().unwrap_or_default()
}

/// Is the player's gathering of `res` limited by its per-minute cap? (HUD amber)
pub fn at_cap(world: &World, player: PlayerId, res: Resource) -> bool {
    let Some(p) = world.players.get(player as usize) else { return false };
    let raw = raw_gather_rate(world, player)[res];
    raw > 0.0 && raw >= p.mods.gather_cap[res.idx()] * 0.98
}

fn rare_words(defs: &Defs) -> usize {
    defs.rares.len().div_ceil(64).max(1)
}

fn rare_at(world: &World, tile: IVec2) -> Option<u8> {
    if !world.map.in_bounds(tile.x, tile.y) {
        return None;
    }
    match world.map.tile(tile.x, tile.y).deposit {
        Some(DepositKind::Rare(r)) => Some(r),
        _ => None,
    }
}

/// The rare a unit is working right now: a live, on-map Caravan-class unit with
/// `Order::WorkRare` standing within `RARE_RANGE` of a rare deposit tile. This
/// single rule decides both the gold (`update`) and the rare's effects
/// (`World::refresh_mods`), and the economy flags `mods_dirty` whenever the set
/// of rares it yields changes (a caravan arriving or leaving).
pub fn worked_rare(defs: &Defs, world: &World, e: &Entity) -> Option<u8> {
    let Some(Order::WorkRare { tile }) = e.unit.as_ref().map(|u| &u.order) else { return None };
    if e.dead || !e.on_map() || !is_trader(defs, e) || tile_distance(e.pos, *tile) > RARE_RANGE {
        return None;
    }
    rare_at(world, *tile)
}

/// Is a unit following a path (moving toward a waypoint)?
#[inline]
fn is_moving(e: &Entity) -> bool {
    e.unit.as_ref().is_some_and(|u| u.path_idx < u.path.len())
}

/// Income of one gather building this tick (prunes stale worker entries).
/// Returns the resource and the amount.
fn gather_at(defs: &Defs, world: &mut World, index: usize, dt: f32) -> Option<(Resource, f32)> {
    let (id, owner, pos, half, g) = {
        let b = world.entities.by_index(index)?;
        let bt = b.building_type()?;
        let g = defs.building(bt).gather.as_ref()?;
        if b.b().workers.is_empty() {
            return None;
        }
        (b.id, b.owner, b.pos, footprint_half(defs, b), g)
    };
    let res = g.resource?;
    let mut workers = std::mem::take(&mut world.entities.by_index_mut(index)?.b_mut().workers);
    let w: &World = world;
    let mods = &w.players[owner as usize].mods;
    let rate_mult = mods.gather_rate[res.idx()];
    let scholar_double = mods.has_special("scholar_double");
    let is_dock = g.needs == Some(DepositKind::Fish);
    let eff = match g.needs {
        Some(DepositKind::Forest) => forest_efficiency(forest_tiles_near(w, pos, half, g.work_radius)),
        _ => 1.0,
    };
    let cap = worker_capacity(g);
    let mut producing = 0usize;
    let mut income = 0.0f32;
    workers.dedup();
    workers.retain(|&wid| {
        let Some(we) = w.entities.get(wid) else { return false };
        if we.dead || we.owner != owner {
            return false;
        }
        let Some(ut) = we.unit_type() else { return false };
        let Some(us) = we.unit.as_ref() else { return false };
        if us.order != (Order::Gather { building: id }) {
            return false;
        }
        let class = w_class(defs, ut);
        if !class_can_gather(class, g) {
            return false;
        }
        if !we.on_map() || is_moving(we) || producing >= cap {
            return true;
        }
        let in_place = if is_dock {
            boat_on_fish(w, we.pos, pos, half, g.work_radius)
        } else {
            rect_distance(we.pos, pos, half) <= g.work_radius || we.pos.distance(pos) <= g.work_radius + half.x.max(half.y)
        };
        if !in_place {
            return true;
        }
        producing += 1;
        let mut r = w.unit_stat(defs, we, UnitStat::GatherRate) * rate_mult * eff * dt;
        if scholar_double && class == UnitClass::Scholar && res == Resource::Knowledge {
            r *= SCHOLAR_DOUBLE_MULT;
        }
        income += r.max(0.0);
        true
    });
    if let Some(b) = world.entities.by_index_mut(index) {
        b.b_mut().workers = workers;
    }
    Some((res, income))
}

#[inline]
fn w_class(defs: &Defs, ut: UnitTypeId) -> UnitClass {
    defs.unit(ut).class
}

/// Is a boat within `FISH_RANGE` of a Fish tile that is inside the dock's work radius?
fn boat_on_fish(world: &World, boat: Vec2, dock: Vec2, half: Vec2, work_radius: f32) -> bool {
    let lo = Map::tile_of(boat - Vec2::splat(FISH_RANGE + 0.5));
    let hi = Map::tile_of(boat + Vec2::splat(FISH_RANGE + 0.5));
    for y in lo.y.max(0)..=hi.y.min(world.map.h as i32 - 1) {
        for x in lo.x.max(0)..=hi.x.min(world.map.w as i32 - 1) {
            let t = IVec2::new(x, y);
            if world.map.tile(x, y).deposit == Some(DepositKind::Fish)
                && tile_distance(boat, t) <= FISH_RANGE
                && rect_distance(Map::center(t), dock, half) <= work_radius
            {
                return true;
            }
        }
    }
    false
}

pub fn update(defs: &Defs, world: &mut World) {
    let dt = world.dt(defs);
    let np = world.players.len();
    world.market.ensure_init(defs);
    world.market.recover(dt);
    if world.market.raw_rate.len() != np {
        world.market.raw_rate.resize(np, Res::ZERO);
    }

    let mut raw = vec![Res::ZERO; np];
    let mut extra = vec![Res::ZERO; np];
    let mut standing = vec![0u32; np];
    let words = rare_words(defs);
    let mut mask = vec![0u64; np * words];

    for i in 0..world.entities.capacity() {
        let Some(e) = world.entities.by_index(i) else { continue };
        let owner = e.owner;
        if owner == NEUTRAL || owner as usize >= np {
            continue;
        }
        let pi = owner as usize;
        match e.kind {
            EntityKind::Unit(_) => {
                // only caravans on the deposit earn its gold and grant its effects (DESIGN §2);
                // the same rule as World::refresh_mods, so arrivals/departures flag mods dirty
                let Some(r) = worked_rare(defs, world, e) else { continue };
                mask[pi * words + r as usize / 64] |= 1u64 << (r % 64);
                if let Some(rd) = defs.rares.get(r as usize) {
                    extra[pi].gold += rd.gold_per_min.max(0.0) / 60.0 * dt;
                }
            }
            EntityKind::Building(bt) => {
                if e.dead || !e.is_constructed() {
                    continue;
                }
                standing[pi] += 1;
                if defs.building(bt).gather.is_none() || e.b().workers.is_empty() {
                    continue;
                }
                if let Some((r, amt)) = gather_at(defs, world, i, dt) {
                    raw[pi][r] += amt;
                }
            }
        }
    }

    let alpha = (dt / RATE_SMOOTHING_SECS).min(1.0);
    let per_min = if dt > 0.0 { 60.0 / dt } else { 0.0 };
    for pi in 0..np {
        let p = &mut world.players[pi];
        if !p.alive {
            continue;
        }
        let mut income = Res::ZERO;
        for r in Resource::ALL {
            let i = r.idx();
            let cap = p.mods.gather_cap[i].max(0.0) / 60.0 * dt;
            income[r] = raw[pi][r].min(cap) + p.mods.income[i] / 60.0 * dt + extra[pi][r];
        }
        if p.mods.has_special("knowledge_from_buildings") {
            income.knowledge += standing[pi] as f32 * KNOWLEDGE_PER_BUILDING_PER_MIN / 60.0 * dt;
        }
        // credit whole units, keep the fraction in the accumulator
        for r in Resource::ALL {
            let acc = p.gather_accum[r] + income[r];
            let whole = acc.trunc();
            p.gather_accum[r] = acc - whole;
            if whole != 0.0 {
                p.res[r] = (p.res[r] + whole).max(0.0);
            }
        }
        p.stats.gathered += income.max0();
        p.income_rate = p.income_rate + (income * per_min - p.income_rate) * alpha;
        let rr = world.market.raw_rate[pi];
        world.market.raw_rate[pi] = rr + (raw[pi] * per_min - rr) * alpha;
    }

    // worked-rare sets changed → recompute mods
    let old = &mut world.market.rare_mask;
    if old.len() != mask.len() {
        old.resize(mask.len(), 0);
    }
    for pi in 0..np {
        let seg = pi * words..(pi + 1) * words;
        if old[seg.clone()] != mask[seg] {
            world.players[pi].mods_dirty = true;
        }
    }
    world.market.rare_mask = mask;
}
