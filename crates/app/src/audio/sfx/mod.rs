//! Sound-effect catalog and the procedural bank.
//!
//! Every effect is synthesized from code when the game starts (on a background
//! thread, in parallel); nothing is loaded from files. `Sfx` lists the effects
//! with their mixing data (bus, level, voice limits, priority, per-play jitter);
//! `build` renders every variation into a `Bank` at the output sample rate.
//!
//! Adding a sound: add a row to `sfx_table!` below, write its recipe in the
//! matching file (`combat.rs`, `world.rs`, `ui.rs`, `ambience.rs`) and route it
//! in `generate`; the director (`../director.rs`) decides when it plays.

mod ambience;
mod combat;
mod ui;
mod world;

use super::mixer::Bus;
use rayon::prelude::*;

/// Mixing data for one effect.
#[derive(Clone, Copy, Debug)]
pub struct Info {
    /// File-name stem (offline render) and debug name.
    pub name: &'static str,
    pub variants: u8,
    pub bus: Bus,
    /// Playback level relative to the normalized bank (dB).
    pub level_db: f32,
    /// At most this many instances at once…
    pub max: u8,
    /// …started at least this many seconds apart.
    pub interval: f32,
    /// Voice-stealing priority 0..1.
    pub priority: f32,
    /// Per-play random pitch (and half as much gain) variation, as a fraction.
    pub jitter: f32,
}

macro_rules! sfx_table {
    ($($id:ident = $name:literal, $vars:literal, $bus:ident, $db:literal, $max:literal, $int:literal, $prio:literal, $jit:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Sfx { $($id),* }
        impl Sfx {
            pub const ALL: &'static [Sfx] = &[$(Sfx::$id),*];
            pub fn info(self) -> Info {
                match self {
                    $(Sfx::$id => Info { name: $name, variants: $vars, bus: Bus::$bus, level_db: $db, max: $max, interval: $int, priority: $prio, jitter: $jit }),*
                }
            }
        }
    };
}

sfx_table! {
    // ---- combat (positional) -------------------------------------------- name, vars, bus, dB, max, interval, priority, jitter
    MeleeBronze = "melee_bronze", 4, Effects, -10.0, 6, 0.03, 0.4, 0.06;
    MeleeSteel = "melee_steel", 5, Effects, -10.0, 6, 0.03, 0.4, 0.06;
    MeleeWood = "melee_wood", 3, Effects, -10.0, 5, 0.035, 0.35, 0.08;
    RamImpact = "ram_impact", 3, Effects, -6.0, 3, 0.15, 0.55, 0.05;
    BowRelease = "bow_release", 4, Effects, -15.0, 6, 0.025, 0.3, 0.07;
    CrossbowRelease = "crossbow_release", 3, Effects, -14.0, 5, 0.03, 0.3, 0.05;
    SlingRelease = "sling_release", 3, Effects, -16.0, 4, 0.04, 0.3, 0.07;
    ArrowImpact = "arrow_impact", 4, Effects, -17.0, 6, 0.03, 0.25, 0.08;
    ArrowWood = "arrow_wood", 3, Effects, -16.0, 4, 0.04, 0.25, 0.08;
    MusketShot = "musket_shot", 4, Effects, -7.0, 6, 0.035, 0.5, 0.05;
    RifleShot = "rifle_shot", 4, Effects, -8.0, 7, 0.03, 0.5, 0.05;
    MgBurst = "mg_burst", 3, Effects, -9.0, 4, 0.07, 0.5, 0.03;
    FlakBurst = "flak_burst", 2, Effects, -8.0, 3, 0.15, 0.5, 0.04;
    AircraftGun = "aircraft_gun", 2, Effects, -10.0, 3, 0.1, 0.45, 0.04;
    CannonBoom = "cannon_boom", 4, Effects, -4.0, 4, 0.08, 0.65, 0.06;
    ArtilleryBoom = "artillery_boom", 3, Effects, -3.0, 4, 0.1, 0.7, 0.05;
    TankCannon = "tank_cannon", 3, Effects, -4.0, 4, 0.08, 0.65, 0.04;
    CatapultRelease = "catapult_release", 3, Effects, -8.0, 4, 0.1, 0.5, 0.06;
    ShipCannon = "ship_cannon", 3, Effects, -4.0, 4, 0.1, 0.65, 0.05;
    NavalGun = "naval_gun", 2, Effects, -3.0, 3, 0.15, 0.7, 0.04;
    RocketLaunch = "rocket_launch", 3, Effects, -13.0, 4, 0.08, 0.55, 0.06;
    TorpedoLaunch = "torpedo_launch", 2, Effects, -9.0, 3, 0.15, 0.45, 0.05;
    Explosion = "explosion", 4, Effects, -4.0, 5, 0.06, 0.65, 0.07;
    BigExplosion = "big_explosion", 3, Effects, -2.0, 3, 0.12, 0.75, 0.05;
    StoneImpact = "stone_impact", 3, Effects, -8.0, 4, 0.08, 0.5, 0.07;
    SiegeImpact = "siege_impact", 4, Effects, -6.0, 4, 0.08, 0.6, 0.06;
    BulletImpact = "bullet_impact", 4, Effects, -22.0, 4, 0.04, 0.15, 0.1;
    Splash = "splash", 3, Effects, -10.0, 4, 0.06, 0.4, 0.08;
    BuildingCollapse = "building_collapse", 3, Effects, -5.0, 2, 0.3, 0.8, 0.05;
    UnitDeath = "unit_death", 4, Effects, -15.0, 5, 0.05, 0.55, 0.08;
    VehicleDeath = "vehicle_death", 2, Effects, -6.0, 3, 0.15, 0.6, 0.05;
    ShipSink = "ship_sink", 2, Effects, -10.0, 2, 0.4, 0.6, 0.04;
    PropFlyby = "prop_flyby", 2, Effects, -10.0, 2, 1.0, 0.5, 0.06;
    JetFlyby = "jet_flyby", 2, Effects, -10.0, 2, 1.0, 0.5, 0.05;
    // ---- economy and progress
    BuildPlace = "build_place", 3, Effects, -10.0, 2, 0.1, 0.6, 0.04;
    Hammer = "hammer", 5, Effects, -17.0, 2, 0.12, 0.2, 0.08;
    Saw = "saw", 2, Effects, -21.0, 1, 0.5, 0.2, 0.05;
    Rivet = "rivet", 3, Effects, -18.0, 2, 0.15, 0.2, 0.06;
    BuildComplete = "build_complete", 2, Interface, -12.0, 2, 0.3, 0.7, 0.0;
    TrainCivilian = "train_civilian", 2, Interface, -15.0, 1, 0.4, 0.6, 0.0;
    TrainInfantry = "train_infantry", 2, Interface, -14.0, 1, 0.4, 0.6, 0.0;
    TrainCavalry = "train_cavalry", 2, Interface, -14.0, 1, 0.4, 0.6, 0.0;
    TrainSiege = "train_siege", 1, Interface, -14.0, 1, 0.4, 0.6, 0.0;
    TrainShip = "train_ship", 1, Interface, -14.0, 1, 0.4, 0.6, 0.0;
    TrainAircraft = "train_aircraft", 1, Interface, -14.0, 1, 0.4, 0.6, 0.0;
    TrainVehicle = "train_vehicle", 1, Interface, -14.0, 1, 0.4, 0.6, 0.0;
    ResearchComplete = "research_complete", 1, Interface, -10.0, 1, 0.5, 0.8, 0.0;
    EraFanfare0 = "era_fanfare_0", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare1 = "era_fanfare_1", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare2 = "era_fanfare_2", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare3 = "era_fanfare_3", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare4 = "era_fanfare_4", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare5 = "era_fanfare_5", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare6 = "era_fanfare_6", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    EraFanfare7 = "era_fanfare_7", 1, Interface, -6.0, 1, 1.0, 0.95, 0.0;
    CityFounded = "city_founded", 1, Interface, -8.0, 1, 1.0, 0.85, 0.0;
    Coins = "coins", 4, Interface, -14.0, 2, 0.15, 0.6, 0.04;
    RareClaimed = "rare_claimed", 1, Interface, -12.0, 1, 1.0, 0.8, 0.0;
    WonderComplete = "wonder_complete", 1, Interface, -5.0, 1, 2.0, 0.95, 0.0;
    GovernmentChosen = "government_chosen", 1, Interface, -8.0, 1, 1.0, 0.9, 0.0;
    DistantGong = "distant_gong", 1, Interface, -14.0, 1, 2.0, 0.6, 0.0;
    // ---- alerts and stingers
    UnderAttack = "under_attack", 2, Interface, -4.0, 1, 4.0, 1.0, 0.0;
    CitySiege = "city_siege", 1, Interface, -1.0, 1, 6.0, 1.0, 0.0;
    CityCaptured = "city_captured", 1, Interface, -8.0, 1, 1.0, 0.95, 0.0;
    CityLost = "city_lost", 1, Interface, -2.0, 1, 1.0, 1.0, 0.0;
    Victory = "victory", 1, Interface, -5.0, 1, 5.0, 1.0, 0.0;
    Defeat = "defeat", 1, Interface, -6.0, 1, 5.0, 1.0, 0.0;
    // ---- unit acknowledgments (non-verbal)
    AckCivilian = "ack_civilian", 3, Interface, -17.0, 1, 0.08, 0.7, 0.03;
    AckInfantry = "ack_infantry", 3, Interface, -16.0, 1, 0.08, 0.7, 0.03;
    AckCavalry = "ack_cavalry", 3, Interface, -16.0, 1, 0.08, 0.7, 0.03;
    AckSiege = "ack_siege", 2, Interface, -16.0, 1, 0.08, 0.7, 0.03;
    AckShip = "ack_ship", 2, Interface, -17.0, 1, 0.08, 0.7, 0.02;
    AckAircraft = "ack_aircraft", 2, Interface, -17.0, 1, 0.08, 0.7, 0.03;
    AckVehicle = "ack_vehicle", 2, Interface, -16.0, 1, 0.08, 0.7, 0.03;
    AckSpy = "ack_spy", 2, Interface, -19.0, 1, 0.08, 0.7, 0.03;
    AckBuilding = "ack_building", 2, Interface, -18.0, 1, 0.08, 0.7, 0.02;
    // ---- interface
    Click = "click", 3, Interface, -17.0, 3, 0.02, 0.9, 0.02;
    Hover = "hover", 2, Interface, -33.0, 2, 0.03, 0.5, 0.02;
    Toggle = "toggle", 2, Interface, -19.0, 2, 0.03, 0.9, 0.0;
    SliderTick = "slider_tick", 1, Interface, -30.0, 2, 0.04, 0.5, 0.03;
    MenuOpen = "menu_open", 1, Interface, -22.0, 1, 0.1, 0.9, 0.0;
    MenuClose = "menu_close", 1, Interface, -21.0, 1, 0.1, 0.9, 0.0;
    Confirm = "confirm", 1, Interface, -18.0, 1, 0.1, 0.9, 0.0;
    Denied = "denied", 2, Interface, -15.0, 1, 0.25, 0.9, 0.0;
    PlaceBlocked = "place_blocked", 1, Interface, -17.0, 1, 0.15, 0.9, 0.0;
    PlaceValid = "place_valid", 1, Interface, -32.0, 1, 0.08, 0.5, 0.0;
    NoteGood = "note_good", 1, Interface, -16.0, 1, 0.6, 0.85, 0.0;
    NoteInfo = "note_info", 1, Interface, -20.0, 1, 0.6, 0.8, 0.0;
    NoteWarn = "note_warn", 1, Interface, -17.0, 1, 0.6, 0.85, 0.0;
    NoteAlert = "note_alert", 1, Interface, -8.0, 1, 1.0, 0.95, 0.0;
    // ---- ambience (loops are played by the mixer's loop slots)
    AmbWind = "amb_wind", 1, Ambience, -14.0, 1, 0.0, 0.1, 0.0;
    AmbInsects = "amb_insects", 1, Ambience, -22.0, 1, 0.0, 0.1, 0.0;
    AmbWaves = "amb_waves", 1, Ambience, -13.0, 1, 0.0, 0.1, 0.0;
    AmbIndustry = "amb_industry", 1, Ambience, -20.0, 1, 0.0, 0.1, 0.0;
    BedMelee = "bed_melee", 1, Effects, -14.0, 1, 0.0, 0.1, 0.0;
    BedGunfire = "bed_gunfire", 1, Effects, -14.0, 1, 0.0, 0.1, 0.0;
    Bird = "bird", 6, Ambience, -21.0, 2, 0.4, 0.2, 0.05;
    ShoreBird = "shore_bird", 2, Ambience, -23.0, 1, 2.0, 0.2, 0.05;
    FactoryWhistle = "factory_whistle", 1, Ambience, -24.0, 1, 20.0, 0.2, 0.03;
}

/// Loop slots of the mixer, in slot order.
pub const LOOPS: [Sfx; 6] = [Sfx::AmbWind, Sfx::AmbInsects, Sfx::AmbWaves, Sfx::AmbIndustry, Sfx::BedMelee, Sfx::BedGunfire];
pub const N_LOOPS: usize = LOOPS.len();

impl Sfx {
    pub fn index(self) -> usize {
        self as usize
    }
    pub fn is_loop(self) -> bool {
        LOOPS.contains(&self)
    }
    pub fn era_fanfare(era: u8) -> Sfx {
        const F: [Sfx; 8] = [Sfx::EraFanfare0, Sfx::EraFanfare1, Sfx::EraFanfare2, Sfx::EraFanfare3, Sfx::EraFanfare4, Sfx::EraFanfare5, Sfx::EraFanfare6, Sfx::EraFanfare7];
        F[(era as usize).min(7)]
    }
}

/// A rendered sound: interleaved samples at the bank rate, mono or stereo.
pub struct Sound {
    pub data: Vec<f32>,
    pub channels: u8,
}

impl Sound {
    pub fn frames(&self) -> usize {
        self.data.len() / self.channels.max(1) as usize
    }
}

/// Every effect variation, indexed by `Sfx as usize` then variant.
pub struct Bank {
    pub rate: u32,
    pub sets: Vec<Vec<Sound>>,
}

impl Bank {
    pub fn get(&self, s: Sfx, var: usize) -> Option<&Sound> {
        self.sets.get(s.index())?.get(var)
    }
    pub fn variants(&self, s: Sfx) -> usize {
        self.sets.get(s.index()).map_or(0, |v| v.len())
    }
    /// Length in seconds at the bank rate (0 if missing).
    pub fn duration(&self, s: Sfx, var: usize) -> f32 {
        self.get(s, var).map_or(0.0, |x| x.frames() as f32 / self.rate as f32)
    }
    pub fn total_bytes(&self) -> usize {
        self.sets.iter().flatten().map(|s| s.data.len() * 4).sum()
    }
}

/// Render every effect at `rate` (parallel over variations).
pub fn build(rate: u32) -> Bank {
    build_only(rate, Sfx::ALL)
}

/// Render a subset of effects (the rest stay empty).
pub fn build_only(rate: u32, kinds: &[Sfx]) -> Bank {
    let jobs: Vec<(Sfx, u32)> = kinds.iter().flat_map(|&k| (0..k.info().variants as u32).map(move |v| (k, v))).collect();
    let mut rendered: Vec<(Sfx, u32, Sound)> = jobs.par_iter().map(|&(k, v)| (k, v, generate(k, v, rate as f32))).collect();
    rendered.sort_by_key(|(k, v, _)| (*k, *v));
    let mut sets: Vec<Vec<Sound>> = Sfx::ALL.iter().map(|_| Vec::new()).collect();
    for (k, _, s) in rendered {
        sets[k.index()].push(s);
    }
    Bank { rate, sets }
}

/// Deterministic seed per effect variation.
fn seed(s: Sfx, var: u32) -> u64 {
    (s.index() as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (var as u64 + 7).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
}

/// Synthesize one variation of an effect.
pub fn generate(s: Sfx, var: u32, sr: f32) -> Sound {
    let rng = super::dsp::Rng::new(seed(s, var));
    let r = &rng;
    use Sfx::*;
    match s {
        MeleeBronze => combat::melee_metal(sr, r, false),
        MeleeSteel => combat::melee_metal(sr, r, true),
        MeleeWood => combat::melee_wood(sr, r),
        RamImpact => combat::ram_impact(sr, r),
        BowRelease => combat::bow_release(sr, r),
        CrossbowRelease => combat::crossbow_release(sr, r),
        SlingRelease => combat::sling_release(sr, r),
        ArrowImpact => combat::arrow_impact(sr, r),
        ArrowWood => combat::arrow_wood(sr, r),
        MusketShot => combat::musket_shot(sr, r),
        RifleShot => combat::rifle_shot(sr, r),
        MgBurst => combat::mg_burst(sr, r),
        FlakBurst => combat::flak_burst(sr, r),
        AircraftGun => combat::aircraft_gun(sr, r),
        CannonBoom => combat::cannon_boom(sr, r),
        ArtilleryBoom => combat::artillery_boom(sr, r),
        TankCannon => combat::tank_cannon(sr, r),
        CatapultRelease => combat::catapult_release(sr, r),
        ShipCannon => combat::ship_cannon(sr, r),
        NavalGun => combat::naval_gun(sr, r),
        RocketLaunch => combat::rocket_launch(sr, r),
        TorpedoLaunch => combat::torpedo_launch(sr, r),
        Explosion => combat::explosion(sr, r, 1.0),
        BigExplosion => combat::explosion(sr, r, 1.6),
        StoneImpact => combat::stone_impact(sr, r),
        SiegeImpact => combat::siege_impact(sr, r),
        BulletImpact => combat::bullet_impact(sr, r, var),
        Splash => combat::splash(sr, r),
        BuildingCollapse => combat::building_collapse(sr, r),
        UnitDeath => combat::unit_death(sr, r),
        VehicleDeath => combat::vehicle_death(sr, r),
        ShipSink => combat::ship_sink(sr, r),
        PropFlyby => combat::prop_flyby(sr, r),
        JetFlyby => combat::jet_flyby(sr, r),
        BuildPlace => world::build_place(sr, r),
        Hammer => world::hammer(sr, r),
        Saw => world::saw(sr, r),
        Rivet => world::rivet(sr, r, var),
        BuildComplete => world::build_complete(sr, r, var),
        TrainCivilian => world::train_civilian(sr, r, var),
        TrainInfantry => world::train_infantry(sr, r, var),
        TrainCavalry => world::train_cavalry(sr, r, var),
        TrainSiege => world::train_siege(sr, r),
        TrainShip => world::train_ship(sr, r),
        TrainAircraft => world::train_aircraft(sr, r),
        TrainVehicle => world::train_vehicle(sr, r),
        ResearchComplete => world::research_complete(sr, r),
        EraFanfare0 => world::era_fanfare(sr, r, 0),
        EraFanfare1 => world::era_fanfare(sr, r, 1),
        EraFanfare2 => world::era_fanfare(sr, r, 2),
        EraFanfare3 => world::era_fanfare(sr, r, 3),
        EraFanfare4 => world::era_fanfare(sr, r, 4),
        EraFanfare5 => world::era_fanfare(sr, r, 5),
        EraFanfare6 => world::era_fanfare(sr, r, 6),
        EraFanfare7 => world::era_fanfare(sr, r, 7),
        CityFounded => world::city_founded(sr, r),
        Coins => world::coins(sr, r),
        RareClaimed => world::rare_claimed(sr, r),
        WonderComplete => world::wonder_complete(sr, r),
        GovernmentChosen => world::government_chosen(sr, r),
        DistantGong => world::distant_gong(sr, r),
        UnderAttack => world::under_attack(sr, r, var),
        CitySiege => world::city_siege(sr, r),
        CityCaptured => world::city_captured(sr, r),
        CityLost => world::city_lost(sr, r),
        Victory => world::victory(sr, r),
        Defeat => world::defeat(sr, r),
        AckCivilian => ui::ack_civilian(sr, r),
        AckInfantry => ui::ack_infantry(sr, r),
        AckCavalry => ui::ack_cavalry(sr, r),
        AckSiege => ui::ack_siege(sr, r),
        AckShip => ui::ack_ship(sr, r),
        AckAircraft => ui::ack_aircraft(sr, r, var),
        AckVehicle => ui::ack_vehicle(sr, r),
        AckSpy => ui::ack_spy(sr, r),
        AckBuilding => ui::ack_building(sr, r),
        Click => ui::click(sr, r, var),
        Hover => ui::hover(sr, r, var),
        Toggle => ui::toggle(sr, r, var),
        SliderTick => ui::slider_tick(sr, r),
        MenuOpen => ui::menu_open(sr, r),
        MenuClose => ui::menu_close(sr, r),
        Confirm => ui::confirm(sr, r),
        Denied => ui::denied(sr, r, var),
        PlaceBlocked => ui::place_blocked(sr, r),
        PlaceValid => ui::place_valid(sr, r),
        NoteGood => ui::note_good(sr, r),
        NoteInfo => ui::note_info(sr, r),
        NoteWarn => ui::note_warn(sr, r),
        NoteAlert => ui::note_alert(sr, r),
        AmbWind => ambience::wind(sr, r),
        AmbInsects => ambience::insects(sr, r),
        AmbWaves => ambience::waves(sr, r),
        AmbIndustry => ambience::industry(sr, r),
        BedMelee => ambience::bed_melee(sr, r),
        BedGunfire => ambience::bed_gunfire(sr, r),
        Bird => ambience::bird(sr, r, var),
        ShoreBird => ambience::shore_bird(sr, r, var),
        FactoryWhistle => ambience::factory_whistle(sr, r),
    }
}

// ---------------------------------------------------------------------------
// Shared finishing used by the recipe files
// ---------------------------------------------------------------------------

use super::dsp;

/// Loudness every effect is normalized to before its mixing level applies.
pub const TARGET_RMS: f32 = 0.2;
/// Peak ceiling of every bank buffer.
pub const MAX_PEAK: f32 = 0.95;

/// Finish a mono effect: DC block, trim, fades, normalization.
pub(crate) fn finish_mono(mut b: Vec<f32>, sr: f32) -> Sound {
    dsp::dc_block(&mut b, sr);
    dsp::trim_tail(&mut b, 1, sr);
    dsp::fades(&mut b, 1, sr, 0.0015, 0.025);
    dsp::remove_dc(&mut b, 1);
    dsp::normalize(&mut b, 1, sr, TARGET_RMS, MAX_PEAK);
    Sound { data: b, channels: 1 }
}

/// Finish a stereo effect.
pub(crate) fn finish_stereo(mut l: Vec<f32>, mut r: Vec<f32>, sr: f32) -> Sound {
    dsp::dc_block(&mut l, sr);
    dsp::dc_block(&mut r, sr);
    let mut b = dsp::interleave(&l, &r);
    dsp::trim_tail(&mut b, 2, sr);
    dsp::fades(&mut b, 2, sr, 0.0015, 0.04);
    dsp::remove_dc(&mut b, 2);
    dsp::normalize(&mut b, 2, sr, TARGET_RMS, MAX_PEAK);
    Sound { data: b, channels: 2 }
}

/// Seconds of a looped ambience buffer and its seam crossfade.
pub const LOOP_SECS: f32 = 12.0;
pub const LOOP_XF: f32 = 1.5;

/// Finish a seamless stereo loop from channels at least `LOOP_SECS + LOOP_XF` long.
pub(crate) fn finish_loop(l: Vec<f32>, r: Vec<f32>, sr: f32) -> Sound {
    let len = dsp::n_of(sr, LOOP_SECS);
    let xf = dsp::n_of(sr, LOOP_XF);
    let mut l = dsp::make_loop(&l, len, xf);
    let mut r = dsp::make_loop(&r, len, xf);
    for c in [&mut l, &mut r] {
        let mean = c.iter().sum::<f32>() / c.len().max(1) as f32;
        for x in c.iter_mut() {
            *x -= mean;
        }
    }
    let mut b = dsp::interleave(&l, &r);
    dsp::normalize(&mut b, 2, sr, TARGET_RMS * 0.8, MAX_PEAK);
    Sound { data: b, channels: 2 }
}

/// Add a mono layer into a stereo pair with a constant-power pan (-1..1).
pub(crate) fn pan_into(l: &mut [f32], r: &mut [f32], src: &[f32], at: usize, gain: f32, pan: f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    dsp::mix_into(l, src, at, gain * a.cos() * std::f32::consts::SQRT_2);
    dsp::mix_into(r, src, at, gain * a.sin() * std::f32::consts::SQRT_2);
}

/// Stereo reverb of a stereo pair (the wet signal is fed from the mid channel).
pub(crate) fn reverb_st(l: &[f32], r: &[f32], sr: f32, v: dsp::Verb) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (l.to_vec(), r.to_vec());
    dsp::fade_end(&mut l, sr, 0.015);
    dsp::fade_end(&mut r, sr, 0.015);
    let mid: Vec<f32> = l.iter().zip(&r).map(|(a, b)| (a + b) * 0.5).collect();
    let (wl, wr) = dsp::reverb(&mid, sr, dsp::Verb { dry: 0.0, ..v });
    let n = wl.len();
    let mut ol = vec![0.0; n];
    let mut or = vec![0.0; n];
    for i in 0..n {
        ol[i] = l.get(i).copied().unwrap_or(0.0) * v.dry + wl[i];
        or[i] = r.get(i).copied().unwrap_or(0.0) * v.dry + wr[i];
    }
    (ol, or)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        for (i, s) in Sfx::ALL.iter().enumerate() {
            assert_eq!(s.index(), i);
            let inf = s.info();
            assert!(inf.variants >= 1 && inf.max >= 1, "{}", inf.name);
            assert!((0.0..=1.0).contains(&inf.priority));
        }
        let mut names: Vec<_> = Sfx::ALL.iter().map(|s| s.info().name).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), Sfx::ALL.len(), "duplicate names");
        for l in LOOPS {
            assert_eq!(l.info().variants, 1);
        }
    }
}
