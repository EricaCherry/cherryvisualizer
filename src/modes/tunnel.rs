//! Tunnel — the demoscene staple: concentric rings rushing the camera, twisting
//! on the treble and punching into warp on the beat. Pure 2D projection.

use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

const N: usize = 40;
const SEG: usize = 24;
const NEAR: f32 = 0.45;
const FAR: f32 = 16.0;

pub struct Tunnel {
    rings: Vec<f32>, // z-depths, evenly spaced, recycled
    spin: f32,
    warp: f32,
    speed: f32,
    twist: f32,
}

impl Tunnel {
    pub fn new() -> Self {
        let mut t = Tunnel {
            rings: Vec::new(),
            spin: 0.0,
            warp: 0.0,
            speed: 5.0,
            twist: 1.0,
        };
        t.respawn();
        t
    }

    fn respawn(&mut self) {
        self.rings.clear();
        for i in 0..N {
            self.rings.push(NEAR + (i as f32 / N as f32) * (FAR - NEAR));
        }
    }
}

impl Mode for Tunnel {
    fn name(&self) -> &'static str {
        "Tunnel"
    }
    fn about(&self) -> &'static str {
        "Demoscene rings rushing the camera; treble twists them, beats punch to warp."
    }
    fn trail(&self) -> f32 {
        0.18
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Speed", self.speed, 1.5, 10.0),
            Param::float("Twist", self.twist, 0.0, 3.0),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Speed" => self.speed = v,
            "Twist" => self.twist = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.respawn();
        self.spin = 0.0;
        self.warp = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        self.warp = (self.warp - dt * 2.2).max(0.0);
        if let Some(s) = ctx.feat.beat {
            self.warp = self.warp.max((s * 0.5).min(1.4));
        }
        self.spin += dt * (0.3 + ctx.feat.treble * 1.6) * self.twist;
        let v = self.speed * (0.4 + ctx.feat.rms * 1.8) * (1.0 + self.warp);
        for z in &mut self.rings {
            *z -= v * dt;
            if *z <= NEAR {
                *z += FAR - NEAR;
            }
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        // Content only — the shared pipeline owns the backdrop + finish.
        let v = View::fit_world(AW, AH);
        let feat = ctx.feat;
        let cx = AW * 0.5 + (ctx.time * 0.43).sin() * 1.3;
        let cy = AH * 0.5 + (ctx.time * 0.77).cos() * 0.65;
        let focal = AW * 0.51;
        for &z in &self.rings {
            let depth = 1. - z / FAR;
            let r = focal / z;
            let a = (depth * 1.46).clamp(0., 1.);
            let twist = self.spin * 0.28 + self.twist * z * 0.17;
            let point = |k: usize| {
                let angle = k as f32 / SEG as f32 * std::f32::consts::TAU + twist;
                let e = feat.bands[(k % SEG) * feat.bands.len() / SEG];
                let rad = r * (1. + e * 0.12 + (angle * 6. + self.spin).cos() * 0.073);
                (cx + angle.cos() * rad, cy + angle.sin() * rad)
            };
            let radius = v.s((r * 0.014).clamp(0.016, 0.13));
            for k in 0..SEG {
                let (x, y) = point(k);
                let (nx, ny) = point(k + 1);
                let e = feat.bands[k * feat.bands.len() / SEG];
                let c = grade(0.34 + e * 0.32 + feat.rms * 0.11 + self.warp * 0.12);
                let end = if k % 3 == 0 { 0.82 } else { 0.96 };
                v.line(
                    x,
                    y,
                    x + (nx - x) * end,
                    y + (ny - y) * end,
                    radius * 2.7,
                    with_alpha(c, a * 0.14),
                );
                v.line(
                    x,
                    y,
                    x + (nx - x) * end,
                    y + (ny - y) * end,
                    radius,
                    with_alpha(c, a),
                );
                if k % 3 == 0 {
                    v.circle(x, y, (r * 0.017).min(0.11), with_alpha(style::spec(), a));
                }
            }
        }
        style::glow_core(&v, cx, cy, 0.13 + self.warp * 0.15, amber());
    }
}
