# Cherry — Architecture

Native Rust, one binary. [macroquad](https://github.com/not-fl3/macroquad)
owns the window and all 2D/3D drawing, [egui](https://github.com/emilk/egui)
draws the desktop chrome on top, [rodio](https://github.com/RustAudio/rodio)
decodes and plays audio, [realfft](https://github.com/HEnquist/realfft) powers
the spectrum, [rapier2d](https://rapier.rs) runs Breakout's physics, and
ffmpeg (an external process) encodes video exports.

## Offline-first audio

- `track.rs` keeps the original stereo samples for playback, export and phase
  display. It builds a mono analysis signal for waveform and offline features.
  For stereo tracks with substantial cancellation across the whole file, it
  uses the left channel for that signal. Inputs with more than two channels
  are downmixed to mono.
- The offline profile uses approximately 10 ms hops. A low-frequency attack
  must rise above recent energy and a slower baseline to register. Events
  are separated by at least 200 ms. This is an onset heuristic, so soft
  percussion or tracks with little bass can produce sparse choreography.
  The 95th percentile of non-silent hop RMS controls a fixed visual gain
  capped at 8×. Playback and exported audio keep their original levels.
- `audio.rs` reads the active rodio player's position. Device-free playback
  uses elapsed time. Capture and export use fixed steps. Seeks, loops and
  track changes clear analyzer history and feedback.
- `analysis.rs` centers an 8192-sample Hann FFT and a 2048-sample Hann FFT
  at the playhead, padding the track edges with silence. The longer window
  handles low bands starting below 450 Hz. The shorter one supplies upper
  bands and the broad bass, mid and treble controls. Stereo power is averaged
  before dB conversion, including during anti-phase passages. The 32 log
  bands use fractional bin overlap, a −72 to −8 dB display range and attack
  and release times of 16 and 105 ms.

## The mode contract

`modes/mod.rs` defines the interface for all modes.

```rust
trait Mode {
    fn reset(&mut self, track: &Track);   // precompute choreography
    fn update(&mut self, ctx: &FrameCtx); // advance state (also refreshes paused previews)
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

- `ui.rs` reserves a 16:9 viewport between the desktop controls. It draws the
  mode picker, settings, library, export controls and waveform transport.
- `style.rs` maps theme colors to eight shared palette roles. `atmosphere.rs`
  and its shader build procedural skies, star fields, plasma and liquid.
- `postfx.rs` draws every mode into a depth-enabled scene target. A 2D mode
  can opt into trails whose decay scales with elapsed time. Two smaller
  textures collect bright regions for the near and wide bloom passes. The
  final composite adds bloom, vignette and dither outside the feedback loop.
- `material3d.rs` and `material3d/brdf.glsl` implement linear-light GGX shading,
  correlated Smith visibility, Schlick Fresnel and approximate environment
  reflections. Each surface has its own material binding to keep queued draws
  from switching maps. Breakout uses analytic normals on its glass blocks.

## Game choreography

`modes/course.rs` integrates the loudness curve into distance along a course.
Events retain the timing of their measured onsets. Distance constraints keep
animation windows apart. Beat Surfer checks lane occupancy before placing
trains. Rail Shooter schedules volleys using projectile travel time. Both
modes discard expired events on a seek. Breakout starts a fresh serve and
resamples the paddle at the new playhead.

## Export

**`export.rs`** re-renders a *fresh* instance of the selected mode into an
offscreen target at the export resolution on a deterministic clock
(`t = i/fps`), streams raw RGBA to ffmpeg (libx264 + aac, `-vf vflip` —
GL readback is bottom-up) through a bounded channel on a writer thread, and
muxes audio from a temporary WAV. Each job reserves a unique directory beside
the destination. Only a successful encode replaces the requested file.
The Export panel and `--export` use the same writer. The `--export-frame` tool
renders the same scene pipeline to PNG without launching FFmpeg.

## macroquad gotchas (hard-won)

- `render_target()` has **no depth buffer** — a self-occluding 3D mesh drawn
  offscreen resolves in painter's order and shows its own far side. Use
  `render_target_ex(.., RenderTargetParams { depth: true, .. })`
  (see `postfx.rs::PostFx::new`).
- Default draw-call buffers clamp at 10 k vertices / 5 k indices; big meshes
  need `Conf::draw_call_{vertex,index}_capacity` raised
  (`main.rs::window_conf`).
- A custom material bypasses macroquad's depth flag — set
  `depth_test`/`depth_write` in its `PipelineParams` — and receives only
  `Model`/`Projection`, so lighting is done in world space with the camera
  passed as a uniform. Always `gl_use_default_material()` before 2D/egui.
- `Texture2D::from_rgba8` hardcodes clamp wrap; set `TextureWrap::Repeat`
  through miniquad for tiling maps.

## Development checks

Run `cargo test --locked --release` to exercise audio analysis, settings,
game timing, seeking, keyboard focus and export file handling. Run
`cargo clippy --locked --release --all-targets -- -D warnings` for lint checks.

Use `--shot ui` or `--shot <mode>` for a PNG capture, `--export-frame <mode>`
for a single frame from the export pipeline, and `--gen-wav <path>` for a test
fixture. The `--bench` command times CPU update and draw submission. These
timings exclude GPU completion, display refresh and movie encoding.
