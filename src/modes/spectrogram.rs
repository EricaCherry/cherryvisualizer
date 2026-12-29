//! Spectrogram — a scrolling time/frequency waterfall in the master palette.
//!
//! Every frame the current 32-band spectrum becomes one column; columns scroll
//! left so the newest is at the right edge. Low frequencies sit at the bottom.
//! The heat ramp is the shared energy grade re-keyed so quiet bins recede into
//! the ink floor and only loud bins climb to amber and cream — no blue->red
//! rainbow. It opts out of the persistence trails (it IS the time axis) but
//! still takes the shared vignette so it matches the family.

use macroquad::prelude::*;

use crate::analysis::N_BANDS;
use crate::modes::{FrameCtx, Mode, Param};
use crate::style;
use crate::track::Track;
use crate::view::{AH, AW, View};

pub struct Spectrogram {
    cols: std::collections::VecDeque<[f32; N_BANDS]>,
    /// Slow per-band envelope — sustained energy settles here so only the
    /// transient ABOVE it burns warm (keeps the ever-loud bass from amber).
    env: [f32; N_BANDS],
    /// Pre-smoothed column actually pushed — the scroll keeps every frame
    /// forever, so single-frame noise must be damped BEFORE it fossilises.
    disp: [f32; N_BANDS],
    width: usize,
    /// Accumulator for the fixed 60 Hz column cadence (decoupled from the
    /// render rate, so "History" spans the same real time at 30 or 60 fps).
    acc: f32,
}

impl Spectrogram {
    pub fn new() -> Self {
        Spectrogram {
            cols: std::collections::VecDeque::new(),
            env: [0.0; N_BANDS],
            disp: [0.0; N_BANDS],
            width: 260,
            acc: 0.0,
        }
    }
}

/// Intensity (0..1) -> heat. Quiet bins go TRANSPARENT so the graded backdrop
/// shows through as negative space (a bimodal panel, not a wall of teal); loud
/// bins climb teal -> amber, and only true transients reach cream.
fn heat(v: f32) -> Color {
    let v = v.clamp(0.0, 0.94); // cap so it never floods to a full cream band
    let presence = style::smoothstep(0.0, 0.30, v); // 0 quiet (clear) .. 1 loud
    style::with_alpha(style::grade(v * v), presence) // v*v: only loud climbs out
}

impl Mode for Spectrogram {
    fn name(&self) -> &'static str {
        "Spectrogram"
    }

    fn about(&self) -> &'static str {
        "A time/frequency waterfall graded like heat — quiet recedes, loud burns amber."
    }

    fn params(&self) -> Vec<Param> {
        vec![Param::int("History", self.width as i32, 80, 480)]
    }

    fn set_param(&mut self, name: &str, v: f32) {
        if name == "History" {
            self.width = (v.round() as usize).max(8);
        }
    }

    fn reset(&mut self, _track: &Track) {
        self.cols.clear();
        self.env = [0.0; N_BANDS];
        self.disp = [0.0; N_BANDS];
        self.acc = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        let mut col = [0.0f32; N_BANDS];
        for i in 0..N_BANDS {
            // ^1.1 pushes quiet bins down toward the ink floor (bimodal panel).
            let raw = ctx.feat.bands[i].powf(1.1);
            // Show the level ABOVE a slow per-band envelope (plus a small floor),
            // so sustained loud bass settles to teal and the quiet noise stays ink.
            self.env[i] += (raw - self.env[i]) * (1.0 - (-dt * 3.0).exp());
            col[i] = ((raw - 0.3 * self.env[i] - 0.05).max(0.0) * 1.4).min(1.0);
            // One light EMA before the column is frozen into the scroll, so a
            // single-frame blip can't streak across it.
            self.disp[i] += (col[i] - self.disp[i]) * (1.0 - (-dt / 0.07).exp());
        }
        // Columns freeze into the scroll on a fixed 60 Hz cadence, not once per
        // render frame — a 30 fps export scrolls at the same speed and spans
        // the same seconds as the 60 fps live view.
        self.acc += dt;
        while self.acc >= 1.0 / 60.0 {
            self.acc -= 1.0 / 60.0;
            self.cols.push_back(self.disp);
        }
        while self.cols.len() > self.width {
            self.cols.pop_front();
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);

        let cw = (AW - 1.58) / self.width as f32;
        let rh = (AH - 1.48) / N_BANDS as f32;
        let n = self.cols.len();
        let start_x = AW - 0.43 - n as f32 * cw; // right-aligned (newest at right)
        for (ci, col) in self.cols.iter().enumerate() {
            let x = start_x + ci as f32 * cw;

            // The newest handful of columns are the live hero edge — a touch
            // hotter so the warm leading band reads.
            let live = if (n - ci) as f32 <= 4.0 { 1.06 } else { 1.0 };
            for b in 0..N_BANDS {
                let val = col[b] * live;
                if val < 0.06 {
                    continue; // below the presence floor — skip the draw call
                }
                let y_top = 0.84 + (b + 1) as f32 * rh;
                v.rect(x, y_top, cw + 0.01, rh + 0.01, heat(val));
            }
        }

        let top = (ctx.track.sr as f32 * 0.5).min(20000.);
        let text = style::with_alpha(style::spec(), 0.78);
        for hz in [
            20., 50., 100., 200., 500., 1000., 2000., 5000., 10000., 20000.,
        ] {
            if hz > top {
                continue;
            }
            let y = 0.84 + (hz / 20.0_f32).ln() / (top / 20.).ln() * rh * N_BANDS as f32;
            let label = if hz < 1000. {
                format!("{hz:.0}")
            } else {
                format!("{:.0}k", hz / 1000.)
            };
            v.label(0.63, y, &label, 0.22, text);
            v.line(
                1.15,
                y,
                AW - 0.43,
                y,
                1.,
                style::with_alpha(style::spec(), 0.13),
            );
        }
        for i in 0..=self.width / 60 {
            let x = AW - 0.43 - i as f32 * 60. * cw;
            v.line(
                x,
                0.84,
                x,
                AH - 0.64,
                1.,
                style::with_alpha(style::teal(), 0.25),
            );
            v.label(
                x,
                0.46,
                &if i == 0 {
                    "Now".to_owned()
                } else {
                    format!("-{i}s")
                },
                0.205,
                text,
            );
        }
        v.label(0.63, 8.54, "Hz", 0.19, text);
    }
}
