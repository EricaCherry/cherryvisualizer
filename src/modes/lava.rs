use crate::modes::{FrameCtx, Mode, Param};
use crate::track::Track;
use macroquad::prelude::*;

pub struct Lava {
    beat_pulse: f32,
    heat: f32,
    wobble: f32,
    n: i32,
}

impl Lava {
    pub fn new() -> Self {
        Lava {
            beat_pulse: 0.0,
            heat: 1.0,
            wobble: 1.0,
            n: 8,
        }
    }
}

impl Mode for Lava {
    fn name(&self) -> &'static str {
        "Lava Lamp"
    }
    fn about(&self) -> &'static str {
        "Gooey blobs drifting up and down, swelling with the bass and popping on the beat."
    }
    fn params(&self) -> Vec<Param> {
        vec![
            Param::int("Blobs", self.n, 4, 12),
            Param::float("Heat", self.heat, 0.0, 2.0),
            Param::float("Wobble", self.wobble, 0.0, 2.0),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Blobs" => {
                self.n = (v.round() as i32).clamp(4, 12);
            }
            "Heat" => self.heat = v,
            "Wobble" => self.wobble = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.beat_pulse = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        let feat = ctx.feat;
        self.beat_pulse = (self.beat_pulse - dt * 3.0).max(0.0);
        if let Some(s) = feat.beat
            && s > 1.8
        {
            self.beat_pulse = 0.4;
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        crate::atmosphere::draw(
            crate::atmosphere::Scene::Lava,
            ctx,
            vec4(self.n as f32, self.heat, self.wobble, self.beat_pulse),
        );
    }
}
