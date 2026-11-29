# Sovereign Ages

An original history-spanning real-time strategy game — raise a nation from the
Founding Era to the Digital Era, push your borders, wear down invaders with
attrition, and conquer a continent in the Grand Campaign. Native Apple Silicon
build (Rust + wgpu on Metal).

> Status: **in development** — see the open pull request for the playable build.

## Build and run on macOS (Apple Silicon)

One-time setup:

```bash
xcode-select --install
```

```bash
curl https://sh.rustup.rs -sSf | sh
```

Build the app bundle (optimized for the Mac you build on):

```bash
scripts/build_macos_app.sh
```

```bash
open "dist/Sovereign Ages.app"
```

For a quick development run instead: `cargo run --release -p sovereign-app`.

## Layout

* `crates/sim` — deterministic simulation (rules, AI, map generation, campaign) and game content in `crates/sim/data/*.ron`
* `crates/app` — native client: window, renderer, UI
* `docs/DESIGN.md` — game rules; `docs/ARCHITECTURE.md` — code structure

## Tests

```bash
cargo test -p sovereign-sim
```
