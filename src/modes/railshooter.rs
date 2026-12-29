//! Rail Shooter. Every wave shares a hit time from the offline profile.
//! Flight, projectile paths and debris are functions of song time. In
//! particular, seeking does not have to replay any earlier explosion.

use macroquad::prelude::*;

use crate::material3d::arcade::{Batch, Scene, World, sky};
use crate::modes::course;
use crate::modes::course::{Ev, Kind, build_course};
use crate::modes::{Category, FrameCtx, Mode, Param};
use crate::style::{amber, amber_glow, hash01, mix, slate, spec, teal, teal_deep, with_alpha};
use crate::track::Track;
use crate::view;
use std::f32::consts::TAU;

// ---- world tuning -----------------------------------------------------------
const BASE_SPEED: f32 = 22.0; // m/s at average loudness
const ROAD_HALF: f32 = 4.6; // trench half-width
const WALL_H: f32 = 4.4;
const FAR: f32 = 92.0;
const LEAD: f32 = 0.36; // laser flight time: fire this early, strike on the beat
const KILL_AHEAD: f32 = 12.0; // enemies hold this far in front of the ship
const ROLL_DUR: f32 = 0.72;
const COURSE_GAP: f32 = 14.0; // min event spacing (m)

struct Enemy {
    d: f32,
    x: f32,
    y: f32,
    hit_t: f32,
    boss: bool,
    seed: i32,
    power: f32,
}

struct Ring {
    d: f32,
    x: f32,
    y: f32,
    gold: bool,
}

struct Rock {
    d: f32,
    x: f32,
    y: f32,
    r: f32,
    seed: i32,
}

pub struct RailShooter {
    hop_dt: f32,
    dist: Vec<f32>,
    course: Vec<Ev>,
    enemies: Vec<Enemy>,
    rings: Vec<Ring>,
    rolls: Vec<f32>, // barrel-roll start times
    rocks: Vec<Rock>,
    t_last: f32,
    // ---- smoothed followers (update writes, draw reads) ----
    cx_s: f32,
    cy_s: f32,
    fov_s: f32,
    kick: f32,
    kick_s: f32,
    // ---- live knobs ----
    p_density: f32,
    p_roll: f32,
    p_reticle: f32,
    p_cam_h: f32,
}

impl RailShooter {
    pub fn new() -> Self {
        RailShooter {
            hop_dt: 1.0 / 60.0,
            dist: vec![0.0],
            course: Vec::new(),
            enemies: Vec::new(),
            rings: Vec::new(),
            rolls: Vec::new(),
            rocks: Vec::new(),
            t_last: 0.0,
            cx_s: 0.0,
            cy_s: Self::ship_y(0.0),
            fov_s: 62.0,
            kick: 0.0,
            kick_s: 0.0,
            p_density: 1.0,
            p_roll: 1.0,
            p_reticle: 1.0,
            p_cam_h: 2.5,
        }
    }

    fn dist_at(&self, t: f32) -> f32 {
        course::at(&self.dist, self.hop_dt, t)
    }

    /// The ship's flight path — pure functions of time, so the offline
    /// choreography (formations, rings) can be laid exactly on it.
    fn ship_x(t: f32) -> f32 {
        (t * 0.64).sin() * 1.25 + (t * 0.27).sin() * 0.61
    }
    fn ship_y(t: f32) -> f32 {
        2.16 + (t * 0.54).sin() * 0.29 + (t * 0.19).sin() * 0.11
    }

    /// The active barrel-roll angle at time `t` (0 when not rolling). Applied
    /// to the SHIP MODEL only — the camera never rolls. All-or-nothing: a
    /// scaled angle would leave the ship stranded mid-rotation at the window's
    /// end, so the knob gates the move instead of shrinking it.
    fn roll_angle(&self, t: f32) -> f32 {
        if self.p_roll < 0.5 {
            return 0.0;
        }
        let i = self.rolls.partition_point(|&r| r <= t);
        if i == 0 {
            return 0.0;
        }
        let k = (t - self.rolls[i - 1]) / ROLL_DUR;
        if !(0.0..1.0).contains(&k) {
            return 0.0;
        }
        std::f32::consts::TAU * (k * k * (3.0 - 2.0 * k))
    }

    /// Each course event -> a fighter wave + its beat-timed volley; rings on
    /// the open events, rolls on the strongest beats. Rebuilt live when the
    /// density knob moves (the course itself is fixed per track).
    fn build_waves(&mut self) {
        self.enemies.clear();
        self.rings.clear();
        self.rolls.clear();
        let mut last_roll = -10.0f32;
        for (ei, e) in self.course.iter().enumerate() {
            let power = ((e.strength - 1.3) / 2.7).clamp(0.0, 1.0);
            let dd = e.d + KILL_AHEAD;
            // Formations are centred near the ship's own future position, so
            // the action happens in front of the lens, not at a fixed origin.
            let fx = Self::ship_x(e.t) * 0.39;
            let fy = Self::ship_y(e.t) * 0.4 + 0.69;
            let n = if e.kind == Kind::Pit {
                0
            } else {
                ((1.0 + (e.strength - 1.5) * 1.3) * self.p_density)
                    .round()
                    .clamp(1.0, 5.0) as i32
            };
            for k in 0..n {
                let (ox, oy) = formation(e.kind, k, n);
                let x = (fx + ox).clamp(-(ROAD_HALF - 0.7), ROAD_HALF - 0.7);
                let y = (fy + oy).clamp(0.4, WALL_H - 0.7);
                self.enemies.push(Enemy {
                    d: dd,
                    x,
                    y,
                    hit_t: e.t,
                    boss: e.accent,
                    seed: ei as i32 * 7 + k,
                    power,
                });
            }
            // Rings sit exactly on the flight path at their distance, so the
            // ship threads them for free.
            if matches!(e.kind, Kind::Loop | Kind::Pit) || ei % 4 == 3 {
                self.rings.push(Ring {
                    d: e.d,
                    x: Self::ship_x(e.t),
                    y: Self::ship_y(e.t),
                    gold: e.accent,
                });
            }
            if e.accent && e.t - last_roll > 2.5 {
                self.rolls.push(e.t);
                last_roll = e.t;
            }
        }
    }

    fn attitude(&self, t: f32) -> Quat {
        let bank = ((Self::ship_x(t + 0.12) - Self::ship_x(t - 0.12)) * -1.9).clamp(-0.72, 0.72);
        let pitch = (Self::ship_y(t + 0.12) - Self::ship_y(t - 0.12)) * 1.5;
        Quat::from_rotation_x(pitch) * Quat::from_rotation_z(bank + self.roll_angle(t))
    }
}

/// Enemy slot (x, y) offsets within a wave of `n`, by event kind — each volley
/// reads as a recognisable formation.
fn formation(kind: Kind, k: i32, n: i32) -> (f32, f32) {
    let off = k as f32 - (n - 1) as f32 * 0.5;
    match kind {
        Kind::Block => (off * 1.5, 1.2),                  // a line abreast
        Kind::Wave => (off * 1.3, 0.8 + off.abs() * 0.7), // a V
        Kind::Loop => {
            let a = off * 0.55; // an arc
            (a.sin() * 2.3, 1.3 + (1.0 - a.cos()) * 1.6)
        }
        Kind::Pit => (0.0, 1.2),
    }
}

/// A swept wing panel or fin, with actual leading/trailing edges and
/// a closed underside. The top normal points toward the supplied axis.
fn wing(m: &mut Batch, p: [Vec3; 4], axis: Vec3, width: f32, paint: Color) {
    let mut n = (p[1] - p[0]).cross(p[2] - p[0]).normalize();
    if n.dot(axis) < 0. {
        n = -n;
    }
    let a = p.map(|q| q + n * width);
    let b = p.map(|q| q - n * width);
    let uv = Rect::new(0., 0., 0.42, 0.29);
    m.face(a, n, paint, uv, 0.);
    m.face(b, -n, paint, uv, 0.);
    let center = (p[0] + p[1] + p[2] + p[3]) * 0.25;
    for i in 0..4 {
        let k = (i + 1) % 4;
        let mut normal = (p[k] - p[i]).cross(n).normalize();
        if normal.dot(p[i] - center) < 0. {
            normal = -normal;
        }
        m.face([a[i], a[k], b[k], b[i]], normal, paint, uv, 0.);
    }
}

const HARDPOINT: Vec3 = Vec3::new(1.26, 0.123, 0.1);

/// Forward is -Z. Every part lives in one orthonormal frame, including
/// the emitter sockets sampled separately at each volley's launch time.
fn interceptor(m: &mut Scene, ship: Vec3, q: Quat, ctx: &FrameCtx) {
    let at = |x, y, z| ship + q * vec3(x, y, z);
    let basis = [q * Vec3::X, q * Vec3::Y, q * Vec3::Z];
    let pearl = mix(mix(spec(), teal(), 0.15), slate(), 0.29);
    let steel = mix(slate(), teal_deep(), 0.66);
    let stripe = mix(amber(), slate(), 0.18);
    let power = ctx.feat.bass;
    let core = mix(teal(), spec(), 0.47 + 0.25 * power);
    m.enamel.loft(
        ship,
        basis,
        &[
            (-1.86, 0., 0.),
            (-1.50, 0.13, 0.095),
            (-0.66, 0.26, 0.17),
            (0.04, 0.42, 0.241),
            (0.66, 0.354, 0.20),
            (0.98, 0.18, 0.085),
            (1., 0., 0.),
        ],
        12,
        pearl,
    );
    m.alloy.loft(
        at(0., 0.137, 0.),
        basis,
        &[
            (-1.14, 0., 0.),
            (-0.69, 0.148, 0.106),
            (-0.07, 0.2, 0.212),
            (0.29, 0.17, 0.192),
            (0.66, 0., 0.),
        ],
        16,
        mix(teal(), slate(), 0.81),
    );
    m.alloy.loft(
        at(0., -0.01, 0.),
        basis,
        &[(0.82, 0.29, 0.177), (0.961, 0.232, 0.146), (1.057, 0., 0.)],
        12,
        steel,
    );
    m.enamel.beam(
        at(-0.144, 0.029, 1.025),
        at(0.144, 0.029, 1.025),
        0.042,
        amber(),
        1.84,
    );
    for side in [-1., 1.] {
        let p = |x: f32, y, z| at(side * x, y, z);
        wing(
            &mut m.enamel,
            [
                p(0.18, 0., -0.96),
                p(1.54, 0.16, 0.44),
                p(1.58, 0.19, 0.91),
                p(0.26, 0., 0.59),
            ],
            basis[1],
            0.054,
            pearl,
        );
        wing(
            &mut m.alloy,
            [
                p(0.25, 0.075, -0.46),
                p(1.08, 0.184, 0.327),
                p(1.11, 0.19, 0.547),
                p(0.31, 0.087, 0.33),
            ],
            basis[1],
            0.016,
            steel,
        );
        wing(
            &mut m.enamel,
            [
                p(1.263, 0.207, 0.175),
                p(1.56, 0.246, 0.457),
                p(1.58, 0.269, 0.92),
                p(1.263, 0.23, 0.85),
            ],
            basis[1],
            0.025,
            stripe,
        );
        wing(
            &mut m.alloy,
            [
                p(0.32, 0.08, 0.1),
                p(0.625, 0.69, 0.694),
                p(0.654, 0.76, 1.),
                p(0.338, 0.107, 0.79),
            ],
            basis[0] * side,
            0.041,
            steel,
        );
        m.enamel.beam(
            p(0.625, 0.69, 0.694),
            p(0.654, 0.76, 1.),
            0.049,
            stripe,
            1.21,
        );
        m.enamel.beam(
            p(0.321, 0.053, 0.58),
            p(1.533, 0.22, 0.913),
            0.036,
            teal(),
            1.68,
        );
        m.enamel.beam(
            p(1.58, 0.247, 0.875),
            p(1.58, 0.271, 0.94),
            0.067,
            amber_glow(),
            2.1,
        );
        let socket = p(HARDPOINT.x, HARDPOINT.y, HARDPOINT.z);
        m.alloy.loft(
            socket,
            basis,
            &[
                (-0.16, 0., 0.),
                (-0.06, 0.045, 0.045),
                (0.63, 0.077, 0.085),
                (0.71, 0., 0.),
            ],
            8,
            steel,
        );
        let nacelle = p(0.545, 0., 0.);
        m.alloy.loft(
            nacelle,
            basis,
            &[
                (-0.63, 0., 0.),
                (-0.38, 0.111, 0.114),
                (0.01, 0.178, 0.181),
                (0.72, 0.185, 0.187),
                (0.94, 0.144, 0.144),
                (0.96, 0., 0.),
            ],
            14,
            steel,
        );
        m.enamel.loft(
            nacelle,
            basis,
            &[(0.32, 0.19, 0.19), (0.52, 0.19, 0.19)],
            14,
            stripe,
        );
        // Layered ceramic nozzle, blue ion core and luminous thrust plume.
        let length = 0.28 + power * 0.4 + 0.07 * (ctx.time * 43. + side).sin();
        m.enamel.loft(
            nacelle,
            basis,
            &[
                (0.937, 0.134, 0.134),
                (1.04, 0.115, 0.115),
                (1.01 + length, 0., 0.),
            ],
            14,
            teal(),
        );
        m.enamel.loft(
            nacelle,
            basis,
            &[
                (1.03, 0.097, 0.097),
                (1.20, 0.089, 0.089),
                (1.37 + length, 0., 0.),
            ],
            12,
            core,
        );
        m.enamel.beam(
            p(0.545, 0., 1.15),
            p(0.545, 0., 1.19 + length),
            0.041,
            core,
            2.1,
        );
    }
}

fn drone(m: &mut Scene, center: Vec3, e: &Enemy, t: f32) {
    let bank = -0.14 * e.x + (hash01(e.seed) - 0.5) * 0.5 + 0.11 * (3. * t + e.seed as f32).sin();
    let q = Quat::from_rotation_z(bank);
    let size = if e.boss { 1.08 } else { 0.83 };
    let p = |x, y, z| center + q * vec3(x, y, z) * size;
    let hot = (1. - (e.hit_t - t) / 0.32).max(0.);
    let body = mix(amber(), amber_glow(), hot);
    m.alloy.oval(
        center,
        vec3(0.24, 0.203, 0.26) * size,
        mix(slate(), amber(), 0.36),
    );
    for s in [-1., 1.] {
        wing(
            &mut m.enamel,
            [
                p(s * 0.1, 0.092, 0.14),
                p(s * 0.48, 0.38, -0.28),
                p(s * 0.59, 0.085, -0.04),
                p(s * 0.08, -0.13, 0.11),
            ],
            q * Vec3::Z,
            0.041,
            body,
        );
        m.enamel.beam(
            p(s * 0.21, -0.058, 0.12),
            p(s * 0.344, -0.31, 0.24),
            0.069,
            body,
            0.,
        );
    }
    m.enamel.beam(
        p(-0.152, 0., 0.235),
        p(0.152, 0., 0.235),
        0.081,
        mix(amber_glow(), spec(), hot),
        2.4,
    );
}

fn trench(m: &mut Scene, d: f32, ctx: &FrameCtx, ship_x: f32) {
    m.deck(World::Orbit, ROAD_HALF, d, FAR, ship_x);
    let p = &mut m.panels;
    let hull = mix(teal_deep(), slate(), 0.71);
    let steel = mix(teal_deep(), spec(), 0.16);
    let far = FAR;
    for s in [-1., 1.] {
        let x = ROAD_HALF * s;
        p.face(
            [
                vec3(x, 0., 5.),
                vec3(x, WALL_H, 5.),
                vec3(x, WALL_H, -far),
                vec3(x, 0., -far),
            ],
            -Vec3::X * s,
            hull,
            Rect::new(0., (d - 5.) / 9., 0.63, (far + 5.) / 9.),
            0.,
        );
        p.beam(
            vec3(x, 1., 5.),
            vec3(x, 1., -far),
            0.091,
            if s < 0. { teal() } else { amber_glow() },
            1.27 + ctx.feat.mid,
        );
        p.beam(vec3(x, 4.34, 5.), vec3(x, 4.34, -far), 0.31, steel, 0.);
        p.beam(
            vec3(s * 2.89, 0.01, 5.),
            vec3(s * 2.89, 0.01, -far),
            0.05,
            teal(),
            0.43 + ctx.feat.treble,
        );
        for i in -1..11 {
            let k = (d / 10.).floor() as i32 + i;
            let z = d - k as f32 * 10.;
            if !(-FAR..=11.).contains(&z) {
                continue;
            }
            let a = vec3(x - s * 0.28, 0., z);
            let b = vec3(x - s * 0.28, 3.75, z - 0.67);
            p.beam(a, b, 0.41, steel, 0.);
            p.beam(b, b + vec3(s * 0.58, 0.84, 0.), 0.41, steel, 0.);
            p.beam(
                b - Vec3::X * s * 0.206,
                b - vec3(s * 0.206, 0.81, -0.125),
                0.098,
                teal(),
                1.82,
            );
            p.beam(
                vec3(x - s * 0.41, 0.14, z),
                vec3(s * 3.66, 0.034, z),
                0.18,
                steel,
                0.,
            );
            // Recessed thermal exchangers between ribs.
            p.block(vec3(x, 2.21, z - 4.7), vec3(0.44, 1.48, 5.8), slate());
            for j in 0..11 {
                let pos = vec3(x - s * 0.25, 1.69, z - 2.46 - 0.44 * j as f32);
                let active =
                    ctx.feat.bands[(k * 13 + j * 5).unsigned_abs() as usize % ctx.feat.bands.len()];
                p.beam(pos, pos + vec3(0., 1.03, -0.4), 0.128, hull, 0.);
                p.beam(
                    pos - Vec3::X * s * 0.084,
                    pos + vec3(-s * 0.084, 0.81, -0.314) * active,
                    0.04,
                    teal(),
                    0.38 + 0.52 * active,
                );
            }
            if k.rem_euclid(3) == 0 {
                let post = vec3(s * 4.48, WALL_H, z);
                let tip = vec3(s * 2.64, 6.68, z);
                p.beam(post, tip, 0.53, hull, 0.);
                p.beam(tip, vec3(0., 6.68, z), 0.53, hull, 0.);
                p.beam(
                    tip - Vec3::Y * 0.28,
                    vec3(s * 0.24, 6.4, z),
                    0.083,
                    teal(),
                    1.1,
                );
            }
        }
    }
    for i in 0..26 {
        let z = d.rem_euclid(4.) - i as f32 * 4.;
        for side in [-1., 1.] {
            p.beam(
                vec3(0., 0., z),
                vec3(side * 0.39, 0., z + 0.46),
                0.047,
                teal(),
                0.27,
            );
        }
    }
}

impl Mode for RailShooter {
    fn name(&self) -> &'static str {
        "Rail Shooter"
    }

    fn about(&self) -> &'static str {
        "Fly a ringed planet’s defense trench. Lasers lead each beat and strike on the downbeat."
    }

    fn category(&self) -> Category {
        Category::Game
    }

    fn own_background(&self) -> bool {
        true
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Enemy density", self.p_density, 0.3, 2.0),
            Param::int("Roll", if self.p_roll >= 0.5 { 1 } else { 0 }, 0, 1),
            Param::int("Reticle", self.p_reticle as i32, 0, 1),
            Param::float("Camera height", self.p_cam_h, 2.0, 3.2),
        ]
    }

    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Enemy density" => {
                self.p_density = v;
                if !self.course.is_empty() {
                    self.build_waves();
                }
            }
            "Roll" => self.p_roll = v,
            "Reticle" => self.p_reticle = v,
            "Camera height" => self.p_cam_h = v,
            _ => {}
        }
    }

    fn reset(&mut self, track: &Track) {
        let p = &track.profile;
        self.hop_dt = p.hop_dt;

        // World speed follows loudness; integrate into cumulative distance.
        self.dist = course::distances(p, BASE_SPEED);
        self.course = build_course(p, &self.dist, track.duration(), COURSE_GAP);
        self.t_last = 0.0;
        self.build_waves();

        // Asteroid scenery drifting past ABOVE the trench walls on mid runs.
        self.rocks.clear();
        let mut last_rock = -1.0f32;
        for h in 0..p.rms.len() {
            let t = h as f32 * p.hop_dt;
            if t < 1.0 || p.mid_at(t) < 0.5 || t - last_rock < 0.35 {
                continue;
            }
            last_rock = t;
            let hi = h as i32;
            let side = if hash01(hi) < 0.5 { -1.0 } else { 1.0 };
            self.rocks.push(Rock {
                d: self.dist_at(t) + hash01(hi * 3) * 3.0,
                x: side * (ROAD_HALF + 2.5 + hash01(hi * 5) * 7.0),
                y: WALL_H + 0.8 + hash01(hi * 7) * 5.0,
                r: 0.5 + hash01(hi * 11) * 1.2,
                seed: hi,
            });
        }

        self.cx_s = Self::ship_x(0.);
        self.cy_s = Self::ship_y(0.);
        self.fov_s = 62.0;
        self.kick = 0.0;
        self.kick_s = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        let t = ctx.time;
        if t < self.t_last || t - self.t_last > dt + 0.15 {
            self.cx_s = Self::ship_x(t);
            self.cy_s = Self::ship_y(t);
            self.kick = 0.;
            self.kick_s = 0.;
        }
        self.t_last = t;
        // Beats nudge the camera through a fast envelope + low-passed follower.
        self.kick = (self.kick - dt * 4.0).max(0.0);
        if let Some(s) = ctx.feat.beat {
            self.kick = (self.kick + s * 0.08).min(0.3);
        }
        self.kick_s += (self.kick - self.kick_s) * (1.0 - (-dt * 12.0).exp());

        let kc = 1. - (-dt * 5.).exp();
        self.cx_s += (Self::ship_x(t) - self.cx_s) * kc;
        self.cy_s += (Self::ship_y(t) - self.cy_s) * kc;
        let raw_fov = 62.0 + ctx.feat.rms * 8.0 + self.kick_s * 10.0;
        self.fov_s += (raw_fov - self.fov_s) * (1.0 - (-dt * 8.0).exp());
    }

    fn draw(&self, ctx: &FrameCtx) {
        let t = ctx.time;
        let d = self.dist_at(t);
        let feat = ctx.feat;
        sky(World::Orbit, self.cx_s, ctx);
        let (sw, sh) = (view::screen_w(), view::screen_h());
        let cam = Camera3D {
            position: vec3(
                self.cx_s * 0.76,
                self.p_cam_h + 1.32 + (self.cy_s - 2.16) * 0.36 + self.kick_s * 0.09,
                5.69,
            ),
            target: vec3(self.cx_s * 0.89, 2.49, -8.),
            up: Vec3::Y,
            fovy: self.fov_s.to_radians(),
            aspect: Some(sw / sh),
            render_target: view::export_target(),
            ..Default::default()
        };
        set_camera(&cam);
        let mut m = Scene::default();
        trench(&mut m, d, ctx, Self::ship_x(t));

        // Angular fragments above the trench. Rotate local bases as a rigid
        // body, never rescale a stationary bounding box to simulate spin.
        let first = self.rocks.partition_point(|r| r.d < d - 4.);
        for r in &self.rocks[first..] {
            let z = d - r.d;
            if z < -FAR {
                break;
            }
            let a = t * 0.33 + r.seed as f32;
            let rot = Quat::from_rotation_x(a) * Quat::from_rotation_y(a * 0.74);
            let k = r.r * 0.61;
            m.stone.loft(
                vec3(r.x, r.y, z),
                [rot * Vec3::X, rot * Vec3::Y, rot * Vec3::Z],
                &[
                    (-k, 0., 0.),
                    (-k * 0.52, k * 0.88, k * 0.61),
                    (k * 0.07, k * 0.66, k),
                    (k * 0.62, k * 0.87, k * 0.68),
                    (k, 0., 0.),
                ],
                7,
                mix(slate(), spec(), 0.19 + 0.11 * feat.mid),
            );
        }
        let first = self.rings.partition_point(|r| r.d < d - 3.);
        for r in &self.rings[first..] {
            let z = d - r.d;
            if z < -FAR {
                break;
            }
            let center = vec3(r.x, r.y, z);
            let tint = if r.gold { amber_glow() } else { teal() };
            let color = mix(tint, spec(), (1. - z.abs() / 3.).max(0.) * 0.64);
            let point = |k: f32, radius: f32| {
                let (s, c) = (k * TAU / 48. + t * 0.23).sin_cos();
                center + vec3(c, s, 0.) * radius
            };
            for i in 0..48 {
                let f = i as f32;
                m.alloy.beam(
                    point(f, 1.897),
                    point(f + 1.03, 1.897),
                    0.141,
                    teal_deep(),
                    0.,
                );
                if i % 12 < 10 {
                    m.enamel.beam(
                        point(f, 1.808),
                        point(f + 1.024, 1.808),
                        0.044,
                        color,
                        1.5 + feat.treble,
                    );
                } else {
                    m.enamel.beam(
                        point(f, 1.897) + Vec3::Z * 0.085,
                        point(f + 0.81, 1.897) + Vec3::Z * 0.085,
                        0.063,
                        amber_glow(),
                        1.6,
                    );
                }
            }
        }
        let ship = |time| vec3(Self::ship_x(time), Self::ship_y(time), 0.);
        interceptor(&mut m, ship(t), self.attitude(t), ctx);
        let first = self.enemies.partition_point(|e| e.hit_t < t - 0.8);
        let mut aim = None;
        for e in &self.enemies[first..] {
            let target = vec3(e.x, e.y, d - e.d);
            if target.z < -FAR {
                break;
            }
            let age = t - e.hit_t;
            if age >= 0. {
                if target.z > 3. {
                    continue;
                }
                let fade = (1. - age / 0.8).max(0.);
                let hot = (1. - age * 2.8).max(0.);
                let c = mix(amber(), spec(), hot);
                for k in 0..if e.boss { 18 } else { 12 } {
                    let id = e.seed * 89 + k;
                    let (s, co) = (hash01(id) * TAU).sin_cos();
                    let velocity = vec3(co, s, hash01(id * 3) - 0.5) * (1.5 + hash01(id * 7) * 2.6);
                    let pos = target + velocity * age - Vec3::Y * age * age * 2.4;
                    m.enamel.beam(
                        pos - velocity * 0.069 * fade,
                        pos + velocity * 0.01,
                        0.052 * fade,
                        c,
                        0.03 + fade * 1.63,
                    );
                }
                if age < 0.32 {
                    let ring = |i: i32| {
                        let (s, c) = (TAU * i as f32 / 24.).sin_cos();
                        target + vec3(c, s, 0.) * (0.172 + age * 2.88)
                    };
                    for i in 0..24 {
                        m.enamel.beam(
                            ring(i),
                            ring(i + 1),
                            0.039 * (1. - age / 0.32),
                            c,
                            1.5 - age * 4.,
                        );
                    }
                }
                continue;
            }
            drone(&mut m, target, e, t);
            if aim.is_none() && age > -1.42 {
                aim = Some((target, age));
            }
            if age < -LEAD {
                continue;
            }
            let fire = e.hit_t - LEAD;
            let phase = 1. + age / LEAD;
            let c = mix(teal(), spec(), 0.23 + 0.24 * e.power);
            let sides: &[f32] = if e.power > 0.35 {
                &[-1., 1.]
            } else if e.x < 0. {
                &[-1.]
            } else {
                &[1.]
            };
            for &s in sides {
                // Preserve the emitter's position at launch in world space.
                // Banking or rolling after launch cannot bend the projectile.
                let muzzle = ship(fire)
                    + self.attitude(fire) * (HARDPOINT * vec3(s, 1., 1.))
                    + Vec3::Z * (d - self.dist_at(fire));
                let head = muzzle.lerp(target, phase);
                let tail = muzzle.lerp(target, (phase - 0.12).max(0.));
                m.enamel.beam(tail, head, 0.047, c, 1.98);
                m.enamel.beam(
                    muzzle.lerp(target, (phase - 0.46).max(0.)),
                    tail,
                    0.017,
                    teal(),
                    0.99,
                );
                m.enamel
                    .beam(head, head + Vec3::Z * 0.09, 0.069, spec(), 2.3);
            }
        }
        m.draw(World::Orbit, cam.position, feat.bass * 0.47);

        // Project the live target into camera space. Brackets converge
        // during the lock and disappear in the absence of a target.
        view::apply_screen_camera();
        if self.p_reticle > 0.5
            && let Some((point, age)) = aim
        {
            let p = cam.matrix().project_point3(point);
            let center = vec2((p.x + 1.) * sw * 0.5, (1. - p.y) * sh * 0.5);
            let radius = sh * (0.029 - age * 0.016);
            let c = with_alpha(mix(teal(), spec(), 0.72), 0.83);
            for i in 0..4 {
                let (s, co) = (TAU * (i as f32 + 0.5) / 4.).sin_cos();
                let a = center + vec2(co, s) * radius;
                for dir in [vec2(co, 0.), vec2(0., s)] {
                    let b = a - dir * radius * 0.48;
                    draw_line(a.x, a.y, b.x, b.y, (sh * 0.0021).max(1.), c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_uses_the_current_camera_and_formation() {
        let track = course::test_track();
        let feat = crate::analysis::Features::default();
        let time = 13.4;
        let mut game = RailShooter::new();
        game.reset(&track);
        game.update(&FrameCtx {
            wave: &[],
            feat: &feat,
            track: &track,
            time,
            dt: 1. / 60.,
        });
        assert_eq!(game.cx_s, RailShooter::ship_x(time));
        assert_eq!(game.cy_s, RailShooter::ship_y(time));
        let i = game.enemies.partition_point(|e| e.hit_t < time - 0.8);
        assert!(i > 0 && i < game.enemies.len());
    }

    #[test]
    fn checkpoint_and_volley_share_the_measured_beat() {
        let mut game = RailShooter::new();
        game.reset(&course::test_track());
        assert!(!game.rings.is_empty() && !game.rolls.is_empty());
        for r in &game.rings {
            let ev = game.course.iter().find(|ev| ev.d == r.d).unwrap();
            assert_eq!(r.x, RailShooter::ship_x(ev.t));
            assert_eq!(r.y, RailShooter::ship_y(ev.t));
        }
        for e in &game.enemies {
            assert!((e.d - game.dist_at(e.hit_t) - KILL_AHEAD).abs() < 0.0001);
        }
        let t = game.rolls[0];
        assert!((game.roll_angle(t + ROLL_DUR / 2.) - TAU / 2.).abs() < 0.0001);
        game.set_param("Roll", 0.);
        assert_eq!(game.roll_angle(t + ROLL_DUR / 2.), 0.);
    }
}
