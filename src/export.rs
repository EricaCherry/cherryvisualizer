//! Offline video export.
//!
//! The selected mode is re-rendered from the top on its own fresh instance (the
//! live view is never disturbed) into an offscreen render target at a fixed
//! resolution and frame rate. Each frame is read back and streamed as raw RGBA
//! to an `ffmpeg` child, which also reads the track's audio from a temp WAV and
//! muxes everything into an MP4.
//!
//! ffmpeg I/O runs on its own thread fed by a small bounded channel, so a slow
//! encode applies backpressure to rendering instead of blocking the UI thread.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, channel, sync_channel};
use std::time::Instant;

use macroquad::prelude::*;

use crate::analysis::{Analyser, FFT_LEN, features_at, waveform};
use crate::modes::{FrameCtx, Mode};
use crate::postfx::PostFx;
use crate::track::Track;

#[derive(Clone, Copy)]
pub struct ExportSettings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

enum Msg {
    Frame(Vec<u8>),
    Finish,
}

/// Reserve a unique directory next to the destination. Only a successful
/// encode can replace a previous movie, even when two exports overlap.
struct JobFiles(PathBuf);

impl JobFiles {
    fn new(out: &Path) -> std::io::Result<Self> {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let leaf = format!(
                ".cherry-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            );
            let dir = out.with_file_name(leaf);
            match std::fs::create_dir(&dir) {
                Ok(()) => return Ok(Self(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
    fn publish(self, out: PathBuf) -> Result<PathBuf, String> {
        std::fs::rename(self.0.join("video.mp4"), &out).map_err(|e| format!("save movie: {e}"))?;
        Ok(out)
    }
}

impl Drop for JobFiles {
    fn drop(&mut self) {
        for file in ["audio.wav", "video.mp4", "encoder.log"] {
            let _ = std::fs::remove_file(self.0.join(file));
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

pub struct Exporter {
    settings: ExportSettings,
    rt: RenderTarget,
    postfx: PostFx,
    mode: Box<dyn Mode>,
    analyser: Analyser,
    window: Vec<f32>,
    total: u32,
    next: u32,
    tx: SyncSender<Msg>,
    result_rx: Receiver<Result<JobFiles, String>>,
    out_path: PathBuf,
    pending: Option<Msg>,
    finishing: bool,
}

impl Exporter {
    /// Begin an export. `mode` should be a fresh instance of the selected mode
    /// (with the user's live params already copied in). Returns an error if the
    /// temp audio cannot be written or ffmpeg cannot be launched.
    pub fn start(
        settings: ExportSettings,
        mut mode: Box<dyn Mode>,
        track: &Track,
        out_path: PathBuf,
    ) -> Result<Self, String> {
        let files = JobFiles::new(&out_path).map_err(|e| format!("export directory: {e}"))?;
        let audio_path = files.0.join("audio.wav");
        let (samples, channels) = track.output();
        write_wav(&audio_path, samples, track.sr, channels)
            .map_err(|e| format!("audio temp file: {e}"))?;

        // ffmpeg's stderr goes to a log file (no pipe-fill deadlock); on failure
        // the encoder thread reads its tail so the error names the real reason.
        let log_path = files.0.join("encoder.log");
        let mut child = spawn_ffmpeg(
            &settings,
            &audio_path,
            &files.0.join("video.mp4"),
            &log_path,
        )?;
        let mut stdin = child.stdin.take().ok_or("ffmpeg stdin unavailable")?;

        let (tx, rx) = sync_channel::<Msg>(3);
        let (result_tx, result_rx) = channel();
        std::thread::spawn(move || {
            let mut err = None;
            while let Ok(Msg::Frame(bytes)) = rx.recv() {
                if let Err(e) = stdin.write_all(&bytes) {
                    err = Some(format!("frame write: {e}"));
                    break;
                }
            }
            drop(stdin); // closing the pipe lets ffmpeg flush and exit
            let res = match (err, child.wait()) {
                (Some(e), _) => Err(e),
                (None, Ok(s)) if s.success() => Ok(()),
                (None, Ok(s)) => Err(format!("ffmpeg exited with {s}{}", ffmpeg_tail(&log_path))),
                (None, Err(e)) => Err(format!("ffmpeg wait failed: {e}")),
            };
            let result = match res {
                Ok(()) => Ok(files),
                Err(e) => {
                    drop(files);
                    Err(e)
                }
            };
            let _ = result_tx.send(result);
        });

        let rt = render_target(settings.width, settings.height);
        rt.texture.set_filter(FilterMode::Linear);
        let postfx = PostFx::new(settings.width, settings.height);

        mode.reset(track);
        let total = ((track.duration() * settings.fps as f32).ceil() as u32).max(1);

        Ok(Exporter {
            settings,
            rt,
            postfx,
            mode,
            analyser: Analyser::new(FFT_LEN),
            window: vec![0.0; FFT_LEN],
            total,
            next: 0,
            tx,
            result_rx,
            out_path,
            pending: None,
            finishing: false,
        })
    }

    /// Dropping the sender closes the pipe. Wait for the writer to release
    /// the job files before quitting the process, without publishing them.
    pub fn cancel(self) {
        drop(self.tx);
        let _ = self.result_rx.recv();
    }

    pub fn frames_done(&self) -> u32 {
        self.next
    }

    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn progress(&self) -> f32 {
        self.next as f32 / self.total.max(1) as f32
    }

    /// Render frames into the export target for up to `budget_ms`, streaming
    /// each to the encoder. Returns `Some` once the encode has fully finished.
    pub fn step(&mut self, track: &Track, budget_ms: u64) -> Option<Result<PathBuf, String>> {
        if !self.finishing {
            let start = Instant::now();
            loop {
                let msg = self.pending.take().unwrap_or_else(|| {
                    if self.next >= self.total {
                        Msg::Finish
                    } else {
                        Msg::Frame(self.render_frame(track, self.next))
                    }
                });
                let finished = matches!(msg, Msg::Finish);
                match self.tx.try_send(msg) {
                    Err(TrySendError::Full(msg)) => {
                        self.pending = Some(msg);
                        return None;
                    }
                    Err(TrySendError::Disconnected(_)) => {
                        self.finishing = true;
                        break;
                    }
                    Ok(()) if finished => {
                        self.finishing = true;
                        break;
                    }
                    Ok(()) => self.next += 1,
                }
                if start.elapsed().as_millis() as u64 >= budget_ms {
                    break;
                }
            }
        }

        if self.finishing {
            match self.result_rx.try_recv() {
                Ok(Ok(files)) => return Some(files.publish(self.out_path.clone())),
                Ok(Err(e)) => return Some(Err(e)),
                Err(TryRecvError::Disconnected) => {
                    return Some(Err("encoder stopped unexpectedly".into()));
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        None
    }

    fn render_frame(&mut self, track: &Track, i: u32) -> Vec<u8> {
        let fps = self.settings.fps as f32;
        let dt = 1.0 / fps;
        let t = i as f32 / fps;
        // Negative for i==0 so beat_in's half-open (prev, t] still covers a t=0 hit.
        let prev_t = (i as f32 - 1.0) / fps;
        let feat = features_at(&mut self.analyser, track, &mut self.window, t, prev_t, dt);
        let ctx = FrameCtx {
            wave: waveform(&self.window),
            feat: &feat,
            track,
            time: t,
            dt,
        };

        self.mode.update(&ctx);
        let (w, h) = (self.settings.width as f32, self.settings.height as f32);
        self.postfx.render(
            self.mode.as_ref(),
            &ctx,
            Some(&self.rt),
            Rect::new(0., 0., w, h),
        );

        // get_texture_data() returns rows bottom-up (GL order); ffmpeg flips it
        // back top-down with `-vf vflip`, so no CPU copy here.
        self.rt.texture.get_texture_data().bytes
    }
}

/// The last few lines of ffmpeg's log, for a useful failure message.
fn ffmpeg_tail(path: &Path) -> String {
    let Ok(s) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let lines: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let tail = lines
        .iter()
        .rev()
        .take(3)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join(" | ");
    if tail.is_empty() {
        String::new()
    } else {
        format!(" — {tail}")
    }
}

/// Render a single frame of `mode` at the given index into an offscreen target
/// and return the raw image (used by `--export-frame` for orientation checks).
/// Steps the mode from frame 0 so its state has evolved realistically.
pub fn render_preview(
    settings: ExportSettings,
    mut mode: Box<dyn Mode>,
    track: &Track,
    frame: u32,
) -> Image {
    let mut analyser = Analyser::new(FFT_LEN);
    let mut window = vec![0.0f32; FFT_LEN];
    let rt = render_target(settings.width, settings.height);
    rt.texture.set_filter(FilterMode::Linear);
    let mut postfx = PostFx::new(settings.width, settings.height);
    mode.reset(track);

    let fps = settings.fps as f32;
    let (w, h) = (settings.width as f32, settings.height as f32);
    for i in 0..=frame {
        let dt = 1.0 / fps;
        let t = i as f32 / fps;
        let prev_t = (i as f32 - 1.0) / fps;
        let feat = features_at(&mut analyser, track, &mut window, t, prev_t, dt);
        let ctx = FrameCtx {
            wave: waveform(&window),
            feat: &feat,
            track,
            time: t,
            dt,
        };
        mode.update(&ctx);
        postfx.render(mode.as_ref(), &ctx, Some(&rt), Rect::new(0., 0., w, h));
    }
    // The feedback composite leaves alpha < 1; force opaque so the saved PNG
    // isn't washed out when viewed over white.
    let mut img = rt.texture.get_texture_data();
    for px in img.bytes.chunks_mut(4) {
        px[3] = 255;
    }
    img
}

fn spawn_ffmpeg(s: &ExportSettings, audio: &Path, out: &Path, log: &Path) -> Result<Child, String> {
    let size = format!("{}x{}", s.width, s.height);
    let fps = s.fps.to_string();
    let logf = std::fs::File::create(log).map_err(|e| format!("ffmpeg log file: {e}"))?;
    Command::new("ffmpeg")
        .args([
            "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", &fps, "-i", "-",
        ])
        .arg("-i")
        .arg(audio)
        .args([
            // GL render targets read back bottom-up; flip on the encoder side.
            "-vf",
            "vflip",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "medium",
            "-crf",
            "18",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            "-shortest",
        ])
        .arg(out)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::from(logf))
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "ffmpeg not found — install it and put it on your PATH".to_string()
            } else {
                format!("could not start ffmpeg: {e}")
            }
        })
}

/// Write `pcm` (interleaved f32) as a 16-bit PCM WAV ffmpeg can read.
fn write_wav(path: &Path, pcm: &[f32], sr: u32, channels: u16) -> std::io::Result<()> {
    use std::fs::File;
    let byte_len = u32::try_from(pcm.len() * 2)
        .ok()
        .filter(|&n| n <= u32::MAX - 36)
        .ok_or_else(|| std::io::Error::other("audio exceeds WAV size limit"))?;
    let mut f = std::io::BufWriter::new(File::create(path)?);
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + byte_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&channels.to_le_bytes())?;
    f.write_all(&sr.to_le_bytes())?;
    f.write_all(&(sr * 2 * channels as u32).to_le_bytes())?; // byte rate
    f.write_all(&(2 * channels).to_le_bytes())?; // block align
    f.write_all(&16u16.to_le_bytes())?; // bits
    f.write_all(b"data")?;
    f.write_all(&byte_len.to_le_bytes())?;
    for &s in pcm {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        f.write_all(&v.to_le_bytes())?;
    }
    f.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_job_preserves_destination_and_stereo_survives_decode() {
        let parent = JobFiles::new(&std::env::temp_dir().join("test.mp4")).unwrap();
        let out = parent.0.join("video.mp4");
        std::fs::write(&out, b"keep").unwrap();
        let first = JobFiles::new(&out).unwrap();
        let second = JobFiles::new(&out).unwrap();
        assert_ne!(first.0, second.0);
        let wav = first.0.join("audio.wav");
        let samples = [0.5, -0.5].repeat(1200);
        write_wav(&wav, &samples, 48000, 2).unwrap();
        let track = Track::from_file(&wav).unwrap();
        assert_eq!(track.output().1, 2);
        assert_eq!(track.pcm.len(), 1200);
        assert!(track.pcm[0] > 0.49 && track.output().0[1] < -0.49);
        std::fs::write(first.0.join("video.mp4"), b"partial").unwrap();
        drop(first);
        assert!(!wav.exists());
        assert_eq!(std::fs::read(&out).unwrap(), b"keep");
        std::fs::write(second.0.join("video.mp4"), b"done").unwrap();
        second.publish(out.clone()).unwrap();
        assert_eq!(std::fs::read(out).unwrap(), b"done");
    }
}
