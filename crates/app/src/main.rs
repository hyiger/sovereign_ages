//! Sovereign Ages — entry point.
//!
//! Usage:
//!   sovereign-ages                      play (windowed)
//!   sovereign-ages --screenshot out.png [--ticks N] [--size 1600x900] [--seed S] [--spectate]
//!                                       render one frame offscreen and exit
//!   --scene showcase                    every unit/building model in a test world (fog unless --reveal)
//!   --scene stress                      1600 units of 8 players (set SOVEREIGN_RENDER_STATS=1 for timings)
//!   --cam X,Y,DIST[,YAW_DEG]            camera target, distance and yaw for screenshots

mod app;
mod camera;
mod client;
mod gpu;
mod headless;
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
    cam: Option<Vec<f32>>,
}

fn parse_args() -> Args {
    let mut a = Args { screenshot: None, ticks: 0, size: (1600, 900), seed: 1, spectate: false, reveal: false, scene: "game".into(), cam: None };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--screenshot" => a.screenshot = it.next(),
            "--ticks" => a.ticks = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--seed" => a.seed = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--spectate" => a.spectate = true,
            "--reveal" => a.reveal = true,
            "--scene" => a.scene = it.next().unwrap_or_default(),
            "--cam" => a.cam = it.next().map(|v| v.split(',').filter_map(|s| s.parse().ok()).collect()),
            "--size" => {
                if let Some(v) = it.next() {
                    let p: Vec<u32> = v.split('x').filter_map(|s| s.parse().ok()).collect();
                    if p.len() == 2 {
                        a.size = (p[0], p[1]);
                    }
                }
            }
            _ => eprintln!("unknown argument: {arg}"),
        }
    }
    a
}

fn main() {
    let args = parse_args();
    let mut defs = Arc::new(sovereign_sim::data::load_embedded());
    let showcase = match args.scene.as_str() {
        "showcase" => Some(render::showcase::build(&defs, !args.reveal)),
        "stress" => Some(render::showcase::build_stress(&defs)),
        _ => None,
    };
    if let Some(sc) = &showcase {
        defs = Arc::new(sc.defs.clone());
    }
    let mut client = client::Client::new(defs);
    let mut setup = MatchSetup { seed: args.seed, reveal_map: args.reveal, ..Default::default() };
    if args.spectate {
        for p in &mut setup.players {
            p.controller = Controller::Ai { difficulty: Difficulty::Hard, personality: Personality::Balanced };
        }
    }
    if args.scene == "game" {
        client.start_match(setup, 0);
    }
    if let Some(sc) = &showcase {
        client.start_match(MatchSetup { seed: args.seed, reveal_map: true, ..Default::default() }, 0);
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

    if let Some(path) = args.screenshot {
        let mut h = headless::Headless::new(args.size.0, args.size.1);
        if let Some(s) = client.session.as_mut() {
            s.game.run_ticks(args.ticks);
        }
        if let Some(sc) = &showcase {
            h.renderer.overrides.placement = sc.ghost;
            h.renderer.overrides.hovered = sc.hovered;
        }
        for _ in 0..3 {
            h.frame(&mut client);
            // events are consumed once; advance the clock so effects evolve between frames
            client.frame_events.clear();
            client.real_time += 0.12;
        }
        h.save_png(&path).expect("write screenshot");
        eprintln!("[headless] wrote {path}");
        return;
    }
    app::run(client);
}
