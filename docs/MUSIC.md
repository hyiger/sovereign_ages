# Music

Sovereign Ages has a generative, adaptive score. Every note is composed while
the game runs, from the session seed, and every sound is synthesized in code:
there are no audio files, no samples and no transcribed or quoted melodies.
The code lives in `crates/app/src/audio/music.rs` and `crates/app/src/audio/music/`.

## API

```rust
pub enum MusicScene { Menu, Campaign, Game, Victory, Defeat }

let mut m = MusicPlayer::new(sample_rate, seed); // allocates everything; call off the audio thread or once
m.set_scene(MusicScene::Game);                  // crossfade to a new score (stingers start at once)
m.set_era(3);                                   // 0..=7; palette changes at the next phrase boundary
m.set_intensity(0.8);                           // 0 calm .. 1 battle; smoothed internally
m.render(&mut interleaved_stereo);              // ADDS into the buffer
```

* `render` is real-time safe: no allocation, no locks, no I/O, bounded work.
  The control methods are cheap and also allocation-free, so the engine can
  call them on the audio thread after draining its command queue.
* Output is interleaved stereo f32 at the sample rate given to `new` (any rate
  from 8 kHz to 384 kHz; 44.1, 48 and 96 kHz are tested).
* Internally the player renders fixed 64-frame blocks and copies them out, so
  the result does not depend on how the host slices its buffers: the same seed
  and the same control calls at the same sample positions give bit-identical output.
* Peak output stays below 0.8 on its own (gentle limiter plus a soft knee that
  cannot exceed 0.79). Typical loudness: calm about -21 to -23 dBFS RMS, battle
  about -17 to -19 dBFS RMS, so effects can sit on top.

### How the game drives it (`audio/mod.rs`, `audio/director.rs`)

| Game state | Call |
|---|---|
| main menu, setup | `set_scene(Menu)` |
| Grand Campaign map | `set_scene(Campaign)` |
| match running | `set_scene(Game)`; `set_era` with the era of the viewer's `PlayerState` whenever it changes (so it follows `EraAdvanced`, loads and spectating) |
| combat | `set_intensity` from the director: weighted combat sounds on screen per second (smoothed, rises in ~1.5 s, decays over ~9 s), held at least 0.4 for 15 s after the viewer is attacked |
| match decided (in game and on the post-game screen) | `set_scene(Victory)` or `set_scene(Defeat)` from the viewer's result; the effect stinger only stands in when the music slider is below 20 % |

The player smooths intensity itself (rises with a 6 s time constant, falls with
18 s) and only changes level on bar lines with hysteresis. The seed is chosen
at the first launch and kept in the settings file (`music_seed`), so the player
keeps "their" main theme. Brass fanfares from the effects (era, wonder,
government) duck the music bus to 0.2 while they sound.

## How it works

```
MusicPlayer
  Deck x2 (composer.rs)   one score per scene; two so scene changes crossfade
  Voice x72 (voice.rs)    preallocated synth voices, each with its own string buffer
  Reverb (reverb.rs)      shared send: pre-delay, 3 allpass diffusers, 8-line FDN
  master                  DC blocker -> limiter -> soft clip (< 0.79)
```

* **dsp.rs**: PCG32 random generator, PolyBLEP saw/pulse, parabolic sine,
  Simper state-variable filter, helpers.
* **voice.rs**: the instruments (see below). A note is a `NoteOn` (instrument,
  pitch, velocity, duration, sample delay, pan, reverb send, brightness).
* **theory.rs**: modes, scale degrees, chord spelling, voice leading, the motif
  generator, variation operators and the main-theme generator.
* **palette.rs**: per-era and per-scene palettes and chord progressions.
  This is the main tuning table.
* **composer.rs**: the deck: clock, sections, phrases, bar planning, layers.
* **offline.rs**: WAV rendering and measurements (development and tests only).
* **tests.rs**: automated checks.

### Structure of the score

* **Tick** = a sixteenth note. A bar has 16 ticks (4/4) or 12 (3/4 or 6/8),
  chosen per section from the palette.
* **Bar**: at each bar line the deck picks the chord, updates the intensity
  level and layer gains, and plans every note of the bar for every active part
  into a fixed array. Notes fire on their tick with a sample-accurate delay,
  a 16 ms base latency and humanized timing (+-0.8 ms electronic up to
  +-9 ms ancient) and velocity (+-7 %).
* **Phrase** = 4 bars (3 for stingers). The melody plan is made per phrase:
  call and response (lead / response instrument), sentence (idea, sequence,
  fragmentation, cadence) or period (a b a cadence). Phrases alternate half
  cadences (ending on V or bVII) and full cadences (ending on I), like
  antecedent and consequent.
* **Section** = 30-90 s (interludes 14-28 s). Each new section draws a kind
  (Normal, Theme, Sparse, Interlude), mode, key (home, dominant, subdominant or
  a step away), meter, two 4-chord progressions, harmonic rhythm, lead and
  response instruments, two motifs (often derived from the main theme), an
  accompaniment figure, an ostinato and percussion patterns. A 40-minute match
  passes through dozens of sections; a 10-minute fixed-setting render shows no
  repetition at 10-60 s lags (see measurements).
* **Main theme**: four bars generated from the seed in `theory::gen_theme`: a
  stately opening with an early rising leap, an answer ending on a half
  cadence, the opening sequenced, and a cadence to the tonic. The menu states
  it first; every era plays it in its own mode and instruments in Theme
  sections (always the first section after an era change), and Normal
  sections often develop motifs from it, so all ages share one melodic family.
* **Melody rules**: motifs come from rhythm cells (sparse, medium, dense,
  cadential) and a random walk over scale degrees (mostly steps, leaps followed
  by a step back, range-limited, contour-biased). Strong-beat notes snap to
  chord tones; melodic tritone leaps are corrected. Variations: transposition,
  inversion, retrograde pitches, rhythmic swap, diminution (battle),
  thinning (calm), augmentation (defeat stinger).
* **Harmony**: progressions by style and mode (`palette::progressions`):
  drone-centered modal (Dorian, Phrygian, Mixolydian, Aeolian), medieval
  modal over a drone, functional (I-IV-V-I, I-vi-ii-V, ...), minor with pedal
  points (industrial), Aeolian/Dorian/Lydian loops with added ninths and
  suspensions (information). Pads are re-voiced at each chord change with
  the voicing that moves least from the previous one.

### Parts and intensity layers

| Part | Role |
|---|---|
| bed | drone (tonic and fifth, held per phrase) or voice-led pad chords |
| lead / response | the melody and its answers |
| counter | a second line under the lead (thirds; parallel fourths or fifths in early eras) |
| accompaniment | broken chords, harp arpeggios, Alberti figures, synth arpeggiator |
| bass | sustained roots (calm), root-fifth or march (tension), driving eighths or sixteenths (battle) |
| ostinato | repeated chord-tone figure (tension and battle) |
| percussion low / mid / high | per-era kits and patterns, fills into each new phrase, swells into new sections |
| brass | horn calls built from the theme head (early eras) or swells on chord changes |

Intensity is smoothed, then mapped to a level with hysteresis (calm -> tension
above 0.33, -> battle above 0.62; back down below 0.46 / 0.20 and only after
6 bars at the level). Each level has a target gain per part
(`Deck::layer_targets`); gains ramp over one bar when a layer enters and two
bars when it leaves, and new layers only start on bar lines. Battle also
raises the tempo 9 % (calm is 5 % under the palette tempo), uses denser
motif variants and busier patterns.

### Eras

| Index | Game era | Palette | Instruments and style |
|---|---|---|---|
| 0 | Founding | Founding | low drone, reed flute (filtered saw/pulse plus breath noise) in a low register, plucked lyre (Karplus-Strong), frame drum and shaker; Dorian / Phrygian / Mixolydian, 6/8 or 4/4, 66 bpm, dark |
| 1 | Bronze | Bronze | drone, brighter reed flute and lyre arpeggios, finger bells at phrase starts, bronze horn calls in battle; Mixolydian first, 74 bpm |
| 2 | Iron | Iron | hurdy-gurdy drone with rhythmic buzz, bowed fiddle (saw through formant band-passes), reed flute answers, tabor and bells; 80 bpm |
| 3 | Feudal | Medieval | hurdy-gurdy, fiddle and flute in parallel fourths (organum), harp, tabor, bells; 3/4 and 6/8 common, 84 bpm |
| 4 | Renaissance | Gunpowder | string ensemble pad, harpsichord Alberti figures, low strings, timpani and snare marches; functional harmony, 92 bpm |
| 5 | Steam | Enlightenment | as above plus horn and trumpet-like FM brass, faster (100 bpm), brighter |
| 6 | Machine | Industrial | low string pads, FM brass swells, spiccato ostinatos, hammer thuds, snare and metallic clanks; minor with pedals, 104 bpm |
| 7 | Digital | Information | analog-style pads, arpeggiated pulses, sub bass and synth bass, kick / clap / hats; the same themes on a synth lead, 112 bpm |

Menu ("Overture", 76 bpm): strings, horn and flute stating the theme, harp
arpeggios, timpani. Campaign ("Map Room", 60 bpm): slow modal strings, flute,
harp, sparse timpani and bells, mostly sparse sections and interludes.
Victory: a three-bar stinger (timpani roll and swell, the theme head in major
doubled by brass, a held tonic with bell), then calm major-mode sections.
Defeat: a heavy low stroke and the theme head inverted and slowed in
Phrygian or Aeolian, then quiet minor-mode sections.

### Transitions (no clicks)

* Scene change: the current deck fades out (3 s, 2.5 s into a match, 1.2 s
  into a stinger) while the other deck starts the new score (fade-in 2-2.5 s,
  first bar bed only; stingers start at once). If the other deck is still
  sounding its voices get a 30 ms release.
* Era change: takes effect at the next phrase boundary (at most one phrase,
  roughly 7-13 s) and starts a new Theme section in the new palette; the old
  notes ring out. The tempo glides (2.5 s time constant).
* Voice stealing (rare; 72 voices, measured peak 52) hands the stolen voice's
  last output to a 1.5 ms decaying residual, so there is no step.
* Envelopes have at least 1-2.5 ms attacks; drum noise and string excitations
  are low-passed so sample-to-sample steps stay small.

## Tuning

| What | Where |
|---|---|
| tempo, meters, modes, harmony style, instruments per part, swing, humanization, reverb amount, register, brightness, calm bass/percussion | `palette.rs` (`ERAS`, `MENU`, `CAMPAIGN`) |
| chord progressions | `palette::progressions` |
| which layers play at each level, per scene and section kind | `Deck::layer_targets` in `composer.rs` |
| level thresholds, hysteresis, tempo per level | `level_for`, `Deck::update_level`, `LEVEL_TEMPO` |
| intensity smoothing | `INTENSITY_RISE_S`, `INTENSITY_FALL_S` in `music.rs` |
| section lengths and kind weights | `Deck::new_section`, `Deck::pick_kind` |
| melody forms, cadences | `Deck::plan_phrase`; rhythm cells and walk in `theory.rs` |
| percussion patterns | `templates` in `composer.rs` ('X' accent, 'x' hit, 'o' ghost) |
| instrument timbre and level | `Voice::start` / `setup_drum` in `voice.rs` (each `lvl` is calibrated so sustained instruments sit near -19 dB RMS for one note) |
| stereo placement, reverb sends | `PART_PAN`, `PART_SEND` in `composer.rs` |
| reverb time | `Reverb::new(sample_rate, 2.6)` in `MusicPlayer::new` |
| overall level, limiter | `MASTER_GAIN`, `LIMIT`, `soft_clip` in `music.rs` |

After changing anything, render and measure:

```
cargo run --release -p sovereign-app -- --render-music /tmp/music [--seed S]
cargo test --release -p sovereign-app music
```

`--render-music` writes 60 s of every era at calm and battle intensity, the
menu, campaign, victory and defeat scores and a 3-minute walk through eras and
intensity swings as 16-bit stereo WAV files, the 3-minute score as a note list
(`sequence_3min_notes.txt`), and prints a report (`report.txt`) with peak,
RMS, DC, largest sample step, spectral centroid and band energies, era
distinctness, battle/calm ratios, determinism, loop detection and render cost.

## Verification

The tests (`crates/app/src/audio/music/tests.rs`) check: no NaN or infinity,
peak < 0.8, DC < 0.004, every scene and era audible (> -42 dBFS RMS), sample
steps < 0.3 everywhere and < 0.25 within 0.3 s of scene, era and intensity
changes, no loudness spike after a cue; bit-identical output for the same seed
with 333, 512 and 4096-frame buffers and different output for another seed;
every pair of eras at least 0.9 dB apart in octave-band spectral shape; battle
with at least 1.2x the energy below 200 Hz and more onset strength than calm
in every era; a 4-minute render whose loudness envelope and pitch-class
profile do not repeat at 10-60 s lags (while a tiled 16 s loop scores 1.0);
44.1 / 22.05 / 96 kHz output sane; mean render cost under 5 % of a 512-frame
buffer in release builds.

Measured on the 4-core Linux build container (shared with other builds),
seed 1, 60 s renders:

| Render | Peak | RMS dBFS | Centroid Hz | Largest step |
|---|---|---|---|---|
| Founding calm / battle | 0.56 / 0.76 | -22.3 / -17.9 | 353 / 529 | 0.07 / 0.13 |
| Bronze calm / battle | 0.48 / 0.76 | -21.8 / -18.4 | 455 / 637 | 0.08 / 0.17 |
| Iron calm / battle | 0.59 / 0.73 | -20.9 / -18.5 | 824 / 706 | 0.12 / 0.18 |
| Medieval calm / battle | 0.61 / 0.75 | -20.1 / -16.6 | 735 / 587 | 0.12 / 0.16 |
| Gunpowder calm / battle | 0.38 / 0.71 | -22.8 / -18.6 | 571 / 564 | 0.08 / 0.22 |
| Enlightenment calm / battle | 0.38 / 0.70 | -22.6 / -18.1 | 653 / 725 | 0.11 / 0.24 |
| Industrial calm / battle | 0.42 / 0.70 | -22.4 / -19.4 | 371 / 547 | 0.06 / 0.17 |
| Information calm / battle | 0.46 / 0.77 | -20.6 / -17.0 | 478 / 609 | 0.08 / 0.16 |
| Menu / Campaign | 0.52 / 0.42 | -21.0 / -21.9 | 536 / 464 | 0.09 / 0.09 |
| Victory / Defeat (45 s) | 0.73 / 0.54 | -21.7 / -23.4 | 697 / 615 | 0.17 / 0.11 |
| 3-minute sequence | 0.75 | -18.6 | 612 | 0.24 (0.18 within 0.5 s of its 12 cues) |

DC offset is below 0.00005 in every render. Battle versus calm, energy below
200 Hz: x1.5 to x21 depending on era; onset strength +20 % to +95 %. Minimum
pairwise era distance: 1.25 dB (octave-band shape, calm or battle). Loop check
over 10-minute fixed-setting renders: envelope autocorrelation at 10-60 s lags
at most 0.30 (Founding calm), 0.21 (Gunpowder calm), 0.02 (Information
battle); pitch-class autocorrelation at most 0.39; a tiled 16 s excerpt scores
1.00. Render cost per 512-frame buffer at 48 kHz (release build): the
heaviest case, Information battle (35 voices on average, 52 at peak), costs
2.2 % of the buffer duration on average (99th percentile 3.3 %, 99.9th 7.0 %);
Gunpowder battle 1.9 %, the menu 1.2 %. The rare larger outliers (up to ~18 %
of one buffer) come from preemption by other builds sharing this 4-core
host, not from the synthesizer: the work per block is bounded by the voice
count, and callgrind shows about 190 M instructions per second of audio for
the heaviest case, roughly 1 % of one M4 performance core.
