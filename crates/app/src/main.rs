//! Sovereign Ages — entry point.
//!
//! Usage:
//!   sovereign-ages                      play (windowed)
//!   sovereign-ages --screenshot out.png [--ticks N] [--size 1600x900] [--seed S] [--spectate]
//!                                       render one frame offscreen and exit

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
}

fn parse_args() -> Args {
    let mut a = Args { screenshot: None, ticks: 0, size: (1600, 900), seed: 1, spectate: false, reveal: false, scene: "game".into() };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--screenshot" => a.screenshot = it.next(),
            "--ticks" => a.ticks = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
            "--seed" => a.seed = it.next().and_then(|v| v.parse().ok()).unwrap_or(1),
            "--spectate" => a.spectate = true,
            "--reveal" => a.reveal = true,
            "--scene" => a.scene = it.next().unwrap_or_default(),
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
    let defs = Arc::new(sovereign_sim::data::load_embedded());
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

    if let Some(path) = args.screenshot {
        let mut h = headless::Headless::new(args.size.0, args.size.1);
        if let Some(s) = client.session.as_mut() {
            s.game.run_ticks(args.ticks);
        }
        for _ in 0..3 {
            h.frame(&mut client);
        }
        h.save_png(&path).expect("write screenshot");
        eprintln!("[headless] wrote {path}");
        return;
    }
    app::run(client);
}
