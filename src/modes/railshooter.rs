//! Rail Shooter — a StarFox-style trench run the music flies.
//!
//! Nobody holds the stick: the offline beat grid is both pilot and fire
//! control. Like Beat Surfer, the loudness curve is integrated into a
//! cumulative-distance LUT so every event lives in metres and lands
//! frame-exact: each typed course event streams in a WAVE of fighters whose
//! shared kill moment IS the beat — the ship's lasers are fired EARLY by the
//! bolt's exact travel time, so the tracer strikes as the beat drops and the
//! whole volley reads as a musical phrase. Checkpoint rings sit exactly on
//! the ship's own future path, and the strongest double-hits snap a barrel
//! roll.
//!
//! The camera stays LEVEL and travels through the world: the ship is a chrome
//! mesh built in its own rolled frame, so a barrel roll spins the *ship* under
//! a steady horizon (the old build rotated the camera's up vector — the whole
//! environment appeared to spin, which is exactly wrong). The trench gets the
//! Beat Surfer treatment: a wet-chrome floor and greeble panel walls whose
//! UVs stream with distance, overhead arches ticking past, and the PBR
//! material's sky reflection putting a hot sun streak on every polished
//! surface.

use macroquad::prelude::*;

use crate::material3d;
use crate::modes::course::{Ev, Kind, build_course};
use crate::modes::{Category, FrameCtx, Mode, Param};
use crate::style::{self, amber, amber_glow, hash01, ink, mix, slate, spec, teal, teal_deep, with_alpha};
use crate::track::Track;
use crate::view;

// ---- world tuning -----------------------------------------------------------
const BASE_SPEED: f32 = 22.0; // m/s at average loudness
const ROAD_HALF: f32 = 4.6; // trench half-width
const WALL_H: f32 = 4.4;
const FAR: f32 = 92.0;
const LEAD: f32 = 0.36; // laser flight time: fire this early, strike on the beat
const KILL_AHEAD: f32 = 12.0; // enemies hold this far in front of the ship
const ROLL_DUR: f32 = 0.72;
const COURSE_GAP: f32 = 14.0; // min event spacing (m)
const HORIZON: Color = Color::new(0.10, 0.095, 0.12, 1.0);

struct Enemy {
    d: f32,
    x: f32,
    y: f32,
    hit_t: f32,
    boss: bool,
    seed: i32,
}

struct Shot {
    fire_t: f32,
    hit_t: f32,
    tx: f32,
    ty: f32,
    td: f32,
    twin: bool,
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

struct Burst {
    d: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    vz: f32,
    life: f32,
    hot: f32,
}

struct Shell {
    d: f32,
    x: f32,
    y: f32,
    age: f32,
}

pub struct RailShooter {
    hop_dt: f32,
    dist: Vec<f32>,
    course: Vec<Ev>,
    enemies: Vec<Enemy>,
    shots: Vec<Shot>,
    rings: Vec<Ring>,
    rolls: Vec<f32>, // barrel-roll start times
    rocks: Vec<Rock>,
    bursts: Vec<Burst>,
    shells: Vec<Shell>,
    prev_dead: usize,
    flash: f32,
    t_last: f32,
    // ---- smoothed followers (update writes, draw reads) ----
    px_s: f32,
    py_s: f32,
    cx_s: f32,
    cy_s: f32,
    bank_s: f32,
    pitch_s: f32,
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
            shots: Vec::new(),
            rings: Vec::new(),
            rolls: Vec::new(),
            rocks: Vec::new(),
            bursts: Vec::new(),
            shells: Vec::new(),
            prev_dead: 0,
            flash: 0.0,
            t_last: 0.0,
            px_s: 0.0,
            py_s: 1.15,
            cx_s: 0.0,
            cy_s: 1.15,
            bank_s: 0.0,
            pitch_s: 0.0,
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
        if self.dist.len() < 2 {
            return BASE_SPEED * t;
        }
        let f = (t / self.hop_dt).max(0.0);
        let i = (f as usize).min(self.dist.len() - 2);
        let frac = (f - i as f32).min(1.0);
        self.dist[i] * (1.0 - frac) + self.dist[i + 1] * frac
    }

    /// The ship's flight path — pure functions of time, so the offline
    /// choreography (formations, rings) can be laid exactly on it.
    fn ship_x(t: f32) -> f32 {
        (t * 0.45).sin() * 1.5 + (t * 0.27).sin() * 0.7
    }
    fn ship_y(t: f32) -> f32 {
        1.15 + (t * 0.33).sin() * 0.5 + (t * 0.19).sin() * 0.22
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
    /// the open events, rolls on the strongest doubles. Rebuilt live when the
    /// density knob moves (the course itself is fixed per track).
    fn build_waves(&mut self) {
        self.enemies.clear();
        self.shots.clear();
        self.rings.clear();
        self.rolls.clear();
        let mut last_roll = -10.0f32;
        for (ei, e) in self.course.iter().enumerate() {
            let power = {
                // loudness at the hit, straight from the dist LUT's source
                let f = (e.t / self.hop_dt) as usize;
                let _ = f;
                0.0f32 // replaced below (profile not stored); use strength proxy
            };
            let _ = power;
            let power = ((e.strength - 1.3) / 2.7).clamp(0.0, 1.0);
            let twin = power > 0.35;
            let dd = e.d + KILL_AHEAD;
            // Formations are centred near the ship's own future position, so
            // the action happens in front of the lens, not at a fixed origin.
            let fx = Self::ship_x(e.t) * 0.55;
            let fy = Self::ship_y(e.t) * 0.4 + 1.0;
            let n = if e.kind == Kind::Pit {
                0
            } else {
                ((1.0 + (e.strength - 1.5) * 1.3) * self.p_density).round().clamp(1.0, 5.0) as i32
            };
            for k in 0..n {
                let (ox, oy) = formation(e.kind, k, n);
                let x = (fx + ox).clamp(-(ROAD_HALF - 0.7), ROAD_HALF - 0.7);
                let y = (fy + oy).clamp(0.4, WALL_H - 0.7);
                self.enemies.push(Enemy { d: dd, x, y, hit_t: e.t, boss: e.double.is_some(), seed: ei as i32 * 7 + k });
                self.shots.push(Shot { fire_t: e.t - LEAD, hit_t: e.t, tx: x, ty: y, td: dd, twin, power });
            }
            // Rings sit exactly on the flight path at their distance, so the
            // ship threads them for free.
            if matches!(e.kind, Kind::Loop | Kind::Pit) || ei % 4 == 3 {
                self.rings.push(Ring { d: e.d, x: Self::ship_x(e.t), y: Self::ship_y(e.t) + 0.35, gold: e.double.is_some() });
            }
            if e.double.is_some() && e.t - last_roll > 2.5 {
                self.rolls.push(e.t);
                last_roll = e.t;
            }
        }
        // Skip death-bursts for anything already in the past (density rebuild).
        self.prev_dead = self.enemies.partition_point(|en| en.hit_t <= self.t_last);
    }
}

/// Distance fog toward the deep-space horizon (exp-squared, soft).
fn fog(c: Color, dist: f32) -> Color {
    let x = dist.max(0.0) * 0.026;
    let f = (1.0 - (-x * x).exp()).clamp(0.0, 1.0);
    mix(c, HORIZON, f)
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

/// An enemy fighter: a dart-nosed fuselage with swept wings, banked toward its
/// slot so a formation reads as a squadron, not a row of crates.
fn draw_wedge(center: Vec3, s: f32, bank: f32, body: Color, wing: Color) {
    let d = -center.z;
    let (sb, cb) = bank.sin_cos();
    let right = vec3(cb, sb, 0.0);
    let up = vec3(-sb, cb, 0.0);
    let fwd = vec3(0.0, 0.0, 1.0);
    let part = |c_l: Vec3, size: Vec3, col: Color| {
        let e1 = right * size.x;
        let e2 = up * size.y;
        let e3 = fwd * size.z;
        let wc = center + right * c_l.x + up * c_l.y + fwd * c_l.z;
        draw_affine_parallelepiped(wc - e1 * 0.5 - e2 * 0.5 - e3 * 0.5, e1, e2, e3, None, fog(col, d));
    };
    part(vec3(0.0, 0.0, 0.0), vec3(0.22 * s, 0.18 * s, 1.05 * s), body); // fuselage
    part(vec3(0.0, 0.0, 0.62 * s), vec3(0.10 * s, 0.09 * s, 0.5 * s), mix(body, ink(), 0.3)); // nose
    for side in [-1.0f32, 1.0] {
        part(vec3(side * 0.55 * s, 0.0, -0.18 * s), vec3(0.9 * s, 0.05 * s, 0.38 * s), wing);
    }
    // engine dot
    part(vec3(0.0, 0.0, -0.58 * s), vec3(0.10 * s, 0.10 * s, 0.06 * s), mix(amber(), spec(), 0.3));
}

impl Mode for RailShooter {
    fn name(&self) -> &'static str {
        "Rail Shooter"
    }

    fn about(&self) -> &'static str {
        "A StarFox-style trench run the music flies: lasers lead the beat, waves burst on it."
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
        self.dist.clear();
        self.dist.push(0.0);
        let mut d = 0.0f32;
        for h in 0..p.rms.len() {
            let speed = BASE_SPEED * (0.6 + 0.9 * p.loudness_at(h as f32 * p.hop_dt));
            d += speed * p.hop_dt;
            self.dist.push(d);
        }

        // The song designs the run (same typed generator as ever, kept shared).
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
                d: self.dist_at(t) + hash01(hi * 3) * 6.0,
                x: side * (ROAD_HALF + 2.5 + hash01(hi * 5) * 7.0),
                y: WALL_H + 0.8 + hash01(hi * 7) * 5.0,
                r: 0.5 + hash01(hi * 11) * 1.2,
                seed: hi,
            });
        }

        self.bursts.clear();
        self.shells.clear();
        self.prev_dead = 0;
        self.flash = 0.0;
        self.px_s = Self::ship_x(0.0);
        self.py_s = Self::ship_y(0.0);
        self.cx_s = self.px_s;
        self.cy_s = self.py_s;
        self.bank_s = 0.0;
        self.pitch_s = 0.0;
        self.fov_s = 62.0;
        self.kick = 0.0;
        self.kick_s = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        let t = ctx.time;
        self.t_last = t;
        self.flash = (self.flash - dt * 2.5).max(0.0);

        // Beats nudge the camera through a fast envelope + low-passed follower.
        self.kick = (self.kick - dt * 4.0).max(0.0);
        if let Some(s) = ctx.feat.beat {
            self.kick = (self.kick + s * 0.08).min(0.3);
        }
        self.kick_s += (self.kick - self.kick_s) * (1.0 - (-dt * 12.0).exp());

        // Ship follows its path snappily; the camera trails it more slowly, so
        // the ship visibly banks and slides across a steady frame.
        let (px, py) = (Self::ship_x(t), Self::ship_y(t));
        let ks = 1.0 - (-dt * 10.0).exp();
        let kc = 1.0 - (-dt * 5.0).exp();
        self.px_s += (px - self.px_s) * ks;
        self.py_s += (py - self.py_s) * ks;
        self.cx_s += (px - self.cx_s) * kc;
        self.cy_s += (py - self.cy_s) * kc;
        // Bank/pitch from the path derivatives (the ship leans into its turns).
        let raw_bank = ((Self::ship_x(t + 0.12) - Self::ship_x(t - 0.12)) / 0.24 * 0.55).clamp(-0.9, 0.9);
        let raw_pitch = ((Self::ship_y(t + 0.12) - Self::ship_y(t - 0.12)) / 0.24 * 0.4).clamp(-0.45, 0.45);
        self.bank_s += (raw_bank - self.bank_s) * (1.0 - (-dt * 7.0).exp());
        self.pitch_s += (raw_pitch - self.pitch_s) * (1.0 - (-dt * 7.0).exp());
        let raw_fov = 62.0 + ctx.feat.rms * 8.0 + self.kick_s * 10.0;
        self.fov_s += (raw_fov - self.fov_s) * (1.0 - (-dt * 8.0).exp());

        // Enemies whose hit moment just passed -> debris + shockwave, ON beat.
        let dead = self.enemies.partition_point(|e| e.hit_t <= t);
        if dead > self.prev_dead {
            for e in &self.enemies[self.prev_dead..dead] {
                let n = if e.boss { 16 } else { 10 };
                for k in 0..n {
                    let a = k as f32 / n as f32 * std::f32::consts::TAU;
                    self.bursts.push(Burst {
                        d: e.d,
                        x: e.x,
                        y: e.y,
                        vx: a.cos() * (1.5 + hash01(k * 7) * 2.5),
                        vy: a.sin() * (1.5 + hash01(k * 13) * 2.5),
                        vz: (hash01(k * 17) - 0.5) * 6.0,
                        life: 0.55 + hash01(k * 3) * 0.25,
                        hot: 1.0,
                    });
                }
                self.shells.push(Shell { d: e.d, x: e.x, y: e.y, age: 0.0 });
                if e.boss {
                    self.flash = self.flash.max(0.45);
                }
            }
        }
        self.prev_dead = dead;

        for b in &mut self.bursts {
            b.x += b.vx * dt;
            b.y += b.vy * dt;
            b.d += b.vz * dt;
            b.vy -= 7.0 * dt;
            b.life -= dt;
            b.hot = (b.hot - dt * 2.0).max(0.0);
        }
        self.bursts.retain(|b| b.life > 0.0);
        for s in &mut self.shells {
            s.age += dt;
        }
        self.shells.retain(|s| s.age < 0.7);
    }

    fn draw(&self, ctx: &FrameCtx) {
        let t = ctx.time;
        let feat = ctx.feat;
        let d_now = self.dist_at(t);
        let roll = self.roll_angle(t);

        // ================= 2D backdrop (deep space) =========================
        view::apply_screen_camera();
        clear_background(ink());
        let (sw, sh) = (view::screen_w(), view::screen_h());
        let horizon_y = sh * 0.48;
        for i in 0..14 {
            let k = i as f32 / 14.0;
            draw_rectangle(0.0, horizon_y * k, sw, horizon_y / 14.0 + 1.0, mix(ink(), HORIZON, k));
        }
        // A low amber star on the horizon — the light source the chrome mirrors.
        let (sunx, suny) = (sw * 0.60, horizon_y * 0.82);
        for k in 0..8 {
            let f = 1.0 - k as f32 / 8.0;
            draw_circle(sunx, suny, sh * (0.030 + f * 0.075), with_alpha(amber(), 0.018 + 0.026 * (1.0 - f)));
        }
        draw_circle(sunx, suny, sh * 0.028, with_alpha(mix(amber_glow(), spec(), 0.5), 0.85));
        // Star drifts, twinkling on treble.
        let star_px = (sh / 760.0 * 2.0).max(1.5);
        for i in 0..64 {
            let cx = if hash01(i * 7) < 0.6 { sw * 0.26 } else { sw * 0.76 };
            let x = cx + (hash01(i * 3 + 1) - 0.5) * sw * 0.55;
            let y = hash01(i * 3 + 2) * sh * 0.85;
            let tw = 0.5 + 0.5 * ((t * (1.0 + hash01(i) * 3.0) + i as f32).sin());
            draw_rectangle(x, y, star_px, star_px, with_alpha(spec(), (0.06 + 0.30 * feat.treble) * tw));
        }
        // Far asteroid-belt silhouette = the spectrum.
        let bw = sw / feat.bands.len() as f32;
        for (i, &e) in feat.bands.iter().enumerate() {
            let h = sh * (0.01 + e * e * 0.06);
            draw_rectangle(i as f32 * bw, horizon_y - h, bw * 0.92, h, mix(ink(), teal_deep(), 0.8));
        }
        draw_rectangle(0.0, horizon_y, sw, sh - horizon_y, HORIZON);

        // ================= 3D pass ==========================================
        // The camera is LEVEL — it trails the ship with lag and a whisper of
        // sympathetic bank, and it NEVER barrel-rolls with the ship.
        let cam_pos = vec3(self.cx_s * 0.8, self.p_cam_h + (self.cy_s - 1.15) * 0.3 + self.kick_s * 0.08, 5.4);
        set_camera(&Camera3D {
            position: cam_pos,
            target: vec3(self.cx_s * 0.9, 0.95 + (self.cy_s - 1.15) * 0.5, -8.0),
            up: vec3(self.bank_s * 0.10, 1.0, 0.0).normalize(),
            fovy: self.fov_s.to_radians(),
            aspect: Some(view::screen_w() / view::screen_h()),
            render_target: view::export_target(),
            ..Default::default()
        });

        // ---- the trench: wet-chrome floor + panel walls, UVs streaming with
        // distance so the whole world travels past (the Beat Surfer treatment).
        let (zn, zf) = (6.0f32, -FAR);
        let vrate = 0.075;
        let light_dir = vec3(-0.22, -0.68, 0.42); // matches the backdrop sun ahead-right
        let light_color = { let c = mix(amber(), spec(), 0.45); vec3(c.r, c.g, c.b) * 1.6 };
        let ambient = { let s = mix(slate(), teal_deep(), 0.5); vec3(s.r, s.g, s.b) * 1.7 };
        fn quad_into(cv: &mut Vec<Vertex>, ci: &mut Vec<u16>, c: [Vec3; 4], uv: [(f32, f32); 4], nrm: Vec3, col: Color) {
            let b = cv.len() as u16;
            for k in 0..4 {
                let mut v = Vertex::new(c[k].x, c[k].y, c[k].z, uv[k].0, uv[k].1, col);
                v.normal = vec4(nrm.x, nrm.y, nrm.z, 0.0);
                cv.push(v);
            }
            ci.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        let (v0, v1) = ((d_now - zn) * vrate, (d_now - zf) * vrate);
        let floor_c = mix(slate(), teal(), 0.32);
        let wall_c = mix(slate(), teal(), 0.30);
        let mut fv: Vec<Vertex> = Vec::with_capacity(4);
        let mut fi: Vec<u16> = Vec::new();
        quad_into(
            &mut fv,
            &mut fi,
            [vec3(-ROAD_HALF, 0.0, zn), vec3(ROAD_HALF, 0.0, zn), vec3(ROAD_HALF, 0.0, zf), vec3(-ROAD_HALF, 0.0, zf)],
            [(0.0, v0), (1.3, v0), (1.3, v1), (0.0, v1)],
            vec3(0.0, 1.0, 0.0),
            floor_c,
        );
        material3d::bind(
            material3d::Surface::Chrome,
            &material3d::LitParams {
                cam: cam_pos,
                light_dir,
                light_color,
                ambient,
                horizon: HORIZON,
                metal: 1.0,
                rough: 1.5, // wet deck: mirror-ish but diffused
                tile: vec2(1.2, 1.0),
                pulse: 0.0,
            },
        );
        draw_mesh(&Mesh { vertices: fv, indices: fi, texture: None });
        let mut wv: Vec<Vertex> = Vec::with_capacity(8);
        let mut wi: Vec<u16> = Vec::new();
        for side in [-1.0f32, 1.0] {
            let x = side * ROAD_HALF;
            quad_into(
                &mut wv,
                &mut wi,
                [vec3(x, 0.0, zn), vec3(x, WALL_H, zn), vec3(x, WALL_H, zf), vec3(x, 0.0, zf)],
                [(0.0, v0), (0.9, v0), (0.9, v1), (0.0, v1)],
                vec3(-side, 0.0, 0.0),
                wall_c,
            );
        }
        material3d::bind(
            material3d::Surface::Panel,
            &material3d::LitParams {
                cam: cam_pos,
                light_dir,
                light_color,
                ambient,
                horizon: HORIZON,
                metal: 0.5,
                rough: 0.9,
                tile: vec2(1.0, 1.0),
                pulse: 0.0,
            },
        );
        draw_mesh(&Mesh { vertices: wv, indices: wi, texture: None });
        material3d::unbind();

        // Wall light strips ticking past (mid-band lit), and overhead arches.
        let strip_gap = 13.0;
        let mut kd = ((d_now - 4.0) / strip_gap).ceil() as i32;
        loop {
            let sd = kd as f32 * strip_gap;
            let z = -(sd - d_now);
            if z < -FAR {
                break;
            }
            let lit = mix(teal_deep(), teal(), (0.25 + feat.mid * 0.75).min(1.0));
            for side in [-1.0f32, 1.0] {
                draw_cube(vec3(side * (ROAD_HALF - 0.06), 2.6, z), vec3(0.06, 0.5, 0.18), None, fog(lit, -z));
            }
            kd += 1;
        }
        let arch_gap = 31.0;
        let mut ka = ((d_now - 4.0) / arch_gap).ceil() as i32;
        loop {
            let ad = ka as f32 * arch_gap;
            let z = -(ad - d_now);
            if z < -FAR {
                break;
            }
            let post = mix(slate(), ink(), 0.35);
            draw_cube(vec3(0.0, WALL_H + 0.15, z), vec3(ROAD_HALF * 2.0 + 0.8, 0.3, 0.5), None, fog(post, -z));
            for side in [-1.0f32, 1.0] {
                draw_cube(vec3(side * (ROAD_HALF + 0.2), WALL_H * 0.5, z), vec3(0.4, WALL_H, 0.5), None, fog(post, -z));
            }
            let lamp = mix(mix(teal_deep(), amber(), 0.3), amber_glow(), (feat.bass * 0.9).min(1.0));
            draw_cube(vec3(0.0, WALL_H - 0.05, z), vec3(0.35, 0.12, 0.12), None, fog(lamp, -z));
            ka += 1;
        }

        // Asteroids tumbling past above the trench (mid-band scenery).
        for r in &self.rocks {
            let z = -(r.d - d_now);
            if !(-FAR..=2.0).contains(&z) {
                continue;
            }
            let s = r.r * (0.7 + 0.4 * feat.mid);
            let spin = t * 0.5 + r.seed as f32;
            draw_cube(vec3(r.x, r.y, z), vec3(s, s * 0.8, s) * (1.0 + 0.1 * spin.sin()), None, fog(mix(slate(), ink(), 0.5), -z));
            // Wire edges only up close — fogged wires read BRIGHTER than the
            // ink sky at distance, so far rocks would pop as floating outlines.
            if z > -38.0 {
                draw_cube_wires(vec3(r.x, r.y, z), vec3(s, s * 0.8, s) * 1.02, fog(mix(slate(), teal_deep(), 0.5), -z));
            }
        }

        // Checkpoint rings, threaded exactly by the flight path.
        for r in &self.rings {
            let z = -(r.d - d_now);
            if !(-FAR..=2.0).contains(&z) {
                continue;
            }
            let passing = (d_now - r.d).abs() < 1.5;
            let base = if r.gold { amber() } else { teal() };
            let c = if passing { mix(base, spec(), 0.7) } else { mix(base, spec(), 0.2 + 0.35 * feat.treble) };
            let rr = 1.9 + 0.15 * feat.mid;
            let segs = 16;
            for k in 0..segs {
                let a = k as f32 / segs as f32 * std::f32::consts::TAU;
                draw_cube(vec3(r.x + a.cos() * rr, r.y + a.sin() * rr, z), vec3(0.18, 0.18, 0.4), None, fog(c, -z));
            }
        }

        // Enemy fighters, banked into their slots; they flush hot as their
        // beat arrives (the volley's kill moment), then burst exactly on it.
        for e in &self.enemies {
            if e.hit_t <= t {
                continue;
            }
            let z = -(e.d - d_now);
            if !(-FAR..=2.0).contains(&z) {
                continue;
            }
            let near = (1.0 - ((e.hit_t - t) / 0.25).min(1.0)).max(0.0);
            let s = if e.boss { 1.35 + 0.3 * feat.bass } else { 1.0 };
            let bank = (e.x - Self::ship_x(t)) * -0.12 + (hash01(e.seed) - 0.5) * 0.3;
            let body = mix(mix(slate(), style::active().ember_shadow, 0.5), amber(), 0.25 + near * 0.6);
            draw_wedge(vec3(e.x, e.y, z), s, bank, body, mix(body, ink(), 0.4));
            if e.boss {
                draw_cube_wires(vec3(e.x, e.y, z), vec3(1.9, 1.3, 1.9) * s, with_alpha(amber_glow(), 0.45 + near * 0.4));
            }
        }

        // ---- the ship: a chrome fighter in its OWN rolled frame -------------
        // Bank + barrel roll rotate these basis vectors; the world stays put.
        let ship = vec3(self.px_s, self.py_s, -1.8);
        let ang = roll + self.bank_s;
        let (sr, cr) = ang.sin_cos();
        let right = vec3(cr, sr, 0.0);
        let up_l = vec3(-sr, cr, 0.0);
        let fwd = vec3(0.0, self.pitch_s * 0.35, -1.0).normalize();
        // Chrome hull (one small lit mesh: tapered fuselage + swept wings).
        let mut sv: Vec<Vertex> = Vec::new();
        let mut si: Vec<u16> = Vec::new();
        let hull = mix(spec(), teal(), 0.18);
        let mut squad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3, n_l: Vec3, col: Color| {
            let w = |v: Vec3| ship + right * v.x + up_l * v.y + fwd * (-v.z);
            let n = (right * n_l.x + up_l * n_l.y + fwd * (-n_l.z)).normalize();
            quad_into(&mut sv, &mut si, [w(a), w(b), w(c), w(d)], [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)], n, col);
        };
        // fuselage: nose at z=-1.1 (forward), tail at z=+0.9, tapered
        let (nw, nh, tw2, th) = (0.16f32, 0.11f32, 0.32f32, 0.20f32);
        squad(vec3(-nw, nh, -1.1), vec3(nw, nh, -1.1), vec3(tw2, th, 0.9), vec3(-tw2, th, 0.9), vec3(0.0, 1.0, -0.12), hull); // top
        squad(vec3(-nw, -nh, -1.1), vec3(-tw2, -th, 0.9), vec3(tw2, -th, 0.9), vec3(nw, -nh, -1.1), vec3(0.0, -1.0, -0.12), mix(hull, ink(), 0.25)); // belly
        squad(vec3(-nw, nh, -1.1), vec3(-tw2, th, 0.9), vec3(-tw2, -th, 0.9), vec3(-nw, -nh, -1.1), vec3(-1.0, 0.0, -0.1), hull); // left
        squad(vec3(nw, nh, -1.1), vec3(nw, -nh, -1.1), vec3(tw2, -th, 0.9), vec3(tw2, th, 0.9), vec3(1.0, 0.0, -0.1), hull); // right
        // Swept wings: PLATES with real thickness, dihedral tipped up enough
        // that the top surface catches the chase camera (paper-thin quads read
        // as hairlines from behind-above).
        for side in [-1.0f32, 1.0] {
            let (r0, r1) = (side * 0.30, side * 1.62);
            let wing_c = mix(hull, teal(), 0.10);
            let (y0, y1) = (0.0f32, 0.24f32); // root .. tip height (dihedral)
            let th_w = 0.05; // plate thickness
            // top + bottom + leading-edge face
            squad(vec3(r0, y0 + th_w, -0.35), vec3(r1, y1 + th_w, 0.7), vec3(r1, y1 + th_w, 1.02), vec3(r0, y0 + th_w, 0.55), vec3(side * -0.18, 1.0, 0.0), wing_c);
            squad(vec3(r0, y0, -0.35), vec3(r0, y0, 0.55), vec3(r1, y1, 1.02), vec3(r1, y1, 0.7), vec3(side * -0.18, -1.0, 0.0), mix(wing_c, ink(), 0.3));
            squad(vec3(r0, y0, -0.35), vec3(r1, y1, 0.7), vec3(r1, y1 + th_w, 0.7), vec3(r0, y0 + th_w, -0.35), vec3(side * 0.3, 0.1, -1.0), wing_c);
        }
        material3d::bind(
            material3d::Surface::Chrome,
            &material3d::LitParams {
                cam: cam_pos,
                light_dir,
                light_color,
                ambient,
                horizon: HORIZON,
                metal: 1.0,
                rough: 0.7,
                tile: vec2(1.0, 1.0),
                pulse: feat.bass * 0.3,
            },
        );
        draw_mesh(&Mesh { vertices: sv, indices: si, texture: None });
        material3d::unbind();
        // Unlit accents in the same frame: canopy, fins, engines, wingtips.
        let part = |c_l: Vec3, e1: Vec3, e2: Vec3, e3: Vec3, col: Color| {
            let we1 = right * e1.x + up_l * e1.y + fwd * (-e1.z);
            let we2 = right * e2.x + up_l * e2.y + fwd * (-e2.z);
            let we3 = right * e3.x + up_l * e3.y + fwd * (-e3.z);
            let wc = ship + right * c_l.x + up_l * c_l.y + fwd * (-c_l.z);
            draw_affine_parallelepiped(wc - we1 * 0.5 - we2 * 0.5 - we3 * 0.5, we1, we2, we3, None, col);
        };
        let box_e = |w: f32, h: f32, l: f32| (vec3(w, 0.0, 0.0), vec3(0.0, h, 0.0), vec3(0.0, 0.0, l));
        // canopy: a low teal-glass wedge behind the nose
        let (e1, e2, e3) = box_e(0.20, 0.11, 0.5);
        part(vec3(0.0, 0.17, -0.30), e1, e2, e3, mix(teal_deep(), spec(), 0.30));
        // twin fins, short and RAKED OUTWARD (sheared up-vector)
        for side in [-1.0f32, 1.0] {
            part(
                vec3(side * 0.22, 0.26, 0.72),
                vec3(0.05, 0.0, 0.0),
                vec3(side * 0.14, 0.30, 0.06), // raked blade
                vec3(0.0, 0.0, 0.34),
                mix(slate(), teal_deep(), 0.5),
            );
            // wingtip lights
            let (e1, e2, e3) = box_e(0.08, 0.08, 0.10);
            part(vec3(side * 1.58, 0.26, 0.86), e1, e2, e3, mix(amber_glow(), spec(), 0.4));
        }
        // engines: two restrained cores + a soft exhaust glow
        let eng = mix(mix(teal(), amber(), (feat.rms * 1.2).min(1.0)), ink(), 0.15);
        let eg = 0.10 * (1.0 + 0.5 * feat.bass);
        for side in [-1.0f32, 1.0] {
            let (e1, e2, e3) = box_e(eg, eg, 0.08);
            part(vec3(side * 0.15, -0.02, 0.96), e1, e2, e3, eng);
            let (e1, e2, e3) = box_e(eg * 0.55, eg * 0.55, 0.16);
            part(vec3(side * 0.15, -0.02, 1.08), e1, e2, e3, with_alpha(mix(eng, spec(), 0.5), 0.55));
        }

        // Lasers — fired with lead so they strike exactly on the beat.
        for s in &self.shots {
            if t < s.fire_t || t >= s.hit_t {
                continue;
            }
            let ez = -(s.td - d_now);
            if ez < -FAR {
                continue;
            }
            let k = ((t - s.fire_t) / (s.hit_t - s.fire_t)).clamp(0.0, 1.0);
            let target = vec3(s.tx, s.ty, ez);
            let c = style::grade((0.4 + 0.55 * s.power).clamp(0.0, 0.95));
            let muzzles: &[f32] = if s.twin { &[-1.5, 1.5] } else { &[0.0] };
            for &mxo in muzzles {
                let muzzle = ship + right * mxo + up_l * 0.12 - fwd * -0.2;
                let pos = muzzle + (target - muzzle) * k;
                draw_cube(pos, vec3(0.09, 0.09, 0.7), None, c);
                draw_line_3d(muzzle, pos, with_alpha(c, 0.45));
                if k < 0.12 {
                    draw_cube(muzzle, vec3(0.16, 0.16, 0.16), None, with_alpha(mix(c, spec(), 0.5), 0.8));
                }
            }
        }

        // Explosions: debris + an expanding wire shockwave.
        for b in &self.bursts {
            let z = -(b.d - d_now);
            if z < -FAR {
                continue;
            }
            let k = (b.life / 0.8).clamp(0.0, 1.0);
            let c = mix(style::active().ember_shadow, mix(amber(), spec(), b.hot), k);
            draw_cube(vec3(b.x, b.y, z), vec3(0.12, 0.12, 0.12) * k, None, fog(c, -z));
        }
        for s in &self.shells {
            let z = -(s.d - d_now);
            if z < -FAR {
                continue;
            }
            let rr = 0.3 + s.age * 2.4;
            let a = (1.0 - s.age / 0.7).clamp(0.0, 1.0) * 0.6;
            draw_cube_wires(vec3(s.x, s.y, z), vec3(rr, rr, rr), with_alpha(mix(amber(), spec(), 0.3), a));
        }

        // ================= 2D HUD ===========================================
        view::apply_screen_camera();
        if self.p_reticle > 0.5 {
            let (cx, cy) = (sw * 0.5, sh * 0.46);
            let r = sh * 0.045;
            let c = with_alpha(spec(), 0.6);
            for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                draw_line(cx + dx * r, cy + dy * r, cx + dx * r * 0.55, cy + dy * r, 2.0, c);
                draw_line(cx + dx * r, cy + dy * r, cx + dx * r, cy + dy * r * 0.55, 2.0, c);
            }
            draw_circle_lines(cx, cy - sh * 0.09, sh * 0.015 + feat.treble * 5.0, 1.5, with_alpha(amber(), 0.6));
        }
        draw_rectangle(sw * 0.04, sh * 0.93, sw * 0.16 * feat.rms.clamp(0.05, 1.0), sh * 0.012, with_alpha(teal(), 0.7));
        if self.flash > 0.001 {
            draw_rectangle(0.0, 0.0, sw, sh, with_alpha(spec(), 0.45 * self.flash));
        }

        style::finish();
        set_default_camera();
    }
}
