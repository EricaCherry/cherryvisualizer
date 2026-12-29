//! Cherry Visualizer — a native, modular music visualizer with a desktop UI.
//!
//! The desktop controls reserve a dedicated 16:9 stage for the same renderer
//! used for video, still captures and interactive playback. See --help.

// DSP/draw loops here index several arrays in lockstep; the iterator+zip
// rewrites this lint suggests read worse than the indices.
#![allow(clippy::needless_range_loop)]

mod analysis;
mod atmosphere;
mod audio;
mod config;
mod export;
mod material3d;
mod modes;
mod postfx;
mod style;
mod track;
mod ui;
mod view;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use macroquad::prelude::*;

use analysis::{Analyser, FFT_LEN, features_at, waveform};
use audio::AudioEngine;
use export::{ExportSettings, Exporter};
use modes::blob::Blob;
use modes::breakout::Breakout;
use modes::clouds::Clouds;
use modes::galaxy::Galaxy;
use modes::jelly::Jelly;
use modes::lava::Lava;
use modes::mirror::Mirror;
use modes::nebula::Nebula;
use modes::phase::PhaseScope;
use modes::pills::Pills;
use modes::radial::Radial;
use modes::railshooter::RailShooter;
use modes::ring::RingFire;
use modes::scope::Scope;
use modes::spectrogram::Spectrogram;
use modes::spectrum::Spectrum;
use modes::starfield::Starfield;
use modes::surfer::Surfer;
use modes::terrain::Terrain;
use modes::tunnel::Tunnel;
use modes::vinyl::Vinyl;
use modes::vu::VuMeters;
use modes::wavering::WaveRing;
use modes::{Category, FrameCtx, Mode, Param, ParamKind};
use postfx::PostFx;
use track::Track;

const SHOT_FRAMES: u32 = 180;

/// The mode registry — the single source of truth for the picker, the factory,
/// and `MODE_COUNT`. Add a mode here (plus its `mod` line) and it appears
/// everywhere; nothing else to keep in sync.
const MODES: [fn() -> Box<dyn Mode>; 23] = [
    || Box::new(Breakout::new()),
    || Box::new(Galaxy::new()),
    || Box::new(Spectrum::new()),
    || Box::new(Scope::new()),
    || Box::new(Spectrogram::new()),
    || Box::new(Starfield::new()),
    || Box::new(Tunnel::new()),
    || Box::new(Radial::new()),
    || Box::new(Nebula::new()),
    || Box::new(Vinyl::new()),
    || Box::new(Mirror::new()),
    || Box::new(RingFire::new()),
    || Box::new(Lava::new()),
    || Box::new(Pills::new()),
    || Box::new(Terrain::new()),
    || Box::new(Surfer::new()),
    || Box::new(RailShooter::new()),
    || Box::new(WaveRing::new()),
    || Box::new(PhaseScope::new()),
    || Box::new(VuMeters::new()),
    || Box::new(Clouds::new()),
    || Box::new(Blob::new()),
    || Box::new(Jelly::new()),
];
const MODE_COUNT: usize = MODES.len();

/// Picker groups, in display order: the game-likes lead, then the traditional
/// visualizers. Shared by the Modes tab AND Tab-key cycling so the keyboard
/// walks the exact sequence the sidebar shows.
const GROUPS: [(Category, &str); 2] = [
    (Category::Game, "Games"),
    (Category::Visualizer, "Visualizers"),
];

/// The mode after `sel` in the picker's DISPLAYED order (groups first, registry
/// order within each group).
fn next_mode(modes: &[Box<dyn Mode>], sel: usize) -> usize {
    let order: Vec<usize> = GROUPS
        .iter()
        .flat_map(|(c, _)| (0..modes.len()).filter(move |&i| modes[i].category() == *c))
        .collect();
    let pos = order.iter().position(|&i| i == sel).unwrap_or(0);
    order[(pos + 1) % order.len().max(1)]
}

/// Build a fresh instance of mode `i` (clamped). Used both to populate the live
/// picker and to give the exporter its own untouched copy of the selected mode.
fn make_mode(i: usize) -> Box<dyn Mode> {
    MODES[i.min(MODE_COUNT - 1)]()
}

/// Map a resolution shorthand (720/1080/1440/2160) + fps to export settings.
fn settings_from(res: u32, fps: u32) -> ExportSettings {
    let (width, height) = match res {
        720 => (1280, 720),
        1440 => (2560, 1440),
        2160 => (3840, 2160),
        _ => (1920, 1080),
    };
    ExportSettings { width, height, fps }
}

/// The settings as they stand RIGHT NOW. Every save path — the debounce,
/// File→Quit, the window-close request — snapshots through here, so no change
/// is ever newer than the file (saving the last-written `cfg` would silently
/// drop anything younger than the debounce tick).
fn live_cfg(cfg: &config::Config, audio: &AudioEngine, ui: &UiState) -> config::Config {
    config::Config {
        theme: style::current_theme(),
        volume: audio.volume(),
        sidebar: ui.sidebar,
        export_res: ui.export_res,
        export_fps: ui.export_fps,
        custom: ui.custom_anchors,
        recent: cfg.recent.clone(),
    }
}

/// Install the four custom-theme anchor colors as the Custom palette.
fn apply_custom(a: [[u8; 3]; 4]) {
    let col = |c: [u8; 3]| {
        Color::new(
            c[0] as f32 / 255.0,
            c[1] as f32 / 255.0,
            c[2] as f32 / 255.0,
            1.0,
        )
    };
    style::set_custom(style::palette_from_anchors(
        col(a[0]),
        col(a[1]),
        col(a[2]),
        col(a[3]),
    ));
}

fn window_conf() -> macroquad::conf::Conf {
    macroquad::conf::Conf {
        miniquad_conf: Conf {
            window_title: "Cherry Visualizer".to_owned(),
            window_width: 1320,
            window_height: 760,
            window_resizable: true,
            sample_count: 4,
            icon: Some(cherry_icon()),
            ..Default::default()
        },
        // The heightfield ground (Terrain / Rail Shooter) is one ~21k-index
        // mesh; macroquad's defaults (10k verts / 5k indices) silently CLAMP
        // anything bigger — dropped triangles and a per-frame console warning.
        draw_call_vertex_capacity: 32_768,
        draw_call_index_capacity: 65_536,
        ..Default::default()
    }
}

/// The taskbar/alt-tab icon, painted procedurally (no asset): the same
/// cherry and pearl mark used in the desktop header.
fn cherry_icon() -> miniquad::conf::Icon {
    fn draw(s: usize) -> Vec<u8> {
        let mut px = vec![0u8; s * s * 4];
        let cherries = [(0.34f32, 0.66f32), (0.68, 0.72)];
        let (top_x, top_y) = (0.55f32, 0.10f32);
        let aa = 1.2 / s as f32; // one-ish pixel of edge smoothing
        let cov = |d: f32, r: f32| ((r - d) / aa).clamp(0.0, 1.0);
        // distance from p to the segment a-b (the stems)
        let seg = |px_: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| {
            let (dx, dy) = (bx - ax, by - ay);
            let t = (((px_ - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            ((px_ - ax - dx * t).powi(2) + (py - ay - dy * t).powi(2)).sqrt()
        };
        for y in 0..s {
            for x in 0..s {
                let (u, v) = ((x as f32 + 0.5) / s as f32, (y as f32 + 0.5) / s as f32);
                let mut c = [0.0f32; 4]; // premult-ish working color
                let mut put = |col: [f32; 3], a: f32| {
                    if a > 0.0 {
                        let na = a + c[3] * (1.0 - a);
                        for i in 0..3 {
                            c[i] = (col[i] * a + c[i] * c[3] * (1.0 - a)) / na.max(1e-6);
                        }
                        c[3] = na;
                    }
                };
                // stems first (cherries overlap them at the join)
                for (cx, cy) in cherries {
                    let d = seg(u, v, top_x, top_y, cx, cy - 0.16);
                    put([0.91, 0.90, 0.98], cov(d, 0.05));
                }
                // leaf at the stem top
                let dl =
                    ((u - top_x - 0.09).powi(2) * 3.2 + (v - top_y - 0.03).powi(2) * 8.0).sqrt();
                put([1., 0.35, 0.55], cov(dl, 0.16));
                for (cx, cy) in cherries {
                    let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt();
                    // body shaded darker toward the lower right
                    let shade = 1.0 - ((u - cx) + (v - cy) + 0.1).clamp(0.0, 0.4) * 0.54;
                    put([shade, 0.25 * shade, 0.48 * shade], cov(d, 0.21));
                    // cream specular, offset to the key light
                    let ds = ((u - cx + 0.07).powi(2) + (v - cy + 0.08).powi(2)).sqrt();
                    put([0.93, 0.89, 0.81], cov(ds, 0.055));
                }
                let i = (y * s + x) * 4;
                for k in 0..3 {
                    px[i + k] = (c[k] * 255.0) as u8;
                }
                px[i + 3] = (c[3] * 255.0) as u8;
            }
        }
        px
    }
    let mut icon = miniquad::conf::Icon {
        small: [0; 16 * 16 * 4],
        medium: [0; 32 * 32 * 4],
        big: [0; 64 * 64 * 4],
    };
    icon.small.copy_from_slice(&draw(16));
    icon.medium.copy_from_slice(&draw(32));
    icon.big.copy_from_slice(&draw(64));
    icon
}

#[derive(Default)]
struct Args {
    shot: Option<String>,
    file: Option<PathBuf>,
    gen_wav: Option<PathBuf>,
    /// `--export <out.mp4>`: render the selected mode to a video and exit.
    export: Option<PathBuf>,
    /// `--export-frame <mode>`: dump a single PNG of the mode and exit (dev).
    export_frame: Option<String>,
    /// `--bench [mode]`: time update+draw per mode headless, print a table, exit.
    bench: Option<String>,
    /// `--mode <tag>`: start on (or export) the mode whose name contains <tag>.
    mode: Option<String>,
    theme: Option<usize>,
    res: Option<u32>,
    fps: Option<u32>,
}

fn parse_args() -> Args {
    let mut out = Args::default();
    let mut it = std::env::args().skip(1).peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--shot" => {
                let mode = it.peek().filter(|v| !v.starts_with("--")).cloned();
                if mode.is_some() {
                    it.next();
                }
                out.shot = Some(mode.unwrap_or_else(|| "breakout".into()));
            }
            "--file" => out.file = it.next().map(PathBuf::from),
            "--gen-wav" => out.gen_wav = it.next().map(PathBuf::from),
            "--export" => out.export = it.next().map(PathBuf::from),
            "--export-frame" => {
                let mode = it.peek().filter(|v| !v.starts_with("--")).cloned();
                if mode.is_some() {
                    it.next();
                }
                out.export_frame = Some(mode.unwrap_or_else(|| "breakout".into()));
            }
            "--bench" => {
                let mode = it.peek().filter(|v| !v.starts_with("--")).cloned();
                if mode.is_some() {
                    it.next();
                }
                out.bench = Some(mode.unwrap_or_default());
            }
            "--mode" => {
                let m = it.peek().filter(|v| !v.starts_with("--")).cloned();
                if m.is_some() {
                    it.next();
                }
                out.mode = m;
            }
            "--theme" => out.theme = it.next().and_then(|v| v.parse().ok()),
            "--res" => out.res = it.next().and_then(|v| v.parse().ok()),
            "--fps" => out.fps = it.next().and_then(|v| v.parse().ok()),
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            other if other.starts_with('-') => {
                eprintln!("cherry: unknown flag '{other}' (try --help)");
            }
            _ => {}
        }
    }
    out
}

fn print_help() {
    println!(
        "Cherry Visualizer v{} — a native music visualizer where the audio plays the game.\n",
        env!("CARGO_PKG_VERSION")
    );
    println!("USAGE:\n  cherry-visualizer [--file <audio>]            launch the desktop app\n");
    println!("OPTIONS:");
    println!("  --file <path>            open an audio file (mp3/wav/flac/ogg/m4a)");
    println!("  --mode <tag>             start on the mode whose name contains <tag>");
    println!("  --export <out.mp4>       render the selected mode to a video, then exit");
    println!("  --export-frame <mode>    dump one PNG of <mode>, then exit");
    println!("  --bench [mode]           time update+draw per mode, print a table, exit");
    println!("  --shot <mode|ui>         render a headless PNG (dev), then exit");
    println!("  --gen-wav <path>         write a small test WAV, then exit");
    println!("  --theme <index>          color theme by index (0 = Cherry Ice)");
    println!("  --res <720|1080|1440>    export/preview resolution (default 1080)");
    println!("  --fps <30|60>            export/preview frame rate (default 60)");
    println!("  --help, -h               show this help");
    println!("\nModes: breakout, surfer, rail shooter, spectrum, oscilloscope, spectrogram,");
    println!("       starfield, tunnel, polar, nebula, vinyl, mirror, ring, galaxy, lava,");
    println!("       pills, terrain, wave ring, phase, vu, clouds, blob, jellyfish");
}

enum LoadResult {
    Loaded(Track, PathBuf),
    Cancelled,
    Failed(String),
}

struct LoadJob {
    rx: Receiver<LoadResult>,
}

/// Open the native file dialog AND decode on one background thread, so the
/// window keeps rendering the whole time (no freeze while the dialog is up).
fn spawn_open() -> LoadJob {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let result = match rfd::FileDialog::new()
            .add_filter("Audio", &AUDIO_EXTS)
            .set_title("Open audio file")
            .pick_file()
        {
            None => LoadResult::Cancelled,
            Some(p) => decode(p),
        };
        let _ = tx.send(result);
    });
    LoadJob { rx }
}

/// Decode a known path (recent-file click, drag-and-drop) on a background
/// thread — same contract as [`spawn_open`], no dialog.
fn spawn_load(path: PathBuf) -> LoadJob {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(decode(path));
    });
    LoadJob { rx }
}

fn decode(p: PathBuf) -> LoadResult {
    match Track::from_file(&p) {
        Ok(t) => LoadResult::Loaded(t, p),
        Err(e) => LoadResult::Failed(e),
    }
}

const AUDIO_EXTS: [&str; 5] = ["mp3", "wav", "flac", "ogg", "m4a"];

fn is_audio(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str()))
}

/// Open the native "save as" dialog on a background thread; the channel yields
/// the chosen path (or None if cancelled).
fn spawn_save() -> Receiver<Option<PathBuf>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let p = rfd::FileDialog::new()
            .add_filter("MP4 video", &["mp4"])
            .set_file_name("cherry.mp4")
            .set_title("Export video")
            .save_file();
        let _ = tx.send(p);
    });
    rx
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Modes,
    Settings,
    Library,
    Export,
}

/// What the UI asks the app to do (applied after the egui pass).
enum Action {
    OpenFile,
    /// Load a specific file (recent-list click / drag-and-drop).
    OpenPath(PathBuf),
    Quit,
    ToggleFullscreen,
    ShowAbout,
    SelectMode(usize),
    SetParam(&'static str, f32),
    TogglePause,
    Seek(f32),
    SetVolume(f32),
    RestartMode,
    SetTheme(usize),
    /// Custom-theme anchors: background, body, hero, highlight (sRGB).
    SetCustom([[u8; 3]; 4]),
    StartExport(ExportSettings),
    CancelExport,
}

/// Read-only snapshot handed to the UI builder.
struct UiData {
    track_name: String,
    pos: f32,
    dur: f32,
    paused: bool,
    volume: f32,
    fps: i32,
    modes: Vec<(&'static str, &'static str, Category)>,
    sel: usize,
    audio_available: bool,
    params: Vec<Param>,
    themes: Vec<&'static str>,
    theme: usize,
    loading: bool,
    exporting: bool,
    export_progress: f32,
    export_status: String,
    /// Recently opened files, newest first.
    recent: Vec<PathBuf>,
}

/// UI-owned state that persists across frames.
struct UiState {
    tab: Tab,
    viewport: Rect,
    muted_volume: f32,
    about_open: bool,
    sidebar: bool,
    export_res: u32,
    export_fps: u32,
    /// Custom-theme anchor colors (background, body, hero, highlight), sRGB.
    custom_anchors: [[u8; 3]; 4],
    /// A transient top-of-screen toast (message, seconds left) for errors that
    /// would otherwise only hit stderr (file-open / export failures).
    banner: Option<(String, f32)>,
}

fn fmt_time(s: f32) -> String {
    let s = s.max(0.0);
    format!("{}:{:02}", (s / 60.0) as u32, (s % 60.0) as u32)
}

/// Force full alpha on a captured frame before saving a PNG. The feedback
/// composite leaves the frame's alpha < 1 (harmless on screen and in the MP4,
/// which ignore alpha) but it reads as washed-out when a PNG is viewed over
/// white. Saved screenshots should be opaque.
fn opaque(mut img: Image) -> Image {
    for px in img.bytes.chunks_mut(4) {
        px[3] = 255;
    }
    img
}

#[macroquad::main(window_conf)]
async fn main() {
    let args = parse_args();

    if let Some(path) = &args.gen_wav {
        match track::write_test_wav(path) {
            Ok(()) => println!("wrote {}", path.display()),
            Err(e) => eprintln!("failed to write {}: {e}", path.display()),
        }
        std::process::exit(0);
    }

    let headless = args.shot.is_some();
    let ui_shot = args.shot.as_deref() == Some("ui"); // capture the UI for dev verification
    let cli_export = args.export.is_some() || args.export_frame.is_some() || args.bench.is_some();
    let mut audio = AudioEngine::new(!(headless || cli_export));
    let mut analyser = Analyser::new(FFT_LEN);
    let mut modes: Vec<Box<dyn Mode>> = (0..MODE_COUNT).map(make_mode).collect();
    let tag = args
        .shot
        .as_ref()
        .filter(|s| s.as_str() != "ui")
        .or(args.export_frame.as_ref())
        .or(args.mode.as_ref());
    let mut sel = if let Some(tag) = tag {
        let tag = tag.to_lowercase();
        modes
            .iter()
            .position(|m| m.name().eq_ignore_ascii_case(&tag))
            .or_else(|| {
                modes
                    .iter()
                    .position(|m| m.name().to_lowercase().contains(&tag))
            })
            .unwrap_or_else(|| {
                eprintln!("Unknown mode '{tag}'. See --help.");
                std::process::exit(2)
            })
    } else {
        modes.iter().position(|m| m.name() == "Galaxy").unwrap_or(0)
    };

    // Persisted settings (theme/volume/chrome/recents). Interactive runs and
    // real --export renders read them (the video should match what the user
    // sees); the dev capture paths (--shot/--export-frame/--bench) ignore them
    // entirely so captures are reproducible across machines. Only interactive
    // runs ever write.
    let dev_capture = headless || args.export_frame.is_some() || args.bench.is_some();
    let mut cfg = if dev_capture {
        config::Config::default()
    } else {
        config::load()
    };
    let persist = !(headless || cli_export);
    audio.set_volume(cfg.volume);
    apply_custom(cfg.custom);

    if let Some(f) = &args.file {
        if let Err(e) = audio.load_file(f) {
            eprintln!("could not load {}: {e}", f.display());
            std::process::exit(1);
        } else if persist {
            cfg.touch_recent(f);
            config::save(&cfg);
        }
    }
    for m in modes.iter_mut() {
        m.reset(audio.track());
    }

    // A still preview on launch, without playing audio until requested.
    if persist && args.file.is_none() {
        audio.set_paused(true);
    }

    // Theme: the CLI flag wins; otherwise the persisted choice (which is the
    // default for dev captures, per above).
    match (args.theme, dev_capture) {
        (Some(t), _) => style::set_theme(t),
        (None, false) => style::set_theme(cfg.theme),
        (None, true) => {}
    }

    let export_settings = settings_from(
        args.res.unwrap_or(1080),
        args.fps.unwrap_or(60).clamp(1, 120),
    );

    let mut window = vec![0.0f32; FFT_LEN];
    let mut last_t = -1.0 / 60.0;
    let mut refresh = true;
    let mut resume_after_export = false;
    let mut frame = 0u32;
    let mut fullscreen = false;
    let mut loading: Option<LoadJob> = None;
    // Interactive export state.
    let mut exporter: Option<Exporter> = None;
    let mut save_dialog: Option<Receiver<Option<PathBuf>>> = None;
    let mut pending_settings: Option<ExportSettings> = None;
    let mut export_status = String::new();
    // Headless CLI export (created lazily on the first frame so GL is ready).
    let mut cli_exporter: Option<Exporter> = None;
    let mut last_progress = 0;
    // The "alive" feedback pipeline (lazily sized to the window).
    let mut postfx: Option<PostFx> = None;
    // Settings are persisted on a ~1s debounce (volume drags coalesce).
    let mut cfg_timer = 0.0f32;
    let mut ui = UiState {
        tab: Tab::Modes,
        viewport: Rect::default(),
        muted_volume: 0.85,
        about_open: false,
        sidebar: cfg.sidebar,
        export_res: cfg.export_res,
        export_fps: cfg.export_fps,
        custom_anchors: cfg.custom,
        banner: None,
    };
    if persist {
        // Intercept the window's X / Alt+F4 so settings can be saved first
        // (handled at the top of the frame loop).
        prevent_quit();
    }

    // ---- headless CLI: per-mode CPU cost of update()+draw() ----------------
    if let Some(tag) = args.bench.clone() {
        let which: Vec<usize> = if tag.is_empty() {
            (0..modes.len()).collect()
        } else {
            modes
                .iter()
                .position(|m| m.name().to_lowercase().contains(&tag))
                .map(|i| vec![i])
                .unwrap_or_else(|| (0..modes.len()).collect())
        };
        let frames = 400u32;
        let warmup = 30u32;
        let dt = 1.0 / 60.0;
        println!(
            "{:<14}{:>10}{:>10}{:>10}{:>9}",
            "mode", "upd ms", "draw ms", "p95 ms", "est fps"
        );
        for &mi in &which {
            analyser.reset();
            modes[mi].reset(audio.track());
            let mut upd_sum = 0.0f64;
            let mut draws: Vec<f64> = Vec::with_capacity(frames as usize);
            for f in 0..frames + warmup {
                let t = f as f32 * dt;
                let feat = features_at(
                    &mut analyser,
                    audio.track(),
                    &mut window,
                    t,
                    (t - dt).max(0.0),
                    dt,
                );
                let ctx = FrameCtx {
                    wave: waveform(&window),
                    feat: &feat,
                    track: audio.track(),
                    time: t,
                    dt,
                };
                let t0 = std::time::Instant::now();
                modes[mi].update(&ctx);
                let t1 = std::time::Instant::now();
                modes[mi].draw(&ctx);
                let t2 = std::time::Instant::now();
                if f >= warmup {
                    upd_sum += (t1 - t0).as_secs_f64() * 1000.0;
                    draws.push((t2 - t1).as_secs_f64() * 1000.0);
                }
                next_frame().await;
            }
            let n = draws.len().max(1) as f64;
            let upd_m = upd_sum / n;
            let draw_m = draws.iter().sum::<f64>() / n;
            draws.sort_by(|a, b| a.total_cmp(b));
            let p95 = draws
                .get(((draws.len() as f64 * 0.95) as usize).min(draws.len().saturating_sub(1)))
                .copied()
                .unwrap_or(0.0);
            let total = (upd_m + draw_m).max(1e-3);
            println!(
                "{:<14}{:>10.3}{:>10.3}{:>10.3}{:>9.0}",
                modes[mi].name(),
                upd_m,
                draw_m,
                p95,
                1000.0 / total
            );
        }
        std::process::exit(0);
    }

    loop {
        let dt = if headless {
            1.0 / 60.0
        } else {
            get_frame_time().min(0.05)
        };

        // With prevent_quit() armed, closing the window surfaces here instead
        // of killing the process — save the live settings, then really quit.
        if persist && is_quit_requested() {
            if let Some(e) = exporter.take() {
                e.cancel();
            }
            config::save(&live_cfg(&cfg, &audio, &ui));
            std::process::exit(0);
        }

        // ---- headless CLI: one-shot PNG of a single frame (dev orientation) --
        if args.export_frame.is_some() {
            let frame = std::env::var("CHERRY_FRAME")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(300);
            let img = export::render_preview(export_settings, make_mode(sel), audio.track(), frame);
            img.export_png("export-frame.png");
            println!("wrote export-frame.png ({}x{})", img.width, img.height);
            std::process::exit(0);
        }

        // ---- headless CLI: render the whole track to a video, then exit ------
        if let Some(out) = &args.export {
            if cli_exporter.is_none() {
                match Exporter::start(export_settings, make_mode(sel), audio.track(), out.clone()) {
                    Ok(e) => {
                        println!("exporting {} frames to {}…", e.total(), out.display());
                        cli_exporter = Some(e);
                    }
                    Err(e) => {
                        eprintln!("export failed: {e}");
                        std::process::exit(1);
                    }
                }
            }
            clear_background(style::ink());
            if let Some(exp) = cli_exporter.as_mut() {
                match exp.step(audio.track(), 50) {
                    Some(Ok(p)) => {
                        println!("done: {}", p.display());
                        std::process::exit(0);
                    }
                    Some(Err(e)) => {
                        eprintln!("export failed: {e}");
                        std::process::exit(1);
                    }
                    None => {
                        let done = exp.frames_done();
                        if done != last_progress
                            && (done == exp.total() || done - last_progress >= export_settings.fps)
                        {
                            last_progress = done;
                            println!(
                                "  {:.0}%  ({}/{})",
                                exp.progress() * 100.0,
                                exp.frames_done(),
                                exp.total()
                            );
                        }
                    }
                }
            }
            next_frame().await;
            continue;
        }

        // ---- poll the background decode job -------------------------------
        if let Some(job) = &loading {
            match job.rx.try_recv() {
                // A decode that lands MID-EXPORT must be discarded: the
                // exporter renders from the live track every frame, so swapping
                // it would desync the remaining video from the muxed audio.
                Ok(LoadResult::Loaded(..)) if exporter.is_some() => {
                    ui.banner = Some(("Track not loaded — an export is running.".into(), 6.0));
                    loading = None;
                }
                Ok(LoadResult::Loaded(t, path)) => {
                    audio.set_track(t);
                    audio.set_paused(false);
                    for m in modes.iter_mut() {
                        m.reset(audio.track());
                    }
                    last_t = -1.0 / 60.0;
                    analyser.reset();
                    refresh = true;
                    if let Some(p) = postfx.as_mut() {
                        p.reset();
                    }
                    if persist {
                        cfg.touch_recent(&path);
                        config::save(&cfg);
                    }
                    loading = None;
                }
                Ok(LoadResult::Failed(e)) => {
                    eprintln!("could not open file: {e}");
                    ui.banner = Some((format!("Couldn't open file: {e}"), 6.0));
                    loading = None;
                }
                Ok(LoadResult::Cancelled) => loading = None,
                Err(TryRecvError::Disconnected) => loading = None,
                Err(TryRecvError::Empty) => {}
            }
        }

        // ---- poll the export save-dialog; kick off the exporter -----------
        if let Some(rx) = &save_dialog {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    // Export a fresh instance carrying the user's live params,
                    // so the running view is never disturbed.
                    let mut m = make_mode(sel);
                    for p in modes[sel].params() {
                        m.set_param(p.name, p.value);
                    }
                    let settings = pending_settings.take().unwrap_or(export_settings);
                    match Exporter::start(settings, m, audio.track(), path) {
                        Ok(e) => {
                            exporter = Some(e);
                            resume_after_export = !audio.is_paused();
                            audio.set_paused(true);
                            export_status = "Rendering…".into();
                        }
                        Err(e) => {
                            ui.banner = Some((format!("Export failed: {e}"), 7.0));
                            export_status = format!("Export failed: {e}");
                        }
                    }
                    save_dialog = None;
                }
                Ok(None) => {
                    save_dialog = None;
                    pending_settings = None;
                    export_status = "Export cancelled.".into();
                }
                Err(TryRecvError::Disconnected) => save_dialog = None,
                Err(TryRecvError::Empty) => {}
            }
        }

        // Age out the transient error toast.
        if let Some((_, ttl)) = &mut ui.banner {
            *ttl -= dt;
            if *ttl <= 0.0 {
                ui.banner = None;
            }
        }

        // ---- UI pass (collect actions); skipped when headless -------------
        let mut wants_kb = false;
        if !headless || ui_shot {
            let data = UiData {
                track_name: audio.track().name.clone(),
                pos: audio.position(),
                dur: audio.duration(),
                paused: audio.is_paused(),
                volume: audio.volume(),
                fps: (1.0 / dt.max(1e-4)).round() as i32,
                modes: modes
                    .iter()
                    .map(|m| (m.name(), m.about(), m.category()))
                    .collect(),
                sel,
                audio_available: audio.available() || headless,
                params: modes[sel].params(),
                themes: style::theme_names(),
                theme: style::current_theme(),
                loading: loading.is_some(),
                exporting: exporter.is_some() || save_dialog.is_some(),
                export_progress: exporter.as_ref().map_or(0.0, |e| e.progress()),
                export_status: export_status.clone(),
                recent: cfg.recent.clone(),
            };
            let mut actions: Vec<Action> = Vec::new();
            let mut cycle_mode = false;
            egui_macroquad::ui(|ctx| {
                ui::build(
                    ctx,
                    &data,
                    &mut ui,
                    &mut actions,
                    &audio.track().profile,
                    fullscreen,
                );
                cycle_mode |= ui::take_mode_shortcut(ctx);
                wants_kb = ctx.wants_keyboard_input() || ctx.memory(|m| m.any_popup_open());
            });

            if cycle_mode {
                actions.push(Action::SelectMode(next_mode(&modes, sel)));
            }
            // Other shortcuts respect focused widgets.
            if !wants_kb {
                if is_key_pressed(KeyCode::O)
                    && (is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl))
                {
                    actions.push(Action::OpenFile);
                }
                if is_key_pressed(KeyCode::Space) {
                    actions.push(Action::TogglePause);
                }
                if is_key_pressed(KeyCode::F) || (fullscreen && is_key_pressed(KeyCode::Escape)) {
                    actions.push(Action::ToggleFullscreen);
                }
                if is_key_pressed(KeyCode::R) {
                    actions.push(Action::RestartMode);
                }
                if is_key_pressed(KeyCode::Right) {
                    actions.push(Action::Seek((audio.position() + 5.0).min(audio.duration())));
                }
                if is_key_pressed(KeyCode::Left) {
                    actions.push(Action::Seek((audio.position() - 5.0).max(0.0)));
                }
                if is_key_pressed(KeyCode::Up) {
                    actions.push(Action::SetVolume(audio.volume() + 0.05));
                }
                if is_key_pressed(KeyCode::Down) {
                    actions.push(Action::SetVolume(audio.volume() - 0.05));
                }
            }

            // Drag-and-drop: the first audio file dropped on the window loads.
            if loading.is_none() && exporter.is_none() && save_dialog.is_none() {
                let dropped = get_dropped_files();
                if let Some(p) = dropped
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .find(|p| is_audio(p))
                {
                    loading = Some(spawn_load(p));
                } else if !dropped.is_empty() {
                    ui.banner = Some((
                        "Drop an audio file: mp3 · wav · flac · ogg · m4a".into(),
                        5.0,
                    ));
                }
            }

            for a in actions {
                if (exporter.is_some() || save_dialog.is_some())
                    && !matches!(
                        a,
                        Action::CancelExport
                            | Action::Quit
                            | Action::ToggleFullscreen
                            | Action::ShowAbout
                    )
                {
                    continue;
                }
                match a {
                    Action::OpenFile => {
                        // Don't swap the track out from under an active export
                        // (or one being configured in the save dialog).
                        if loading.is_none() && exporter.is_none() && save_dialog.is_none() {
                            loading = Some(spawn_open());
                        }
                    }
                    Action::OpenPath(p) => {
                        if loading.is_none() && exporter.is_none() && save_dialog.is_none() {
                            loading = Some(spawn_load(p));
                        }
                    }
                    Action::Quit => {
                        if let Some(e) = exporter.take() {
                            e.cancel();
                        }
                        if persist {
                            config::save(&live_cfg(&cfg, &audio, &ui));
                        }
                        std::process::exit(0)
                    }
                    Action::ToggleFullscreen => {
                        fullscreen = !fullscreen;
                        set_fullscreen(fullscreen);
                    }
                    Action::ShowAbout => ui.about_open = true,
                    Action::SelectMode(i) => {
                        sel = i;
                        refresh = true;
                        modes[sel].reset(audio.track());
                        if let Some(p) = postfx.as_mut() {
                            p.reset();
                        }
                    }
                    Action::SetParam(name, v) => {
                        modes[sel].set_param(name, v);
                        refresh = true;
                        if let Some(p) = postfx.as_mut() {
                            p.reset();
                        }
                    }
                    Action::TogglePause => {
                        audio.toggle_pause();
                    }
                    Action::Seek(t) => {
                        audio.seek(t);
                        last_t = t;
                        refresh = true;
                        modes[sel].reset(audio.track());
                        analyser.reset();
                        if let Some(p) = postfx.as_mut() {
                            p.reset();
                        }
                    }
                    Action::SetVolume(v) => audio.set_volume(v),
                    Action::RestartMode => {
                        audio.restart();
                        modes[sel].reset(audio.track());
                        last_t = -1.0 / 60.0;
                        refresh = true;
                        analyser.reset();
                        if let Some(p) = postfx.as_mut() {
                            p.reset();
                        }
                    }
                    Action::SetTheme(i) => {
                        style::set_theme(i);
                        if let Some(p) = postfx.as_mut() {
                            p.reset(); // trails would otherwise be the old palette
                        }
                    }
                    Action::SetCustom(a) => {
                        apply_custom(a);
                        style::set_theme(style::theme_count() - 1); // re-activate Custom + rebake
                        if let Some(p) = postfx.as_mut() {
                            p.reset();
                        }
                    }
                    Action::StartExport(settings) => {
                        // Also refuse while a decode is in flight — it would
                        // land mid-export and have to be thrown away.
                        if exporter.is_none() && save_dialog.is_none() && loading.is_none() {
                            pending_settings = Some(settings);
                            save_dialog = Some(spawn_save());
                            export_status = "Choose where to save…".into();
                        }
                    }
                    Action::CancelExport => {
                        if let Some(e) = exporter.take() {
                            e.cancel(); // tears down ffmpeg AND sweeps the partial MP4
                        }
                        audio.set_paused(!resume_after_export);
                        export_status = "Export cancelled.".into();
                    }
                }
            }

            // Persist settings at most once a second, and only when changed.
            cfg_timer += dt;
            if persist && cfg_timer >= 1.0 {
                cfg_timer = 0.0;
                let now = live_cfg(&cfg, &audio, &ui);
                if now != cfg {
                    cfg = now;
                    config::save(&cfg);
                }
            }
        }

        // ---- advance audio + step/draw the visualizer scene ---------------
        if let Some(exp) = exporter.as_mut() {
            // Export owns the frame: it renders offscreen at the export size.
            set_default_camera();
            clear_background(style::ink());
            match exp.step(audio.track(), 12) {
                Some(Ok(p)) => {
                    export_status = format!("Saved {}", p.display());
                    exporter = None;
                    audio.set_paused(!resume_after_export);
                }
                Some(Err(e)) => {
                    ui.banner = Some((format!("Export failed: {e}"), 7.0));
                    export_status = format!("Export failed: {e}");
                    exporter = None;
                    audio.set_paused(!resume_after_export);
                }
                None => {
                    let e = exporter.as_ref().unwrap();
                    export_status = format!(
                        "Rendering {:.0}%  ({}/{} frames)",
                        e.progress() * 100.0,
                        e.frames_done(),
                        e.total()
                    );
                }
            }
        } else {
            audio.tick(if headless { dt } else { get_frame_time() });
            let t = audio.position();
            if t < last_t {
                last_t = -1.0 / 60.0;
                modes[sel].reset(audio.track());
                analyser.reset();
                refresh = true;
                if let Some(fx) = postfx.as_mut() {
                    fx.reset();
                }
            }
            let step = if refresh {
                1. / 60.
            } else {
                (t - last_t).clamp(0., 0.1)
            };
            let feat = features_at(&mut analyser, audio.track(), &mut window, t, last_t, step);
            last_t = t;
            let ctx = FrameCtx {
                wave: waveform(&window),
                feat: &feat,
                track: audio.track(),
                time: t,
                dt: step,
            };
            if step > 0.0 {
                modes[sel].update(&ctx);
            }
            refresh = false;
            let bounds = if (headless && !ui_shot) || fullscreen {
                Rect::new(0., 0., screen_width(), screen_height())
            } else {
                ui.viewport
            };
            let scale = (bounds.w / 16.).min(bounds.h / 9.).max(1.);
            let (w, h) = ((scale * 16.).round(), (scale * 9.).round());
            let rect = Rect::new(
                (bounds.x + (bounds.w - w) * 0.5).round(),
                (bounds.y + (bounds.h - h) * 0.5).round(),
                w,
                h,
            );
            let size = (w as u32, h as u32);
            if postfx.as_ref().map(PostFx::size) != Some(size) {
                postfx = Some(PostFx::new(size.0, size.1));
            }
            postfx
                .as_mut()
                .unwrap()
                .render(&*modes[sel], &ctx, None, rect);
        }

        // ---- paint UI on top, or capture a headless shot ------------------
        if !headless || ui_shot {
            egui_macroquad::draw();
        }
        if headless {
            frame += 1;
            if frame >= SHOT_FRAMES {
                let name = if ui_shot {
                    "shot-ui.png".to_string()
                } else {
                    format!(
                        "shot-{}.png",
                        modes[sel].name().to_lowercase().replace(' ', "-")
                    )
                };
                opaque(get_screen_data()).export_png(&name);
                println!("wrote {name}");
                std::process::exit(0);
            }
        }

        if persist && audio.is_paused() && exporter.is_none() {
            // Avoid pegging the GPU while the preview is parked.
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        next_frame().await
    }
}
