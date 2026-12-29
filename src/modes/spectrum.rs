//! Calibrated logarithmic bars with falling peak markers and a reflected floor.
use macroquad::prelude::*;

use crate::analysis::N_BANDS;
use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{grade, spec, teal, teal_deep, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

pub struct Spectrum {
    heights: [f32; N_BANDS],
    caps: [f32; N_BANDS],
    cap_vel: [f32; N_BANDS],
    flash: f32,
    gap: f32,    // cosmetic bar spacing
    height: f32, // cosmetic display scale on the bar height
}

impl Spectrum {
    pub fn new() -> Self {
        Spectrum {
            heights: [0.0; N_BANDS],
            caps: [0.0; N_BANDS],
            cap_vel: [0.0; N_BANDS],
            flash: 0.0,
            gap: 0.22,
            height: 1.0,
        }
    }
}

impl Mode for Spectrum {
    fn name(&self) -> &'static str {
        "Spectrum"
    }

    fn about(&self) -> &'static str {
        "Logarithmic frequency bands with peak hold and a reflected floor."
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Bar height", self.height, 0.5, 1.3),
            Param::float("Bar gap", self.gap, 0.0, 0.6),
        ]
    }

    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Bar height" => self.height = v,
            "Bar gap" => self.gap = v,
            _ => {}
        }
    }

    fn reset(&mut self, _track: &Track) {
        self.heights = [0.0; N_BANDS];
        self.caps = [0.0; N_BANDS];
        self.cap_vel = [0.0; N_BANDS];
        self.flash = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        self.flash = (self.flash - dt * 3.0).max(0.0);
        if let Some(s) = ctx.feat.beat
            && s > 1.8
        {
            self.flash = self.flash.max((s * 0.22).min(0.6));
        }
        // Bars track the analysis bands DIRECTLY — the single smoothing already
        // happened once in analysis.rs (the AnalyserNode EMA). No second EMA.
        for i in 0..N_BANDS {
            self.heights[i] = ctx.feat.bands[i];
            // Peak cap: snaps up to the bar, then falls under gravity.
            if self.heights[i] >= self.caps[i] {
                self.caps[i] = self.heights[i];
                self.cap_vel[i] = 0.0;
            } else {
                self.cap_vel[i] -= 2.4 * dt;
                self.caps[i] = (self.caps[i] + self.cap_vel[i] * dt).max(self.heights[i]);
            }
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);
        if self.flash > 0.001 {
            v.rect(0.0, AH, AW, AH, with_alpha(teal_deep(), self.flash * 0.05));
        }

        let base = 1.66;
        let max_h = 6.4 * self.height;
        let margin = 0.78;
        let slot = (AW - margin * 2.) / N_BANDS as f32;
        for j in 0..=4 {
            let y = base + j as f32 * 1.60;
            v.line(margin, y, AW - margin, y, 1., with_alpha(teal(), 0.11));
        }
        let top = (ctx.track.sr as f32 * 0.5).min(20000.);
        for hz in [
            25., 50., 100., 250., 500., 1000., 2000., 5000., 10000., 16000.,
        ] {
            if hz > top {
                continue;
            }
            let x = margin + (hz / 20.0_f32).ln() / (top / 20.).ln() * (AW - 2. * margin);
            let label = if hz < 1000. {
                format!("{hz:.0}")
            } else {
                format!("{:.0}k", hz / 1000.)
            };
            v.label(x, 0.48, &label, 0.205, with_alpha(spec(), 0.75));
            v.line(x, base - 0.06, x, base - 0.19, 1., with_alpha(spec(), 0.4));
        }
        for i in 0..N_BANDS {
            let e = self.heights[i];
            let w = slot * (1. - self.gap);
            let x = margin + slot * (i as f32 + 0.5) - w * 0.5;
            let h = (e * max_h).clamp(0.035, 6.74);
            let tint = grade(0.38 + e * 0.57);
            v.ramp(x, base + h, w, h, tint, teal_deep());
            v.ramp(
                x,
                base - 0.06,
                w,
                0.85 * e,
                with_alpha(tint, 0.42),
                with_alpha(tint, 0.),
            );
            v.rect(x, base + h, w, 0.025, with_alpha(spec(), 0.35 + e * 0.3));
            if self.caps[i] > 0.02 {
                let cap = (self.caps[i] * max_h).min(6.74);
                v.rect(x, base + cap + 0.10, w, 0.032, with_alpha(spec(), 0.82));
            }
        }
    }
}
