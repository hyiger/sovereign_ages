//! Scripted playthroughs: the Market, caravan trade routes and rare resources.
//! Player 0 is driven with `Command`s only; the opponent is idle.

mod playthrough_util;
use playthrough_util::*;
use sovereign_sim::prelude::*;
use sovereign_sim::systems::economy;

/// Compact fingerprint of a player's modifiers (failure messages stay readable).
fn mods_sig(m: &Mods) -> u64 {
    let s = format!("{m:?}");
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

fn builders(p: &Pilot, n: usize) -> Vec<EntityId> {
    p.my_units("worker").into_iter().take(n).collect()
}

fn build_near(p: &mut Pilot, id: &str, near: Vec2, n: usize) -> EntityId {
    let b = p.build(id, near, builders(p, n));
    p.wait_built(b, 240.0);
    b
}

/// Deathmatch start, Bronze Era, with a market a few tiles from the capital.
fn bronze_with_market(kind: MapKind, seed: u64) -> (Pilot, EntityId) {
    let mut p = Pilot::new(setup(kind, MapSize::Small, seed, StartResources::Deathmatch));
    let city = p.capital();
    let cpos = p.pos(city);
    let academy = build_near(&mut p, "academy", cpos, 3);
    p.research_wait(academy, "martial_1", 60.0);
    p.research_wait(academy, "civic_1", 60.0);
    p.advance_wait(city, 60.0);
    // a market about 12 tiles out so caravan legs are real walks
    let mid = Vec2::new(p.w().map.w as f32, p.w().map.h as f32) * 0.5;
    let dir = (mid - cpos).normalize();
    let o = p
        .find_site_for(0, "market", cpos + dir * 11.0, 8, |_, o| Map::footprint_center(o, (3, 3)).distance(cpos) >= 9.0)
        .expect("market site");
    let m = p.build_at("market", o, builders(&p, 4));
    p.wait_built(m, 120.0);
    (p, m)
}

#[test]
fn market_buy_sell_and_price_drift() {
    let mut p = Pilot::new(setup(MapKind::Continental, MapSize::Small, 41, StartResources::Deathmatch));
    // no market yet: refused
    let r = p.try_cmd(Command::MarketSell { res: Resource::Food, amount: 100.0 });
    assert!(r.is_err(), "selling without a market: {r:?}");
    drop(p);
    let (mut p, _market) = bronze_with_market(MapKind::Continental, 41);
    let d = p.d();
    let base = d.rules.market_base_price;
    let drift = d.rules.market_drift;
    assert!((p.w().market.buy_price(Resource::Food) - base).abs() < 1e-3);

    // sell 300 Food: three lots at falling prices, 70 % of the buy price
    let g0 = p.p().res.gold;
    let f0 = p.p().res.food;
    p.cmd(Command::MarketSell { res: Resource::Food, amount: 300.0 });
    let got = p.p().res.gold - g0;
    let want = (base + (base - drift) + (base - 2.0 * drift)) * 0.7 * p.p().mods.market_bonus;
    assert!((got - want).abs() < 1.0, "sale paid {got:.2}, expected {want:.2}");
    assert!((f0 - p.p().res.food - 300.0).abs() < 2.0, "300 Food left the stockpile");
    let fp = p.w().market.buy_price(Resource::Food);
    assert!((fp - (base - 3.0 * drift)).abs() < 0.05, "selling lowers the price: {fp}");
    assert!((p.w().market.sell_price(Resource::Food) - fp * 0.7).abs() < 1e-3);

    // buy 200 Timber: two lots at rising prices
    let g1 = p.p().res.gold;
    let t1 = p.p().res.timber;
    p.cmd(Command::MarketBuy { res: Resource::Timber, amount: 200.0 });
    let paid = g1 - p.p().res.gold;
    let want = (base + (base + drift)) / p.p().mods.market_bonus;
    assert!((paid - want).abs() < 1.0, "purchase cost {paid:.2}, expected {want:.2}");
    assert!((p.p().res.timber - t1 - 200.0).abs() < 2.0);
    let tp = p.w().market.buy_price(Resource::Timber);
    assert!((tp - (base + 2.0 * drift)).abs() < 0.05, "buying raises the price: {tp}");

    // Gold and Knowledge do not trade; overdrafts are refused
    assert!(p.try_cmd(Command::MarketSell { res: Resource::Gold, amount: 100.0 }).is_err());
    assert!(p.try_cmd(Command::MarketBuy { res: Resource::Knowledge, amount: 100.0 }).is_err());
    let all_food = p.p().res.food + 500.0;
    assert!(p.try_cmd(Command::MarketSell { res: Resource::Food, amount: all_food }).is_err());

    // prices recover 1 % of base per 10 s
    let fp0 = p.w().market.buy_price(Resource::Food);
    let tp0 = p.w().market.buy_price(Resource::Timber);
    p.run(30.0);
    let fp1 = p.w().market.buy_price(Resource::Food);
    let tp1 = p.w().market.buy_price(Resource::Timber);
    assert!((fp1 - fp0 - base * 0.03).abs() < 0.1, "food recovered {fp0:.2} -> {fp1:.2}");
    assert!((tp0 - tp1 - base * 0.03).abs() < 0.1, "timber recovered {tp0:.2} -> {tp1:.2}");
    p.run(600.0);
    assert!((p.w().market.buy_price(Resource::Food) - base).abs() < 1e-3, "back at base and no overshoot");
}

/// Caravans shuttle between the capital and the market, and between two cities;
/// each completed leg pays distance × caravan_gold_per_tile × caravan income.
#[test]
fn caravan_trade_routes_pay_gold() {
    let (mut p, market) = bronze_with_market(MapKind::Steppe, 42);
    let d = p.d();
    let city = p.capital();
    let caravans = p.train_wait(market, "caravan", 2, 120.0);
    // route 1: capital <-> market
    p.cmd(Command::Trade { units: vec![caravans[0]], from: city, to: market });
    // invalid routes are refused
    let farm_o = p.find_site("farm", p.pos(city), 12).unwrap();
    let farm = p.build_at("farm", farm_o, builders(&p, 2));
    p.wait_built(farm, 60.0);
    assert!(p.try_cmd(Command::Trade { units: vec![caravans[1]], from: city, to: farm }).is_err(), "farm is no trade post");
    assert!(p.try_cmd(Command::Trade { units: vec![caravans[1]], from: city, to: city }).is_err(), "route needs two ends");

    // route 2: capital <-> a second city
    let cpos = p.pos(city);
    let mid = Vec2::new(p.w().map.w as f32, p.w().map.h as f32) * 0.5;
    let site = p
        .find_site_for(0, "city", cpos + (mid - cpos).normalize() * 24.0, 14, |_, o| Map::footprint_center(o, (4, 4)).distance(cpos) >= 20.0)
        .expect("second city site");
    let c2 = p.build_at("city", site, builders(&p, 5));
    p.wait_built(c2, 200.0);
    p.cmd(Command::Trade { units: vec![caravans[1]], from: city, to: c2 });

    let v1 = economy::trade_value(&d, p.w(), 0, city, market);
    let v2 = economy::trade_value(&d, p.w(), 0, city, c2);
    let dist2 = p.pos(city).distance(p.pos(c2));
    assert!((v2 - dist2 * d.rules.caravan_gold_per_tile * p.p().mods.caravan_income).abs() < 1e-3);
    assert!(v1 > 1.0 && v2 > v1, "route values {v1} {v2}");

    let trips = |p: &Pilot, c: EntityId| p.e(c).u().bh.trips;
    let gold_from_trade = |p: &Pilot| p.p().stats.gathered.gold;
    // run until both caravans completed a few legs
    let ok = p.run_until(400.0, |p| trips(p, caravans[0]) >= 4 && trips(p, caravans[1]) >= 3);
    assert!(ok, "trips: market route {} / city route {}", trips(&p, caravans[0]), trips(&p, caravans[1]));
    // measure the pay of the next legs exactly: gather everything except the trickle
    let (t0a, t0b) = (trips(&p, caravans[0]), trips(&p, caravans[1]));
    let g0 = gold_from_trade(&p);
    let start = p.time();
    p.run_until(300.0, |p| trips(p, caravans[0]) >= t0a + 4 && trips(p, caravans[1]) >= t0b + 2);
    let legs_a = trips(&p, caravans[0]) - t0a;
    let legs_b = trips(&p, caravans[1]) - t0b;
    let trickle = p.p().mods.income[Resource::Gold.idx()] / 60.0 * (p.time() - start);
    let earned = gold_from_trade(&p) - g0 - trickle;
    let expected = legs_a as f32 * v1 + legs_b as f32 * v2;
    assert!((earned - expected).abs() < 3.0, "trade earned {earned:.1}, expected {expected:.1} ({legs_a} x {v1:.2} + {legs_b} x {v2:.2})");
    // a caravan route whose market is lost stops paying (the order ends)
    p.cmd(Command::Delete { entities: vec![market] });
    p.run(2.0);
    assert!(!matches!(p.e(caravans[0]).u().order, Order::Trade { .. }), "route ends with its market");
}

/// A caravan working a rare deposit earns its gold per minute and applies the
/// rare's effects while it stays; leaving removes them.
#[test]
fn caravan_works_a_rare_resource() {
    for (kind, seed) in [(MapKind::Continental, 43), (MapKind::Desert, 44), (MapKind::Tundra, 45)] {
        let (mut p, market) = bronze_with_market(kind, seed);
        let d = p.d();
        let cpos = p.pos(p.capital());
        // the nearest rare deposit (mapgen puts one 12-25 tiles from every start)
        let m = &p.w().map;
        let mut best: Option<(f32, IVec2, u8)> = None;
        for y in 0..m.h as i32 {
            for x in 0..m.w as i32 {
                if let Some(DepositKind::Rare(r)) = m.tile(x, y).deposit {
                    let dd = Map::center(IVec2::new(x, y)).distance(cpos);
                    if best.is_none_or(|(bd, _, _)| dd < bd) {
                        best = Some((dd, IVec2::new(x, y), r));
                    }
                }
            }
        }
        let (dist, tile, rare) = best.expect("a rare on the map");
        assert!(dist <= 30.0, "{kind:?}: nearest rare {dist} tiles away");
        let rd = d.rares[rare as usize].clone();
        let caravan = p.train_wait(market, "caravan", 1, 120.0)[0];
        let mods0 = mods_sig(&p.p().mods);
        p.cmd(Command::WorkRare { units: vec![caravan], tile });
        let ok = p.run_until(90.0, |p| p.pos(caravan).distance(Map::center(tile)) <= 1.5 && !sovereign_sim::systems::movement::is_moving(p.w(), caravan));
        assert!(ok, "{kind:?}: caravan did not reach the {} at {tile} (at {})", rd.id, p.pos(caravan));
        p.run(2.0);
        // effects apply while it is worked
        let mods1 = mods_sig(&p.p().mods);
        assert_ne!(mods0, mods1, "{kind:?}: {} effects not applied while worked: {:?}", rd.id, rd.effects);
        for e in &rd.effects {
            if let Effect::GatherRate { res, pct } = e {
                assert!((p.p().mods.gather_rate[res.idx()] - (1.0 + pct)).abs() < 1e-4, "{kind:?}: {} rate", rd.id);
            }
            if let Effect::CaravanIncome { pct } = e {
                assert!((p.p().mods.caravan_income - (1.0 + pct)).abs() < 1e-4);
            }
        }
        // gold per minute per caravan
        let g0 = p.p().stats.gathered.gold;
        let t0 = p.time();
        p.run(60.0);
        let trickle = p.p().mods.income[Resource::Gold.idx()] / 60.0 * (p.time() - t0);
        let got = p.p().stats.gathered.gold - g0 - trickle;
        assert!((got - rd.gold_per_min).abs() < 1.0, "{kind:?}: {} paid {got:.2}/min, expected {}", rd.id, rd.gold_per_min);
        // leaving the deposit removes the effects
        let away = walkable_near(p.w(), cpos + Vec2::new(0.0, 6.0));
        p.cmd(Command::Move { units: vec![caravan], target: away, queue: false, attack_move: false });
        p.run(3.0);
        assert_eq!(mods_sig(&p.p().mods), mods0, "{kind:?}: effects removed after leaving");
        // a non-caravan unit standing on the deposit earns nothing and grants nothing
        let worker = builders(&p, 1)[0];
        p.cmd(Command::WorkRare { units: vec![worker], tile });
        p.run_until(90.0, |p| p.pos(worker).distance(Map::center(tile)) <= 1.5);
        p.run(5.0);
        assert_eq!(mods_sig(&p.p().mods), mods0, "{kind:?}: workers do not work rares");
    }
}
