//! VU Meters — a rack of analog needle meters (bass / mid / treble, or one big
//! master), swinging with real meter ballistics: the needle is a damped spring
//! with a ~300 ms integration, so it leans into sustained level and bounces off
//! transients exactly like the studio hardware. Peak lamps blink above the red
//! zone. The one deliberately skeuomorphic mode — a warm instrument panel.

use macroquad::prelude::*;

use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, ink, mix, slate, spec, with_alpha};
use crate::track::Track;
use crate::view::{AH, AW, View};

const SWING: f32 = 0.92; // needle throw, radians each side of vertical

struct Needle {
    pos: f32,
    vel: f32,
    lamp: f32,
}

pub struct VuMeters {
    needles: [Needle; 3],
    response: f32,
    count: f32,
}

impl VuMeters {
    pub fn new() -> Self {
        VuMeters {
            needles: [
                Needle {
                    pos: 0.0,
                    vel: 0.0,
                    lamp: 0.0,
                },
                Needle {
                    pos: 0.0,
                    vel: 0.0,
                    lamp: 0.0,
                },
                Needle {
                    pos: 0.0,
                    vel: 0.0,
                    lamp: 0.0,
                },
            ],
            response: 0.3,
            count: 3.0,
        }
    }
}

impl Mode for VuMeters {
    fn name(&self) -> &'static str {
        "VU Meters"
    }
    fn about(&self) -> &'static str {
        "Analog needle meters with real ballistics — bass, mid and treble on a warm instrument panel."
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Response", self.response, 0.08, 0.6),
            Param::int("Meters", self.count as i32, 1, 3),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Response" => self.response = v,
            "Meters" => self.count = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        for n in &mut self.needles {
            n.pos = 0.0;
            n.vel = 0.0;
            n.lamp = 0.0;
        }
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let f = ctx.feat;
        let targets = [f.bass, f.mid, f.treble];
        let master = f.rms;
        let n = (self.count as usize).clamp(1, 3);
        // Critically-underdamped spring tuned so a step settles in ~response
        // seconds with a small analog overshoot.
        let w = 5.5 / self.response.max(0.05);
        let (k, d) = (w * w, 1.15 * w);
        // Bound the integrator even at the fastest response and 30 fps.
        let steps = (ctx.dt * 240.).ceil().max(1.) as usize;
        let dt = ctx.dt / steps as f32;
        for (i, nd) in self.needles.iter_mut().enumerate() {
            let target = if n == 1 { master } else { targets[i] };
            for _ in 0..steps {
                let acc = (target - nd.pos) * k - nd.vel * d;
                nd.vel += acc * dt;
                nd.pos = (nd.pos + nd.vel * dt).clamp(-0.05, 1.12);
            }
            nd.lamp = (nd.lamp - ctx.dt * 2.6).max(0.0);
            if nd.pos > 0.82 {
                nd.lamp = 1.0;
            }
        }
    }

    fn draw(&self, _ctx: &FrameCtx) {
        let v = View::fit_world(AW, AH);

        let n = (self.count as usize).clamp(1, 3);
        let face_w = if n == 1 { 7.6 } else { 4.5 };
        let face_h = if n == 1 { 4.6 } else { 3.3 };
        let gap = 0.5;
        let total = face_w * n as f32 + gap * (n as f32 - 1.0);
        let y0 = AH * 0.5 - face_h * 0.5;

        for i in 0..n {
            let nd = &self.needles[i];
            let x0 = (AW - total) * 0.5 + i as f32 * (face_w + gap);
            let (cx, py) = (x0 + face_w * 0.5, y0 + 0.45);
            let rr = face_h - 0.85; // needle length

            v.ramp(
                x0 - 0.16,
                y0 + face_h + 0.16,
                face_w + 0.32,
                face_h + 0.32,
                mix(slate(), spec(), 0.34),
                ink(),
            );
            v.rect(
                x0 - 0.11,
                y0 + face_h + 0.11,
                face_w + 0.22,
                face_h + 0.22,
                ink(),
            );
            v.ramp(
                x0,
                y0 + face_h,
                face_w,
                face_h,
                mix(spec(), slate(), 0.13),
                mix(spec(), amber(), 0.31),
            );
            v.ramp(
                x0,
                y0 + face_h,
                face_w,
                0.42,
                with_alpha(ink(), 0.34),
                with_alpha(ink(), 0.),
            );
            for x in [x0 + 0.16, x0 + face_w - 0.16] {
                v.circle(x, y0 + 0.16, 0.065, slate());
                v.line(x - 0.04, y0 + 0.13, x + 0.04, y0 + 0.19, 1., spec());
            }
            for (j, label) in ["0", "25", "50", "75", "100"].iter().enumerate() {
                let a = -SWING + j as f32 * 0.5 * SWING;
                v.label(
                    cx + a.sin() * rr * 0.74,
                    py + a.cos() * rr * 0.74,
                    label,
                    0.20,
                    ink(),
                );
            }
            v.label(cx, py + rr * 0.43, "VU", 0.30, ink());

            // Arc scale: minor ticks, bold red-zone ticks past 0.78.
            for k in 0..=20 {
                let val = k as f32 / 20.0;
                let a = -SWING + val * 2.0 * SWING;
                let (sa, ca) = (a.sin(), a.cos());
                let major = k % 5 == 0;
                let (r1, r2) = if major {
                    (rr * 0.86, rr * 1.0)
                } else {
                    (rr * 0.92, rr * 1.0)
                };
                let c = if val > 0.78 {
                    mix(amber(), style::active().ember_shadow, 0.15)
                } else {
                    with_alpha(mix(slate(), ink(), 0.4), 0.9)
                };
                v.line(
                    cx + sa * r1,
                    py + ca * r1,
                    cx + sa * r2,
                    py + ca * r2,
                    v.s(if major { 0.035 } else { 0.02 }),
                    c,
                );
            }
            // Red-zone arc band.
            let zsegs = 10;
            for k in 0..zsegs {
                let a0 = -SWING + (0.78 + 0.22 * k as f32 / zsegs as f32) * 2.0 * SWING;
                let a1 = -SWING + (0.78 + 0.22 * (k + 1) as f32 / zsegs as f32) * 2.0 * SWING;
                let rz = rr * 1.03;
                v.line(
                    cx + a0.sin() * rz,
                    py + a0.cos() * rz,
                    cx + a1.sin() * rz,
                    py + a1.cos() * rz,
                    v.s(0.05),
                    with_alpha(amber(), 0.8),
                );
            }

            // Needle: hot when high, with a soft shadow for depth.
            let a = -SWING + nd.pos.clamp(0.0, 1.1) * 2.0 * SWING;
            let (sa, ca) = (a.sin(), a.cos());
            let tip = (cx + sa * rr, py + ca * rr);
            let heat = (nd.pos - 0.55).max(0.0) / 0.45;
            v.line(
                cx + 0.03,
                py - 0.02,
                tip.0 + 0.03,
                tip.1 - 0.02,
                v.s(0.045),
                with_alpha(ink(), 0.25),
            );
            v.line(
                cx,
                py,
                tip.0,
                tip.1,
                v.s(0.055),
                mix(
                    mix(ink(), slate(), 0.3),
                    style::active().ember_shadow,
                    heat.min(1.0),
                ),
            );
            v.circle(cx, py, 0.16, mix(ink(), slate(), 0.5));
            v.circle(cx, py, 0.07, mix(slate(), spec(), 0.3));

            // Peak lamp, top-right of the face: a dark bezel ring around a dim
            // lens when off (a bare ink disc reads as a hole in the plate).
            let (lx, ly) = (x0 + face_w - 0.5, y0 + face_h - 0.5);
            v.circle(lx, ly, 0.16, mix(slate(), spec(), 0.18));
            v.circle(lx, ly, 0.12, mix(ink(), style::active().ember_shadow, 0.5));
            if nd.lamp > 0.01 {
                v.circle(lx, ly, 0.24, with_alpha(amber(), 0.25 * nd.lamp));
                v.circle(lx, ly, 0.12, mix(amber(), spec(), 0.4 * nd.lamp));
            }

            let label = if n == 1 {
                "MASTER"
            } else {
                ["BASS", "MID", "TREBLE"][i]
            };
            v.label(cx, y0 - 0.54, label, 0.245, spec());
        }
    }
}
