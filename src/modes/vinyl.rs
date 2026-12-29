//! Vinyl — a spinning record whose grooves trace the live waveform. Loudness
//! drags the platter faster, the outer grooves ride the treble and the inner the
//! bass, an amber label pulses on the beat, and a tonearm rests on the edge.

use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, ink, mix, slate, spec, teal, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

pub struct Vinyl {
    angle: f32,
    label_pulse: f32,
    rpm: f32,
    groove: f32,
}

impl Vinyl {
    pub fn new() -> Self {
        Vinyl {
            angle: 0.0,
            label_pulse: 0.0,
            rpm: 33.0,
            groove: 0.7,
        }
    }
}

impl Mode for Vinyl {
    fn name(&self) -> &'static str {
        "Vinyl"
    }
    fn about(&self) -> &'static str {
        "A spinning record whose grooves trace the live waveform; loudness drags the platter."
    }
    fn trail(&self) -> f32 {
        0.06
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("RPM", self.rpm, 12.0, 60.0),
            Param::float("Groove depth", self.groove, 0.1, 1.6),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "RPM" => self.rpm = v,
            "Groove depth" => self.groove = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.angle = 0.0;
        self.label_pulse = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        // rms is already smoothed once upstream (analysis), so read it directly.
        self.angle += dt * std::f32::consts::TAU * (self.rpm / 60.0) * (0.6 + ctx.feat.rms * 0.8);
        self.label_pulse = (self.label_pulse - ctx.dt * 3.0).max(0.0);
        if let Some(s) = ctx.feat.beat {
            self.label_pulse = self.label_pulse.max((s * 0.3).min(0.6));
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);
        let (cx, cy) = (AW * 0.5, AH * 0.5);
        let outer = 3.68;
        v.ramp(1.6, 8.55, 12.8, 8.10, mix(slate(), teal(), 0.17), ink());
        for k in 0..4 {
            let x = if k % 2 == 0 { 1.92 } else { 14.08 };
            let y = if k < 2 { 0.78 } else { 8.22 };
            v.circle(x, y, 0.09, ink());
            v.circle(x, y, 0.05, slate());
        }
        v.circle(cx, cy - 0.06, outer + 0.17, ink());
        v.dial(cx, cy, outer + 0.09, 0.058, mix(teal(), spec(), 0.5));
        for k in 0..144 {
            let th = k as f32 * std::f32::consts::TAU / 144. + self.angle;
            v.circle(
                cx + th.cos() * (outer + 0.02),
                cy + th.sin() * (outer + 0.02),
                0.023,
                spec(),
            );
        }
        let wave = ctx.wave;
        let norm = 1.0; // calibrated PCM scale; loudness enters via the rms factor below

        // Disc body: a dark filled platter with a faint sheen ring.
        v.circle(cx, cy, outer, mix(ink(), slate(), 0.75));
        v.circle(cx, cy, outer * 0.66, mix(ink(), slate(), 0.45));

        // Grooves: concentric segmented circles, radius perturbed by the PCM, so
        // the record literally traces the waveform. Outer = treble, inner = bass.
        let rings = 58;
        let segs = 160;
        for r in 0..rings {
            let fr = r as f32 / (rings - 1) as f32;
            let base_r = 1.05 + fr * (outer - 1.05);
            let energy = 0.18
                + if fr > 0.5 {
                    ctx.feat.treble
                } else {
                    ctx.feat.bass
                };

            let mut prev: Option<(f32, f32)> = None;
            for s in 0..=segs {
                let a = s as f32 / segs as f32 * std::f32::consts::TAU + self.angle;
                let wi = ((s % segs) * wave.len() / segs + r * 10) % wave.len();
                let sheen = (a + 0.65).cos().abs().powi(13);
                let c = with_alpha(
                    mix(grade(energy * 0.85), spec(), sheen * 0.55),
                    0.34 + sheen * 0.49,
                );
                let rr = base_r + wave[wi] * norm * self.groove * 0.12 * (0.6 + ctx.feat.rms * 0.8);
                let p = (cx + a.cos() * rr, cy + a.sin() * rr);
                if let Some((px, py)) = prev {
                    v.line(px, py, p.0, p.1, v.s(0.014).max(0.7), c);
                }
                prev = Some(p);
            }
        }

        // The label (amber) pulses on the beat; the spindle is the spec hero.
        let lr = 0.95 * (1.0 + self.label_pulse * 0.1);
        v.circle(cx, cy, lr, amber());
        v.circle(cx, cy, lr * 0.66, mix(amber(), spec(), 0.3));
        style::glow_core(&v, cx, cy, 0.1, spec());

        // Tonearm resting on the outer edge (upper-right).
        v.dial(cx, cy, lr * 0.82, 0.018, spec());
        v.circle(cx, cy, 0.115, ink());
        v.circle(cx, cy, 0.061, spec());
        v.circle(
            cx + self.angle.cos() * 0.43,
            cy + self.angle.sin() * 0.43,
            0.12,
            ink(),
        );
        let base = (12.85, 7.2);
        let tip = (
            cx + 3.45 - ctx.time / ctx.track.duration() * 1.98,
            cy - 0.58,
        );
        for (r, col) in [
            (0.53, ink()),
            (0.46, teal()),
            (0.40, slate()),
            (0.25, spec()),
        ] {
            v.circle(base.0, base.1, r, col);
        }
        for (w, col, off) in [
            (0.19, ink(), 0.04),
            (0.12, spec(), 0.),
            (0.045, teal(), -0.02),
        ] {
            v.line(base.0 + off, base.1, 12. + off, 4.55, v.s(w), col);
            v.line(12. + off, 4.55, tip.0, tip.1, v.s(w), col);
        }
        v.rect(tip.0 - 0.2, tip.1 + 0.17, 0.52, 0.34, ink());
        v.rect(tip.0 - 0.17, tip.1 + 0.14, 0.46, 0.18, amber());
        v.circle(tip.0, tip.1 - 0.09, 0.05, spec());
    }
}
