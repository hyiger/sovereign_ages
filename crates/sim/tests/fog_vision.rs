//! Fog of war: visible/explored, allies, sight modifiers, throttling, stealth.

use sovereign_sim::prelude::*;
use sovereign_sim::rng::Rng;
use sovereign_sim::systems::fog::{self, Fog, EXPLORED, UNEXPLORED, VISIBLE};
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn line_unit(d: &Defs, line: &str) -> UnitTypeId {
    d.line_tiers[d.line_id(line).unwrap_or_else(|| panic!("line {line}")).idx()][0]
}

/// Flat world with fog enabled (World::new_flat reveals the map by default).
fn fogged(d: &Defs, w: u32, h: u32, n: usize) -> World {
    let mut world = World::new_flat(d, w, h, n);
    world.setup.reveal_map = false;
    world.fog = Fog::new(w, h, n, false);
    world
}

fn t(x: i32, y: i32) -> IVec2 {
    IVec2::new(x, y)
}

#[test]
fn unit_reveals_disc_and_leaves_explored_trail() {
    let d = defs();
    let mut w = fogged(&d, 64, 64, 2);
    let scout = w.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(20.5, 20.5));
    let s = w.sight(&d, w.entities.get(scout).unwrap());
    assert!(s >= 2.0);
    fog::update(&d, &mut w);
    let k = s.floor() as i32;
    assert!(w.fog.visible(0, t(20, 20)));
    assert!(w.fog.visible(0, t(20 + k, 20)));
    assert!(w.fog.visible(0, t(20, 20 - k)));
    assert!(!w.fog.visible(0, t(20 + k + 1, 20)));
    // diagonal corner of the bounding box is outside the disc
    assert!(!w.fog.visible(0, t(20 + k, 20 + k)));
    assert_eq!(w.fog.get(0, t(60, 60)), UNEXPLORED);
    // the enemy sees nothing
    assert!(!w.fog.visible(1, t(20, 20)));
    assert_eq!(fog::visible_tile_count(&w, 1), 0);
    let count = w.fog.vis[0].iter().filter(|&&v| v == VISIBLE).count() as u32;
    assert_eq!(fog::visible_tile_count(&w, 0), count);
    assert_eq!(fog::explored_tile_count(&w, 0), count);

    let v = w.fog.version;
    assert!(v > 0);
    w.entities.get_mut(scout).unwrap().pos = Vec2::new(50.5, 50.5);
    fog::recompute(&d, &mut w);
    assert!(w.fog.version > v);
    assert_eq!(w.fog.get(0, t(20, 20)), EXPLORED);
    assert!(w.fog.explored(0, t(20, 20)));
    assert!(!w.fog.visible(0, t(20, 20)));
    assert_eq!(w.fog.get(0, t(50, 50)), VISIBLE);
    assert!(fog::explored_tile_count(&w, 0) > fog::visible_tile_count(&w, 0));
    assert!(fog::explored_frac(&w, 0) > 0.0 && fog::explored_frac(&w, 0) < 1.0);

    // nothing changed: version stays
    let v = w.fog.version;
    fog::recompute(&d, &mut w);
    assert_eq!(w.fog.version, v);

    // scouting helper points at unexplored land
    let target = fog::nearest_unexplored(&w, 0, Vec2::new(50.5, 50.5)).unwrap();
    assert_eq!(w.fog.get(0, target), UNEXPLORED);
}

#[test]
fn allies_share_vision_enemies_do_not() {
    let d = defs();
    let mut w = fogged(&d, 64, 64, 3);
    w.players[1].team = w.players[0].team;
    w.spawn_unit(&d, 1, line_unit(&d, "scout"), Vec2::new(10.5, 10.5));
    w.spawn_unit(&d, 2, line_unit(&d, "scout"), Vec2::new(50.5, 50.5));
    fog::update(&d, &mut w);
    assert!(w.fog.visible(0, t(10, 10)), "ally's vision is shared");
    assert!(w.fog.visible(1, t(10, 10)));
    assert!(!w.fog.visible(0, t(50, 50)), "enemy vision is not");
    assert!(w.fog.visible(2, t(50, 50)));
    assert!(!w.fog.visible(2, t(10, 10)));
    assert_eq!(w.fog.vis[0], w.fog.vis[1]);
}

#[test]
fn sight_modifiers() {
    let d = defs();
    let mut w = fogged(&d, 96, 96, 2);
    // garrisoned units see nothing
    let city_bt = d.building_id("city").unwrap();
    let fp = d.building(city_bt).footprint;
    let found = w.spawn_building(&d, 0, city_bt, Map::footprint_origin(Vec2::new(20.0, 20.0), fp), false);
    let g = w.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(70.5, 20.5));
    w.entities.get_mut(g).unwrap().u_mut().garrisoned_in = Some(found);
    // hills give +2
    let inf = line_unit(&d, "heavy_inf");
    let hill = w.spawn_unit(&d, 0, inf, Vec2::new(20.5, 70.5));
    w.map.tile_mut(20, 70).terrain = Terrain::Hills;
    let flat = w.spawn_unit(&d, 0, inf, Vec2::new(70.5, 70.5));
    fog::update(&d, &mut w);

    // foundation sees exactly 3
    let c = Map::tile_of(w.entities.get(found).unwrap().pos);
    assert!(w.fog.visible(0, c + t(3, 0)));
    assert!(!w.fog.visible(0, c + t(4, 0)));
    assert_eq!(fog::entity_sight(&d, &w, w.entities.get(found).unwrap()), fog::FOUNDATION_SIGHT);
    // garrisoned
    assert!(!w.fog.visible(0, t(70, 20)));
    assert_eq!(fog::entity_sight(&d, &w, w.entities.get(g).unwrap()), 0.0);
    // hills vs flat
    let s = w.sight(&d, w.entities.get(flat).unwrap());
    let k = s.floor() as i32;
    assert!(w.fog.visible(0, t(70 + k, 70)));
    assert!(!w.fog.visible(0, t(70 + k + 1, 70)));
    let kh = (s + 2.0).floor() as i32;
    assert!(w.fog.visible(0, t(20 + kh, 70)));
    assert!(!w.fog.visible(0, t(20 + kh + 1, 70)));
    assert_eq!(fog::entity_sight(&d, &w, w.entities.get(hill).unwrap()), s + 2.0);
}

#[test]
fn caravan_vision_special() {
    let d = defs();
    let mut w = fogged(&d, 128, 64, 2);
    let car_ut = line_unit(&d, "caravan");
    let city_bt = d.building_id("city").unwrap();
    let fp = d.building(city_bt).footprint;
    let a = w.spawn_building(&d, 0, city_bt, Map::footprint_origin(Vec2::new(10.0, 32.0), fp), true);
    let b = w.spawn_building(&d, 0, city_bt, Map::footprint_origin(Vec2::new(118.0, 32.0), fp), true);
    let car = w.spawn_unit(&d, 0, car_ut, Vec2::new(40.5, 10.5));
    w.entities.get_mut(car).unwrap().u_mut().order = Order::Trade { from: a, to: b, to_dest: true };
    let base = fog::entity_sight(&d, &w, w.entities.get(car).unwrap());
    fog::update(&d, &mut w);
    let mid = t(64, 32);
    assert!(!w.fog.visible(0, mid), "route not revealed without the special");
    let k = base.floor() as i32;
    assert!(!w.fog.visible(0, t(40 + k + 1, 10)));

    w.players[0].mods.specials.push("caravan_vision".into());
    let boosted = fog::entity_sight(&d, &w, w.entities.get(car).unwrap());
    assert!((boosted - base * 1.5).abs() < 1e-4);
    fog::recompute(&d, &mut w);
    assert!(w.fog.visible(0, mid), "trade route revealed");
    let kb = boosted.floor() as i32;
    assert!(w.fog.visible(0, t(40 + kb, 10)));
    // other units are unaffected
    let inf = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(5.5, 5.5));
    assert_eq!(fog::entity_sight(&d, &w, w.entities.get(inf).unwrap()), w.sight(&d, w.entities.get(inf).unwrap()));
}

#[test]
fn throttle_and_reveal_all() {
    let d = defs();
    let mut w = fogged(&d, 64, 64, 2);
    let scout = w.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(10.5, 10.5));
    fog::update(&d, &mut w);
    assert!(w.fog.visible(0, t(10, 10)));
    w.tick = 1;
    w.entities.get_mut(scout).unwrap().pos = Vec2::new(50.5, 50.5);
    fog::update(&d, &mut w);
    assert!(w.fog.visible(0, t(10, 10)), "throttled: not yet recomputed");
    let n = (d.rules.fog_interval / w.dt(&d)).ceil() as usize;
    for _ in 0..n {
        fog::update(&d, &mut w);
    }
    assert!(!w.fog.visible(0, t(10, 10)));
    assert!(w.fog.visible(0, t(50, 50)));

    // reveal_all short-circuits
    let mut r = World::new_flat(&d, 32, 32, 2);
    assert!(r.fog.reveal_all);
    r.spawn_unit(&d, 0, line_unit(&d, "scout"), Vec2::new(5.5, 5.5));
    fog::update(&d, &mut r);
    assert_eq!(r.fog.version, 0);
    assert!(r.fog.visible(1, t(30, 30)));
    assert_eq!(fog::visible_tile_count(&r, 1), 32 * 32);
    assert!(fog::nearest_unexplored(&r, 0, Vec2::ZERO).is_none());
}

#[test]
fn entity_visibility_and_buildings() {
    let d = defs();
    let mut w = fogged(&d, 64, 64, 2);
    let me = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(10.5, 10.5));
    let near = w.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(12.5, 10.5));
    let far = w.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(50.5, 50.5));
    let s = w.sight(&d, w.entities.get(me).unwrap());
    let city_bt = d.building_id("city").unwrap();
    // an enemy city whose footprint edge (not centre) is in sight
    let fp = d.building(city_bt).footprint;
    let edge_x = 10 + s.floor() as i32;
    let city = w.spawn_building(&d, 1, city_bt, IVec2::new(edge_x, 9), true);
    fog::update(&d, &mut w);
    let e = |id| w.entities.get(id).unwrap();
    assert!(fog::is_entity_visible(&d, &w, 0, e(me)));
    assert!(fog::is_entity_visible(&d, &w, 0, e(near)));
    assert!(!fog::is_entity_visible(&d, &w, 0, e(far)));
    assert!(fog::is_entity_visible(&d, &w, 1, e(far)), "own units are always visible");
    assert!(fog::is_entity_visible(&d, &w, 1, e(me)) == w.fog.visible(1, t(10, 10)));
    let cpos = e(city).pos;
    assert!(!w.fog.visible_pos(0, cpos), "centre is out of sight (footprint {fp:?})");
    assert!(fog::is_entity_visible(&d, &w, 0, e(city)), "any visible footprint tile reveals a building");

    // garrisoned enemies are hidden
    w.entities.get_mut(near).unwrap().u_mut().garrisoned_in = Some(city);
    assert!(!fog::is_entity_visible(&d, &w, 0, w.entities.get(near).unwrap()));
}

fn stealth_defs() -> (Arc<Defs>, UnitTypeId, UnitTypeId, f32) {
    let mut d = sovereign_sim::data::load_embedded();
    let sneaky = line_unit(&d, "scout");
    let det = line_unit(&d, "ranged_inf");
    let r = 6.0;
    d.units[sneaky.idx()].abilities.push(Ability::Stealth);
    d.units[det.idx()].abilities.push(Ability::Detector { radius: r });
    (Arc::new(d), sneaky, det, r)
}

#[test]
fn stealth_and_detectors() {
    let (d, sneaky, det, r) = stealth_defs();
    let mut w = fogged(&d, 64, 64, 3);
    w.players[2].team = w.players[0].team; // P2 is P0's ally
    let watcher = w.spawn_unit(&d, 0, line_unit(&d, "heavy_inf"), Vec2::new(30.5, 30.5));
    let spy = w.spawn_unit(&d, 1, sneaky, Vec2::new(32.5, 30.5));
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 10.0;
    w.rebuild_spatial(&d);
    fog::update(&d, &mut w);
    let _ = watcher;
    assert!(w.fog.visible_pos(0, Vec2::new(32.5, 30.5)));
    let vis = |w: &World| fog::is_entity_visible(&d, w, 0, w.entities.get(spy).unwrap());
    assert!(!vis(&w), "stealthed unit on a visible tile is hidden");
    assert!(fog::is_entity_visible(&d, &w, 1, w.entities.get(spy).unwrap()), "owner sees it");

    // recently in combat: revealed
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 1.0;
    assert!(vis(&w));
    w.entities.get_mut(spy).unwrap().u_mut().since_combat = 10.0;

    // enemy-of-viewer detector does not help
    let d1 = w.spawn_unit(&d, 1, det, Vec2::new(33.5, 30.5));
    w.rebuild_spatial(&d);
    assert!(!vis(&w));
    // own detector in range
    w.entities.get_mut(d1).unwrap().owner = 0;
    w.rebuild_spatial(&d);
    assert!(vis(&w));
    // out of range
    w.entities.get_mut(d1).unwrap().pos = Vec2::new(32.5 + r + 1.0, 30.5);
    w.rebuild_spatial(&d);
    assert!(!vis(&w));
    // allied detector in range
    {
        let e = w.entities.get_mut(d1).unwrap();
        e.owner = 2;
        e.pos = Vec2::new(32.5, 30.5 + r - 0.5);
    }
    w.rebuild_spatial(&d);
    assert!(vis(&w));
    // detected even outside the viewer's normal vision
    w.entities.get_mut(spy).unwrap().pos = Vec2::new(5.5, 60.5);
    w.entities.get_mut(d1).unwrap().pos = Vec2::new(7.5, 60.5);
    w.rebuild_spatial(&d);
    fog::recompute(&d, &mut w);
    assert!(vis(&w));
    // non-stealth units are unaffected by detectors
    let plain = w.spawn_unit(&d, 1, line_unit(&d, "heavy_inf"), Vec2::new(31.5, 31.5));
    assert!(fog::is_entity_visible(&d, &w, 0, w.entities.get(plain).unwrap()));
}

/// Naive reference: tile visible iff within the (quantized) sight disc of a friendly eye.
fn reference_visible(d: &Defs, w: &World, player: PlayerId) -> Vec<bool> {
    let (mw, mh) = (w.map.w as i32, w.map.h as i32);
    let mut out = vec![false; (mw * mh) as usize];
    for e in w.entities.iter() {
        if e.owner == NEUTRAL || !w.is_friendly(player, e.owner) {
            continue;
        }
        let r = fog::entity_sight(d, w, e);
        if r <= 0.0 {
            continue;
        }
        let r = (r * 4.0).round() / 4.0;
        let c = Map::tile_of(e.pos);
        let n = r.ceil() as i32;
        for dy in -n..=n {
            for dx in -n..=n {
                let (x, y) = (c.x + dx, c.y + dy);
                if x >= 0 && y >= 0 && x < mw && y < mh && ((dx * dx + dy * dy) as f32) <= r * r {
                    out[(y * mw + x) as usize] = true;
                }
            }
        }
    }
    out
}

fn random_army(d: &Defs, w: &mut World, rng: &mut Rng, n: usize) {
    let lines = ["worker", "scout", "heavy_inf", "ranged_inf", "light_cav", "caravan"];
    let np = w.players.len() as u32;
    for _ in 0..n {
        let ut = line_unit(d, lines[rng.below(lines.len() as u32) as usize]);
        let p = Vec2::new(rng.range_f32(0.0, w.map.w as f32), rng.range_f32(0.0, w.map.h as f32));
        w.spawn_unit(d, rng.below(np) as PlayerId, ut, p);
    }
    for _ in 0..n / 10 {
        let b = d.building_id(["city", "tower", "farm", "barracks"][rng.below(4) as usize]).unwrap();
        let fp = d.building(b).footprint;
        let o = IVec2::new(rng.below(w.map.w - fp.0 as u32) as i32, rng.below(w.map.h - fp.1 as u32) as i32);
        w.spawn_building(d, rng.below(np) as PlayerId, b, o, rng.below(3) != 0);
    }
}

#[test]
fn parallel_fog_matches_reference_and_is_deterministic() {
    let d = defs();
    let mut w = fogged(&d, 128, 96, 6);
    w.players[3].team = w.players[1].team;
    w.players[5].team = w.players[1].team;
    for x in 0..128 {
        for y in 40..44 {
            w.map.tile_mut(x, y).terrain = Terrain::Hills;
        }
    }
    let mut rng = Rng::new(77);
    random_army(&d, &mut w, &mut rng, 300);
    let mut w2 = w.clone();
    fog::update(&d, &mut w);
    fog::update(&d, &mut w2);
    assert_eq!(w.fog.vis, w2.fog.vis);
    for p in 0..6u8 {
        let want = reference_visible(&d, &w, p);
        let got: Vec<bool> = w.fog.vis[p as usize].iter().map(|&v| v == VISIBLE).collect();
        assert_eq!(got, want, "player {p}");
    }
    // move everything and recompute: explored = union of both snapshots
    let before: Vec<Vec<u8>> = w.fog.vis.clone();
    for e in w.entities.iter_mut() {
        if e.is_unit() {
            e.pos = Vec2::new((e.pos.x + 17.0) % 128.0, e.pos.y);
        }
    }
    fog::recompute(&d, &mut w);
    for (p, prev) in before.iter().enumerate() {
        let now = reference_visible(&d, &w, p as u8);
        for (i, (&got, &old)) in w.fog.vis[p].iter().zip(prev.iter()).enumerate() {
            let want = if now[i] {
                VISIBLE
            } else if old != UNEXPLORED {
                EXPLORED
            } else {
                UNEXPLORED
            };
            assert_eq!(got, want);
        }
    }
}

#[test]
fn fog_performance_huge_map() {
    let d = defs();
    let mut w = fogged(&d, 288, 288, 8);
    let mut rng = Rng::new(3);
    random_army(&d, &mut w, &mut rng, 1600);
    fog::recompute(&d, &mut w);
    let t0 = std::time::Instant::now();
    let n = 5;
    for _ in 0..n {
        fog::recompute(&d, &mut w);
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("fog recompute 288x288, 8 players, ~1760 entities: {ms:.2} ms");
    assert!(ms < 250.0, "fog too slow: {ms} ms");
}

#[test]
fn match_start_computes_fog() {
    let d = defs();
    let mut g = sovereign_sim::game::quick_game(d.clone(), 2);
    assert!(!g.world.fog.reveal_all);
    for p in 0..2u8 {
        let cap = g.world.players[p as usize].capital.unwrap();
        let c = g.world.entities.get(cap).unwrap().pos;
        assert!(g.world.fog.visible_pos(p, c));
        assert!(fog::visible_tile_count(&g.world, p) > 0);
    }
    let other = g.world.entities.get(g.world.players[1].capital.unwrap()).unwrap().pos;
    assert!(!g.world.fog.visible_pos(0, other), "enemy capital starts hidden");
    g.run_ticks(100);
    assert!(fog::visible_tile_count(&g.world, 0) > 0);
}
