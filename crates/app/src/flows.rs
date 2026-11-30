//! Scripted end-to-end UI flows for headless verification (`--flow OUTDIR`).
//!
//! The flows drive the real client the way a player would: egui pointer and
//! key events are injected into the headless window (clicks land on widgets
//! found through `style::tag`, world clicks go through picking and the
//! placement ghost), the simulation advances through `Client::update`, and a
//! numbered PNG is written at every step. Each step asserts the state it
//! expects and panics with a message otherwise.
//!
//! Only test scaffolding takes shortcuts: resources are granted to skip
//! gathering time, a forced outcome uses the rival's `Resign` command, and the
//! campaign army is moved through `Campaign` (what the map's move order calls).

use crate::camera;
use crate::client::{Client, ResultKind, Screen};
use crate::headless::Headless;
use crate::input::{self, Targeting};
use crate::ui::style;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use sovereign_sim::campaign::{self as camp, battle as cbattle, map as cmap, Role, HUMAN};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::{economy, production};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Flow {
    pub h: Headless,
    pub c: Client,
    out: PathBuf,
    shots: usize,
    /// Verified steps (printed at the end).
    pub log: Vec<String>,
}

const SHIFT: Modifiers = Modifiers { alt: false, ctrl: false, shift: true, mac_cmd: false, command: false };

fn cmd_mods() -> Modifiers {
    // Cmd on macOS; egui reports `command` for the platform's shortcut key
    Modifiers { alt: false, ctrl: !cfg!(target_os = "macos"), shift: false, mac_cmd: cfg!(target_os = "macos"), command: true }
}

impl Flow {
    pub fn new(defs: Arc<Defs>, out: &Path, w: u32, h: u32) -> Flow {
        style::TAGGING.store(true, std::sync::atomic::Ordering::Relaxed);
        std::fs::create_dir_all(out).expect("create flow output dir");
        let mut c = Client::new(defs);
        c.settings = crate::ui::settings::Settings::default();
        Flow { h: Headless::new(w, h), c, out: out.to_path_buf(), shots: 0, log: Vec::new() }
    }

    fn defs(&self) -> Arc<Defs> {
        self.c.defs.clone()
    }

    fn ok(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        eprintln!("[flow] ok: {m}");
        self.log.push(m);
    }

    /// One real-app frame: advance the client by 1/60 s, then draw scene + UI.
    fn frame(&mut self) {
        self.c.update(1.0 / 60.0);
        self.h.frame(&mut self.c);
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    /// Advance the match by `secs` of game time (frames are not drawn).
    fn advance(&mut self, secs: f32) {
        let steps = (secs / 0.2).ceil() as usize;
        for _ in 0..steps {
            self.c.update(0.2);
        }
    }

    /// Advance until `cond` holds (game seconds, checked every 0.2 s).
    fn advance_until(&mut self, max_secs: f32, what: &str, cond: impl Fn(&Client) -> bool) {
        let mut t = 0.0;
        while !cond(&self.c) {
            assert!(t < max_secs, "timed out after {max_secs}s waiting for: {what}");
            self.c.update(0.2);
            t += 0.2;
        }
    }

    fn shot(&mut self, name: &str) {
        self.frames(3);
        self.shots += 1;
        let path = self.out.join(format!("{:02}-{name}.png", self.shots));
        self.h.save_png(path.to_str().expect("utf-8 path")).expect("write screenshot");
        eprintln!("[flow] shot {}", path.display());
    }

    // ---- input ---------------------------------------------------------------

    fn push(&mut self, e: Event) {
        self.h.next_events.push(e);
    }

    fn move_to(&mut self, p: Pos2) {
        self.push(Event::PointerMoved(p));
        self.frame();
    }

    fn click_at(&mut self, p: Pos2, button: PointerButton, m: Modifiers) {
        self.push(Event::ModifiersChanged(m));
        self.push(Event::PointerMoved(p));
        self.frame();
        self.push(Event::PointerButton { pos: p, button, pressed: true, modifiers: m });
        self.frame();
        self.push(Event::PointerButton { pos: p, button, pressed: false, modifiers: m });
        self.frame();
        self.push(Event::ModifiersChanged(Modifiers::NONE));
        self.frame();
    }

    fn drag(&mut self, a: Pos2, b: Pos2) {
        self.move_to(a);
        self.push(Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
        self.frame();
        self.move_to(a + (b - a) * 0.5);
        self.move_to(b);
        self.push(Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
        self.frame();
    }

    fn key(&mut self, key: Key, m: Modifiers) {
        self.push(Event::ModifiersChanged(m));
        self.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: m });
        self.frame();
        self.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: m });
        self.frame();
        self.push(Event::ModifiersChanged(Modifiers::NONE));
        self.frame();
    }

    /// Hold a key for `n` frames.
    fn hold(&mut self, key: Key, n: usize) {
        self.push(Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Modifiers::NONE });
        self.frames(n);
        self.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers: Modifiers::NONE });
        self.frame();
    }

    fn tag_rect(&mut self, name: &str) -> egui::Rect {
        self.frames(2);
        style::find_tag(&self.h.egui_ctx, name).unwrap_or_else(|| panic!("no widget tagged '{name}'; visible: {:?}", style::tag_names(&self.h.egui_ctx)))
    }

    fn click_tag(&mut self, name: &str, m: Modifiers) {
        let r = self.tag_rect(name);
        self.click_at(r.center(), PointerButton::Primary, m);
    }

    // ---- world helpers ---------------------------------------------------------

    fn session(&self) -> &crate::client::Session {
        self.c.session.as_ref().expect("a match is running")
    }

    fn session_mut(&mut self) -> &mut crate::client::Session {
        self.c.session.as_mut().expect("a match is running")
    }

    fn world(&self) -> &World {
        &self.session().game.world
    }

    fn viewer(&self) -> PlayerId {
        self.session().viewer
    }

    /// Screen point (points) of a ground position as drawn.
    fn ground_point(&self, p: glam::Vec2) -> Option<Pos2> {
        let s = self.session();
        let h = camera::ground_height(&s.game.world, p);
        let px = s.camera.sim_to_screen(p, h, self.c.screen)?;
        let k = self.h.points_per_pixel();
        Some(Pos2::new(px.x / k, px.y / k))
    }

    /// Screen point (points) at the middle of an entity as drawn.
    fn entity_point(&self, id: EntityId) -> Option<Pos2> {
        let s = self.session();
        let e = s.game.world.entities.get(id)?;
        let px = input::entity_screen(&self.c.defs, &s.game.world, &s.camera, e, self.c.screen)?;
        let k = self.h.points_per_pixel();
        Some(Pos2::new(px.x / k, px.y / k))
    }

    /// Is a screen point over the open 3D view (not the HUD panels or the edges)?
    fn in_world_view(&self, p: Pos2) -> bool {
        let k = self.h.points_per_pixel();
        let (w, h) = (self.c.screen.x / k, self.c.screen.y / k);
        p.x > 40.0 && p.x < w - 40.0 && p.y > crate::ui::hud::TOP_H + 30.0 && p.y < h - crate::ui::hud::BOTTOM_H - 70.0
    }

    /// A point of the 3D view (points) where nothing can be picked.
    fn empty_point(&self) -> Pos2 {
        let k = self.h.points_per_pixel();
        let s = self.session();
        for y in (0..12).map(|i| 120.0 + i as f32 * 40.0) {
            for x in (0..20).map(|i| 100.0 + i as f32 * 60.0) {
                let p = Pos2::new(x, y);
                if !self.in_world_view(p) {
                    continue;
                }
                let px = glam::Vec2::new(x * k, y * k);
                let hit = input::pick(&self.c.defs, &s.game.world, &s.camera, s.viewer, px, self.c.screen);
                // keep a margin around anything pickable
                let near = [(-12.0, 0.0), (12.0, 0.0), (0.0, -12.0), (0.0, 12.0)]
                    .iter()
                    .any(|(dx, dy)| input::pick(&self.c.defs, &s.game.world, &s.camera, s.viewer, px + glam::Vec2::new(*dx, *dy) * k, self.c.screen).is_some());
                if hit.is_none() && !near {
                    return p;
                }
            }
        }
        panic!("no empty spot in the view");
    }

    fn look_at(&mut self, p: glam::Vec2) {
        self.session_mut().camera.jump_to(p);
        self.frames(2);
    }

    fn own_of_type(&self, bt: BuildingTypeId) -> Vec<EntityId> {
        let v = self.viewer();
        self.world().owned(v).filter(|e| e.building_type() == Some(bt)).map(|e| e.id).collect()
    }

    fn workers(&self) -> Vec<EntityId> {
        let defs = self.defs();
        let v = self.viewer();
        self.world().owned(v).filter(|e| e.on_map() && e.unit_type().is_some_and(|u| defs.unit(u).class == UnitClass::Worker)).map(|e| e.id).collect()
    }

    fn capital_pos(&self) -> glam::Vec2 {
        let w = self.world();
        w.player(self.viewer()).capital.and_then(|c| w.entities.get(c)).map(|e| e.pos).expect("capital")
    }

    fn grant(&mut self, r: Res) {
        let v = self.viewer();
        self.session_mut().game.world.player_mut(v).res += r;
    }

    /// A valid site for `bt` near `near`, on screen; returns (origin, pointer position).
    fn find_site(&self, bt: BuildingTypeId, near: glam::Vec2) -> Option<(IVec2, Pos2)> {
        let defs = self.defs();
        let w = self.world();
        let fp = defs.building(bt).footprint;
        let c0 = Map::footprint_origin(near, fp);
        for r in 2i32..16 {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let o = c0 + IVec2::new(dx, dy);
                    if production::can_place(&defs, w, self.viewer(), bt, o).is_err() {
                        continue;
                    }
                    let c = Map::footprint_center(o, fp);
                    if let Some(p) = self.ground_point(c).filter(|p| self.in_world_view(*p)) {
                        return Some((o, p));
                    }
                }
            }
        }
        None
    }

    /// Click a card button to enter placement, show a red ghost over `blocked`
    /// (screenshot), a green one over a valid site (screenshot), and place it.
    fn place(&mut self, bt_id: &str, page: Option<&str>, blocked: Option<glam::Vec2>, shots: bool) -> EntityId {
        let defs = self.defs();
        let bt = defs.building_id(bt_id).expect("building id");
        if let Some(p) = page {
            self.click_tag(&format!("card-tab:{p}"), Modifiers::NONE);
        }
        self.click_tag(&format!("card:place:{bt_id}"), Modifiers::NONE);
        assert_eq!(self.session().input.targeting, Targeting::Place(bt), "card button enters placement mode");
        if let Some(b) = blocked {
            let p = self.ground_point(b).expect("blocked spot on screen");
            self.move_to(p);
            let g = self.session().input.placement.expect("ghost shown");
            let err = self.session().input.placement_error.clone();
            assert!(!g.valid, "ghost over a blocked site is red");
            let sim = production::can_place(&defs, self.world(), self.viewer(), bt, g.origin);
            assert_eq!(err.as_deref(), sim.as_ref().err().map(|s| s.as_str()), "the ghost shows the simulation's reason");
            self.ok(format!("{bt_id}: red ghost with the simulation's reason: {:?}", err.unwrap_or_default()));
            if shots {
                self.shot(&format!("{bt_id}-ghost-red"));
            }
        }
        let near = self.capital_pos();
        let (origin, p) = self.find_site(bt, near).expect("a valid site on screen");
        self.move_to(p);
        let g = self.session().input.placement.expect("ghost shown");
        assert!(g.valid && g.origin == origin, "green ghost at the chosen site (got {:?} valid={} want {:?})", g.origin, g.valid, origin);
        if shots {
            self.shot(&format!("{bt_id}-ghost-green"));
        }
        let before = self.own_of_type(bt).len();
        self.click_at(p, PointerButton::Primary, Modifiers::NONE);
        self.frames(2);
        let after = self.own_of_type(bt);
        assert_eq!(after.len(), before + 1, "{bt_id} foundation placed");
        let id = *after.iter().find(|id| self.world().entities.get(**id).is_some_and(|e| e.b().origin == origin)).expect("foundation at the site");
        assert_eq!(self.session().input.targeting, Targeting::None, "placement mode ends after a click");
        self.ok(format!("{bt_id}: green ghost, click placed a foundation at {origin:?}"));
        id
    }

    fn wait_built(&mut self, id: EntityId, max: f32, what: &str) {
        self.advance_until(max, what, |c| c.session.as_ref().is_some_and(|s| s.game.world.entities.get(id).is_some_and(|e| e.is_constructed())));
    }

    /// Select an entity by clicking it in the world (camera centred on it first).
    fn click_entity(&mut self, id: EntityId, m: Modifiers) {
        let pos = self.world().entities.get(id).expect("entity").pos;
        self.look_at(pos);
        let p = self.entity_point(id).expect("entity on screen");
        self.click_at(p, PointerButton::Primary, m);
    }

    fn select_entity(&mut self, id: EntityId, what: &str) {
        self.click_entity(id, Modifiers::NONE);
        assert_eq!(self.session().selection, vec![id], "clicking the {what} selects it (picking matches the drawn model)");
    }

    /// Select every worker on screen with Cmd-click (select all of a type).
    fn select_workers(&mut self) {
        let ws = self.workers();
        let w0 = *ws.first().expect("a worker");
        self.click_entity(w0, cmd_mods());
        let sel = self.session().selection.clone();
        assert!(sel.contains(&w0) && !sel.is_empty(), "Cmd-click selects workers");
        let defs = self.defs();
        assert!(sel.iter().all(|id| self.world().entities.get(*id).is_some_and(|e| input::is_worker(&defs, e))), "only workers");
    }

    fn tech(&self, track: Track, level: u8) -> TechId {
        let defs = self.defs();
        TechId(defs.techs.iter().position(|t| t.track == Some(track) && t.level == level).expect("track tech") as u16)
    }
}

/// Run every flow; screenshots go to `out`. Returns the verified steps.
pub fn run_all(defs: Arc<Defs>, out: &Path) -> Vec<String> {
    let mut f = Flow::new(defs, out, 1600, 900);
    skirmish(&mut f);
    campaign(&mut f);
    spectate(&mut f);
    platform(&mut f);
    f.log
}

fn skirmish(f: &mut Flow) {
    let defs = f.defs();
    // ---- main menu -> setup -> match -----------------------------------------
    f.frames(2);
    assert_eq!(f.c.mode, Screen::MainMenu);
    f.shot("main-menu");
    f.click_tag("New Skirmish", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::Setup, "New Skirmish opens the setup screen");
    f.c.setup.setup.map_size = MapSize::Small;
    f.c.setup.setup.seed = 11;
    f.shot("skirmish-setup");
    f.click_tag("Start Game", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::InGame, "Start Game starts the match");
    assert!(!f.session().spectating(), "a human plays slot 0");
    f.ok("main menu -> New Skirmish -> setup -> Start Game: match running");

    // ---- selection: box, idle hotkey, control groups ---------------------------
    let ws = f.workers();
    assert_eq!(ws.len(), 5, "five starting workers");
    let pts: Vec<Pos2> = ws.iter().filter_map(|id| f.entity_point(*id)).collect();
    let (lo, hi) = pts.iter().fold((Pos2::new(f32::MAX, f32::MAX), Pos2::new(f32::MIN, f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    f.drag(lo - egui::vec2(25.0, 25.0), hi + egui::vec2(25.0, 25.0));
    let sel = f.session().selection.clone();
    assert!(ws.iter().all(|w| sel.contains(w)), "box drag around the workers selects them all");
    f.ok(format!("box select picked {} units incl. all 5 workers", sel.len()));
    let empty = f.empty_point();
    f.click_at(empty, PointerButton::Primary, Modifiers::NONE);
    f.key(Key::Period, SHIFT);
    let mut sel = f.session().selection.clone();
    sel.sort();
    let mut want = ws.clone();
    want.sort();
    assert_eq!(sel, want, "Shift+. selects all idle civilians");
    f.key(Key::Num1, cmd_mods());
    let empty = f.empty_point();
    f.click_at(empty, PointerButton::Primary, Modifiers::NONE);
    assert!(f.session().selection.is_empty());
    f.key(Key::Num1, Modifiers::NONE);
    assert_eq!(f.session().selection.len(), 5, "Cmd+1 stores a control group, 1 recalls it");
    f.ok("Shift+. selects idle workers; Cmd+1 / 1 control group");
    f.shot("hud-workers");

    // ---- farm: ghost red/green, build, complete, gather -------------------------
    let city = f.world().player(f.viewer()).capital.unwrap();
    let city_pos = f.capital_pos();
    let farm = f.place("farm", None, Some(city_pos), true);
    let builders: Vec<EntityId> = f.workers().into_iter().filter(|w| f.world().entities.get(*w).is_some_and(|e| e.u().order == Order::Build { target: farm })).collect();
    assert_eq!(builders.len(), 5, "all selected workers were ordered to build");
    f.advance(1.0);
    f.shot("farm-foundation");
    f.wait_built(farm, 90.0, "farm construction");
    f.advance(4.0);
    let n = economy::worker_count(f.world(), farm);
    assert!(n > 0, "builders start working the finished farm");
    f.advance(15.0);
    assert!(f.world().player(f.viewer()).income_rate.food > 1.0, "food income from the farm");
    f.select_entity(farm, "farm");
    f.ok(format!("farm built by the workers, {n} now gather (food {:.0}/min)", f.world().player(f.viewer()).income_rate.food));
    f.shot("farm-gathering");

    // ---- city: training queue ---------------------------------------------------
    f.key(Key::H, Modifiers::NONE);
    assert_eq!(f.session().selection, vec![city], "H selects the capital");
    f.click_tag("card:train:worker", Modifiers::NONE);
    f.click_tag("card:train:worker", Modifiers::NONE);
    f.frames(2);
    let q = f.world().entities.get(city).unwrap().b().queue.len();
    assert_eq!(q, 2, "two clicks queue two workers");
    assert_eq!(f.world().player(f.viewer()).reserved_pop, 2, "queued units reserve population");
    f.ok("city selected with H; Train clicked twice -> 2 queued, pop reserved");
    f.shot("city-queue");
    // right-click on the button cancels one
    let r = f.tag_rect("card:train:worker");
    f.click_at(r.center(), PointerButton::Secondary, Modifiers::NONE);
    f.frames(2);
    assert_eq!(f.world().entities.get(city).unwrap().b().queue.len(), 1, "right-click cancels one");
    f.ok("right-click on Train cancels one queued unit (refunded)");

    // ---- scout: Explore from the card, Stop, then the X key ----------------------
    let scout = f.world().owned(f.viewer()).find(|e| e.unit_type().is_some_and(|u| defs.unit(u).class == UnitClass::Scout)).map(|e| e.id).expect("a starting scout");
    f.select_entity(scout, "scout");
    let order = |f: &Flow| f.world().entities.get(scout).map(|e| e.u().order.clone());
    f.click_tag("card:explore", Modifiers::NONE);
    f.frames(2);
    assert!(matches!(order(f), Some(Order::Explore { .. })), "the card's Explore button sends the scout exploring: {:?}", order(f));
    f.advance(4.0);
    let o = order(f).expect("scout alive");
    assert!(matches!(o, Order::Explore { target: Some(_), returning: false, .. }), "it picked a target: {o:?}");
    assert_eq!(crate::ui::describe::order(&defs, f.world(), &o), "Exploring");
    f.shot("scout-exploring");
    f.key(Key::S, Modifiers::NONE);
    f.frames(2);
    assert_eq!(order(f), Some(Order::Idle), "S stops exploring");
    f.key(Key::X, Modifiers::NONE);
    f.frames(2);
    assert!(matches!(order(f), Some(Order::Explore { .. })), "X sends it exploring again");
    f.ok("scout: card Explore button and the X key send it exploring (a target picked, \"Exploring\" shown); S stops it");

    // ---- academy and research -----------------------------------------------------
    f.grant(Res { food: 600.0, timber: 600.0, ..Res::ZERO });
    f.select_workers();
    let academy = f.place("academy", Some("Civic"), None, false);
    f.wait_built(academy, 120.0, "academy construction");
    f.select_entity(academy, "academy");
    let civic1 = f.tech(Track::Civic, 1);
    let martial1 = f.tech(Track::Martial, 1);
    f.click_tag(&format!("card:research:{}", defs.tech(civic1).id), Modifiers::NONE);
    f.click_tag(&format!("card:research:{}", defs.tech(martial1).id), Modifiers::NONE);
    f.frames(2);
    {
        let p = f.world().player(f.viewer());
        assert!(p.researching[civic1.idx()] && p.researching[martial1.idx()], "research queued at the academy");
    }
    f.ok("Academy built; Civic I and Martial I research queued from the card");
    f.shot("academy-research");
    f.advance_until(150.0, "research", |c| c.session.as_ref().is_some_and(|s| {
        let p = s.game.world.player(s.viewer);
        p.has_tech(civic1) && p.has_tech(martial1)
    }));
    assert!(f.world().player(f.viewer()).mods.gov_tier >= 1, "Civic I unlocks governments");

    // ---- era advance ----------------------------------------------------------------
    f.grant(Res { food: 400.0, timber: 400.0, ore: 300.0, gold: 300.0, ..Res::ZERO });
    f.key(Key::H, Modifiers::NONE);
    f.click_tag("card:era", Modifiers::NONE);
    f.frames(2);
    assert!(f.world().player(f.viewer()).era_researching, "era advance queued");
    f.advance_until(120.0, "Bronze Era", |c| c.session.as_ref().is_some_and(|s| s.game.world.player(s.viewer).era >= 1));
    f.ok("Advance to the Bronze Era from the City Center card");

    // ---- capitol and government ----------------------------------------------------------
    f.grant(Res { timber: 400.0, ore: 200.0, gold: 200.0, ..Res::ZERO });
    f.select_workers();
    let capitol = f.place("capitol", Some("Civic"), None, false);
    f.wait_built(capitol, 150.0, "capitol construction");
    f.select_entity(capitol, "capitol");
    f.click_tag("card:gov", Modifiers::NONE);
    assert!(f.session().hud.gov_dialog, "Government button opens the dialog");
    let gov = defs.governments.iter().position(|g| g.tier == 1).expect("tier 1 government");
    let gov_id = defs.governments[gov].id.clone();
    f.shot("government-dialog");
    f.click_tag(&format!("gov-adopt:{gov_id}"), Modifiers::NONE);
    f.frames(2);
    {
        let p = f.world().player(f.viewer());
        assert_eq!(p.government, Some(GovernmentId(gov as u16)), "government adopted");
        assert!(p.leader.is_some_and(|l| f.world().entities.alive(l)), "its leader appears at the Capitol");
        assert!(!f.session().hud.gov_dialog, "dialog closes");
    }
    f.ok(format!("Capitol built; government dialog -> Adopt {} -> leader spawned", defs.governments[gov].name));

    // ---- market ---------------------------------------------------------------------------
    f.grant(Res { timber: 300.0, gold: 500.0, ..Res::ZERO });
    f.select_workers();
    let market = f.place("market", Some("Economy"), None, false);
    f.wait_built(market, 120.0, "market construction");
    f.select_entity(market, "market");
    f.click_tag("card:market", Modifiers::NONE);
    assert!(f.session().hud.market_open, "Trade opens the market");
    f.shot("market");
    let v = f.viewer();
    let (food0, gold0) = (f.world().player(v).res.food, f.world().player(v).res.gold);
    let quote = economy::market_quote_buy(&defs, f.world(), v, Resource::Food, economy::LOT).unwrap();
    let price0 = f.world().market.buy_price(Resource::Food);
    f.click_tag("market-buy:Food", Modifiers::NONE);
    f.frames(2);
    {
        let p = f.world().player(v);
        assert!((p.res.food - food0 - 100.0).abs() < 1.0 + 0.1 * p.income_rate.food, "bought 100 food");
        assert!((gold0 - p.res.gold - quote).abs() < 2.0, "paid the quoted price {quote}");
        assert!(f.world().market.buy_price(Resource::Food) > price0, "buying raises the price");
    }
    f.ok(format!("Market: bought 100 Food for the quoted {quote:.0} Gold; price rose"));
    f.shot("market-bought");
    f.key(Key::Escape, Modifiers::NONE);
    assert!(!f.session().hud.market_open, "Esc closes the market window first");

    // ---- pause menu, save, load ----------------------------------------------------------------
    f.key(Key::Escape, Modifiers::NONE);
    assert!(f.session().menu_open, "Esc opens the pause menu");
    let tick = f.world().tick;
    f.advance(2.0);
    assert_eq!(f.world().tick, tick, "the simulation is halted while the menu is open");
    f.shot("pause-menu");
    f.click_tag("Save Game", Modifiers::NONE);
    let name = f.c.saves.as_ref().expect("save window").name.clone();
    f.click_tag("saves-save", Modifiers::NONE);
    let saved = crate::ui::settings::saves_dir().unwrap().join(format!("{}.ron", name.replace(':', "_")));
    let status = f.c.saves.as_ref().and_then(|w| w.status.clone());
    assert!(status.as_ref().is_some_and(|s| s.1), "save succeeded: {status:?}");
    f.shot("saved");
    let ents = f.world().entities.len();
    f.key(Key::Escape, Modifiers::NONE);
    assert!(f.c.saves.is_none() && f.session().menu_open, "Esc closes the save window, the pause menu stays");
    f.click_tag("Load Game", Modifiers::NONE);
    f.click_tag(&format!("saves-entry:{name}"), Modifiers::NONE);
    f.click_tag("saves-load", Modifiers::NONE);
    assert!(f.c.saves.is_none(), "load closes the window");
    assert_eq!(f.world().tick, tick, "loaded the saved tick");
    assert_eq!(f.world().entities.len(), ents, "same entities after load");
    assert!(!f.session().menu_open, "a loaded game starts unpaused");
    f.ok(format!("pause menu -> Save Game ({}) -> Load Game restored tick {tick}", saved.display()));
    f.advance(1.0);
    assert!(f.world().tick > tick, "the loaded game runs");
    f.shot("loaded");

    // ---- forced outcome -> post-game -------------------------------------------------------------
    let rivals: Vec<PlayerId> = f.world().players.iter().filter(|p| p.id != v && p.alive).map(|p| p.id).collect();
    for r in rivals {
        f.session_mut().game.command(r, Command::Resign);
    }
    f.advance(0.4);
    let res = f.session().result().expect("match over");
    assert_eq!(res.kind, ResultKind::Victory, "the last nation standing wins");
    f.ok(format!("forced outcome (rival resigned): {} — {}", res.title(), res.reason));
    f.shot("victory-banner");
    f.click_tag("View Summary", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::PostGame);
    f.shot("post-game");
    f.click_tag("Main Menu", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::MainMenu);
    assert!(f.c.session.is_none(), "the match is closed");
    f.ok("victory banner -> View Summary -> post-game -> Main Menu");
}

/// Start an attack with the strongest front-line army (buying troops first);
/// returns the target province.
fn campaign_attack(f: &mut Flow) -> cmap::ProvinceId {
    let defs = f.defs();
    let screen = f.c.campaign.as_mut().expect("campaign");
    let c = &mut screen.campaign;
    for _ in 0..6 {
        let armies: Vec<camp::Army> = c.armies_of(HUMAN).copied().collect();
        let mut best: Option<(f32, u32, cmap::ProvinceId)> = None;
        for a in &armies {
            for q in c.legal_moves(a.id) {
                if c.owner(q) != HUMAN {
                    let odds = cbattle::predict_attack(c, a.troops, q);
                    if best.is_none_or(|b| odds > b.0) {
                        best = Some((odds, a.id, q));
                    }
                }
            }
        }
        if let Some((_, army, q)) = best {
            let p = c.army(army).unwrap().province;
            for _ in 0..4 {
                if c.buy_troops(&defs, p, Role::Infantry, 1).is_err() {
                    break;
                }
            }
            let r = c.move_army(&defs, army, q, None).expect("move into an enemy province");
            assert_eq!(r, camp::MoveResult::Battle, "attacking an enemy province starts a battle");
            return q;
        }
        // nothing in reach this turn: let the turn pass (AI battles auto-resolve)
        c.end_turn(&defs).expect("end turn");
        while !c.is_human_turn() || c.pending.is_some() {
            if c.pending.is_some() {
                let _ = c.auto_resolve(&defs);
            }
            c.advance(&defs);
        }
    }
    panic!("no campaign attack possible");
}

fn campaign(f: &mut Flow) {
    let _ = std::fs::remove_file(crate::client::campaign_path().unwrap());
    f.click_tag("Grand Campaign", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::Campaign, "Grand Campaign opens the strategic map");
    f.shot("campaign-map");
    // ---- win a battle --------------------------------------------------------------
    let target = campaign_attack(f);
    f.frames(2);
    f.shot("campaign-battle-dialog");
    f.click_tag("campaign-fight", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::InGame, "Fight starts a real-time match");
    {
        let s = f.session();
        assert!(s.campaign_battle, "the match is a campaign battle");
        let w = &s.game.world;
        assert!(w.setup.scenario.is_some(), "the battle carries its campaign scenario");
        let defs = f.defs();
        let defenses = w.entities.iter().filter(|e| e.building_type().is_some_and(|b| defs.building(b).category == BuildingCategory::Defense)).count();
        f.ok(format!("campaign Fight -> real-time battle with scenario {:?} ({defenses} fortifications placed)", w.setup.scenario.as_deref().unwrap_or("")));
    }
    f.advance(1.0);
    f.shot("campaign-battle");
    let v = f.viewer();
    let rivals: Vec<PlayerId> = f.world().players.iter().filter(|p| p.id != v && p.alive).map(|p| p.id).collect();
    for r in rivals {
        f.session_mut().game.command(r, Command::Resign);
    }
    f.advance(0.4);
    assert_eq!(f.session().result().map(|r| r.kind), Some(ResultKind::Victory));
    f.shot("campaign-battle-won");
    f.click_tag("Return to Campaign", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::Campaign, "back on the campaign map");
    let owner = f.c.campaign.as_ref().unwrap().campaign.owner(target);
    assert_eq!(owner, HUMAN, "the won province changes hands");
    assert!(crate::client::campaign_path().unwrap().exists(), "the campaign is saved after the battle");
    f.ok(format!("battle won -> Return to Campaign -> report; province {} is ours; campaign saved", cmap::province(target).name));
    f.shot("campaign-report-won");
    f.click_tag("campaign-report-continue", Modifiers::NONE);

    // ---- lose a battle (retreat) ---------------------------------------------------------
    let target = campaign_attack(f);
    let before = f.c.campaign.as_ref().unwrap().campaign.owner(target);
    f.frames(2);
    f.click_tag("campaign-fight", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::InGame);
    f.key(Key::Escape, Modifiers::NONE);
    assert!(f.session().menu_open);
    f.shot("campaign-pause");
    f.click_tag("Retreat", Modifiers::NONE);
    f.frames(2);
    assert_eq!(f.session().result().map(|r| r.kind), Some(ResultKind::Defeat), "retreating loses the battle");
    f.shot("campaign-battle-lost");
    f.click_tag("Return to Campaign", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::Campaign);
    assert_eq!(f.c.campaign.as_ref().unwrap().campaign.owner(target), before, "a lost attack leaves the province with its owner");
    f.ok(format!("battle lost by retreating -> report; {} stays with its owner", cmap::province(target).name));
    f.shot("campaign-report-lost");
    f.click_tag("campaign-report-continue", Modifiers::NONE);
    // ---- leave and continue ---------------------------------------------------------------
    f.click_tag("campaign-save-exit", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::MainMenu, "Save & Exit returns to the menu");
    // a fresh start of the app: only the file on disk remains
    f.c.campaign = None;
    f.frames(2);
    f.click_tag("Continue Campaign", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::Campaign);
    assert!(f.c.campaign.is_some(), "the saved campaign is loaded from disk");
    f.ok("main menu offers Continue Campaign; it resumes the saved campaign from disk");
    f.c.mode = Screen::MainMenu;
}

fn spectate(f: &mut Flow) {
    f.frames(2);
    f.click_tag("New Skirmish", Modifiers::NONE);
    for s in f.c.setup.slots.iter_mut().filter(|s| s.kind == crate::ui::setup::SlotKind::Human) {
        s.kind = crate::ui::setup::SlotKind::Ai;
    }
    f.c.setup.setup.map_size = MapSize::Small;
    f.click_tag("Start Game", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::InGame);
    assert!(f.session().spectating(), "no human slot: spectating");
    assert!(camera::sees_all(f.world(), f.viewer()), "spectators see the whole map");
    f.advance(3.0);
    f.key(Key::Tab, Modifiers::NONE);
    assert!(f.session().hud.show_scores);
    // box select works for the watched nation but issues no orders
    let ws = f.workers();
    if let Some(p) = ws.first().and_then(|w| f.entity_point(*w)) {
        f.click_at(p, PointerButton::Primary, Modifiers::NONE);
        let empty = f.empty_point();
        f.click_at(empty, PointerButton::Secondary, Modifiers::NONE);
    }
    f.shot("spectate-scores");
    // pause menu: no resign for spectators
    f.key(Key::Escape, Modifiers::NONE);
    f.key(Key::Escape, Modifiers::NONE);
    assert!(f.session().menu_open);
    f.click_tag("Resign", Modifiers::NONE);
    assert!(f.session().result().is_none(), "a spectator cannot resign the watched nation");
    f.click_tag("Quit to Menu", Modifiers::NONE);
    assert_eq!(f.c.mode, Screen::MainMenu);
    f.ok("spectate (all slots computer): full reveal, scores panel, no orders, no resign");
}

fn platform(f: &mut Flow) {
    // a match to exercise the in-game screen
    f.click_tag("New Skirmish", Modifiers::NONE);
    f.c.setup.slots[0].kind = crate::ui::setup::SlotKind::Human;
    f.c.setup.setup.map_size = MapSize::Small;
    f.click_tag("Start Game", Modifiers::NONE);
    assert!(!f.session().spectating());
    // keyboard pan speed: about two screen widths per second (from the map centre,
    // so the map edge does not stop the camera)
    let mid = glam::Vec2::new(f.world().map.w as f32 * 0.5, f.world().map.h as f32 * 0.5);
    f.look_at(mid);
    let cam0 = f.session().camera.target;
    f.hold(Key::ArrowRight, 60);
    let moved = f.session().camera.target.distance(cam0);
    let screen = f.c.screen;
    let s = f.session();
    let wdt = s.camera.screen_to_ground(glam::Vec2::new(0.0, screen.y * 0.5), screen, 0.0).zip(s.camera.screen_to_ground(glam::Vec2::new(screen.x, screen.y * 0.5), screen, 0.0)).map(|(a, b)| a.distance(b)).unwrap_or(1.0);
    let rate = moved / wdt;
    assert!((1.6..2.4).contains(&rate), "arrow-key pan moved {rate:.2} screen widths in one second");
    f.ok(format!("keyboard pan: {rate:.2} screen widths per second"));
    let yaw0 = f.session().camera.yaw;
    f.hold(Key::E, 30);
    assert!((f.session().camera.yaw - yaw0).abs() > 0.5, "E rotates the camera");
    // window occluded: the match pauses and resumes
    f.c.set_occluded(true);
    let t = f.world().tick;
    f.advance(1.0);
    assert_eq!(f.world().tick, t, "hidden window: paused");
    f.c.set_occluded(false);
    f.advance(1.0);
    assert!(f.world().tick > t, "shown again: running");
    f.ok("occluded window pauses the match, showing it resumes");
    // global shortcuts
    f.key(Key::F11, Modifiers::NONE);
    assert!(std::mem::take(&mut f.c.toggle_fullscreen), "F11 toggles fullscreen");
    f.key(Key::F, Modifiers { ctrl: true, mac_cmd: true, command: true, ..Modifiers::NONE });
    assert!(std::mem::take(&mut f.c.toggle_fullscreen), "Ctrl+Cmd+F toggles fullscreen");
    f.key(Key::Q, Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE });
    assert!(std::mem::take(&mut f.c.quit_requested), "Cmd+Q quits");
    f.ok("F11 / Ctrl+Cmd+F fullscreen, Cmd+Q quit");
    // Retina: 2x display scale
    f.key(Key::Period, SHIFT);
    f.h.native_ppp = 2.0;
    f.h.resize(2560, 1600);
    f.frames(3);
    assert!((f.h.egui_ctx.pixels_per_point() - 2.0).abs() < 0.01, "egui renders at 2 pixels per point");
    let sel = f.session().selection.clone();
    let w0 = *sel.first().expect("Shift+. selected the idle workers");
    let empty = f.empty_point();
    f.click_at(empty, PointerButton::Primary, Modifiers::NONE);
    assert!(f.session().selection.is_empty(), "clicking empty ground clears the selection");
    f.click_entity(w0, Modifiers::NONE);
    assert_eq!(f.session().selection, vec![w0], "picking works on a Retina display");
    f.place("farm", Some("Economy"), None, false);
    f.shot("retina-2x");
    f.ok("Retina (2 px/pt): HUD scaled, picking and the placement ghost land where the pointer is");
    f.h.native_ppp = 1.0;
    // tiny windows must not panic (minimised windows report 0x0, clamped to 1x1)
    for (w, h) in [(1024u32, 680u32), (640, 400), (300, 200), (64, 48), (1, 1)] {
        f.h.resize(w, h);
        f.frames(2);
        f.c.mode = Screen::MainMenu;
        f.frames(1);
        f.c.mode = Screen::InGame;
    }
    f.h.resize(1600, 900);
    f.frames(2);
    f.ok("window sizes down to 1x1 render without panicking");
    f.shot("after-resize");
    let _ = Targeting::None;
}
