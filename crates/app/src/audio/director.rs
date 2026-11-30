//! Game-thread audio director: decides which sounds play, where and how loud.
//!
//! * `world_frame` turns the frame's `GameEvent`s into positional sounds
//!   (combat by weapon, era and unit class; deaths; construction; economy),
//!   places them relative to the camera (pan from screen x, attenuation from
//!   the look-at point scaled by zoom, a distance low-pass, off-screen fade and
//!   culling), respects fog of war, and applies per-kind voice limits: each
//!   kind has a maximum number of concurrent instances and a minimum start
//!   interval; simultaneous requests are spread over a few milliseconds
//!   (loudest first), the rest feed a "battle din" loop so a 200-unit fight
//!   reads as a roar instead of a wall of identical hits.
//! * It tracks combat intensity (smoothed, with decay) for the music, picks
//!   ambience beds from the terrain in view, and schedules bird calls.
//! * `play_2d` plays non-positional interface/notification sounds.
//!
//! Output goes to a `Sink` (the live command ring, the offline mixer, or a
//! `Vec<Cmd>` in tests).

use super::dsp::Rng;
use super::mixer::{Cmd, Play};
use super::sfx::{Bank, Sfx};
use crate::camera::{sees_all, Camera};
use glam::{Mat4, Vec2, Vec4};
use sovereign_sim::prelude::*;
use sovereign_sim::systems::fog;
use std::collections::HashMap;
use std::sync::Arc;

pub trait Sink {
    fn send(&mut self, c: Cmd);
}

impl Sink for Vec<Cmd> {
    fn send(&mut self, c: Cmd) {
        self.push(c);
    }
}

/// What the director needs to place sounds in a match.
pub struct View<'a> {
    pub defs: &'a Defs,
    pub world: &'a World,
    pub viewer: PlayerId,
    pub camera: &'a Camera,
    /// Window size in pixels.
    pub screen: Vec2,
}

/// Loop slots (see `sfx::LOOPS`).
const SLOT_WIND: usize = 0;
const SLOT_INSECTS: usize = 1;
const SLOT_WAVES: usize = 2;
const SLOT_INDUSTRY: usize = 3;
const SLOT_BED_MELEE: usize = 4;
const SLOT_BED_GUN: usize = 5;

/// Camera-relative placement of world sounds.
pub struct Spatial {
    vp: Mat4,
    target: Vec2,
    dist: f32,
    zoom_gain: f32,
}

impl Spatial {
    pub fn new(cam: &Camera, screen: Vec2) -> Spatial {
        let screen = Vec2::new(screen.x.max(1.0), screen.y.max(1.0));
        Spatial { vp: cam.view_proj_for(screen), target: cam.target, dist: cam.distance, zoom_gain: (32.0 / cam.distance.max(1.0)).clamp(0.35, 1.0).sqrt() }
    }

    /// (gain, pan, low-pass Hz) for a sound at `pos`, or None when it is too far off-screen.
    pub fn place(&self, world: &World, pos: Vec2) -> Option<(f32, f32, f32)> {
        let h = world.map.height_at(pos).max(0.0);
        let c = self.vp * Vec4::new(pos.x, h, pos.y, 1.0);
        if c.w <= 1e-4 {
            return None;
        }
        let (nx, ny) = (c.x / c.w, c.y / c.w);
        let ox = (nx.abs() - 1.0).max(0.0);
        let oy = (ny.abs() - 1.0).max(0.0);
        let off = (ox * ox + oy * oy).sqrt();
        if off > 0.6 {
            return None;
        }
        let edge = 1.0 - off / 0.6;
        let d = pos.distance(self.target);
        let r = self.dist * 0.6 + 6.0;
        let att = 1.0 / (1.0 + (d / r).powi(2));
        let gain = att * edge * edge * self.zoom_gain;
        if gain < 0.008 {
            return None;
        }
        let pan = (nx * 0.75).clamp(-0.9, 0.9);
        let lowpass = (18_000.0 / (1.0 + 2.0 * (d / r).powf(1.5))).max(1800.0);
        Some((gain, pan, lowpass))
    }
}

/// What we remember about an entity that may be gone by the time its death or a hit is reported.
#[derive(Clone, Copy, Debug)]
struct Victim {
    class: Option<UnitClass>,
    domain: Domain,
    era: u8,
    building: bool,
    /// The last shell aimed at it was a stone (pre-gunpowder engine).
    stone: bool,
}

#[derive(Clone, Copy)]
struct KindState {
    last: f64,
    ends: [f64; 8],
}

impl Default for KindState {
    fn default() -> Self {
        KindState { last: -1e9, ends: [-1e9; 8] }
    }
}

struct Cand {
    sfx: Sfx,
    gain: f32,
    pan: f32,
    lowpass: f32,
    rate: f32,
}

/// Which pressure accumulator a combat sound feeds.
#[derive(Clone, Copy, PartialEq)]
enum Din {
    Melee,
    Gun,
}

/// Sound for an entity's attack (release / muzzle / clash). `None` = silent.
pub fn attack_sound(defs: &Defs, world: &World, attacker: &Entity, fx: AttackFx) -> Option<Sfx> {
    use Sfx::*;
    match attacker.kind {
        EntityKind::Unit(ut) => {
            let u = defs.unit(ut);
            let model = u.model.as_str();
            let era = u.era;
            Some(match fx {
                AttackFx::Melee => melee_sound(u),
                AttackFx::Arrow => {
                    if model.contains("crossbow") {
                        CrossbowRelease
                    } else if u.id.contains("sling") {
                        SlingRelease
                    } else {
                        BowRelease
                    }
                }
                AttackFx::Bullet => match u.class {
                    UnitClass::Fighter => AircraftGun,
                    UnitClass::AntiAir => FlakBurst,
                    _ if model == "mg" || model == "armored_car" => MgBurst,
                    _ if model == "musket" || era <= 4 => MusketShot,
                    UnitClass::Helicopter => MgBurst,
                    _ => RifleShot,
                },
                AttackFx::Shell => match u.class {
                    UnitClass::Siege | UnitClass::Artillery => match model {
                        "catapult" | "trebuchet" => CatapultRelease,
                        "artillery" => ArtilleryBoom,
                        _ if era <= 3 => CatapultRelease,
                        _ if era >= 6 => ArtilleryBoom,
                        _ => CannonBoom,
                    },
                    UnitClass::Armor => TankCannon,
                    UnitClass::LightShip | UnitClass::HeavyShip => {
                        if era < 4 {
                            CatapultRelease
                        } else if u.class == UnitClass::HeavyShip && era >= 6 {
                            NavalGun
                        } else {
                            ShipCannon
                        }
                    }
                    _ if era < 4 => CatapultRelease,
                    _ => CannonBoom,
                },
                AttackFx::Rocket => RocketLaunch,
                AttackFx::Torpedo => TorpedoLaunch,
                AttackFx::Bomb => return None,
            })
        }
        EntityKind::Building(_) => {
            let era = world.players.get(attacker.owner as usize).map_or(0, |p| p.era);
            match fx {
                AttackFx::Arrow => Some(BowRelease),
                AttackFx::Bullet if era >= 6 => Some(MgBurst),
                AttackFx::Bullet if era >= 5 => Some(RifleShot),
                AttackFx::Bullet => Some(MusketShot),
                AttackFx::Shell => Some(CannonBoom),
                AttackFx::Rocket => Some(RocketLaunch),
                AttackFx::Melee => None,
                _ => None,
            }
        }
    }
}

fn melee_sound(u: &UnitDef) -> Sfx {
    match u.model.as_str() {
        "ram" | "elephant" => Sfx::RamImpact,
        "club" => Sfx::MeleeWood,
        _ if u.era <= 1 => Sfx::MeleeBronze,
        _ => Sfx::MeleeSteel,
    }
}

/// Is this shell a thrown stone (catapult, trebuchet, galley engine) rather than gunpowder?
fn is_stone(sfx: Option<Sfx>) -> bool {
    sfx == Some(Sfx::CatapultRelease)
}

/// Impact sounds for a projectile hit: up to two layers with relative gains.
pub fn hit_sounds(fx: AttackFx, on_building: bool, on_water: bool, stone: bool) -> [Option<(Sfx, f32)>; 2] {
    use Sfx::*;
    match fx {
        AttackFx::Melee => [None, None],
        AttackFx::Arrow if on_building => [Some((ArrowWood, 1.0)), None],
        AttackFx::Arrow => [Some((ArrowImpact, 1.0)), None],
        AttackFx::Bullet => [Some((BulletImpact, 1.0)), None],
        _ if on_water => [Some((Splash, if fx == AttackFx::Bomb { 1.3 } else { 1.0 })), None],
        AttackFx::Shell if stone && on_building => [Some((SiegeImpact, 1.0)), None],
        AttackFx::Shell if stone => [Some((StoneImpact, 1.0)), None],
        AttackFx::Shell | AttackFx::Rocket if on_building => [Some((SiegeImpact, 0.9)), Some((Explosion, 0.6))],
        AttackFx::Shell | AttackFx::Rocket => [Some((Explosion, if fx == AttackFx::Rocket { 0.8 } else { 1.0 })), None],
        AttackFx::Bomb => [Some((BigExplosion, 1.0)), None],
        AttackFx::Torpedo => [Some((Explosion, 0.8)), Some((Splash, 0.8))],
    }
}

/// Sound for a death; `v` is what we remembered about the victim.
fn death_sound(v: Option<&Victim>, was_building: bool, on_water: bool) -> Sfx {
    if was_building {
        return Sfx::BuildingCollapse;
    }
    let Some(v) = v else { return if on_water { Sfx::ShipSink } else { Sfx::UnitDeath } };
    match (v.domain, v.class) {
        (Domain::Water, _) => Sfx::ShipSink,
        (Domain::Air, _) => Sfx::BigExplosion,
        (_, Some(UnitClass::Armor | UnitClass::AntiAir)) => Sfx::VehicleDeath,
        (_, Some(UnitClass::Siege | UnitClass::Artillery | UnitClass::Scout | UnitClass::Caravan | UnitClass::Supply | UnitClass::LightCavalry)) if v.era >= 6 => Sfx::VehicleDeath,
        _ => Sfx::UnitDeath,
    }
}

/// Non-verbal acknowledgment category of a selected entity.
pub fn ack_sound(defs: &Defs, e: &Entity) -> Sfx {
    use Sfx::*;
    let Some(ut) = e.unit_type() else { return AckBuilding };
    let u = defs.unit(ut);
    let motor = u.era >= 6;
    match u.class {
        UnitClass::Worker | UnitClass::Scholar => AckCivilian,
        UnitClass::Caravan | UnitClass::Scout | UnitClass::Supply if motor => AckVehicle,
        UnitClass::Caravan | UnitClass::Scout => AckCavalry,
        UnitClass::Supply => AckSiege,
        UnitClass::FishingBoat | UnitClass::LightShip | UnitClass::HeavyShip | UnitClass::Submarine => AckShip,
        UnitClass::Spy => AckSpy,
        UnitClass::Leader | UnitClass::LightInfantry | UnitClass::HeavyInfantry | UnitClass::RangedInfantry => AckInfantry,
        UnitClass::LightCavalry if u.model == "armored_car" => AckVehicle,
        UnitClass::LightCavalry | UnitClass::HeavyCavalry | UnitClass::RangedCavalry => AckCavalry,
        UnitClass::Siege | UnitClass::Artillery if motor => AckVehicle,
        UnitClass::Siege | UnitClass::Artillery => AckSiege,
        UnitClass::AntiAir | UnitClass::Armor => AckVehicle,
        UnitClass::Fighter | UnitClass::Bomber | UnitClass::Helicopter => AckAircraft,
    }
}

/// "Unit ready" cue for a trained unit, by category.
pub fn trained_sound(defs: &Defs, e: &Entity) -> Sfx {
    use Sfx::*;
    match ack_sound(defs, e) {
        AckCivilian | AckSpy | AckBuilding => TrainCivilian,
        AckInfantry => TrainInfantry,
        AckCavalry => TrainCavalry,
        AckSiege => TrainSiege,
        AckShip => TrainShip,
        AckAircraft => TrainAircraft,
        _ => TrainVehicle,
    }
}

/// Ambience targets from the terrain in view.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct AmbMix {
    pub wind: f32,
    pub insects: f32,
    pub waves: f32,
    pub industry: f32,
    pub birds: f32,
    pub shore: f32,
}

pub struct Director {
    rng: Rng,
    bank: Option<Arc<Bank>>,
    kinds: Vec<KindState>,
    last_var: Vec<u16>,
    cands: Vec<Cand>,
    /// Variant the next `emit` must use (alarms chosen by era).
    forced_var: Option<usize>,
    victims: HashMap<EntityId, Victim>,
    flyby: HashMap<EntityId, f64>,
    alerts: Vec<(Vec2, f64)>,
    // combat pressure (weighted events per second, smoothed) and music intensity
    melee_rate: f32,
    gun_rate: f32,
    frame_melee: f32,
    frame_gun: f32,
    bed: [f32; 2],
    intensity: f32,
    own_combat_until: f64,
    // ambience
    amb_timer: f32,
    amb_target: AmbMix,
    amb: AmbMix,
    next_bird: f64,
    next_shore: f64,
    next_whistle: f64,
    loop_sent: [f32; 6],
    // construction
    build_timer: f32,
    build_progress: HashMap<EntityId, f32>,
    /// A specific stinger played this frame (suppresses the generic notification tone).
    pub stinger: bool,
    /// Duck the music until this time (fanfares and stingers)…
    pub music_duck_until: f64,
    /// …to this gain (brass fanfares in their own key duck deeper).
    pub music_duck: f32,
    /// Dip the effects bus until this time so an alert cuts through a battle.
    pub fx_duck_until: f64,
    /// Sounds requested / admitted / limited (diagnostics).
    pub requested: u64,
    pub admitted: u64,
    pub limited: u64,
    /// The same per effect kind: (requested, held back by its voice budget).
    pub per_kind: Vec<(u32, u32)>,
}

impl Director {
    pub fn new(seed: u64) -> Director {
        Director {
            rng: Rng::new(seed),
            bank: None,
            kinds: vec![KindState::default(); Sfx::ALL.len()],
            last_var: vec![u16::MAX; Sfx::ALL.len()],
            cands: Vec::with_capacity(256),
            forced_var: None,
            victims: HashMap::new(),
            flyby: HashMap::new(),
            alerts: Vec::new(),
            melee_rate: 0.0,
            gun_rate: 0.0,
            frame_melee: 0.0,
            frame_gun: 0.0,
            bed: [0.0; 2],
            intensity: 0.0,
            own_combat_until: -100.0,
            amb_timer: 0.0,
            amb_target: AmbMix::default(),
            amb: AmbMix::default(),
            next_bird: 2.0,
            next_shore: 6.0,
            next_whistle: 40.0,
            loop_sent: [-1.0; 6],
            build_timer: 0.0,
            build_progress: HashMap::new(),
            stinger: false,
            music_duck_until: -1.0,
            music_duck: 1.0,
            fx_duck_until: -1.0,
            requested: 0,
            admitted: 0,
            limited: 0,
            per_kind: vec![(0, 0); Sfx::ALL.len()],
        }
    }

    pub fn set_bank(&mut self, bank: Arc<Bank>) {
        self.bank = Some(bank);
    }

    /// Combat intensity 0..1 for the music (smoothed, decays after fighting stops).
    pub fn intensity(&self) -> f32 {
        self.intensity
    }

    fn pick_var(&mut self, s: Sfx) -> usize {
        let n = self.bank.as_ref().map_or(0, |b| b.variants(s));
        if let Some(v) = self.forced_var.take() {
            return v.min(n.saturating_sub(1));
        }
        if n <= 1 {
            return 0;
        }
        let last = self.last_var[s.index()] as usize;
        let mut v = self.rng.int(n as u32) as usize;
        if v == last {
            v = (v + 1 + self.rng.int(n as u32 - 1) as usize) % n;
        }
        self.last_var[s.index()] = v as u16;
        v
    }

    /// Voice limiting per kind. Returns the start delay (s) or None when refused.
    fn admit(&mut self, s: Sfx, var: usize, rate: f32, now: f64) -> Option<f64> {
        let inf = s.info();
        let bank = self.bank.as_ref()?;
        let dur = bank.duration(s, var) as f64 / rate.max(0.25) as f64;
        let interval = inf.interval as f64 * (0.75 + 0.5 * self.rng.f() as f64);
        let k = &mut self.kinds[s.index()];
        let start = now.max(k.last + interval);
        if start - now > 0.09 {
            return None;
        }
        let max = (inf.max as usize).clamp(1, 8);
        let mut free = None;
        let mut active = 0;
        for (i, e) in k.ends.iter().enumerate() {
            if *e > start {
                active += 1;
            } else if free.is_none() {
                free = Some(i);
            }
        }
        if active >= max {
            return None;
        }
        if let Some(i) = free {
            k.ends[i] = start + dur.min(30.0);
        }
        k.last = start;
        Some(start - now)
    }

    fn emit(&mut self, s: Sfx, gain: f32, pan: f32, lowpass: f32, rate: f32, now: f64, sink: &mut dyn Sink) -> bool {
        self.requested += 1;
        if self.bank.is_none() {
            return false;
        }
        self.per_kind[s.index()].0 += 1;
        let inf = s.info();
        let var = self.pick_var(s);
        let jit = inf.jitter;
        let rate = rate * (1.0 + self.rng.s() * jit);
        let Some(delay) = self.admit(s, var, rate, now) else {
            self.limited += 1;
            self.per_kind[s.index()].1 += 1;
            return false;
        };
        let gain = gain * super::dsp::db(inf.level_db) * (1.0 + self.rng.s() * jit * 0.5);
        let rate_hz = self.bank.as_ref().map_or(48000, |b| b.rate) as f64;
        sink.send(Cmd::Play(Play { sfx: s, var: var as u16, bus: inf.bus, gain, pan, rate, priority: inf.priority, lowpass, delay: (delay * rate_hz) as u32 }));
        self.admitted += 1;
        true
    }

    /// A non-positional sound (interface, notifications, stingers).
    pub fn play_2d(&mut self, s: Sfx, gain: f32, pan: f32, now: f64, sink: &mut dyn Sink) -> bool {
        self.emit(s, gain, pan, 20_000.0, 1.0, now, sink)
    }

    /// A non-positional sound with a pitch multiplier.
    pub fn play_2d_rate(&mut self, s: Sfx, gain: f32, rate: f32, now: f64, sink: &mut dyn Sink) -> bool {
        self.emit(s, gain, 0.0, 20_000.0, rate, now, sink)
    }

    fn stinger(&mut self, s: Sfx, now: f64, duck: f64, sink: &mut dyn Sink) {
        if self.play_2d(s, 1.0, 0.0, now, sink) && duck > 0.0 {
            // a held brass chord over a score in another key clashes: duck those deeper
            let fanfare = matches!(s, Sfx::WonderComplete | Sfx::GovernmentChosen) || (Sfx::EraFanfare0..=Sfx::EraFanfare7).contains(&s);
            self.duck_music(if fanfare { 0.2 } else { 0.45 }, now, duck);
        }
        self.stinger = true;
    }

    /// Lower the music bus to `gain` for `secs` (overlapping ducks keep the deepest).
    pub fn duck_music(&mut self, gain: f32, now: f64, secs: f64) {
        if now >= self.music_duck_until {
            self.music_duck = gain;
        } else {
            self.music_duck = self.music_duck.min(gain);
        }
        self.music_duck_until = self.music_duck_until.max(now + secs);
    }

    /// The music bus gain factor right now (1 when no duck is active).
    pub fn music_duck_gain(&self, now: f64) -> f32 {
        if now < self.music_duck_until {
            self.music_duck
        } else {
            1.0
        }
    }

    fn remember(&mut self, defs: &Defs, e: &Entity) {
        if self.victims.len() > 8192 {
            self.victims.clear();
        }
        let (class, domain, era) = match e.unit_type() {
            Some(ut) => {
                let u = defs.unit(ut);
                (Some(u.class), u.domain, u.era)
            }
            None => (None, Domain::Land, 0),
        };
        let stone = self.victims.get(&e.id).is_some_and(|v| v.stone);
        self.victims.insert(e.id, Victim { class, domain, era, building: e.is_building(), stone });
    }

    /// Same rule as the renderer: reveal-map matches and spectator slots see everything.
    fn visible(v: &View, e: &Entity) -> bool {
        sees_all(v.world, v.viewer) || fog::is_entity_visible(v.defs, v.world, v.viewer, e)
    }

    fn pos_visible(v: &View, pos: Vec2) -> bool {
        sees_all(v.world, v.viewer) || v.world.fog.visible_pos(v.viewer, pos)
    }

    fn cand(&mut self, sp: &Spatial, w: &World, s: Sfx, pos: Vec2, gain: f32, din: Din, weight: f32) {
        let Some((g, pan, lp)) = sp.place(w, pos) else { return };
        let g = g * gain;
        match din {
            Din::Melee => self.frame_melee += weight * g.min(1.0),
            Din::Gun => self.frame_gun += weight * g.min(1.0),
        }
        self.cands.push(Cand { sfx: s, gain: g, pan, lowpass: lp, rate: 1.0 });
    }

    /// Per-frame world update in a match: events, construction, battle din, ambience.
    pub fn world_frame(&mut self, v: &View, events: &[GameEvent], dt: f32, now: f64, sink: &mut dyn Sink) {
        let sp = Spatial::new(v.camera, v.screen);
        self.cands.clear();
        self.frame_melee = 0.0;
        self.frame_gun = 0.0;
        for ev in events {
            self.event(v, &sp, ev, now, sink);
        }
        // loudest first, so the limiter keeps what the player is most likely looking at
        let mut cands = std::mem::take(&mut self.cands);
        cands.sort_by(|a, b| b.gain.total_cmp(&a.gain));
        for c in cands.drain(..) {
            self.emit(c.sfx, c.gain, c.pan, c.lowpass, c.rate, now, sink);
        }
        self.cands = cands;
        self.update_din(dt, now, sp.zoom_gain, sink);
        self.construction(v, &sp, dt, now, sink);
        self.update_ambience(v, dt, now, sink);
    }

    fn event(&mut self, v: &View, sp: &Spatial, ev: &GameEvent, now: f64, sink: &mut dyn Sink) {
        let w = v.world;
        let defs = v.defs;
        let viewer = v.viewer;
        let friendly = |p: PlayerId| (p as usize) < w.players.len() && (viewer as usize) < w.players.len() && w.is_friendly(viewer, p);
        match ev {
            GameEvent::Attack { attacker, target, from, to, fx } => {
                let att = w.entities.get(*attacker);
                let tgt = w.entities.get(*target);
                if let Some(t) = tgt {
                    self.remember(defs, t);
                }
                let Some(a) = att else { return };
                let snd = attack_sound(defs, w, a, *fx);
                if *fx == AttackFx::Shell {
                    let stone = is_stone(snd);
                    if let Some(vi) = self.victims.get_mut(target) {
                        vi.stone = stone;
                    }
                }
                let a_vis = Self::visible(v, a);
                let t_vis = tgt.is_some_and(|t| Self::visible(v, t)) || Self::pos_visible(v, *to);
                // aircraft passes: a flyby now and then
                if let EntityKind::Unit(ut) = a.kind {
                    let u = defs.unit(ut);
                    if u.domain == Domain::Air && matches!(u.class, UnitClass::Fighter | UnitClass::Bomber) && a_vis {
                        let last = self.flyby.get(attacker).copied().unwrap_or(-100.0);
                        if now - last > 6.0 {
                            if self.flyby.len() > 512 {
                                self.flyby.clear();
                            }
                            self.flyby.insert(*attacker, now);
                            let s = if u.era >= 7 { Sfx::JetFlyby } else { Sfx::PropFlyby };
                            self.cand(sp, w, s, *from, 1.0, Din::Gun, 1.0);
                        }
                    }
                }
                let Some(s) = snd else { return };
                let era = match a.kind {
                    EntityKind::Unit(ut) => defs.unit(ut).era,
                    EntityKind::Building(_) => w.players.get(a.owner as usize).map_or(0, |p| p.era),
                };
                let din = if era >= 4 { Din::Gun } else { Din::Melee };
                if *fx == AttackFx::Melee {
                    // the clash is heard where it happens
                    if a_vis || t_vis {
                        self.cand(sp, w, s, *to, 1.0, din, 1.0);
                    }
                } else if a_vis {
                    let weight = match s {
                        Sfx::CannonBoom | Sfx::ArtilleryBoom | Sfx::NavalGun | Sfx::ShipCannon | Sfx::TankCannon => 2.0,
                        Sfx::BowRelease | Sfx::SlingRelease | Sfx::CrossbowRelease => 0.5,
                        _ => 1.0,
                    };
                    self.cand(sp, w, s, *from, 1.0, din, weight);
                }
            }
            GameEvent::Hit { target, pos, fx, damage } => {
                let tgt = w.entities.get(*target);
                let visible = tgt.is_some_and(|t| Self::visible(v, t)) || Self::pos_visible(v, *pos);
                if !visible {
                    return;
                }
                let vic = self.victims.get(target).copied();
                let on_building = tgt.map(|t| t.is_building()).or(vic.map(|v| v.building)).unwrap_or(false);
                let tile = Map::tile_of(*pos);
                let on_water = w.map.in_bounds(tile.x, tile.y) && w.map.tile(tile.x, tile.y).terrain.is_water() && !on_building;
                let stone = vic.is_some_and(|v| v.stone);
                let din = if matches!(fx, AttackFx::Arrow) || stone { Din::Melee } else { Din::Gun };
                let big = (damage / 40.0).clamp(0.6, 1.3);
                for (s, g) in hit_sounds(*fx, on_building, on_water, stone).into_iter().flatten() {
                    let weight = if matches!(s, Sfx::Explosion | Sfx::BigExplosion | Sfx::SiegeImpact) { 2.0 } else { 0.3 };
                    self.cand(sp, w, s, *pos, g * big, din, weight);
                }
            }
            GameEvent::Died { id, owner, pos, was_building, .. } => {
                if !(friendly(*owner) || Self::pos_visible(v, *pos)) {
                    self.victims.remove(id);
                    return;
                }
                let tile = Map::tile_of(*pos);
                let on_water = w.map.in_bounds(tile.x, tile.y) && w.map.tile(tile.x, tile.y).terrain.is_water();
                let vic = self.victims.remove(id);
                let s = death_sound(vic.as_ref(), *was_building, on_water);
                let din = if vic.is_some_and(|v| v.era >= 4) { Din::Gun } else { Din::Melee };
                self.cand(sp, w, s, *pos, 1.0, din, 1.0);
            }
            GameEvent::UnitTrained { player, id } if *player == viewer => {
                if let Some(e) = w.entities.get(*id) {
                    let s = trained_sound(defs, e);
                    let pan = sp.place(w, e.pos).map_or(0.0, |p| p.1 * 0.5);
                    self.play_2d(s, 1.0, pan, now, sink);
                }
            }
            GameEvent::BuildingPlaced { player, id } if *player == viewer => {
                if let Some(e) = w.entities.get(*id) {
                    // own action, usually right under the cursor: always clearly audible
                    let (g, pan, lp) = sp.place(w, e.pos).unwrap_or((0.5, 0.0, 18_000.0));
                    self.emit(Sfx::BuildPlace, g.max(0.55), pan, lp.max(8000.0), 1.0, now, sink);
                }
            }
            GameEvent::BuildingComplete { player, id } => {
                let wonder = w.entities.get(*id).and_then(|e| e.building_type()).is_some_and(|bt| defs.building(bt).category == BuildingCategory::Wonder);
                if *player == viewer {
                    if wonder {
                        self.stinger(Sfx::WonderComplete, now, 6.0, sink);
                    } else {
                        let pan = w.entities.get(*id).and_then(|e| sp.place(w, e.pos)).map_or(0.0, |p| p.1 * 0.5);
                        self.play_2d(Sfx::BuildComplete, 1.0, pan, now, sink);
                        self.stinger = true;
                    }
                } else if wonder {
                    self.stinger(Sfx::DistantGong, now, 0.0, sink);
                }
            }
            GameEvent::ResearchComplete { player, .. } if *player == viewer => self.stinger(Sfx::ResearchComplete, now, 2.0, sink),
            GameEvent::EraAdvanced { player, era } if *player == viewer => self.stinger(Sfx::era_fanfare(*era), now, 5.5, sink),
            GameEvent::GovernmentAdopted { player, .. } if *player == viewer => self.stinger(Sfx::GovernmentChosen, now, 4.0, sink),
            GameEvent::CityFounded { player, .. } if *player == viewer => self.stinger(Sfx::CityFounded, now, 2.5, sink),
            GameEvent::CityCaptured { from, to, .. } => {
                if *to == viewer {
                    self.stinger(Sfx::CityCaptured, now, 2.5, sink);
                } else if *from == viewer {
                    self.stinger(Sfx::CityLost, now, 3.0, sink);
                    self.fx_duck_until = now + 1.5;
                }
            }
            GameEvent::UnderAttack { player, pos } if *player == viewer => {
                self.own_combat_until = now + 15.0;
                self.alerts.retain(|(_, t)| now - t < 10.0);
                if self.alerts.iter().any(|(p, _)| p.distance(*pos) < 24.0) {
                    // same fight: keep quiet but hold the HUD note's tone back too
                    self.stinger = true;
                    return;
                }
                self.alerts.push((*pos, now));
                let near_city = w.owned(viewer).any(|e| e.building_type().is_some_and(|bt| defs.building(bt).category == BuildingCategory::City) && e.pos.distance(*pos) < 12.0);
                let s = if near_city { Sfx::CitySiege } else { Sfx::UnderAttack };
                let era = w.players.get(viewer as usize).map_or(0, |p| p.era);
                // variant 1: drums and a horn (until the Steam era); variant 0: snare and bugle
                if s == Sfx::UnderAttack {
                    self.forced_var = Some(if era >= 5 { 0 } else { 1 });
                }
                self.stinger(s, now, 0.0, sink);
                self.forced_var = None;
                self.fx_duck_until = now + 1.5;
            }
            GameEvent::PlayerEliminated { player } if *player != viewer => self.stinger(Sfx::DistantGong, now, 0.0, sink),
            GameEvent::CommandRejected { player, .. } if *player == viewer => {
                self.play_2d(Sfx::Denied, 1.0, 0.0, now, sink);
                self.stinger = true;
            }
            _ => {}
        }
    }

    /// Battle din loops and music intensity from this frame's combat pressure.
    fn update_din(&mut self, dt: f32, now: f64, zoom_gain: f32, sink: &mut dyn Sink) {
        let dt = dt.max(1e-3);
        let k = 1.0 - (-dt / 0.6).exp();
        self.melee_rate += (self.frame_melee / dt - self.melee_rate) * k;
        self.gun_rate += (self.frame_gun / dt - self.gun_rate) * k;
        let sm = |x: f32| {
            let t = x.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let targets = [sm((self.melee_rate - 3.0) / 25.0) * 0.9 * zoom_gain, sm((self.gun_rate - 3.0) / 25.0) * 0.9 * zoom_gain];
        for (i, t) in targets.iter().enumerate() {
            let tau = if *t > self.bed[i] { 0.8 } else { 3.0 };
            self.bed[i] += (t - self.bed[i]) * (1.0 - (-dt / tau).exp());
        }
        self.send_loop(SLOT_BED_MELEE, self.bed[0], sink);
        self.send_loop(SLOT_BED_GUN, self.bed[1], sink);
        let rate = self.melee_rate + self.gun_rate;
        let mut target = 1.0 - (-rate / 14.0).exp();
        if now < self.own_combat_until {
            target = target.max(0.4);
        }
        let tau = if target > self.intensity { 1.5 } else { 9.0 };
        self.intensity += (target - self.intensity) * (1.0 - (-dt / tau).exp());
    }

    fn send_loop(&mut self, slot: usize, g: f32, sink: &mut dyn Sink) {
        let g = if g < 0.003 { 0.0 } else { g };
        if (g - self.loop_sent[slot]).abs() > 0.004 || (g == 0.0 && self.loop_sent[slot] != 0.0) {
            self.loop_sent[slot] = g;
            sink.send(Cmd::Loop(slot as u8, g));
        }
    }

    /// Silence every loop (leaving a match).
    pub fn stop_loops(&mut self, sink: &mut dyn Sink) {
        for slot in 0..self.loop_sent.len() {
            self.send_loop(slot, 0.0, sink);
        }
        self.amb = AmbMix::default();
        self.bed = [0.0; 2];
        self.intensity = 0.0;
        self.melee_rate = 0.0;
        self.gun_rate = 0.0;
        self.build_progress.clear();
        self.victims.clear();
    }

    /// Sparse hammering at construction sites on screen.
    fn construction(&mut self, v: &View, sp: &Spatial, dt: f32, now: f64, sink: &mut dyn Sink) {
        self.build_timer -= dt;
        if self.build_timer > 0.0 {
            return;
        }
        self.build_timer = 0.3;
        let w = v.world;
        let mut active: Vec<(Vec2, u8)> = Vec::new();
        let mut next = HashMap::with_capacity(self.build_progress.len());
        for e in w.entities.iter() {
            let Some(b) = e.building.as_ref() else { continue };
            if b.constructed || e.dead {
                continue;
            }
            let shown = (e.owner as usize) < w.players.len() && ((v.viewer as usize) < w.players.len() && w.is_friendly(v.viewer, e.owner) || Self::pos_visible(v, e.pos));
            if !shown {
                continue;
            }
            let prev = self.build_progress.get(&e.id).copied();
            next.insert(e.id, b.build_progress);
            if prev.is_some_and(|p| b.build_progress > p + 1e-5) {
                active.push((e.pos, w.players[e.owner as usize].era));
            }
        }
        self.build_progress = next;
        if active.is_empty() {
            return;
        }
        let hits = active.len().min(2);
        for _ in 0..hits {
            if !self.rng.chance(0.65) {
                continue;
            }
            let (pos, era) = active[self.rng.int(active.len() as u32) as usize];
            let r = self.rng.f();
            let s = if era >= 5 {
                if r < 0.55 {
                    Sfx::Rivet
                } else {
                    Sfx::Hammer
                }
            } else if r < 0.12 {
                Sfx::Saw
            } else {
                Sfx::Hammer
            };
            if let Some((g, pan, lp)) = sp.place(w, pos) {
                self.emit(s, g, pan, lp, 1.0, now, sink);
            }
        }
    }

    /// Sample the terrain under the view and steer the ambience beds.
    pub fn analyze(v: &View) -> AmbMix {
        let cam = v.camera;
        let fp = cam.ground_footprint(v.screen, cam.distance * 2.5);
        let map = &v.world.map;
        let (mut water, mut forest, mut green, mut barren, mut rock, mut coast, mut n) = (0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        const G: usize = 9;
        let is_water = |x: i32, y: i32| map.in_bounds(x, y) && map.tile(x, y).terrain.is_water();
        for j in 0..G {
            for i in 0..G {
                let (u, s) = (i as f32 / (G - 1) as f32, j as f32 / (G - 1) as f32);
                let top = fp[0].lerp(fp[1], u);
                let bottom = fp[3].lerp(fp[2], u);
                let p = top.lerp(bottom, s);
                let t = Map::tile_of(p);
                if !map.in_bounds(t.x, t.y) {
                    continue;
                }
                n += 1.0;
                let tile = map.tile(t.x, t.y);
                let wet = tile.terrain.is_water();
                let mixed = [(3, 0), (-3, 0), (0, 3), (0, -3)].iter().any(|(dx, dy)| map.in_bounds(t.x + dx, t.y + dy) && is_water(t.x + dx, t.y + dy) != wet);
                if mixed {
                    coast += 1.0;
                }
                if wet {
                    water += 1.0;
                    continue;
                }
                if tile.forest > 0 {
                    forest += 1.0;
                    continue;
                }
                match tile.terrain {
                    Terrain::Grass | Terrain::Plains | Terrain::Marsh | Terrain::Hills => green += 1.0,
                    Terrain::Mountain => rock += 1.0,
                    _ => barren += 1.0,
                }
            }
        }
        if n <= 0.0 {
            return AmbMix { wind: 0.3, ..Default::default() };
        }
        let (water, forest, green, barren, rock, coast) = (water / n, forest / n, green / n, barren / n, rock / n, coast / n);
        let era = v.world.players.get(v.viewer as usize).map_or(0, |p| p.era) as f32;
        let late = ((era - 4.0) / 3.0).clamp(0.0, 1.0);
        let zoom_out = ((cam.distance - 20.0) / 110.0).clamp(0.0, 1.0);
        let near = 1.0 - 0.55 * zoom_out;
        let land = 1.0 - water;
        AmbMix {
            wind: (0.22 + 0.5 * (barren + rock) + 0.35 * zoom_out + 0.1 * water).min(1.0),
            insects: ((green * 0.8 + forest * 0.6) * (1.0 - 0.5 * late) * near).min(1.0),
            waves: (coast * 1.8 + water * 0.35).min(1.0) * (0.6 + 0.4 * near),
            industry: late * land * (0.5 + 0.5 * near),
            birds: ((forest + green * 0.6) * (1.0 - 0.7 * late) * near).min(1.0),
            shore: (coast * 1.5).min(1.0) * (1.0 - 0.5 * late) * near,
        }
    }

    fn update_ambience(&mut self, v: &View, dt: f32, now: f64, sink: &mut dyn Sink) {
        self.amb_timer -= dt;
        if self.amb_timer <= 0.0 {
            self.amb_timer = 0.5;
            self.amb_target = Self::analyze(v);
        }
        let k = 1.0 - (-dt.max(0.0) / 2.5).exp();
        let t = self.amb_target;
        let a = &mut self.amb;
        for (cur, tgt) in [(&mut a.wind, t.wind), (&mut a.insects, t.insects), (&mut a.waves, t.waves), (&mut a.industry, t.industry), (&mut a.birds, t.birds), (&mut a.shore, t.shore)] {
            *cur += (tgt - *cur) * k;
        }
        let a = self.amb;
        self.send_loop(SLOT_WIND, a.wind, sink);
        self.send_loop(SLOT_INSECTS, a.insects, sink);
        self.send_loop(SLOT_WAVES, a.waves, sink);
        self.send_loop(SLOT_INDUSTRY, a.industry, sink);
        // occasional calls
        if now >= self.next_bird {
            if a.birds > 0.05 {
                let pan = self.rng.range(-0.9, 0.9);
                let g = a.birds * self.rng.range(0.35, 1.0);
                let lp = self.rng.range(5000.0, 18000.0);
                self.emit(Sfx::Bird, g, pan, lp, 1.0, now, sink);
            }
            self.next_bird = now + (self.rng.exp(3.0) / a.birds.max(0.15)).clamp(0.8, 25.0) as f64;
        }
        if now >= self.next_shore {
            if a.shore > 0.1 {
                let pan = self.rng.range(-0.8, 0.8);
                self.emit(Sfx::ShoreBird, a.shore * self.rng.range(0.4, 1.0), pan, 12_000.0, 1.0, now, sink);
            }
            self.next_shore = now + (self.rng.exp(9.0) / a.shore.max(0.2)).clamp(3.0, 60.0) as f64;
        }
        if now >= self.next_whistle {
            let era = v.world.players.get(v.viewer as usize).map_or(0, |p| p.era);
            if a.industry > 0.25 && (5..=6).contains(&era) {
                let pan = self.rng.range(-0.7, 0.7);
                self.emit(Sfx::FactoryWhistle, a.industry, pan, 6000.0, 1.0, now, sink);
            }
            self.next_whistle = now + self.rng.range(45.0, 110.0) as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::sfx::{Bank, Sound};

    fn defs() -> Arc<Defs> {
        Arc::new(sovereign_sim::data::load_embedded())
    }

    fn unit_id(defs: &Defs, id: &str) -> UnitTypeId {
        defs.unit_id(id).unwrap_or_else(|| panic!("unit {id}"))
    }

    fn sound_of(defs: &Defs, world: &mut World, id: &str, fx: AttackFx) -> Option<Sfx> {
        let ut = unit_id(defs, id);
        let e = world.spawn_unit(defs, 0, ut, Vec2::new(20.0, 20.0));
        let ent = world.entities.get(e).unwrap().clone();
        attack_sound(defs, world, &ent, fx)
    }

    #[test]
    fn attacks_map_by_weapon_era_and_class() {
        let defs = defs();
        let mut w = World::new_flat(&defs, 64, 64, 2);
        use Sfx::*;
        let cases = [
            ("raider", AttackFx::Melee, MeleeWood),
            ("spearman", AttackFx::Melee, MeleeBronze),
            ("knight", AttackFx::Melee, MeleeSteel),
            ("battering_ram", AttackFx::Melee, RamImpact),
            ("archer", AttackFx::Arrow, BowRelease),
            ("crossbowman", AttackFx::Arrow, CrossbowRelease),
            ("slinger", AttackFx::Arrow, SlingRelease),
            ("musketeer", AttackFx::Bullet, MusketShot),
            ("rifleman", AttackFx::Bullet, RifleShot),
            ("machine_gunner", AttackFx::Bullet, MgBurst),
            ("flak_gun", AttackFx::Bullet, FlakBurst),
            ("fighter", AttackFx::Bullet, AircraftGun),
            ("catapult", AttackFx::Shell, CatapultRelease),
            ("trebuchet", AttackFx::Shell, CatapultRelease),
            ("bombard", AttackFx::Shell, CannonBoom),
            ("howitzer", AttackFx::Shell, ArtilleryBoom),
            ("battle_tank", AttackFx::Shell, TankCannon),
            ("war_galley", AttackFx::Shell, CatapultRelease),
            ("frigate", AttackFx::Shell, ShipCannon),
            ("battleship", AttackFx::Shell, NavalGun),
            ("rocket_artillery", AttackFx::Rocket, RocketLaunch),
            ("submarine", AttackFx::Torpedo, TorpedoLaunch),
        ];
        for (id, fx, want) in cases {
            assert_eq!(sound_of(&defs, &mut w, id, fx), Some(want), "{id} {fx:?}");
        }
        // the fx the simulation actually assigns agrees with our weapon picks
        for (id, want) in [("musketeer", MusketShot), ("archer", BowRelease), ("howitzer", ArtilleryBoom), ("battle_tank", TankCannon)] {
            let ut = unit_id(&defs, id);
            let e = w.spawn_unit(&defs, 0, ut, Vec2::new(30.0, 30.0));
            let ent = w.entities.get(e).unwrap().clone();
            let fx = sovereign_sim::systems::combat::attack_fx(&defs, &w, &ent);
            assert_eq!(attack_sound(&defs, &w, &ent, fx), Some(want), "{id} with sim fx {fx:?}");
        }
        // bombers make no release sound (their flyby and the bomb blast carry it)
        assert_eq!(sound_of(&defs, &mut w, "heavy_bomber", AttackFx::Bomb), None);
    }

    #[test]
    fn hits_and_deaths_map_by_target() {
        use Sfx::*;
        assert_eq!(hit_sounds(AttackFx::Arrow, true, false, false)[0].map(|x| x.0), Some(ArrowWood));
        assert_eq!(hit_sounds(AttackFx::Arrow, false, false, false)[0].map(|x| x.0), Some(ArrowImpact));
        assert_eq!(hit_sounds(AttackFx::Shell, true, false, true)[0].map(|x| x.0), Some(SiegeImpact));
        assert_eq!(hit_sounds(AttackFx::Shell, false, false, true)[0].map(|x| x.0), Some(StoneImpact));
        assert_eq!(hit_sounds(AttackFx::Shell, false, true, false)[0].map(|x| x.0), Some(Splash));
        assert_eq!(hit_sounds(AttackFx::Bomb, false, false, false)[0].map(|x| x.0), Some(BigExplosion));
        let gun_on_wall = hit_sounds(AttackFx::Shell, true, false, false);
        assert_eq!(gun_on_wall[0].map(|x| x.0), Some(SiegeImpact));
        assert_eq!(gun_on_wall[1].map(|x| x.0), Some(Explosion));
        assert!(hit_sounds(AttackFx::Melee, false, false, false).iter().all(|x| x.is_none()));
        let ship = Victim { class: Some(UnitClass::HeavyShip), domain: Domain::Water, era: 4, building: false, stone: false };
        assert_eq!(death_sound(Some(&ship), false, true), ShipSink);
        let tank = Victim { class: Some(UnitClass::Armor), domain: Domain::Land, era: 6, building: false, stone: false };
        assert_eq!(death_sound(Some(&tank), false, false), VehicleDeath);
        assert_eq!(death_sound(None, false, false), UnitDeath);
        assert_eq!(death_sound(None, true, false), BuildingCollapse);
    }

    #[test]
    fn acknowledgments_by_class() {
        let defs = defs();
        let mut w = World::new_flat(&defs, 64, 64, 2);
        for (id, want) in [
            ("worker", Sfx::AckCivilian),
            ("pikeman", Sfx::AckInfantry),
            ("knight", Sfx::AckCavalry),
            ("catapult", Sfx::AckSiege),
            ("frigate", Sfx::AckShip),
            ("fighter", Sfx::AckAircraft),
            ("battle_tank", Sfx::AckVehicle),
            ("spy", Sfx::AckSpy),
        ] {
            let e = w.spawn_unit(&defs, 0, unit_id(&defs, id), Vec2::new(10.0, 10.0));
            assert_eq!(ack_sound(&defs, w.entities.get(e).unwrap()), want, "{id}");
        }
    }

    fn flat_bank() -> Arc<Bank> {
        let sets = Sfx::ALL.iter().map(|s| (0..s.info().variants).map(|_| Sound { data: vec![0.1; 4800], channels: 1 }).collect()).collect();
        Arc::new(Bank { rate: 48000, sets })
    }

    fn plays(cmds: &[Cmd]) -> Vec<Play> {
        cmds.iter()
            .filter_map(|c| match c {
                Cmd::Play(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn spatial_pan_attenuation_fog_and_limits() {
        let defs = defs();
        let mut w = World::new_flat(&defs, 128, 128, 2);
        w.fog = sovereign_sim::systems::fog::Fog::new(128, 128, 2, true);
        let mut cam = Camera::default();
        cam.target = Vec2::new(64.0, 64.0);
        cam.distance = 40.0;
        let screen = Vec2::new(1600.0, 900.0);
        let sp = Spatial::new(&cam, screen);
        // right of the camera target on screen pans right; far away is quieter; far off-screen is culled
        let (_fwd, ax) = cam.ground_axes();
        let right = cam.target + ax * 10.0;
        let left = cam.target - ax * 10.0;
        let (g0, p0, _) = sp.place(&w, cam.target).unwrap();
        let (_, pr, _) = sp.place(&w, right).unwrap();
        let (_, pl, _) = sp.place(&w, left).unwrap();
        assert!(p0.abs() < 0.1, "center pan {p0}");
        assert!(pr > 0.2 && pl < -0.2, "pans {pl} {pr}");
        let (gfar, _, lpfar) = sp.place(&w, cam.target + ax * 22.0).unwrap();
        assert!(gfar < g0 && lpfar < 18_000.0);
        assert!(sp.place(&w, cam.target + ax * 400.0).is_none());

        // a volley of 40 arrows becomes a handful of staggered sounds
        let mut d = Director::new(1);
        d.set_bank(flat_bank());
        let archer = w.spawn_unit(&defs, 1, unit_id(&defs, "archer"), cam.target);
        let victim = w.spawn_unit(&defs, 0, unit_id(&defs, "spearman"), cam.target + Vec2::new(3.0, 0.0));
        let volley: Vec<GameEvent> = (0..40).map(|_| GameEvent::Attack { attacker: archer, target: victim, from: cam.target, to: cam.target + Vec2::new(3.0, 0.0), fx: AttackFx::Arrow }).collect();
        let view = View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen };
        let mut out = Vec::new();
        d.world_frame(&view, &volley, 1.0 / 60.0, 10.0, &mut out);
        let p = plays(&out);
        let max = Sfx::BowRelease.info().max as usize;
        assert!(!p.is_empty() && p.len() <= max, "{} plays", p.len());
        assert!(p.iter().all(|x| x.sfx == Sfx::BowRelease));
        let mut delays: Vec<u32> = p.iter().map(|x| x.delay).collect();
        delays.dedup();
        assert!(delays.len() == p.len(), "staggered starts {delays:?}");

        // fog of war: an unseen enemy's shot is silent
        let mut w2 = World::new_flat(&defs, 128, 128, 2);
        w2.fog = sovereign_sim::systems::fog::Fog::new(128, 128, 2, false);
        let far = Vec2::new(64.0, 64.0);
        let gun = w2.spawn_unit(&defs, 1, unit_id(&defs, "musketeer"), far);
        let tgt = w2.spawn_unit(&defs, 1, unit_id(&defs, "musketeer"), far + Vec2::new(2.0, 0.0));
        let view2 = View { defs: &defs, world: &w2, viewer: 0, camera: &cam, screen };
        let mut out2 = Vec::new();
        let mut d2 = Director::new(2);
        d2.set_bank(flat_bank());
        d2.world_frame(&view2, &[GameEvent::Attack { attacker: gun, target: tgt, from: far, to: far, fx: AttackFx::Bullet }], 0.016, 1.0, &mut out2);
        assert!(plays(&out2).is_empty(), "hidden by fog");
        // ...but an alert about the viewer's own units always sounds, in the era's style
        d2.world_frame(&view2, &[GameEvent::UnderAttack { player: 0, pos: far }], 0.016, 2.0, &mut out2);
        let alarm = plays(&out2).into_iter().find(|p| p.sfx == Sfx::UnderAttack).expect("alarm");
        assert_eq!(alarm.var, 1, "ancient alarm in the Founding era");
        assert!(d2.intensity() > 0.0);
        w2.players[0].era = 6;
        let view3 = View { defs: &defs, world: &w2, viewer: 0, camera: &cam, screen };
        let mut out3 = Vec::new();
        d2.world_frame(&view3, &[GameEvent::UnderAttack { player: 0, pos: far + Vec2::new(40.0, 0.0) }], 0.016, 20.0, &mut out3);
        let alarm = plays(&out3).into_iter().find(|p| p.sfx == Sfx::UnderAttack).expect("modern alarm");
        assert_eq!(alarm.var, 0, "modern alarm in the Machine era");
    }

    #[test]
    fn fanfares_duck_the_music_deeper_and_alerts_dip_the_battle() {
        let defs = defs();
        let mut w = World::new_flat(&defs, 64, 64, 2);
        w.fog = sovereign_sim::systems::fog::Fog::new(64, 64, 2, true);
        let cam = Camera::default();
        let screen = Vec2::new(1600.0, 900.0);
        let mut d = Director::new(4);
        d.set_bank(flat_bank());
        let mut out = Vec::new();
        let tech = TechId(0);
        let view = View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen };
        assert_eq!(d.music_duck_gain(1.0), 1.0);
        d.world_frame(&view, &[GameEvent::ResearchComplete { player: 0, tech }], 0.016, 1.0, &mut out);
        assert!((d.music_duck_gain(1.5) - 0.45).abs() < 1e-6, "a bell ducks a little");
        d.world_frame(&view, &[GameEvent::EraAdvanced { player: 0, era: 2 }], 0.016, 2.0, &mut out);
        assert!((d.music_duck_gain(2.5) - 0.2).abs() < 1e-6, "a fanfare in its own key ducks deeply");
        assert_eq!(d.music_duck_gain(9.0), 1.0, "and lets go");
        // another player's research is not ours to celebrate
        d.world_frame(&view, &[GameEvent::ResearchComplete { player: 1, tech }], 0.016, 20.0, &mut out);
        assert_eq!(d.music_duck_gain(20.5), 1.0);
        assert!(d.fx_duck_until < 0.0);
        d.world_frame(&view, &[GameEvent::UnderAttack { player: 0, pos: Vec2::new(30.0, 30.0) }], 0.016, 30.0, &mut out);
        assert!(d.fx_duck_until > 30.0, "an alert dips the effects");
    }

    #[test]
    fn spectator_slots_hear_what_they_see() {
        // a viewer that is not a player slot sees everything (same rule as the renderer)
        let defs = defs();
        let mut w = World::new_flat(&defs, 128, 128, 2);
        w.fog = sovereign_sim::systems::fog::Fog::new(128, 128, 2, false);
        let mut cam = Camera::default();
        cam.target = Vec2::new(64.0, 64.0);
        let screen = Vec2::new(1600.0, 900.0);
        let a = w.spawn_unit(&defs, 0, unit_id(&defs, "musketeer"), cam.target);
        let b = w.spawn_unit(&defs, 1, unit_id(&defs, "musketeer"), cam.target + Vec2::new(2.0, 0.0));
        let shot = [GameEvent::Attack { attacker: a, target: b, from: cam.target, to: cam.target, fx: AttackFx::Bullet }];
        let mut d = Director::new(5);
        d.set_bank(flat_bank());
        let mut out = Vec::new();
        d.world_frame(&View { defs: &defs, world: &w, viewer: 7, camera: &cam, screen }, &shot, 0.016, 1.0, &mut out);
        assert!(plays(&out).iter().any(|p| p.sfx == Sfx::MusketShot), "spectator hears the shot");
    }

    #[test]
    fn intensity_rises_in_battle_and_decays() {
        let defs = defs();
        let mut w = World::new_flat(&defs, 128, 128, 2);
        w.fog = sovereign_sim::systems::fog::Fog::new(128, 128, 2, true);
        let mut cam = Camera::default();
        cam.target = Vec2::new(64.0, 64.0);
        let screen = Vec2::new(1600.0, 900.0);
        let a = w.spawn_unit(&defs, 1, unit_id(&defs, "knight"), cam.target);
        let b = w.spawn_unit(&defs, 0, unit_id(&defs, "pikeman"), cam.target);
        let mut d = Director::new(3);
        d.set_bank(flat_bank());
        let mut out = Vec::new();
        let mut t = 0.0;
        for _ in 0..300 {
            let evs: Vec<GameEvent> = (0..4).map(|_| GameEvent::Attack { attacker: a, target: b, from: cam.target, to: cam.target, fx: AttackFx::Melee }).collect();
            let view = View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen };
            d.world_frame(&view, &evs, 1.0 / 60.0, t, &mut out);
            t += 1.0 / 60.0;
        }
        let hot = d.intensity();
        assert!(hot > 0.5, "battle intensity {hot}");
        assert!(out.iter().any(|c| matches!(c, Cmd::Loop(4, g) if *g > 0.1)), "melee din rises");
        for _ in 0..1800 {
            let view = View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen };
            d.world_frame(&view, &[], 1.0 / 60.0, t, &mut out);
            t += 1.0 / 60.0;
        }
        assert!(d.intensity() < hot * 0.2, "decays after the fight: {}", d.intensity());
    }

    #[test]
    fn ambience_follows_terrain() {
        let defs = defs();
        let mut w = World::new_flat(&defs, 128, 128, 1);
        let mut cam = Camera::default();
        cam.target = Vec2::new(64.0, 64.0);
        let screen = Vec2::new(1600.0, 900.0);
        let land = Director::analyze(&View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen });
        for t in &mut w.map.tiles {
            t.terrain = Terrain::DeepWater;
        }
        for y in 0..128 {
            for x in 0..64 {
                w.map.tile_mut(x, y).terrain = Terrain::Grass;
            }
        }
        let coast = Director::analyze(&View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen });
        assert!(land.insects > 0.4 && land.waves < 0.05, "{land:?}");
        assert!(coast.waves > 0.4 && coast.waves > land.waves, "{coast:?}");
        w.players[0].era = 7;
        let modern = Director::analyze(&View { defs: &defs, world: &w, viewer: 0, camera: &cam, screen });
        assert!(modern.industry > 0.2 && modern.birds < coast.birds, "{modern:?}");
    }
}
