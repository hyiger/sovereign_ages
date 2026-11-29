use sovereign_sim::prelude::*;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

#[test]
fn match_starts_and_steps() {
    let g0 = sovereign_sim::game::quick_game(defs(), 7);
    let mut g = g0;
    assert_eq!(g.world.players.len(), 2);
    assert!(g.world.entities.len() >= 2, "each player starts with a city");
    g.run_ticks(200);
    assert!(g.world.tick == 200 || g.is_over());
}

#[test]
fn save_load_roundtrip() {
    let d = defs();
    let mut g = sovereign_sim::game::quick_game(d.clone(), 3);
    g.run_ticks(50);
    let s = g.save().expect("save");
    let g2 = Game::load(d, &s).expect("load");
    assert_eq!(g2.world.tick, g.world.tick);
    assert_eq!(g2.world.entities.len(), g.world.entities.len());
}
