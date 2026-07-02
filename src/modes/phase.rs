//! Phase Scope — a vectorscope orbit. Classic XY scopes plot left vs right; the
//! track here is mono, so this uses the equally classic delay embedding: x is the
//! signal now, y is the signal a few milliseconds ago. Tonal material traces
//! slowly-precessing ellipses and figure-eights, noise fills a cloud, and kicks
//! throw the beam wide. Rotated 45 degrees (like a real vectorscope's M/S axes)
//! so correlated material reads as a level ellipse, not a diagonal streak.
//! The phosphor persistence comes free from the feedback pipeline.

use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, mix, spec, with_alpha};
use crate::track::Track;
use crate::view::{View, AH, AW};

const POINTS: usize = 720;
const SQRT_HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

pub struct PhaseScope {
    lag: f32,
    zoom: f32,
}

impl PhaseScope {
    pub fn new() -> Self {
        PhaseScope { lag: 192.0, zoom: 1.4 }
    }
}

impl Mode for PhaseScope {
    fn name(&self) -> &'static str {
        "Phase Scope"
    }
    fn about(&self) -> &'static str {
        "A vectorscope orbit — the signal against its own echo, tracing ellipses on a phosphor tube."
    }
    fn trail(&self) -> f32 {
        0.16
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::int("Lag", self.lag as i32, 32, 512),
            Param::float("Zoom", self.zoom, 0.5, 2.6),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Lag" => self.lag = v,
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

        // Graticule: a faint circle + crosshair, like a scope's etched screen.
        let gr = with_alpha(style::teal_deep(), 0.5);
        let segs = 48;
        for k in 0..segs {
            let a0 = k as f32 / segs as f32 * std::f32::consts::TAU;
            let a1 = (k + 1) as f32 / segs as f32 * std::f32::consts::TAU;
            let rr = 2.6;
            v.line(cx + a0.cos() * rr, cy + a0.sin() * rr, cx + a1.cos() * rr, cy + a1.sin() * rr, v.s(0.015), gr);
        }
        v.line(cx - 3.1, cy, cx + 3.1, cy, v.s(0.012), gr);
        v.line(cx, cy - 3.1, cx, cy + 3.1, v.s(0.012), gr);

        // The orbit: signal vs its echo, rotated onto the M/S axes. Two passes —
        // a wide soft halo under a hot core — give the trace a phosphor body.
        let e = (feat.rms * 1.1).min(1.0);
        let beam = grade(0.42 + e * 0.5);
        let mut prev: Option<(f32, f32)> = None;
        let mut head = (cx, cy);
        for k in 0..n {
            let a = wave[k];
            let b = wave[k + lag];
            let mx = ((a + b) * SQRT_HALF * scale).clamp(-lim, lim);
            let my = ((b - a) * SQRT_HALF * scale).clamp(-lim, lim);
            let (x, y) = (cx + mx, cy + my);
            if let Some((px, py)) = prev {
                // Faster beam = dimmer trace (CRT physics) — long throws thin out.
                let dist = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
                let al = (0.95 - dist * 0.45).clamp(0.22, 0.95);
                v.line(px, py, x, y, v.s(0.10), with_alpha(beam, al * 0.38));
                v.line(px, py, x, y, v.s(0.042), with_alpha(mix(beam, spec(), 0.3), al));
            }
            prev = Some((x, y));
            head = (x, y);
        }

        // The beam head burns hottest — the one hero glow.
        style::glow_core(&v, head.0, head.1, 0.08 + feat.rms * 0.06, amber());
    }
}
