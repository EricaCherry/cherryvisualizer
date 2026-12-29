# 🍒 Cherry Visualizer

**A native, open-source music visualizer where the audio plays the game.**

Open a track, pick a mode and watch the music play it. Cherry runs as one
native Rust executable. All visuals and materials are generated at runtime.

## Get it

**[Download the latest Windows build](https://github.com/EricaCherry/cherryvisualizer/releases/latest)**
and launch the Windows x64 executable. To build from source, run

```
cargo run --release --locked
```

Cherry opens on a paused **Galaxy** preview. Press **Space** for the built-in
demo or use **Open audio** to choose a track. You can also drop an MP3, WAV,
FLAC, OGG or M4A onto the window. The waveform along the bottom is a seek
control. Click anywhere on it or drag to a new position.

| Shortcut | Action |
|---|---|
| Ctrl + O | Open audio |
| Space | Play or pause |
| Tab | Next mode |
| ← / → | Seek five seconds |
| ↑ / ↓ | Adjust volume |
| R | Restart |
| F / Esc | Toggle fullscreen / exit fullscreen |

## The modes

Cherry analyzes the track when you open it so games can prepare for upcoming
beats. Every mode has live controls in **Settings**.

**Games**

| Mode | What you’ll see |
|---|---|
| **Breakout** | The waveform is the paddle. Beats kick the ball into a wall of glass bricks. Seeking starts a fresh serve. |
| **Beat Surfer** | An audio-driven subway run. Bass hits park chrome trains in your lane (the dodge lands exactly on the beat), treble raises hurdles to jump, mids hang gantries to slide under, and coin arcs trace the runner's own future path. |
| **Rail Shooter** | Fly over a ringed planet in a banking interceptor. Each volley launches ahead of its target beat. |

**Visualizers**

| Mode | What you’ll see |
|---|---|
| **Spectrum · Mirrored Bars · Polar Spectrum** | Log-band bars — straight, mirrored around a centre line, or wrapped into a rotating ring. |
| **Oscilloscope · Wave Ring · Phase Scope** | The raw waveform — a phosphor sweep, a breathing radial clock, or a vectorscope orbit. |
| **Spectrogram** | Scrolling time–frequency heat waterfall. |
| **Starfield · Tunnel** | Hyperspace stars and a twisting tunnel of illuminated rings. |
| **Nebula · Galaxy · Lava Lamp · Glow Pills** | Particle bloom, spiral arms, metaballs, a lit orb cloud. |
| **Vinyl** | A spinning record whose grooves trace the live waveform. |
| **VU Meters** | Analog-style needles with adjustable response, red zones and peak lamps. |
| **Terrain** | The spectrum extrudes a lit, flowing mountain range. |
| **Clouds** | A nocturnal cloud deck — bass glows inside the storm, the biggest beats strike lightning. |
| **Blob · Jellyfish** | A rippling sphere and a swimming jellyfish that pulses with the bass. |

## The look

The **Cherry Ice** theme pairs cyan highlights with a cherry-pink accent.
Switch palettes above the scene or create your own in **Settings**. Themes
apply to all 23 modes and their exports. The theme library includes
[Lospec](https://lospec.com/palette-list) palettes.

The games share metallic and roughness materials, procedural surfaces and
reflections. Other modes use effects tailored to their subject, from the
spiral dust lanes in Galaxy to the shifting clouds in a moonlit storm.
Bloom and feedback trails are applied separately so glows stay controlled.

## Export to video

Choose **Export** to render a 16:9 MP4 at 720p, 1080p or 1440p and 30 or
60 fps. Stereo tracks retain both channels. Install [FFmpeg](https://ffmpeg.org/)
on your `PATH` for video export. The command line also supports batch renders
on a machine with a graphics context.

```
cherry-visualizer --export out.mp4 --file song.mp3 --mode surfer --res 1080 --fps 60
```

## Under the hood

Playback follows the audio player's clock. Two Hann-windowed FFTs measure
bass and upper frequencies at different time resolutions. The spectrum
combines left and right channel power before converting it to decibels.
The offline profile detects onsets and supplies the timing for the games.

Read the [architecture guide](docs/ARCHITECTURE.md) or browse the
[mode backlog](docs/MODES.md). The [archived screenshots](docs/screenshots/)
show the interface before the v0.3.0 redesign.

Stack: [macroquad](https://github.com/not-fl3/macroquad) ·
[egui](https://github.com/emilk/egui) · [rapier2d](https://rapier.rs) ·
[rodio](https://github.com/RustAudio/rodio) ·
[realfft](https://github.com/HEnquist/realfft) · ffmpeg.
Dev tools: `--shot`, `--export-frame`, `--bench` (see `cherry-visualizer --help`).

## License

MIT.
