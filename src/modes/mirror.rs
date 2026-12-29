//! Mirrored Bars — the spectrum reflected above and below a centre line so the
//! bars open into a symmetric band. Same Web-Audio dB band levels as Spectrum;
//! every bar is coloured by its own level (energy = colour).

use macroquad::prelude::*;

use crate::analysis::N_BANDS;
use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{grade, spec, teal_deep, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

pub struct Mirror {
    heights: [f32; N_BANDS],
    height: f32,
    gap: f32,
}

impl Mirror {
    pub fn new() -> Self {
        Mirror {
            heights: [0.0; N_BANDS],
            height: 1.0,
            gap: 0.26,
        }
    }
}

impl Mode for Mirror {
    fn name(&self) -> &'static str {
        "Mirrored Bars"
    }
    fn about(&self) -> &'static str {
        "The spectrum mirrored above and below a centre line — a symmetric bar field."
    }
    fn trail(&self) -> f32 {
        0.12
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Bar height", self.height, 0.5, 1.2),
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

    fn reset(&mut self, _t: &Track) {
        self.heights = [0.0; N_BANDS];
    }

    fn update(&mut self, ctx: &FrameCtx) {
        // Bars track the analysis bands directly (single smoothing is upstream).
        for i in 0..N_BANDS {
            self.heights[i] = ctx.feat.bands[i];
        }
    }

    fn draw(&self, _ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);
        let cy = AH * 0.5;
        let width = 14.6;
        let slot = width / (2 * N_BANDS) as f32;
        let bw = slot * (1. - self.gap);
        for i in 0..N_BANDS {
            let e = self.heights[i];
            let h = (3.65 * self.height * e).clamp(0.05, 4.1);
            let c = grade(0.42 + e * 0.49);
            let center = with_alpha(spec(), 0.45 + e * 0.5);
            for sign in [-1., 1.] {
                let x = AW * 0.5 + sign * (i as f32 + 0.5) * slot - bw * 0.5;
                v.ramp(x, cy + h, bw, h, c, center);
                v.ramp(x, cy, bw, h, center, c);
                for j in 1..(h / 0.16) as i32 {
                    for y in [cy + 0.16 * j as f32, cy - 0.16 * j as f32] {
                        v.rect(x, y, bw, 0.026, with_alpha(teal_deep(), 0.74));
                    }
                }
            }
        }
        v.rect(0.6, cy + 0.015, AW - 1.2, 0.03, with_alpha(spec(), 0.82));
    }
}
