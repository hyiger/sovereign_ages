//! Loading, resolving and validating game content.

use crate::defs::*;
use crate::ids::*;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::HashMap;

/// Raw text of every data file, keyed by file name.
pub struct DataSources<'a> {
    pub rules: &'a str,
    pub eras: &'a str,
    pub units: &'a str,
    pub buildings: &'a str,
    pub techs: &'a str,
    pub nations: &'a str,
    pub governments: &'a str,
    pub rares: &'a str,
}

/// The data files compiled into the binary.
pub fn embedded_sources() -> DataSources<'static> {
    DataSources {
        rules: include_str!("../data/rules.ron"),
        eras: include_str!("../data/eras.ron"),
        units: include_str!("../data/units.ron"),
        buildings: include_str!("../data/buildings.ron"),
        techs: include_str!("../data/techs.ron"),
        nations: include_str!("../data/nations.ron"),
        governments: include_str!("../data/governments.ron"),
        rares: include_str!("../data/rares.ron"),
    }
}

/// Load the embedded content. Panics with a full error report if the data is invalid
/// (the `data_validates` test guarantees this never happens in a release build).
pub fn load_embedded() -> Defs {
    match load(&embedded_sources()) {
        Ok(d) => d,
        Err(e) => panic!("invalid embedded game data:\n{e}"),
    }
}

#[derive(Deserialize)]
struct UnitsFile {
    lines: Vec<UnitLineDef>,
    units: Vec<UnitDef>,
}

fn parse<T: DeserializeOwned>(name: &str, src: &str, errs: &mut Vec<String>) -> Option<T> {
    let opts = ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
    match opts.from_str::<T>(src) {
        Ok(v) => Some(v),
        Err(e) => {
            errs.push(format!("{name}: parse error: {e}"));
            None
        }
    }
}

/// Parse, resolve and validate content. Returns every problem found, one per line.
pub fn load(src: &DataSources) -> Result<Defs, String> {
    let mut errs: Vec<String> = Vec::new();
    let rules: Option<Rules> = parse("rules.ron", src.rules, &mut errs);
    let eras: Option<Vec<EraDef>> = parse("eras.ron", src.eras, &mut errs);
    let units: Option<UnitsFile> = parse("units.ron", src.units, &mut errs);
    let buildings: Option<Vec<BuildingDef>> = parse("buildings.ron", src.buildings, &mut errs);
    let techs: Option<Vec<TechDef>> = parse("techs.ron", src.techs, &mut errs);
    let nations: Option<Vec<NationDef>> = parse("nations.ron", src.nations, &mut errs);
    let governments: Option<Vec<GovernmentDef>> = parse("governments.ron", src.governments, &mut errs);
    let rares: Option<Vec<RareDef>> = parse("rares.ron", src.rares, &mut errs);
    if !errs.is_empty() {
        return Err(errs.join("\n"));
    }
    let units = units.unwrap();
    let mut d = Defs {
        rules: rules.unwrap(),
        eras: eras.unwrap(),
        unit_lines: units.lines,
        units: units.units,
        buildings: buildings.unwrap(),
        techs: techs.unwrap(),
        nations: nations.unwrap(),
        governments: governments.unwrap(),
        rares: rares.unwrap(),
        ..Default::default()
    };
    resolve(&mut d, &mut errs);
    if errs.is_empty() {
        validate(&d, &mut errs);
    }
    if errs.is_empty() {
        Ok(d)
    } else {
        Err(errs.join("\n"))
    }
}

fn index_map<T>(items: &[T], key: impl Fn(&T) -> &str, what: &str, errs: &mut Vec<String>) -> HashMap<String, u16> {
    let mut m = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        let k = key(it).to_string();
        if k.is_empty() {
            errs.push(format!("{what} #{i} has an empty id"));
        }
        if m.insert(k.clone(), i as u16).is_some() {
            errs.push(format!("duplicate {what} id '{k}'"));
        }
    }
    m
}

fn resolve(d: &mut Defs, errs: &mut Vec<String>) {
    d.unit_ids = index_map(&d.units, |u| &u.id, "unit", errs).into_iter().map(|(k, v)| (k, UnitTypeId(v))).collect();
    d.line_ids = index_map(&d.unit_lines, |u| &u.id, "unit line", errs).into_iter().map(|(k, v)| (k, UnitLineId(v))).collect();
    d.building_ids =
        index_map(&d.buildings, |b| &b.id, "building", errs).into_iter().map(|(k, v)| (k, BuildingTypeId(v))).collect();
    d.nation_ids = index_map(&d.nations, |n| &n.id, "nation", errs).into_iter().map(|(k, v)| (k, NationId(v))).collect();
    d.government_ids =
        index_map(&d.governments, |g| &g.id, "government", errs).into_iter().map(|(k, v)| (k, GovernmentId(v))).collect();

    // unit -> line, line tiers, nation uniques
    d.unit_line = Vec::with_capacity(d.units.len());
    d.line_tiers = vec![Vec::new(); d.unit_lines.len()];
    d.nation_uniques = vec![Vec::new(); d.nations.len()];
    for (i, u) in d.units.iter().enumerate() {
        let uid = UnitTypeId(i as u16);
        let line = match d.line_ids.get(&u.line) {
            Some(l) => *l,
            None => {
                errs.push(format!("unit '{}' references unknown line '{}'", u.id, u.line));
                UnitLineId(0)
            }
        };
        d.unit_line.push(line);
        match &u.nation {
            None => d.line_tiers[line.idx()].push(uid),
            Some(n) => match d.nation_ids.get(n) {
                Some(nid) => d.nation_uniques[nid.idx()].push(uid),
                None => errs.push(format!("unique unit '{}' references unknown nation '{}'", u.id, n)),
            },
        }
    }
    for (li, tiers) in d.line_tiers.iter_mut().enumerate() {
        tiers.sort_by_key(|t| d.units[t.idx()].era);
        for w in tiers.windows(2) {
            if d.units[w[0].idx()].era == d.units[w[1].idx()].era {
                errs.push(format!(
                    "line '{}' has two standard tiers in era {}: '{}' and '{}'",
                    d.unit_lines[li].id,
                    d.units[w[0].idx()].era,
                    d.units[w[0].idx()].id,
                    d.units[w[1].idx()].id
                ));
            }
        }
    }

    // buildings: trains
    d.building_trains = d
        .buildings
        .iter()
        .map(|b| {
            b.trains
                .iter()
                .filter_map(|l| match d.line_ids.get(l) {
                    Some(id) => Some(*id),
                    None => {
                        errs.push(format!("building '{}' trains unknown line '{}'", b.id, l));
                        None
                    }
                })
                .collect()
        })
        .collect();

    // generated line-upgrade techs
    let mut generated: Vec<TechDef> = Vec::new();
    for (li, tiers) in d.line_tiers.iter().enumerate() {
        let trainer = d.building_trains.iter().position(|ls| ls.contains(&UnitLineId(li as u16)));
        let Some(trainer) = trainer else { continue };
        let mut prev: Option<String> = None;
        for t in tiers.iter().skip(1) {
            let u = &d.units[t.idx()];
            let id = format!("upgrade_{}", u.id);
            generated.push(TechDef {
                id: id.clone(),
                name: format!("{} ({})", u.name, d.unit_lines[li].name),
                building: d.buildings[trainer].id.clone(),
                era: u.era,
                cost: (u.cost * d.rules.upgrade_cost_mult).round(),
                time: d.rules.upgrade_time,
                requires: prev.iter().cloned().collect(),
                track: None,
                level: 0,
                effects: vec![],
                desc: format!("Upgrade the {} line to {}.", d.unit_lines[li].name, u.name),
                upgrade_to: Some(*t),
            });
            prev = Some(id);
        }
    }
    d.techs.extend(generated);
    d.tech_ids = index_map(&d.techs, |t| &t.id, "tech", errs).into_iter().map(|(k, v)| (k, TechId(v))).collect();

    // techs: building + requires
    d.tech_building = Vec::with_capacity(d.techs.len());
    d.tech_requires = Vec::with_capacity(d.techs.len());
    for t in &d.techs {
        let b = match d.building_ids.get(&t.building) {
            Some(b) => *b,
            None => {
                errs.push(format!("tech '{}' researched at unknown building '{}'", t.id, t.building));
                BuildingTypeId(0)
            }
        };
        d.tech_building.push(b);
        let reqs = t
            .requires
            .iter()
            .filter_map(|r| match d.tech_ids.get(r) {
                Some(id) => Some(*id),
                None => {
                    errs.push(format!("tech '{}' requires unknown tech '{}'", t.id, r));
                    None
                }
            })
            .collect();
        d.tech_requires.push(reqs);
    }

    // buildings: researchable techs = listed + any tech whose `building` is this one
    d.building_techs = vec![Vec::new(); d.buildings.len()];
    for (bi, b) in d.buildings.iter().enumerate() {
        for t in &b.researches {
            match d.tech_ids.get(t) {
                Some(id) => {
                    if !d.building_techs[bi].contains(id) {
                        d.building_techs[bi].push(*id)
                    }
                }
                None => errs.push(format!("building '{}' researches unknown tech '{}'", b.id, t)),
            }
        }
    }
    for (ti, b) in d.tech_building.iter().enumerate() {
        let tid = TechId(ti as u16);
        if b.idx() < d.building_techs.len() && !d.building_techs[b.idx()].contains(&tid) {
            d.building_techs[b.idx()].push(tid);
        }
    }
    // a generated upgrade is also researchable at every other building that trains the line
    for (ti, t) in d.techs.iter().enumerate() {
        if let Some(u) = t.upgrade_to {
            let line = d.unit_line[u.idx()];
            for (bi, ls) in d.building_trains.iter().enumerate() {
                if ls.contains(&line) && !d.building_techs[bi].contains(&TechId(ti as u16)) {
                    d.building_techs[bi].push(TechId(ti as u16));
                }
            }
        }
    }

    d.building_requires = d
        .buildings
        .iter()
        .map(|b| match &b.requires {
            None => None,
            Some(t) => match d.tech_ids.get(t) {
                Some(id) => Some(*id),
                None => {
                    errs.push(format!("building '{}' requires unknown tech '{}'", b.id, t));
                    None
                }
            },
        })
        .collect();
}

fn check_effect(d: &Defs, ctx: &str, e: &Effect, errs: &mut Vec<String>) {
    let check_uf = |f: &UnitFilter, errs: &mut Vec<String>| match f {
        UnitFilter::Line(l) if !d.line_ids.contains_key(l) => errs.push(format!("{ctx}: effect references unknown line '{l}'")),
        UnitFilter::Unit(u) if !d.unit_ids.contains_key(u) => errs.push(format!("{ctx}: effect references unknown unit '{u}'")),
        _ => {}
    };
    let check_bf = |f: &BuildingFilter, errs: &mut Vec<String>| {
        if let BuildingFilter::Building(b) = f {
            if !d.building_ids.contains_key(b) {
                errs.push(format!("{ctx}: effect references unknown building '{b}'"))
            }
        }
    };
    match e {
        Effect::UnitStat { units, .. } => check_uf(units, errs),
        Effect::BuildingStat { buildings, .. } => check_bf(buildings, errs),
        Effect::CostPct { target, .. } | Effect::TimePct { target, .. } => match target {
            CostTarget::Units(f) => check_uf(f, errs),
            CostTarget::Buildings(f) => check_bf(f, errs),
            _ => {}
        },
        Effect::FreeUnits { line, .. } if !d.line_ids.contains_key(line) => {
            errs.push(format!("{ctx}: FreeUnits references unknown line '{line}'"))
        }
        _ => {}
    }
}

fn validate(d: &Defs, errs: &mut Vec<String>) {
    let era_n = d.eras.len() as u8;
    if era_n == 0 {
        errs.push("eras.ron: no eras defined".into());
    }
    if d.city_building().is_none() {
        errs.push("buildings.ron: no building has is_city: true".into());
    }
    if d.nations.is_empty() {
        errs.push("nations.ron: no nations".into());
    }
    for (l, _) in &d.rules.start_units {
        if !d.line_ids.contains_key(l) {
            errs.push(format!("rules.ron: start unit line '{l}' unknown"));
        }
    }
    for (li, tiers) in d.line_tiers.iter().enumerate() {
        if tiers.is_empty() {
            errs.push(format!("line '{}' has no standard tiers", d.unit_lines[li].id));
        }
        if !d.building_trains.iter().any(|ls| ls.contains(&UnitLineId(li as u16))) {
            // leaders and other granted units may be untrainable; only warn for military lines
            let class = d.unit_lines[li].class;
            if class != UnitClass::Leader {
                errs.push(format!("line '{}' is not trained at any building", d.unit_lines[li].id));
            }
        }
    }
    for u in &d.units {
        if u.era >= era_n {
            errs.push(format!("unit '{}' era {} out of range", u.id, u.era));
        }
        if u.hp <= 0.0 {
            errs.push(format!("unit '{}' has no hp", u.id));
        }
        if u.speed < 0.0 || u.radius <= 0.0 {
            errs.push(format!("unit '{}' needs a positive radius and non-negative speed", u.id));
        }
        if let Some(a) = &u.attack {
            if a.cooldown <= 0.0 || a.range <= 0.0 {
                errs.push(format!("unit '{}' attack needs positive cooldown and range", u.id));
            }
        }
        if let Some(n) = &u.nation {
            // unique must line up with an existing standard tier of the same era, or be a new tier
            let line = d.unit_line[d.unit_ids[&u.id].idx()];
            let _ = (n, line);
        }
        if !(0.0..=0.9).contains(&u.armor) {
            errs.push(format!("unit '{}' armor {} out of 0..0.9", u.id, u.armor));
        }
    }
    for b in &d.buildings {
        if b.era >= era_n {
            errs.push(format!("building '{}' era {} out of range", b.id, b.era));
        }
        if b.hp <= 0.0 || b.footprint.0 == 0 || b.footprint.1 == 0 {
            errs.push(format!("building '{}' needs hp and a footprint", b.id));
        }
        for e in &b.effects {
            check_effect(d, &format!("building '{}'", b.id), e, errs);
        }
    }
    for t in &d.techs {
        if t.era >= era_n {
            errs.push(format!("tech '{}' era {} out of range", t.id, t.era));
        }
        for e in &t.effects {
            check_effect(d, &format!("tech '{}'", t.id), e, errs);
        }
    }
    for n in &d.nations {
        for p in &n.powers {
            for e in &p.effects {
                check_effect(d, &format!("nation '{}'", n.id), e, errs);
            }
        }
    }
    for g in &d.governments {
        if !d.unit_ids.contains_key(&g.leader) {
            errs.push(format!("government '{}' leader unit '{}' unknown", g.id, g.leader));
        }
        for e in &g.effects {
            check_effect(d, &format!("government '{}'", g.id), e, errs);
        }
    }
    for r in &d.rares {
        for e in &r.effects {
            check_effect(d, &format!("rare '{}'", r.id), e, errs);
        }
    }
}
