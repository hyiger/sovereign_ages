//! Human-like opponent check: a scripted passive human (player 0 never issues a
//! command) on a Small Continental map must be attacked by a Moderate AI before
//! minute 20 and eliminated by a Hard AI before minute 45. Run in release.

use sovereign_sim::prelude::*;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn vs_passive_human(seed: u64, difficulty: Difficulty, personality: Personality) -> MatchSetup {
    let mut setup = MatchSetup { seed, map_kind: MapKind::Continental, map_size: MapSize::Small, ..Default::default() };
    setup.players = vec![
        PlayerSetup { name: "Passive human".into(), team: 0, color: PLAYER_COLORS[0], controller: Controller::Human, ..Default::default() },
        PlayerSetup {
            name: "AI".into(),
            team: 1,
            color: PLAYER_COLORS[1],
            controller: Controller::Ai { difficulty, personality },
            ..Default::default()
        },
    ];
    setup
}

/// Run until `stop` minutes or the end of the match; returns (first time player 0
/// was attacked at home, time player 0 was eliminated), in minutes.
fn play(g: &mut Game, stop: f32, until_attacked: bool) -> (Option<f32>, Option<f32>) {
    let ticks = (stop * 60.0 * g.defs.rules.ticks_per_second as f32) as u64;
    let (mut attacked, mut eliminated) = (None, None);
    let home = g.world.cities(&g.defs, 0).next().map(|c| c.pos).expect("player 0 starts with a city");
    for _ in 0..ticks {
        if g.is_over() {
            break;
        }
        g.step();
        let t = g.world.time / 60.0;
        for e in g.world.drain_events() {
            match e {
                // an attack on the base (not a straying scout taking attrition)
                GameEvent::UnderAttack { player: 0, pos } if attacked.is_none() && pos.distance(home) < 25.0 => attacked = Some(t),
                GameEvent::PlayerEliminated { player: 0 } => eliminated = Some(t),
                _ => {}
            }
        }
        if until_attacked && attacked.is_some() {
            break;
        }
    }
    (attacked, eliminated)
}

#[test]
fn moderate_ai_attacks_a_passive_human_before_minute_20() {
    let d = defs();
    for (seed, pers) in
        [(1, Personality::Balanced), (2, Personality::Builder), (3, Personality::Admiral), (3, Personality::Expansionist), (2, Personality::Rusher)]
    {
        let mut g = Game::new(d.clone(), vs_passive_human(seed, Difficulty::Moderate, pers));
        let (attacked, _) = play(&mut g, 20.0, true);
        let t = attacked.unwrap_or_else(|| panic!("seed {seed} {pers:?}: the Moderate AI never attacked the passive human in 20 minutes"));
        assert!(t < 20.0, "seed {seed} {pers:?}: first attack at {t:.1} min");
    }
}

#[test]
fn hard_ai_eliminates_a_passive_human_before_minute_45() {
    let d = defs();
    for (seed, pers) in [(1, Personality::Balanced), (2, Personality::Expansionist)] {
        let mut g = Game::new(d.clone(), vs_passive_human(seed, Difficulty::Hard, pers));
        let (_, eliminated) = play(&mut g, 45.0, false);
        let t = eliminated.unwrap_or_else(|| panic!("seed {seed} {pers:?}: the passive human survived 45 minutes against Hard"));
        assert!(t < 45.0);
        let o = g.world.outcome.clone().expect("the match is over");
        assert_eq!(o.winning_team, Some(1), "seed {seed}: the AI wins: {o:?}");
        assert!(g.world.players[1].stats.cities_captured >= 1, "seed {seed}: by capturing the city");
    }
}
