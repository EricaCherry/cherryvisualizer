//! Moonlit storm layers with beat-triggered lightning.
use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{hash01, spec, with_alpha};
use crate::track::Track;
use crate::view;

pub struct Clouds {
    phase: f32,
    flash: f32,
    bolt_seed: i32,
    bolt_x: f32,
    drift: f32,
    cover: f32,
    lightning: f32,
}

impl Clouds {
    pub fn new() -> Self {
        Clouds {
            phase: 0.0,
            flash: 0.0,
            bolt_seed: 1,
            bolt_x: 0.5,
            drift: 1.0,
            cover: 1.0,
            lightning: 1.0,
        }
    }
}

impl Mode for Clouds {
    fn name(&self) -> &'static str {
        "Clouds"
    }
    fn about(&self) -> &'static str {
        "A drifting night cloud deck — mids are the wind, bass glows inside the storm, big beats strike lightning."
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Drift", self.drift, 0.0, 3.0),
            Param::float("Cover", self.cover, 0.3, 1.5),
            Param::int("Lightning", self.lightning as i32, 0, 1),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Drift" => self.drift = v,
            "Cover" => self.cover = v,
            "Lightning" => self.lightning = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.bolt_seed = 1;
        self.phase = 0.0;
        self.flash = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        self.phase += ctx.dt * (0.004 + ctx.feat.mid * 0.020) * self.drift;
        self.flash = (self.flash - ctx.dt * 5.0).max(0.0);
        if self.lightning > 0.5
            && let Some(s) = ctx.feat.beat
            && s > 2.1
            && self.flash < 0.3
        {
            self.flash = (s * 0.30).min(0.9);
            self.bolt_seed = self.bolt_seed.wrapping_add(1);
            self.bolt_x = 0.2 + hash01(self.bolt_seed * 17) * 0.6;
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let (sw, sh) = (view::screen_w(), view::screen_h());
        crate::atmosphere::draw(
            crate::atmosphere::Scene::Clouds,
            ctx,
            vec4(self.phase, self.cover, self.flash, self.bolt_x),
        );
        // The bolt itself, over the deck while the flash is fresh.
        if self.flash > 0.25 {
            let a = ((self.flash - 0.25) / 0.65).min(1.0);
            let (mut x, mut y) = (self.bolt_x * sw, sh * 0.30);
            for k in 0..7 {
                let nx = x + (hash01(self.bolt_seed * 31 + k * 7) - 0.5) * sw * 0.06;
                let ny = y + sh * (0.07 + hash01(self.bolt_seed * 13 + k * 5) * 0.04);
                draw_line(
                    x,
                    y,
                    nx,
                    ny,
                    (sh * 0.004).max(1.5),
                    with_alpha(spec(), a * 0.9),
                );
                // A dim fork now and then.
                if hash01(self.bolt_seed * 7 + k * 11) > 0.6 {
                    let fx = nx + (hash01(self.bolt_seed * 5 + k) - 0.5) * sw * 0.08;
                    draw_line(
                        nx,
                        ny,
                        fx,
                        ny + sh * 0.05,
                        (sh * 0.002).max(1.0),
                        with_alpha(spec(), a * 0.45),
                    );
                }
                x = nx;
                y = ny;
            }
        }
    }
}
