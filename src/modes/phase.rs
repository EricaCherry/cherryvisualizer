//! Mid/side vectorscope for stereo tracks. A mono track uses delay embedding.
use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, mix, spec, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

const POINTS: usize = 720;
const SQRT_HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

pub struct PhaseScope {
    lag: f32,
    zoom: f32,
}

impl PhaseScope {
    pub fn new() -> Self {
        PhaseScope {
            lag: 192.0,
            zoom: 1.4,
        }
    }
}

impl Mode for PhaseScope {
    fn name(&self) -> &'static str {
        "Phase Scope"
    }
    fn about(&self) -> &'static str {
        "Stereo mid/side vectorscope. Mono uses a delayed copy to trace the orbit."
    }
    fn trail(&self) -> f32 {
        0.16
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::int("Mono lag", self.lag as i32, 32, 512),
            Param::float("Zoom", self.zoom, 0.5, 2.6),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Mono lag" => self.lag = v,
            "Zoom" => self.zoom = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {}

    fn update(&mut self, _ctx: &FrameCtx) {}

    fn draw(&self, ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);
        let feat = ctx.feat;
        let wave = ctx.wave;
        let (cx, cy) = (AW * 0.5, AH * 0.5);
        let lag = (self.lag as usize).clamp(1, wave.len() / 2);
        let n = POINTS.min(wave.len() - lag);
        let scale = 2.6 * self.zoom;
        let lim = AH * 0.5 - 0.35; // keep the beam inside the frame

        for radius in [0.9, 1.8, 2.7, 3.6] {
            v.dial(cx, cy, radius, 0.016, with_alpha(style::teal(), 0.21));
        }
        for k in 0..72 {
            let angle = k as f32 * std::f32::consts::TAU / 72.;
            let (sy, sx) = angle.sin_cos();
            let r = if k % 9 == 0 {
                0.
            } else if k % 3 == 0 {
                3.35
            } else {
                3.5
            };
            v.line(
                cx + sx * r,
                cy + sy * r,
                cx + sx * 3.6,
                cy + sy * 3.6,
                1.,
                with_alpha(style::teal(), 0.33),
            );
        }
        for (x, y, name) in [
            (-2.8, 2.8, "L"),
            (2.8, 2.8, "R"),
            (0., 3.95, "M"),
            (3.95, 0., "S"),
        ] {
            v.label(cx + x, cy + y, name, 0.23, with_alpha(spec(), 0.74));
        }
        let center = (ctx.time * ctx.track.sr as f32).round() as isize;
        let gain = ctx.track.profile.analysis_gain;
        // The orbit: signal vs its echo, rotated onto the M/S axes. Two passes —
        // a wide soft halo under a hot core — give the trace a phosphor body.
        let e = (feat.rms * 1.1).min(1.0);
        let beam = grade(0.43 + e * 0.24);
        let mut prev: Option<(f32, f32)> = None;
        let mut head = (cx, cy);
        for k in 0..n {
            let (a, b) = if let Some(lr) = &ctx.track.stereo {
                let frame = center + k as isize - (n / 2) as isize;
                if frame < 0 || frame as usize >= lr.len() / 2 {
                    (0., 0.)
                } else {
                    let i = frame as usize * 2;
                    (lr[i] * gain, lr[i + 1] * gain)
                }
            } else {
                let i = k + (wave.len() - lag - n) / 2;
                (wave[i], wave[i + lag])
            };
            let mx = ((b - a) * SQRT_HALF * scale).clamp(-lim, lim);
            let my = ((a + b) * SQRT_HALF * scale).clamp(-lim, lim);
            let (x, y) = (cx + mx, cy + my);
            if let Some((px, py)) = prev {
                // Faster beam = dimmer trace (CRT physics) — long throws thin out.
                let dist = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                let al = (0.95 - dist * 0.45).clamp(0.22, 0.95);
                v.line(px, py, x, y, v.s(0.10), with_alpha(beam, al * 0.38));
                v.line(
                    px,
                    py,
                    x,
                    y,
                    v.s(0.042),
                    with_alpha(mix(beam, spec(), 0.3), al),
                );
            }
            prev = Some((x, y));
            head = (x, y);
        }

        // The beam head burns hottest — the one hero glow.
        style::glow_core(&v, head.0, head.1, 0.08 + feat.rms * 0.06, amber());
    }
}
