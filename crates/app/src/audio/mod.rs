//! Audio engine: procedural sound effects, generative music, mixing and output.
//!
//! Threads:
//! * **game thread** — `Audio::frame` runs once per rendered frame after the UI
//!   pass. The `Director` turns simulation events, camera, selection, HUD notes,
//!   widget clicks and screen changes into `Cmd`s pushed onto a lock-free ring.
//! * **audio thread** — the device callback (`backend`) drains the ring and
//!   renders the `Mixer` (voices, loops, music, buses, compressor, limiter).
//!   It never allocates, blocks or does I/O; replaced objects come back over a
//!   second ring and are dropped here.
//! * **bank thread** — at startup every effect is synthesized from code
//!   (`sfx::build`, parallel) at the device rate; the game starts silent and
//!   effects play once the bank arrives (music plays immediately).
//!
//! Only macOS opens a device; elsewhere (and with `SOVEREIGN_NO_AUDIO=1`) the
//! null backend runs and no bank is built. Headless screenshots never create
//! `Audio`. `--render-audio DIR` renders everything offline (`offline.rs`).
//!
//! Widgets request interface sounds with `audio::cue` / `audio::hover` (a
//! thread-local queue drained by `frame`); egui's own click events
//! (`PlatformOutput::events`) cover every standard button, checkbox and slider.

pub mod backend;
pub mod director;
pub mod dsp;
pub mod mixer;
pub mod music;
pub mod offline;
pub mod ring;
pub mod sfx;
pub mod wav;

use crate::client::{Client, Screen};
use crate::ui::hud::NoteKind;
use backend::SharedMixer;
use director::{Director, Sink, View};
use mixer::{Bus, Cmd, Garbage, Mixer, N_BUS};
use music::{MusicPlayer, MusicScene};
use sfx::{Bank, Sfx};
use sovereign_sim::prelude::*;
use std::cell::RefCell;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// An interface sound requested by a widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Click,
    Denied,
    PlaceBlocked,
    Coins,
    /// The pointer is over this widget this frame (a tick plays when a hover starts).
    Hover(u64),
}

thread_local! {
    static CUES: RefCell<Vec<Cue>> = const { RefCell::new(Vec::new()) };
}

/// Request an interface sound from UI code (no-op when audio is not running).
pub fn cue(c: Cue) {
    CUES.with(|q| {
        let mut q = q.borrow_mut();
        if q.len() < 64 {
            q.push(c);
        }
    });
}

/// Report that the pointer hovers a widget that should tick on hover.
pub fn hover(id: egui::Id) {
    cue(Cue::Hover(id.value()));
}

fn take_cues() -> Vec<Cue> {
    CUES.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

/// Perceptual volume (slider 0..1) to linear gain.
pub fn volume_gain(v: f32) -> f32 {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    v * v
}

struct Live {
    mixer: SharedMixer,
    tx: ring::Producer<Cmd>,
    garbage: ring::Consumer<Garbage>,
    device: Option<backend::Device>,
    rate: u32,
    check_at: Instant,
    warned: bool,
}

impl Sink for Live {
    fn send(&mut self, c: Cmd) {
        // a full ring drops the command (on this thread)
        let _ = self.tx.push(c);
    }
}

/// What the client looked like last frame (to detect changes).
#[derive(Default)]
struct Track {
    in_match: bool,
    world_time: f32,
    sel: Vec<EntityId>,
    marker_time: f64,
    note_time: f64,
    menu_open: bool,
    settings_open: bool,
    saves_open: bool,
    dialogs: bool,
    result_seen: bool,
    placement_valid: Option<bool>,
    rares: u32,
    gold: f32,
    gold_rate: f32,
    hover: Option<u64>,
    slider_at: f64,
}

#[derive(Clone, Copy)]
struct Sent {
    bus: [f32; N_BUS],
    master: f32,
    scene: Option<MusicScene>,
    era: u8,
    intensity: f32,
}

pub struct Audio {
    director: Director,
    live: Option<Live>,
    bank_rx: Option<mpsc::Receiver<Arc<Bank>>>,
    focused: bool,
    occluded: bool,
    mute_in_background: bool,
    master_volume: f32,
    track: Track,
    sent: Sent,
    shut: bool,
}

fn spawn_bank(rate: u32) -> Option<mpsc::Receiver<Arc<Bank>>> {
    let (tx, rx) = mpsc::channel();
    let r = std::thread::Builder::new().name("sfx-bank".into()).spawn(move || {
        let t = Instant::now();
        let bank = Arc::new(sfx::build(rate));
        let n: usize = bank.sets.iter().map(|s| s.len()).sum();
        eprintln!("[audio] {n} sounds synthesized in {:.2} s ({:.0} MB)", t.elapsed().as_secs_f32(), bank.total_bytes() as f32 / 1e6);
        let _ = tx.send(bank);
    });
    r.ok().map(|_| rx)
}

impl Audio {
    /// Audio that does nothing (no device, no bank).
    pub fn null() -> Audio {
        Audio {
            director: Director::new(0x5eed),
            live: None,
            bank_rx: None,
            focused: true,
            occluded: false,
            mute_in_background: true,
            master_volume: 1.0,
            track: Track::default(),
            sent: Sent { bus: [-1.0; N_BUS], master: -1.0, scene: None, era: u8::MAX, intensity: -1.0 },
            shut: false,
        }
    }

    /// Open the default output device and start synthesizing the sound bank in
    /// the background. Falls back to the null backend when no device opens.
    pub fn start() -> Audio {
        let mut a = Audio::null();
        if backend::disabled_by_env() {
            eprintln!("[audio] disabled by SOVEREIGN_NO_AUDIO");
            return a;
        }
        let (tx, rx) = ring::ring::<Cmd>(2048);
        let (gtx, grx) = ring::ring::<Garbage>(32);
        let mixer: SharedMixer = Arc::new(Mutex::new(Mixer::new(48000, Some(rx), Some(gtx))));
        match backend::open(&mixer) {
            Ok(dev) => {
                let rate = dev.rate();
                eprintln!("[audio] output: {} at {rate} Hz", dev.name());
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(1);
                let mut live = Live { mixer, tx, garbage: grx, device: Some(dev), rate, check_at: Instant::now() + Duration::from_secs(2), warned: false };
                live.send(Cmd::Music(Box::new(MusicPlayer::new(rate, seed))));
                a.bank_rx = spawn_bank(rate);
                a.live = Some(live);
            }
            Err(e) => eprintln!("[audio] {e}"),
        }
        a
    }

    /// A device is open (sound can be heard).
    #[allow(dead_code)]
    pub fn is_live(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.device.is_some())
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        self.push_master();
    }

    pub fn set_occluded(&mut self, occluded: bool) {
        self.occluded = occluded;
        self.push_master();
    }

    fn master_target(&self) -> f32 {
        let away = !self.focused || self.occluded;
        if self.mute_in_background && away {
            0.0
        } else {
            volume_gain(self.master_volume)
        }
    }

    /// Send the master gain now (focus changes can stop frames from running).
    fn push_master(&mut self) {
        let m = self.master_target();
        if let Some(live) = self.live.as_mut() {
            if (m - self.sent.master).abs() > 1e-4 {
                self.sent.master = m;
                live.send(Cmd::Master(m));
            }
        }
    }

    /// Fade out and close the device (idempotent; also runs on drop).
    pub fn shutdown(&mut self) {
        if self.shut {
            return;
        }
        self.shut = true;
        if let Some(live) = self.live.as_mut() {
            live.send(Cmd::Master(0.0));
            if live.device.is_some() {
                std::thread::sleep(Duration::from_millis(120));
            }
            if let Some(mut d) = live.device.take() {
                d.pause();
            }
        }
        self.live = None;
    }

    fn housekeeping(&mut self) {
        let Some(live) = self.live.as_mut() else { return };
        while live.garbage.pop().is_some() {}
        if let Some(rx) = &self.bank_rx {
            match rx.try_recv() {
                Ok(bank) => {
                    self.director.set_bank(bank.clone());
                    live.send(Cmd::Bank(bank));
                    self.bank_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.bank_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let now = Instant::now();
        if now < live.check_at {
            return;
        }
        live.check_at = now + Duration::from_secs(2);
        let healthy = live.device.as_ref().is_some_and(|d| !d.failed());
        if healthy {
            return;
        }
        // drop the old stream first: its callback releases the mixer
        live.device = None;
        match backend::open(&live.mixer) {
            Ok(d) => {
                eprintln!("[audio] output: {} at {} Hz", d.name(), d.rate());
                if d.rate() != live.rate {
                    live.rate = d.rate();
                    live.send(Cmd::Music(Box::new(MusicPlayer::new(live.rate, 7))));
                    self.sent.scene = None;
                    self.bank_rx = spawn_bank(live.rate);
                }
                live.device = Some(d);
                live.warned = false;
                self.sent.master = -1.0;
            }
            Err(e) => {
                if !live.warned {
                    eprintln!("[audio] {e}; silent until an output device is available");
                    live.warned = true;
                }
                live.check_at = now + Duration::from_secs(5);
            }
        }
    }

    /// Per-frame update from the client state and this frame's egui output.
    pub fn frame(&mut self, client: &Client, ui: &egui::PlatformOutput, dt: f32) {
        let cues = take_cues();
        if self.live.is_none() {
            return;
        }
        self.housekeeping();
        let now = client.real_time as f64;
        let s = &client.settings;
        self.mute_in_background = s.mute_in_background;
        self.master_volume = s.master_volume;
        self.director.stinger = false;

        let session = client.session.as_ref();
        let in_match = matches!(client.mode, Screen::InGame) && session.is_some();
        let halted = session.is_some_and(|x| x.paused || x.menu_open) || client.settings_open || client.saves.is_some();
        let duck_fx = in_match && halted;
        let result = session.and_then(|x| x.result());

        // ---- match world ------------------------------------------------------
        let (director, live) = (&mut self.director, self.live.as_mut().unwrap());
        if let (true, Some(x)) = (in_match, session) {
            let w = &x.game.world;
            if !self.track.in_match || w.time + 1.0 < self.track.world_time {
                // a new or reloaded match
                self.track.in_match = true;
                self.track.sel.clear();
                self.track.marker_time = now;
                self.track.note_time = now;
                self.track.result_seen = result.is_some();
                self.track.rares = rare_count(&client.defs, w, x.viewer);
                self.track.gold = w.players.get(x.viewer as usize).map_or(0.0, |p| p.stats.gathered.gold);
            }
            self.track.world_time = w.time;
            let view = View { defs: &client.defs, world: w, viewer: x.viewer, camera: &x.camera, screen: client.screen };
            director.world_frame(&view, &client.frame_events, dt, now, live);
            if !x.spectating() {
                Self::match_ui(director, live, &mut self.track, client, x, now, dt);
            }
            // victory / defeat stinger, once
            if let (Some((won, _)), false) = (&result, self.track.result_seen) {
                self.track.result_seen = true;
                let s = if *won { Sfx::Victory } else { Sfx::Defeat };
                if director.play_2d(s, 1.0, 0.0, now, live) {
                    director.music_duck_until = now + 4.5;
                }
                director.stinger = true;
            }
        } else if self.track.in_match {
            self.track.in_match = false;
            director.stop_loops(live);
            live.send(Cmd::Hush);
        }

        // ---- interface ---------------------------------------------------------
        Self::overlay_changes(director, live, &mut self.track, client, now);
        Self::widget_sounds(director, live, &mut self.track, ui, &cues, now);
        if let Some(x) = session.filter(|_| in_match) {
            Self::note_tones(director, live, &mut self.track, x, now);
        }

        // ---- buses and music ------------------------------------------------
        let duck_music = now < director.music_duck_until;
        let gains = [
            volume_gain(s.music_volume) * if duck_music { 0.4 } else { 1.0 },
            volume_gain(s.effects_volume) * if duck_fx { 0.3 } else { 1.0 },
            volume_gain(s.interface_volume),
            volume_gain(s.ambience_volume) * if duck_fx { 0.5 } else { 1.0 },
        ];
        for b in Bus::ALL {
            let g = gains[b.idx()];
            if (g - self.sent.bus[b.idx()]).abs() > 1e-4 {
                self.sent.bus[b.idx()] = g;
                live.send(Cmd::Bus(b, g));
            }
        }
        let scene = match client.mode {
            Screen::MainMenu | Screen::Setup => MusicScene::Menu,
            Screen::Campaign => MusicScene::Campaign,
            Screen::InGame | Screen::PostGame => match &result {
                Some((true, _)) => MusicScene::Victory,
                Some((false, _)) => MusicScene::Defeat,
                None if client.mode == Screen::InGame => MusicScene::Game,
                None => MusicScene::Menu,
            },
        };
        if self.sent.scene != Some(scene) {
            self.sent.scene = Some(scene);
            live.send(Cmd::MusicScene(scene));
        }
        if let Some(x) = session.filter(|_| in_match) {
            let era = x.game.world.players.get(x.viewer as usize).map_or(0, |p| p.era);
            if era != self.sent.era {
                self.sent.era = era;
                live.send(Cmd::MusicEra(era));
            }
        }
        let intensity = if in_match { director.intensity() } else { 0.0 };
        if (intensity - self.sent.intensity).abs() > 0.01 || (intensity == 0.0 && self.sent.intensity != 0.0) {
            self.sent.intensity = intensity;
            live.send(Cmd::MusicIntensity(intensity));
        }
        self.push_master();
    }

    /// Unit acknowledgments, placement feedback, rare resources and trade income.
    fn match_ui(d: &mut Director, live: &mut Live, t: &mut Track, client: &Client, x: &crate::client::Session, now: f64, dt: f32) {
        let defs = &client.defs;
        let w = &x.game.world;
        let viewer = x.viewer;
        let own_cat = |ids: &[EntityId]| -> Option<Sfx> {
            let mut counts: Vec<(Sfx, u32)> = Vec::new();
            for id in ids.iter().take(64) {
                let Some(e) = w.entities.get(*id).filter(|e| e.owner == viewer) else { continue };
                let s = director::ack_sound(defs, e);
                match counts.iter_mut().find(|(k, _)| *k == s) {
                    Some(c) => c.1 += 1,
                    None => counts.push((s, 1)),
                }
            }
            counts.into_iter().max_by_key(|c| c.1).map(|c| c.0)
        };
        // selection: acknowledge when something new was selected (not when units died)
        if x.selection != t.sel {
            let grew = x.selection.iter().any(|id| !t.sel.contains(id));
            if grew {
                if let Some(s) = own_cat(&x.selection) {
                    d.play_2d(s, 1.0, 0.0, now, live);
                }
            }
            t.sel.clone_from(&x.selection);
        }
        // orders: every order drops a ground marker
        if let Some(m) = x.input.markers.last() {
            if m.time > t.marker_time {
                t.marker_time = m.time;
                if let Some(s) = own_cat(&x.selection) {
                    let attack = m.color == crate::ui::style::pal::RED;
                    d.play_2d_rate(s, if attack { 1.0 } else { 0.85 }, if attack { 1.1 } else { 1.04 }, now, live);
                }
            }
        }
        // building placement: a soft tick when the site becomes valid
        let valid = x.input.placement.map(|g| g.valid);
        if let (Some(true), Some(false)) = (valid, t.placement_valid) {
            d.play_2d(Sfx::PlaceValid, 1.0, 0.0, now, live);
        }
        t.placement_valid = valid;
        // a rare resource came under our control
        let rares = rare_count(defs, w, viewer);
        if rares > t.rares {
            d.play_2d(Sfx::RareClaimed, 1.0, 0.0, now, live);
        }
        t.rares = rares;
        // trade income arrives in lumps (caravan trips); steady income does not chime
        let gold = w.players.get(viewer as usize).map_or(0.0, |p| p.stats.gathered.gold);
        let delta = gold - t.gold;
        t.gold = gold;
        if delta > 0.0 {
            let lump = 6.0 + t.gold_rate * dt * 4.0;
            if delta > lump {
                d.play_2d(Sfx::Coins, 0.8, 0.0, now, live);
            } else if dt > 0.0 {
                t.gold_rate += (delta / dt - t.gold_rate) * (1.0 - (-dt / 10.0).exp());
            }
        }
    }

    /// Menus and dialogs opening or closing.
    fn overlay_changes(d: &mut Director, live: &mut Live, t: &mut Track, client: &Client, now: f64) {
        let session = client.session.as_ref();
        let pairs = [
            (session.is_some_and(|x| x.menu_open), &mut t.menu_open),
            (client.settings_open, &mut t.settings_open),
            (client.saves.is_some(), &mut t.saves_open),
            (session.is_some_and(|x| x.hud.any_dialog_open()), &mut t.dialogs),
        ];
        let mut opened = false;
        let mut closed = false;
        for (now_open, was) in pairs {
            if now_open != *was {
                if now_open {
                    opened = true;
                } else {
                    closed = true;
                }
                *was = now_open;
            }
        }
        if opened {
            d.play_2d(Sfx::MenuOpen, 1.0, 0.0, now, live);
        } else if closed {
            d.play_2d(Sfx::MenuClose, 1.0, 0.0, now, live);
        }
    }

    /// Clicks from egui's widget events plus cues requested by custom widgets.
    fn widget_sounds(d: &mut Director, live: &mut Live, t: &mut Track, ui: &egui::PlatformOutput, cues: &[Cue], now: f64) {
        use egui::output::OutputEvent;
        use egui::Role;
        for ev in &ui.events {
            match ev {
                OutputEvent::Clicked(info) if info.enabled => {
                    let s = match info.role {
                        Role::CheckBox | Role::Switch | Role::RadioButton => Sfx::Toggle,
                        Role::DefaultButton => Sfx::Confirm,
                        _ => Sfx::Click,
                    };
                    d.play_2d(s, 1.0, 0.0, now, live);
                }
                OutputEvent::ValueChanged(info) if info.role == Role::Slider && now - t.slider_at > 0.05 => {
                    t.slider_at = now;
                    let pitch = 0.9 + (info.value.unwrap_or(0.5).fract().abs() as f32) * 0.3;
                    d.play_2d_rate(Sfx::SliderTick, 1.0, pitch, now, live);
                }
                _ => {}
            }
        }
        let mut hovered = None;
        for c in cues {
            match c {
                Cue::Click => d.play_2d(Sfx::Click, 1.0, 0.0, now, live),
                Cue::Denied => d.play_2d(Sfx::Denied, 1.0, 0.0, now, live),
                Cue::PlaceBlocked => d.play_2d(Sfx::PlaceBlocked, 1.0, 0.0, now, live),
                Cue::Coins => d.play_2d(Sfx::Coins, 1.0, 0.0, now, live),
                Cue::Hover(id) => {
                    hovered = Some(*id);
                    false
                }
            };
        }
        if hovered.is_some() && hovered != t.hover {
            d.play_2d(Sfx::Hover, 1.0, 0.0, now, live);
        }
        t.hover = hovered;
    }

    /// One tone per frame for new HUD notifications, unless a specific sound covered it.
    fn note_tones(d: &mut Director, live: &mut Live, t: &mut Track, x: &crate::client::Session, now: f64) {
        let mut best: Option<NoteKind> = None;
        let rank = |k: NoteKind| match k {
            NoteKind::Alert => 4,
            NoteKind::Warn => 3,
            NoteKind::Good => 2,
            NoteKind::Info => 1,
            NoteKind::Other => 0,
        };
        let mut latest = t.note_time;
        for n in x.hud.notes.iter().filter(|n| n.time > t.note_time) {
            latest = latest.max(n.time);
            if best.is_none_or(|b| rank(n.kind) > rank(b)) {
                best = Some(n.kind);
            }
        }
        t.note_time = latest;
        if d.stinger {
            return;
        }
        let s = match best {
            Some(NoteKind::Alert) => Sfx::NoteAlert,
            Some(NoteKind::Warn) => Sfx::NoteWarn,
            Some(NoteKind::Good) => Sfx::NoteGood,
            Some(NoteKind::Info) => Sfx::NoteInfo,
            _ => return,
        };
        d.play_2d(s, 1.0, 0.0, now, live);
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Number of rare resources the viewer currently works.
fn rare_count(defs: &Defs, w: &World, viewer: PlayerId) -> u32 {
    let words = defs.rares.len().div_ceil(64).max(1);
    let start = viewer as usize * words;
    w.market.rare_mask.get(start..start + words).map_or(0, |s| s.iter().map(|x| x.count_ones()).sum())
}
