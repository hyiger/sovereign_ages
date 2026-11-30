//! Human-readable descriptions of game data for tooltips and notifications.

use sovereign_sim::prelude::*;

fn pct(v: f32) -> String {
    let p = v * 100.0;
    if p >= 0.0 {
        format!("+{p:.0}%")
    } else {
        format!("{p:.0}%")
    }
}

pub fn class_name(c: UnitClass) -> &'static str {
    match c {
        UnitClass::Worker => "Worker",
        UnitClass::Scholar => "Scholar",
        UnitClass::Caravan => "Caravan",
        UnitClass::FishingBoat => "Fishing boat",
        UnitClass::Scout => "Scout",
        UnitClass::Spy => "Spy",
        UnitClass::Supply => "Supply",
        UnitClass::Leader => "Leader",
        UnitClass::LightInfantry => "Light infantry",
        UnitClass::HeavyInfantry => "Heavy infantry",
        UnitClass::RangedInfantry => "Ranged infantry",
        UnitClass::LightCavalry => "Light cavalry",
        UnitClass::HeavyCavalry => "Heavy cavalry",
        UnitClass::RangedCavalry => "Ranged cavalry",
        UnitClass::Siege => "Siege",
        UnitClass::Artillery => "Artillery",
        UnitClass::AntiAir => "Anti-air",
        UnitClass::Armor => "Armor",
        UnitClass::LightShip => "Light ship",
        UnitClass::HeavyShip => "Heavy ship",
        UnitClass::Submarine => "Submarine",
        UnitClass::Fighter => "Fighter",
        UnitClass::Bomber => "Bomber",
        UnitClass::Helicopter => "Helicopter",
    }
}

pub fn armor_name(a: ArmorClass) -> &'static str {
    match a {
        ArmorClass::Civilian => "Civilian",
        ArmorClass::Infantry => "Infantry",
        ArmorClass::Ranged => "Ranged",
        ArmorClass::Cavalry => "Cavalry",
        ArmorClass::Siege => "Siege",
        ArmorClass::Armored => "Armored",
        ArmorClass::Ship => "Ships",
        ArmorClass::Aircraft => "Aircraft",
        ArmorClass::Building => "Buildings",
    }
}

pub fn category_name(c: BuildingCategory) -> &'static str {
    match c {
        BuildingCategory::City => "City",
        BuildingCategory::Economy => "Economy",
        BuildingCategory::Military => "Military",
        BuildingCategory::Research => "Research",
        BuildingCategory::Defense => "Defense",
        BuildingCategory::Government => "Government",
        BuildingCategory::Wonder => "Wonders",
    }
}

pub fn track_name(t: Track) -> &'static str {
    match t {
        Track::Martial => "Martial",
        Track::Civic => "Civic",
        Track::Commerce => "Commerce",
        Track::Science => "Science",
    }
}

pub fn stance_name(s: Stance) -> &'static str {
    match s {
        Stance::Aggressive => "Aggressive",
        Stance::Defensive => "Defensive",
        Stance::StandGround => "Stand ground",
        Stance::Passive => "Passive",
    }
}

pub fn stance_desc(s: Stance) -> &'static str {
    match s {
        Stance::Aggressive => "Chase and engage any enemy in sight.",
        Stance::Defensive => "Engage enemies that come close, then return to post.",
        Stance::StandGround => "Never move on own initiative; attack only targets in range.",
        Stance::Passive => "Never attack automatically.",
    }
}

fn unit_filter(defs: &Defs, f: &UnitFilter) -> String {
    match f {
        UnitFilter::All => "all units".into(),
        UnitFilter::Military => "military units".into(),
        UnitFilter::Civilian => "civilians".into(),
        UnitFilter::Class(c) => format!("{} units", class_name(*c).to_lowercase()),
        UnitFilter::Armor(a) => format!("{} units", armor_name(*a).to_lowercase()),
        UnitFilter::Domain(Domain::Land) => "land units".into(),
        UnitFilter::Domain(Domain::Water) => "ships".into(),
        UnitFilter::Domain(Domain::Air) => "aircraft".into(),
        UnitFilter::Line(l) => defs.line_id(l).map(|i| defs.line(i).name.clone()).unwrap_or_else(|| l.clone()),
        UnitFilter::Unit(u) => defs.unit_id(u).map(|i| defs.unit(i).name.clone()).unwrap_or_else(|| u.clone()),
    }
}

fn building_filter(defs: &Defs, f: &BuildingFilter) -> String {
    match f {
        BuildingFilter::All => "all buildings".into(),
        BuildingFilter::Category(c) => format!("{} buildings", category_name(*c).to_lowercase()),
        BuildingFilter::Building(b) => defs.building_id(b).map(|i| defs.building(i).name.clone()).unwrap_or_else(|| b.clone()),
    }
}

fn unit_stat_name(s: UnitStat) -> &'static str {
    match s {
        UnitStat::Hp => "hit points",
        UnitStat::Damage => "attack",
        UnitStat::Range => "range",
        UnitStat::Speed => "speed",
        UnitStat::Sight => "line of sight",
        UnitStat::Armor => "armor",
        UnitStat::AttackSpeed => "attack speed",
        UnitStat::GatherRate => "gather rate",
        UnitStat::BuildRate => "build speed",
    }
}

fn building_stat_name(s: BuildingStat) -> &'static str {
    match s {
        BuildingStat::Hp => "hit points",
        BuildingStat::Damage => "attack",
        BuildingStat::Range => "range",
        BuildingStat::Armor => "armor",
        BuildingStat::Influence => "territory radius",
        BuildingStat::Sight => "line of sight",
        BuildingStat::Garrison => "garrison capacity",
    }
}

fn cost_target(defs: &Defs, t: &CostTarget) -> String {
    match t {
        CostTarget::Units(f) => unit_filter(defs, f),
        CostTarget::Buildings(f) => building_filter(defs, f),
        CostTarget::Research => "research".into(),
        CostTarget::EraAdvance => "era advancement".into(),
        CostTarget::LineUpgrades => "unit upgrades".into(),
    }
}

pub fn res_list(r: &Res) -> String {
    let v: Vec<String> = r.iter_nonzero().map(|(k, v)| format!("{v:.0} {}", k.name())).collect();
    if v.is_empty() {
        "nothing".into()
    } else {
        v.join(", ")
    }
}

fn special(key: &str) -> &'static str {
    match key {
        "free_first_farm" => "The first farm of each city is free",
        "instant_upgrade" => "Unit line upgrades complete instantly",
        "fast_capture" => "Capture buildings twice as fast",
        "city_heal" => "Units heal inside own territory",
        "no_attrition_taken" => "Immune to attrition",
        "lethal_attrition" => "Attrition in your territory can kill",
        "ship_cost_half_timber" => "Ships cost 50% less Timber",
        "scholar_double" => "Scholars generate 50% more Knowledge",
        "caravan_vision" => "Caravans see farther and reveal their route",
        "start_extra_city" => "Start with a second city",
        "free_workers_on_city" => "Each new city spawns 2 free workers",
        "loot_on_kill" => "Gain gold from kills",
        "knowledge_from_buildings" => "Every standing building produces Knowledge",
        "fast_build" => "Builders work 25% faster",
        "border_forts" => "Forts and towers project 50% more territory",
        "cavalry_regen" => "Cavalry regenerates out of combat",
        _ => "Special bonus",
    }
}

/// One-line description of an effect.
pub fn effect(defs: &Defs, e: &Effect) -> String {
    match e {
        Effect::GatherRate { res, pct: p } => format!("{} {} gather rate", pct(*p), res.name()),
        Effect::GatherCap { res, add } => format!("+{add:.0} {} gather cap/min", res.name()),
        Effect::GatherCapPct { res, pct: p } => format!("{} {} gather cap", pct(*p), res.name()),
        Effect::Income { res, per_min } => format!("+{per_min:.0} {}/min", res.name()),
        Effect::PopCap(n) => format!("{n:+} population cap"),
        Effect::CityLimit(n) => format!("{n:+} city limit"),
        Effect::Influence { pct: p } => format!("{} territory radius", pct(*p)),
        Effect::Attrition { pct: p } => format!("{} attrition dealt to invaders", pct(*p)),
        Effect::AttritionResist { pct: p } => format!("{:.0}% less attrition taken", p * 100.0),
        Effect::UnitStat { units, stat, pct: p } => {
            if *stat == UnitStat::Armor {
                format!("+{:.0}% armor for {}", p * 100.0, unit_filter(defs, units))
            } else {
                format!("{} {} for {}", pct(*p), unit_stat_name(*stat), unit_filter(defs, units))
            }
        }
        Effect::BuildingStat { buildings, stat, pct: p } => {
            format!("{} {} for {}", pct(*p), building_stat_name(*stat), building_filter(defs, buildings))
        }
        Effect::CostPct { target, pct: p } => format!("{} cost of {}", pct(*p), cost_target(defs, target)),
        Effect::TimePct { target, pct: p } => format!("{} time for {}", pct(*p), cost_target(defs, target)),
        Effect::CaravanIncome { pct: p } => format!("{} caravan income", pct(*p)),
        Effect::MarketBonus { pct: p } => format!("{} better market prices", pct(*p)),
        Effect::HealRate { pct: p } => format!("{} healing", pct(*p)),
        Effect::Loot { pct: p } => format!("Loot {:.0}% of killed units' cost", p * 100.0),
        Effect::StartResources(r) => format!("Start with extra {}", res_list(r)),
        Effect::FreeUnits { line, count } => {
            let n = defs.line_id(line).map(|l| defs.line(l).name.clone()).unwrap_or_else(|| line.clone());
            format!("Start with {count} extra {n}")
        }
        Effect::UnlockGovernmentTier(t) => format!("Unlocks tier {t} governments"),
        Effect::Special(k) => special(k).into(),
    }
}

pub fn ability(a: &Ability) -> (String, String, Option<f32>) {
    match a {
        Ability::Capture => ("Capture".into(), "Can capture weakened enemy cities and buildings.".into(), None),
        Ability::Supply { radius, heal_per_sec } => {
            ("Supply".into(), format!("Allies within {radius:.0} tiles ignore attrition and heal {heal_per_sec:.1} hp/s."), None)
        }
        Ability::Heal { radius, heal_per_sec } => ("Heal".into(), format!("Heals allies within {radius:.0} tiles ({heal_per_sec:.1} hp/s)."), None),
        Ability::Stealth => ("Stealth".into(), "Invisible to enemies unless detected or attacking.".into(), None),
        Ability::Detector { radius } => ("Detector".into(), format!("Reveals stealthed units within {radius:.0} tiles."), None),
        Ability::Rally { radius, damage_pct, duration, cooldown } => (
            "Rally".into(),
            format!("Units within {radius:.0} tiles gain +{:.0}% attack for {duration:.0}s.", damage_pct * 100.0),
            Some(*cooldown),
        ),
        Ability::ForcedMarch { radius, speed_pct, duration, cooldown } => (
            "Forced March".into(),
            format!("Units within {radius:.0} tiles gain +{:.0}% speed for {duration:.0}s.", speed_pct * 100.0),
            Some(*cooldown),
        ),
        Ability::Entrench { radius, armor_add, duration, cooldown } => (
            "Entrench".into(),
            format!("Units within {radius:.0} tiles gain +{:.0}% armor for {duration:.0}s.", armor_add * 100.0),
            Some(*cooldown),
        ),
        Ability::Sabotage { duration, cooldown } => ("Sabotage".into(), format!("Disable an enemy building's production for {duration:.0}s."), Some(*cooldown)),
        Ability::Demolish { pct: p } => ("Demolish".into(), format!("{} damage against buildings.", pct(*p)), None),
        Ability::Regenerate { per_sec } => ("Regenerate".into(), format!("Regenerates {per_sec:.1} hp/s out of combat."), None),
    }
}

pub fn command_error(defs: &Defs, e: &CommandError) -> String {
    let _ = defs;
    match e {
        CommandError::NotOwner => "That isn't yours.".into(),
        CommandError::InvalidTarget => "Invalid target.".into(),
        CommandError::CannotAfford => "Not enough resources.".into(),
        CommandError::PopCapReached => "Population cap reached — research Martial to raise it.".into(),
        CommandError::QueueFull => "Production queue is full.".into(),
        CommandError::NotAvailable(s) => s.clone(),
        CommandError::BadPlacement(s) => format!("Can't build there: {s}"),
        CommandError::CityLimit => "City limit reached — research Civic to found more cities.".into(),
    }
}

/// Short text for a unit's current order.
pub fn order(defs: &Defs, world: &World, o: &Order) -> String {
    let name_of = |id: EntityId| -> String {
        match world.entities.get(id) {
            Some(e) => match e.kind {
                EntityKind::Unit(u) => defs.unit(u).name.clone(),
                EntityKind::Building(b) => {
                    let bs = e.b();
                    if !bs.name.is_empty() {
                        bs.name.clone()
                    } else {
                        defs.building(b).name.clone()
                    }
                }
            },
            None => "target".into(),
        }
    };
    match o {
        Order::Idle => "Idle".into(),
        Order::Move { attack_move: true, .. } => "Attack-moving".into(),
        Order::Move { .. } => "Moving".into(),
        Order::Attack { target } => format!("Attacking {}", name_of(*target)),
        Order::Gather { building } => format!("Working at {}", name_of(*building)),
        Order::Build { target } => {
            if world.entities.get(*target).is_some_and(|e| e.is_constructed()) {
                format!("Repairing {}", name_of(*target))
            } else {
                format!("Building {}", name_of(*target))
            }
        }
        Order::Garrison { target } => format!("Garrisoning {}", name_of(*target)),
        Order::Patrol { .. } => "Patrolling".into(),
        Order::Follow { target } => format!("Following {}", name_of(*target)),
        Order::Capture { target } => format!("Capturing {}", name_of(*target)),
        Order::Trade { from, to, .. } => format!("Trading {} ↔ {}", name_of(*from), name_of(*to)),
        Order::WorkRare { .. } => "Working a rare resource".into(),
        Order::Explore { returning: true, .. } => "Returning home from exploring".into(),
        Order::Explore { .. } => "Exploring".into(),
    }
}

pub fn entity_name(defs: &Defs, e: &Entity) -> String {
    match e.kind {
        EntityKind::Unit(u) => defs.unit(u).name.clone(),
        EntityKind::Building(b) => {
            let bs = e.b();
            if defs.building(b).is_city && !bs.name.is_empty() {
                bs.name.clone()
            } else {
                defs.building(b).name.clone()
            }
        }
    }
}
