//! Single-think AI decisions on hand-built flat worlds: counters to the enemy
//! army seen, defence of own land, idle workers, and the Tough/Toughest
//! gather bonus in `Mods::compute`.

use sovereign_sim::ai::{self, AiBrain};
use sovereign_sim::player::{Mods, PlayerState};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::territory;

fn defs() -> Defs {
    sovereign_sim::data::load_embedded()
}

fn bt(d: &Defs, id: &str) -> BuildingTypeId {
    d.building_id(id).unwrap()
}

fn line(d: &Defs, id: &str) -> UnitLineId {
    d.line_id(id).unwrap()
}

fn unit(d: &Defs, id: &str) -> UnitTypeId {
    d.unit_id(id).unwrap()
}

/// Player 0: a Bronze Era base with barracks, range, stable and workshop; player 1 far away.
fn base(d: &Defs) -> World {
    let mut w = World::new_flat(d, 96, 96, 2);
    w.spawn_building(d, 0, bt(d, "city"), IVec2::new(10, 10), true);
    w.spawn_building(d, 0, bt(d, "barracks"), IVec2::new(20, 10), true);
    w.spawn_building(d, 0, bt(d, "range"), IVec2::new(20, 16), true);
    w.spawn_building(d, 0, bt(d, "stable"), IVec2::new(14, 20), true);
    w.spawn_building(d, 0, bt(d, "workshop"), IVec2::new(8, 20), true);
    w.spawn_building(d, 1, bt(d, "city"), IVec2::new(80, 80), true);
    for p in 0..2 {
        w.players[p].era = 1;
        w.players[p].res = Res::splat(2000.0);
        w.players[p].mods_dirty = true;
    }
    w.refresh_mods(d);
    territory::rebuild(d, &mut w);
    w.rebuild_spatial(d);
    w
}

fn brain(difficulty: Difficulty) -> AiBrain {
    let mut b = AiBrain::new(0, difficulty, Personality::Balanced, 1);
    b.cooldown = 0;
    b
}

fn weight(b: &AiBrain, l: UnitLineId) -> f32 {
    b.army.wanted.iter().find(|x| x.0 == l).map_or(0.0, |x| x.1)
}

fn top_line(b: &AiBrain) -> UnitLineId {
    b.army.wanted.iter().copied().max_by(|a, c| a.1.total_cmp(&c.1)).unwrap().0
}

#[test]
fn counters_enemy_cavalry_with_heavy_infantry() {
    let d = defs();
    let mut w = base(&d);
    for k in 0..14 {
        let ut = if k % 2 == 0 { unit(&d, "war_chariot") } else { unit(&d, "horse_raider") };
        w.spawn_unit(&d, 1, ut, Vec2::new(60.0 + (k % 5) as f32, 60.0 + (k / 5) as f32));
    }
    w.rebuild_spatial(&d);
    let mut b = brain(Difficulty::Toughest);
    let _ = ai::think(&d, &w, &mut b);
    assert!(!b.army.wanted.is_empty(), "a composition was planned");
    let hi = weight(&b, line(&d, "heavy_inf"));
    assert_eq!(top_line(&b), line(&d, "heavy_inf"), "spears top the mix against cavalry: {:?}", b.army.wanted);
    // a careless AI follows the counters much less
    let mut easy = brain(Difficulty::Easiest);
    let _ = ai::think(&d, &w, &mut easy);
    assert!(weight(&easy, line(&d, "heavy_inf")) < hi, "Easiest counters less sharply");
}

#[test]
fn counters_enemy_heavy_infantry_with_archers() {
    let d = defs();
    let mut w = base(&d);
    for k in 0..16 {
        w.spawn_unit(&d, 1, unit(&d, "shieldbearer"), Vec2::new(60.0 + (k % 5) as f32, 60.0 + (k / 5) as f32));
    }
    w.rebuild_spatial(&d);
    let mut b = brain(Difficulty::Toughest);
    let _ = ai::think(&d, &w, &mut b);
    assert_eq!(top_line(&b), line(&d, "ranged_inf"), "archers top the mix against spear walls: {:?}", b.army.wanted);
    assert!(weight(&b, line(&d, "heavy_cav")) < weight(&b, line(&d, "heavy_inf")), "no shock cavalry into spears");
}

#[test]
fn defends_own_land_against_intruders() {
    let d = defs();
    let mut w = base(&d);
    let spear = unit(&d, "shieldbearer");
    let mut mine = Vec::new();
    for k in 0..6 {
        mine.push(w.spawn_unit(&d, 0, spear, Vec2::new(14.0 + k as f32, 26.0)));
    }
    // raiders walk into our borders
    let raider = unit(&d, "skirmisher");
    for k in 0..3 {
        w.spawn_unit(&d, 1, raider, Vec2::new(18.0 + k as f32, 22.0));
    }
    w.rebuild_spatial(&d);
    assert_eq!(territory::owner_at(&w, IVec2::new(19, 22)), 0, "the intruders stand in our land");
    let mut b = brain(Difficulty::Hard);
    let cmds = ai::think(&d, &w, &mut b);
    let sent: Vec<EntityId> = cmds
        .iter()
        .filter_map(|c| match c {
            Command::Move { units, target, attack_move: true, .. } if target.distance(Vec2::new(19.5, 22.0)) < 6.0 => Some(units.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(sent.iter().filter(|id| mine.contains(id)).count() >= 2, "defenders attack-move at the intruders: {cmds:?}");
}

#[test]
fn idle_workers_go_to_work() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    w.spawn_building(&d, 0, bt(&d, "city"), IVec2::new(10, 10), true);
    let farm = w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(16, 10), true);
    w.spawn_building(&d, 1, bt(&d, "city"), IVec2::new(50, 50), true);
    w.refresh_mods(&d);
    territory::rebuild(&d, &mut w);
    let worker = unit(&d, "worker");
    let idle: Vec<EntityId> = (0..3).map(|k| w.spawn_unit(&d, 0, worker, Vec2::new(12.0 + k as f32, 16.0))).collect();
    w.rebuild_spatial(&d);
    let mut b = brain(Difficulty::Moderate);
    let cmds = ai::think(&d, &w, &mut b);
    let to_farm: Vec<EntityId> = cmds
        .iter()
        .filter_map(|c| match c {
            Command::Gather { units, building, .. } if *building == farm => Some(units.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(idle.iter().all(|id| to_farm.contains(id)), "all idle workers sent to the farm: {cmds:?}");
}

#[test]
fn tough_and_toughest_gather_faster() {
    let d = defs();
    let mk = |c: Controller| PlayerState::new(0, "P".into(), NationId(0), 0, (0, 0, 0), c, &d);
    let human = Mods::compute(&d, &mk(Controller::Human), &[]);
    let ai = |difficulty| Mods::compute(&d, &mk(Controller::Ai { difficulty, personality: Personality::Balanced }), &[]);
    for r in Resource::ALL {
        let i = r.idx();
        assert!((ai(Difficulty::Hard).gather_rate[i] - human.gather_rate[i]).abs() < 1e-6, "Hard has no bonus");
        assert!((ai(Difficulty::Tough).gather_rate[i] - human.gather_rate[i] * 1.15).abs() < 1e-4);
        assert!((ai(Difficulty::Toughest).gather_rate[i] - human.gather_rate[i] * 1.30).abs() < 1e-4);
        assert_eq!(ai(Difficulty::Toughest).gather_cap[i], human.gather_cap[i], "caps are unchanged");
    }
}
