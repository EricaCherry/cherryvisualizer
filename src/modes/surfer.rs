//! Beat Surfer. The offline beat grid choreographs the whole subway run.
//!
//! Three parallel subway tracks run down a trench between station platforms.
//! At load, every beat becomes one MOVE that lands frame-exact on its beat:
//! heavy bass hits park a TRAIN in the runner's lane (the swerve completes
//! exactly on the beat), bright hits raise a HURDLE (jump apex on the
//! beat), and the remaining mids hang an overhead GANTRY (deepest point of the
//! slide on the beat). A min-gap sweep in distance keeps every move window
//! disjoint, and a lane-occupancy ledger guarantees the runner never swerves
//! into a parked train — when both neighbour lanes are blocked, the event
//! demotes itself to a jump. Treble runs lay coin arcs along the runner's own
//! future path, so every coin is collected exactly on the music.
//!
//! Live layers on top: loudness drives the speed and FOV, bass flares the
//! train headlights, mids light the skyline windows, treble glints the rails.

use macroquad::prelude::*;

use crate::material3d::arcade::{Scene, World, sky};
use crate::modes::course::{self, Kind};
use crate::modes::{Category, FrameCtx, Mode, Param};
use crate::style::{amber, amber_glow, hash01, ink, mix, slate, spec, teal, teal_deep};
use crate::track::Track;
use crate::view;

// ---- world tuning -----------------------------------------------------------
const LANE_W: f32 = 2.3; // lane spacing; lane x = (lane-1)*LANE_W
const TRENCH_HALF: f32 = 4.1; // trench half-width (platform faces)
const FAR: f32 = 84.0;
const BASE_SPEED: f32 = 14.5; // m/s at average loudness
const MIN_GAP_M: f32 = 13.0; // between choreographed moves (> any move window)
const SWERVE_M: f32 = 5.0; // the dodge finishes this far after it starts — ON the beat
const JUMP_M: f32 = 8.0; // jump window; apex at the centre (the beat)
const SLIDE_M: f32 = 9.0; // slide window; deepest at the centre (the beat)
const JUMP_APEX: f32 = 1.5;
const MAX_TRAIN_LEN: f32 = 30.;
const TRAIN_W: f32 = 1.9;
const TRAIN_H: f32 = 2.25;
const GANTRY_Y: f32 = 1.45; // beam clearance: too low to run under, fine to slide

/// The runner's cherry-red jacket — the mascot, tinted toward the theme's warm.
const CHERRY: Color = Color::new(0.78, 0.16, 0.22, 1.0);

#[derive(Clone, Copy)]
struct Swerve {
    d: f32,
    from: i8,
    to: i8,
}

#[derive(Clone, Copy)]
struct Train {
    lane: i8,
    d0: f32,
    len: f32,
    /// Beat time of the dodge for hero trains (0 for parked scenery).
    beat_t: f32,
    hero: bool,
    seed: i32,
}

pub struct Surfer {
    hop_dt: f32,
    dist: Vec<f32>,
    total_d: f32,
    // ---- the choreography (built once per track) ----
    swerves: Vec<Swerve>,
    jumps: Vec<(f32, f32)>,   // (d, strength) — hurdle in the runner's lane
    slides: Vec<(f32, f32)>,  // (d, strength) — gantry across the trench
    barriers: Vec<(i8, f32)>, // every drawn hurdle (runner's + dressing)
    trains: Vec<Train>,
    coins: Vec<CoinSpot>,
    sparkles: Vec<Sparkle>,
    prev_collected: usize,
    // ---- smoothed followers (update writes, draw reads) ----
    cam_kick: f32,
    cam_kick_s: f32,
    fov_s: f32,
    lean_s: f32,
    px_s: f32,
    py_s: f32,
    last_t: f32,
    run_phase: f32,
    // ---- live knobs ----
    p_traffic: f32,
    p_coins: f32,
    p_cam_h: f32,
}

struct CoinSpot {
    t: f32,
    d: f32,
    x: f32,
    y: f32,
}

struct Sparkle {
    d: f32,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    vd: f32,
    life: f32,
}

fn lane_x(l: i8) -> f32 {
    (l as f32 - 1.0) * LANE_W
}

/// Probe a sorted slice starting with the earliest possible overlapping
/// nose, so rebuilding traffic doesn't rescan the whole song for each train.
fn occupied(trains: &[Train], lane: i8, a: f32, b: f32) -> bool {
    let start = trains.partition_point(|tr| tr.d0 < a - MAX_TRAIN_LEN);
    trains[start..]
        .iter()
        .take_while(|tr| tr.d0 < b)
        .any(|tr| tr.lane == lane && tr.d0 + tr.len > a)
}

impl Surfer {
    pub fn new() -> Self {
        Surfer {
            hop_dt: 1.0 / 60.0,
            dist: vec![0.0],
            total_d: 0.0,
            swerves: Vec::new(),
            jumps: Vec::new(),
            slides: Vec::new(),
            barriers: Vec::new(),
            trains: Vec::new(),
            coins: Vec::new(),
            sparkles: Vec::new(),
            prev_collected: 0,
            cam_kick: 0.0,
            cam_kick_s: 0.0,
            fov_s: 58.0,
            lean_s: 0.0,
            px_s: 0.0,
            py_s: 0.0,
            last_t: 0.0,
            run_phase: 0.0,
            p_traffic: 1.0,
            p_coins: 1.0,
            p_cam_h: 2.75,
        }
    }

    fn dist_at(&self, t: f32) -> f32 {
        course::at(&self.dist, self.hop_dt, t)
    }

    /// The runner's x at distance `d`: the current lane, easing across during a
    /// swerve window so the crossing lands exactly on the beat distance.
    fn lane_x_at(&self, d: f32) -> f32 {
        let i = self.swerves.partition_point(|s| s.d <= d);
        let cur = if i == 0 { 1 } else { self.swerves[i - 1].to };
        if let Some(s) = self.swerves.get(i)
            && d > s.d - SWERVE_M
        {
            let k = ((d - (s.d - SWERVE_M)) / SWERVE_M).clamp(0.0, 1.0);
            let k = k * k * (3.0 - 2.0 * k);
            return lane_x(s.from) + (lane_x(s.to) - lane_x(s.from)) * k;
        }
        lane_x(cur)
    }

    /// The lane the runner occupies at distance `d` (ignoring mid-swerve blend).
    fn lane_at(&self, d: f32) -> i8 {
        let i = self.swerves.partition_point(|s| s.d <= d);
        if i == 0 { 1 } else { self.swerves[i - 1].to }
    }

    /// Jump arc height at distance `d` (0 outside every jump window).
    fn jump_y_at(&self, d: f32) -> f32 {
        let i = self.jumps.partition_point(|&(jd, _)| jd < d - JUMP_M * 0.5);
        if let Some(&(jd, s)) = self.jumps.get(i)
            && (d - jd).abs() <= JUMP_M * 0.5
        {
            let k = (d - (jd - JUMP_M * 0.5)) / JUMP_M;
            return (k * std::f32::consts::PI).sin() * JUMP_APEX * (0.9 + 0.05 * s.min(2.0));
        }
        0.0
    }

    /// Slide depth 0..1 at distance `d` (1 = fully crouched, at the beat).
    fn slide_k_at(&self, d: f32) -> f32 {
        let i = self
            .slides
            .partition_point(|&(sd, _)| sd < d - SLIDE_M * 0.5);
        if let Some(&(sd, _)) = self.slides.get(i)
            && (d - sd).abs() <= SLIDE_M * 0.5
        {
            let k = (d - (sd - SLIDE_M * 0.5)) / SLIDE_M;
            return (k * std::f32::consts::PI).sin();
        }
        0.0
    }

    /// Parked scenery trains + dressing hurdles, regenerated when Traffic moves.
    /// Everything is checked against the runner's path and the hero trains, so
    /// the dressing can never sit where the choreography needs a clear lane.
    fn build_scenery(&mut self) {
        self.trains.retain(|t| t.hero);
        // Keep only the runner's own hurdles (one per jump, in its lane at that
        // distance); the dressing is regenerated below.
        self.barriers = self
            .jumps
            .iter()
            .map(|&(jd, _)| (self.lane_at(jd), jd))
            .collect();
        if self.p_traffic < 0.05 {
            return;
        }
        let heroes = self.trains.len();

        // Parked trains fill the other lanes — the subway-yard texture.
        let mut d = 26.0f32;
        let mut k = 0i32;
        while d < self.total_d - MAX_TRAIN_LEN {
            k += 1;
            let lane = ((hash01(k * 7) * 3.0) as i8).min(2);
            let len = 13.0 + hash01(k * 11) * 17.0;
            let step = (16.0 + hash01(k * 13) * 26.0) / self.p_traffic.max(0.2);
            // Hero and scenery noses are individually sorted until merged.
            // Reserve the entire incoming swerve, including its lateral blend.
            let first = self.swerves.partition_point(|s| s.d < d - 4.);
            let clear = !occupied(&self.trains[..heroes], lane, d - 8., d + len + 8.)
                && !occupied(&self.trains[heroes..], lane, d - 8., d + len + 8.)
                && self.lane_at(d - 4.) != lane
                && !self.swerves[first..]
                    .iter()
                    .take_while(|s| s.d < d + len + SWERVE_M)
                    .any(|s| s.to == lane);
            if clear {
                self.trains.push(Train {
                    lane,
                    d0: d,
                    len,
                    beat_t: 0.0,
                    hero: false,
                    seed: k,
                });
            }
            d += step;
        }
        self.trains.sort_by(|a, b| a.d0.total_cmp(&b.d0));

        // Dressing hurdles beside the real ones (never in an occupied lane).
        for (ji, &(jd, _)) in self.jumps.iter().enumerate() {
            let run_lane = self.lane_at(jd);
            for l in 0..3i8 {
                if l != run_lane
                    && hash01(ji as i32 * 31 + l as i32) < 0.45
                    && !occupied(&self.trains, l, jd - 7.0, jd + 7.0)
                {
                    self.barriers.push((l, jd));
                }
            }
        }
        self.barriers.sort_by(|a, b| a.1.total_cmp(&b.1));
    }
}

/// Articulated courier, in metres. Travel is toward -Z. Blend move poses
/// continuously with the stride, rotating the chest about the hips.
fn runner(m: &mut Scene, origin: Vec3, lean: f32, phase: f32, jump: f32, slide: f32, energy: f32) {
    let j = &mut m.enamel;
    let coat = mix(CHERRY, amber(), 0.66);
    let suit = mix(slate(), teal_deep(), 0.46);
    let boot = mix(spec(), teal(), 0.12);
    let hip = origin + Vec3::Y * (0.82 - 0.53 * slide);
    let pose =
        Quat::from_rotation_z(-lean) * Quat::from_rotation_x(-0.17 - 0.48 * slide - 0.12 * jump);
    let tf = |x, y, z| hip + pose * vec3(x, y, z);
    let basis = [pose * Vec3::X, pose * Vec3::Z, pose * Vec3::Y];
    j.loft(
        hip,
        basis,
        &[
            (-0.10, 0., 0.),
            (-0.04, 0.17, 0.12),
            (0.04, 0.15, 0.12),
            (0.40, 0.215, 0.155),
            (0.49, 0.165, 0.11),
            (0.51, 0., 0.),
        ],
        16,
        coat,
    );
    j.loft(
        hip,
        basis,
        &[(-0.035, 0.18, 0.13), (0.02, 0.18, 0.13)],
        16,
        suit,
    );
    j.oval(
        tf(0., 0.49, 0.035),
        vec3(0.225, 0.092, 0.178),
        mix(coat, ink(), 0.33),
    );
    // Pearl helmet with a smoked wraparound band and cherry centre stripe.
    let head = tf(0., 0.695, -0.025);
    j.oval(head, vec3(0.188, 0.207, 0.185), boot);
    m.alloy.loft(
        head,
        basis,
        &[
            (-0.074, 0.185, 0.185),
            (0.012, 0.199, 0.197),
            (0.052, 0.187, 0.185),
        ],
        20,
        suit,
    );
    j.beam(
        head + pose * vec3(-0.064, -0.013, 0.19),
        head + pose * vec3(0.064, -0.013, 0.19),
        0.022,
        amber(),
        2.3,
    );
    j.oval(tf(0., 0.28, 0.128), vec3(0.139, 0.19, 0.07), suit);
    for side in [-1.0, 1.0] {
        j.beam(
            tf(0., 0.212, 0.192),
            tf(side * 0.088, 0.29, 0.19),
            0.032,
            teal(),
            1.4 + energy,
        );
        j.oval(
            head + pose * vec3(side * 0.185, -0.015, 0.),
            vec3(0.036, 0.091, 0.084),
            coat,
        );
        let stride = phase.sin() * side;
        let run = (1. - jump) * (1. - slide);
        let knee = hip
            + vec3(
                side * (0.116 + jump * 0.065),
                -0.34 + 0.19 * jump + 0.31 * slide,
                -0.086 - 0.21 * stride * run - 0.24 * jump - 0.28 * slide,
            );
        let foot = origin
            + vec3(
                side * 0.13,
                0.096 + (stride.min(0.).powi(2) * 0.29) * run + jump * (0.55 - 0.13 * side),
                0.028 - stride * 0.36 * run + jump * (0.15 - 0.13 * side) - 0.66 * slide,
            );
        j.limb(hip + Vec3::X * side * 0.089, knee, 0.106, 0.082, suit);
        j.limb(knee, foot, 0.083, 0.054, suit);
        j.oval(foot - Vec3::Z * 0.038, vec3(0.084, 0.083, 0.14), boot);
        j.beam(
            foot + vec3(-0.055, -0.02, 0.085),
            foot + vec3(0.055, -0.02, 0.085),
            0.027,
            amber_glow(),
            1.6,
        );
        let shoulder = tf(side * 0.19, 0.416, 0.);
        let elbow = tf(
            side * (0.257 + 0.19 * jump),
            0.183 + 0.16 * jump,
            0.09 + stride * run * 0.196 + slide * 0.16,
        );
        let hand = elbow
            + pose
                * vec3(
                    side * (0.04 + 0.174 * jump),
                    0.026 + 0.12 * jump - 0.22 * slide,
                    -0.192 + stride * run * 0.13 + slide * 0.31,
                );
        j.limb(shoulder, elbow, 0.092, 0.065, coat);
        j.limb(elbow, hand, 0.071, 0.048, coat);
        j.oval(hand, vec3(0.059, 0.067, 0.073), suit);
        j.oval(elbow.lerp(hand, 0.72), Vec3::splat(0.066), boot);
    }
    // A tapered fabric pennant follows the turn with a wave down its length.
    let edge = |u: f32| {
        let p = tf(
            -0.12 - 0.31 * u - lean * u,
            0.48 + 0.08 * u * (phase - 5.4 * u).sin() - 0.11 * u,
            0.095 + 0.57 * u,
        );
        let r = Vec3::Y * (0.058 - 0.03 * u);
        [p - r, p + r]
    };
    for i in 0..12 {
        let [a, b] = edge(i as f32 / 12.);
        let [c, d] = edge((i + 1) as f32 / 12.);
        j.face(
            [a, b, d, c],
            Vec3::Z,
            if i == 9 { spec() } else { coat },
            Rect::default(),
            0.87,
        );
    }
}

fn station(scene: &mut Scene, d: f32, ctx: &FrameCtx) {
    let p = &mut scene.panels;
    let power = ctx.feat.mid;
    let concrete = mix(teal_deep(), slate(), 0.54);
    let near = 5.0;
    for side in [-1., 1.] {
        let x = side * TRENCH_HALF;
        p.block(
            vec3(x + 2.0 * side, 0.42, (near - FAR) * 0.5),
            vec3(4., 0.84, FAR + near),
            concrete,
        );
        p.beam(
            vec3(x, 0.72, near),
            vec3(x, 0.72, -FAR),
            0.062,
            if side < 0. { teal() } else { amber_glow() },
            1.0 + power,
        );
        // Repeated platform light stanchions and their return ribs.
        for i in -1..8 {
            let z = d.rem_euclid(12.) - 12. * i as f32;
            if z > near || z < -FAR {
                continue;
            }
            let a = vec3(x + side * 1.25, 0.8, z);
            let b = vec3(a.x, 3.15, z);
            let c = vec3(x, 3.42, z);
            p.beam(a, b, 0.17, concrete, 0.);
            p.beam(b, c, 0.17, concrete, 0.);
            p.beam(
                b - Vec3::Y * 0.1,
                c - Vec3::Y * 0.1,
                0.082,
                mix(teal(), spec(), 0.54),
                1.4 + power,
            );
            p.block(a + Vec3::Y * 0.26, vec3(0.36, 0.52, 0.35), teal_deep());
        }
        p.block(
            vec3(side * 12., 0.02, (near - FAR) * 0.5),
            vec3(9., 0.11, FAR + near),
            ink(),
        );
        // Glazed facades track independent frequency bins.
        for i in 0..10 {
            let k = (d / 10.).floor() as i32 + i;
            let z = d - 10. * k as f32;
            let seed = k * 41 + if side < 0. { 12 } else { 37 };
            let x = side * (12. + hash01(seed) * 4.);
            let h = 5. + hash01(seed * 3) * 13.;
            let w = 4. + hash01(seed * 5) * 3.;
            let bands = &ctx.feat.bands;
            let level = bands[seed.unsigned_abs() as usize % bands.len()];
            let left = x - w * 0.5;
            let right = x + w * 0.5;
            let front = z + 4.9;
            let near_x = x - side * w * 0.5;
            let color = mix(slate(), teal_deep(), 0.25 + hash01(seed * 3) * 0.48);
            let uv = Rect::new(
                (k % 71) as f32 * 17.,
                0.,
                (w * 1.8).ceil(),
                (h * 1.5).ceil(),
            );
            p.face(
                [
                    vec3(left, 0., front),
                    vec3(right, 0., front),
                    vec3(right, h, front),
                    vec3(left, h, front),
                ],
                Vec3::Z,
                color,
                uv,
                -4. - level,
            );
            p.face(
                [
                    vec3(near_x, 0., z - 4.9),
                    vec3(near_x, 0., front),
                    vec3(near_x, h, front),
                    vec3(near_x, h, z - 4.9),
                ],
                -Vec3::X * side,
                color,
                Rect { w: 16., ..uv },
                -4. - level,
            );
            p.block(vec3(x, h, z), vec3(w + 0.07, 0.22, 9.9), color);
            if hash01(seed * 73) > 0.46 {
                p.beam(
                    vec3(near_x, h - 0.3, front),
                    vec3(near_x, h - 0.30, z - 4.9),
                    0.068,
                    teal(),
                    0.48 + level * 0.36,
                );
                p.beam(
                    vec3(left, h - 0.3, front),
                    vec3(right, h - 0.3, front),
                    0.068,
                    teal(),
                    0.48 + level * 0.36,
                );
            }
            p.beam(vec3(x, h, z), vec3(x, h + 1.4, z), 0.075, concrete, 0.);
            p.block(vec3(x, h + 1.4, z), Vec3::splat(0.12), amber());
        }
        for lane in 0..3 {
            let rail = lane_x(lane) + side * 0.58;
            scene.alloy.block(
                vec3(rail, 0.037, (near - FAR) * 0.5),
                vec3(0.095, 0.074, FAR + near),
                mix(teal(), spec(), 0.48 + ctx.feat.treble * 0.27),
            );
        }
    }
    for i in -1..38 {
        let z = d.rem_euclid(2.3) - i as f32 * 2.3;
        p.block(
            vec3(0., 0.014, z),
            vec3(7.4, 0.025, 0.23),
            mix(ink(), slate(), 0.72),
        );
    }
}

fn train(m: &mut Scene, tr: &Train, z: f32, ctx: &FrameCtx) {
    let x = lane_x(tr.lane);
    let len = tr.len;
    let near = if tr.hero {
        (1. - (tr.beat_t - ctx.time).abs() / 0.26).max(0.)
    } else {
        0.
    };
    let accent = if tr.seed % 2 == 0 { teal() } else { amber() };
    let body = mix(mix(spec(), accent, 0.25 + near * 0.16), slate(), 0.49);
    let glass = mix(ink(), teal_deep(), 0.21);
    let center = vec3(x, 1.2, z);
    let half = TRAIN_W * 0.5;
    let h = TRAIN_H - 1.2;
    // Rounded stainless capsule with a stepped nose, window ribbon and skirt.
    m.alloy.loft(
        center,
        [Vec3::X, Vec3::Y, Vec3::Z],
        &[
            (-len, 0., 0.),
            (-len, half * 0.86, h * 0.89),
            (-len + 0.4, half, h),
            (-0.6, half, h),
            (-0.16, half * 0.96, h * 0.94),
            (0., 0.76, 0.86),
            (0., 0., 0.),
        ],
        20,
        body,
    );
    let p = &mut m.enamel;
    // Roof service panels, air intakes and lengthwise accent strips.
    for i in 0..((len - 1.0) / 3.4) as i32 {
        let center = vec3(x, TRAIN_H, z - 2.0 - i as f32 * 3.4);
        m.panels.block(
            center,
            vec3(0.81, 0.119, 1.68),
            mix(slate(), teal_deep(), 0.54),
        );
        for j in -3..=3 {
            let rib = center + vec3(0., 0.059, j as f32 * 0.174);
            p.beam(rib - Vec3::X * 0.33, rib + Vec3::X * 0.33, 0.054, glass, 0.);
        }
    }
    p.block(
        vec3(x, 0.23, z - len * 0.5),
        vec3(1.48, 0.4, len - 0.11),
        glass,
    );
    p.block(vec3(x, 1.485, z + 0.002), vec3(1.39, 0.62, 0.045), glass);
    p.block(vec3(x, 0.69, z + 0.008), vec3(1.3, 0.24, 0.039), glass);
    p.beam(
        vec3(x - 0.45, 1.935, z),
        vec3(x + 0.45, 1.935, z),
        0.041,
        accent,
        1.8,
    );
    for side in [-1., 1.] {
        let lamp = vec3(x + side * 0.5, 0.69, z + 0.04);
        p.beam(
            lamp - Vec3::X * 0.122,
            lamp + Vec3::X * 0.122,
            0.086,
            mix(spec(), amber_glow(), 0.24),
            1.32 + ctx.feat.bass + near,
        );
        p.beam(
            vec3(x + side * 0.65, 1.989, z - 0.59),
            vec3(x + side * 0.65, 1.989, z - len + 0.46),
            0.045,
            accent,
            0.64,
        );
        let flank = x + side * half;
        p.beam(
            vec3(flank, 1.075, z - 0.46),
            vec3(flank, 1.075, z - len + 0.42),
            0.087,
            accent,
            0.8 + near,
        );
        for i in 0..((len - 1.) / 1.5) as i32 {
            let wz = z - 1.21 - i as f32 * 1.5;
            p.block(
                vec3(flank - side * 0.06, 1.492, wz),
                vec3(0.135, 0.56, 1.24),
                glass,
            );
            let tint = mix(teal_deep(), spec(), 0.13 + hash01(i * 7 + tr.seed) * 0.48);
            p.block(
                vec3(flank + side * 0.01, 1.51, wz),
                vec3(0.016, 0.43, 1.085),
                tint,
            );
        }
    }
}

impl Mode for Surfer {
    fn name(&self) -> &'static str {
        "Beat Surfer"
    }

    fn about(&self) -> &'static str {
        "An audio-driven subway run: beats park the trains, fire the jumps and time every dodge."
    }

    fn category(&self) -> Category {
        Category::Game
    }

    fn own_background(&self) -> bool {
        true
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Traffic", self.p_traffic, 0.0, 2.0),
            Param::int("Coins", self.p_coins as i32, 0, 1),
            Param::float("Camera height", self.p_cam_h, 2.3, 3.6),
        ]
    }

    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Traffic" => {
                self.p_traffic = v;
                self.build_scenery();
            }
            "Coins" => self.p_coins = v,
            "Camera height" => self.p_cam_h = v,
            _ => {}
        }
    }

    fn reset(&mut self, track: &Track) {
        let p = &track.profile;
        self.hop_dt = p.hop_dt;

        // World speed follows the loudness curve; integrating it puts every
        // event in cumulative-distance space, so beats arrive frame-exact.
        self.dist = course::distances(p, BASE_SPEED);
        self.total_d = *self.dist.last().unwrap();
        let evs = course::build_course(p, &self.dist, track.duration(), MIN_GAP_M);

        // Place trains and pick dodge targets.
        // Walk the events in order carrying the runner's lane; a train blocks
        // the CURRENT lane and the dodge lands on the beat. The occupancy
        // ledger keeps every chosen target lane clear for the whole stay
        // (train spans are bounded, so a fixed look-ahead suffices).
        self.swerves.clear();
        self.jumps.clear();
        self.slides.clear();
        self.barriers.clear();
        self.trains.clear();
        let mut cur: i8 = 1;
        for (ei, e) in evs.iter().enumerate() {
            match e.kind {
                Kind::Block => {
                    let mut cands: Vec<i8> = [cur - 1, cur + 1]
                        .into_iter()
                        .filter(|l| (0..3).contains(l))
                        .filter(|&l| !occupied(&self.trains, l, e.d - SWERVE_M - 5.0, e.d + 21.0))
                        .collect();
                    if cands.is_empty() {
                        // Boxed in — the hit lands as a jump instead.
                        self.jumps.push((e.d, e.strength));
                        continue;
                    }
                    // Prefer drifting back toward the centre lane for framing.
                    cands.sort_by_key(|&l| (l - 1).abs());
                    let to = if cands.len() > 1 && hash01(ei as i32 * 17) < 0.35 {
                        cands[1]
                    } else {
                        cands[0]
                    };
                    let sn = ((e.strength - 1.3) / 2.7).clamp(0.0, 1.0);
                    let len = 15.0 + sn * 11.0;
                    let d0 = e.d + 2.0; // the nose sits just past the dodge point
                    self.trains.push(Train {
                        lane: cur,
                        d0,
                        len,
                        beat_t: e.t,
                        hero: true,
                        seed: ei as i32,
                    });

                    self.swerves.push(Swerve {
                        d: e.d,
                        from: cur,
                        to,
                    });
                    cur = to;
                }
                Kind::Wave | Kind::Pit => {
                    self.jumps.push((e.d, e.strength));
                }
                Kind::Loop => {
                    self.slides.push((e.d, e.strength));
                }
            }
        }

        self.build_scenery();

        // Place coins directly along the future path.
        self.coins.clear();
        let mut last_coin = -1.0f32;
        for h in 0..p.rms.len() {
            let t = h as f32 * p.hop_dt;
            if t < 1.2 || p.treble_at(t) < 0.5 || t - last_coin < 0.13 {
                continue;
            }
            let cd = self.dist_at(t);
            self.coins.push(CoinSpot {
                t,
                d: cd,
                x: self.lane_x_at(cd),
                y: 0.62 + self.jump_y_at(cd),
            });
            last_coin = t;
        }

        self.sparkles.clear();
        self.prev_collected = 0;
        self.cam_kick = 0.0;
        self.cam_kick_s = 0.0;
        self.fov_s = 58.0;
        self.lean_s = 0.0;
        self.px_s = 0.0;
        self.py_s = 0.0;
        self.last_t = 0.0;
        self.run_phase = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
        let jumped = ctx.time < self.last_t || ctx.time - self.last_t > dt.max(0.0) + 0.15;
        self.last_t = ctx.time;
        if jumped {
            self.sparkles.clear();
            self.prev_collected = self.coins.partition_point(|c| c.t <= ctx.time);
            self.px_s = self.lane_x_at(self.dist_at(ctx.time));
            self.py_s = self.jump_y_at(self.dist_at(ctx.time));
            self.cam_kick = 0.0;
            self.cam_kick_s = 0.0;
            self.lean_s = 0.0;
        }
        // Beats nudge the camera through a fast envelope + a low-passed follower.
        self.cam_kick = (self.cam_kick - dt * 4.0).max(0.0);
        if let Some(s) = ctx.feat.beat {
            self.cam_kick = (self.cam_kick + s * 0.09).min(0.32);
        }
        self.cam_kick_s += (self.cam_kick - self.cam_kick_s) * (1.0 - (-dt * 12.0).exp());

        let d_now = self.dist_at(ctx.time);
        let px = self.lane_x_at(d_now);
        let py = self.jump_y_at(d_now);
        // Lean into the lane change: the x-derivative of the path.
        let raw_lean =
            ((self.lane_x_at(d_now + 1.6) - self.lane_x_at(d_now - 1.6)) * 0.16).clamp(-0.38, 0.38);
        let raw_fov = 58.0 + ctx.feat.rms * 9.0 + self.cam_kick_s * 12.0;
        let ks = 1.0 - (-dt * 10.0).exp();
        self.px_s += (px - self.px_s) * ks;
        self.py_s += (py - self.py_s) * (1.0 - (-dt * 8.0).exp());
        self.lean_s += (raw_lean - self.lean_s) * (1.0 - (-dt * 7.0).exp());
        self.fov_s += (raw_fov - self.fov_s) * (1.0 - (-dt * 8.0).exp());
        self.run_phase = (d_now * 0.76) % std::f32::consts::TAU;

        // Coins collected since last frame -> sparkles where they were.
        let collected = self.coins.partition_point(|c| c.t <= ctx.time);
        if collected > self.prev_collected && self.p_coins > 0.5 {
            for c in &self.coins[self.prev_collected..collected] {
                for k in 0..6 {
                    let a = k as f32 / 6.0 * std::f32::consts::TAU;
                    self.sparkles.push(Sparkle {
                        d: c.d,
                        x: c.x + a.cos() * 0.1,
                        y: c.y + 0.1,
                        vx: a.cos() * 1.6,
                        vy: 2.0 + a.sin().abs() * 1.5,
                        vd: a.sin() * 1.2,
                        life: 0.5,
                    });
                }
            }
        }
        self.prev_collected = collected;

        for s in &mut self.sparkles {
            s.x += s.vx * dt;
            s.y += s.vy * dt;
            s.d += s.vd * dt;
            s.vy -= 9.0 * dt;
            s.life -= dt;
        }
        self.sparkles.retain(|s| s.life > 0.0);
    }

    fn draw(&self, ctx: &FrameCtx) {
        let t = ctx.time;
        let feat = ctx.feat;
        let d_now = self.dist_at(t);
        let px = self.px_s;
        let py = self.py_s;

        sky(World::Metro, px, ctx);
        let cam_pos = vec3(
            px * 0.72,
            self.p_cam_h + py * 0.28 + self.cam_kick_s * 0.10,
            4.75,
        );
        set_camera(&Camera3D {
            position: cam_pos,
            target: vec3(px * 0.88, 1.1 + py * 0.42, -8.0),
            up: vec3(self.lean_s * 0.22, 1.0, 0.0).normalize(),
            fovy: self.fov_s.to_radians(),
            aspect: Some(view::screen_w() / view::screen_h()),
            render_target: view::export_target(),
            ..Default::default()
        });

        let mut m = Scene::default();
        m.deck(World::Metro, TRENCH_HALF, d_now, FAR, self.lane_x_at(d_now));
        station(&mut m, d_now, ctx);

        // Visibility queries remain bounded even near the end of a long mix.
        let first = self.trains.partition_point(|tr| tr.d0 < d_now - 36.);
        for tr in &self.trains[first..] {
            let z = d_now - tr.d0;
            if z < -FAR {
                break;
            }
            if z - tr.len < 4.75 {
                train(&mut m, tr, z, ctx);
            }
        }
        let first = self.barriers.partition_point(|&(_, d)| d < d_now - 2.0);
        for &(lane, d) in &self.barriers[first..] {
            let z = d_now - d;
            if z < -FAR {
                break;
            }
            let x = lane_x(lane);
            for side in [-1., 1.] {
                let foot = vec3(x + side * 0.84, 0., z);
                m.panels
                    .beam(foot, foot + Vec3::Y * 0.64, 0.126, teal_deep(), 0.);
                m.enamel.beam(
                    vec3(x, 0.76, z + 0.069),
                    vec3(x + side * 0.48, 0.48, z + 0.069),
                    0.078,
                    amber_glow(),
                    1.6,
                );
            }
            m.panels
                .block(vec3(x, 0.565, z), vec3(1.91, 0.29, 0.13), slate());
        }
        let first = self.slides.partition_point(|&(d, _)| d < d_now - 1.6);
        for &(d, _) in &self.slides[first..] {
            let z = d_now - d;
            if z < -FAR {
                break;
            }
            // Only the occupied lane receives the low gate. The overhead
            // cross-member clears a train on either side.
            let x = lane_x(self.lane_at(d));
            m.panels
                .block(vec3(0., 3.44, z), vec3(7.95, 0.23, 0.24), teal_deep());
            for side in [-1., 1.] {
                m.panels.block(
                    vec3(3.88 * side, 1.73, z),
                    vec3(0.18, 3.46, 0.26),
                    teal_deep(),
                );
                m.panels.block(
                    vec3(x + side * 0.77, 2.47, z),
                    vec3(0.084, 1.88, 0.11),
                    teal_deep(),
                );
                m.enamel.beam(
                    vec3(x, GANTRY_Y + 0.115, z + 0.105),
                    vec3(x + side * 0.43, GANTRY_Y + 0.41, z + 0.105),
                    0.073,
                    amber_glow(),
                    1.8,
                );
            }
            m.panels
                .block(vec3(x, GANTRY_Y + 0.25, z), vec3(1.98, 0.5, 0.20), slate());
        }

        if self.p_coins > 0.5 {
            let first = self.coins.partition_point(|c| c.t <= t);
            for (i, c) in self.coins.iter().enumerate().skip(first) {
                let z = d_now - c.d;
                if z < -FAR * 0.8 {
                    break;
                }
                let a = t * 3.0 + i as f32 * 0.7;
                let right = vec3(a.cos(), 0., a.sin());
                let normal = right.cross(Vec3::Y);
                let basis = [right, Vec3::Y, normal];
                let center = vec3(c.x, c.y, z);
                m.alloy.loft(
                    center,
                    basis,
                    &[
                        (-0.035, 0., 0.),
                        (-0.03, 0.17, 0.17),
                        (0., 0.204, 0.204),
                        (0.03, 0.17, 0.17),
                        (0.035, 0., 0.),
                    ],
                    16,
                    amber_glow(),
                );
                let front = center + normal * normal.z.signum() * 0.038;
                m.enamel.beam(
                    front - Vec3::Y * 0.088,
                    front + Vec3::Y * 0.088,
                    0.04,
                    spec(),
                    1.3 + feat.treble,
                );
            }
            for s in &self.sparkles {
                let p = vec3(s.x, s.y, d_now - s.d);
                m.enamel.beam(
                    p,
                    p + Vec3::Y * s.life * 0.23,
                    0.039 * s.life,
                    amber_glow(),
                    1.7,
                );
            }
        }
        let jump = self.jump_y_at(d_now);
        let slide = self.slide_k_at(d_now);
        let runner_x = self.lane_x_at(d_now);
        let bounce = self.run_phase.sin().powi(2) * 0.041 * (1. - slide);
        runner(
            &mut m,
            vec3(runner_x, jump + bounce + 0.032, 0.),
            self.lean_s,
            self.run_phase,
            jump / JUMP_APEX,
            slide,
            feat.mid,
        );
        m.draw(World::Metro, cam_pos, feat.bass * 0.46);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_does_not_spawn_old_pickups() {
        let mut track = course::test_track();
        track.profile.treb.fill(0.8);
        let mut game = Surfer::new();
        game.reset(&track);
        let feat = crate::analysis::Features::default();
        let time = 14.2;
        game.update(&FrameCtx {
            wave: &[],
            feat: &feat,
            track: &track,
            time,
            dt: 1. / 60.,
        });
        assert!(!game.coins.is_empty());
        assert!(game.sparkles.is_empty());
        assert_eq!(game.px_s, game.lane_x_at(game.dist_at(time)));
    }

    #[test]
    fn lane_changes_finish_on_time_and_do_not_enter_traffic() {
        let mut game = Surfer::new();
        game.reset(&course::test_track());
        assert!(!game.swerves.is_empty() && !game.slides.is_empty());
        for density in [0., 1., 2.] {
            game.set_param("Traffic", density);
            for tr in &game.trains {
                if tr.hero {
                    let dodge = game.dist_at(tr.beat_t);
                    assert_eq!(game.lane_x_at(dodge - SWERVE_M), lane_x(tr.lane));
                    assert_eq!((game.lane_x_at(dodge) - lane_x(tr.lane)).abs(), LANE_W);
                }
                for i in 0..=64 {
                    let d = tr.d0 + tr.len * i as f32 / 64.;
                    assert!((game.lane_x_at(d) - lane_x(tr.lane)).abs() > TRAIN_W * 0.5 + 0.29);
                }
            }
        }
    }
}
