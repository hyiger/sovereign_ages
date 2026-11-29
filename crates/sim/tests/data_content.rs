//! Content regression tests: the shipped data must keep matching docs/DESIGN.md
//! (eras, lines, counters, tracks, nations, governments, wonders, rares) and the
//! balance targets documented in docs/CONTENT.md.

use sovereign_sim::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

const MODELS: &[&str] = &[
    "worker", "scholar", "caravan", "fishing_boat", "scout", "spy", "supply", "leader", "club", "spear", "sword", "bow", "crossbow",
    "musket", "rifle", "mg", "rocket_inf", "cav_light", "cav_heavy", "cav_ranged", "chariot", "elephant", "ram", "catapult",
    "trebuchet", "cannon", "artillery", "rocket_artillery", "aa_gun", "armored_car", "tank", "galley", "frigate", "ironclad",
    "destroyer", "battleship", "submarine", "fighter", "jet", "bomber", "helicopter",
];

const SPECIALS: &[&str] = &[
    "free_first_farm", "instant_upgrade", "fast_capture", "city_heal", "no_attrition_taken", "lethal_attrition",
    "ship_cost_half_timber", "scholar_double", "caravan_vision", "start_extra_city", "free_workers_on_city", "loot_on_kill",
    "knowledge_from_buildings", "fast_build", "border_forts", "cavalry_regen",
];

fn total(r: &Res) -> f32 {
    r.total()
}

fn bonus(u: &UnitDef, c: ArmorClass) -> f32 {
    u.attack.as_ref().and_then(|a| a.bonus_vs.iter().find(|(k, _)| *k == c).map(|(_, v)| *v)).unwrap_or(1.0)
}

fn std_tiers<'a>(d: &'a Defs, line: &str) -> Vec<&'a UnitDef> {
    let l = d.line_id(line).unwrap_or_else(|| panic!("line {line} missing"));
    d.line_tiers[l.idx()].iter().map(|u| d.unit(*u)).collect()
}

/// Current standard tier of a line at an era (latest tier with era <= e).
fn tier_at<'a>(d: &'a Defs, line: &str, e: u8) -> Option<&'a UnitDef> {
    std_tiers(d, line).into_iter().filter(|u| u.era <= e).last()
}

fn all_effects(d: &Defs) -> Vec<(String, &Effect)> {
    let mut v: Vec<(String, &Effect)> = Vec::new();
    for t in &d.techs {
        v.extend(t.effects.iter().map(|e| (format!("tech {}", t.id), e)));
    }
    for b in &d.buildings {
        v.extend(b.effects.iter().map(|e| (format!("building {}", b.id), e)));
    }
    for n in &d.nations {
        for p in &n.powers {
            v.extend(p.effects.iter().map(|e| (format!("nation {}", n.id), e)));
        }
    }
    for g in &d.governments {
        v.extend(g.effects.iter().map(|e| (format!("government {}", g.id), e)));
    }
    for r in &d.rares {
        v.extend(r.effects.iter().map(|e| (format!("rare {}", r.id), e)));
    }
    v
}

#[test]
fn eight_eras_with_rising_costs() {
    let d = defs();
    let names = ["Founding", "Bronze", "Iron", "Feudal", "Renaissance", "Steam", "Machine", "Digital"];
    assert_eq!(d.eras.len(), 8);
    for (e, n) in d.eras.iter().zip(names) {
        assert!(e.name.contains(n), "era {} should be the {n} era", e.name);
        assert!(!e.desc.is_empty());
    }
    let non_upgrade: Vec<&TechDef> = d.techs.iter().filter(|t| t.upgrade_to.is_none()).collect();
    for i in 2..8 {
        let (a, b) = (&d.eras[i - 1], &d.eras[i]);
        let r = total(&b.cost) / total(&a.cost);
        assert!((1.35..=1.65).contains(&r), "era {i} cost ratio {r}");
        assert!(b.time > a.time && b.min_techs >= a.min_techs);
        // enough techs exist below the target era to satisfy min_techs with room to choose
        let avail = non_upgrade.iter().filter(|t| (t.era as usize) < i).count();
        assert!(avail >= b.min_techs as usize + 4, "era {i}: {avail} techs available for min {}", b.min_techs);
    }
    assert!(total(&d.eras[1].cost) > 0.0);
}

#[test]
fn canonical_ids_present() {
    let d = defs();
    for l in [
        "worker", "scholar", "caravan", "fishing_boat", "scout", "spy", "supply", "light_inf", "heavy_inf", "ranged_inf", "light_cav",
        "heavy_cav", "ranged_cav", "siege", "anti_air", "armor", "light_ship", "heavy_ship", "submarine", "fighter", "bomber",
        "helicopter",
    ] {
        assert!(d.line_id(l).is_some(), "line {l}");
    }
    for b in [
        "city", "farm", "lumber_camp", "mine", "oil_well", "academy", "market", "temple", "granary", "lumber_mill", "foundry",
        "barracks", "range", "stable", "workshop", "dock", "tower", "fort", "capitol", "factory", "airfield", "wonder_ziggurat",
    ] {
        assert!(d.building_id(b).is_some(), "building {b}");
    }
}

#[test]
fn every_unit_and_building_has_model_and_desc() {
    let d = defs();
    for u in &d.units {
        assert!(MODELS.contains(&u.model.as_str()), "unit {} has unknown model '{}'", u.id, u.model);
        assert!(!u.desc.is_empty() && !u.name.is_empty(), "unit {} needs name and desc", u.id);
        assert_eq!(u.class, d.line(d.unit_line[d.unit_id(&u.id).unwrap().idx()]).class, "unit {} class differs from its line", u.id);
    }
    for b in &d.buildings {
        assert_eq!(b.model, b.id, "building model key must equal id");
        assert!(!b.desc.is_empty() && !b.name.is_empty());
    }
    for l in &d.unit_lines {
        assert!(!l.name.is_empty() && !l.desc.is_empty(), "line {}", l.id);
    }
}

#[test]
fn line_spans_match_design() {
    let d = defs();
    let first = |l: &str| std_tiers(&d, l)[0].era;
    let span = |l: &str| std_tiers(&d, l).iter().map(|u| u.era).collect::<Vec<_>>();
    assert_eq!(first("spy"), 3);
    for l in ["anti_air", "armor", "submarine", "fighter", "bomber"] {
        assert_eq!(first(l), 6, "{l} starts in the Machine era");
    }
    assert_eq!(span("helicopter"), vec![7]);
    assert_eq!(span("scout").len(), 3, "scout -> explorer -> recon vehicle");
    assert_eq!(span("siege"), vec![1, 2, 3, 4, 5, 6, 7], "ram .. rocket artillery");
    for l in ["light_inf", "heavy_inf", "ranged_inf"] {
        assert_eq!(span(l), (0..8).collect::<Vec<u8>>(), "{l} spans every era");
    }
    let models: Vec<&str> = std_tiers(&d, "siege").iter().map(|u| u.model.as_str()).collect();
    assert_eq!(models, ["ram", "catapult", "trebuchet", "cannon", "cannon", "artillery", "rocket_artillery"]);
    // trainers
    let trains = |b: &str, l: &str| d.building(d.building_id(b).unwrap()).trains.iter().any(|x| x == l);
    assert!(trains("city", "worker") && trains("city", "scout"));
    assert!(trains("factory", "armor") && trains("factory", "anti_air"));
    for l in ["fighter", "bomber", "helicopter"] {
        assert!(trains("airfield", l));
    }
    for l in ["fishing_boat", "light_ship", "heavy_ship", "submarine"] {
        assert!(trains("dock", l));
    }
    assert!(trains("workshop", "siege") && trains("workshop", "supply"));
    // every trainable line has a trainer available no later than its first tier
    for (li, line) in d.unit_lines.iter().enumerate() {
        let trainers: Vec<u8> =
            d.building_trains.iter().enumerate().filter(|(_, ls)| ls.contains(&UnitLineId(li as u16))).map(|(b, _)| d.buildings[b].era).collect();
        if line.class == UnitClass::Leader {
            assert!(trainers.is_empty(), "leader line {} must not be trainable", line.id);
            continue;
        }
        let f = d.units[d.line_tiers[li][0].idx()].era;
        assert!(trainers.iter().any(|e| *e <= f), "line {} (era {f}) has no trainer by then", line.id);
    }
}

#[test]
fn counter_bonuses_follow_design() {
    use ArmorClass::*;
    let d = defs();
    for u in &d.units {
        if u.nation.is_some() && u.class != UnitClass::Siege {
            continue; // uniques may add twists; checked separately
        }
        let a = u.attack.as_ref();
        match u.class {
            UnitClass::HeavyInfantry => assert_eq!(bonus(u, Cavalry), 2.0, "{}", u.id),
            UnitClass::LightInfantry => assert!(bonus(u, Ranged) >= 1.5 && bonus(u, Siege) >= 1.5, "{}", u.id),
            UnitClass::RangedInfantry => assert_eq!(bonus(u, Infantry), 1.5, "{}", u.id),
            UnitClass::LightCavalry => assert!(bonus(u, Ranged) == 2.0 && bonus(u, Siege) == 2.0, "{}", u.id),
            UnitClass::HeavyCavalry => assert_eq!(bonus(u, Infantry), 1.5, "{}", u.id),
            UnitClass::RangedCavalry => assert_eq!(bonus(u, Infantry), 1.25, "{}", u.id),
            UnitClass::Siege => assert!(bonus(u, Building) >= 3.0, "{}", u.id),
            UnitClass::AntiAir => assert!(bonus(u, Aircraft) == 3.0 && a.unwrap().targets.air, "{}", u.id),
            UnitClass::Fighter => assert!(bonus(u, Aircraft) == 2.0 && a.unwrap().targets.air, "{}", u.id),
            UnitClass::Bomber => assert!(bonus(u, Building) == 3.0 && bonus(u, Armored) == 3.0, "{}", u.id),
            UnitClass::Helicopter => assert_eq!(bonus(u, Armored), 2.0, "{}", u.id),
            UnitClass::Submarine => {
                assert!(u.abilities.contains(&Ability::Stealth) && bonus(u, Ship) == 2.0 && !a.unwrap().targets.land, "{}", u.id)
            }
            _ => {}
        }
        if u.class == UnitClass::HeavyInfantry && u.era >= 6 {
            assert!(bonus(u, Armored) >= 2.5, "anti-tank tier {} needs a big bonus vs armor", u.id);
        }
        if u.class == UnitClass::Siege && u.era == 1 {
            assert!(!a.unwrap().targets.land, "rams only attack buildings");
        }
    }
    // Machine+ light ships can find submarines
    for u in std_tiers(&d, "light_ship").into_iter().filter(|u| u.era >= 6) {
        assert!(u.abilities.iter().any(|a| matches!(a, Ability::Detector { .. })), "{} needs a detector", u.id);
    }
    // most infantry can capture
    for l in ["light_inf", "heavy_inf", "ranged_inf"] {
        for u in std_tiers(&d, l) {
            assert!(u.abilities.contains(&Ability::Capture), "{} should capture", u.id);
        }
    }
}

/// Equal-cost Lanchester duel ratio (> 1: `a` wins), with a x1.35 bonus for ranged
/// attackers against melee targets. Mirrors the checker used to tune the data.
fn duel(a: &UnitDef, b: &UnitDef) -> f32 {
    fn dps(x: &UnitDef, y: &UnitDef) -> f32 {
        let Some(at) = &x.attack else { return 0.0 };
        let hit = match y.domain {
            Domain::Air => at.targets.air,
            Domain::Water => at.targets.water,
            Domain::Land => at.targets.land,
        };
        if !hit {
            return 0.0;
        }
        let dmg = (at.damage * bonus(x, y.armor_class) * (1.0 - y.armor)).max(1.0);
        let mut v = dmg / at.cooldown;
        let rb = y.attack.as_ref().map_or(0.0, |t| t.range);
        if at.range >= 3.0 && rb < 2.0 {
            v *= 1.35;
        } else if at.range >= 3.0 && rb >= 3.0 && at.range > rb + 0.5 {
            v *= 1.1;
        }
        v
    }
    let (ka, kb) = (dps(a, b) / b.hp, dps(b, a) / a.hp);
    let (ca, cb) = (total(&a.cost), total(&b.cost));
    (ka / (ca * ca)) / (kb.max(1e-6) / (cb * cb))
}

#[test]
fn counter_matrix_holds_at_equal_cost() {
    let d = defs();
    // (winner, loser, min ratio, last era checked)
    let expect: &[(&str, &str, f32, u8)] = &[
        ("heavy_inf", "light_cav", 1.8, 7),
        ("heavy_inf", "heavy_cav", 1.3, 5),
        ("ranged_inf", "heavy_inf", 1.05, 7),
        ("light_inf", "ranged_inf", 1.2, 7),
        ("light_cav", "ranged_inf", 1.8, 7),
        ("light_cav", "siege", 1.7, 7),
        ("light_inf", "siege", 1.7, 7),
        ("heavy_cav", "light_inf", 1.25, 5),
        ("heavy_cav", "ranged_inf", 1.05, 5),
        ("heavy_inf", "armor", 1.15, 7),
        ("armor", "ranged_inf", 2.0, 7),
        ("anti_air", "fighter", 1.5, 7),
        ("anti_air", "bomber", 1.5, 7),
        ("fighter", "bomber", 2.0, 7),
        ("light_ship", "submarine", 1.05, 7),
    ];
    for &(a, b, min, last) in expect {
        for e in 0..=last {
            let (Some(ua), Some(ub)) = (tier_at(&d, a, e), tier_at(&d, b, e)) else { continue };
            if ua.era != e && ub.era != e {
                continue;
            }
            let r = duel(ua, ub);
            assert!(r >= min, "era {e}: {} vs {} = {r:.2} (want >= {min})", ua.id, ub.id);
        }
    }
    // aircraft and armour are untouchable by units that cannot target them
    let tank = tier_at(&d, "armor", 7).unwrap();
    let heli = tier_at(&d, "helicopter", 7).unwrap();
    assert!(duel(heli, tank).is_infinite() || duel(heli, tank) > 10.0);
}

#[test]
fn balance_targets() {
    let d = defs();
    let worker = d.unit(d.unit_id("worker").unwrap());
    assert_eq!(worker.cost, Res { food: 50.0, ..Res::ZERO }, "a Founding worker costs 50 food");
    assert!(worker.gather_rate > 0.0 && worker.build_rate > 0.0);
    for l in ["light_inf", "heavy_inf", "ranged_inf"] {
        let u = std_tiers(&d, l)[0];
        let c = total(&u.cost);
        assert!((55.0..=70.0).contains(&c), "first military unit {} costs {c}", u.id);
        assert!(u.cost.gold == 0.0 && u.cost.knowledge == 0.0, "{} must be affordable in the Founding era", u.id);
    }
    // standard tiers: next era ~1.3-1.5x power for ~1.2-1.3x cost
    for l in ["light_inf", "ranged_inf", "heavy_cav", "ranged_cav", "light_ship", "heavy_ship"] {
        let t = std_tiers(&d, l);
        for w in t.windows(2) {
            let p = |u: &UnitDef| {
                let a = u.attack.as_ref().unwrap();
                u.hp / (1.0 - u.armor) * a.damage / a.cooldown
            };
            let pr = p(w[1]) / p(w[0]);
            let cr = total(&w[1].cost) / total(&w[0].cost);
            assert!((1.25..=1.6).contains(&pr), "{} -> {}: power x{pr:.2}", w[0].id, w[1].id);
            assert!((1.12..=1.36).contains(&cr), "{} -> {}: cost x{cr:.2}", w[0].id, w[1].id);
        }
    }
    // unit speeds and radii in the ranges of DESIGN.md §1
    for u in &d.units {
        let s = u.speed;
        match (u.domain, u.class) {
            (Domain::Air, _) => assert!((6.0..=10.5).contains(&s), "{}", u.id),
            (Domain::Water, _) => assert!((2.6..=4.6).contains(&s), "{}", u.id),
            (_, UnitClass::LightInfantry | UnitClass::HeavyInfantry | UnitClass::RangedInfantry) => {
                assert!((1.9..=2.6).contains(&s), "{}", u.id)
            }
            _ => assert!((1.2..=4.4).contains(&s), "{}", u.id),
        }
        assert!((0.25..=0.95).contains(&u.radius), "{}", u.id);
        assert!(u.train_time > 0.0);
        if u.class != UnitClass::Leader {
            assert!(total(&u.cost) > 0.0 && u.pop >= 1, "{}", u.id);
        }
    }
    // generated line upgrades cost rules.upgrade_cost_mult x the new tier
    let pike = d.unit(d.unit_id("pikeman").unwrap());
    let up = d.tech(d.tech_id("upgrade_pikeman").unwrap());
    assert_eq!(up.cost, (pike.cost * d.rules.upgrade_cost_mult).round());
    assert_eq!(up.building, "barracks");
}

#[test]
fn unique_units_replace_a_standard_tier() {
    let d = defs();
    let uniques: Vec<&UnitDef> = d.units.iter().filter(|u| u.nation.is_some()).collect();
    assert!((18..=30).contains(&uniques.len()), "{} uniques", uniques.len());
    for u in &uniques {
        let line = d.unit_line[d.unit_id(&u.id).unwrap().idx()];
        let base = d.line_tiers[line.idx()].iter().map(|t| d.unit(*t)).find(|t| t.era == u.era);
        let base = base.unwrap_or_else(|| panic!("unique {} has no standard tier in era {}", u.id, u.era));
        assert_eq!(base.class, u.class);
        // equal-cost combat strength (hp x dps / cost^2); civilians count hp only
        let strength = |x: &UnitDef| {
            let dps = x.attack.as_ref().map_or(1.0, |a| a.damage / a.cooldown);
            x.hp / (1.0 - x.armor) * dps / total(&x.cost).powi(2)
        };
        let gain = strength(u) / strength(base);
        let (ua, ba) = (u.attack.as_ref(), base.attack.as_ref());
        let twist = u.abilities.len() > base.abilities.len()
            || u.speed > base.speed + 0.15
            || ua.zip(ba).map_or(false, |(a, b)| a.range > b.range || a.splash != b.splash || a.bonus_vs != b.bonus_vs);
        assert!((0.75..=1.5).contains(&gain), "unique {} strength x{gain:.2} vs {}", u.id, base.id);
        assert!(gain >= 1.1 || twist, "unique {} (x{gain:.2}) must be stronger or have a twist", u.id);
    }
    for (ni, n) in d.nations.iter().enumerate() {
        let k = d.nation_uniques[ni].len();
        assert!((1..=2).contains(&k), "nation {} has {k} uniques", n.id);
    }
}

#[test]
fn nations_are_complete_and_distinct() {
    let d = defs();
    assert_eq!(d.nations.len(), 18);
    let mut names = HashSet::new();
    let mut colors = HashSet::new();
    let mut cities = HashSet::new();
    for n in &d.nations {
        assert!(names.insert(n.name.clone()), "duplicate nation name {}", n.name);
        assert!(colors.insert(n.color), "duplicate colour for {}", n.id);
        assert!(!n.adjective.is_empty());
        assert!((2..=3).contains(&n.powers.len()), "{} powers", n.id);
        assert!(n.city_names.len() >= 12, "{} city names", n.id);
        assert!(n.leader_names.len() >= 6, "{} leader names", n.id);
        assert_eq!(n.desc.matches(". ").count() + 1, 2, "{}: desc should be two sentences", n.id);
        for c in &n.city_names {
            assert!(cities.insert(c.clone()), "city name {c} used twice");
        }
        for p in &n.powers {
            assert!(!p.name.is_empty() && !p.desc.is_empty() && !p.effects.is_empty(), "{}", n.id);
        }
    }
    // colours should be visually distinct
    let cs: Vec<_> = d.nations.iter().map(|n| n.color).collect();
    for i in 0..cs.len() {
        for j in i + 1..cs.len() {
            let dist = |a: u8, b: u8| (a as i32 - b as i32).abs();
            let dd = dist(cs[i].0, cs[j].0) + dist(cs[i].1, cs[j].1) + dist(cs[i].2, cs[j].2);
            assert!(dd >= 40, "{} and {} colours too close", d.nations[i].id, d.nations[j].id);
        }
    }
}

#[test]
fn special_keys_are_documented_ones() {
    let d = defs();
    let mut used = HashSet::new();
    for (ctx, e) in all_effects(&d) {
        if let Effect::Special(k) = e {
            assert!(SPECIALS.contains(&k.as_str()), "{ctx}: unknown Special '{k}'");
            used.insert(k.clone());
        }
    }
    assert_eq!(used.len(), SPECIALS.len(), "every documented special should be granted somewhere");
}

#[test]
fn first_nation_is_inert_in_test_worlds() {
    // World::new_flat gives every player nation 0; its powers must not change
    // costs or stats so other systems' tests see the raw data numbers.
    let d = defs();
    let w = World::new_flat(&d, 32, 32, 2);
    let m = &w.players[0].mods;
    assert!(m.specials.is_empty(), "first nation must not grant specials: {:?}", m.specials);
    for (i, u) in d.units.iter().enumerate() {
        let ut = UnitTypeId(i as u16);
        assert_eq!(w.unit_cost(&d, 0, ut), u.cost.round(), "{}", u.id);
        for s in [UnitStat::Hp, UnitStat::Damage, UnitStat::Speed, UnitStat::Sight, UnitStat::GatherRate] {
            let base = w.unit_type_stat(&d, NEUTRAL, ut, s);
            assert_eq!(w.unit_type_stat(&d, 0, ut, s), base, "{} {:?}", u.id, s);
        }
    }
    for (i, b) in d.buildings.iter().enumerate() {
        if b.category != BuildingCategory::Wonder {
            assert_eq!(w.building_cost(&d, 0, BuildingTypeId(i as u16)), b.cost.round(), "{}", b.id);
        }
    }
    for r in Resource::ALL {
        assert_eq!(m.gather_rate[r.idx()], 1.0);
        assert_eq!(m.gather_cap[r.idx()], d.rules.base_gather_cap[r]);
    }
    assert_eq!(m.pop_cap, d.rules.base_pop_cap);
    assert_eq!(m.city_limit, d.rules.base_city_limit);
}

#[test]
fn governments_and_leaders() {
    let d = defs();
    assert_eq!(d.governments.len(), 6);
    for tier in 1..=3u8 {
        assert_eq!(d.governments.iter().filter(|g| g.tier == tier).count(), 2, "tier {tier}");
    }
    let mut leader_ids = HashSet::new();
    for g in &d.governments {
        let lu = d.unit(d.unit_id(&g.leader).unwrap());
        assert_eq!(lu.class, UnitClass::Leader);
        assert_eq!(lu.pop, 0);
        assert!(leader_ids.insert(lu.line.clone()), "each government has its own leader line");
        assert_eq!(lu.line, format!("leader_{}", g.id));
        assert!(!g.effects.is_empty() && !g.desc.is_empty());
        let active = lu
            .abilities
            .iter()
            .filter(|a| matches!(a, Ability::Rally { .. } | Ability::ForcedMarch { .. } | Ability::Entrench { .. }))
            .count();
        assert!(active >= 1 && lu.abilities.len() >= 2, "{} needs an active ability and a passive aura", lu.id);
        // the leader must be available as soon as its tier can be unlocked
        let civic_level = [0u8, 1, 3, 5][g.tier as usize];
        assert!(lu.era <= civic_level - 1, "{} era {} too late for tier {}", lu.id, lu.era, g.tier);
    }
    let capitol = d.building(d.building_id("capitol").unwrap());
    assert!(capitol.government_seat && capitol.placement.max_per_player == Some(1));
}

#[test]
fn research_tracks() {
    let d = defs();
    for (tname, track) in [("martial", Track::Martial), ("civic", Track::Civic), ("commerce", Track::Commerce), ("science", Track::Science)] {
        for l in 1..=7u8 {
            let t = d.tech(d.tech_id(&format!("{tname}_{l}")).unwrap_or_else(|| panic!("{tname}_{l}")));
            assert_eq!(t.track, Some(track));
            assert_eq!(t.level, l);
            assert_eq!(t.era, l - 1);
            assert_eq!(t.building, "academy");
            if l > 1 {
                assert_eq!(t.requires, vec![format!("{tname}_{}", l - 1)]);
                let prev = d.tech(d.tech_id(&format!("{tname}_{}", l - 1)).unwrap());
                assert!(total(&t.cost) > total(&prev.cost) * 1.3);
            }
            let has = |f: &dyn Fn(&Effect) -> bool| t.effects.iter().any(|e| f(e));
            match track {
                Track::Martial => assert!(has(&|e| matches!(e, Effect::PopCap(n) if *n > 0))),
                Track::Civic => {
                    let gov = t.effects.iter().find_map(|e| if let Effect::UnlockGovernmentTier(x) = e { Some(*x) } else { None });
                    let city = has(&|e| matches!(e, Effect::CityLimit(1)));
                    match l {
                        1 | 3 | 5 => assert!(city && gov == Some((l + 1) / 2), "civic_{l}"),
                        _ => assert!(!city && gov.is_none(), "civic_{l}"),
                    }
                    assert!(has(&|e| matches!(e, Effect::Influence { .. })) && has(&|e| matches!(e, Effect::Attrition { .. })));
                    if l == 5 {
                        assert!(has(&|e| matches!(e, Effect::Special(s) if s == "lethal_attrition")));
                    }
                }
                Track::Commerce => {
                    for r in Resource::ALL {
                        assert!(has(&|e| matches!(e, Effect::GatherCapPct { res, pct } if *res == r && *pct >= 0.3)), "commerce_{l} {r:?}");
                    }
                }
                Track::Science => assert!(has(&|e| matches!(e, Effect::CostPct { target: CostTarget::Research, pct } if *pct < 0.0))),
            }
        }
    }
    // full martial track + other pop sources can reach (but not exceed the meaning of) the max pop cap
    let pop: i32 = all_effects(&d).iter().filter_map(|(_, e)| if let Effect::PopCap(n) = e { Some(*n) } else { None }).sum();
    assert!(d.rules.base_pop_cap as i32 + pop >= d.rules.max_pop_cap as i32);
    // oil is unlocked by the Steam-era Science level
    let well = d.building(d.building_id("oil_well").unwrap());
    assert_eq!(well.requires.as_deref(), Some("science_6"));
    assert_eq!(well.era, 5);
    let building_techs = d.techs.iter().filter(|t| t.track.is_none() && t.upgrade_to.is_none()).count();
    assert!((25..=40).contains(&building_techs), "{building_techs} building techs");
    for t in d.techs.iter().filter(|t| t.upgrade_to.is_none()) {
        assert!(!t.effects.is_empty() && !t.desc.is_empty(), "tech {}", t.id);
        let b = d.building(d.tech_building[d.tech_id(&t.id).unwrap().idx()]);
        assert!(b.era <= t.era, "tech {} (era {}) at {} (era {})", t.id, t.era, b.id, b.era);
        for r in &t.requires {
            assert!(d.tech(d.tech_id(r).unwrap()).era <= t.era, "{} requires a later tech", t.id);
        }
    }
}

#[test]
fn buildings_follow_design() {
    let d = defs();
    let b = |id: &str| d.building(d.building_id(id).unwrap());
    let city = b("city");
    assert!(city.is_city && city.advances_era && city.attack.is_some() && city.garrison > 0);
    assert_eq!(city.placement.min_city_distance, Some(20.0));
    assert_eq!(city.footprint, (4, 4));
    assert_eq!(city.influence, 14.0);
    for r in [Resource::Gold, Resource::Food] {
        assert!(city.effects.iter().any(|e| matches!(e, Effect::Income { res, per_min } if *res == r && *per_min > 0.0)));
    }
    let farm = b("farm");
    assert_eq!(farm.footprint, (3, 3));
    assert_eq!(farm.placement.max_per_city, Some(5));
    assert_eq!(farm.placement.near_city, Some(9.0));
    assert_eq!(farm.gather.as_ref().unwrap().max_workers, 4);
    let lc = b("lumber_camp").gather.clone().unwrap();
    assert!(lc.max_workers == 6 && lc.work_radius == 5.0 && lc.needs == Some(DepositKind::Forest));
    assert_eq!(b("mine").placement.on_deposit, Some(DepositKind::Ore));
    assert_eq!(b("oil_well").placement.on_deposit, Some(DepositKind::Oil));
    assert_eq!(b("oil_well").gather.as_ref().unwrap().max_workers, 4);
    assert_eq!(b("academy").gather.as_ref().unwrap().max_workers, 8);
    assert!(b("dock").placement.coastal);
    for id in ["tower", "fort"] {
        assert!(b(id).attack.is_some() && b(id).influence > 0.0 && b(id).garrison > 0);
    }
    for bd in &d.buildings {
        if !bd.is_city {
            assert!(bd.placement.own_territory, "{} should be built in own territory", bd.id);
        }
        if bd.category != BuildingCategory::Wonder {
            assert!(bd.wonder_points == 0);
        }
    }
    let wonders: Vec<&BuildingDef> = d.buildings.iter().filter(|b| b.category == BuildingCategory::Wonder).collect();
    assert_eq!(wonders.len(), 10);
    let eras: HashSet<u8> = wonders.iter().map(|w| w.era).collect();
    assert_eq!(eras.len(), 8, "wonders cover every era");
    for w in &wonders {
        assert!(w.id.starts_with("wonder_"));
        assert_eq!(w.footprint, (5, 5));
        assert_eq!(w.placement.max_per_player, Some(1));
        assert!((6..=20).contains(&w.wonder_points));
        assert!(!w.effects.is_empty() && w.influence > 0.0);
    }
    let mut ws = wonders.clone();
    ws.sort_by_key(|w| (w.era, w.wonder_points));
    for p in ws.windows(2) {
        assert!(p[1].wonder_points >= p[0].wonder_points, "later wonders give more points");
        assert!(total(&p[1].cost) >= total(&p[0].cost));
    }
}

#[test]
fn rares_and_rules() {
    let d = defs();
    assert_eq!(d.rares.len(), 8);
    for r in &d.rares {
        assert!(r.gold_per_min > 0.0 && !r.effects.is_empty() && !r.desc.is_empty(), "{}", r.id);
    }
    let rules = &d.rules;
    assert_eq!(rules.start_res.len(), 4);
    for w in rules.start_res.windows(2) {
        assert!(total(&w[1]) > total(&w[0]));
    }
    assert_eq!(rules.start_units, vec![("worker".to_string(), 5), ("scout".to_string(), 1)]);
    assert!(rules.base_pop_cap == 30 && rules.max_pop_cap == 200 && rules.base_city_limit == 2);
    for r in Resource::ALL {
        assert!(rules.base_gather_cap[r] > 0.0);
    }
    assert!(rules.attrition_frac_per_sec > 0.0 && rules.capture_hp_frac > 0.0 && rules.capture_time > 0.0);
    assert!(rules.caravan_gold_per_tile > 0.0 && rules.upgrade_cost_mult >= 2.0);
}
