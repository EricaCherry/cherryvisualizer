//! Per-frame spectral analysis: one window of PCM in, one `Features` out.
//!
//! Beats are NOT detected here — they come from the offline beat grid computed
//! once per track in [`crate::track::Profile`], which is far more reliable than
//! a realtime guess and lets modes place things at *future* beats.

use realfft::{RealFftPlanner, RealToComplex};
use rustfft::num_complex::Complex;
use std::sync::Arc;

use crate::track::Track;

pub const N_BANDS: usize = 32;
/// Bass FFT window length — 5.4 Hz/bin at 44.1 kHz, so
/// the low octave bands actually resolve. Shared by every render path.
pub const FFT_LEN: usize = 8192;
/// The shorter slice of the window handed to modes as the time-domain `wave` (a
/// crisp ~46 ms oscilloscope trace, independent of the longer FFT window).
pub const WAVE_LEN: usize = 2048;

/// Build the per-frame [`Features`] at time `t`: copy the PCM window (already
/// scaled by the track's calibration gain — see [`Track::window_at`]), run the
/// FFT, and fill in the beat from the offline grid (first beat in `(prev_t, t]`).
/// One recipe for every render path.
pub fn features_at(
    analyser: &mut Analyser,
    track: &Track,
    window: &mut [f32],
    t: f32,
    prev_t: f32,
    dt: f32,
) -> Features {
    if dt == 0.0
        && t == prev_t
        && let Some(last) = &analyser.last
    {
        return last.clone();
    }
    track.window_at(t, window);
    let mut feat = if let Some(stereo) = track.stereo.as_deref() {
        analyser.analyze_stereo(stereo, track, t, dt)
    } else {
        analyser.analyze(window, track.sr, dt)
    };
    feat.beat = track.profile.beat_in(prev_t, t);
    feat
}

/// The oscilloscope and FFT share a center, even near a padded track edge.
pub fn waveform(window: &[f32]) -> &[f32] {
    let start = (window.len() - WAVE_LEN) / 2;
    &window[start..start + WAVE_LEN]
}

/// What every mode reads, every frame.
#[derive(Clone, Default)]
pub struct Features {
    /// Log-spaced band energies, 0..1, attack/release smoothed for visuals.
    pub bands: [f32; N_BANDS],
    /// Overall loudness of the current window, 0..1.
    pub rms: f32,
    /// Broad-band levels, 0..1.
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// Beat strength (~1..3) if a beat landed since the previous frame.
    pub beat: Option<f32>,
}

/// Reusable, window-power-normalized FFT, with fractional bin overlap so
/// neighbouring low bands cannot both claim the same peak in full.
struct Spectrum {
    fft: Arc<dyn RealToComplex<f32>>,
    hann: Vec<f32>,
    input: Vec<f32>,
    bins: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    scale: f32,
    energy: Vec<f32>,
}

impl Spectrum {
    fn new(n: usize) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(n);
        let hann: Vec<f32> = (0..n)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
            .collect();
        let scale = 2.0 / (n as f32 * hann.iter().map(|h| h * h).sum::<f32>());
        Self {
            input: fft.make_input_vec(),
            bins: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            hann,
            scale,
            energy: vec![0.; n / 2 + 1],
        }
    }

    fn transform(&mut self, samples: &[f32], accumulate: bool) {
        let offset = samples.len().saturating_sub(self.input.len()) / 2;
        for (i, x) in self.input.iter_mut().enumerate() {
            let s = samples.get(offset + i).copied().unwrap_or_default();
            *x = if s.is_finite() { s * self.hann[i] } else { 0.0 };
        }
        self.fft
            .process_with_scratch(&mut self.input, &mut self.bins, &mut self.scratch)
            .expect("FFT buffers match the plan");
        for (e, z) in self.energy.iter_mut().zip(&self.bins) {
            let power = z.norm_sqr();
            *e = if accumulate {
                (*e + power) * 0.5
            } else {
                power
            };
        }
    }

    fn power(&self, lo: f32, hi: f32, sr: f32) -> f32 {
        let k = self.input.len() as f32 / sr;
        let (a, b) = (lo * k + 0.5, hi * k + 0.5);
        let mut sum = 0.0;
        for i in (a.floor() as usize).max(1)..(b.ceil() as usize).min(self.bins.len()) {
            let weight = b.min(i as f32 + 1.0) - a.max(i as f32);
            sum += self.energy[i] * weight;
        }
        sum * self.scale
    }
}

pub struct Analyser {
    low: Spectrum,
    fast: Spectrum,
    last: Option<Features>,
    channel: Vec<f32>,
}

fn level(power: f32) -> f32 {
    // Leave headroom for sustained bass. The previous -25 dB ceiling
    // pinned loud instruments to maximum throughout entire passages.
    ((10.0 * power.max(1e-12).log10() + 72.0) / 64.0).clamp(0.0, 1.0)
}

impl Analyser {
    pub fn new(n: usize) -> Self {
        Self {
            low: Spectrum::new(n),
            fast: Spectrum::new(n / 4),
            last: None,
            channel: vec![0.; n],
        }
    }
    pub fn reset(&mut self) {
        self.last = None;
    }

    pub fn analyze(&mut self, samples: &[f32], sample_rate: u32, dt: f32) -> Features {
        self.low.transform(samples, false);
        self.fast.transform(samples, false);
        self.summarize(mean_square(samples), sample_rate, dt)
    }

    // Combine power before dB conversion. A hard-panned instrument or
    // anti-phase section should still register even if the mono scope cancels.
    fn analyze_stereo(&mut self, lr: &[f32], track: &Track, t: f32, dt: f32) -> Features {
        let first = (t * track.sr as f32).round() as isize - self.channel.len() as isize / 2;
        let mut power = 0.;
        for channel in 0..2 {
            for (i, out) in self.channel.iter_mut().enumerate() {
                let frame = first + i as isize;
                *out = if frame < 0 {
                    0.
                } else {
                    lr.get(2 * frame as usize + channel)
                        .copied()
                        .unwrap_or_default()
                        * track.profile.analysis_gain
                };
            }
            self.low.transform(&self.channel, channel == 1);
            self.fast.transform(&self.channel, channel == 1);
            power += mean_square(&self.channel) * 0.5;
        }
        self.summarize(power, track.sr, dt)
    }

    fn summarize(&mut self, mean_sq: f32, sample_rate: u32, dt: f32) -> Features {
        let sr = sample_rate.max(1) as f32;
        let top = (sr * 0.5).min(20000.0);
        let bottom = 20.0_f32.min(top * 0.5);
        let mut feat = Features::default();
        let mut lo = bottom;
        let smooth = |x: f32, old: f32| {
            if self.last.is_none() {
                return x;
            }
            let tau = if x > old { 0.016 } else { 0.105 };
            x + (old - x) * (-dt.max(0.0) / tau).exp()
        };
        for (i, band) in feat.bands.iter_mut().enumerate() {
            let hi = bottom * (top / bottom).powf((i + 1) as f32 / N_BANDS as f32);
            let fft = if lo < 450.0 { &self.low } else { &self.fast };
            *band = smooth(
                level(fft.power(lo, hi, sr)),
                self.last.as_ref().map_or(0.0, |f| f.bands[i]),
            );
            lo = hi;
        }
        let rms = ((10.0 * mean_sq.max(1e-12).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
        feat.rms = smooth(rms, self.last.as_ref().map_or(0.0, |f| f.rms));
        // Physical cutoffs: a recording with no content above 4 kHz
        // gets zero treble, including 8 kHz files where that slice is empty.
        let broad = |lo: f32, hi: f32, old: f32| {
            let power = self.fast.power(lo, hi.min(top), sr);
            smooth(level(power).powf(1.45), old)
        };
        let prev = self.last.as_ref();
        feat.bass = broad(20., 250., prev.map_or(0., |f| f.bass));
        feat.mid = broad(250., 4000., prev.map_or(0., |f| f.mid));
        feat.treble = broad(4000., top, prev.map_or(0., |f| f.treble));
        self.last = Some(feat.clone());
        feat
    }
}

fn mean_square(samples: &[f32]) -> f32 {
    let span = samples.len().min(WAVE_LEN);
    let start = (samples.len() - span) / 2;
    samples[start..start + span]
        .iter()
        .filter(|x| x.is_finite())
        .map(|x| x * x)
        .sum::<f32>()
        / span.max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{Profile, Track};

    const SR: u32 = 44_100;

    fn tone(amp: f32, hz: f32, secs: f32) -> Vec<f32> {
        (0..(secs * SR as f32) as usize)
            .map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / SR as f32).sin() * amp)
            .collect()
    }

    fn track_of(pcm: Vec<f32>) -> Track {
        let profile = Profile::analyze(&pcm, SR);
        Track {
            name: "test".into(),
            pcm,
            stereo: None,
            sr: SR,
            profile,
        }
    }

    /// Run the real per-frame pipeline (window_at -> analyze) and return the
    /// Features after the EMAs have converged.
    fn run(track: &Track, frames: u32) -> Features {
        let mut analyser = Analyser::new(FFT_LEN);
        let mut window = vec![0.0f32; FFT_LEN];
        let dt = 1.0 / 60.0;
        let mut feat = Features::default();
        for f in 0..frames {
            let t = f as f32 * dt;
            feat = features_at(&mut analyser, track, &mut window, t, t - dt, dt);
        }
        feat
    }

    #[test]
    fn loud_tracks_are_not_recalibrated() {
        // Anything already near mastering loudness must be bit-identical to the
        // pre-calibration pipeline (gain exactly 1.0 skips the multiply).
        let t = track_of(tone(0.6, 220.0, 3.0));
        assert_eq!(t.profile.analysis_gain, 1.0);
    }

    #[test]
    fn quiet_tracks_get_constant_makeup_gain() {
        // ~-33 dBFS sine wants more than the +18 dB ceiling -> clamped.
        let t = track_of(tone(0.02, 220.0, 3.0));
        assert!(
            (t.profile.analysis_gain - 8.0).abs() < 1e-3,
            "gain {}",
            t.profile.analysis_gain
        );
        // ~-29 dBFS hop RMS 0.035 -> ~x5.7 makeup.
        let t2 = track_of(tone(0.05, 220.0, 3.0));
        assert!(
            t2.profile.analysis_gain > 4.5 && t2.profile.analysis_gain < 7.0,
            "gain {}",
            t2.profile.analysis_gain
        );
    }

    #[test]
    fn window_is_calibrated_but_pcm_is_not() {
        let t = track_of(tone(0.05, 220.0, 3.0));
        let mut w = vec![0.0f32; FFT_LEN];
        t.window_at(1.0, &mut w);
        let peak = w.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        let want = 0.05 * t.profile.analysis_gain;
        assert!(
            (peak - want).abs() < 0.01,
            "window peak {peak}, want ~{want}"
        );
        // The decoded pcm (playback + export audio source) stays untouched.
        let raw = t.pcm.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(raw <= 0.0501, "pcm peak {raw}");
    }

    #[test]
    fn quiet_master_reads_like_a_loud_one() {
        // The same tone mastered 26 dB apart must land in the same visual range
        // once calibrated; over the raw fixed dB windows the quiet one would
        // read ~0.43 of full scale lower on rms and visibly lower on bands.
        let loud = run(&track_of(tone(0.6, 220.0, 3.0)), 40);
        let quiet = run(&track_of(tone(0.03, 220.0, 3.0)), 40);
        let peak = |f: &Features| f.bands.iter().fold(0.0f32, |m, &v| m.max(v));
        assert!(
            peak(&quiet) > peak(&loud) - 0.15,
            "band peak quiet {} vs loud {}",
            peak(&quiet),
            peak(&loud)
        );
        assert!(
            quiet.rms > loud.rms - 0.2,
            "rms quiet {} vs loud {}",
            quiet.rms,
            loud.rms
        );
    }

    #[test]
    fn sparse_loud_stems_are_not_overdriven() {
        // 96% silence + short full-level kick hits (a DAW percussion stem):
        // the hits already sit at mastering level, so calibration must leave
        // them alone. A percentile over ALL hops would see mostly silence,
        // read p95 ~ 0, and slam the track to +18 dB.
        let sr = SR as usize;
        let mut pcm = vec![0.0f32; sr * 4];
        let hit = sr / 25; // ~40 ms
        for beat in 0..4 {
            for i in 0..hit {
                let t = i as f32 / SR as f32;
                let env = 1.0 - i as f32 / hit as f32;
                pcm[beat * sr + i] = (2.0 * std::f32::consts::PI * 60.0 * t).sin() * 0.6 * env;
            }
        }
        let t = track_of(pcm);
        assert!(
            t.profile.analysis_gain < 1.5,
            "gain {}",
            t.profile.analysis_gain
        );
    }

    #[test]
    fn corrupt_windows_do_not_poison_the_analyser() {
        // One NaN sample in a window must not stick in the persistent per-bin
        // EMA (or the rms EMA) and kill every band forever.
        let mut analyser = Analyser::new(FFT_LEN);
        let good: Vec<f32> = tone(0.5, 220.0, 1.0)[..FFT_LEN].to_vec();
        let mut bad = good.clone();
        bad[100] = f32::NAN;
        analyser.analyze(&good, SR, 1.0 / 60.0);
        analyser.analyze(&bad, SR, 1.0 / 60.0);
        let after = analyser.analyze(&good, SR, 1.0 / 60.0);
        assert!(
            after.bands.iter().all(|v| v.is_finite()),
            "bands {:?}",
            after.bands
        );
        assert!(after.rms.is_finite() && after.bands.iter().any(|&v| v > 0.5));
    }

    #[test]
    fn beats_survive_a_quiet_master() {
        // A -40 dB master of the same groove must keep its beat grid: the
        // relative spike test is scale-invariant and the absolute noise floor
        // is defined post-calibration.
        let loud = Track::synth_demo();
        let quiet_pcm: Vec<f32> = loud.pcm.iter().map(|s| s * 0.01).collect();
        let quiet = Profile::analyze(&quiet_pcm, loud.sr);
        let (nl, nq) = (loud.profile.beats.len(), quiet.beats.len());
        assert!(
            nl > 20,
            "demo groove should have a real beat grid, got {nl}"
        );
        assert!(
            nq as f32 >= nl as f32 * 0.8,
            "quiet kept {nq} of {nl} beats"
        );
    }

    #[test]
    fn centered_windows_pad_both_edges_and_align_scopes() {
        let mut pcm = vec![0.; SR as usize];
        pcm[0] = 1.;
        pcm[SR as usize - 1] = -1.;
        let track = track_of(pcm);
        let mut w = vec![0.; FFT_LEN];
        track.window_at(0., &mut w);
        assert_eq!(waveform(&w)[WAVE_LEN / 2], track.profile.analysis_gain);
        track.window_at(1., &mut w);
        assert_eq!(waveform(&w)[WAVE_LEN / 2 - 1], -track.profile.analysis_gain);
    }

    #[test]
    fn decay_in_seconds_is_independent_of_fps_and_reset_clears_it() {
        let measure = |fps: usize| {
            let mut a = Analyser::new(FFT_LEN);
            let dt = 1. / fps as f32;
            a.analyze(&tone(0.2, 1000., 1.), SR, dt);
            let silence = [0.; FFT_LEN];
            let mut f = Features::default();
            for _ in 0..fps / 5 {
                f = a.analyze(&silence, SR, dt);
            }
            a.reset();
            assert_eq!(a.analyze(&silence, SR, dt).rms, 0.);
            f
        };
        let a = measure(30);
        let b = measure(120);
        assert!((a.rms - b.rms).abs() < 1e-5 && (a.mid - b.mid).abs() < 1e-5);
    }

    #[test]
    fn band_localization_and_low_sample_rates() {
        for sr in [8000, 11025, 44100, 48000, 96000] {
            let mut a = Analyser::new(FFT_LEN);
            let pcm: Vec<_> = (0..FFT_LEN)
                .map(|i| (std::f32::consts::TAU * 1000. * i as f32 / sr as f32).sin() * 0.2)
                .collect();
            let f = a.analyze(&pcm, sr, 1. / 60.);
            assert!(f.mid > 0.6 && f.bass < 0.15 && f.treble < 0.15, "sr {sr}");
            assert!(f.bands.iter().all(|b| (0.0..=1.0).contains(b)));
            if sr == 8000 {
                assert_eq!(f.treble, 0.0);
            }
        }
    }
    #[test]
    fn first_downbeat_and_sustained_notes() {
        let p = Profile::analyze(&tone(0.6, 100., 2.), SR);
        assert_eq!(p.beats.len(), 1);
        assert!(p.beat_in(-0.01, 0.0).is_some());
        assert!(p.beat_in(0.0, 0.02).is_none());
    }

    #[test]
    fn inverted_stereo_energy_survives_even_when_mid_is_silent() {
        let samples = tone(0.25, 1200., 1.);
        let mut tr = track_of(vec![0.; samples.len()]);
        tr.stereo = Some(samples.iter().flat_map(|&s| [s, -s]).collect());
        let f = run(&tr, 24);
        assert!(f.mid > 0.7 && f.rms > 0.65 && f.bands.iter().any(|x| *x > 0.8));
    }

    #[test]
    fn silence_has_no_energy_or_onsets_at_any_edge() {
        for samples in [0, 1, 440, 441, 442, 22050] {
            let tr = track_of(vec![0.; samples]);
            assert!(tr.profile.beats.is_empty());
            let f = run(&tr, 2);
            assert_eq!(f.bands, [0.; N_BANDS]);
            assert_eq!(f.rms + f.bass + f.mid + f.treble, 0.);
        }
    }
}
