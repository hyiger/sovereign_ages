use super::battle::{apply_battle_scenario, BattleScenario};
use super::map::{self, *};
use super::*;
use crate::game::Game;
use crate::setup::Controller;
use std::sync::Arc;

fn defs() -> Arc<Defs> {
    Arc::new(crate::data::load_embedded())
}

fn setup(empires: u8, seed: u64) -> CampaignSetup {
    CampaignSetup { seed, empires, ..Default::default() }
}

/// Play `rounds` full rounds: the human ends turns and auto-resolves every battle.
fn autoplay(c: &mut Campaign, d: &Defs, rounds: u32) {
    for _ in 0..rounds {
        if c.status != CampaignStatus::Ongoing {
            break;
        }
        while c.pending.is_some() {
            c.auto_resolve(d).unwrap();
            c.advance(d);
        }
        if c.status != CampaignStatus::Ongoing {
            break;
        }
        c.end_turn(d).unwrap();
        while c.pending.is_some() {
            c.auto_resolve(d).unwrap();
            c.advance(d);
        }
    }
}

fn check_invariants(c: &Campaign) {
    // armies stand in provinces their owner holds, unless an attack is pending
    for a in &c.armies {
        let pending_attacker = c.pending.as_ref().is_some_and(|b| b.army == a.id);
        assert!(pending_attacker || c.owner(a.province) == a.owner, "army {} of {} stranded in {}", a.id, a.owner, map::province(a.province).name);
        assert!(!a.troops.is_empty(), "empty army {}", a.id);
        assert!(c.empire(a.owner).alive || a.owner == HUMAN, "dead empire still has armies");
    }
    // at most one army per owner per province (outside a pending split attack)
    if c.pending.is_none() {
        for a in &c.armies {
            assert_eq!(c.armies.iter().filter(|b| b.province == a.province && b.owner == a.owner).count(), 1);
        }
    }
    // every province held by a live empire
    for p in &c.provinces {
        assert!((p.owner as usize) < c.empires.len());
        assert!(c.empire(p.owner).alive || c.status != CampaignStatus::Ongoing);
    }
    for e in &c.empires {
        assert!(e.cards_held() <= MAX_CARDS_HELD);
    }
}

// ---------------------------------------------------------------- map

#[test]
fn map_has_about_thirty_named_provinces() {
    let ps = provinces();
    assert!((28..=34).contains(&ps.len()), "{} provinces", ps.len());
    for (i, p) in ps.iter().enumerate() {
        assert!(!p.name.is_empty());
        assert!(ps.iter().filter(|q| q.name == p.name).count() == 1, "duplicate name {}", p.name);
        assert!(p.tribute >= 1 && p.tribute <= 8);
        assert_eq!(province_by_name(p.name), Some(i as ProvinceId));
    }
}

#[test]
fn adjacency_is_symmetric_and_connected() {
    let ps = provinces();
    for (i, p) in ps.iter().enumerate() {
        assert!(!p.adj.is_empty(), "{} is isolated", p.name);
        assert!(!p.adj.contains(&(i as u8)), "{} borders itself", p.name);
        let mut sorted = p.adj.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted, p.adj, "{} adjacency not sorted/unique", p.name);
        for &q in p.adj {
            assert!((q as usize) < ps.len());
            assert!(ps[q as usize].adj.contains(&(i as u8)), "{} -> {} not symmetric", p.name, ps[q as usize].name);
        }
    }
    for &(a, b) in sea_links() {
        assert!(are_adjacent(a, b), "sea link {a}-{b} missing from adjacency");
        assert!(is_sea_link(b, a));
    }
    // every province reachable from every other
    let d = graph_distances(0);
    for (i, &v) in d.iter().enumerate() {
        assert!(v != u32::MAX, "{} unreachable", ps[i].name);
    }
    // islands are only reachable through sea links
    for (i, p) in ps.iter().enumerate() {
        for &q in p.adj {
            if ps[q as usize].land != p.land {
                assert!(is_sea_link(i as u8, q), "{} - {} cross water without a sea link", p.name, ps[q as usize].name);
            }
        }
    }
}

#[test]
fn polygons_are_valid_and_disjoint() {
    let ps = provinces();
    for p in ps {
        let o = p.outline;
        assert!(o.len() >= 3, "{} outline too short", p.name);
        for &(x, y) in o {
            assert!((0.0..=MAP_W).contains(&x) && (0.0..=MAP_H).contains(&y), "{} point out of map", p.name);
        }
        let area = signed_area(o).abs();
        assert!(area > 400.0, "{} too small ({area})", p.name);
        // simple polygon: no two non-adjacent edges cross
        let n = o.len();
        for i in 0..n {
            for j in i + 2..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                assert!(!segments_cross(o[i], o[(i + 1) % n], o[j], o[(j + 1) % n]), "{} self-intersects at edges {i}/{j}", p.name);
            }
        }
        assert!(point_in_polygon(o, p.label), "{} label outside its outline", p.name);
        // triangulation covers the polygon exactly
        let tris = triangulate(o);
        assert_eq!(tris.len(), n - 2, "{} triangulation count", p.name);
        let tri_area: f32 = tris.iter().map(|t| signed_area(&[o[t[0] as usize], o[t[1] as usize], o[t[2] as usize]]).abs()).sum();
        assert!((tri_area - area).abs() < area * 0.002 + 1.0, "{} triangulation area {tri_area} vs {area}", p.name);
    }
    // no overlaps: labels are inside exactly one province, edges never cross
    for (i, p) in ps.iter().enumerate() {
        assert_eq!(province_at(p.label.0, p.label.1), Some(i as ProvinceId), "{} label picks another province", p.name);
        for q in ps.iter().skip(i + 1) {
            for k in 0..p.outline.len() {
                let (a, b) = (p.outline[k], p.outline[(k + 1) % p.outline.len()]);
                for m in 0..q.outline.len() {
                    let (c, d) = (q.outline[m], q.outline[(m + 1) % q.outline.len()]);
                    assert!(!segments_cross(a, b, c, d), "{} and {} overlap", p.name, q.name);
                }
            }
        }
    }
    // land neighbours actually share a border (common vertices)
    for (i, p) in ps.iter().enumerate() {
        for &q in p.adj {
            if is_sea_link(i as u8, q) {
                continue;
            }
            let shared = p.outline.iter().filter(|v| ps[q as usize].outline.contains(v)).count();
            assert!(shared >= 2, "{} and {} are adjacent but share no border", p.name, ps[q as usize].name);
        }
    }
}

#[test]
fn capitals_give_balanced_regions() {
    let d = defs();
    for n in 4..=6u8 {
        let names = capital_names(n as usize);
        assert_eq!(names.len(), n as usize);
        for name in names {
            assert!(province_by_name(name).is_some(), "unknown capital {name}");
        }
        let c = Campaign::new(&d, setup(n, 3));
        assert_eq!(c.empires.len(), n as usize);
        for (i, e) in c.empires.iter().enumerate() {
            assert_eq!(c.owner(e.capital), i as EmpireId);
            assert!(c.province_count_of(i as EmpireId) >= 4, "empire {i} starts with too few provinces");
            assert!(c.armies_of(i as EmpireId).count() >= 1);
        }
        assert!(c.empires[0].human && c.empires.iter().skip(1).all(|e| !e.human));
    }
}

// ---------------------------------------------------------------- rules

#[test]
fn troops_arithmetic() {
    let t = Troops::new(10, 5, 3, 2);
    assert_eq!(t.total(), 20);
    let l = t.losses(0.5);
    assert_eq!(l.total(), 10);
    assert!(t.contains(&l));
    assert_eq!(t.losses(0.0), Troops::ZERO);
    assert_eq!(t.losses(1.0), t);
    let h = t.half();
    assert!(t.contains(&h) && !h.is_empty() && h != t);
    assert_eq!(Troops::new(1, 1, 0, 0).half().total(), 1);
}

#[test]
fn roles_map_to_unit_lines() {
    let d = defs();
    for r in [Role::Infantry, Role::Ranged] {
        assert!(role_line(&d, r).is_some(), "no line for {:?}", r);
        assert!(role_available(&d, r, 0));
    }
    for r in Role::ALL {
        if let Some(l) = role_line(&d, r) {
            assert!(r.classes().contains(&d.line(l).class));
        }
    }
}

#[test]
fn turn_flow_income_and_eras() {
    let d = defs();
    let mut c = Campaign::new(&d, CampaignSetup { era_every: 2, ..setup(5, 7) });
    assert_eq!(c.turn, 1);
    assert!(c.is_human_turn());
    let income = c.income(HUMAN);
    assert!(income >= 15, "income {income}");
    assert_eq!(c.human().treasury, c.setup.start_treasury + income);

    // purchases
    let cap = c.human().capital;
    let before = c.army_at(cap).unwrap().troops.total();
    c.buy_troops(&d, cap, Role::Infantry, 2).unwrap();
    assert_eq!(c.army_at(cap).unwrap().troops.total(), before + 2);
    assert_eq!(c.buy_troops(&d, cap, Role::Infantry, 1000), Err(CampaignError::NotEnoughTribute));
    let enemy = (0..province_count() as u8).find(|&p| c.owner(p) != HUMAN).unwrap();
    assert_eq!(c.buy_troops(&d, enemy, Role::Infantry, 1), Err(CampaignError::NotYourProvince));
    let t0 = c.human().treasury;
    c.buy_card(Card::Stockpile).unwrap();
    assert_eq!(c.human().treasury, t0 - Card::Stockpile.cost());
    assert_eq!(c.human().card_count(Card::Stockpile), 1);

    // a peaceful move inside our own territory
    let army = c.army_at(cap).unwrap().id;
    let dest = c.legal_moves(army).into_iter().find(|&q| c.owner(q) == HUMAN).expect("own neighbour");
    let r = c.move_army(&d, army, dest, Some(Troops::new(1, 0, 0, 0))).unwrap();
    assert!(matches!(r, MoveResult::Moved | MoveResult::Merged));
    assert!(c.army_at(cap).is_some(), "rest of the army stays");
    let moved_army = c.armies.iter().find(|a| a.province == dest && a.owner == HUMAN).unwrap();
    assert!(moved_army.moved);
    assert_eq!(c.move_army(&d, moved_army.id, cap, None), Err(CampaignError::AlreadyMoved));

    // end turn: AIs act, round advances, income arrives
    let treasury = c.human().treasury;
    c.end_turn(&d).unwrap();
    while c.pending.is_some() {
        c.auto_resolve(&d).unwrap();
        c.advance(&d);
    }
    assert_eq!(c.turn, 2);
    assert!(c.is_human_turn() || c.status != CampaignStatus::Ongoing);
    if c.status == CampaignStatus::Ongoing && c.owner(cap) == HUMAN {
        assert!(c.human().treasury > treasury);
    }
    assert!(c.armies_of(HUMAN).all(|a| !a.moved), "moves reset each round");
    // era advances every 2 turns
    autoplay(&mut c, &d, 1);
    if c.status == CampaignStatus::Ongoing {
        assert_eq!(c.turn, 3);
        assert_eq!(c.era, 1.min(Campaign::max_era(&d)));
    }
    check_invariants(&c);
}

/// A human army on a front line and an enemy province it can attack.
fn front_army(c: &mut Campaign) -> (u32, ProvinceId, ProvinceId) {
    let (from, target) = (0..province_count() as ProvinceId)
        .filter(|&p| c.owner(p) == HUMAN)
        .find_map(|p| map::province(p).adj.iter().copied().find(|&q| c.owner(q) != HUMAN).map(|q| (p, q)))
        .expect("the human has a front line");
    let army = match c.army_at(from) {
        Some(a) if a.owner == HUMAN => a.id,
        _ => c.spawn_army(HUMAN, from, Troops::new(6, 4, 0, 0)),
    };
    (army, from, target)
}

#[test]
fn attack_creates_pending_battle_and_resolves() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(4, 11));
    let (army, from, target) = front_army(&mut c);
    // make the army overwhelming and attack a neighbour
    c.empires[0].treasury = 500;
    c.buy_troops(&d, from, Role::Infantry, 40).unwrap();
    let defender = c.owner(target);
    assert_eq!(c.move_army(&d, army, target, None).unwrap(), MoveResult::Battle);
    assert!(c.pending.is_some());
    assert_eq!(c.end_turn(&d), Err(CampaignError::BattlePending));
    let odds = c.pending_odds(&d).unwrap();
    assert!(odds > 0.8, "odds {odds}");
    c.cancel_attack().unwrap();
    assert!(c.pending.is_none());
    assert!(!c.army(army).unwrap().moved);
    c.move_army(&d, army, target, None).unwrap();
    let rep = c.resolve_battle(BattleSide::Attacker).unwrap();
    assert!(rep.attacker_won() && !rep.auto);
    assert_eq!(c.owner(target), HUMAN);
    assert_eq!(c.army(army).unwrap().province, target);
    assert!(c.armies.iter().all(|a| !(a.province == target && a.owner == defender)));
    check_invariants(&c);
}

#[test]
fn auto_resolve_is_deterministic() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(5, 21));
    let (army, _, target) = front_army(&mut c);
    c.move_army(&d, army, target, None).unwrap();
    let mut a = c.clone();
    let mut b = c.clone();
    let ra = a.auto_resolve(&d).unwrap();
    let rb = b.auto_resolve(&d).unwrap();
    assert_eq!(ra, rb);
    assert_eq!(a.save().unwrap(), b.save().unwrap());
    // the attacker never loses more than it had
    assert!(ra.attacker_before.contains(&ra.attacker_losses));
}

#[test]
fn odds_respond_to_strength_and_terrain() {
    let d = defs();
    let c = Campaign::new(&d, setup(4, 2));
    let q = province_by_name("Iskarrow").unwrap();
    let weak = predict_odds(&c, Troops::new(3, 0, 0, 0), q);
    let strong = predict_odds(&c, Troops::new(30, 10, 0, 0), q);
    assert!(weak < strong && (0.0..=1.0).contains(&weak) && (0.0..=1.0).contains(&strong));
    // mountains defend better than plains
    let plains = battle::side_strength(Troops::new(10, 0, 0, 0), &[], ProvinceTerrain::Plains, false, 0, 0);
    let peaks = battle::side_strength(Troops::new(10, 0, 0, 0), &[], ProvinceTerrain::Mountains, false, 0, 0);
    assert!(peaks > plains);
    // forts help, siege counters forts
    let fort = battle::side_strength(Troops::new(10, 0, 0, 0), &[], ProvinceTerrain::Plains, false, 2, 0);
    let breached = battle::side_strength(Troops::new(10, 0, 0, 0), &[], ProvinceTerrain::Plains, false, 2, 6);
    assert!(fort > plains && breached < fort);
    let _ = d;
}

fn predict_odds(c: &Campaign, t: Troops, q: ProvinceId) -> f32 {
    battle::predict_attack(c, t, q)
}

#[test]
fn ai_turns_are_sane_over_many_rounds() {
    let d = defs();
    for seed in [1u64, 5, 9] {
        for n in [4u8, 6] {
            let mut c = Campaign::new(&d, setup(n, seed));
            for _ in 0..25 {
                autoplay(&mut c, &d, 1);
                check_invariants(&c);
                if c.status != CampaignStatus::Ongoing {
                    break;
                }
                assert!(c.is_human_turn());
            }
            // the AIs actually fought
            assert!(!c.reports.is_empty(), "no battles in 25 rounds (seed {seed}, {n} empires)");
            // AIs spend their tribute instead of hoarding it
            for (i, e) in c.empires.iter().enumerate().skip(1) {
                if e.alive {
                    assert!(e.treasury < 200, "AI {i} hoards {} tribute", e.treasury);
                }
            }
        }
    }
}

#[test]
fn ai_defends_threatened_capital() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(4, 4));
    // park a huge human army next to AI 1's capital
    let ai_cap = c.empire(1).capital;
    let nb = map::province(ai_cap).adj.iter().copied().find(|&q| c.owner(q) != 1).unwrap_or(map::province(ai_cap).adj[0]);
    c.provinces[nb as usize].owner = HUMAN;
    c.armies.retain(|a| a.province != nb);
    c.spawn_army(HUMAN, nb, Troops::new(30, 10, 0, 0));
    c.empires[1].treasury = 60;
    let before = c.army_at(ai_cap).map_or(0, |a| a.troops.total());
    super::ai::purchase(&mut c, &d, 1);
    let after = c.army_at(ai_cap).map_or(0, |a| a.troops.total());
    assert!(after > before, "AI did not reinforce its threatened capital");
    // and the capital army does not march away
    if let Some(super::ai::Decision::Move { army, troops, .. }) = super::ai::next_move(&c, &d, 1) {
        if c.army(army).unwrap().province == ai_cap {
            assert!(troops.is_some(), "capital army left entirely while threatened");
        }
    }
}

#[test]
fn victory_and_defeat() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(4, 8));
    for p in &mut c.provinces {
        p.owner = HUMAN;
    }
    c.check_status();
    assert_eq!(c.status, CampaignStatus::Won);

    let mut c = Campaign::new(&d, setup(4, 8));
    let cap = c.human().capital;
    c.provinces[cap as usize].owner = 1;
    c.armies.retain(|a| a.owner != HUMAN);
    c.check_status();
    assert_eq!(c.status, CampaignStatus::Lost);
    assert_eq!(c.end_turn(&d), Err(CampaignError::GameOver));
}

#[test]
fn elimination_removes_empire() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(4, 12));
    // give empire 3 a single province adjacent to a strong human army, then take it
    let keep = c.empire(3).capital;
    for p in 0..province_count() as u8 {
        if c.owner(p) == 3 && p != keep {
            c.provinces[p as usize].owner = 2;
        }
    }
    c.armies.retain(|a| a.owner != 3 || a.province == keep);
    for a in &mut c.armies {
        if a.owner == 3 {
            a.troops = Troops::new(1, 0, 0, 0);
        }
    }
    let from = map::province(keep).adj[0];
    c.provinces[from as usize].owner = HUMAN;
    c.armies.retain(|a| a.province != from);
    let army = c.spawn_army(HUMAN, from, Troops::new(40, 10, 0, 0));
    c.move_army(&d, army, keep, None).unwrap();
    let rep = c.resolve_battle(BattleSide::Attacker).unwrap();
    assert_eq!(rep.eliminated, Some(3));
    assert!(rep.capital_taken);
    assert!(!c.empire(3).alive);
    assert_eq!(c.armies_of(3).count(), 0);
    check_invariants(&c);
}

#[test]
fn cards_are_played_and_consumed() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(4, 13));
    c.empires[0].treasury = 200;
    c.buy_card(Card::Veterans).unwrap();
    c.buy_card(Card::HeadStart).unwrap();
    let (army, _, target) = front_army(&mut c);
    c.move_army(&d, army, target, None).unwrap();
    let base = c.pending_odds(&d).unwrap();
    assert_eq!(c.set_battle_cards(vec![Card::Fortify]), Err(CampaignError::CardNotHeld));
    assert_eq!(c.set_battle_cards(vec![Card::Veterans; 4]), Err(CampaignError::TooManyCards));
    c.set_battle_cards(vec![Card::Veterans, Card::HeadStart]).unwrap();
    assert!(c.pending_odds(&d).unwrap() > base);
    let (setup, viewer) = c.pending_setup(&d).unwrap();
    assert_eq!(viewer, 0);
    let scen = BattleScenario::parse(setup.scenario.as_deref().unwrap()).unwrap();
    assert!(scen.head_start[0] && !scen.head_start[1]);
    c.auto_resolve(&d).unwrap();
    assert_eq!(c.human().card_count(Card::Veterans), 0);
    assert_eq!(c.human().card_count(Card::HeadStart), 0);
}

#[test]
fn battle_setup_is_valid_and_game_accepts_it() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(5, 17));
    c.empires[0].treasury = 300;
    c.buy_card(Card::Fortify).unwrap();
    c.buy_card(Card::Levy).unwrap();
    let (army, _, target) = front_army(&mut c);
    c.move_army(&d, army, target, None).unwrap();
    c.set_battle_cards(vec![Card::Fortify, Card::Levy]).unwrap();
    let b = c.pending.clone().unwrap();
    let (ms, viewer) = c.pending_setup(&d).unwrap();
    assert_eq!(viewer, 0);
    assert_eq!(ms.players.len(), 2);
    assert_eq!(ms.players[0].team, 0);
    assert_eq!(ms.players[1].team, 1);
    assert_eq!(ms.players[0].controller, Controller::Human);
    assert!(matches!(ms.players[1].controller, Controller::Ai { .. }));
    assert_eq!(ms.map_kind, map::province(target).terrain.map_kind());
    assert!(ms.victory.conquest && ms.victory.capital_loss);
    assert_eq!(ms.start_era, c.era);
    for p in &ms.players {
        for (line, n) in &p.bonus_units {
            assert!(d.line_id(line).is_some(), "unknown line {line}");
            assert!(*n > 0);
        }
        if let Some(n) = &p.nation {
            assert!(d.nation_id(n).is_some());
        }
    }
    let att_units: u32 = ms.players[0].bonus_units.iter().map(|(_, n)| *n as u32).sum();
    assert!(att_units >= b.attacker_troops.total(), "army troops missing from the battle");
    let scen = BattleScenario::parse(ms.scenario.as_deref().unwrap()).unwrap();
    assert_eq!(scen.forts[0], 1);
    assert!(scen.towers[1] >= 1);

    // the game accepts it and the scenario raises the defences
    let mut game = Game::new(d.clone(), ms.clone());
    assert_eq!(game.world.players.len(), 2);
    let buildings = |g: &Game, p: u8| g.world.entities.iter().filter(|e| e.owner == p && e.is_building()).count();
    let (b0, b1) = (buildings(&game, 0), buildings(&game, 1));
    assert!(apply_battle_scenario(&d, &mut game.world));
    assert!(buildings(&game, 0) > b0, "attacker fort not placed");
    assert!(buildings(&game, 1) > b1, "defender towers not placed");
    game.run_ticks(20);

    // non-campaign matches are untouched
    let mut plain = crate::game::quick_game(d.clone(), 3);
    assert!(!apply_battle_scenario(&d, &mut plain.world));

    // the real-time result maps back onto the campaign
    let rep = c.resolve_battle(battle::winner_from_team(Some(1))).unwrap();
    assert!(!rep.attacker_won());
    assert_eq!(c.owner(target), b.defender);
    check_invariants(&c);
}

#[test]
fn scenario_encoding_round_trips() {
    let s = BattleScenario { forts: [1, 2], towers: [0, 3], head_start: [true, false] };
    assert_eq!(BattleScenario::parse(&s.encode()), Some(s));
    assert_eq!(BattleScenario::parse("skirmish"), None);
    assert_eq!(BattleScenario::parse("campaign"), Some(BattleScenario::default()));
}

#[test]
fn save_load_round_trip() {
    let d = defs();
    let mut c = Campaign::new(&d, setup(6, 33));
    autoplay(&mut c, &d, 4);
    c.empires[0].treasury += 50;
    let _ = c.buy_card(Card::Scholars);
    let s = c.save().unwrap();
    let mut l = Campaign::load(&s).unwrap();
    assert_eq!(l.save().unwrap(), s);
    // both continue identically
    autoplay(&mut c, &d, 3);
    autoplay(&mut l, &d, 3);
    assert_eq!(c.save().unwrap(), l.save().unwrap());
    assert!(Campaign::load("not a save").is_err());
}

#[test]
fn whole_campaigns_are_deterministic() {
    let d = defs();
    let mut a = Campaign::new(&d, setup(5, 99));
    let mut b = Campaign::new(&d, setup(5, 99));
    autoplay(&mut a, &d, 12);
    autoplay(&mut b, &d, 12);
    assert_eq!(a.save().unwrap(), b.save().unwrap());
    let mut other = Campaign::new(&d, setup(5, 100));
    autoplay(&mut other, &d, 12);
    assert_ne!(a.save().unwrap(), other.save().unwrap());
}

#[test]
fn campaign_saved_mid_ai_round_resumes() {
    // A save taken after the player resolved a defence (the AI round is still
    // running, nothing pending) must continue with `advance` after loading.
    let d = defs();
    for seed in 1..40u64 {
        let mut c = Campaign::new(&d, setup(5, seed));
        for _ in 0..12 {
            if c.status != CampaignStatus::Ongoing {
                break;
            }
            if c.pending.is_none() {
                c.end_turn(&d).unwrap();
            }
            if c.pending.as_ref().is_some_and(|b| b.defender == HUMAN) {
                c.auto_resolve(&d).unwrap();
                if c.status != CampaignStatus::Ongoing || c.is_human_turn() || c.pending.is_some() {
                    break;
                }
                let mut l = Campaign::load(&c.save().unwrap()).unwrap();
                assert!(!l.is_human_turn() && l.pending.is_none());
                l.advance(&d);
                assert!(l.is_human_turn() || l.pending.is_some() || l.status != CampaignStatus::Ongoing, "loaded campaign is stuck");
                check_invariants(&l);
                return;
            }
            while c.pending.is_some() {
                c.auto_resolve(&d).unwrap();
                c.advance(&d);
            }
        }
    }
    panic!("no seed produced an AI attack on the player");
}

#[test]
fn corrupt_saves_are_rejected() {
    let d = defs();
    let c = Campaign::new(&d, setup(4, 5));
    let mut bad = c.clone();
    bad.armies[0].owner = 9;
    assert!(Campaign::load(&bad.save().unwrap()).is_err());
    let mut bad = c.clone();
    bad.armies[0].province = 200;
    assert!(Campaign::load(&bad.save().unwrap()).is_err());
    let mut bad = c.clone();
    bad.active = 7;
    assert!(Campaign::load(&bad.save().unwrap()).is_err());
    assert!(Campaign::load(&c.save().unwrap()).is_ok());
}
