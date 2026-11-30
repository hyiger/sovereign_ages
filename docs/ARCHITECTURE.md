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
| `systems/combat.rs` | targeting, attacks, projectiles, damage, capture, abilities, healing |
| `systems/economy.rs` | gathering + caps, trickle, caravans, rares, market |
| `systems/production.rs` | placement, construction, queues, research, eras, governments, upgrades |
| `systems/territory.rs`, `fog.rs`, `victory.rs` | borders, attrition, vision, scoring, win/lose |
| `ai/` | computer opponents (commands only) |
| `campaign/` | Grand Campaign strategic layer |
| `systems/commands.rs`, `world.rs`, `entity.rs`, `defs.rs`, `game.rs` | shared core |

Cross-module calls (contract):

* behavior → movement: `set_destination`, `stop`, `arrived`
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
* `audio/music.rs` + `audio/music/` — generative adaptive score: `MusicPlayer`
  (`new`, `set_scene`, `set_era`, `set_intensity`, real-time-safe `render`
  that adds interleaved stereo). Everything is synthesized and composed in
  code from the seed. Design, tuning and measurements: [MUSIC.md](MUSIC.md);
  `sovereign-ages --render-music DIR` renders a WAV test suite.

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
cargo test -p sovereign-sim                       # rules + data validation
cargo run -p sovereign-app -- --screenshot shot.png --ticks 600 --spectate --reveal
cargo check -p sovereign-app --target aarch64-apple-darwin   # macOS type-check
```

## Building for macOS (Apple Silicon)

```
scripts/build_macos_app.sh     # release build + Sovereign Ages.app bundle in dist/
```
