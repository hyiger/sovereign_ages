//! Combat: healing, abilities, buffs, timers and determinism.

mod combat_util;
use combat_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::combat;

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

fn calm(w: &mut World, d: &Defs, owner: PlayerId, line: &str, pos: Vec2) -> EntityId {
    let id = unit(w, d, owner, line, pos);
    set_stance(w, id, Stance::Passive);
    id
}

#[test]
fn garrisoned_units_heal_two_percent_per_second_capped() {
    let d = defs();
    let mut w = world(&d, 1);
    let city = building(&mut w, &d, 0, "city", v(20.0, 20.0));
    let g = unit(&mut w, &d, 0, "heavy_inf", v(5.0, 5.0));
    garrison(&mut w, g, city);
    ent_mut(&mut w, g).hp = 50.0;
    steps(&d, &mut w, secs(&d, 1.0));
    assert!((hp(&w, g) - 52.0).abs() < 0.01, "hp {}", hp(&w, g));
    steps(&d, &mut w, secs(&d, 30.0));
    assert!(approx(hp(&w, g), 100.0));
    // buildings themselves do not heal
    ent_mut(&mut w, city).hp = 1000.0;
    steps(&d, &mut w, 20);
    assert!(approx(hp(&w, city), 1000.0));
}

/// `rules.idle_heal_frac` heals "garrisoned or idle in own territory" units: a
/// garrison must never heal slower than idling outside it.
#[test]
fn garrison_heals_at_least_the_idle_rate() {
    let d = defs_with(|d| d.rules.idle_heal_frac = 0.05);
    let mut w = world(&d, 1);
    for y in 0..40 {
        for x in 0..40 {
            let i = w.map.idx(x, y);
            w.territory.owner[i] = 0;
        }
    }
    let city = building(&mut w, &d, 0, "city", v(20.0, 20.0));
    let g = calm(&mut w, &d, 0, "heavy_inf", v(5.0, 5.0));
    let idle = calm(&mut w, &d, 0, "heavy_inf", v(30.0, 30.0));
    garrison(&mut w, g, city);
    for id in [g, idle] {
        ent_mut(&mut w, id).hp = 50.0;
        ent_mut(&mut w, id).u_mut().since_combat = 10.0;
    }
    steps(&d, &mut w, secs(&d, 1.0));
    assert!((hp(&w, idle) - 55.0).abs() < 0.01, "idle {}", hp(&w, idle));
    assert!((hp(&w, g) - 55.0).abs() < 0.01, "garrisoned {}", hp(&w, g));
}

#[test]
fn heal_rate_modifier_multiplies_all_healing() {
    let d = defs_with(|d| add_power(d, vec![Effect::HealRate { pct: 1.0 }]));
    let mut w = world(&d, 1);
    let city = building(&mut w, &d, 0, "city", v(20.0, 20.0));
    let g = unit(&mut w, &d, 0, "heavy_inf", v(5.0, 5.0));
    garrison(&mut w, g, city);
    ent_mut(&mut w, g).hp = 50.0;
    steps(&d, &mut w, secs(&d, 1.0));
    assert!((hp(&w, g) - 54.0).abs() < 0.01, "hp {}", hp(&w, g));
}

#[test]
fn supply_aura_heals_friendlies_in_radius_without_stacking() {
    let d = defs();
    let mut w = world(&d, 3);
    w.players[2].team = 0; // ally
    let _wagon = calm(&mut w, &d, 0, "supply", v(20.0, 20.0)); // radius 6, 2 hp/s
    let near = calm(&mut w, &d, 0, "heavy_inf", v(23.0, 20.0));
    let far = calm(&mut w, &d, 0, "heavy_inf", v(27.0, 20.0));
    let ally = calm(&mut w, &d, 2, "heavy_inf", v(20.0, 24.0));
    let enemy = calm(&mut w, &d, 1, "heavy_inf", v(17.0, 20.0));
    for id in [near, far, ally, enemy] {
        ent_mut(&mut w, id).hp = 50.0;
    }
    steps(&d, &mut w, secs(&d, 1.0));
    assert!((hp(&w, near) - 52.0).abs() < 0.01, "near {}", hp(&w, near));
    assert!((hp(&w, ally) - 52.0).abs() < 0.01, "ally {}", hp(&w, ally));
    assert!(approx(hp(&w, far), 50.0));
    assert!(approx(hp(&w, enemy), 50.0));
    // a second wagon covering the same unit does not double the rate
    let _wagon2 = calm(&mut w, &d, 0, "supply", v(24.0, 21.0));
    steps(&d, &mut w, secs(&d, 1.0));
    assert!((hp(&w, near) - 54.0).abs() < 0.01, "near {}", hp(&w, near));
    // the healer does not heal itself
    ent_mut(&mut w, _wagon).hp = 10.0;
    ent_mut(&mut w, _wagon2).pos = v(50.0, 50.0);
    steps(&d, &mut w, 20);
    assert!(approx(hp(&w, _wagon), 10.0));
}

#[test]
fn city_heal_only_inside_own_territory() {
    let d = defs_with(|d| add_power(d, vec![Effect::Special("city_heal".into())]));
    let mut w = world(&d, 2);
    for y in 15..25 {
        for x in 15..25 {
            let i = w.map.idx(x, y);
            w.territory.owner[i] = 0;
        }
    }
    let home = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
    let away = calm(&mut w, &d, 0, "heavy_inf", v(40.0, 40.0));
    ent_mut(&mut w, home).hp = 50.0;
    ent_mut(&mut w, away).hp = 50.0;
    steps(&d, &mut w, secs(&d, 2.0));
    assert!((hp(&w, home) - 52.0).abs() < 0.01, "home {}", hp(&w, home)); // 1 %/s of 100
    assert!(approx(hp(&w, away), 50.0));
}

#[test]
fn cavalry_regen_only_for_cavalry_out_of_combat() {
    let d = defs_with(|d| add_power(d, vec![Effect::Special("cavalry_regen".into())]));
    let mut w = world(&d, 1);
    let cav = calm(&mut w, &d, 0, "light_cav", v(20.0, 20.0)); // 120 hp
    let inf = calm(&mut w, &d, 0, "heavy_inf", v(30.0, 20.0));
    ent_mut(&mut w, cav).hp = 60.0;
    ent_mut(&mut w, inf).hp = 50.0;
    ent_mut(&mut w, inf).u_mut().since_combat = 100.0;
    // the cavalry was just in a fight: no regeneration for OUT_OF_COMBAT seconds
    ent_mut(&mut w, cav).u_mut().since_combat = 0.0;
    steps(&d, &mut w, secs(&d, 1.0));
    assert!(approx(hp(&w, cav), 60.0));
    ent_mut(&mut w, cav).u_mut().since_combat = 100.0;
    steps(&d, &mut w, secs(&d, 2.0));
    assert!((hp(&w, cav) - 61.2).abs() < 0.01, "cav {}", hp(&w, cav)); // 0.5 %/s × 120 × 2 s
    assert!(approx(hp(&w, inf), 50.0));
    // taking damage interrupts regeneration
    combat::apply_damage(&d, &mut w, cav, 1.0, None, None, AttackFx::Melee);
    let before = hp(&w, cav);
    steps(&d, &mut w, secs(&d, 2.0));
    assert!(approx(hp(&w, cav), before));
}

#[test]
fn regenerate_ability_out_of_combat() {
    let d = defs_with(|d| unit_mut(d, "heavy_inf").abilities.push(Ability::Regenerate { per_sec: 3.0 }));
    let mut w = world(&d, 1);
    let u = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
    ent_mut(&mut w, u).hp = 50.0;
    ent_mut(&mut w, u).u_mut().since_combat = 0.0; // just fought
    steps(&d, &mut w, secs(&d, 1.0));
    assert!(approx(hp(&w, u), 50.0), "in combat");
    ent_mut(&mut w, u).u_mut().since_combat = combat::OUT_OF_COMBAT;
    steps(&d, &mut w, secs(&d, 1.0));
    assert!((hp(&w, u) - 53.0).abs() < 0.01, "hp {}", hp(&w, u));
    ent_mut(&mut w, u).hp = 99.5;
    steps(&d, &mut w, secs(&d, 1.0));
    assert!(approx(hp(&w, u), 100.0), "never above max");
}

#[test]
fn rally_buffs_friendlies_in_radius_and_expires() {
    let d = defs_with(|d| {
        unit_mut(d, "heavy_inf").abilities.push(Ability::Rally { radius: 8.0, damage_pct: 0.5, duration: 10.0, cooldown: 60.0 });
    });
    let mut w = world(&d, 2);
    let leader = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
    let near = calm(&mut w, &d, 0, "heavy_inf", v(25.0, 20.0));
    let far = calm(&mut w, &d, 0, "heavy_inf", v(30.0, 20.0));
    let enemy = calm(&mut w, &d, 1, "heavy_inf", v(22.0, 22.0));
    let idx = 1; // [Capture, Rally]
    combat::use_ability(&d, &mut w, leader, idx, None);
    assert_eq!(ent(&w, leader).u().buffs.len(), 1);
    assert_eq!(ent(&w, near).u().buffs.len(), 1);
    assert!(ent(&w, far).u().buffs.is_empty());
    assert!(ent(&w, enemy).u().buffs.is_empty());
    assert!(approx(ent(&w, leader).u().ability_cooldown, 60.0));
    assert!(approx(combat::damage_against(&d, &w, ent(&w, near), ent(&w, enemy)), 15.0));

    // on cooldown: nothing happens
    ent_mut(&mut w, far).pos = v(21.0, 20.0);
    combat::use_ability(&d, &mut w, leader, idx, None);
    assert!(ent(&w, far).u().buffs.is_empty());

    steps(&d, &mut w, secs(&d, 10.0));
    assert!(ent(&w, near).u().buffs.is_empty(), "expired");
    assert!(approx(combat::damage_against(&d, &w, ent(&w, near), ent(&w, enemy)), 10.0));
    steps(&d, &mut w, secs(&d, 50.0));
    assert!(approx(ent(&w, leader).u().ability_cooldown, 0.0));

    // re-applying refreshes instead of stacking
    combat::use_ability(&d, &mut w, leader, idx, None);
    steps(&d, &mut w, secs(&d, 4.0));
    ent_mut(&mut w, leader).u_mut().ability_cooldown = 0.0;
    combat::use_ability(&d, &mut w, leader, idx, None);
    let b = &ent(&w, near).u().buffs;
    assert_eq!(b.len(), 1);
    assert!(approx(b[0].remaining, 10.0));
}

#[test]
fn forced_march_and_entrench_buff_speed_and_armor() {
    let d = defs_with(|d| {
        let u = unit_mut(d, "heavy_inf");
        u.abilities = vec![
            Ability::ForcedMarch { radius: 6.0, speed_pct: 0.5, duration: 5.0, cooldown: 30.0 },
            Ability::Entrench { radius: 6.0, armor_add: 0.3, duration: 5.0, cooldown: 30.0 },
        ];
    });
    let mut w = world(&d, 2);
    let a = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
    let b = calm(&mut w, &d, 0, "heavy_inf", v(22.0, 20.0));
    combat::use_ability(&d, &mut w, a, 0, None);
    assert!(approx(w.unit_stat(&d, ent(&w, b), UnitStat::Speed), 3.0));
    let c = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 22.0));
    combat::use_ability(&d, &mut w, c, 1, None);
    assert!(approx(w.armor(&d, ent(&w, b)), 0.3));
    assert!(approx(w.armor(&d, ent(&w, a)), 0.3));
}

#[test]
fn passive_and_invalid_abilities_do_nothing() {
    let d = defs();
    let mut w = world(&d, 1);
    let a = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
    combat::use_ability(&d, &mut w, a, 0, None); // Capture is passive
    combat::use_ability(&d, &mut w, a, 7, None); // out of range index
    assert_eq!(ent(&w, a).u().ability_cooldown, 0.0);
    assert!(ent(&w, a).u().buffs.is_empty());
}

#[test]
fn sabotage_disables_nearest_enemy_building() {
    let d = defs_with(|d| unit_mut(d, "scout").abilities = vec![Ability::Sabotage { duration: 20.0, cooldown: 30.0 }]);
    let mut w = world(&d, 2);
    let spy = unit(&mut w, &d, 0, "scout", v(27.0, 30.5));
    let barracks = building(&mut w, &d, 1, "barracks", v(30.5, 30.5)); // tiles 29..32
    let farm = building(&mut w, &d, 1, "farm", v(30.5, 36.5));
    let own = building(&mut w, &d, 0, "farm", v(25.5, 30.5));

    // nothing near the chosen point: no effect, no cooldown
    combat::use_ability(&d, &mut w, spy, 0, Some(v(10.0, 10.0)));
    assert_eq!(ent(&w, spy).u().ability_cooldown, 0.0);

    combat::use_ability(&d, &mut w, spy, 0, Some(v(29.5, 30.5)));
    assert!(approx(ent(&w, barracks).b().disabled, 20.0));
    assert_eq!(ent(&w, farm).b().disabled, 0.0);
    assert_eq!(ent(&w, own).b().disabled, 0.0);
    assert!(approx(ent(&w, spy).u().ability_cooldown, 30.0));
    steps(&d, &mut w, secs(&d, 5.0));
    assert!((ent(&w, barracks).b().disabled - 15.0).abs() < 0.01);
    steps(&d, &mut w, secs(&d, 20.0));
    assert_eq!(ent(&w, barracks).b().disabled, 0.0);
}

#[test]
fn timers_tick_each_step() {
    let d = defs();
    let mut w = world(&d, 1);
    let a = calm(&mut w, &d, 0, "heavy_inf", v(20.0, 20.0));
    {
        let e = ent_mut(&mut w, a);
        e.attack_cooldown = 1.0;
        let u = e.u_mut();
        u.ability_cooldown = 2.0;
        u.since_combat = 0.0;
        u.buffs.push(Buff { damage_pct: 0.1, speed_pct: 0.0, armor_add: 0.0, remaining: 0.5 });
    }
    steps(&d, &mut w, secs(&d, 1.0));
    let e = ent(&w, a);
    assert!(e.attack_cooldown.abs() < 1e-3);
    assert!(approx(e.u().ability_cooldown, 1.0));
    assert!(approx(e.u().since_combat, 1.0));
    assert!(e.u().buffs.is_empty());
}

/// A mixed skirmish: two armies (melee, ranged, cavalry, siege), towers and a
/// city, interleaved so melee contact happens without movement.
fn battle(d: &Defs) -> World {
    let mut w = World::new_flat(d, 96, 96, 2);
    let lines = ["heavy_inf", "ranged_inf", "light_cav", "siege", "worker"];
    for i in 0..60 {
        let line = lines[i % lines.len()];
        let x = 30.0 + (i % 10) as f32 * 1.1;
        let y = 30.0 + (i / 10) as f32 * 1.1;
        let owner = (i % 2) as PlayerId;
        let id = unit(&mut w, d, owner, line, Vec2::new(x + owner as f32 * 0.55, y));
        if line == "worker" {
            set_stance(&mut w, id, Stance::Aggressive);
        }
    }
    building(&mut w, d, 0, "tower", Vec2::new(26.0, 33.0));
    building(&mut w, d, 1, "tower", Vec2::new(46.0, 33.0));
    let city = building(&mut w, d, 1, "city", Vec2::new(36.0, 42.0));
    ent_mut(&mut w, city).hp = 300.0;
    let cap = unit(&mut w, d, 0, "heavy_inf", Vec2::new(33.6, 42.0));
    set_order(&mut w, cap, Order::Capture { target: city });
    w
}

fn fingerprint(w: &World) -> String {
    let ents: Vec<_> = w.entities.iter().map(|e| (e.id, e.owner, e.hp.to_bits(), e.target, e.attack_cooldown.to_bits())).collect();
    let projs: Vec<_> = w.projectiles.iter().map(|p| (p.source, p.pos.x.to_bits(), p.pos.y.to_bits())).collect();
    let res: Vec<_> = w.players.iter().map(|p| (p.res.gold.to_bits(), p.stats.units_killed, p.city_count)).collect();
    format!("{ents:?}|{projs:?}|{res:?}|{}", w.events.len())
}

#[test]
fn combat_is_deterministic_across_runs_and_thread_counts() {
    let d = defs();
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let mut w = battle(&d);
            let mut prints = Vec::new();
            for t in 0..400 {
                step(&d, &mut w);
                if t % 50 == 0 {
                    prints.push(fingerprint(&w));
                }
            }
            prints.push(fingerprint(&w));
            (prints, w)
        })
    };
    let (a, wa) = run(1);
    let (b, _) = run(4);
    let (c, _) = run(4);
    assert_eq!(a, b);
    assert_eq!(b, c);
    // the battle actually happened
    let killed: u32 = wa.players.iter().map(|p| p.stats.units_killed).sum();
    assert!(killed > 0, "some units died");
    assert!(wa.events.iter().any(|e| matches!(e, GameEvent::Attack { fx: AttackFx::Shell, .. })));
}

/// Sustained cost: the same 8-player, 1600-unit layout, but nothing can die, so
/// every tick has full armies acquiring, firing volleys and flying projectiles,
/// plus a quarter of the units idling far from any enemy (scan cost only).
/// Run with `cargo test --release -p sovereign-sim --test combat_support -- --ignored combat_perf --nocapture`.
#[test]
#[ignore]
fn combat_perf_steady_state() {
    let d = defs_with(|d| {
        for line in ["heavy_inf", "ranged_inf", "light_cav", "siege", "worker"] {
            unit_mut(d, line).hp = 1.0e9;
        }
        for b in ["city", "tower"] {
            building_mut(d, b).hp = 1.0e9;
        }
    });
    let mut w = World::new_flat(&d, 288, 288, 8);
    let lines = ["heavy_inf", "ranged_inf", "light_cav", "siege", "worker"];
    for p in 0..8u8 {
        let pair = (p / 2) as f32;
        let cx = 40.0 + (pair % 2.0) * 130.0;
        let cy = 60.0 + (pair / 2.0).floor() * 130.0;
        let side = if p % 2 == 0 { -1.0 } else { 1.0 };
        building(&mut w, &d, p, "city", Vec2::new(cx + side * 30.0, cy));
        for k in 0..4 {
            building(&mut w, &d, p, "tower", Vec2::new(cx + side * 22.0, cy - 12.0 + k as f32 * 8.0));
        }
        for i in 0..200 {
            let line = lines[i % lines.len()];
            let id = if i < 150 {
                let x = cx - 10.0 + (i % 20) as f32 * 1.0 + (p % 2) as f32 * 0.5;
                let y = cy - 5.0 + (i / 20) as f32 * 1.0;
                unit(&mut w, &d, p, line, Vec2::new(x, y))
            } else {
                // idle reserve behind the lines, out of sight of every enemy
                let x = cx + side * 45.0 + (i % 10) as f32 * 1.2;
                let y = cy - 30.0 + ((i - 150) / 10) as f32 * 1.2;
                unit(&mut w, &d, p, line, Vec2::new(x, y))
            };
            set_stance(&mut w, id, Stance::Aggressive);
        }
    }
    let start = w.entities.len();
    let n = 400;
    let (mut worst, mut total) = (0.0f64, 0.0f64);
    let mut attacks = 0usize;
    for _ in 0..n {
        w.tick += 1;
        w.time += w.dt(&d);
        w.rebuild_spatial(&d);
        let t = std::time::Instant::now();
        combat::update(&d, &mut w);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        worst = worst.max(ms);
        total += ms;
        w.cleanup_dead(&d);
        attacks += count_events(&w, |e| matches!(e, GameEvent::Attack { .. }));
        w.events.clear();
    }
    eprintln!(
        "steady combat::update avg {:.3} ms, worst {:.3} ms; entities {} -> {}, attacks/s {:.0}",
        total / n as f64,
        worst,
        start,
        w.entities.len(),
        attacks as f64 * d.rules.ticks_per_second as f64 / n as f64
    );
    assert_eq!(w.entities.len(), start, "nothing can die");
    assert!(attacks > 1000, "the fight is ongoing: {attacks} attacks");
}

/// Rough cost check (run with `cargo test --release -- --ignored combat_perf`).
#[test]
#[ignore]
fn combat_perf_1600_units_8_players() {
    let d = defs();
    let mut w = World::new_flat(&d, 288, 288, 8);
    let lines = ["heavy_inf", "ranged_inf", "light_cav", "siege", "worker"];
    for p in 0..8u8 {
        // players fight in pairs; each pair's armies are fully interleaved
        let pair = (p / 2) as f32;
        let cx = 40.0 + (pair % 2.0) * 130.0;
        let cy = 60.0 + (pair / 2.0).floor() * 130.0;
        let side = if p % 2 == 0 { -1.0 } else { 1.0 };
        building(&mut w, &d, p, "city", Vec2::new(cx + side * 30.0, cy));
        for k in 0..4 {
            building(&mut w, &d, p, "tower", Vec2::new(cx + side * 22.0, cy - 12.0 + k as f32 * 8.0));
        }
        for i in 0..200 {
            let line = lines[i % lines.len()];
            let x = cx - 10.0 + (i % 20) as f32 * 1.0 + (p % 2) as f32 * 0.5;
            let y = cy - 5.0 + (i / 20) as f32 * 1.0;
            let id = unit(&mut w, &d, p, line, Vec2::new(x, y));
            set_stance(&mut w, id, Stance::Aggressive);
        }
    }
    let start_units = w.entities.len();
    let n = 400;
    let mut worst = 0.0f64;
    let mut total = 0.0f64;
    for _ in 0..n {
        w.tick += 1;
        w.time += w.dt(&d);
        w.rebuild_spatial(&d);
        let t = std::time::Instant::now();
        combat::update(&d, &mut w);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        worst = worst.max(ms);
        total += ms;
        w.cleanup_dead(&d);
        w.events.clear();
    }
    eprintln!(
        "combat::update avg {:.3} ms, worst {:.3} ms; entities {} -> {}, projectiles {}",
        total / n as f64,
        worst,
        start_units,
        w.entities.len(),
        w.projectiles.len()
    );
    assert!(w.entities.len() < start_units, "the brawl killed units");
}
