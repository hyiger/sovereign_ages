//! Territory ownership: influence, multipliers, tie rules, throttling, frac.

use sovereign_sim::prelude::*;
use sovereign_sim::rng::Rng;
use sovereign_sim::systems::territory::{self, influence_radius, owner_at};
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn bt(d: &Defs, id: &str) -> BuildingTypeId {
    d.building_id(id).unwrap_or_else(|| panic!("building {id}"))
}

/// Spawn a constructed building so that its centre is as close as possible to `c`.
fn place(w: &mut World, d: &Defs, owner: PlayerId, id: &str, c: Vec2) -> EntityId {
    let b = bt(d, id);
    let origin = Map::footprint_origin(c, d.building(b).footprint);
    w.spawn_building(d, owner, b, origin, true)
}

fn pos(w: &World, id: EntityId) -> Vec2 {
    w.entities.get(id).unwrap().pos
}

fn tile_center(x: i32, y: i32) -> Vec2 {
    Vec2::new(x as f32 + 0.5, y as f32 + 0.5)
}

/// Independent reference implementation of the ownership rules.
fn reference(d: &Defs, w: &World, prev: &[PlayerId]) -> Vec<PlayerId> {
    struct S {
        p: Vec2,
        r: f32,
        m: f32,
        o: usize,
    }
    let mut src = Vec::new();
    for e in w.entities.iter() {
        let Some(b) = e.building_type() else { continue };
        if e.dead || e.owner == NEUTRAL || !e.is_constructed() {
            continue;
        }
        let bd = d.building(b);
        let mut r = w.building_type_stat(d, e.owner, b, BuildingStat::Influence);
        if r <= 0.0 {
            continue;
        }
        if bd.category == BuildingCategory::Defense && w.players[e.owner as usize].mods.has_special("border_forts") {
            r *= 1.5;
        }
        src.push(S { p: e.pos, r, m: if bd.is_city { 1.5 } else { 1.0 }, o: e.owner as usize });
    }
    let (mw, mh) = (w.map.w as i32, w.map.h as i32);
    let mut out = vec![NEUTRAL; (mw * mh) as usize];
    for y in 0..mh {
        for x in 0..mw {
            let c = tile_center(x, y);
            let mut s = [0.0f32; MAX_PLAYERS];
            for so in &src {
                let dd = so.p.distance(c);
                if dd < so.r {
                    s[so.o] = s[so.o].max((1.0 - dd / so.r) * so.m);
                }
            }
            let best = s.iter().copied().fold(0.0, f32::max);
            if best <= 0.0 {
                continue;
            }
            let i = (y * mw + x) as usize;
            let p = prev[i];
            out[i] = if p != NEUTRAL && s[p as usize] > 0.0 && best - s[p as usize] <= 1e-5 {
                p
            } else {
                s.iter().position(|&v| v > 0.0 && best - v <= 1e-5).unwrap() as PlayerId
            };
        }
    }
    out
}

#[test]
fn single_city_claims_its_radius() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let city = place(&mut w, &d, 0, "city", Vec2::new(30.0, 30.0));
    territory::update(&d, &mut w);
    let c = pos(&w, city);
    let r = w.building_type_stat(&d, 0, bt(&d, "city"), BuildingStat::Influence);
    assert!(r > 0.0);
    assert_eq!(influence_radius(&d, &w, w.entities.get(city).unwrap()), r);
    let mut owned = 0;
    for y in 0..64 {
        for x in 0..64 {
            let inside = c.distance(tile_center(x, y)) < r;
            let o = owner_at(&w, IVec2::new(x, y));
            assert_eq!(o == 0, inside, "tile {x},{y}");
            assert_ne!(o, 1);
            owned += inside as u32;
        }
    }
    let frac = owned as f32 / (64.0 * 64.0);
    assert!((w.players[0].territory_frac - frac).abs() < 1e-6);
    assert_eq!(w.players[1].territory_frac, 0.0);
    assert!(w.territory.version >= 1);
    assert!(!w.territory.dirty);
    assert_eq!(w.territory.owned_land[0], owned);
    assert_eq!(w.territory.land_tiles, 64 * 64);
}

#[test]
fn foundations_neutral_and_non_influence_buildings_project_nothing() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    let b = bt(&d, "city");
    let fp = d.building(b).footprint;
    w.spawn_building(&d, 0, b, Map::footprint_origin(Vec2::new(20.0, 20.0), fp), false);
    w.spawn_building(&d, NEUTRAL, b, Map::footprint_origin(Vec2::new(44.0, 44.0), fp), true);
    let farm = bt(&d, "farm");
    assert_eq!(d.building(farm).influence, 0.0);
    w.spawn_building(&d, 1, farm, IVec2::new(5, 50), true);
    territory::update(&d, &mut w);
    assert!(w.territory.owner.iter().all(|&o| o == NEUTRAL));
    assert_eq!(w.players[0].territory_frac, 0.0);
}

#[test]
fn ties_keep_previous_owner() {
    let d = defs();
    let r = {
        let w = World::new_flat(&d, 8, 8, 2);
        w.building_type_stat(&d, 0, bt(&d, "city"), BuildingStat::Influence)
    };
    // Two cities whose centres are an odd number of tiles apart: the column of
    // tile centres halfway between them is exactly equidistant.
    let half = (r * 0.6).floor() + 0.5;
    let a = Vec2::new(20.0, 30.0);
    let b = Vec2::new(20.0 + 2.0 * half, 30.0);
    let mid_x = (20.0 + half - 0.5) as i32;
    for first in [0u8, 1u8] {
        let mut w = World::new_flat(&d, 96, 64, 2);
        let second = 1 - first;
        let (pa, pb) = if first == 0 { (a, b) } else { (b, a) };
        let c1 = place(&mut w, &d, first, "city", pa);
        territory::update(&d, &mut w);
        assert_eq!(owner_at(&w, IVec2::new(mid_x, 30)), first);
        let c2 = place(&mut w, &d, second, "city", pb);
        assert_eq!(pos(&w, c1).distance(tile_center(mid_x, 30)), pos(&w, c2).distance(tile_center(mid_x, 30)));
        territory::update(&d, &mut w);
        for y in 25..36 {
            assert_eq!(owner_at(&w, IVec2::new(mid_x, y)), first, "tie at row {y} keeps previous owner");
        }
        // One step toward the second city goes to the second player.
        let toward = if pb.x > pa.x { mid_x + 1 } else { mid_x - 1 };
        assert_eq!(owner_at(&w, IVec2::new(toward, 30)), second);
    }
    // Simultaneous appearance: tie goes to the lowest player id.
    let mut w = World::new_flat(&d, 96, 64, 2);
    place(&mut w, &d, 1, "city", a);
    place(&mut w, &d, 0, "city", b);
    territory::update(&d, &mut w);
    assert_eq!(owner_at(&w, IVec2::new(mid_x, 30)), 0);
}

#[test]
fn strongest_player_wins_and_cities_get_bonus() {
    let d = defs();
    let mut w = World::new_flat(&d, 96, 96, 2);
    let rc = w.building_type_stat(&d, 0, bt(&d, "city"), BuildingStat::Influence);
    let rt = w.building_type_stat(&d, 1, bt(&d, "tower"), BuildingStat::Influence);
    assert!(rt > 0.0 && rc > 0.0);
    let city = place(&mut w, &d, 0, "city", Vec2::new(40.0, 48.0));
    let tower = place(&mut w, &d, 1, "tower", Vec2::new(40.0 + rc * 0.6, 48.0));
    territory::update(&d, &mut w);
    let (pc, pt) = (pos(&w, city), pos(&w, tower));
    let mut bonus_decided = 0;
    for y in 0..96 {
        for x in 0..96 {
            let c = tile_center(x, y);
            let (dc, dt) = (pc.distance(c), pt.distance(c));
            let sc = if dc < rc { 1.5 * (1.0 - dc / rc) } else { 0.0 };
            let st = if dt < rt { 1.0 - dt / rt } else { 0.0 };
            if (sc - st).abs() < 1e-4 {
                continue;
            }
            let want = if sc <= 0.0 && st <= 0.0 {
                NEUTRAL
            } else if sc > st {
                0
            } else {
                1
            };
            assert_eq!(owner_at(&w, IVec2::new(x, y)), want, "tile {x},{y}");
            if sc > st && sc / 1.5 < st {
                bonus_decided += 1;
            }
        }
    }
    assert!(bonus_decided > 0, "geometry should include tiles decided by the city bonus");
    assert!(w.players[1].territory_frac > 0.0, "the tower keeps the tiles next to it");
}

#[test]
fn influence_mods_and_border_forts_scale_radius() {
    let d = defs();
    let mut w = World::new_flat(&d, 96, 96, 2);
    let city = place(&mut w, &d, 0, "city", Vec2::new(30.0, 30.0));
    let tower = place(&mut w, &d, 1, "tower", Vec2::new(70.0, 70.0));
    territory::update(&d, &mut w);
    let r0 = influence_radius(&d, &w, w.entities.get(city).unwrap());
    let t0 = influence_radius(&d, &w, w.entities.get(tower).unwrap());
    let pc = pos(&w, city);
    let pt = pos(&w, tower);
    let probe_c = IVec2::new((pc.x + r0 * 1.2) as i32, pc.y as i32);
    let probe_t = IVec2::new((pt.x + t0 * 1.25) as i32, pt.y as i32);
    assert_eq!(owner_at(&w, probe_c), NEUTRAL);
    assert_eq!(owner_at(&w, probe_t), NEUTRAL);

    // Civic-style influence bonus (applied through World::building_type_stat).
    w.players[0].mods.influence = 1.5;
    // border_forts: Defense buildings project +50 %; cities are unaffected.
    w.players[1].mods.specials.push("border_forts".into());
    assert_eq!(d.building(bt(&d, "tower")).category, BuildingCategory::Defense);
    let r1 = influence_radius(&d, &w, w.entities.get(city).unwrap());
    let t1 = influence_radius(&d, &w, w.entities.get(tower).unwrap());
    assert!((r1 - r0 * 1.5).abs() < 1e-4);
    assert!((t1 - t0 * 1.5).abs() < 1e-4);
    // Not flagged dirty: the source signature change alone triggers the rebuild.
    let v = w.territory.version;
    territory::update(&d, &mut w);
    assert!(w.territory.version > v);
    assert_eq!(owner_at(&w, probe_c), 0);
    assert_eq!(owner_at(&w, probe_t), 1);

    w.players[0].mods.specials.push("border_forts".into());
    assert!((influence_radius(&d, &w, w.entities.get(city).unwrap()) - r1).abs() < 1e-6, "cities are not Defense");
}

#[test]
fn rebuild_is_throttled_and_skips_unchanged_sources() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    place(&mut w, &d, 0, "city", Vec2::new(20.0, 20.0));
    territory::update(&d, &mut w);
    let v0 = w.territory.version;
    w.tick = 1;
    let dt = w.dt(&d);
    let per_interval = (d.rules.territory_interval / dt).ceil() as usize;

    // A new source waits for the interval.
    place(&mut w, &d, 1, "city", Vec2::new(48.0, 48.0));
    assert!(w.territory.dirty);
    territory::update(&d, &mut w);
    assert_eq!(w.territory.version, v0, "throttled");
    assert_eq!(owner_at(&w, IVec2::new(48, 48)), NEUTRAL);
    for _ in 0..per_interval + 1 {
        territory::update(&d, &mut w);
    }
    assert_eq!(w.territory.version, v0 + 1);
    assert_eq!(owner_at(&w, IVec2::new(48, 48)), 1);
    assert!(!w.territory.dirty);

    // A farm sets dirty but changes no source: no rebuild.
    w.spawn_building(&d, 0, bt(&d, "farm"), IVec2::new(14, 26), true);
    for _ in 0..per_interval * 3 {
        territory::update(&d, &mut w);
    }
    assert_eq!(w.territory.version, v0 + 1);

    // An ownership change without the dirty flag (capture) is still picked up.
    let city1 = w.entities.iter().find(|e| e.owner == 1).unwrap().id;
    w.entities.get_mut(city1).unwrap().owner = 0;
    for _ in 0..per_interval + 1 {
        territory::update(&d, &mut w);
    }
    assert_eq!(owner_at(&w, IVec2::new(48, 48)), 0);
    assert_eq!(w.players[1].territory_frac, 0.0);

    // Destroyed buildings release their land.
    w.kill(city1, None);
    w.cleanup_dead(&d);
    for _ in 0..per_interval + 1 {
        territory::update(&d, &mut w);
    }
    assert_eq!(owner_at(&w, IVec2::new(48, 48)), NEUTRAL);
}

#[test]
fn territory_frac_counts_land_only() {
    let d = defs();
    let mut w = World::new_flat(&d, 64, 64, 2);
    for y in 0..64 {
        for x in 0..20 {
            w.map.tile_mut(x, y).terrain = Terrain::ShallowWater;
        }
    }
    let city = place(&mut w, &d, 0, "city", Vec2::new(24.0, 32.0));
    territory::rebuild(&d, &mut w);
    let c = pos(&w, city);
    let r = influence_radius(&d, &w, w.entities.get(city).unwrap());
    let (mut land_owned, mut water_owned) = (0u32, 0u32);
    for y in 0..64 {
        for x in 0..64 {
            if c.distance(tile_center(x, y)) < r {
                if x < 20 {
                    water_owned += 1
                } else {
                    land_owned += 1
                }
            }
        }
    }
    assert!(water_owned > 0, "borders extend over water");
    assert_eq!(owner_at(&w, IVec2::new(19, 32)), 0);
    let land = 44 * 64;
    assert_eq!(w.territory.land_tiles, land);
    assert!((w.players[0].territory_frac - land_owned as f32 / land as f32).abs() < 1e-6);
}

fn random_layout(d: &Defs, w: &mut World, rng: &mut Rng, n: usize) {
    let kinds = ["city", "tower", "fort", "farm", "wonder_ziggurat", "barracks"];
    let np = w.players.len() as u32;
    for _ in 0..n {
        let k = kinds[rng.below(kinds.len() as u32) as usize];
        let owner = if rng.below(12) == 0 { NEUTRAL } else { rng.below(np) as PlayerId };
        let b = bt(d, k);
        let fp = d.building(b).footprint;
        let o = IVec2::new(rng.below(w.map.w - fp.0 as u32) as i32, rng.below(w.map.h - fp.1 as u32) as i32);
        let built = rng.below(6) != 0;
        w.spawn_building(d, owner, b, o, built);
    }
}

#[test]
fn parallel_rebuild_matches_reference_and_is_deterministic() {
    let d = defs();
    let mut w = World::new_flat(&d, 160, 128, 4);
    w.players[2].mods.specials.push("border_forts".into());
    w.players[3].mods.influence = 1.3;
    let mut rng = Rng::new(42);
    random_layout(&d, &mut w, &mut rng, 60);
    let prev = w.territory.owner.clone();
    territory::update(&d, &mut w);
    let want = reference(&d, &w, &prev);
    assert_eq!(w.territory.owner, want);

    // second round with more buildings: previous-owner tie handling over a real map
    let prev = w.territory.owner.clone();
    random_layout(&d, &mut w, &mut rng, 30);
    let mut w2 = w.clone();
    territory::rebuild(&d, &mut w);
    territory::rebuild(&d, &mut w2);
    assert_eq!(w.territory.owner, reference(&d, &w, &prev));
    assert_eq!(w.territory.owner, w2.territory.owner);
    for p in 0..4 {
        assert_eq!(w.players[p].territory_frac.to_bits(), w2.players[p].territory_frac.to_bits());
        let n = w.territory.owner.iter().filter(|&&o| o == p as u8).count();
        assert!((w.players[p].territory_frac - n as f32 / (160.0 * 128.0)).abs() < 1e-6);
    }
}

#[test]
fn match_start_builds_borders() {
    let d = defs();
    let g = sovereign_sim::game::quick_game(d.clone(), 5);
    assert!(g.world.territory.version >= 1);
    for p in 0..2u8 {
        assert!(g.world.players[p as usize].territory_frac > 0.0);
        let cap = g.world.players[p as usize].capital.unwrap();
        let t = Map::tile_of(g.world.entities.get(cap).unwrap().pos);
        assert_eq!(owner_at(&g.world, t), p);
    }
}

#[test]
fn rebuild_performance_huge_map() {
    let d = defs();
    let mut w = World::new_flat(&d, 288, 288, 8);
    let mut rng = Rng::new(9);
    random_layout(&d, &mut w, &mut rng, 200);
    territory::rebuild(&d, &mut w);
    let t0 = std::time::Instant::now();
    let n = 5;
    for _ in 0..n {
        territory::rebuild(&d, &mut w);
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("territory rebuild 288x288, 200 buildings: {ms:.2} ms");
    assert!(ms < 250.0, "rebuild too slow: {ms} ms");
}
