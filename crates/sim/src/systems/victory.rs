//! Victory, defeat, elimination and scoring (DESIGN.md §9).
//!
//! Public API:
//! * `update(defs, world)` — every tick: keep each player's capital valid
//!   (oldest remaining own city when lost; `is_capital` flags fixed), recompute
//!   `wonder_points` and `score`, sample `score_history` every 30 s, eliminate
//!   players, and detect conquest / capital-loss / territory / wonder /
//!   time-limit victories; sets `world.outcome` and pushes `MatchOver`.
//! * `score(defs, world, player) -> f32`
//! * `team_score(defs, world, team) -> f32`, `team_territory(world, team) -> f32`,
//!   `team_wonder_points(world, team) -> u32`,
//!   `territory_countdown(defs, world, team) -> Option<f32>` (HUD / AI helpers).
//! * `REASON_*` — values of `Outcome::reason`.
//!
//! Elimination: a living player with no constructed city and no Worker-class
//! unit is eliminated at once; a player without a constructed city for
//! `NO_CITY_GRACE` seconds is eliminated even with workers; with
//! `VictorySettings::capital_loss`, losing the capital (captured or destroyed)
//! eliminates its owner. Eliminated players' remaining entities die and their
//! borders are removed immediately (territory rebuild).
//!
//! Capital loss is detected from `PlayerState::last_capital` (the capital this
//! system confirmed on the previous tick), so it works whether or not the
//! capture code also clears `PlayerState::capital`.
//!
//! When a team starts (or stops) holding the territory share, every player gets
//! a `GameEvent::Notice` announcing the countdown.
//!
//! The last team standing always wins (elimination is what ends a match by
//! conquest; `VictorySettings::conquest` does not disable it).
//!
//! The match ends when at most one team is alive (conquest; draw if none), or —
//! only after `MIN_MATCH_SECS` — when a team holds `territory_frac` of the land
//! for `territory_hold` s (sum over team members, tracked in every member's
//! `PlayerState::territory_hold`), owns `wonder_points` standing wonder points,
//! or the time limit is reached (highest team score; exact tie = draw).

use crate::defs::{Defs, UnitClass};
use crate::entity::EntityKind;
use crate::events::GameEvent;
use crate::ids::*;
use crate::setup::Controller;
use crate::systems::territory;
use crate::world::{Outcome, World};

pub const REASON_CONQUEST: &str = "conquest";
pub const REASON_TERRITORY: &str = "territory";
pub const REASON_WONDER: &str = "wonder";
pub const REASON_TIME_LIMIT: &str = "time_limit";

/// Interval of `PlayerStats::score_history` samples.
pub const SCORE_SAMPLE_SECS: f32 = 30.0;
/// A player without cities for this long is eliminated even with workers.
pub const NO_CITY_GRACE: f32 = 60.0;
/// Non-conquest victories (and capital loss) are not checked before this time.
pub const MIN_MATCH_SECS: f32 = 60.0;

/// Score = 1 per 10 resources gathered + 5 per unit killed + 25 per building
/// razed + 100 per era + 5 per territory percent + 20 per wonder point.
pub fn score(_defs: &Defs, world: &World, player: PlayerId) -> f32 {
    let Some(p) = world.players.get(player as usize) else { return 0.0 };
    let st = &p.stats;
    let gathered: f32 = st.gathered.to_array().iter().sum();
    gathered / 10.0
        + 5.0 * st.units_killed as f32
        + 25.0 * st.buildings_razed as f32
        + 100.0 * p.era as f32
        + p.territory_frac * 100.0 * 5.0
        + 20.0 * p.wonder_points as f32
}

/// Sum of the current scores of a team's members (alive or not).
pub fn team_score(defs: &Defs, world: &World, team: u8) -> f32 {
    (0..world.players.len()).filter(|&i| world.players[i].team == team).map(|i| score(defs, world, i as PlayerId)).sum()
}

/// Fraction of the land owned by a team's living members.
pub fn team_territory(world: &World, team: u8) -> f32 {
    world.players.iter().filter(|p| p.team == team && p.alive).map(|p| p.territory_frac).sum()
}

/// Seconds left before `team` wins by territory, if it currently holds the
/// required share (None when not holding or territory victory is off).
pub fn territory_countdown(_defs: &Defs, world: &World, team: u8) -> Option<f32> {
    let vs = &world.setup.victory;
    vs.territory_frac.filter(|f| *f > 0.0)?;
    let hold = world.players.iter().filter(|p| p.team == team && p.alive).map(|p| p.territory_hold).fold(0.0f32, f32::max);
    (hold > 0.0).then(|| (vs.territory_hold - hold).max(0.0))
}

/// Index of the 30 s score-sample window containing `t`.
fn sample_bucket(t: f32) -> i64 {
    (t / SCORE_SAMPLE_SECS).floor() as i64
}

/// "P1" / "P1 & P3": display label for a team's members.
fn team_label(world: &World, team: u8) -> String {
    let names: Vec<&str> = world.players.iter().filter(|p| p.team == team).map(|p| p.name.as_str()).collect();
    names.join(" & ")
}

/// Standing wonder points of a team.
pub fn team_wonder_points(world: &World, team: u8) -> u32 {
    world.players.iter().filter(|p| p.team == team).map(|p| p.wonder_points).sum()
}

/// Per-player tally of the entities relevant to victory, built once per tick.
#[derive(Default)]
struct Census {
    /// Own cities in slot order with their constructed flag.
    cities: Vec<(EntityId, bool)>,
    constructed_cities: u32,
    workers: u32,
    wonder_points: u32,
}

pub fn update(defs: &Defs, world: &mut World) {
    if world.outcome.is_some() {
        return;
    }
    let dt = world.dt(defs);
    let time = world.time;
    let np = world.players.len();

    // ---- census ---------------------------------------------------------
    let mut census: Vec<Census> = (0..np).map(|_| Census::default()).collect();
    let mut neutral_capitals: Vec<EntityId> = Vec::new();
    for e in world.entities.iter() {
        if e.dead {
            continue;
        }
        match e.kind {
            EntityKind::Unit(ut) => {
                if (e.owner as usize) < np && defs.unit(ut).class == UnitClass::Worker {
                    census[e.owner as usize].workers += 1;
                }
            }
            EntityKind::Building(bt) => {
                let bd = defs.building(bt);
                if (e.owner as usize) >= np {
                    if bd.is_city && e.building.as_ref().is_some_and(|b| b.is_capital) {
                        neutral_capitals.push(e.id);
                    }
                    continue;
                }
                let c = &mut census[e.owner as usize];
                let built = e.is_constructed();
                if bd.is_city {
                    c.cities.push((e.id, built));
                    if built {
                        c.constructed_cities += 1;
                    }
                }
                if built {
                    c.wonder_points += bd.wonder_points;
                }
            }
        }
    }

    // ---- capitals, timers, elimination ------------------------------------
    let capital_loss = world.setup.victory.capital_loss && time >= MIN_MATCH_SECS;
    let mut eliminate: Vec<PlayerId> = Vec::new();
    for (pi, c) in census.iter().enumerate() {
        let alive = world.players[pi].alive;
        let p = &mut world.players[pi];
        p.wonder_points = if alive { c.wonder_points } else { 0 };
        if !alive {
            continue;
        }
        let owns = |id: EntityId| c.cities.iter().any(|(cid, _)| *cid == id);
        // acquisition order: drop lost cities, append new ones (slot order)
        p.city_order.retain(|id| owns(*id));
        for &(id, _) in &c.cities {
            if !p.city_order.contains(&id) {
                p.city_order.push(id);
            }
        }
        // capital captured or destroyed since last tick (robust to `capital`
        // having been cleared or reassigned by another system meanwhile)
        let capital_lost = p.last_capital.is_some_and(|id| !owns(id)) || p.capital.is_some_and(|id| !owns(id));
        if capital_lost && capital_loss {
            eliminate.push(pi as PlayerId);
        }
        // capital validity
        let cur_entry = p.capital.and_then(|id| c.cities.iter().find(|(cid, _)| *cid == id).copied());
        let valid = match cur_entry {
            Some((_, built)) => built || c.constructed_cities == 0,
            None => false,
        };
        if !valid {
            let built = |id: &EntityId| c.cities.iter().any(|(cid, b)| cid == id && *b);
            p.capital = p.city_order.iter().copied().find(|id| built(id)).or_else(|| p.city_order.first().copied());
        }
        p.last_capital = p.capital;
        // no-city timer
        if c.constructed_cities == 0 {
            p.no_city_time += dt;
        } else {
            p.no_city_time = 0.0;
        }
        let no_city_expired = c.constructed_cities == 0 && p.no_city_time >= NO_CITY_GRACE;
        let wiped_out = c.constructed_cities == 0 && c.workers == 0;
        if (no_city_expired || wiped_out) && !eliminate.contains(&(pi as PlayerId)) {
            eliminate.push(pi as PlayerId);
        }
    }

    // fix is_capital flags on every city
    let mut flag_fix: Vec<(EntityId, bool)> = Vec::new();
    for (pi, c) in census.iter().enumerate() {
        let cap = world.players[pi].capital;
        for &(id, _) in &c.cities {
            let want = cap == Some(id);
            if world.entities.get(id).and_then(|e| e.building.as_ref()).is_some_and(|b| b.is_capital != want) {
                flag_fix.push((id, want));
            }
        }
    }
    flag_fix.extend(neutral_capitals.into_iter().map(|id| (id, false)));
    for (id, want) in flag_fix {
        if let Some(b) = world.entities.get_mut(id).and_then(|e| e.building.as_mut()) {
            b.is_capital = want;
        }
    }

    if !eliminate.is_empty() {
        eliminate.sort_unstable();
        for p in eliminate {
            eliminate_player(world, p);
        }
        // Their buildings are now dead: drop their borders (and territory_frac) at once.
        territory::rebuild(defs, world);
    }

    // ---- score -------------------------------------------------------------
    for pi in 0..np {
        let s = score(defs, world, pi as PlayerId);
        let p = &mut world.players[pi];
        p.score = s;
        // at most one sample per 30 s window (also when the match starts late)
        if p.stats.score_history.last().is_none_or(|&(t, _)| sample_bucket(time) > sample_bucket(t)) {
            p.stats.score_history.push((time, s));
        }
    }

    // ---- victory -----------------------------------------------------------
    let mut started_teams: Vec<u8> = world.players.iter().filter(|p| !matches!(p.controller, Controller::None)).map(|p| p.team).collect();
    started_teams.sort_unstable();
    started_teams.dedup();
    let mut alive_teams: Vec<u8> = world.players.iter().filter(|p| p.alive).map(|p| p.team).collect();
    alive_teams.sort_unstable();
    alive_teams.dedup();

    if alive_teams.is_empty() {
        finish(defs, world, None, REASON_CONQUEST);
        return;
    }
    if started_teams.len() >= 2 && alive_teams.len() == 1 {
        finish(defs, world, Some(alive_teams[0]), REASON_CONQUEST);
        return;
    }

    // territory hold timers (accumulate from the start; victory gated below)
    let vs = world.setup.victory.clone();
    let mut territory_winner: Option<u8> = None;
    if let Some(frac) = vs.territory_frac.filter(|f| *f > 0.0) {
        let mut teams: Vec<u8> = world.players.iter().map(|p| p.team).collect();
        teams.sort_unstable();
        teams.dedup();
        for team in teams {
            let alive = alive_teams.contains(&team);
            let share = team_territory(world, team);
            let prev = world.players.iter().filter(|p| p.team == team).map(|p| p.territory_hold).fold(0.0f32, f32::max);
            let hold = if alive && share >= frac { prev + dt } else { 0.0 };
            for p in world.players.iter_mut().filter(|p| p.team == team) {
                p.territory_hold = hold;
            }
            if alive && share >= frac && hold >= vs.territory_hold && territory_winner.is_none() {
                territory_winner = Some(team);
            }
            if alive && (prev > 0.0) != (hold > 0.0) {
                territory_notice(world, team, share, hold > 0.0, vs.territory_hold);
            }
        }
    } else {
        for p in world.players.iter_mut() {
            p.territory_hold = 0.0;
        }
    }

    if time < MIN_MATCH_SECS {
        return;
    }
    if let Some(team) = territory_winner {
        finish(defs, world, Some(team), REASON_TERRITORY);
        return;
    }
    if let Some(target) = vs.wonder_points.filter(|t| *t > 0) {
        if let Some(&team) = alive_teams.iter().find(|&&t| team_wonder_points(world, t) >= target) {
            finish(defs, world, Some(team), REASON_WONDER);
            return;
        }
    }
    if let Some(limit) = vs.time_limit {
        if time >= limit {
            let mut best: Option<(f32, u8)> = None;
            let mut tie = false;
            for &team in &alive_teams {
                let s = team_score(defs, world, team);
                match best {
                    None => best = Some((s, team)),
                    Some((bs, _)) if s > bs => {
                        best = Some((s, team));
                        tie = false;
                    }
                    Some((bs, _)) if s == bs => tie = true,
                    _ => {}
                }
            }
            let winner = if tie { None } else { best.map(|(_, t)| t) };
            finish(defs, world, winner, REASON_TIME_LIMIT);
        }
    }
}

/// Announce that `team` started (`holding`) or stopped holding the territory share.
fn territory_notice(world: &mut World, team: u8, share: f32, holding: bool, hold_secs: f32) {
    let label = team_label(world, team);
    let pct = (share * 100.0).round();
    let members = world.players.iter().filter(|p| p.team == team).count();
    let ours = if members > 1 { "Your team controls" } else { "Your nation controls" };
    let texts: Vec<(PlayerId, String)> = world
        .players
        .iter()
        .filter(|p| !matches!(p.controller, Controller::None))
        .map(|p| {
            let text = match (holding, p.team == team) {
                (true, true) => format!("{ours} {pct:.0}% of the land: hold it for {hold_secs:.0} s to win"),
                (true, false) => format!("{label} controls {pct:.0}% of the land: territory victory in {hold_secs:.0} s"),
                (false, true) => "Territory victory countdown stopped: we no longer hold enough land".to_string(),
                (false, false) => format!("{label} no longer holds enough land: territory countdown stopped"),
            };
            (p.id, text)
        })
        .collect();
    for (p, text) in texts {
        world.notice(p, text);
    }
}

/// Mark a player eliminated and destroy everything it still owns.
fn eliminate_player(world: &mut World, p: PlayerId) {
    let Some(ps) = world.players.get_mut(p as usize) else { return };
    if !ps.alive {
        return;
    }
    ps.alive = false;
    ps.wonder_points = 0;
    ps.territory_hold = 0.0;
    let ids: Vec<EntityId> = world.owned(p).map(|e| e.id).collect();
    for id in ids {
        world.kill(id, None);
    }
    world.push_event(GameEvent::PlayerEliminated { player: p });
}

fn finish(defs: &Defs, world: &mut World, winning_team: Option<u8>, reason: &str) {
    let time = world.time;
    for pi in 0..world.players.len() {
        let s = score(defs, world, pi as PlayerId);
        let p = &mut world.players[pi];
        p.score = s;
        if p.stats.score_history.last().is_none_or(|(t, _)| *t < time) {
            p.stats.score_history.push((time, s));
        }
    }
    world.outcome = Some(Outcome { winning_team, reason: reason.to_string(), time });
    world.push_event(GameEvent::MatchOver { winning_team });
}
