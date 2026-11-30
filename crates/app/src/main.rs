//! Sovereign Ages — entry point.
//!
//! Usage:
//!   sovereign-ages                      play (windowed)
//!   sovereign-ages --screenshot out.png [--ticks N] [--size 1600x900] [--seed S] [--spectate] [--scene game|campaign|campaign-zoom|campaign-battle|campaign-report|campaign-fight]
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
        // Grand Campaign scenes (`--ticks N` = campaign turns auto-played first):
        //   campaign          strategic map (also checks the save/load round trip)
        //   campaign-zoom     the map zoomed in on the player's main army
        //   campaign-battle   battle dialog for an attack
        //   campaign-report   result dialog after winning that battle in real time
        //   campaign-fight    the real-time battle generated for that attack
        let mut game_ticks = args.ticks;
        if args.scene.starts_with("campaign") {
            use ui::campaign::{CampaignAction, CampaignScreen};
            let defs = client.defs.clone();
            let mut screen = CampaignScreen::new(&defs, args.seed);
            screen.demo(&defs, args.ticks as u32, !matches!(args.scene.as_str(), "campaign" | "campaign-zoom"));
            game_ticks = 1;
            match args.scene.as_str() {
                "campaign" => {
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
                            }
                        } else {
                            // campaign battles put each slot on its own team
                            screen.battle_finished(Some(viewer), viewer);
                        }
                    }
                }
                _ => {}
            }
            if client.session.is_none() {
                for _ in 0..12 {
                    h.frame_ui(|ctx| {
                        let _ = screen.show(ctx, &defs);
                    });
                }
                h.save_png(&path).expect("write screenshot");
                eprintln!("[headless] wrote {path}");
                return;
            }
        }
        if let Some(s) = client.session.as_mut() {
            s.game.run_ticks(game_ticks);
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
