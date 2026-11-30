# Architecture

```
crates/sim   sovereign-sim   deterministic rules engine (no graphics, no I/O)
crates/app   sovereign-app   native client: winit window, wgpu renderer (Metal on macOS), egui UI
```

## Simulation (`crates/sim`)

* `Game` (game.rs) owns `Arc<Defs>`, `World`, AI brains and pending commands.
  `Game::step()` advances one fixed tick (1/20 s):
  1. AI `think` for every AI player **in parallel** (rayon, read-only `&World`) → `Command`s
  2. `systems::commands::apply_all` (human + AI commands, in player order)
  3. rebuild `world.spatial` (uniform grid, 4-tile cells)
  4. `production` → `behavior` → `movement` → `combat` → `economy` → `territory` → `fog`
  5. `world.refresh_mods` (recompute `Mods` for players flagged `mods_dirty`)
  6. `victory`, then `world.cleanup_dead`
  7. rebuild `world.spatial` again, so between ticks (UI, next tick's AI and commands)
     it describes the current state; it is not saved and `Game::load` rebuilds it the
     same way, which keeps save → load → continue identical to an uninterrupted run
* **Determinism**: no `HashMap` iteration in rules, no wall-clock, no thread
  races. Parallel work is computed read-only and applied sequentially in slot
  order. Randomness only from `world.rng` / `AiBrain::rng` (PCG32).
* **Data**: content lives in `crates/sim/data/*.ron`, embedded at compile time,
  parsed by `data::load` into `Defs` (string ids resolved to typed indices; line
  upgrade techs generated). `cargo test -p sovereign-sim --test data` validates it.
* **Entities**: `Entities` is a generational slot map of `Entity` (unit or
  building). Units carry `UnitState` (order, queue, path, stance, buffs…),
  buildings `BuildingState` (footprint origin, construction, production queue,
  workers, garrison, city link…). Kill with `world.kill(id, killer)`; removal
  happens in `cleanup_dead` which also releases pop, footprints and links.
* **Stats**: always read through `World::unit_stat`, `building_type_stat`,
  `unit_cost`, `tech_cost`, … so nation powers, techs, governments and wonders apply.
* **Events**: systems push `GameEvent`s; the client drains them each frame for
  notifications, sounds and effects.

### Module ownership and APIs

Each module documents its public API in its header comment. Owners:

| File | Responsibility |
|---|---|
| `mapgen.rs` | terrain, deposits, start positions for 10 map kinds |
| `systems/pathfind.rs`, `movement.rs`, `behavior.rs` | A*, steering, separation, order state machine |
| `systems/explore.rs` | where an exploring unit goes next and by which way (`Order::Explore` targets and routes, home when done) |
| `systems/combat.rs` | targeting, attacks, projectiles, damage, capture, abilities, healing |
| `systems/economy.rs` | gathering + caps, trickle, caravans, rares, market |
| `systems/production.rs` | placement, construction, queues, research, eras, governments, upgrades |
| `systems/territory.rs`, `fog.rs`, `victory.rs` | borders, attrition, vision, scoring, win/lose |
| `ai/` | computer opponents (commands only) |
| `campaign/` | Grand Campaign strategic layer |
| `systems/commands.rs`, `world.rs`, `entity.rs`, `defs.rs`, `game.rs` | shared core |

Cross-module calls (contract):

* behavior → movement: `set_destination`, `set_route` (follow waypoints planned
  elsewhere, no search), `stop`, `arrived`
* behavior → explore: `pick` (one bounded search per re-target, under the tick's
  `explore::Budget`: the target and the danger-aware route to walk, or home and the
  route there), which reads fog (`Fog::vis`, `Fog::threats` — the memory of armed
  enemy buildings each player has seen), territory and other explorers' targets;
  `yields` (another explorer claims the target), `route_endangered` (a newly
  remembered tower or city lies across the rest of the way) and `route_meets_army`
  (an enemy army in sight stands across the next stretch of the way) trigger re-plans
* behavior → combat: `can_attack`, `in_attack_range` (combat performs the attack
  when `Entity::target` is set and in range)
* behavior → economy: `can_work_at`, `join_workers`, `leave_workers`, `find_gather_building`
* behavior → production: `add_build_progress`
* commands → production: `place_foundation`, `queue_*`, `cancel_queue`, `choose_government`
* commands → economy: `market_sell`, `market_buy`; commands → combat: `use_ability`

## Client (`crates/app`)

* `main.rs` — args; windowed (`app.rs`) or headless screenshot (`headless.rs`).
* `client.rs` — `Client` owns screens, `Session` (Game + Camera + selection),
  input handling, per-frame `update(real_dt)` with fixed-timestep stepping.
* `render/` — `Renderer::render(gpu, target, Option<SceneParams>, EguiFrame)`:
  MSAA 3D scene resolved into the target, then egui on top. Terrain mesh with
  fog-of-war and territory textures (`terrain.rs`/`terrain.wgsl`).
* `ui/` — egui screens (menus, HUD, campaign).
* `audio/` — procedural sound effects, music, mixer and device output (below).

## Audio (`crates/app/src/audio`)

All sound is generated by code; nothing is loaded from files.

```
mod.rs       Audio: the game-thread facade (start, frame, focus, shutdown), widget cues
director.rs  what plays: events → sounds, spatial placement, fog, voice limits, ambience, intensity
sfx/         the effect catalog (Sfx table) and synthesis recipes, built into a Bank
dsp.rs       synthesis building blocks (filters, modal resonators, FM, Karplus-Strong, FDN reverb…)
mixer.rs     the real-time mixer (runs in the audio callback)
music.rs     MusicPlayer: the generative score (contract below; music/ holds
             composer, theory, palette, voices, reverb; see MUSIC.md)
backend.rs   output device: cpal/Core Audio on macOS, null backend elsewhere
ring.rs      lock-free single-producer/single-consumer ring
offline.rs   --render-audio: WAV export, battle mixes, checks, timing
```

**Threads.** The *game thread* calls `Audio::frame(&client, &egui_output, dt)`
once per rendered frame (from `app.rs`, after the UI pass). The `Director`
turns `client.frame_events`, the camera, selection changes, order markers,
HUD notes, egui click events and widget cues into `Cmd`s and pushes them onto a
lock-free ring. The *audio thread* (the device callback) drains that ring at
the top of every callback and renders the `Mixer`: it never allocates, blocks or
does I/O; replaced objects (a sound bank, a music player) travel back on a second
ring and are freed on the game thread. The mixer sits in an `Arc<Mutex<…>>` only
so it survives a device change; the callback is its sole user while a stream
exists and takes it with `try_lock` (silence if unavailable); a panic is caught
and leaves that stream silent. The callback runs with denormals flushed to zero
(FPCR.FZ on Apple Silicon, restored afterwards) and applies at most 1024
commands per buffer.
At startup a *bank thread* synthesizes every effect (in parallel, at the device
rate, capped at 48 kHz; a 96 kHz device plays the bank through the voices'
resampler, so pitch and start delays are right at any rate) — the game starts
silent and effects play once the bank arrives.
On macOS `cpal` opens the default output device (f32, or converted to the
device's integer format, any channel count: mono gets L+R, extra channels
silence); the stream follows the system default device on its own (Core
Audio's default-output unit resamples if the new device runs at another rate).
Fatal stream errors drop the stream and reopen the current default device;
with no device at all (also at launch) the game runs silent and looks for one
every 5 s, never stalling. Sounds requested while no stream ran are dropped
when it reopens; settings, the bank and the music carry over. Other platforms,
headless screenshots and `SOVEREIGN_NO_AUDIO=1` run without a device.
The score's seed is chosen at the first launch and kept in the settings file,
so the game keeps its main theme from one launch to the next.

**Mixer.** 96 preallocated voices (linear interpolation, rate/pitch, gain,
constant-power pan, a one-pole distance low-pass), 6 loop slots (wind, insects,
surf, distant industry, melee din, gunfire din) and the `MusicPlayer`, summed on
the Music / Effects / Interface / Ambience buses with smoothed gains, then a
soft-knee compressor and a look-ahead limiter (output ≤ −0.5 dBFS, provably:
the gain is a box average of a sliding minimum of the required gains), then the
master gain. When the pool is full the quietest, least important, nearest-to-done
voice fades out over 2 ms and the new sound takes its slot (a victim still
waiting for its staggered start is replaced at once).

**Director.** Sounds are placed by projecting the event into the camera:
pan from screen x, attenuation from the distance to the look-at point relative
to the zoom, a darker low-pass farther away, a fade and cull off-screen. Sounds
from entities the viewer cannot see are skipped, with the renderer's rule
(reveal-map matches and spectator slots hear everything; alerts about the
viewer's own units always play). Each `Sfx` has a voice budget (max concurrent instances and
a minimum start interval); simultaneous requests are staggered by a few ms
(loudest first) and the overflow raises the melee/gunfire din loops instead.
Combat pressure also drives `MusicPlayer::set_intensity` (rises in ~1.5 s,
decays over ~9 s, held at 0.4 while the viewer is under attack). Ambience
follows the terrain sampled under the view (water, coast, forest, open land,
barren, mountains) and the era. Pausing ducks effects and ambience, not music.
Brass fanfares (era, wonder, government) duck the music to 0.2 while they play,
since they are in their own key; other stingers duck it to 0.45. An alert
(under attack, city besieged or lost) dips the effects bus by 4.4 dB for 1.5 s
so it cuts through a battle. At the end of a match the music switches to its
Victory/Defeat scene, whose stinger is built from the score's main theme in its
key; the effect stingers `victory`/`defeat` play only when the music slider is
below 20 %, so two fanfares in different keys never collide.

**Music contract** (`music.rs`, owned by the music generator):

```
pub enum MusicScene { Menu, Campaign, Game, Victory, Defeat }
MusicPlayer::new(sample_rate, seed)       // may allocate; called off the audio thread
set_scene / set_era(0..=7) / set_intensity(0..1)   // real-time safe, changes are gradual
render(&mut self, out: &mut [f32])        // interleaved stereo, ADDS into out, no allocation
```

The score itself (composition, eras, intensity layers, transitions, tuning
knobs and measurements) is documented in [MUSIC.md](MUSIC.md);
`sovereign-ages --render-music DIR [--seed S]` renders its WAV test suite.

**Adding a sound.**
1. Add a row to `sfx_table!` in `sfx/mod.rs`: name, variations, bus, level (dB),
   max concurrent, minimum interval, priority, per-play jitter.
2. Write the recipe in `sfx/combat.rs`, `world.rs`, `ui.rs` or `ambience.rs`
   with the `dsp` blocks, ending in `finish_mono` / `finish_stereo` /
   `finish_loop` (DC removal, trimming, click-free fades, loudness normalization),
   and route it in `sfx::generate`.
3. Trigger it from `director.rs` (world events: `cand` for positional,
   `play_2d` for interface) or from UI code with `audio::cue(..)`.
4. `cargo test -p sovereign-app` checks every buffer (finite, peak ≤ 0.98, no
   DC, audible, sensible length, no click at either end or inside, seamless
   loops); `--render-audio` lets you listen to it.

### Library versions and API notes (they differ from older tutorials)

* **wgpu 30**: `InstanceDescriptor::new_without_display_handle_from_env()`;
  `RequestAdapterOptions` has `apply_limit_buckets`; `PipelineLayoutDescriptor`
  takes `bind_group_layouts: &[Option<&BindGroupLayout>]` and `immediate_size`;
  `VertexState::buffers` is `&[Option<VertexBufferLayout>]`; render pipelines use
  `multiview_mask`; `DepthStencilState::depth_write_enabled: Option<bool>`,
  `depth_compare: Option<CompareFunction>`; `surface.get_current_texture()`
  returns `CurrentSurfaceTexture::{Success, Suboptimal, Timeout, Occluded, Outdated, Lost}`;
  present with `queue.present(surface_texture)`; `buffer.slice(..).get_mapped_range()` returns `Result`.
* **glam 0.34**: camera matrices live in `glam::camera::rh::{view::look_at_mat4, proj::directx::perspective}`.
* **egui 0.37**: `ctx.run_pass(raw, |ctx| …)`; panels are `egui::Panel::top/bottom/left/right(id).show(ui, …)`
  inside `ctx.root_ui(|ui| …)` or `ctx.run_ui`; `Window::new(..).show(ctx, ..)`;
  `egui::Id::new` is deprecated (use `Id::unique`/`IdSalt::new` or string ids on widgets);
  `TexturesDelta::set` maps ids to a list of deltas and must be `clear()`ed after use.
* Read the sources in `~/.cargo/registry/src/*/` when unsure.

## Verifying

```
cargo test -p sovereign-sim --release             # rules + data validation + headless AI matches (tests/ai_*.rs)
cargo run --release -p sovereign-sim --example autoplay -- --players 4 --minutes 30 --difficulties hard,easy
                                                  # AI-vs-AI matches with a milestone table (--profile-ai, --detail;
                                                  # --humans 0 makes slot 0 a passive human)
scripts/explore_bench.sh tuning|holdout [OUT.csv]  # Explore order benchmark: coverage, revisits, deaths, randomness
python3 -I scripts/compare_explore.py BASE.csv NEW.csv --land   # paired comparison of two benchmark runs
scripts/explore_bench.sh perf                     # 20 explorers on a Huge map: mean and worst tick
cargo run --release -p sovereign-sim --example explore_coverage -- --maps continental --seeds 11 --trail DIR
                                                  # trail pictures (PNG): revisits magenta, the walk home cyan
cargo test --release -p sovereign-sim --test explore -- --ignored --nocapture --test-threads=1
                                                  # 20 explorers on a Huge map: search costs, worst tick
cargo run -p sovereign-app -- --screenshot shot.png --ticks 600 --spectate --reveal
cargo run --release -p sovereign-app -- --flow /tmp/flows   # scripted end-to-end UI flows + screenshots
cargo test -p sovereign-app                       # client: picking, pan speeds, card vs. sim rules
cargo check -p sovereign-app --target aarch64-apple-darwin   # macOS type-check
cargo test -p sovereign-app                      # client, mixer, director and sound-bank checks
cargo run --release -p sovereign-app -- --render-audio out/   # every effect, two battle mixes, CPU cost, report
cargo run --release -p sovereign-app -- --render-audio out/ --match-minutes 30  # plus an AI-vs-AI match
cargo run --release -p sovereign-app -- --render-music out/    # the score's test suite
python3 scripts/check_audio.py out/              # independent checks of those WAV files
```

## Building for macOS (Apple Silicon)

```
scripts/build_macos_app.sh     # release build + Sovereign Ages.app bundle in dist/
```
