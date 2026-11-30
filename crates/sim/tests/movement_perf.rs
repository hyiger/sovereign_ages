//! Performance smoke test for pathfinding + movement + behaviour at full scale
//! (288×288 map, 8 players, 1600 units). Ignored by default; run with
//! `cargo test -p sovereign-sim --release --test movement_perf -- --ignored --nocapture`.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{behavior, commands, movement};
use std::sync::Arc;
use std::time::Instant;

fn line_unit(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap().idx()][0]
}

fn rough_world(d: &Defs) -> World {
    let n = 288;
    let mut w = World::new_flat(d, n, n, 8);
    let mut s: u32 = 7;
    let mut rnd = move || {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        s >> 8
    };
    // lakes, mountain ridges and forest blobs
    for _ in 0..40 {
        let cx = (rnd() % n) as i32;
        let cy = (rnd() % n) as i32;
        let r = 3 + (rnd() % 9) as i32;
        let kind = rnd() % 3;
        for y in (cy - r)..=(cy + r) {
            for x in (cx - r)..=(cx + r) {
                if !w.map.in_bounds(x, y) || (x - cx) * (x - cx) + (y - cy) * (y - cy) > r * r {
                    continue;
                }
                match kind {
                    0 => w.map.tile_mut(x, y).terrain = Terrain::ShallowWater,
                    1 => w.map.tile_mut(x, y).terrain = Terrain::Mountain,
                    _ => w.map.tile_mut(x, y).forest = 2,
                }
            }
        }
    }
    w
}

#[test]
#[ignore]
fn full_scale_movement_budget() {
    let d = Arc::new(sovereign_sim::data::load_embedded());
    let mut w = rough_world(&d);
    let lines = ["heavy_inf", "ranged_inf", "light_cav", "worker", "siege"];
    let mut per_player: Vec<Vec<EntityId>> = vec![Vec::new(); 8];
    for p in 0..8u8 {
        let base = Vec2::new(30.0 + (p % 4) as f32 * 70.0, 40.0 + (p / 4) as f32 * 200.0);
        for i in 0..200 {
            let ut = line_unit(&d, lines[i % lines.len()]);
            let pos = base + Vec2::new((i % 20) as f32 * 0.9, (i / 20) as f32 * 0.9);
            per_player[p as usize].push(w.spawn_unit(&d, p, ut, pos));
        }
    }
    let mut worst = 0.0f64;
    let mut total = 0.0f64;
    let mut burst = 0.0f64;
    let ticks = 600;
    for t in 0..ticks {
        if t % 200 == 0 {
            // every army gets a long cross-map order at once (worst case burst of requests)
            for p in 0..8usize {
                let target = Vec2::new(250.0 - (p % 4) as f32 * 60.0, 250.0 - (p / 4) as f32 * 200.0);
                let units = per_player[p].clone();
                commands::apply(&d, &mut w, p as PlayerId, &Command::Move { units, target, queue: false, attack_move: p % 2 == 0 }).unwrap();
            }
        }
        w.tick += 1;
        w.rebuild_spatial(&d);
        let t0 = Instant::now();
        behavior::update(&d, &mut w);
        movement::update(&d, &mut w);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if t % 200 == 0 {
            burst = burst.max(ms);
        }
        worst = worst.max(ms);
        total += ms;
    }
    let moving = w.entities.iter().filter(|e| e.unit.as_ref().map_or(false, |u| u.path_goal.is_some())).count();
    println!("behavior+movement: avg {:.3} ms, worst {:.3} ms, order-burst tick {:.3} ms, still moving {moving}", total / ticks as f64, worst, burst);
}
