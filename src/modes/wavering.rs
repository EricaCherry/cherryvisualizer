//! Wave Ring — the raw waveform wrapped into a circle (the classic "radial
//! waveform clock"). The PCM buffer is mirrored around the ring so the seam is
//! invisible; amplitude displaces the ring radially, loudness breathes the base
//! radius, mids slowly rotate the whole clock face, and beats flash a short-lived
//! outer halo. A steady drone reads as a smooth circle, a percussive hit as a
//! spiky star — the track's texture at a glance.

use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, ink, mix, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

const SEGS: usize = 512;

pub struct WaveRing {
    rot: f32,
    flash: f32,
    radius: f32,
    amp: f32,
    spin: f32,
}

impl WaveRing {
    pub fn new() -> Self {
        WaveRing {
            rot: 0.0,
            flash: 0.0,
            radius: 2.1,
            amp: 1.3,
            spin: 1.0,
        }
    }
}

impl Mode for WaveRing {
    fn name(&self) -> &'static str {
        "Wave Ring"
    }
    fn about(&self) -> &'static str {
        "The waveform wrapped into a breathing ring — drones circle smooth, hits spike into stars."
    }
    fn trail(&self) -> f32 {
        0.13
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Radius", self.radius, 1.2, 3.0),
            Param::float("Amplitude", self.amp, 0.4, 2.6),
            Param::float("Spin", self.spin, 0.0, 2.5),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Radius" => self.radius = v,
            "Amplitude" => self.amp = v,
            "Spin" => self.spin = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.rot = 0.0;
        self.flash = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        self.rot += ctx.dt * (0.05 + ctx.feat.mid * 0.5) * self.spin;
        self.flash = (self.flash - ctx.dt * 3.5).max(0.0);
        if let Some(s) = ctx.feat.beat
            && s > 1.7
        {
            self.flash = (s * 0.28).min(0.7);
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);
        let feat = ctx.feat;
        let wave = ctx.wave;
        let (cx, cy) = (AW * 0.5, AH * 0.5);
        // Base radius breathes with loudness; capped so spikes stay on screen.
        let r0 = (self.radius * (0.85 + feat.rms * 0.35)).min(3.2);
        let max_spike = (AH * 0.5 - 0.4 - r0).max(0.4);

        // Bass bloom inside the ring.
        for &(rr, al) in &[(0.9f32, 0.10f32), (0.65, 0.16), (0.4, 0.24)] {
            v.circle(
                cx,
                cy,
                r0 * rr,
                with_alpha(mix(ink(), amber(), 0.55), al * feat.bass),
            );
        }

        // The ring: the wave MIRRORED around the circle (first half of the buffer
        // maps to 0..pi and reflects for pi..2pi), so the two ends of the sweep
        // meet on the same sample and there is no seam notch at angle zero.
        let half = wave.len();
        for k in 0..128 {
            let th = k as f32 * std::f32::consts::TAU / 128. + self.rot;
            let (sy, sx) = th.sin_cos();
            let m = wave[(k * half / 128).min(half - 1)];
            let r = (r0 + m * self.amp * 0.54).max(0.24);
            v.line(
                cx + sx * r0,
                cy + sy * r0,
                cx + sx * r,
                cy + sy * r,
                v.s(0.018),
                with_alpha(grade(0.52 + m.abs() * 0.32), 0.56),
            );
        }
        let sample = |k: usize| -> f32 {
            let f = k as f32 / SEGS as f32; // 0..1 around the ring
            let m = if f < 0.5 { f * 2.0 } else { (1.0 - f) * 2.0 };
            wave[((m * (half - 1) as f32) as usize).min(half - 1)]
        };
        let mut hero = (0usize, 0.0f32);
        let mut prev: Option<(f32, f32, f32)> = None;
        for k in 0..=SEGS {
            let kk = k % SEGS;
            let s = sample(kk);
            let a = s.abs().min(1.0);
            if a > hero.1 {
                hero = (kk, a);
            }
            let ang = kk as f32 / SEGS as f32 * std::f32::consts::TAU + self.rot;
            let r = (r0 + s * self.amp).clamp(0.3, r0 + max_spike);
            let (x, y) = (cx + ang.cos() * r, cy + ang.sin() * r);
            if let Some((px, py, pa)) = prev {
                let e = (a.max(pa) * 1.3 + feat.rms * 0.25).min(1.0);
                let c = grade(0.43 + e * 0.54);
                for k in 1..=3 {
                    let scale = 1. - k as f32 * 0.062;
                    v.line(
                        cx + (px - cx) * scale,
                        cy + (py - cy) * scale,
                        cx + (x - cx) * scale,
                        cy + (y - cy) * scale,
                        v.s(0.018),
                        with_alpha(c, 0.58 / k as f32),
                    );
                }
                v.line(px, py, x, y, v.s(0.032 + a * 0.033), c);
            }
            prev = Some((x, y, a));
        }

        // The loudest crest is the hero.
        if hero.1 > 0.12 {
            let ang = hero.0 as f32 / SEGS as f32 * std::f32::consts::TAU + self.rot;
            let r = (r0 + sample(hero.0) * self.amp).clamp(0.3, r0 + max_spike);
            style::glow_core(&v, cx + ang.cos() * r, cy + ang.sin() * r, 0.11, amber());
        }

        // Beat halo: a short-lived expanding ring outside the waveform.
        if self.flash > 0.01 {
            let rr = r0 + max_spike * (1.0 - self.flash) * 0.9 + 0.3;
            let segs = 64;
            for k in 0..segs {
                let a0 = k as f32 / segs as f32 * std::f32::consts::TAU;
                let a1 = (k + 1) as f32 / segs as f32 * std::f32::consts::TAU;
                v.line(
                    cx + a0.cos() * rr,
                    cy + a0.sin() * rr,
                    cx + a1.cos() * rr,
                    cy + a1.sin() * rr,
                    v.s(0.025),
                    with_alpha(grade(0.8), self.flash * 0.5),
                );
            }
        }
    }
}
