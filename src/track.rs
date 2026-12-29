//! A loaded piece of music: analysis PCM, original stereo (when available) and an offline pre-analysis `Profile`.
//!
//! The profile is computed once at load time by walking the whole track:
//!   - a beat grid (timestamps + strengths) from low-passed energy peaks,
//!   - a per-hop loudness curve (so modes can know how loud the *future* is).
//!
//! Offline analysis is the trick that lets modes be played BY the music:
//! the runner places an obstacle at every future beat so it arrives exactly
//! on the beat; breakout kicks the ball on beats with frame accuracy.

use std::f32::consts::PI;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;

/// One detected beat.
pub struct Beat {
    /// Seconds from track start.
    pub t: f32,
    /// How much the beat stood out from the local average (~1.3 .. 4).
    pub strength: f32,
}

/// Whole-track pre-analysis at `hop_dt` resolution.
///
/// Three stacked band curves (plus the beat grid) give modes independent
/// "layers" of the music to animate different things with: bass drives the
/// beat grid, `mid` carries the body of the song, `treb` carries hats/sparkle.
pub struct Profile {
    pub hop_dt: f32,
    /// Per-hop full-band RMS loudness.
    pub rms: Vec<f32>,
    pub max_rms: f32,
    /// Per-hop mid-band energy (~180 Hz – 2 kHz), normalized 0..1.
    pub mid: Vec<f32>,
    /// Per-hop treble energy (above ~2 kHz), normalized 0..1.
    pub treb: Vec<f32>,
    pub beats: Vec<Beat>,
    /// Constant per-track makeup gain for the VISUAL signal path (ReplayGain
    /// style, computed once from the whole track). The analyser uses
    /// fixed dB windows, so a quietly mastered track
    /// would otherwise sit at the bottom of every window (half-height bars, a
    /// flat scope). Applied in [`Track::window_at`]; audible playback and
    /// exported audio read the raw `pcm` and are untouched. Constant per track
    /// means no per-frame AGC pumping, deterministic exports, and the track's
    /// own dynamics survive: quiet PASSAGES still read quieter than loud ones.
    pub analysis_gain: f32,
}

impl Profile {
    pub fn analyze(pcm: &[f32], sr: u32) -> Self {
        // Keep timing resolution stable from speech rates to high-res audio.
        let hop = (sr as usize / 100).max(1);
        let hop_dt = hop as f32 / sr as f32;
        let n_hops = pcm.len().div_ceil(hop);

        // Two one-pole low-passes split the signal into three stacked bands:
        // bass (< ~180 Hz, the kick register), mid (~180 Hz – 2 kHz), and
        // treble (the residue above ~2 kHz, hats and sparkle).
        let a_lo = 1.0 - (-2.0 * PI * 180.0 / sr as f32).exp();
        let a_hi = 1.0 - (-2.0 * PI * 2000.0 / sr as f32).exp();
        let (mut lp_lo, mut lp_hi) = (0.0f32, 0.0f32);

        let mut rms = Vec::with_capacity(n_hops);
        let mut low = Vec::with_capacity(n_hops);
        let mut mid = Vec::with_capacity(n_hops);
        let mut treb = Vec::with_capacity(n_hops);
        for chunk in pcm.chunks(hop) {
            let mut full = 0.0f32;
            let mut bass = 0.0f32;
            let mut mid_e = 0.0f32;
            let mut treb_e = 0.0f32;
            for &x in chunk {
                lp_lo += a_lo * (x - lp_lo);
                lp_hi += a_hi * (x - lp_hi);
                let m = lp_hi - lp_lo;
                let t = x - lp_hi;
                full += x * x;
                bass += lp_lo * lp_lo;
                mid_e += m * m;
                treb_e += t * t;
            }
            rms.push((full / chunk.len() as f32).sqrt());
            low.push((bass / chunk.len() as f32).sqrt());
            mid.push((mid_e / chunk.len() as f32).sqrt());
            treb.push((treb_e / chunk.len() as f32).sqrt());
        }
        let max_rms = rms.iter().fold(0.0f32, |m, &v| m.max(v)).max(1e-6);
        for v in [&mut mid, &mut treb] {
            let max = v.iter().fold(0.0f32, |m, &x| m.max(x)).max(1e-6);
            for x in v.iter_mut() {
                *x /= max;
            }
        }

        // Per-track calibration: bring the loudness of the track's louder
        // passages (95th-percentile hop RMS — near-peak but deaf to one stray
        // transient) up to -14 dBFS, the level the analyser's fixed dB windows
        // are tuned for. Never attenuate (loud masters already read right) and
        // cap the boost at +18 dB so a near-silent recording doesn't have its
        // noise floor dragged on stage. The percentile is taken over the
        // NON-SILENT (and finite — corrupt decodes) hops only: a sparse stem
        // or a silence-padded track would otherwise read p95 ≈ 0 and get
        // slammed to max gain even though its hits already sit at mastering
        // level. And never boost the loudest hop past -6 dBFS RMS, so
        // crest-heavy content (quiet bed + full-scale transients) doesn't clip
        // the scope/paddle waveforms into square tops.
        const TARGET_RMS: f32 = 0.2; // -14 dBFS
        const MAX_GAIN: f32 = 8.0; // +18 dB
        let mut loud_hops: Vec<f32> = rms
            .iter()
            .copied()
            .filter(|v| v.is_finite() && *v > 1e-4)
            .collect();
        let analysis_gain = if loud_hops.is_empty() {
            1.0
        } else {
            loud_hops.sort_by(f32::total_cmp);
            let p95 = loud_hops[(loud_hops.len() * 95 / 100).min(loud_hops.len() - 1)];
            (TARGET_RMS / p95.max(1e-6))
                .clamp(1.0, MAX_GAIN)
                .min((0.5 / max_rms).max(1.0))
        };

        // Trigger on a rising edge relative to the previous 40 ms AND
        // the local baseline. A sustained loud note must not re-trigger
        // each time the refractory interval elapses. Timestamp the attack,
        // even at sample zero, with a two-hop lookahead for strength.
        let floor =
            (low.iter().sum::<f32>() / n_hops.max(1) as f32 * 0.24).max(0.002 / analysis_gain);
        let mut beats = Vec::new();
        let mut last = -1.0;
        let mut baseline = 0.0_f32;
        let mut recent = 0.0_f32;
        for (i, &e) in low.iter().enumerate() {
            let t = i as f32 * hop_dt;
            let peak = low[i..(i + 3).min(n_hops)]
                .iter()
                .copied()
                .fold(e, f32::max);
            let threshold = floor.max(baseline * 1.32).max(recent * 1.45);
            if e >= floor
                && e > recent * 1.15
                && peak > threshold
                && t - last >= 0.20
                && e >= peak * 0.20
            {
                let strength = (peak / baseline.max(floor)).clamp(1.32, 4.0);
                beats.push(Beat { t, strength });
                last = t;
            }
            baseline += (e - baseline) * (1.0 - (-hop_dt / 0.38).exp());
            recent += (e - recent) * (1.0 - (-hop_dt / 0.040).exp());
        }

        Profile {
            hop_dt,
            rms,
            max_rms,
            mid,
            treb,
            beats,
            analysis_gain,
        }
    }

    /// First beat in the half-open interval (t0, t1], if any.
    pub fn beat_in(&self, t0: f32, t1: f32) -> Option<f32> {
        let i = self.beats.partition_point(|b| b.t <= t0);
        let b = self.beats.get(i)?;
        (b.t <= t1).then_some(b.strength)
    }

    /// Loudness at time `t`, normalized 0..1 against the track's own peak.
    pub fn loudness_at(&self, t: f32) -> f32 {
        Self::sample(&self.rms, self.hop_dt, t) / self.max_rms
    }

    /// Normalized treble energy at time `t` (coin/sparkle layer).
    pub fn treble_at(&self, t: f32) -> f32 {
        Self::sample(&self.treb, self.hop_dt, t)
    }

    /// Normalized mid energy at time `t` (the body of the song).
    pub fn mid_at(&self, t: f32) -> f32 {
        Self::sample(&self.mid, self.hop_dt, t)
    }

    fn sample(curve: &[f32], hop_dt: f32, t: f32) -> f32 {
        if curve.is_empty() {
            return 0.0;
        }
        let f = (t / hop_dt).max(0.0);
        let i = (f as usize).min(curve.len() - 1);
        let j = (i + 1).min(curve.len() - 1);
        let frac = (f - i as f32).min(1.0);
        curve[i] * (1.0 - frac) + curve[j] * frac
    }
}

pub struct Track {
    pub name: String,
    pub pcm: Vec<f32>,
    /// Original interleaved stereo for the output path and vectorscope.
    pub stereo: Option<Vec<f32>>,
    pub sr: u32,
    pub profile: Profile,
}

impl Track {
    pub fn duration(&self) -> f32 {
        self.pcm.len() as f32 / self.sr as f32
    }

    pub fn output(&self) -> (&[f32], u16) {
        self.stereo.as_deref().map_or((&self.pcm, 1), |s| (s, 2))
    }

    /// Center all visual windows on the playhead, padding BOTH ends with silence.
    pub fn window_at(&self, t: f32, out: &mut [f32]) {
        let center = (t * self.sr as f32).round() as usize;
        let start = center.saturating_sub(out.len() / 2).min(self.pcm.len());
        let pad = (out.len() / 2).saturating_sub(center);
        out[..pad].fill(0.0);
        let available = (out.len() - pad).min(self.pcm.len() - start);
        for (v, &x) in out[pad..pad + available].iter_mut().zip(&self.pcm[start..]) {
            *v = x * self.profile.analysis_gain;
        }
        out[pad + available..].fill(0.0);
    }

    /// Decode any rodio-supported file (mp3/wav/flac/ogg/m4a) for playback and analysis.
    pub fn from_file(path: &Path) -> Result<Track, String> {
        use rodio::Source;
        let file = File::open(path).map_err(|e| format!("open: {e}"))?;
        let dec = rodio::Decoder::new(BufReader::new(file)).map_err(|e| format!("decode: {e}"))?;
        let channels = dec.channels().get() as usize;
        let sr = dec.sample_rate().get();
        let interleaved: Vec<f32> = dec.map(|x| if x.is_finite() { x } else { 0.0 }).collect();
        if interleaved.is_empty() {
            return Err("decoded zero samples".into());
        }
        let (pcm, stereo) = match channels {
            1 => (interleaved, None),
            2 => (analysis_mix(&interleaved), Some(interleaved)),
            _ => (
                interleaved
                    .chunks_exact(channels)
                    .map(|frame| frame.iter().sum::<f32>() / channels as f32)
                    .collect(),
                None,
            ),
        };
        if pcm.is_empty() {
            return Err("no complete audio frames".into());
        }
        let profile = Profile::analyze(&pcm, sr);
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "track".into());
        Ok(Track {
            name,
            pcm,
            stereo,
            sr,
            profile,
        })
    }

    /// A 64-second synthetic groove (120 BPM) so Cherry is alive with no file.
    pub fn synth_demo() -> Track {
        let sr = 44_100u32;
        let secs = 64.0f32;
        let n = (sr as f32 * secs) as usize;
        let mut pcm = Vec::with_capacity(n);
        for i in 0..n {
            let t = i as f32 / sr as f32;
            let phase = (t * 2.0).fract(); // 120 BPM
            let kick = (1.0 - phase).powi(4);
            let bar = (t * 0.5).fract();
            let bass = (2.0 * PI * 55.0 * t).sin() * kick * 0.85;
            let arp_f = [220.0, 277.18, 329.63, 415.3][((t * 4.0) as usize) % 4];
            let arp = (2.0 * PI * arp_f * t).sin() * 0.14 * (1.0 - (t * 4.0).fract() * 0.7);
            let pad = (2.0 * PI * 110.0 * t).sin() * 0.05 * (0.5 + 0.5 * (bar * 2.0 * PI).sin());
            let hat =
                ((2.0 * PI * 6000.0 * t).sin() * (1.0 - (t * 4.0 + 0.5).fract()).powi(6)) * 0.05;
            pcm.push((bass + arp + pad + hat).clamp(-1.0, 1.0));
        }
        let profile = Profile::analyze(&pcm, sr);
        Track {
            name: "Demo Groove".into(),
            pcm,
            stereo: None,
            sr,
            profile,
        }
    }
}

/// Write a small test WAV (s16 mono) so the decode path can be exercised in CI.
pub fn write_test_wav(path: &Path) -> std::io::Result<()> {
    let sr = 44_100u32;
    let secs = 12.0f32;
    let n = (sr as f32 * secs) as usize;
    let mut data = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let phase = (t * 2.0).fract();
        let kick = (1.0 - phase).powi(4);
        let s = ((2.0 * PI * 55.0 * t).sin() * kick * 0.8 + (2.0 * PI * 220.0 * t).sin() * 0.15)
            .clamp(-1.0, 1.0);
        data.extend_from_slice(&((s * 32_000.0) as i16).to_le_bytes());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = File::create(path)?;
    let byte_len = data.len() as u32;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + byte_len).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // PCM
    f.write_all(&1u16.to_le_bytes())?; // mono
    f.write_all(&sr.to_le_bytes())?;
    f.write_all(&(sr * 2).to_le_bytes())?; // byte rate
    f.write_all(&2u16.to_le_bytes())?; // block align
    f.write_all(&16u16.to_le_bytes())?; // bits
    f.write_all(b"data")?;
    f.write_all(&byte_len.to_le_bytes())?;
    f.write_all(&data)?;
    Ok(())
}

// Use the mid signal for the waveform unless the two channels largely
// cancel. A fixed projection for the whole track avoids switching clicks.
fn analysis_mix(stereo: &[f32]) -> Vec<f32> {
    let mut mid = Vec::with_capacity(stereo.len() / 2);
    let (mut sum, mut power) = (0.0_f64, 0.0_f64);
    for lr in stereo.chunks_exact(2) {
        let x = (lr[0] + lr[1]) * 0.5;
        mid.push(x);
        sum += (x * x) as f64;
        power += (lr[0] * lr[0] + lr[1] * lr[1]) as f64 * 0.5;
    }
    if sum < 0.1 * power {
        for (m, lr) in mid.iter_mut().zip(stereo.chunks_exact(2)) {
            *m = lr[0];
        }
    }
    mid
}
