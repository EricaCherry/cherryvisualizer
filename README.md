# 🍒 Cherry Visualizer

**A native, open-source music visualizer where the audio plays the game.**

Open a song, pick a mode, watch the music play it. One double-clickable
executable, written in Rust — no install, no server, no assets.

![Desktop UI](docs/screenshots/ui-rust.png)

| Waveform Breakout | Beat Surfer |
|---|---|
| ![Breakout](docs/screenshots/breakout-rust.png) | ![Beat Surfer](docs/screenshots/surfer-rust.png) |
| Rail Shooter | Spectrum |
| ![Rail Shooter](docs/screenshots/railshooter-rust.png) | ![Spectrum](docs/screenshots/spectrum-rust.png) |

## Get it

**[Download the latest Windows build](https://github.com/EricaCherry/cherryvisualizer/releases/latest)**
— a single `cherry-visualizer.exe`. Or build from source:

```
cargo run --release
```

Drop an audio file on the window (mp3 · wav · flac · ogg · m4a) or use
**File → Open**. With no track loaded, a built-in demo groove plays. Video
export additionally needs [ffmpeg](https://ffmpeg.org/) on your `PATH`.

**Shortcuts:** `Space` play/pause · `Tab` next mode · `←/→` seek · `↑/↓`
volume · `R` restart · `F` fullscreen

## The modes

Tracks are **pre-analyzed at load** (a beat grid plus loudness/band curves), so
modes can choreograph around beats that haven't played yet — the music *plays*
the game, it doesn't just react. Every mode has live sliders in **Settings**.

**Game-likes**

| | |
|---|---|
| **Waveform Breakout** | No player, no paddle sprite — the live waveform IS the paddle. Beats kick the amber ball; a song slowly demolishes the wall. |
| **Beat Surfer** | An audio-driven subway run. Bass hits park chrome trains in your lane (the dodge lands exactly on the beat), treble raises hurdles to jump, mids hang gantries to slide under, and coin arcs trace the runner's own future path. |
| **Rail Shooter** | A StarFox-style rails flight. Lasers fire early by their exact travel time, so every strike lands on the beat and each volley reads as a musical phrase. |

**Visualizers**

| | |
|---|---|
| **Spectrum · Mirrored Bars · Polar Spectrum** | Log-band bars — straight, mirrored around a centre line, or wrapped into a rotating ring. |
| **Oscilloscope · Wave Ring · Phase Scope** | The raw waveform — a phosphor sweep, a breathing radial clock, or a vectorscope orbit. |
| **Spectrogram** | Scrolling time–frequency heat waterfall. |
| **Starfield · Tunnel** | Beat-warped hyperspace stars; a demoscene ring tunnel. |
| **Nebula · Galaxy · Lava Lamp · Glow Pills** | Particle bloom, spiral arms, metaballs, a lit orb cloud. |
| **Vinyl** | A spinning record whose grooves trace the live waveform. |
| **VU Meters** | Analog needles with real ~300 ms meter ballistics, red zones and peak lamps. |
| **Terrain** | The spectrum extrudes a lit, flowing mountain range. |
| **Clouds** | A nocturnal cloud deck — bass glows inside the storm, the biggest beats strike lightning. |
| **Blob · Jellyfish** | Lit organic meshes: a breathing noise-rippled sphere; a swimming medusa whose stroke fires on the bass. |

## The look

One art direction across every mode: a near-black ground, color mapped to
**energy, not index** (quiet sits in a cool body family, loud lights a single
warm hero), echo trails from a feedback buffer, and a soft vignette. It's all
**theme-driven**: the house *Dusk Encom* palette, 25 curated
[Lospec](https://lospec.com/palette-list) palettes, and a live Custom theme —
one switch re-skins every mode *and* its exports. The 3D modes are lit by a
small custom PBR shader with procedurally-baked normal/roughness maps and a
faked sky reflection for the chrome — zero image assets anywhere.

| Sunset | Ember |
|---|---|
| ![Sunset theme](docs/screenshots/theme-sunset.png) | ![Ember theme](docs/screenshots/theme-ember.png) |

## Export to video

The **Export** tab renders the current mode offscreen to a 16:9 MP4 with the
audio muxed in — 720p/1080p/1440p at 30 or 60 fps, deterministic and
frame-exact. Headless, for batch jobs and CI:

```
cherry --export out.mp4 --file song.mp3 --mode surfer --res 1080 --fps 60
```

## Under the hood

A mode is one file implementing a small `Mode` trait; it reads one `FrameCtx`
(PCM window, spectral features, the offline profile) and draws into a fixed
16:9 world, which is how the exporter can re-render anything at any
resolution. The analysis chain is a faithful port of audioMotion-analyzer's
(8192-pt FFT, per-bin smoothing, dB-windowed log bands) with ReplayGain-style
per-track calibration so quietly mastered files read like loud ones.
Full details: **[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)**. The 225-concept
mode backlog: **[docs/MODES.md](docs/MODES.md)**.

Stack: [macroquad](https://github.com/not-fl3/macroquad) ·
[egui](https://github.com/emilk/egui) · [rapier2d](https://rapier.rs) ·
[rodio](https://github.com/RustAudio/rodio) ·
[realfft](https://github.com/HEnquist/realfft) · ffmpeg.
Dev tools: `--shot`, `--export-frame`, `--bench` (see `cherry --help`).

## License

MIT.
