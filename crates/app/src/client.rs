//! Game client: owns the current screen (main menu → setup → match → summary,
//! plus the Grand Campaign), the running match session (Game + camera +
//! selection + input/HUD state), settings and save/load. Platform glue
//! (`app.rs`, `headless.rs`) feeds it frame times, asks it to draw the UI and
//! to provide scene parameters for the renderer.

use crate::camera::Camera;
use crate::input::{self, InputState, Targeting};
use crate::render::SceneParams;
use crate::ui::campaign::{CampaignAction, CampaignScreen};
use crate::ui::hud::{self, HudState};
use crate::ui::menu::{self, MenuAction, PauseAction, PostAction};
use crate::ui::saves::{self, SavesAction, SavesWindow};
use crate::ui::settings::{self, Settings};
use crate::ui::setup::{SetupAction, SetupScreen};
use crate::ui::windows;
use glam::Vec2;
use sovereign_sim::prelude::*;
use std::collections::HashSet;
use std::sync::Arc;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    MainMenu,
    Setup,
    Campaign,
    InGame,
    PostGame,
}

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
    /// This match is a Grand Campaign battle.
    pub campaign_battle: bool,
    pub input: InputState,
    pub hud: HudState,
    /// Pause menu (Esc) is open; the simulation is halted while it is.
    pub menu_open: bool,
    pub resigned: bool,
    /// The end-of-match banner has been dismissed.
    pub outcome_seen: bool,
}

impl Session {
    pub fn new(defs: Arc<Defs>, setup: MatchSetup, viewer: PlayerId) -> Session {
        Session::from_game(Game::new(defs, setup), viewer)
    }

    pub fn from_game(game: Game, viewer: PlayerId) -> Session {
        let mut camera = Camera::default();
        let w = &game.world;
        let home = w.player(viewer).capital.and_then(|c| w.entities.get(c)).map(|e| e.pos).or_else(|| w.owned(viewer).next().map(|e| e.pos));
        camera.target = home.unwrap_or(Vec2::new(w.map.w as f32 * 0.5, w.map.h as f32 * 0.5));
        Session {
            game,
            camera,
            selection: Vec::new(),
            viewer,
            accumulator: 0.0,
            speed: 1.0,
            paused: false,
            campaign_battle: false,
            input: InputState::default(),
            hud: HudState::default(),
            menu_open: false,
            resigned: false,
            outcome_seen: false,
        }
    }

    /// Interpolation factor for rendering between ticks.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / self.game.dt()).clamp(0.0, 1.0)
    }

    /// The local viewer is watching an AI-controlled nation: no commands are issued.
    pub fn spectating(&self) -> bool {
        self.game.world.player(self.viewer).is_ai()
    }

    pub fn human_team(&self) -> u8 {
        self.game.world.player(self.viewer).team
    }

    /// Match result from the local player's point of view: (won, headline reason).
    pub fn result(&self) -> Option<(bool, String)> {
        if let Some(o) = &self.game.world.outcome {
            let won = o.winning_team == Some(self.human_team());
            return Some((won, o.reason.clone()));
        }
        if self.resigned {
            return Some((false, "You resigned.".into()));
        }
        if !self.game.world.player(self.viewer).alive && !self.game.world.player(self.viewer).is_ai() {
            return Some((false, "Your nation has fallen.".into()));
        }
        None
    }

    /// Winning team to report to the campaign (resignations count as a win for the strongest enemy).
    pub fn winning_team(&self) -> Option<u8> {
        if let Some(o) = &self.game.world.outcome {
            return o.winning_team;
        }
        let me = self.human_team();
        self.game.world.players.iter().filter(|p| p.alive && p.team != me).max_by(|a, b| a.score.total_cmp(&b.score)).map(|p| p.team)
    }
}

pub struct Client {
    pub defs: Arc<Defs>,
    pub session: Option<Session>,
    /// Window size in physical pixels.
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
    pub mode: Screen,
    pub settings: Settings,
    pub settings_open: bool,
    pub saves: Option<SavesWindow>,
    pub setup: SetupScreen,
    pub campaign: Option<CampaignScreen>,
    /// Short status line on menus (e.g. load errors).
    pub status: Option<(String, bool)>,
    last_dt: f32,
    fps: f32,
    applied_scale: f32,
}

impl Client {
    pub fn new(defs: Arc<Defs>) -> Client {
        let settings = Settings::load();
        let setup = SetupScreen::new(&defs);
        Client {
            defs,
            session: None,
            screen: Vec2::new(1600.0, 900.0),
            mouse: Vec2::ZERO,
            keys: HashSet::new(),
            quit_requested: false,
            pixels_per_point: 1.0,
            frame_events: Vec::new(),
            real_time: 0.0,
            mode: Screen::MainMenu,
            settings,
            settings_open: false,
            saves: None,
            setup,
            campaign: None,
            status: None,
            last_dt: 1.0 / 60.0,
            fps: 60.0,
            applied_scale: 1.0,
        }
    }

    pub fn start_match(&mut self, setup: MatchSetup, viewer: PlayerId) {
        let mut s = Session::new(self.defs.clone(), setup, viewer);
        s.speed = self.settings.default_speed;
        self.session = Some(s);
        self.mode = Screen::InGame;
        self.frame_events.clear();
    }

    fn start_campaign_battle(&mut self, setup: MatchSetup, viewer: PlayerId) {
        self.start_match(setup, viewer);
        if let Some(s) = self.session.as_mut() {
            s.campaign_battle = true;
            // forts beside capitals, era head starts and other campaign-card effects
            sovereign_sim::campaign::apply_battle_scenario(&self.defs, &mut s.game.world);
        }
    }

    /// End a campaign battle: report the result and return to the strategic map.
    fn finish_campaign_battle(&mut self) {
        if let Some(s) = self.session.take() {
            if let Some(c) = self.campaign.as_mut() {
                c.battle_finished(s.winning_team(), s.human_team());
            }
        }
        self.mode = if self.campaign.is_some() { Screen::Campaign } else { Screen::MainMenu };
    }

    fn quit_to_menu(&mut self) {
        let campaign = self.session.as_ref().is_some_and(|s| s.campaign_battle);
        if campaign {
            self.finish_campaign_battle();
        } else {
            self.session = None;
            self.mode = Screen::MainMenu;
        }
    }

    pub(crate) fn load_game(&mut self, path: &std::path::Path) -> Result<(), String> {
        let (game, viewer) = saves::load(self.defs.clone(), path)?;
        let mut s = Session::from_game(game, viewer);
        s.speed = self.settings.default_speed;
        self.session = Some(s);
        self.mode = Screen::InGame;
        Ok(())
    }

    /// Advance the simulation with a fixed timestep.
    pub fn update(&mut self, real_dt: f32) {
        let real_dt = real_dt.min(0.25);
        self.real_time += real_dt;
        self.last_dt = real_dt;
        if real_dt > 0.0 {
            self.fps = self.fps * 0.92 + (1.0 / real_dt) * 0.08;
        }
        self.frame_events.clear();
        if self.mode != Screen::InGame {
            return;
        }
        let Some(s) = self.session.as_mut() else { return };
        // smooth zoom / rotation / focus glide (renderer camera)
        s.camera.update(real_dt);
        let halted = s.paused || s.menu_open || s.result().is_some() || self.saves.is_some() || self.settings_open;
        if !halted {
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
        }
        self.frame_events = s.game.world.drain_events();
        hud::ingest_events(&self.defs, s, &self.frame_events, self.real_time as f64);
    }

    /// Raw window events. All game input is read through egui in `ui()`; this
    /// only tracks low-level state for diagnostics.
    pub fn on_event(&mut self, event: &WindowEvent, _egui_consumed: bool) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = Vec2::new(position.x as f32, position.y as f32);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match event.state {
                        ElementState::Pressed => {
                            self.keys.insert(code);
                        }
                        ElementState::Released => {
                            self.keys.remove(&code);
                        }
                    }
                }
            }
            WindowEvent::Focused(false) => self.keys.clear(),
            _ => {}
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        // UI scale from settings, limited so the HUD (~1000×640 points) always fits the window
        let native = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.25);
        let fit = (self.screen.x / native / 1000.0).min(self.screen.y / native / 640.0);
        let zoom = self.settings.ui_scale.min(fit).max(0.5);
        if (zoom - self.applied_scale).abs() > 1e-3 {
            ctx.set_zoom_factor(zoom);
            self.applied_scale = zoom;
        }
        // Overlay windows first: they consume Escape before the screens see it.
        if self.settings_open && settings::window(ctx, &mut self.settings) {
            self.settings_open = false;
            self.settings.save();
        }
        if let Some(w) = self.saves.as_mut() {
            match w.show(ctx) {
                Some(SavesAction::Close) => self.saves = None,
                Some(SavesAction::Save(name)) => {
                    if let Some(s) = self.session.as_ref() {
                        match saves::save(&s.game, s.viewer, &name) {
                            Ok(p) => {
                                w.refresh();
                                w.status = Some((format!("Saved to {}", p.display()), true));
                            }
                            Err(e) => w.status = Some((format!("Save failed: {e}"), false)),
                        }
                    }
                }
                Some(SavesAction::Load(path)) => match self.load_game(&path) {
                    Ok(()) => self.saves = None,
                    Err(e) => {
                        if let Some(w) = self.saves.as_mut() {
                            w.status = Some((format!("Could not load: {e}"), false));
                        }
                    }
                },
                None => {}
            }
        }
        let overlay = self.settings_open || self.saves.is_some();

        match self.mode {
            Screen::MainMenu => {
                let has_campaign = self.campaign.is_some();
                match menu::main_menu(ctx, has_campaign, self.status.as_ref(), overlay) {
                    Some(MenuAction::NewSkirmish) => {
                        self.status = None;
                        self.mode = Screen::Setup;
                    }
                    Some(MenuAction::Campaign) => {
                        if self.campaign.is_none() {
                            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(7);
                            self.campaign = Some(CampaignScreen::new(&self.defs, seed));
                        }
                        self.mode = Screen::Campaign;
                    }
                    Some(MenuAction::Load) => self.saves = Some(SavesWindow::new(false, String::new())),
                    Some(MenuAction::Settings) => self.settings_open = true,
                    Some(MenuAction::Quit) => self.quit_requested = true,
                    None => {}
                }
            }
            Screen::Setup => match self.setup.show(ctx, &self.defs) {
                Some(SetupAction::Back) => self.mode = Screen::MainMenu,
                Some(SetupAction::Start(setup, viewer)) => self.start_match(setup, viewer),
                None => {}
            },
            Screen::Campaign => {
                menu::backdrop(ctx);
                let action = match self.campaign.as_mut() {
                    Some(c) => c.show(ctx, &self.defs),
                    None => Some(CampaignAction::ExitToMenu),
                };
                match action {
                    Some(CampaignAction::StartBattle { setup, viewer }) => self.start_campaign_battle(setup, viewer),
                    Some(CampaignAction::ExitToMenu) => self.mode = Screen::MainMenu,
                    None => {}
                }
            }
            Screen::InGame => self.ingame_ui(ctx, overlay),
            Screen::PostGame => {
                let action = match self.session.as_ref() {
                    Some(s) => menu::post_game(ctx, &self.defs, s),
                    None => Some(PostAction::Menu),
                };
                match action {
                    Some(PostAction::Menu) => self.quit_to_menu(),
                    Some(PostAction::Campaign) => self.finish_campaign_battle(),
                    None => {}
                }
            }
        }
    }

    fn ingame_ui(&mut self, ctx: &egui::Context, overlay: bool) {
        let defs = self.defs.clone();
        let Some(s) = self.session.as_mut() else {
            self.mode = Screen::MainMenu;
            return;
        };
        let now = self.real_time as f64;
        hud::draw(ctx, s, &defs, &self.settings, self.fps, now, overlay);
        windows::draw(ctx, s, &defs);

        let result = s.result();
        let mut blocked = overlay || s.menu_open;
        if s.menu_open && !overlay {
            match menu::pause_menu(ctx, s) {
                Some(PauseAction::Resume) => s.menu_open = false,
                Some(PauseAction::Save) => {
                    let name = format!("{} {}", s.game.world.setup.map_kind.name(), crate::client::fmt_time(s.game.world.time).replace(':', "-"));
                    self.saves = Some(SavesWindow::new(true, name));
                }
                Some(PauseAction::Load) => self.saves = Some(SavesWindow::new(false, String::new())),
                Some(PauseAction::Settings) => self.settings_open = true,
                Some(PauseAction::Resign) => {
                    let viewer = s.viewer;
                    s.game.command(viewer, Command::Resign);
                    s.game.step();
                    s.resigned = true;
                    s.menu_open = false;
                }
                Some(PauseAction::QuitToMenu) => {
                    self.quit_to_menu();
                    return;
                }
                None => {}
            }
        }
        if let (Some((won, reason)), false) = (result, s.outcome_seen) {
            blocked = true;
            match menu::outcome_banner(ctx, won, &reason, s.campaign_battle) {
                Some(PostAction::Menu) => {
                    s.outcome_seen = true;
                    self.mode = Screen::PostGame;
                    return;
                }
                Some(PostAction::Campaign) => {
                    self.finish_campaign_battle();
                    return;
                }
                None => {}
            }
        }
        let f = input::FrameCtx { defs: &defs, settings: &self.settings, screen: self.screen, dt: self.last_dt, blocked };
        input::handle(ctx, s, &f);
        input::draw_overlays(ctx, s, &defs, self.screen);
        if std::mem::take(&mut s.input.open_menu) {
            if s.hud.any_dialog_open() {
                s.hud.close_dialogs();
            } else {
                s.menu_open = true;
                s.input.targeting = Targeting::None;
            }
        }
        if std::mem::take(&mut s.input.toggle_tech) {
            s.hud.show_tech = !s.hud.show_tech;
        }
        if std::mem::take(&mut s.input.toggle_scores) {
            s.hud.show_scores = !s.hud.show_scores;
        }
        // keep keyboard focus off buttons so hotkeys (Tab/Space/arrows) stay with the game
        if !ctx.text_edit_focused() {
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
        }
    }

    pub fn scene(&self) -> Option<SceneParams<'_>> {
        if self.mode != Screen::InGame {
            return None;
        }
        let s = self.session.as_ref()?;
        Some(SceneParams {
            world: &s.game.world,
            defs: &self.defs,
            camera: &s.camera,
            viewer: s.viewer,
            alpha: s.alpha(),
            selection: &s.selection,
            hovered: s.input.hovered,
            placement: s.input.placement,
            real_time: self.real_time,
        })
    }
}

pub fn fmt_time(t: f32) -> String {
    let s = t as u32;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}
