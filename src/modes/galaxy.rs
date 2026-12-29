use crate::modes::{FrameCtx, Mode, Param};
use crate::track::Track;
use macroquad::prelude::*;

pub struct Galaxy {
    rot: f32,
    pulse: f32,
    spin: f32,
    n: i32,
    arms: i32,
}

impl Galaxy {
    pub fn new() -> Self {
        Galaxy {
            rot: 0.0,
            pulse: 0.0,
            spin: 1.0,
            n: 700,
            arms: 3,
        }
    }
}

impl Mode for Galaxy {
    fn name(&self) -> &'static str {
        "Galaxy"
    }
    fn about(&self) -> &'static str {
        "A spiral of stars wheeling around a glowing core — mids spin it, treble twinkles."
    }
    fn params(&self) -> Vec<Param> {
        vec![
            Param::int("Stars", self.n, 200, 900),
            Param::float("Spin", self.spin, 0.0, 2.5),
            Param::int("Arms", self.arms, 2, 5),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Stars" => {
                self.n = (v.round() as i32).clamp(200, 900);
            }
            "Spin" => self.spin = v,
            "Arms" => {
                self.arms = (v.round() as i32).clamp(2, 5);
            }
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.rot = 0.0;
        self.pulse = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        self.rot += ctx.dt * (0.035 + ctx.feat.mid * 0.145) * self.spin;
        self.pulse = (self.pulse - ctx.dt * 3.0).max(0.0);
        if let Some(s) = ctx.feat.beat
            && s > 1.8
        {
            self.pulse = (s * 0.3).min(0.6);
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        crate::atmosphere::draw(
            crate::atmosphere::Scene::Galaxy,
            ctx,
            vec4(self.rot, self.arms as f32, self.n as f32 / 650., self.pulse),
        );
    }
}
