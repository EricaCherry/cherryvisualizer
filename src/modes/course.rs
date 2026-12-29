//! Shared game choreography. Source onsets keep their measured phase and
//! swing. A distance-space sweep separates animation windows without
//! snapping off-grid music to a clock that starts at file position zero.

use crate::track::Profile;

pub fn distances(p: &Profile, base_speed: f32) -> Vec<f32> {
    let mut d = 0.0f64;
    let mut result = Vec::with_capacity(p.rms.len() + 1);
    result.push(0.0);
    for h in 0..p.rms.len() {
        let speed = base_speed * (0.6 + 0.9 * p.loudness_at(h as f32 * p.hop_dt));
        d += f64::from(speed) * f64::from(p.hop_dt);
        result.push(d as f32);
    }
    result
}

pub fn at(dist: &[f32], hop: f32, t: f32) -> f32 {
    if dist.len() < 2 {
        return 0.0;
    }
    let f = (t / hop).max(0.0);
    let i = (f as usize).min(dist.len() - 2);
    let frac = (f - i as f32).min(1.0);
    dist[i] + (dist[i + 1] - dist[i]) * frac
}

/// What the avatar (or the rail formation) does at an obstacle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Strong onset. Dodge a train or intercept a row of drones.
    Block,
    /// Sharp loudness drop. A hurdle or an open checkpoint.
    Pit,
    /// Sustained mid energy. Duck a gate or intercept an arc.
    Loop,
    /// Bright treble. A hurdle or a V formation.
    Wave,
}

/// One obstacle, placed in distance-space (metres along the track).
#[derive(Clone, Copy)]
pub struct Ev {
    pub d: f32,
    pub t: f32,
    pub kind: Kind,
    pub strength: f32,
    /// Strongest hits trigger a roll, elite drones and a gold ring.
    pub accent: bool,
}

const LEAD_DROP: f32 = 0.20; // seconds after a beat to test for a loudness drop

/// Build the obstacle course from the offline profile.
///
/// `dist` is the cumulative-distance LUT the mode already integrates (one entry
/// per analysis hop). `min_gap_m` is the minimum spacing between obstacles in
/// metres; it MUST exceed one clear-animation's travel so windows can't overlap.
pub fn build_course(p: &Profile, dist: &[f32], dur: f32, min_gap_m: f32) -> Vec<Ev> {
    // Accent threshold near the 90th percentile of beat strength.
    let mut st: Vec<f32> = p.beats.iter().map(|b| b.strength).collect();
    st.sort_by(|a, b| a.total_cmp(b));
    let threshold = if st.is_empty() {
        3.9
    } else {
        st[(st.len() * 90 / 100).min(st.len() - 1)].clamp(3.0, 3.9)
    };

    let mut out: Vec<Ev> = Vec::new();
    for b in &p.beats {
        if b.t < 1.2 || b.t > dur - 1.2 {
            continue;
        }
        // The beat channel IS the bass-onset strength; normalise it to 0..1.
        let bass = ((b.strength - 1.3) / 2.7).clamp(0.0, 1.0);
        let mid = p.mid_at(b.t);
        let treb = p.treble_at(b.t);
        let drop = p.loudness_at(b.t) - p.loudness_at(b.t + LEAD_DROP);
        let kind = if drop > 0.24 && bass < 0.5 {
            Kind::Pit
        } else if bass >= 0.5 {
            Kind::Block
        } else if treb >= mid {
            Kind::Wave
        } else {
            Kind::Loop
        };
        let e = Ev {
            d: at(dist, p.hop_dt, b.t),
            t: b.t,
            kind,
            strength: b.strength,
            accent: b.strength >= threshold,
        };
        match out.last_mut() {
            Some(prev) if e.d - prev.d < min_gap_m => {
                if e.strength > prev.strength {
                    *prev = e; // keep the stronger hit; drop the crowd-in
                }
            }
            _ => out.push(e),
        }
    }

    debug_assert!(
        out.windows(2).all(|w| w[1].d - w[0].d >= min_gap_m - 0.001),
        "course events must be at least min_gap_m apart — the non-overlap guarantee"
    );
    out
}

#[cfg(test)]
pub fn test_track() -> crate::track::Track {
    let sr = 8000;
    let pcm = vec![0.; sr as usize * 30];
    let mut profile = Profile::analyze(&pcm, sr);
    profile.rms.fill(1.);
    profile.max_rms = 1.;
    profile.mid.fill(0.31);
    profile.treb.fill(0.21);
    profile.beats = (0..38)
        .map(|i| crate::track::Beat {
            t: 1.36 + i as f32 * 0.708,
            strength: if i % 4 == 3 { 1.7 } else { 3.8 },
        })
        .collect();
    crate::track::Track {
        name: String::new(),
        pcm,
        stereo: None,
        sr,
        profile,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::Beat;

    #[test]
    fn keep_real_onsets_and_clear_animation_windows() {
        let mut p = Profile::analyze(&vec![0.0; 48_000 * 6], 48_000);
        p.beats = [(1.513, 2.0), (1.799, 3.0), (2.897, 3.5), (3.986, 2.3)]
            .into_iter()
            .map(|(t, strength)| Beat { t, strength })
            .collect();
        let lut = distances(&p, 22.0);
        let events = build_course(&p, &lut, 6.0, 14.0);
        assert_eq!(
            events.iter().map(|e| e.t).collect::<Vec<_>>(),
            [1.799, 2.897, 3.986]
        );
        assert!(events.windows(2).all(|w| w[1].d - w[0].d >= 14.0));
        for ev in events {
            assert!((ev.d - 13.2 * ev.t).abs() < 1e-4);
        }
    }
}
