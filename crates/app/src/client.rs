//! Game client: owns the current screen, the running match session, camera,
//! selection and input state. Platform glue (`app.rs`, `headless.rs`) feeds it
//! events and asks it to draw UI and provide scene parameters.

use crate::camera::Camera;
use crate::render::SceneParams;
use glam::Vec2;
use sovereign_sim::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

pub struct Session {
    pub game: Game,
    pub camera: Camera,
    pub selection: Vec<EntityId>,
    /// Local player id.
    pub viewer: PlayerId,
    /// Real seconds accumulated toward the next fixed tick.
    pub accumulator: f32,
    /// Game speed multiplier (1.0 = normal).
    pub speed: f32,
    pub paused: bool,
}

impl Session {
    pub fn new(defs: Arc<Defs>, setup: MatchSetup, viewer: PlayerId) -> Session {
        let game = Game::new(defs.clone(), setup);
        let mut camera = Camera::default();
        if let Some(c) = game.world.player(viewer).capital.and_then(|c| game.world.entities.get(c)) {
            camera.target = c.pos;
        }
        Session { game, camera, selection: Vec::new(), viewer, accumulator: 0.0, speed: 1.0, paused: false }
    }

    /// Interpolation factor for rendering between ticks.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / self.game.dt()).clamp(0.0, 1.0)
    }
}

pub struct Client {
    pub defs: Arc<Defs>,
    pub session: Option<Session>,
    pub screen: Vec2,
    pub mouse: Vec2,
    pub keys: HashSet<KeyCode>,
    pub quit_requested: bool,
    /// Display scale (points -> pixels).
    pub pixels_per_point: f32,
    /// Simulation events drained during the last `update` (renderer effects + UI notifications).
    pub frame_events: Vec<GameEvent>,
    /// Wall-clock seconds since start (animations).
    pub real_time: f32,
}

impl Client {
    pub fn new(defs: Arc<Defs>) -> Client {
        Client { defs, session: None, screen: Vec2::new(1600.0, 900.0), mouse: Vec2::ZERO, keys: HashSet::new(), quit_requested: false, pixels_per_point: 1.0, frame_events: Vec::new(), real_time: 0.0 }
    }

    pub fn start_match(&mut self, setup: MatchSetup, viewer: PlayerId) {
        self.session = Some(Session::new(self.defs.clone(), setup, viewer));
    }

    /// Advance the simulation with a fixed timestep and apply continuous input (camera pan).
    pub fn update(&mut self, real_dt: f32) {
        let real_dt = real_dt.min(0.25);
        self.real_time += real_dt;
        self.frame_events.clear();
        let Some(s) = self.session.as_mut() else { return };
        // keyboard camera pan
        let mut pan = Vec2::ZERO;
        for (k, d) in [
            (KeyCode::KeyW, Vec2::new(0.0, 1.0)),
            (KeyCode::ArrowUp, Vec2::new(0.0, 1.0)),
            (KeyCode::KeyS, Vec2::new(0.0, -1.0)),
            (KeyCode::ArrowDown, Vec2::new(0.0, -1.0)),
            (KeyCode::KeyA, Vec2::new(-1.0, 0.0)),
            (KeyCode::ArrowLeft, Vec2::new(-1.0, 0.0)),
            (KeyCode::KeyD, Vec2::new(1.0, 0.0)),
            (KeyCode::ArrowRight, Vec2::new(1.0, 0.0)),
        ] {
            if self.keys.contains(&k) {
                pan += d;
            }
        }
        if pan != Vec2::ZERO {
            s.camera.pan(-pan.x * 900.0 * real_dt, pan.y * 900.0 * real_dt);
        }
        let (mw, mh) = (s.game.world.map.w as f32, s.game.world.map.h as f32);
        s.camera.update(real_dt);
        s.camera.clamp_to(mw, mh);

        if s.paused {
            return;
        }
        s.accumulator += real_dt * s.speed;
        let dt = s.game.dt();
        let mut steps = 0;
        while s.accumulator >= dt && steps < 8 {
            s.game.step();
            s.accumulator -= dt;
            steps += 1;
        }
        if steps == 8 {
            s.accumulator = 0.0;
        }
        self.frame_events = s.game.world.drain_events();
    }

    pub fn on_event(&mut self, event: &WindowEvent, egui_consumed: bool) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = Vec2::new(position.x as f32, position.y as f32);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            if !egui_consumed {
                                self.keys.insert(code);
                            }
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !egui_consumed => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if let Some(s) = self.session.as_mut() {
                    s.camera.zoom(steps);
                }
            }
            _ => {}
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        egui::Area::new(egui::Id::new("hud-top")).fixed_pos(egui::pos2(8.0, 8.0)).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| match &self.session {
                Some(s) => {
                    let p = s.game.world.player(s.viewer);
                    let r = p.res;
                    ui.label(format!(
                        "Sovereign Ages — {}  |  Food {:.0}  Timber {:.0}  Ore {:.0}  Gold {:.0}  Knowledge {:.0}  Fuel {:.0}  |  Pop {}/{}  |  {}",
                        self.defs.eras[p.era as usize].name,
                        r.food,
                        r.timber,
                        r.ore,
                        r.gold,
                        r.knowledge,
                        r.fuel,
                        p.pop,
                        p.mods.pop_cap,
                        fmt_time(s.game.world.time)
                    ));
                }
                None => {
                    ui.label("Sovereign Ages");
                }
            });
        });
    }

    pub fn scene(&self) -> Option<SceneParams<'_>> {
        let s = self.session.as_ref()?;
        Some(SceneParams {
            world: &s.game.world,
            defs: &self.defs,
            camera: &s.camera,
            viewer: s.viewer,
            alpha: s.alpha(),
            selection: &s.selection,
            hovered: None,
            placement: None,
            real_time: self.real_time,
        })
    }
}

pub fn fmt_time(t: f32) -> String {
    let s = t as u32;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}
