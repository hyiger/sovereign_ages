//! Scripted playthroughs: research tracks, scholars, eras, line upgrades, the
//! military buildings, expansion and governments. Player 0 is driven with
//! `Command`s only; the opponent is idle.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production};

fn pilot(kind: MapKind, seed: u64, res: StartResources) -> Pilot {
    Pilot::new(setup(kind, MapSize::Small, seed, res))
}

fn builders(p: &Pilot, n: usize) -> Vec<EntityId> {
    p.my_units("worker").into_iter().take(n).collect()
}

/// Build `id` near the capital with the first `n` workers and wait for it.
fn build_home(p: &mut Pilot, id: &str, n: usize) -> EntityId {
    let c = p.pos(p.capital());
    let b = p.build(id, c, builders(p, n));
    p.wait_built(b, 240.0);
    b
}

#[test]
fn academy_scholars_and_track_level_one() {
    let mut p = pilot(MapKind::Continental, 11, StartResources::High);
    let academy = build_home(&mut p, "academy", 3);
    // scholars walk to the academy by themselves and produce Knowledge
    let scholars = p.train_wait(academy, "scholar", 3, 120.0);
    let ok = p.run_until(30.0, |p| economy::worker_count(p.w(), academy) == 3);
    assert!(ok, "scholars did not start studying: {:?}", scholars.iter().map(|s| p.e(*s).u().order.clone()).collect::<Vec<_>>());
    let k0 = p.p().stats.gathered.knowledge;
    p.run(60.0);
    let k = p.p().stats.gathered.knowledge - k0;
    // 3 × 0.25/s = 45/min, below the 60/min Founding cap
    assert!((k - 45.0).abs() < 3.0, "3 scholars gathered {k:.1} Knowledge in 60 s");

    // all four tracks, level 1, queued together at the academy
    let base = p.p().mods.clone();
    let res0 = p.p().res;
    let mut cost = Res::ZERO;
    for t in ["martial_1", "civic_1", "commerce_1", "science_1"] {
        let id = p.tech(t);
        cost += p.w().tech_cost(&p.d(), 0, id);
        p.cmd(Command::Research { building: academy, tech: id });
    }
    let paid = res0 - p.p().res;
    assert!(paid.food >= cost.food - 1.0 && paid.timber >= cost.timber - 1.0, "research is paid at enqueue: paid {paid:?} cost {cost:?}");
    // a duplicate is rejected while it is queued
    let dup = p.try_cmd(Command::Research { building: academy, tech: p.tech("civic_1") });
    assert!(matches!(dup, Err(CommandError::NotAvailable(_))), "{dup:?}");
    let all = ["martial_1", "civic_1", "commerce_1", "science_1"].map(|t| p.tech(t));
    let ok = p.run_until(200.0, |p| all.iter().all(|t| p.p().has_tech(*t)));
    assert!(ok, "track techs not all researched");
    for tr in Track::ALL {
        assert_eq!(p.p().track_level(&p.d(), tr), 1, "{tr:?}");
    }
    let m = &p.p().mods;
    assert_eq!(m.pop_cap, base.pop_cap + 15, "Martial I: +15 pop");
    assert_eq!(m.city_limit, base.city_limit + 1, "Civic I: +1 city");
    assert_eq!(m.gov_tier, 1, "Civic I unlocks government tier 1");
    let f = Resource::Food.idx();
    assert!((m.gather_cap[f] / base.gather_cap[f] - 1.35).abs() < 0.01, "Commerce I: caps +35 % ({} -> {})", base.gather_cap[f], m.gather_cap[f]);
    assert!(m.research_cost < base.research_cost, "Science I: research cheaper");
    // level 2 needs the Bronze Era
    let r = p.try_cmd(Command::Research { building: academy, tech: p.tech("martial_2") });
    assert!(matches!(r, Err(CommandError::NotAvailable(_))), "martial_2 before Bronze: {r:?}");
}

#[test]
fn advance_through_eras_with_min_techs_and_costs() {
    let mut p = pilot(MapKind::Highlands, 12, StartResources::Deathmatch);
    let city = p.capital();
    // Bronze needs 2 researched techs
    let r = p.try_cmd(Command::AdvanceEra { building: city });
    assert!(matches!(r, Err(CommandError::NotAvailable(_))), "advance without techs: {r:?}");
    let academy = build_home(&mut p, "academy", 3);
    p.research_wait(academy, "martial_1", 60.0);
    p.research_wait(academy, "civic_1", 60.0);
    let mut caps = p.p().mods.gather_cap;
    let d = p.d();
    for target in 1..=3u8 {
        if target == 3 {
            // Feudal needs 7: three more from the Bronze tracks and the founding economy techs
            let granary = build_home(&mut p, "granary", 3);
            let mill = build_home(&mut p, "lumber_mill", 3);
            p.research_wait(granary, "irrigation", 60.0);
            p.research_wait(mill, "axe_forging", 60.0);
            let r = p.try_cmd(Command::AdvanceEra { building: city });
            assert!(matches!(r, Err(CommandError::NotAvailable(_))), "Feudal with 6 techs: {r:?}");
            p.research_wait(academy, "science_1", 60.0);
        } else if target == 2 {
            p.research_wait(academy, "commerce_1", 60.0);
            p.research_wait(academy, "martial_2", 60.0);
        }
        let need = d.eras[target as usize].min_techs as u32;
        assert!(p.p().non_upgrade_techs(&d) >= need, "era {target}: {} techs < {need}", p.p().non_upgrade_techs(&d));
        let cost = p.w().era_cost(&d, 0).expect("next era");
        let before = p.p().res;
        p.cmd(Command::AdvanceEra { building: city });
        let paid = before - p.p().res;
        for r in Resource::ALL {
            // income may trickle in during the tick, never more than a few units
            assert!((paid[r] - cost[r]).abs() < 2.0, "era {target}: paid {paid:?} vs cost {cost:?}");
        }
        // only one advance at a time
        let r = p.try_cmd(Command::AdvanceEra { building: city });
        assert!(matches!(r, Err(CommandError::NotAvailable(_))), "second advance: {r:?}");
        let ok = p.run_until(d.eras[target as usize].time + 5.0, |p| p.p().era == target);
        assert!(ok, "did not reach era {target}");
        assert!(p.events.iter().any(|e| matches!(e, GameEvent::EraAdvanced { player: 0, era } if *era == target)));
        // caps scale with the era
        let now = p.p().mods.gather_cap;
        assert!(now[Resource::Ore.idx()] > caps[Resource::Ore.idx()], "era {target}: caps {caps:?} -> {now:?}");
        caps = now;
    }
    assert_eq!(p.p().era, 3);
    // Feudal buildings are now available
    assert!(p.find_site("fort", p.pos(city), 20).is_some(), "fort placeable in the Feudal Era");
}

/// Existing units convert when a line upgrade is researched, keeping their hp fraction.
#[test]
fn line_upgrade_converts_existing_units() {
    let mut p = pilot(MapKind::Steppe, 13, StartResources::Deathmatch);
    let city = p.capital();
    let barracks = build_home(&mut p, "barracks", 3);
    let spears = p.train_wait(barracks, "heavy_inf", 3, 120.0);
    let tier0 = p.e(spears[0]).unit_type().unwrap();
    assert_eq!(p.d().unit(tier0).id, "spearman");
    // wound one spearman under the enemy city's arrows
    let enemy_city = p.capital_of(1);
    let ep = p.pos(enemy_city);
    let wounded = spears[0];
    p.cmd(Command::Attack { units: vec![wounded], target: enemy_city, queue: false });
    let max0 = p.w().max_hp(&p.d(), p.e(wounded));
    let ok = p.run_until(240.0, |p| p.e(wounded).hp < 0.8 * max0);
    assert!(ok, "spearman never got hit by the enemy city (hp {})", p.e(wounded).hp);
    let home = walkable_near(p.w(), p.pos(barracks) + Vec2::new(0.0, 5.0));
    p.cmd(Command::Move { units: vec![wounded], target: home, queue: false, attack_move: false });
    p.run_until(10.0, |p| p.pos(wounded).distance(ep) > 14.0);
    let frac = p.e(wounded).hp / max0;
    assert!(frac < 0.8 && frac > 0.0);

    // Bronze Era: research the generated upgrade at the barracks
    let academy = build_home(&mut p, "academy", 3);
    p.research_wait(academy, "martial_1", 60.0);
    p.research_wait(academy, "civic_1", 60.0);
    p.advance_wait(city, 60.0);
    let d = p.d();
    let shield = p.unit_type("shieldbearer");
    let up = d.techs.iter().position(|t| t.upgrade_to == Some(shield)).map(|i| TechId(i as u16)).expect("upgrade tech for shieldbearer");
    assert!(production::available_techs(&d, p.w(), 0, barracks).contains(&up), "upgrade offered at the barracks");
    let pop0 = p.p().pop;
    let cost = p.w().tech_cost(&d, 0, up);
    let line_cost = d.unit(shield).cost * d.rules.upgrade_cost_mult;
    assert!((cost.total() - (line_cost * p.p().mods.upgrade_cost).round().total()).abs() < 2.0, "upgrade cost {cost:?}");
    p.cmd(Command::Research { building: barracks, tech: up });
    // the wounded unit heals slowly at home: compare with its fraction on the tick before
    let mut frac_before = 0.0;
    let ok = p.run_until(60.0, |p| {
        if !p.p().has_tech(up) {
            frac_before = p.e(wounded).hp / p.w().max_hp(&p.d(), p.e(wounded));
        }
        p.p().has_tech(up)
    });
    assert!(ok, "upgrade research");
    assert!(frac_before < 0.99, "the unit was still wounded when it converted ({frac_before})");
    for s in &spears {
        assert_eq!(p.e(*s).unit_type(), Some(shield), "existing spearman converted");
    }
    let new_max = p.w().max_hp(&d, p.e(wounded));
    assert!(new_max > max0, "shieldbearers have more hp");
    let frac_after = p.e(wounded).hp / new_max;
    assert!((frac_after - frac_before).abs() < 0.02, "hp fraction kept: {frac_before:.3} -> {frac_after:.3}");
    assert_eq!(p.p().pop, pop0, "conversion does not change pop");
    // new production is the upgraded tier
    let more = p.train_wait(barracks, "heavy_inf", 1, 60.0);
    assert_eq!(p.e(more[0]).unit_type(), Some(shield));
}

/// Barracks, range, stable and workshop each train every line they offer.
#[test]
fn military_buildings_train_every_line() {
    let mut p = pilot(MapKind::Desert, 14, StartResources::Deathmatch);
    let city = p.capital();
    let academy = build_home(&mut p, "academy", 3);
    p.research_wait(academy, "martial_1", 60.0);
    p.research_wait(academy, "civic_1", 60.0);
    p.advance_wait(city, 60.0);
    let d = p.d();
    for (b, lines) in [
        ("barracks", vec!["light_inf", "heavy_inf"]),
        ("range", vec!["ranged_inf"]),
        ("stable", vec!["light_cav", "heavy_cav", "ranged_cav"]),
        ("workshop", vec!["siege", "supply"]),
    ] {
        let bid = build_home(&mut p, b, 4);
        let offered = production::trainable_lines(&d, p.w(), 0, bid);
        for l in &lines {
            let lid = p.line(l);
            assert!(offered.contains(&lid), "{b} offers {l}");
            let want = p.p().line_unit(&d, lid).unwrap();
            let res0 = p.p().res;
            let pop0 = p.p().pop;
            let cost = production::train_cost(&d, p.w(), 0, want);
            p.cmd(Command::Train { building: bid, line: lid, count: 1 });
            let spent = res0 - p.p().res;
            assert!((spent.total() - cost.total()).abs() < 3.0, "{l}: paid {spent:?} cost {cost:?}");
            assert_eq!(p.p().pop, pop0 + d.unit(want).pop as u32, "{l}: queued unit reserves pop");
            let before = p.my_units(l).len();
            let ok = p.run_until(120.0, |p| p.my_units(l).len() > before);
            assert!(ok, "{l} not trained at {b}");
            let u = *p.my_units(l).last().unwrap();
            assert_eq!(p.e(u).unit_type(), Some(want), "{l}: trained the current tier");
        }
    }
    // the trained army obeys a group move
    let army: Vec<EntityId> = p
        .w()
        .owned(0)
        .filter(|e| e.unit_type().is_some_and(|u| d.unit(u).class.is_military()))
        .map(|e| e.id)
        .collect();
    assert!(army.len() >= 7, "army {}", army.len());
    let target = walkable_near(p.w(), p.pos(city) + Vec2::new(10.0, 10.0));
    let ok = p.move_wait(army.clone(), target, 6.0, 90.0);
    assert!(ok, "army did not arrive: {:?}", army.iter().map(|u| p.pos(*u).distance(target)).collect::<Vec<_>>());
}

/// Second city within the base limit, third only after Civic I; spacing and costs.
#[test]
fn second_and_third_city() {
    let mut p = pilot(MapKind::Continental, 15, StartResources::Deathmatch);
    let d = p.d();
    let capital = p.capital();
    let cpos = p.pos(capital);
    let city_bt = p.bt("city");
    // too close to the capital
    let close = IVec2::new(cpos.x as i32 + 8, cpos.y as i32 - 2);
    let r = p.try_cmd(Command::Build { units: builders(&p, 1), building: city_bt, origin: close, queue: false });
    assert!(matches!(r, Err(CommandError::BadPlacement(_))), "city 8 tiles away: {r:?}");
    // a site at least 20 tiles from the capital, toward the map centre
    let mid = Vec2::new(p.w().map.w as f32 * 0.5, p.w().map.h as f32 * 0.5);
    let toward = cpos + (mid - cpos).normalize() * 24.0;
    let site = p
        .find_site_for(0, "city", toward, 14, |_, o| Map::footprint_center(o, (4, 4)).distance(cpos) >= 20.0)
        .expect("second city site");
    let cost = p.w().building_cost(&d, 0, city_bt);
    let base = d.building(city_bt).cost;
    assert!((cost.timber - (base.timber * 1.25).round()).abs() < 1.0, "second city costs +25 %: {cost:?}");
    let res0 = p.p().res;
    let c2 = p.build_at("city", site, builders(&p, 4));
    assert!(((res0 - p.p().res).timber - cost.timber).abs() < 2.0);
    assert_eq!(p.p().city_count, 2);
    // the limit counts foundations: a third is refused
    let site3 = p
        .find_site_for(0, "city", mid, 40, |_, o| {
            let c = Map::footprint_center(o, (4, 4));
            c.distance(cpos) >= 20.0 && c.distance(Map::footprint_center(site, (4, 4))) >= 20.0
        });
    assert!(site3.is_none(), "can_place refuses a third city at the limit");
    p.wait_built(c2, 200.0);
    assert!(p.events.iter().any(|e| matches!(e, GameEvent::CityFounded { player: 0, city } if *city == c2)));
    // the new city projects territory
    p.run(2.0);
    assert_eq!(p.owner_at(p.pos(c2)), 0, "territory around the new city");
    assert!(!p.e(c2).b().is_capital && p.e(capital).b().is_capital);

    // Civic I raises the limit
    let academy = build_home(&mut p, "academy", 3);
    p.research_wait(academy, "civic_1", 60.0);
    assert_eq!(p.p().mods.city_limit, 3);
    let c2pos = p.pos(c2);
    let site3 = p
        .find_site_for(0, "city", mid + (mid - cpos) * 0.3, 40, |_, o| {
            let c = Map::footprint_center(o, (4, 4));
            c.distance(cpos) >= 20.0 && c.distance(c2pos) >= 20.0
        })
        .expect("third city site");
    let cost3 = p.w().building_cost(&d, 0, city_bt);
    assert!((cost3.timber - (base.timber * 1.5).round()).abs() < 1.0, "third city costs +50 %: {cost3:?}");
    let c3 = p.build_at("city", site3, builders(&p, 5));
    p.wait_built(c3, 200.0);
    assert_eq!(p.p().city_count, 3);
    assert_eq!(p.w().cities(&d, 0).count(), 3);
}

/// Capitol, government tiers, leader spawn, leader respawn and government change.
#[test]
fn capitol_government_and_leader() {
    let mut p = pilot(MapKind::Rivers, 16, StartResources::Deathmatch);
    let d = p.d();
    let city = p.capital();
    let council = d.government_id("council").unwrap();
    let warhost = d.government_id("warhost").unwrap();
    let r = p.try_cmd(Command::ChooseGovernment { government: council });
    assert!(matches!(r, Err(CommandError::NotAvailable(_))), "no Capitol yet: {r:?}");
    let academy = build_home(&mut p, "academy", 3);
    p.research_wait(academy, "martial_1", 60.0);
    p.research_wait(academy, "commerce_1", 60.0);
    p.advance_wait(city, 60.0);
    let capitol = build_home(&mut p, "capitol", 5);
    // only one Capitol per player
    assert!(p.find_site("capitol", p.pos(city), 20).is_none(), "a second Capitol is refused");
    let r = p.try_cmd(Command::ChooseGovernment { government: council });
    assert!(matches!(r, Err(CommandError::NotAvailable(_))), "tier 1 needs Civic I: {r:?}");
    p.research_wait(academy, "civic_1", 60.0);
    let rc0 = p.p().mods.research_cost;
    let pop0 = p.p().pop;
    p.cmd(Command::ChooseGovernment { government: council });
    assert_eq!(p.p().government, Some(council));
    let leader = p.p().leader.expect("leader spawned");
    assert_eq!(d.unit(p.e(leader).unit_type().unwrap()).id, "chief");
    assert!(p.pos(leader).distance(p.pos(capitol)) < 5.0, "leader appears at the Capitol");
    assert!(p.p().mods.research_cost < rc0 - 0.05, "council: research -10 %");
    assert_eq!(p.p().pop, pop0, "leaders take no pop");
    // the leader's active ability (index 0: Rally) buffs nearby units
    p.cmd(Command::UseAbility { units: vec![leader], ability: 0, target: None });
    assert!(!p.e(leader).u().buffs.is_empty(), "Rally buffs the leader itself");
    assert!(p.e(leader).u().ability_cooldown > 0.0);

    // slain (deleted) leader comes back at the Capitol 60 s later
    p.cmd(Command::Delete { entities: vec![leader] });
    p.run(1.0);
    assert!(!p.alive(leader));
    p.run(50.0);
    assert!(p.p().leader.is_none_or(|l| !p.alive(l)), "no respawn before 60 s");
    let ok = p.run_until(15.0, |p| p.p().leader.is_some_and(|l| p.alive(l)));
    assert!(ok, "leader respawned (respawn timer {:?})", p.p().leader_respawn);
    let l2 = p.p().leader.unwrap();
    assert!(p.pos(l2).distance(p.pos(capitol)) < 5.0);

    // a new government retires the old leader and grants its own
    p.cmd(Command::ChooseGovernment { government: warhost });
    p.run(0.5);
    assert!(!p.alive(l2), "old leader retired");
    let l3 = p.p().leader.unwrap();
    assert_eq!(d.unit(p.e(l3).unit_type().unwrap()).id, "warlord");
    assert!((p.p().mods.research_cost - rc0).abs() < 1e-4, "council bonus removed");
    let leaders = p.w().owned(0).filter(|e| e.unit_type().is_some_and(|u| d.unit(u).class == UnitClass::Leader)).count();
    assert_eq!(leaders, 1, "exactly one leader");
    // same government again is refused
    let r = p.try_cmd(Command::ChooseGovernment { government: warhost });
    assert!(r.is_err());
}
