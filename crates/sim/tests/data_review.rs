//! Review regression tests for the shipped content: leader ability layout,
//! DESIGN.md §1 speed ranges, modifier stacking headroom, originality of names,
//! attack sanity and Founding-era affordability.

use sovereign_sim::prelude::*;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(sovereign_sim::data::load_embedded())
}

fn is_active(a: &Ability) -> bool {
    matches!(a, Ability::Rally { .. } | Ability::ForcedMarch { .. } | Ability::Entrench { .. })
}

fn is_aura(a: &Ability) -> bool {
    matches!(a, Ability::Supply { .. } | Ability::Heal { .. })
}

/// DESIGN.md §6: each leader has one active ability (Rally, Forced March or
/// Entrench) plus a passive aura. The active ability comes first so
/// `UseAbility { ability: 0 }` always triggers it.
#[test]
fn leaders_have_one_active_ability_and_one_aura() {
    let d = defs();
    let mut kinds = [0usize; 3];
    for g in &d.governments {
        let lu = d.unit(d.unit_id(&g.leader).unwrap());
        assert_eq!(lu.abilities.len(), 2, "{}: one active + one aura, got {:?}", lu.id, lu.abilities);
        assert!(is_active(&lu.abilities[0]), "{}: first ability must be the active one", lu.id);
        assert!(is_aura(&lu.abilities[1]), "{}: second ability must be a passive aura", lu.id);
        match lu.abilities[0] {
            Ability::Rally { .. } => kinds[0] += 1,
            Ability::ForcedMarch { .. } => kinds[1] += 1,
            Ability::Entrench { .. } => kinds[2] += 1,
            _ => unreachable!(),
        }
        if let Ability::Supply { radius, heal_per_sec } | Ability::Heal { radius, heal_per_sec } = lu.abilities[1] {
            assert!(radius > 0.0 && heal_per_sec > 0.0, "{}", lu.id);
        }
    }
    assert!(kinds.iter().all(|k| *k >= 1), "every active ability kind is used by some leader: {kinds:?}");
}

/// DESIGN.md §1 walking speeds: infantry 1.9-2.2, cavalry 3.2-3.8, vehicles
/// 2.8-4, ships 2.6-4.5, aircraft 7-10. Nation uniques may be slower (war
/// elephants) but never faster than the class ceiling.
#[test]
fn unit_speeds_follow_design_ranges() {
    let d = defs();
    for u in &d.units {
        if u.class == UnitClass::Leader {
            continue;
        }
        let s = u.speed;
        let range = match (u.domain, u.armor_class, u.class) {
            (Domain::Air, _, _) => Some((7.0, 10.0)),
            (Domain::Water, _, _) => Some((2.6, 4.5)),
            (_, _, UnitClass::LightInfantry | UnitClass::HeavyInfantry | UnitClass::RangedInfantry) => Some((1.9, 2.2)),
            (_, ArmorClass::Cavalry, _) => Some((3.2, 3.8)),
            // motor vehicles: armoured hulls and Machine/Digital era land machines
            (_, ArmorClass::Armored, _) => Some((2.8, 4.0)),
            (_, _, c) if u.era >= 6 && !c.is_civilian() && c != UnitClass::Spy => Some((2.8, 4.0)),
            _ => None,
        };
        let Some((lo, hi)) = range else { continue };
        assert!(s <= hi + 1e-4, "{} speed {s} above the DESIGN ceiling {hi}", u.id);
        if u.nation.is_none() {
            assert!(s >= lo - 1e-4, "{} speed {s} below the DESIGN floor {lo}", u.id);
        }
    }
}

fn fully_developed_mods(d: &Defs, nation: usize, gov: Option<usize>) -> Mods {
    let mut p = PlayerState::new(0, "P".into(), NationId(nation as u16), 0, (0, 0, 0), Controller::Human, d);
    p.techs = vec![true; d.techs.len()];
    p.era = d.era_count() - 1;
    p.government = gov.map(|g| GovernmentId(g as u16));
    let mut extra: Vec<&Effect> = Vec::new();
    for b in d.buildings.iter().filter(|b| b.category == BuildingCategory::Wonder) {
        extra.extend(b.effects.iter());
    }
    for r in &d.rares {
        extra.extend(r.effects.iter());
    }
    Mods::compute(d, &p, &extra)
}

/// Additive percentage modifiers must leave real headroom above the clamps in
/// `Mods::compute` (cost/time multipliers floor at 0.1, attrition resist caps at
/// 1.0) even for a nation holding every tech, every wonder and every rare.
/// Regression: Science track + Council + two library wonders + Ysmaren used to
/// sum to -90 % research cost, pinning research at the 10 % engine floor.
#[test]
fn modifier_stacking_stays_clear_of_engine_clamps() {
    let d = defs();
    let govs: Vec<Option<usize>> = std::iter::once(None).chain((0..d.governments.len()).map(Some)).collect();
    for n in 0..d.nations.len() {
        for &g in &govs {
            let m = fully_developed_mods(&d, n, g);
            let ctx = format!("{} / {:?}", d.nations[n].id, g.map(|g| d.governments[g].id.clone()));
            assert!(m.research_cost >= 0.25 - 1e-4, "{ctx}: research cost x{}", m.research_cost);
            assert!(m.research_time >= 0.5, "{ctx}: research time x{}", m.research_time);
            assert!(m.upgrade_cost >= 0.4 && m.upgrade_time >= 0.4, "{ctx}: upgrades x{} / x{}", m.upgrade_cost, m.upgrade_time);
            assert!(m.era_cost >= 0.7 && m.era_time >= 0.7, "{ctx}: era x{} / x{}", m.era_cost, m.era_time);
            for (i, u) in d.units.iter().enumerate() {
                assert!(m.unit_cost[i] >= 0.6, "{ctx}: {} cost x{}", u.id, m.unit_cost[i]);
                assert!(m.unit_time[i] >= 0.25, "{ctx}: {} train time x{}", u.id, m.unit_time[i]);
            }
            for (i, b) in d.buildings.iter().enumerate() {
                assert!(m.building_cost[i] >= 0.6, "{ctx}: {} cost x{}", b.id, m.building_cost[i]);
                assert!(m.building_time[i] >= 0.4, "{ctx}: {} build time x{}", b.id, m.building_time[i]);
            }
            assert!(m.attrition_resist <= 0.9 + 1e-4, "{ctx}: attrition resist {}", m.attrition_resist);
            assert!(m.pop_cap <= d.rules.max_pop_cap);
            for r in Resource::ALL {
                assert!(m.gather_rate[r.idx()].is_finite() && m.gather_cap[r.idx()].is_finite());
            }
        }
    }
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect()
}

/// Content must be original: no real-world nations or peoples and no proper
/// names lifted from existing games or fantasy settings.
#[test]
fn names_are_original() {
    let d = defs();
    const REAL: &[&str] = &[
        "england", "english", "britain", "british", "france", "french", "germany", "german", "spain", "spanish", "portugal",
        "china", "chinese", "japan", "japanese", "korea", "korean", "rome", "roman", "greece", "greek", "egypt", "egyptian",
        "persia", "persian", "mongol", "mongols", "aztec", "aztecs", "maya", "mayan", "inca", "russia", "russian", "turk",
        "turks", "turkish", "ottoman", "byzantine", "viking", "vikings", "norse", "celt", "celts", "celtic", "zulu", "nubia",
        "nubian", "bantu", "lakota", "iroquois", "dutch", "america", "american", "iberia", "carthage", "babylon", "assyria",
        "hittite", "sumer", "songhai", "ethiopia", "india", "indian", "arabia", "poland", "polish", "sweden", "prussia",
    ];
    const GAMES: &[&str] = &[
        "selune", "morogh", "khemri", "skyforge", "sunspire", "saltmarsh", "skyhawk", "windrider", "azeroth", "stormwind",
        "ironforge", "orgrimmar", "tamriel", "skyrim", "whiterun", "gondor", "mordor", "rivendell", "hyrule", "narnia",
        "westeros", "winterfell", "faerun", "waterdeep", "baldur", "cadia", "eternia", "kalimdor", "lordaeron",
    ];
    let mut names: Vec<(String, String)> = Vec::new();
    let mut push = |ctx: String, s: &str| names.push((ctx, s.to_string()));
    for n in &d.nations {
        push(format!("nation {}", n.id), &n.id);
        push(format!("nation {}", n.id), &n.name);
        push(format!("nation {}", n.id), &n.adjective);
        for c in &n.city_names {
            push(format!("city of {}", n.id), c);
        }
        for l in &n.leader_names {
            push(format!("leader of {}", n.id), l);
        }
        for p in &n.powers {
            push(format!("power of {}", n.id), &p.name);
        }
    }
    for u in &d.units {
        push(format!("unit {}", u.id), &u.id);
        push(format!("unit {}", u.id), &u.name);
    }
    for b in &d.buildings {
        push(format!("building {}", b.id), &b.id);
        push(format!("building {}", b.id), &b.name);
    }
    for t in d.techs.iter().filter(|t| t.upgrade_to.is_none()) {
        push(format!("tech {}", t.id), &t.name);
    }
    for g in &d.governments {
        push(format!("government {}", g.id), &g.name);
    }
    for r in &d.rares {
        push(format!("rare {}", r.id), &r.name);
    }
    for (ctx, s) in &names {
        let joined = s.to_lowercase().replace([' ', '-', '\''], "");
        for w in words(s) {
            assert!(!REAL.contains(&w.as_str()), "{ctx}: '{s}' names a real-world nation or people");
        }
        for g in GAMES {
            assert!(!joined.contains(g), "{ctx}: '{s}' reuses a name from an existing game or setting ('{g}')");
        }
        assert!(!joined.contains("dunmorrow"), "{ctx}: '{s}' is too close to an existing game's place name");
    }
}

/// Every attack can hit something, and direct-fire units can see as far as
/// they shoot (only siege engines rely on spotters for their extra reach).
#[test]
fn attacks_are_usable() {
    let d = defs();
    let civ_ok = |u: &UnitDef| u.class.is_civilian();
    for u in &d.units {
        let Some(a) = &u.attack else { continue };
        let t = &a.targets;
        assert!(t.land || t.water || t.air || t.buildings, "{} attack has no targets", u.id);
        assert!(a.damage > 0.0 && a.cooldown > 0.0 && a.range > 0.0, "{}", u.id);
        assert!(a.min_range < a.range, "{} min range must be below range", u.id);
        assert!(a.bonus_vs.iter().all(|(_, k)| *k > 0.0), "{}", u.id);
        if u.class != UnitClass::Siege && !civ_ok(u) {
            assert!(a.range <= u.sight + 1e-4, "{} outranges its own sight ({} > {})", u.id, a.range, u.sight);
        }
        if a.range > 1.5 {
            assert!(a.projectile_speed > 0.0, "{} ranged attack needs a projectile speed", u.id);
        }
    }
    for b in &d.buildings {
        if let Some(a) = &b.attack {
            assert!(a.range <= b.sight + 1e-4, "{} outranges its sight", b.id);
            assert!(a.targets.land, "{} defence must shoot land units", b.id);
        }
    }
}

/// Founding-era content never needs Gold, and only Science I needs Knowledge,
/// so a fresh start (which has no Knowledge) can always make progress; the
/// Bronze advance itself needs only Food and Timber.
#[test]
fn founding_era_content_is_affordable_from_the_start() {
    let d = defs();
    for u in d.units.iter().filter(|u| u.era == 0 && u.class != UnitClass::Leader) {
        assert!(u.cost.gold == 0.0 && u.cost.knowledge == 0.0 && u.cost.fuel == 0.0, "unit {}", u.id);
    }
    for b in d.buildings.iter().filter(|b| b.era == 0) {
        assert!(b.cost.gold == 0.0 && b.cost.knowledge == 0.0 && b.cost.fuel == 0.0, "building {}", b.id);
    }
    for t in d.techs.iter().filter(|t| t.era == 0) {
        assert!(t.cost.gold == 0.0 && t.cost.fuel == 0.0, "tech {}", t.id);
        if t.id != "science_1" {
            assert_eq!(t.cost.knowledge, 0.0, "tech {}", t.id);
        }
    }
    let bronze = &d.eras[1].cost;
    assert!(bronze.gold == 0.0 && bronze.knowledge == 0.0 && bronze.ore == 0.0 && bronze.fuel == 0.0);
    // enough cheap Founding techs to meet the Bronze min_techs without Knowledge
    let free = d.techs.iter().filter(|t| t.era == 0 && t.upgrade_to.is_none() && t.cost.knowledge == 0.0).count();
    assert!(free >= d.eras[1].min_techs as usize + 2);
    // only the Digital advance needs Fuel
    for (i, e) in d.eras.iter().enumerate() {
        assert_eq!(e.cost.fuel > 0.0, i == 7, "era {i} fuel cost");
    }
}

/// `World::new_flat` gives every test player nation 0. Its unique units must
/// only replace late tiers so other systems' early-era tests see the standard
/// tiers from `defs.line_tiers`.
#[test]
fn first_nation_uniques_only_touch_late_tiers() {
    let d = defs();
    for &u in &d.nation_uniques[0] {
        assert!(d.unit(u).era >= 4, "nation 0 unique {} replaces an early tier", d.unit(u).id);
    }
    let w = World::new_flat(&d, 32, 32, 1);
    let p = &w.players[0];
    for (li, tiers) in d.line_tiers.iter().enumerate() {
        for (k, t) in tiers.iter().enumerate() {
            if d.unit(*t).era < 4 {
                assert_eq!(p.line_tiers[li][k], *t, "line {} tier {k}", d.unit_lines[li].id);
            }
        }
    }
}
