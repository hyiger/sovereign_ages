//! Throughput check for production + economy at full scale (8 players,
//! ~1600 units, 288×288). Run with `cargo test -p sovereign-sim --test economy_perf -- --ignored --nocapture`.

use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production};
use std::time::Instant;

fn bt(d: &Defs, id: &str) -> BuildingTypeId {
    d.building_id(id).unwrap()
}

#[test]
#[ignore]
fn production_and_economy_at_scale() {
    let d = sovereign_sim::data::load_embedded();
    let mut w = World::new_flat(&d, 288, 288, 8);
    let worker = d.line_tiers[d.line_id("worker").unwrap().idx()][0];
    let scholar = d.line_tiers[d.line_id("scholar").unwrap().idx()][0];
    let caravan = d.line_tiers[d.line_id("caravan").unwrap().idx()][0];
    let soldier = d.line_tiers[d.line_id("heavy_inf").unwrap().idx()][0];
    let farm_bt = bt(&d, "farm");
    let camp_bt = bt(&d, "lumber_camp");
    let mut rare_tiles = Vec::new();
    for p in 0..8u8 {
        let ox = (p as i32 % 4) * 72 + 6;
        let oy = (p as i32 / 4) * 144 + 6;
        w.players[p as usize].res = Res::splat(1.0e6);
        w.players[p as usize].mods.pop_cap = 1000;
        let city = w.spawn_building(&d, p, bt(&d, "city"), IVec2::new(ox + 20, oy + 20), true);
        let barracks = w.spawn_building(&d, p, bt(&d, "barracks"), IVec2::new(ox + 30, oy + 20), true);
        let academy = w.spawn_building(&d, p, bt(&d, "academy"), IVec2::new(ox + 30, oy + 30), true);
        for y in 0..12 {
            w.map.tile_mut(ox + 50, oy + y).forest = 2;
        }
        let rt = IVec2::new(ox + 5, oy + 60);
        w.map.tile_mut(rt.x, rt.y).deposit = Some(DepositKind::Rare(0));
        rare_tiles.push(rt);
        let mut gather_buildings = Vec::new();
        for i in 0..10 {
            let (b, o) = if i < 8 { (farm_bt, IVec2::new(ox + 4 * i, oy + 40)) } else { (camp_bt, IVec2::new(ox + 46, oy + 2 + 5 * (i - 8))) };
            gather_buildings.push(w.spawn_building(&d, p, b, o, true));
        }
        // 150 workers spread over the gather buildings, 10 scholars, 10 caravans, 30 soldiers
        for k in 0..150 {
            let b = gather_buildings[k % gather_buildings.len()];
            let bp = w.entities.get(b).unwrap().pos;
            let id = w.spawn_unit(&d, p, worker, bp + Vec2::new(-2.0, (k % 3) as f32 - 1.0));
            w.entities.get_mut(id).unwrap().u_mut().order = Order::Gather { building: b };
            economy::join_workers(&d, &mut w, id, b);
        }
        for _ in 0..10 {
            let ap = w.entities.get(academy).unwrap().pos;
            let id = w.spawn_unit(&d, p, scholar, ap + Vec2::new(-2.0, 0.0));
            w.entities.get_mut(id).unwrap().u_mut().order = Order::Gather { building: academy };
            economy::join_workers(&d, &mut w, id, academy);
        }
        for _ in 0..10 {
            let id = w.spawn_unit(&d, p, caravan, Map::center(rt) + Vec2::new(1.0, 0.0));
            w.entities.get_mut(id).unwrap().u_mut().order = Order::WorkRare { tile: rt };
        }
        for k in 0..30 {
            w.spawn_unit(&d, p, soldier, Vec2::new((ox + 10 + k) as f32, (oy + 70) as f32));
        }
        let wl = d.line_id("worker").unwrap();
        production::queue_train(&d, &mut w, p, city, wl, 5).unwrap();
        let hl = d.line_id("heavy_inf").unwrap();
        production::queue_train(&d, &mut w, p, barracks, hl, 5).unwrap();
    }
    w.refresh_mods(&d);
    w.rebuild_spatial(&d);
    println!("entities: {}", w.entities.len());
    let n = 400;
    let (mut tp, mut te) = (0.0f64, 0.0f64);
    for _ in 0..n {
        let t0 = Instant::now();
        production::update(&d, &mut w);
        let t1 = Instant::now();
        economy::update(&d, &mut w);
        let t2 = Instant::now();
        tp += (t1 - t0).as_secs_f64();
        te += (t2 - t1).as_secs_f64();
        w.refresh_mods(&d);
    }
    let (mp, me) = (tp * 1000.0 / n as f64, te * 1000.0 / n as f64);
    println!("production {mp:.3} ms/tick, economy {me:.3} ms/tick");
    // find_gather_building for 200 idle workers
    let ids: Vec<EntityId> = w.entities.iter().filter(|e| e.unit_type() == Some(worker)).map(|e| e.id).take(200).collect();
    let t0 = Instant::now();
    let mut found = 0;
    for id in &ids {
        let p = w.entities.get(*id).unwrap().pos;
        found += economy::find_gather_building(&d, &w, *id, p).is_some() as u32;
    }
    println!("find_gather_building x200: {:.3} ms ({found} found)", t0.elapsed().as_secs_f64() * 1000.0);
    assert!(w.players.iter().all(|p| p.res.food > 0.0));
    assert!(mp < 5.0 && me < 5.0, "budget exceeded");
}
