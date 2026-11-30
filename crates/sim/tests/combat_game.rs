//! Combat inside the full `Game::step` pipeline (spatial rebuild, system order,
//! cleanup), including a save/load round trip with projectiles in flight.

mod combat_util;
use combat_util::*;
use sovereign_sim::prelude::*;
use std::sync::Arc;

/// A two-human match with the map revealed and two armies facing each other in
/// the middle of the map (melee pairs in contact, archers and siege behind).
fn skirmish(seed: u64) -> Game {
    let d = Arc::new(base_defs());
    let mut setup = MatchSetup { seed, reveal_map: true, ..Default::default() };
    for p in &mut setup.players {
        p.controller = Controller::Human;
        p.nation = d.nations.first().map(|n| n.id.clone());
    }
    let mut g = Game::new(d.clone(), setup);
    let w = &mut g.world;
    let c = Vec2::new(w.map.w as f32 * 0.5, w.map.h as f32 * 0.5);
    for i in 0..8 {
        let y = c.y - 4.0 + i as f32 * 1.0;
        unit(w, &d, 0, "heavy_inf", Vec2::new(c.x - 0.36, y));
        unit(w, &d, 1, "heavy_inf", Vec2::new(c.x + 0.36, y));
        unit(w, &d, 0, "ranged_inf", Vec2::new(c.x - 4.0, y));
        unit(w, &d, 1, "ranged_inf", Vec2::new(c.x + 4.0, y));
    }
    unit(w, &d, 0, "siege", Vec2::new(c.x - 6.0, c.y));
    unit(w, &d, 1, "siege", Vec2::new(c.x + 6.0, c.y));
    g
}

fn fingerprint(g: &Game) -> String {
    let w = &g.world;
    let ents: Vec<_> = w.entities.iter().map(|e| (e.id, e.owner, e.hp.to_bits(), e.target, e.attack_cooldown.to_bits())).collect();
    let projs: Vec<_> = w.projectiles.iter().map(|p| (p.source, p.target, p.pos.x.to_bits(), p.pos.y.to_bits(), p.age.to_bits())).collect();
    let pl: Vec<_> = w.players.iter().map(|p| (p.stats.units_killed, p.stats.units_lost, p.pop, p.last_under_attack.map(f32::to_bits))).collect();
    format!("{ents:?}|{projs:?}|{pl:?}")
}

#[test]
fn armies_fight_through_game_step() {
    let mut g = skirmish(5);
    let start = g.world.entities.len();
    let mut saw_projectiles = false;
    let mut hits = 0;
    for _ in 0..400 {
        g.step();
        saw_projectiles |= !g.world.projectiles.is_empty();
        hits += g.world.drain_events().iter().filter(|e| matches!(e, GameEvent::Hit { .. })).count();
    }
    assert!(saw_projectiles, "archers and siege fire projectiles");
    assert!(hits > 50, "hits {hits}");
    assert!(g.world.entities.len() < start, "units died and were cleaned up");
    let killed: u32 = g.world.players.iter().map(|p| p.stats.units_killed).sum();
    let lost: u32 = g.world.players.iter().map(|p| p.stats.units_lost).sum();
    assert!(killed > 0 && killed == lost, "killed {killed} lost {lost}");
    assert!(g.world.entities.iter().all(|e| !e.dead), "cleanup removed every dead entity");
}

#[test]
fn save_load_mid_fight_continues_identically() {
    let mut g = skirmish(9);
    // advance until arrows are in the air
    let mut n = 0;
    while g.world.projectiles.is_empty() && n < 200 {
        g.step();
        n += 1;
    }
    assert!(!g.world.projectiles.is_empty(), "projectiles in flight before saving");
    let saved = g.save().expect("save");
    let mut g2 = Game::load(g.defs.clone(), &saved).expect("load");
    assert_eq!(fingerprint(&g), fingerprint(&g2));
    for t in 0..200 {
        g.step();
        g2.step();
        assert_eq!(fingerprint(&g), fingerprint(&g2), "diverged {t} ticks after loading");
    }
}
