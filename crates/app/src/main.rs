//! Sovereign Ages — entry point.
//!
//! Usage:
//!   sovereign-ages                      play (windowed; starts at the main menu)
//!   sovereign-ages --spectate           watch computer players (all slots AI, whole map revealed)
//!   sovereign-ages --screenshot out.png [--ticks N] [--size 1600x900] [--seed S] [--spectate] [--reveal]
//!                  [--scene NAME] [--mouse X,Y] [--ui-scale K]
//!                                       render one frame offscreen and exit
//!   sovereign-ages --flow OUTDIR        run the scripted end-to-end UI flows headless
//!                                       (menus, match, building, research, government,
//!                                       market, save/load, post-game, campaign, spectate,
//!                                       Retina, resizing) writing numbered screenshots;
//!                                       user data goes to OUTDIR/data, never the real saves
//!
//! Scenes: game (default: a running match), menu, setup, settings, campaign,
//! hud (workers selected), city (city centre selected), army (mixed army
//! selected), pause, tech, scores, gov (government dialog), market, postgame,
//! place (building placement; pair with --mouse to see the cursor hint),
//! explore (the starting scout selected: its command card with Explore; pair with
//! --mouse to see a tooltip), exploring (both scouts of a two-scout start sent
//! exploring 90 s earlier, one selected, camera on it; with --reveal they start away
//! from home, the order finishes at once and they walk home: the HUD notification),
//! showcase (every unit/building model in a test world; fog unless --reveal),
//! stress (1600 units of 8 players; SOVEREIGN_RENDER_STATS=1 prints timings).
//! --cam X,Y,DIST[,YAW_DEG] sets the camera for screenshots.
//!
//!   sovereign-ages --render-audio DIR [--match-minutes M] [--seed S]
//!                                       synthesize every sound effect and a 30 s
//!                                       battle mix into DIR as WAV files, with a
//!                                       report (no audio device needed); with
//!                                       --match-minutes also an AI-vs-AI match
//!   sovereign-ages --render-music DIR [--seed S]
//!                                       render the generative score's test suite
//!                                       to WAV files in DIR, print measurements, exit

mod app;
mod audio;
mod camera;
mod client;
mod flows;
mod gpu;
mod headless;
mod input;
mod render;
mod ui;

use sovereign_sim::prelude::*;
use std::sync::Arc;

struct Args {
    screenshot: Option<String>,
    ticks: u64,
    size: (u32, u32),
    seed: u64,
    spectate: bool,
    reveal: bool,
    scene: String,
    scene_given: bool,
    mouse: Option<(f32, f32)>,
    ui_scale: Option<f32>,
    cam: Option<Vec<f32>>,
    load: Option<String>,
    flow: Option<String>,
    render_audio: Option<String>,
    match_minutes: f32,
}

fn parse_pair(v: &str, sep: char) -> Option<(f32, f32)> {
    let p: Vec<f32> = v.split(sep).filter_map(|s| s.trim().parse().ok()).collect();
    (p.len() == 2).then(|| (p[0], p[1]))
}

fn parse_args() -> Args {
    let mut a = Args { screenshot: None, ticks: 0, size: (1600, 900), seed: 1, spectate: false, reveal: false, scene: "game".into(), scene_given: false, mouse: None, ui_scale: None, cam: None, flow: None, load: None, render_audio: None, match_minutes: 0.0 };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--screenshot" => a.screenshot = it.next(),
            "--flow" => a.flow = it.next(),
            "--render-audio" => a.render_audio = it.next(),
            "--match-minutes" => a.match_minutes = it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
            "--ticks" => a.ticks = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--seed" => a.seed = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--spectate" => a.spectate = true,
            "--reveal" => a.reveal = true,
            "--scene" => {
                a.scene = it.next().unwrap_or_default();
                a.scene_given = true;
            }
            "--mouse" => a.mouse = it.next().and_then(|v| parse_pair(&v, ',')),
            "--ui-scale" => a.ui_scale = it.next().and_then(|v| v.parse().ok()),
            "--load" => a.load = it.next(),
            "--cam" => a.cam = it.next().map(|v| v.split(',').filter_map(|s| s.trim().parse().ok()).collect()),
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|v| parse_pair(&v, 'x')) {
                    a.size = (w as u32, h as u32);
                }
            }
            _ => eprintln!("unknown argument: {arg}"),
        }
    }
    a
}

/// Scripted states for headless screenshots.
fn setup_scene(client: &mut client::Client, args: &Args) {
    // spectators watch every nation: the whole map is revealed
    let mut setup = MatchSetup { seed: args.seed, reveal_map: args.reveal || args.spectate, ..Default::default() };
    if args.spectate {
        for (i, p) in setup.players.iter_mut().enumerate() {
            if p.name == "You" {
                p.name = format!("Sovereign {}", i + 1);
            }
            p.controller = Controller::Ai { difficulty: Difficulty::Hard, personality: Personality::Balanced };
        }
    }
    match args.scene.as_str() {
        "menu" => {}
        "setup" => client.mode = client::Screen::Setup,
        "settings" => client.settings_open = true,
        "campaign" => {
            client.campaign = Some(ui::campaign::CampaignScreen::new(&client.defs, args.seed));
            client.mode = client::Screen::Campaign;
        }
        _ => {
            match args.load.as_deref() {
                Some(path) => client.load_game(std::path::Path::new(path)).unwrap_or_else(|e| panic!("load {path}: {e}")),
                None => client.start_match(setup, 0),
            }
            if let Some(s) = client.session.as_mut() {
                s.game.run_ticks(args.ticks);
            }
            scripted_match_state(client, &args.scene);
        }
    }
}

fn scripted_match_state(client: &mut client::Client, scene: &str) {
    let defs = client.defs.clone();
    let Some(s) = client.session.as_mut() else { return };
    let viewer = s.viewer;
    let w = &mut s.game.world;
    let city = w.player(viewer).capital;
    let city_pos = city.and_then(|c| w.entities.get(c)).map(|e| e.pos).unwrap_or_default();
    let workers: Vec<EntityId> = w.owned(viewer).filter(|e| e.unit_type().is_some_and(|u| defs.unit(u).class == UnitClass::Worker)).map(|e| e.id).collect();
    let now = 0.0;
    match scene {
        "hud" | "place" | "pause" | "tech" | "scores" | "gov" | "market" => {
            s.selection = workers;
            s.hud.note("Research complete: Martial I", ui::hud::NoteKind::Good, None, now);
            s.hud.note("Farm completed", ui::hud::NoteKind::Info, Some(city_pos), now);
            s.hud.note("We are under attack!  (Space)", ui::hud::NoteKind::Alert, Some(city_pos), now);
            s.hud.note("Not enough resources.", ui::hud::NoteKind::Warn, None, now);
            if scene == "place" {
                if let Some(farm) = defs.building_id("farm") {
                    s.input.targeting = input::Targeting::Place(farm);
                }
            }
            s.menu_open = scene == "pause";
            s.hud.show_tech = scene == "tech";
            s.hud.show_scores = scene == "scores";
            s.hud.gov_dialog = scene == "gov";
            s.hud.market_open = scene == "market";
        }
        "city" => {
            if let Some(c) = city {
                let lines: Vec<UnitLineId> = defs.building_trains[w.entities.get(c).and_then(|e| e.building_type()).unwrap().idx()].clone();
                let e = w.entities.get_mut(c).unwrap();
                let b = e.b_mut();
                for l in lines.iter().take(2) {
                    b.queue.push_back(ProdItem::Train(*l));
                }
                if let Some(l) = lines.first() {
                    b.queue.push_back(ProdItem::Train(*l));
                }
                b.prod_progress = 6.0;
                s.selection = vec![c];
            }
        }
        "explore" | "exploring" => {
            let scouts: Vec<EntityId> = w.owned(viewer).filter(|e| e.unit_type().is_some_and(|u| defs.unit(u).class == UnitClass::Scout)).map(|e| e.id).collect();
            let Some(&first) = scouts.first() else { return };
            if scene == "exploring" {
                // a second scout to show fanning out
                let ut = w.entities.get(first).and_then(|e| e.unit_type()).unwrap();
                let p = w.entities.get(first).unwrap().pos + glam::Vec2::new(0.8, 0.0);
                let second = w.spawn_unit(&defs, viewer, ut, p);
                // on a revealed map exploring is over at once: start away from home so
                // the scouts walk back (and the notification says so)
                let revealed = w.fog.reveal_all;
                if revealed {
                    for (k, id) in [first, second].into_iter().enumerate() {
                        let want = city_pos + glam::Vec2::new(18.0 + 3.0 * k as f32, 10.0);
                        let t = sovereign_sim::systems::pathfind::nearest_walkable(&w.map, Domain::Land, w.map.clamp_pos(want));
                        if let (Some(t), Some(e)) = (t, w.entities.get_mut(id)) {
                            e.pos = Map::center(t);
                            e.prev_pos = e.pos;
                        }
                    }
                }
                s.game.command(viewer, Command::Explore { units: vec![first, second], queue: false });
                let mut events = Vec::new();
                let secs = if revealed { 3 } else { 90 };
                for _ in 0..(secs * defs.rules.ticks_per_second) {
                    s.game.step();
                    events.extend(s.game.world.drain_events());
                }
                ui::hud::ingest_events(&defs, s, &events, now);
                if let Some(e) = s.game.world.entities.get(first) {
                    s.camera.jump_to(e.pos);
                    s.camera.distance = (s.camera.distance * 1.6).min(s.camera.max_distance);
                }
            }
            s.selection = vec![first];
        }
        "army" => {
            let mut ids = Vec::new();
            let lines = ["heavy_inf", "ranged_inf", "light_cav", "siege", "supply"];
            let mut k = 0;
            for (li, l) in lines.iter().enumerate() {
                let Some(line) = defs.line_id(l) else { continue };
                let Some(&ut) = defs.line_tiers[line.idx()].first() else { continue };
                for _ in 0..(6 - li).max(1) {
                    let a = k as f32 * 0.5;
                    let pos = city_pos + glam::Vec2::new(7.0 + (k % 6) as f32 * 0.9, -3.0 + (k / 6) as f32 * 0.9) + glam::Vec2::new(a.cos(), a.sin()) * 0.1;
                    ids.push(w.spawn_unit(&defs, viewer, ut, pos));
                    k += 1;
                }
            }
            if let Some(h) = ids.get(3).copied() {
                if let Some(e) = w.entities.get_mut(h) {
                    e.hp *= 0.45;
                }
            }
            s.selection = ids;
        }
        "postgame" => {
            let t = 1800.0;
            w.time = t;
            for (i, p) in w.players.iter_mut().enumerate() {
                let k = if i == 0 { 1.0 } else { 0.7 };
                p.stats.score_history = (1..=60).map(|j| (j as f32 * 30.0, (j as f32 * 9.0 * k + (j as f32 * 0.3 + i as f32).sin() * 20.0).max(0.0))).collect();
                p.score = 540.0 * k;
                p.stats.units_trained = (60.0 * k) as u32;
                p.stats.units_killed = (44.0 * k) as u32;
                p.stats.units_lost = (40.0 / k) as u32;
                p.stats.buildings_built = (31.0 * k) as u32;
                p.stats.techs_researched = (22.0 * k) as u32;
                p.stats.gathered = Res { food: 9000.0 * k, timber: 7000.0 * k, ore: 3000.0 * k, gold: 2500.0 * k, knowledge: 1200.0 * k, fuel: 0.0 };
                p.era = if i == 0 { 3 } else { 2 };
            }
            w.outcome = Some(Outcome { winning_team: Some(0), reason: "Conquest — every enemy city has fallen".into(), time: t });
            s.outcome_seen = true;
            client.mode = client::Screen::PostGame;
        }
        _ => {}
    }
}

/// Grand Campaign screenshot scenes (`--ticks N` = campaign turns auto-played first):
///   campaign-zoom     the map zoomed in on the player's main army
///   campaign-battle   battle dialog for an attack
///   campaign-report   result dialog after winning that battle in real time
///   campaign-fight    the real-time battle generated for that attack
///   campaign-demo     strategic map after N auto-played turns (also checks save/load)
/// Returns true when the screenshot was written.
fn campaign_screenshot(client: &mut client::Client, args: &Args, h: &mut headless::Headless, path: &str) -> bool {
    use ui::campaign::{CampaignAction, CampaignScreen};
    let defs = client.defs.clone();
    let mut screen = CampaignScreen::new(&defs, args.seed);
    screen.demo(&defs, args.ticks as u32, !matches!(args.scene.as_str(), "campaign-demo" | "campaign-zoom"));
    match args.scene.as_str() {
        "campaign-demo" => {
            let save = screen.save_string().expect("save campaign");
            let reloaded = CampaignScreen::load(&defs, &save).expect("load campaign");
            assert_eq!(reloaded.save_string().as_deref(), Some(save.as_str()), "campaign save/load round trip");
        }
        "campaign-zoom" => {
            let c = &screen.campaign;
            let p = c.armies_of(sovereign_sim::campaign::HUMAN).max_by_key(|a| a.troops.total()).map_or(c.human().capital, |a| a.province);
            screen.focus(p, 2.6);
        }
        "campaign-report" | "campaign-fight" => {
            if let Some(CampaignAction::StartBattle { mut setup, viewer }) = screen.start_pending_battle(&defs) {
                if args.scene == "campaign-fight" {
                    setup.reveal_map = args.reveal;
                    client.start_match(setup, viewer);
                    if let Some(s) = client.session.as_mut() {
                        sovereign_sim::campaign::apply_battle_scenario(&defs, &mut s.game.world);
                        s.game.run_ticks(1);
                    }
                    return false;
                } else {
                    // campaign battles put each slot on its own team
                    screen.battle_finished(Some(viewer), viewer);
                }
            }
        }
        _ => {}
    }
    for _ in 0..12 {
        h.frame_ui(|ctx| {
            let _ = screen.show(ctx, &defs);
        });
    }
    h.save_png(path).expect("write screenshot");
    eprintln!("[headless] wrote {path}");
    true
}

/// Replace the running match with a renderer test scene, and apply `--cam`.
fn apply_render_scene(client: &mut client::Client, args: &Args, showcase: &Option<render::showcase::Showcase>) {
    if let Some(sc) = showcase {
        if let Some(s) = client.session.as_mut() {
            s.game.world = sc.world.clone();
            s.game.ai = (0..sc.world.players.len()).map(|_| None).collect();
            s.selection = sc.selection.clone();
            s.paused = true;
            s.camera.jump_to(sc.focus);
            s.camera.distance = sc.distance;
        }
        client.frame_events = sc.events.clone();
    }
    if let (Some(c), Some(s)) = (&args.cam, client.session.as_mut()) {
        if c.len() >= 2 {
            s.camera.jump_to(glam::Vec2::new(c[0], c[1]));
        }
        if c.len() >= 3 {
            s.camera.distance = c[2].clamp(s.camera.min_distance, s.camera.max_distance);
        }
        if c.len() >= 4 {
            s.camera.yaw = c[3].to_radians();
        }
    }
}

fn main() {
    if let Some(i) = std::env::args().position(|a| a == "--render-music") {
        let argv: Vec<String> = std::env::args().collect();
        let dir = argv.get(i + 1).cloned().unwrap_or_else(|| "music-renders".into());
        let seed = argv.iter().position(|a| a == "--seed").and_then(|k| argv.get(k + 1)).and_then(|v| v.parse().ok()).unwrap_or(1);
        if let Err(e) = audio::music::offline::render_suite(std::path::Path::new(&dir), seed) {
            eprintln!("render-music: {e}");
            std::process::exit(1);
        }
        return;
    }
    let args = parse_args();
    if let Some(dir) = args.flow.clone() {
        let out = std::path::PathBuf::from(dir);
        // keep the flow's settings, saves and campaign away from the player's own
        let data = out.join("data");
        std::env::set_var("XDG_DATA_HOME", &data);
        std::env::set_var("HOME", &data);
        let defs = Arc::new(sovereign_sim::data::load_embedded());
        let log = flows::run_all(defs, &out);
        println!("verified {} steps:", log.len());
        for l in &log {
            println!("  - {l}");
        }
        return;
    }
    let mut defs = Arc::new(sovereign_sim::data::load_embedded());
    if let Some(dir) = &args.render_audio {
        if let Err(e) = audio::offline::run(std::path::Path::new(dir), defs, args.match_minutes, args.seed) {
            eprintln!("[audio] {e}");
            std::process::exit(1);
        }
        return;
    }
    let showcase = match args.scene.as_str() {
        "showcase" => Some(render::showcase::build(&defs, !args.reveal)),
        "stress" => Some(render::showcase::build_stress(&defs)),
        _ => None,
    };
    if let Some(sc) = &showcase {
        defs = Arc::new(sc.defs.clone());
    }
    let mut client = client::Client::new(defs);

    if let Some(path) = args.screenshot.clone() {
        if let Some(k) = args.ui_scale {
            client.settings.ui_scale = k;
        }
        let mut h = headless::Headless::new(args.size.0, args.size.1);
        if args.scene.starts_with("campaign-") {
            if campaign_screenshot(&mut client, &args, &mut h, &path) {
                return;
            }
            // campaign-fight: the battle is running in the client session
            client.mode = client::Screen::InGame;
        } else {
            setup_scene(&mut client, &args);
            apply_render_scene(&mut client, &args, &showcase);
        }
        if let Some(sc) = &showcase {
            h.renderer.overrides.placement = sc.ghost;
            h.renderer.overrides.hovered = sc.hovered;
        }
        if let Some((x, y)) = args.mouse {
            h.extra_events.push(egui::Event::PointerMoved(egui::pos2(x, y)));
        }
        for _ in 0..8 {
            h.frame(&mut client);
            // a pointer event once; egui keeps the position (hover tooltips need a still pointer)
            h.extra_events.clear();
            // simulation events are consumed once; advance the clock so effects evolve
            client.frame_events.clear();
            client.real_time += 0.12;
        }
        h.save_png(&path).expect("write screenshot");
        eprintln!("[headless] wrote {path}");
        return;
    }
    // windowed: start at the main menu unless a scene or spectating was requested
    if args.scene_given || args.spectate {
        setup_scene(&mut client, &args);
        apply_render_scene(&mut client, &args, &showcase);
    }
    app::run(client);
}
