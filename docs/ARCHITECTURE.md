# Cherry — Architecture

Native Rust, one binary. [macroquad](https://github.com/not-fl3/macroquad)
owns the window and all 2D/3D drawing, [egui](https://github.com/emilk/egui)
draws the desktop chrome on top, [rodio](https://github.com/RustAudio/rodio)
decodes and plays audio, [realfft](https://github.com/HEnquist/realfft) powers
the spectrum, [rapier2d](https://rapier.rs) runs Breakout's physics, and
ffmpeg (an external process) encodes video exports.

## Offline-first audio

The design that makes "the music plays the game" exact rather than reactive:

- **`track.rs`** decodes the whole file to mono PCM and pre-analyzes it once:
  a beat grid (timestamps + strengths from low-passed energy peaks) and
  bass/mid/treble/loudness curves at ~12 ms hops. Modes can therefore place
  things at *future* beats — a train arrives exactly on its hit. A
  ReplayGain-style constant (`analysis_gain`, from the 95th-percentile
  non-silent hop RMS) scales the *visual* signal path only, so quietly
  mastered files read like commercial masters; playback and export audio use
  the raw PCM.
- **`analysis.rs`** produces per-frame `Features` (32 log-spaced bands,
  bass/mid/treble, rms) with audioMotion-analyzer's exact pipeline: 8192-pt
  Hann FFT → one EMA per bin on linear magnitude (smoothing 0.5) → each band
  = max bin → dB → fixed −85..−25 dB window. Beats are *not* detected here —
  they come from the offline grid.

## The mode contract

**`modes/mod.rs`** defines the whole plugin surface:

```rust
trait Mode {
    fn reset(&mut self, track: &Track);   // precompute choreography
    fn update(&mut self, ctx: &FrameCtx); // advance state (skipped when paused)
    fn draw(&self, ctx: &FrameCtx);       // immediate-mode drawing
    // + name/about/category, params()/set_param() (live Settings sliders),
    //   trail() (feedback strength), own_background() (3D modes)
}
```

`FrameCtx` carries the PCM window at the playhead, the `Features`, the whole
`Track` (with its profile), time and dt. 2D modes draw through `view::View`
in a fixed 16:9 world — never pixels — so any mode renders at any resolution.
Adding a mode = one file in `src/modes/`, a `pub mod` line, and one entry in
the `MODES` array in `main.rs`.

## Look and post-processing

- **`style.rs`** is the single visual language: eight palette *roles* (dark
  ground pair, cool body pair, warm hero pair, cream highlight, warm shadow)
  filled by the active theme (house palette + 25 Lospec palettes + Custom;
  `from_colors` maps any 3–48 color set onto the roles). Color is mapped to
  **energy via `grade(t)`**, never to element index. Also here: the graded
  backdrop, the vignette `finish()`, and `glow_core` for a mode's single hero.
- **`postfx.rs`** gives 2D modes echo trails: a persistent feedback buffer
  decays toward the backdrop by `Mode::trail()` each frame before the fresh
  frame draws over it. 3D modes (`own_background()`) are drawn direct.
- **`material3d.rs`** lights the 3D modes: a world-space Cook-Torrance GGX
  material with procedurally-baked normal + roughness/metalness map pairs
  (Panel, Ribbon, Rock, Chrome), a fresnel rim, a beat emissive, in-shader
  fog, and a faked environment reflection (graded sky + sun streak along the
  reflected ray) that only polished metals pick up — the Surfer's chrome.
  Maps are neutral and tinted by the theme-graded vertex color, so a theme
  switch re-skins lit surfaces for free.

## Game-mode choreography

`modes/course.rs` turns the profile into typed, distance-spaced events for
the Rail Shooter: each beat is classified by its spectral character, snapped
to the half-beat tempo grid, then a **min-gap sweep in distance** guarantees
event windows never overlap. Beat Surfer has its own lane planner in
`surfer.rs` — same min-gap idea plus a lane-occupancy ledger, so a dodge is
never scheduled into a parked train (blocked events demote to jumps). In
both, world speed integrates the loudness curve into a distance LUT, so
events live in metres and land frame-exact on their beats.

## Export

**`export.rs`** re-renders a *fresh* instance of the selected mode into an
offscreen target at the export resolution on a deterministic clock
(`t = i/fps`), streams raw RGBA to ffmpeg (libx264 + aac, `-vf vflip` —
GL readback is bottom-up) through a bounded channel on a writer thread, and
muxes audio from a temp WAV. The same path drives the Export tab, the
`--export` CLI, and the `--export-frame` dev tool.

## macroquad gotchas (hard-won)

- `render_target()` has **no depth buffer** — a self-occluding 3D mesh drawn
  offscreen resolves in painter's order and shows its own far side. Use
  `render_target_ex(.., RenderTargetParams { depth: true, .. })`
  (see `export.rs::depth_target`).
- Default draw-call buffers clamp at 10 k vertices / 5 k indices; big meshes
  need `Conf::draw_call_{vertex,index}_capacity` raised
  (`main.rs::window_conf`).
- A custom material bypasses macroquad's depth flag — set
  `depth_test`/`depth_write` in its `PipelineParams` — and receives only
  `Model`/`Projection`, so lighting is done in world space with the camera
  passed as a uniform. Always `gl_use_default_material()` before 2D/egui.
- `Texture2D::from_rgba8` hardcodes clamp wrap; set `TextureWrap::Repeat`
  through miniquad for tiling maps.

## Source map

```
src/
  main.rs        app loop, mode registry, egui UI (menu/tabs/transport), CLI
  audio.rs       playback + master clock (plain dt accumulator), volume, seek
  track.rs       decode → PCM + offline profile (beats, curves, calibration)
  analysis.rs    per-frame FFT features (audioMotion pipeline)   [unit tests]
  view.rs        16:9 world → letterboxed viewport + offscreen plumbing
  style.rs       themes/palette, energy grade, backdrop, vignette, glow
  postfx.rs      feedback echo-trail pipeline
  material3d.rs  custom PBR material + baked normal/material maps
  export.rs      offscreen render → ffmpeg MP4 (+ audio mux)
  config.rs      settings persistence (%APPDATA%, key=value)     [unit tests]
  modes/         one file per mode + mod.rs (trait) + course.rs (generator)
```

Dev tools: `--shot <mode|ui>` (headless PNG), `--export-frame <mode>` (one
clean 1080p frame through the exporter), `--bench [mode]` (per-mode
update/draw timings), `--gen-wav` (test fixture). `cargo test` covers the
analysis/calibration math and config parsing.
