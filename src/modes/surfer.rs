//! Beat Surfer — an audio-driven Subway Surfers. Nobody is holding the phone:
//! the offline beat grid choreographs the whole run.
//!
//! Three parallel subway tracks run down a trench between station platforms.
//! At load, every beat becomes one MOVE that lands frame-exact on its beat:
//! heavy bass hits park a TRAIN in the runner's lane (the swerve completes
//! exactly on the beat), treble hits raise a striped HURDLE (jump apex on the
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

use crate::material3d;
use crate::modes::{Category, FrameCtx, Mode, Param};
use crate::style::{self, amber, amber_glow, hash01, ink, mix, slate, spec, teal, teal_deep, with_alpha};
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
const TRAIN_W: f32 = 1.9;
const TRAIN_H: f32 = 2.25;
const GANTRY_Y: f32 = 1.45; // beam clearance: too low to run under, fine to slide
const HORIZON: Color = Color::new(0.115, 0.105, 0.115, 1.0);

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
    jumps: Vec<(f32, f32)>,  // (d, strength) — hurdle in the runner's lane
    slides: Vec<(f32, f32)>, // (d, strength) — gantry across the trench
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
    slide_s: f32,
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

/// Does `[a,b]` overlap any span in `occ` on `lane` (with margin built in)?
fn occupied(occ: &[(i8, f32, f32)], lane: i8, a: f32, b: f32) -> bool {
    occ.iter().any(|&(l, s, e)| l == lane && a < e && s < b)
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
            slide_s: 0.0,
            run_phase: 0.0,
            p_traffic: 1.0,
            p_coins: 1.0,
            p_cam_h: 2.75,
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
        let i = self.slides.partition_point(|&(sd, _)| sd < d - SLIDE_M * 0.5);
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
        self.barriers = self.jumps.iter().map(|&(jd, _)| (self.lane_at(jd), jd)).collect();
        if self.p_traffic < 0.05 {
            return;
        }
        let mut occ: Vec<(i8, f32, f32)> =
            self.trains.iter().map(|t| (t.lane, t.d0 - 4.0, t.d0 + t.len + 4.0)).collect();

        // Parked trains fill the other lanes — the subway-yard texture.
        let mut d = 26.0f32;
        let mut k = 0i32;
        while d < self.total_d - 30.0 {
            k += 1;
            let lane = (hash01(k * 7) * 3.0) as i8;
            let len = 13.0 + hash01(k * 11) * 17.0;
            let step = (16.0 + hash01(k * 13) * 26.0) / self.p_traffic.max(0.2);
            // The runner must never share a lane with a parked train: sample the
            // path over the whole span (plus margin) before committing.
            let clear = !occupied(&occ, lane, d - 4.0, d + len + 4.0)
                && (0..=((len + 8.0) as i32)).all(|m| self.lane_at(d - 4.0 + m as f32) != lane);
            if clear {
                self.trains.push(Train { lane, d0: d, len, beat_t: 0.0, hero: false, seed: k });
                occ.push((lane, d - 4.0, d + len + 4.0));
            }
            d += step;
        }
        self.trains.sort_by(|a, b| a.d0.total_cmp(&b.d0));

        // Dressing hurdles beside the real ones (never in an occupied lane).
        let jumps = self.jumps.clone();
        for (ji, &(jd, _)) in jumps.iter().enumerate() {
            let run_lane = self.lane_at(jd);
            for l in 0..3i8 {
                if l != run_lane
                    && hash01(ji as i32 * 31 + l as i32) < 0.45
                    && !occupied(&occ, l, jd - 3.0, jd + 3.0)
                {
                    self.barriers.push((l, jd));
                }
            }
        }
        self.barriers.sort_by(|a, b| a.1.total_cmp(&b.1));
    }
}

/// Distance fog: exponential-squared lerp toward the horizon color.
fn fog(c: Color, dist: f32) -> Color {
    let x = dist.max(0.0) * 0.028;
    let f = (1.0 - (-x * x).exp()).clamp(0.0, 1.0);
    mix(c, HORIZON, f)
}

/// A bold 3D segment (a thin oriented box) — the runner and the street props.
fn seg3d(a: Vec3, b: Vec3, thick: f32, c: Color) {
    let ex = b - a;
    let len = ex.length();
    if len < 1e-4 {
        return;
    }
    let dir = ex / len;
    let up = if dir.y.abs() > 0.9 { vec3(1.0, 0.0, 0.0) } else { vec3(0.0, 1.0, 0.0) };
    let ey = dir.cross(up).normalize() * thick;
    let ez = dir.cross(ey).normalize() * thick;
    let origin = a - ey * 0.5 - ez * 0.5;
    draw_affine_parallelepiped(origin, ex, ey, ez, None, fog(c, -(a.z + b.z) * 0.5));
}

/// The runner: a small bold-segment figure in a cherry-red jacket. The pose is
/// a pure function of the run cycle + the active move: legs stride, arms pump,
/// knees tuck over a jump, the body drops into a compact crouch for a slide
/// (never a full fold — a pitched body reads as a smear from the chase cam),
/// and the whole figure banks into a swerve.
#[allow(clippy::too_many_arguments)] // one pose = one call
fn draw_runner(px: f32, py: f32, lean: f32, run: f32, jump_k: f32, slide_k: f32, treble: f32, beat: f32) {
    let crouch = 1.0 - slide_k * 0.48; // body height factor while sliding
    let tuck = jump_k; // knees-up amount while airborne
    let fwd_tilt = 0.14 + slide_k * 0.32 + jump_k * 0.10;

    // Local frame: x right, y up, z toward camera; lean rolls it about z.
    let (ls, lc) = lean.sin_cos();
    let tf = |v: Vec3| -> Vec3 {
        // forward tilt about x, then lean about z, then place
        let (ts, tc) = fwd_tilt.sin_cos();
        let p = vec3(v.x, v.y * tc - v.z * ts, v.y * ts + v.z * tc);
        vec3(px + p.x * lc - p.y * ls, py + p.x * ls + p.y * lc, p.z)
    };
    let jacket = mix(CHERRY, amber(), 0.30 + 0.25 * beat.min(1.0));
    let skin = mix(spec(), amber(), 0.25);
    let dark = mix(CHERRY, ink(), 0.45);

    let hip_y = 0.78 * crouch;
    let sh_y = hip_y + 0.46 * crouch; // shoulders
    let head_y = sh_y + 0.15;

    let leg = |side: f32, phase: f32| {
        let swing = if jump_k > 0.05 {
            0.45 + tuck * 0.5 // both knees tucked in the air
        } else if slide_k > 0.3 {
            0.55 + side * 0.06 // legs shot out front on the slide
        } else {
            phase.sin() * 0.5
        };
        let hip = vec3(side * 0.11, hip_y, 0.0);
        let knee = hip + vec3(0.0, -0.30 + tuck * 0.12 + slide_k * 0.16, swing * 0.24);
        let foot = knee + vec3(0.0, -0.36 + tuck * 0.20 + slide_k * 0.26, -swing * 0.16 + slide_k * 0.34);
        seg3d(tf(hip), tf(knee), 0.10, dark);
        seg3d(tf(knee), tf(foot), 0.09, dark);
        // a small forward foot so the stride reads
        seg3d(tf(foot), tf(foot + vec3(0.0, 0.02, 0.13)), 0.08, dark);
    };
    let arm = |side: f32, phase: f32| {
        let swing = if jump_k > 0.05 { -0.6 } else if slide_k > 0.3 { 0.5 } else { -phase.sin() * 0.45 };
        let sh = vec3(side * 0.20, sh_y, 0.0);
        let el = sh + vec3(side * 0.05, -0.17, swing * 0.15);
        let hand = el + vec3(0.0, -0.04 + jump_k * 0.20, swing * 0.16 + 0.09);
        seg3d(tf(sh), tf(el), 0.08, jacket);
        seg3d(tf(el), tf(hand), 0.07, jacket);
    };

    // torso + head (a stubby capsule reads as a hood)
    seg3d(tf(vec3(0.0, hip_y - 0.04, 0.0)), tf(vec3(0.0, sh_y, 0.0)), 0.20, jacket);
    seg3d(tf(vec3(0.0, sh_y + 0.06, 0.0)), tf(vec3(0.0, head_y + 0.10, 0.03)), 0.17, skin);
    let ph = run;
    leg(-1.0, ph);
    leg(1.0, ph + std::f32::consts::PI);
    arm(-1.0, ph + std::f32::consts::PI);
    arm(1.0, ph);
    // A treble-bright trail tip off the back of the jacket (the surfer's scarf).
    let sc = with_alpha(mix(jacket, spec(), 0.4), 0.5 + treble * 0.4);
    seg3d(tf(vec3(0.0, sh_y, -0.05)), tf(vec3(0.0, sh_y + 0.05, -0.34 - run.sin() * 0.05)), 0.05, sc);
}

/// A striped low barrier the runner hops (subway maintenance hurdle).
fn draw_hurdle(x: f32, z: f32, near: f32) {
    let w = 0.95;
    let bar = 0.58;
    let post = mix(slate(), ink(), 0.3);
    seg3d(vec3(x - w, 0.0, z), vec3(x - w, bar, z), 0.09, post);
    seg3d(vec3(x + w, 0.0, z), vec3(x + w, bar, z), 0.09, post);
    // hazard-striped top bar: alternating warm/dark chunks
    let n = 6;
    for k in 0..n {
        let x0 = x - w + (k as f32 / n as f32) * 2.0 * w;
        let x1 = x - w + ((k + 1) as f32 / n as f32) * 2.0 * w;
        let c = if k % 2 == 0 { mix(amber(), spec(), 0.15 + near * 0.5) } else { mix(slate(), ink(), 0.2) };
        seg3d(vec3(x0, bar, z), vec3(x1, bar, z), 0.13, c);
    }
}

/// An overhead signal gantry spanning the trench; the runner slides under it.
fn draw_gantry(z: f32, near: f32, mid: f32) {
    let post = mix(slate(), teal_deep(), 0.4);
    for side in [-1.0f32, 1.0] {
        let x = side * (TRENCH_HALF - 0.35);
        seg3d(vec3(x, 0.0, z), vec3(x, GANTRY_Y + 0.55, z), 0.12, post);
    }
    // The beam hangs LOW over the tracks — that's why the runner slides.
    seg3d(vec3(-(TRENCH_HALF - 0.35), GANTRY_Y, z), vec3(TRENCH_HALF - 0.35, GANTRY_Y, z), 0.16, post);
    seg3d(vec3(-(TRENCH_HALF - 0.4), GANTRY_Y + 0.55, z), vec3(TRENCH_HALF - 0.4, GANTRY_Y + 0.55, z), 0.10, post);
    // Signal heads over each lane, warming as the runner arrives.
    for l in 0..3i8 {
        let c = mix(mix(teal_deep(), teal(), mid), amber_glow(), near);
        draw_cube(vec3(lane_x(l), GANTRY_Y + 0.28, z), vec3(0.22, 0.22, 0.12), None, fog(c, -z));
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
        self.dist.clear();
        self.dist.push(0.0);
        let mut d = 0.0f32;
        for h in 0..p.rms.len() {
            let speed = BASE_SPEED * (0.6 + 0.9 * p.loudness_at(h as f32 * p.hop_dt));
            d += speed * p.hop_dt;
            self.dist.push(d);
        }
        self.total_d = d;

        // ---- 1) type + quantise the beats -----------------------------------
        // Tempo period from inter-onset intervals (median folded into 0.30..0.85s)
        // so events snap to the half-beat grid instead of jittering around it.
        let mut iois: Vec<f32> =
            p.beats.windows(2).map(|w| w[1].t - w[0].t).filter(|x| *x > 0.05).collect();
        iois.sort_by(|a, b| a.total_cmp(b));
        let mut period = if iois.is_empty() { 0.5 } else { iois[iois.len() / 2] };
        while period > 0.85 {
            period *= 0.5;
        }
        while period < 0.30 {
            period *= 2.0;
        }
        let half = period * 0.5;

        #[derive(Clone, Copy, PartialEq)]
        enum Want {
            Train,
            Jump,
            Slide,
        }
        struct Raw {
            d: f32,
            t: f32,
            want: Want,
            strength: f32,
        }
        let mut raw: Vec<Raw> = Vec::new();
        for b in &p.beats {
            if b.t < 1.6 || b.t > track.duration() - 1.2 {
                continue;
            }
            let mut t = b.t;
            let q = (t / half).round() * half;
            if (q - t).abs() < half * 0.35 {
                t = q;
            }
            let bass = ((b.strength - 1.3) / 2.7).clamp(0.0, 1.0);
            let (mid, treb) = (p.mid_at(t), p.treble_at(t));
            // Heavy hits are the trains (the hero dodges); bright hits jump;
            // the sustained body of the song ducks under the gantries.
            let want = if bass >= 0.45 {
                Want::Train
            } else if treb >= mid {
                Want::Jump
            } else {
                Want::Slide
            };
            raw.push(Raw { d: self.dist_at(t), t, want, strength: b.strength });
        }
        raw.sort_by(|a, b| a.d.total_cmp(&b.d));

        // ---- 2) min-gap sweep in distance (disjoint move windows) -----------
        let mut evs: Vec<Raw> = Vec::new();
        for e in raw {
            match evs.last_mut() {
                Some(prev) if e.d - prev.d < MIN_GAP_M => {
                    if e.strength > prev.strength {
                        *prev = e;
                    }
                }
                _ => evs.push(e),
            }
        }

        // ---- 3) lane pass: place trains, pick dodge targets -----------------
        // Walk the events in order carrying the runner's lane; a train blocks
        // the CURRENT lane and the dodge lands on the beat. The occupancy
        // ledger keeps every chosen target lane clear for the whole stay
        // (train spans are bounded, so a fixed look-ahead suffices).
        self.swerves.clear();
        self.jumps.clear();
        self.slides.clear();
        self.barriers.clear();
        self.trains.clear();
        let mut occ: Vec<(i8, f32, f32)> = Vec::new();
        let mut cur: i8 = 1;
        for (ei, e) in evs.iter().enumerate() {
            match e.want {
                Want::Train => {
                    let mut cands: Vec<i8> = [cur - 1, cur + 1]
                        .into_iter()
                        .filter(|l| (0..3).contains(l))
                        .filter(|&l| !occupied(&occ, l, e.d - SWERVE_M - 2.0, e.d + 18.0))
                        .collect();
                    if cands.is_empty() {
                        // Boxed in — the hit lands as a jump instead.
                        self.jumps.push((e.d, e.strength));
                        self.barriers.push((cur, e.d));
                        continue;
                    }
                    // Prefer drifting back toward the centre lane for framing.
                    cands.sort_by_key(|&l| (l - 1).abs());
                    let to = if cands.len() > 1 && hash01(ei as i32 * 17) < 0.35 { cands[1] } else { cands[0] };
                    let sn = ((e.strength - 1.3) / 2.7).clamp(0.0, 1.0);
                    let len = 15.0 + sn * 11.0;
                    let d0 = e.d + 2.0; // the nose sits just past the dodge point
                    self.trains.push(Train { lane: cur, d0, len, beat_t: e.t, hero: true, seed: ei as i32 });
                    occ.push((cur, d0 - 3.0, d0 + len + 3.0));
                    self.swerves.push(Swerve { d: e.d, from: cur, to });
                    cur = to;
                }
                Want::Jump => {
                    self.jumps.push((e.d, e.strength));
                    self.barriers.push((cur, e.d));
                }
                Want::Slide => {
                    self.slides.push((e.d, e.strength));
                }
            }
        }

        // ---- 4) scenery (parked trains + dressing hurdles) ------------------
        self.build_scenery();

        // ---- 5) coins on treble runs, laid on the runner's own future path --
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
        self.slide_s = 0.0;
        self.run_phase = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt;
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
        let raw_lean = ((self.lane_x_at(d_now + 1.6) - self.lane_x_at(d_now - 1.6)) * 0.16).clamp(-0.38, 0.38);
        let raw_fov = 58.0 + ctx.feat.rms * 9.0 + self.cam_kick_s * 12.0;
        let ks = 1.0 - (-dt * 10.0).exp();
        self.px_s += (px - self.px_s) * ks;
        self.py_s += (py - self.py_s) * (1.0 - (-dt * 8.0).exp());
        self.lean_s += (raw_lean - self.lean_s) * (1.0 - (-dt * 7.0).exp());
        self.fov_s += (raw_fov - self.fov_s) * (1.0 - (-dt * 8.0).exp());
        self.slide_s += (self.slide_k_at(d_now) - self.slide_s) * (1.0 - (-dt * 11.0).exp());
        self.run_phase += dt * (BASE_SPEED * 0.72) * (0.7 + ctx.feat.rms * 0.5);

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

        // ================= 2D backdrop ======================================
        view::apply_screen_camera();
        clear_background(ink());
        let (sw, sh) = (view::screen_w(), view::screen_h());
        let horizon_y = sh * 0.50;
        let strips = 14;
        for i in 0..strips {
            let k = i as f32 / strips as f32;
            draw_rectangle(0.0, horizon_y * k, sw, horizon_y / strips as f32 + 1.0, mix(ink(), HORIZON, k));
        }
        // A low dusk sun, off-centre — many low-alpha rings so the halo fades
        // without banding, then a cream core.
        let (sunx, suny) = (sw * 0.62, horizon_y * 0.78);
        for k in 0..8 {
            let f = 1.0 - k as f32 / 8.0;
            draw_circle(sunx, suny, sh * (0.038 + f * 0.085), with_alpha(amber(), 0.02 + 0.028 * (1.0 - f) + feat.bass * 0.008));
        }
        draw_circle(sunx, suny, sh * 0.036, with_alpha(mix(amber_glow(), spec(), 0.5), 0.88));
        // Stars in two loose drifts, twinkling on treble.
        let star_px = (sh / 760.0 * 2.0).max(1.5);
        for i in 0..48 {
            let cx = if hash01(i * 7) < 0.62 { sw * 0.24 } else { sw * 0.78 };
            let x = cx + (hash01(i * 3 + 1) - 0.5) * sw * 0.5;
            let y = hash01(i * 3 + 2) * horizon_y * 0.75;
            let tw = 0.5 + 0.5 * ((t * (1.0 + hash01(i) * 3.0) + i as f32).sin());
            draw_rectangle(x, y, star_px, star_px, with_alpha(spec(), (0.07 + 0.30 * feat.treble) * tw));
        }
        // City skyline silhouette breathing with the bands.
        let n = feat.bands.len();
        let bw = sw / n as f32;
        for (i, &e) in feat.bands.iter().enumerate() {
            let h = sh * (0.015 + e * e * 0.08);
            draw_rectangle(i as f32 * bw, horizon_y - h, bw * 0.94, h, Color::new(0.10, 0.09, 0.12, 1.0));
        }
        draw_rectangle(0.0, horizon_y, sw, sh - horizon_y, HORIZON);

        // ================= 3D pass ==========================================
        let cam_pos = vec3(px * 0.72, self.p_cam_h + py * 0.28 + self.cam_kick_s * 0.10, 5.6);
        set_camera(&Camera3D {
            position: cam_pos,
            target: vec3(px * 0.88, 1.15 + py * 0.42, -8.0),
            up: vec3(self.lean_s * 0.22, 1.0, 0.0).normalize(),
            fovy: self.fov_s.to_radians(),
            aspect: Some(view::screen_w() / view::screen_h()),
            render_target: view::export_target(),
            ..Default::default()
        });

        // ---- the trench: a wet-chrome roadbed between Panel platform slabs.
        // UV v rides the absolute distance, so the surfaces stream past. The
        // key light matches the backdrop sun (up, ahead-right), so the polished
        // bed and the train flanks mirror a hot streak of it.
        let (zn, zf) = (6.0f32, -FAR);
        let vrate = 0.085;
        let light_dir = vec3(-0.25, -0.72, 0.38);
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
        // Wet polished bed — bright enough albedo that the mirror term shows.
        let bed_c = mix(slate(), teal(), 0.34);
        let plat_c = mix(slate(), teal(), 0.30);
        let face_c = mix(slate(), ink(), 0.25);
        let mut bed_v: Vec<Vertex> = Vec::with_capacity(4);
        let mut bed_i: Vec<u16> = Vec::new();
        quad_into(
            &mut bed_v,
            &mut bed_i,
            [vec3(-TRENCH_HALF, 0.0, zn), vec3(TRENCH_HALF, 0.0, zn), vec3(TRENCH_HALF, 0.0, zf), vec3(-TRENCH_HALF, 0.0, zf)],
            [(0.0, v0), (1.2, v0), (1.2, v1), (0.0, v1)],
            vec3(0.0, 1.0, 0.0),
            bed_c,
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
                rough: 1.6, // wet asphalt: mirror-ish but diffused
                tile: vec2(1.2, 1.0),
                pulse: 0.0, // the ground is static — the music is read by the actors
            },
        );
        draw_mesh(&Mesh { vertices: bed_v, indices: bed_i, texture: None });
        let mut cv: Vec<Vertex> = Vec::with_capacity(16);
        let mut ci: Vec<u16> = Vec::new();
        for side in [-1.0f32, 1.0] {
            let x0 = side * TRENCH_HALF;
            let x1 = side * (TRENCH_HALF + 4.4);
            // platform face (the trench wall)
            quad_into(
                &mut cv,
                &mut ci,
                [vec3(x0, 0.0, zn), vec3(x0, 0.85, zn), vec3(x0, 0.85, zf), vec3(x0, 0.0, zf)],
                [(0.0, v0), (0.2, v0), (0.2, v1), (0.0, v1)],
                vec3(-side, 0.0, 0.0),
                face_c,
            );
            // platform top
            quad_into(
                &mut cv,
                &mut ci,
                [vec3(x0, 0.85, zn), vec3(x1, 0.85, zn), vec3(x1, 0.85, zf), vec3(x0, 0.85, zf)],
                [(0.0, v0), (0.8, v0), (0.8, v1), (0.0, v1)],
                vec3(0.0, 1.0, 0.0),
                plat_c,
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
                metal: 0.35,
                rough: 0.95,
                tile: vec2(1.0, 1.0),
                pulse: 0.0,
            },
        );
        draw_mesh(&Mesh { vertices: cv, indices: ci, texture: None });
        material3d::unbind();

        // ---- ties + rails (the tracks stream underfoot) --------------------
        // Ties are a whisper — dark enough to carry the streaming motion, light
        // enough not to zebra-stripe the bed — and they run to the fog line.
        let tie_gap = 2.6;
        let mut td = ((d_now - 4.0) / tie_gap).ceil() * tie_gap;
        while td < d_now + FAR * 0.95 {
            let z = -(td - d_now);
            draw_plane(vec3(0.0, 0.012, z), vec2(TRENCH_HALF - 0.25, 0.11), None, fog(mix(slate(), ink(), 0.45), -z));
            td += tie_gap;
        }
        let glint = (0.25 + feat.treble * 0.6).min(1.0);
        for l in 0..3i8 {
            for off in [-0.55f32, 0.55] {
                let x = lane_x(l) + off;
                let mut z = 4.0f32;
                while z > -FAR {
                    let z1 = (z - 7.0).max(-FAR);
                    let c = fog(mix(teal(), spec(), glint * 0.4), -(z + z1) * 0.5);
                    draw_line_3d(vec3(x, 0.05, z), vec3(x, 0.05, z1), c);
                    z = z1;
                }
            }
        }

        // ---- platform props: pillars, lamps, buildings ----------------------
        let prop_gap = 15.0;
        let mut k0 = ((d_now - 6.0) / prop_gap).ceil() as i32;
        loop {
            let pd = k0 as f32 * prop_gap;
            let z = -(pd - d_now);
            if z < -FAR {
                break;
            }
            let side = if k0 % 2 == 0 { -1.0 } else { 1.0 };
            let x = side * (TRENCH_HALF + 1.1);
            // pillar + lamp head (lamps breathe with the mids)
            draw_cube(vec3(x, 2.0, z), vec3(0.26, 4.0 - 1.7, 0.26), None, fog(mix(slate(), teal_deep(), 0.5), -z));
            let lamp = mix(mix(teal_deep(), amber(), 0.3), amber_glow(), (feat.mid * 0.8).min(1.0));
            draw_cube(vec3(x - side * 0.45, 3.05, z), vec3(0.55, 0.09, 0.09), None, fog(mix(slate(), ink(), 0.3), -z));
            draw_cube(vec3(x - side * 0.75, 2.95, z), vec3(0.16, 0.10, 0.16), None, fog(lamp, -z));
            k0 += 1;
        }
        // Buildings behind the platforms, windows lit by the mids.
        let b_gap = 19.0;
        let mut kb = ((d_now - 10.0) / b_gap).ceil() as i32;
        loop {
            let bd = kb as f32 * b_gap;
            let z = -(bd - d_now);
            if z < -FAR {
                break;
            }
            // Skip buildings close to the camera plane: at 19 m spacing a slab
            // can otherwise loom right beside the lens and fill the sky.
            if z > -10.0 {
                kb += 1;
                continue;
            }
            for side in [-1.0f32, 1.0] {
                let hsh = kb * 13 + if side < 0.0 { 7 } else { 19 };
                let w = 3.2 + hash01(hsh) * 2.6;
                let h = 3.5 + hash01(hsh * 3) * 6.5;
                let x = side * (TRENCH_HALF + 6.8 + hash01(hsh * 5) * 2.0);
                draw_cube(vec3(x, 0.85 + h * 0.5, z), vec3(w, h, w * 0.8), None, fog(mix(ink(), slate(), 0.65), -z));
                // two lit window strips on the trackside face
                let win = mix(slate(), amber_glow(), 0.12 + feat.mid * 0.45);
                for wy in [0.35f32, 0.65] {
                    draw_cube(
                        vec3(x - side * (w * 0.5 + 0.02), 0.85 + h * wy, z),
                        vec3(0.04, 0.22, w * 0.55),
                        None,
                        fog(win, -z),
                    );
                }
            }
            kb += 1;
        }

        // ---- trains: chrome bodies (one lit mesh for all visible cars) ------
        // The whole skin is near-mirror metal: the flanks pick up the graded
        // sky, the sun streak sweeps along a car as it passes, and a hero
        // train flushes warm right at its dodge beat (vertex tint = F0).
        let mut tv: Vec<Vertex> = Vec::new();
        let mut ti: Vec<u16> = Vec::new();
        let mut visible: Vec<(usize, f32, f32)> = Vec::new(); // (train idx, z_nose, z_tail)
        for (i, tr) in self.trains.iter().enumerate() {
            let z_nose = -(tr.d0 - d_now);
            let z_tail = -(tr.d0 + tr.len - d_now);
            if z_tail > 2.5 || z_nose < -FAR {
                continue;
            }
            visible.push((i, z_nose, z_tail));
            let x = lane_x(tr.lane);
            let (x0, x1) = (x - TRAIN_W * 0.5, x + TRAIN_W * 0.5);
            let (y0, y1) = (0.22f32, TRAIN_H);
            let tint = match tr.seed.rem_euclid(3) {
                0 => mix(spec(), teal(), 0.38),
                1 => mix(spec(), slate(), 0.42),
                _ => mix(spec(), style::active().ember_shadow, 0.35),
            };
            let near = if tr.hero { (1.0 - ((tr.beat_t - t).abs() / 0.22).min(1.0)).max(0.0) } else { 0.0 };
            let c = mix(tint, amber(), near * 0.55);
            let (u0, u1) = (tr.d0 * 0.08, (tr.d0 + tr.len) * 0.08);
            let q = |tv: &mut Vec<Vertex>, ti: &mut Vec<u16>, cs: [Vec3; 4], uv: [(f32, f32); 4], n: Vec3| {
                quad_into(tv, ti, cs, uv, n, c);
            };
            // flanks
            q(&mut tv, &mut ti, [vec3(x0, y0, z_nose), vec3(x0, y1, z_nose), vec3(x0, y1, z_tail), vec3(x0, y0, z_tail)], [(u0, 0.0), (u0, 0.8), (u1, 0.8), (u1, 0.0)], vec3(-1.0, 0.0, 0.0));
            q(&mut tv, &mut ti, [vec3(x1, y0, z_nose), vec3(x1, y0, z_tail), vec3(x1, y1, z_tail), vec3(x1, y1, z_nose)], [(u0, 0.0), (u1, 0.0), (u1, 0.8), (u0, 0.8)], vec3(1.0, 0.0, 0.0));
            // roof
            q(&mut tv, &mut ti, [vec3(x0, y1, z_nose), vec3(x1, y1, z_nose), vec3(x1, y1, z_tail), vec3(x0, y1, z_tail)], [(u0, 0.0), (u0, 0.6), (u1, 0.6), (u1, 0.0)], vec3(0.0, 1.0, 0.0));
            // nose + tail caps
            q(&mut tv, &mut ti, [vec3(x0, y0, z_nose), vec3(x1, y0, z_nose), vec3(x1, y1, z_nose), vec3(x0, y1, z_nose)], [(0.0, 0.0), (0.6, 0.0), (0.6, 0.8), (0.0, 0.8)], vec3(0.0, 0.0, 1.0));
            q(&mut tv, &mut ti, [vec3(x0, y0, z_tail), vec3(x0, y1, z_tail), vec3(x1, y1, z_tail), vec3(x1, y0, z_tail)], [(0.0, 0.0), (0.0, 0.8), (0.6, 0.8), (0.6, 0.0)], vec3(0.0, 0.0, -1.0));
        }
        if !tv.is_empty() {
            material3d::bind(
                material3d::Surface::Chrome,
                &material3d::LitParams {
                    cam: cam_pos,
                    light_dir,
                    light_color,
                    ambient,
                    horizon: HORIZON,
                    metal: 1.0,
                    rough: 0.9,
                    tile: vec2(1.0, 1.0),
                    pulse: feat.bass * 0.25,
                },
            );
            draw_mesh(&Mesh { vertices: tv, indices: ti, texture: None });
            material3d::unbind();
        }
        // Unlit accents over the chrome: dark skirt, window band, headlights.
        for &(i, z_nose, z_tail) in &visible {
            let tr = &self.trains[i];
            let x = lane_x(tr.lane);
            let zc = (z_nose + z_tail) * 0.5;
            let dist = -zc;
            let near = if tr.hero { (1.0 - ((tr.beat_t - t).abs() / 0.22).min(1.0)).max(0.0) } else { 0.0 };
            draw_cube(vec3(x, 0.12, zc), vec3(TRAIN_W * 0.92, 0.24, tr.len * 0.995), None, fog(mix(ink(), slate(), 0.4), dist));
            let win = mix(mix(slate(), spec(), 0.18), amber_glow(), (0.1 + feat.mid * 0.6).min(1.0));
            for side in [-1.0f32, 1.0] {
                draw_cube(vec3(x + side * (TRAIN_W * 0.5 + 0.012), 1.55, zc), vec3(0.03, 0.34, tr.len * 0.88), None, fog(win, dist));
            }
            // headlights flaring with the bass (hero trains flare hardest)
            let flare = (0.25 + feat.bass * 0.6 + near * 0.6).min(1.2);
            let hl = mix(amber(), spec(), 0.55);
            for side in [-1.0f32, 1.0] {
                draw_cube(vec3(x + side * 0.5, 0.75, z_nose + 0.02), vec3(0.22, 0.22, 0.05), None, with_alpha(hl, (0.5 + flare * 0.4).min(1.0)));
            }
            if flare > 0.6 && z_nose < 1.0 {
                draw_cube(vec3(x, 0.8, z_nose + 0.15), vec3(TRAIN_W * 0.9, 1.1, 0.02), None, with_alpha(hl, (flare - 0.6) * 0.25));
            }
        }

        // ---- hurdles + gantries ---------------------------------------------
        for &(l, bd) in &self.barriers {
            let z = -(bd - d_now);
            if !(-FAR..=2.5).contains(&z) {
                continue;
            }
            let near = (1.0 - ((bd - d_now).abs() / 6.0).min(1.0)).max(0.0);
            draw_hurdle(lane_x(l), z, near * 0.7);
        }
        for &(sd, _) in &self.slides {
            let z = -(sd - d_now);
            if !(-FAR..=2.5).contains(&z) {
                continue;
            }
            let near = (1.0 - ((sd - d_now).abs() / 7.0).min(1.0)).max(0.0);
            draw_gantry(z, near, feat.mid);
        }

        // ---- coins ------------------------------------------------------------
        if self.p_coins > 0.5 {
            let spin = t * 3.0 + feat.treble * 5.0;
            for (i, c) in self.coins.iter().enumerate().skip(self.prev_collected) {
                let z = -(c.d - d_now);
                if !(-FAR * 0.75..=1.5).contains(&z) {
                    continue;
                }
                let a = spin + i as f32 * 0.7;
                let r = 0.20;
                let e1 = vec3(a.cos() * r * 2.0, 0.0, a.sin() * r * 2.0);
                let e2 = vec3(0.0, r * 2.0, 0.0);
                let e3 = vec3(-a.sin() * 0.05, 0.0, a.cos() * 0.05);
                let gold = fog(mix(amber(), spec(), 0.15 + 0.3 * feat.treble), -z);
                let origin = vec3(c.x, c.y, z) - e1 / 2.0 - e2 / 2.0 - e3 / 2.0;
                draw_affine_parallelepiped(origin, e1, e2, e3, None, gold);
            }
        }
        for s in &self.sparkles {
            let z = -(s.d - d_now);
            let k = (s.life / 0.5).clamp(0.0, 1.0);
            draw_cube(vec3(s.x, s.y, z), vec3(0.07, 0.07, 0.07) * k, None, fog(mix(amber_glow(), spec(), 0.5), -z));
        }

        // ---- the runner -------------------------------------------------------
        // Pose reads the RAW path curves (smooth by construction) so the jump
        // apex and the slide floor land exactly; only the camera is low-passed.
        let pyj = self.jump_y_at(d_now);
        let slide = self.slide_s.max(self.slide_k_at(d_now) * 0.7);
        let jump_k = (pyj / JUMP_APEX).clamp(0.0, 1.0);
        let grounded = pyj <= 0.05;
        let run = self.run_phase;
        let bob = if grounded && slide < 0.3 { (run * 2.0).sin().abs() * 0.04 } else { 0.0 };
        let pxr = self.lane_x_at(d_now);

        // Shadow grounds the figure.
        let sh_w = 0.36 * (1.0 - (pyj / 4.0).min(0.8));
        draw_plane(vec3(pxr, 0.016, 0.0), vec2(sh_w, 0.3), None, Color::new(0.0, 0.0, 0.0, 0.34));
        let beat = feat.beat.unwrap_or(0.0);
        draw_runner(pxr, pyj + bob, self.lean_s, run, jump_k, slide, feat.treble, beat);

        // Vignette over the composited 3D frame.
        view::apply_screen_camera();
        style::finish();
        set_default_camera();
    }
}
