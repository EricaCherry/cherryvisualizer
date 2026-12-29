//! Jellyfish — a deep-sea drifter the music swims. The bell is a lit dome that
//! contracts in a travelling wave (the swim stroke fires on the bass), trailing
//! tentacles sway with the mids and shiver on treble, and beats light the bell
//! from inside. Light shafts and drifting motes set the depth; the whole scene
//! bobs on a slow current.

use macroquad::prelude::*;

use crate::material3d;
use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, hash01, mix, spec, teal, teal_deep, with_alpha};
use crate::track::Track;
use crate::view;

const RINGS: usize = 18;
const SECTORS: usize = 40;
const DEEP: Color = Color::new(0.055, 0.09, 0.115, 1.0);

pub struct Jelly {
    stroke: f32, // swim-cycle phase (advances on bass)
    glow: f32,   // beat-lit bell interior
    bob: f32,
    tentacles: f32,
    sway: f32,
}

impl Jelly {
    pub fn new() -> Self {
        Jelly {
            stroke: 0.0,
            glow: 0.0,
            bob: 0.0,
            tentacles: 9.0,
            sway: 1.0,
        }
    }
}

impl Mode for Jelly {
    fn name(&self) -> &'static str {
        "Jellyfish"
    }
    fn about(&self) -> &'static str {
        "A deep-sea jellyfish the music swims — bass fires the stroke, mids sway the tentacles."
    }
    fn own_background(&self) -> bool {
        true
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::int("Tentacles", self.tentacles as i32, 5, 14),
            Param::float("Sway", self.sway, 0.0, 2.0),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Tentacles" => self.tentacles = v,
            "Sway" => self.sway = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.stroke = 0.0;
        self.glow = 0.0;
        self.bob = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        // The swim stroke is driven by the music's pulse: idle drift when quiet,
        // firm strokes when the bass works.
        self.stroke += ctx.dt * (0.9 + ctx.feat.bass * 3.2 + ctx.feat.rms * 0.8);
        self.bob += ctx.dt * 0.5;
        self.glow = (self.glow - ctx.dt * 2.2).max(0.0);
        if let Some(s) = ctx.feat.beat
            && s > 1.5
        {
            self.glow = (self.glow + s * 0.25).min(1.0);
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let feat = ctx.feat;
        let t = ctx.time;

        // ---- deep-sea backdrop ----------------------------------------------
        view::apply_screen_camera();
        clear_background(style::ink());
        let (sw, sh) = (view::screen_w(), view::screen_h());
        crate::atmosphere::draw(crate::atmosphere::Scene::Sea, ctx, vec4(0., 0., 0., 0.));
        // Drifting motes (marine snow), twinkling on treble.
        let mote_px = (sh / 760.0 * 2.0).max(1.5);
        for i in 0..44 {
            let x = (hash01(i * 3 + 1) + t * 0.004 * (1.0 + hash01(i * 5))).fract() * sw;
            let y = (hash01(i * 3 + 2) + t * 0.010 * (1.0 + hash01(i) * 2.0)).fract() * sh;
            let tw = 0.5 + 0.5 * ((t * (1.0 + hash01(i) * 2.0) + i as f32).sin());
            draw_rectangle(
                x,
                y,
                mote_px,
                mote_px,
                with_alpha(spec(), (0.04 + 0.22 * feat.treble) * tw),
            );
        }

        // ---- the jellyfish ---------------------------------------------------
        // Swim kinematics: contraction travels down the bell; the body bobs and
        // is lifted a little by loudness (it rides the music's energy).
        let squeeze = self.stroke.sin() * 0.5 + 0.5; // 0 relaxed .. 1 contracted
        let center = vec3(
            (self.bob * 0.7).sin() * 0.5,
            2.35 + (self.bob).sin() * 0.28 + feat.rms * 0.5,
            (self.bob * 0.43).cos() * 0.3,
        );
        let bell_r = 1.55;

        let cam_pos = vec3(0.0, 1.5, 6.4);
        set_camera(&Camera3D {
            position: cam_pos,
            target: vec3(0.0, 2.1, 0.0),
            up: vec3(0.0, 1.0, 0.0),
            fovy: (52.0 + feat.rms * 6.0).to_radians(),
            aspect: Some(view::screen_w() / view::screen_h()),
            render_target: view::export_target(),
            ..Default::default()
        });

        // Bell: a dome whose radius contracts in a travelling wave from crown to
        // skirt — the classic medusa stroke. Slight flare past the equator.
        let mut verts: Vec<Vertex> = Vec::with_capacity((RINGS + 1) * (SECTORS + 1));
        let lat_max = 0.62 * std::f32::consts::PI;
        for ri in 0..=RINGS {
            let k = ri as f32 / RINGS as f32;
            let theta = k * lat_max;
            let pinch = 1.0 + 0.14 * (self.stroke - k * 2.4).sin() * (0.35 + feat.bass)
                - squeeze * 0.10 * k;
            let stretch = 1.0 + squeeze * 0.16; // contracted bell grows taller
            for si in 0..=SECTORS {
                let lon = si as f32 / SECTORS as f32;
                let phi = lon * std::f32::consts::TAU;
                // A gentle skirt undulation — kept subtle; a sharp scallop reads
                // as serrated teeth on the rim's silhouette.
                let r =
                    bell_r * pinch * (1.0 + 0.022 * (phi * 5.0 + self.stroke * 0.7).sin() * k * k);
                let x = center.x + theta.sin() * phi.cos() * r;
                let y = center.y + theta.cos() * r * stretch;
                let z = center.z + theta.sin() * phi.sin() * r;
                // Energy grade: lit from inside on the beat, cool at the skirt.
                let vein = (0.5 + 0.5 * (phi * 12. + theta.sin() * 0.7).cos()).powi(5);
                let e = 0.32 + 0.18 * k + vein * 0.36 + self.glow * 0.19;
                verts.push(Vertex::new(x, y, z, lon * 3.0, k * 1.5, grade(e.min(0.95))));
            }
        }
        let cols = SECTORS + 1;
        let mut idx: Vec<u16> = Vec::with_capacity(RINGS * SECTORS * 6);
        for ri in 0..RINGS {
            for si in 0..SECTORS {
                let a = (ri * cols + si) as u16;
                let b = a + 1;
                let c = a + cols as u16 + 1;
                let d = a + cols as u16;
                idx.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        material3d::accumulate_normals(&mut verts, &idx);
        material3d::bind(
            material3d::Surface::Rock,
            &material3d::LitParams {
                cam: cam_pos,
                light_dir: vec3(0.12, -1.0, -0.25), // sunlight from the surface
                light_color: {
                    let c = mix(teal(), spec(), 0.55);
                    vec3(c.r, c.g, c.b) * 1.5
                },
                ambient: {
                    let s = teal_deep();
                    vec3(s.r, s.g, s.b) * 1.6
                },
                horizon: mix(DEEP, style::ink(), 0.4),
                metal: 0.05,
                rough: 0.31,
                tile: vec2(2.0, 1.0),
                pulse: (self.glow * 0.8 + feat.bass * 0.3).min(1.2),
            },
        );
        draw_mesh(&Mesh {
            vertices: verts,
            indices: idx,
            texture: None,
        });
        material3d::unbind();

        // Inner organ — an amber heart hanging low in the bell so it peeks out
        // under the skirt. Concentric translucent shells make it a glow.
        let organ = center + vec3(0.0, -0.30, 0.0);
        draw_sphere(
            organ,
            0.52 + self.glow * 0.12,
            None,
            with_alpha(amber(), 0.12 + self.glow * 0.14),
        );
        draw_sphere(
            organ,
            0.34 + self.glow * 0.08,
            None,
            with_alpha(amber(), 0.26 + self.glow * 0.28),
        );
        draw_sphere(
            organ,
            0.19,
            None,
            with_alpha(mix(amber(), spec(), 0.5), 0.6 + self.glow * 0.35),
        );

        // Tentacles: phase-delayed sway chains hanging from the skirt. Each root
        // is computed with the EXACT bell-rim formula (same pinch, stretch and
        // scallop at k = 1), so the tentacles ride the swim stroke instead of
        // detaching from a rim that has contracted away from them.
        let n_tent = (self.tentacles as usize).clamp(5, 14);
        let links = 30;
        let stretch = 1.0 + squeeze * 0.16;
        let pinch_rim =
            1.0 + 0.14 * (self.stroke - 2.4).sin() * (0.35 + feat.bass) - squeeze * 0.10;
        let mut ribbon = Mesh {
            vertices: Vec::with_capacity(n_tent * links * 4),
            indices: Vec::with_capacity(n_tent * links * 6),
            texture: None,
        };
        for j in 0..n_tent {
            let phi = j as f32 / n_tent as f32 * std::f32::consts::TAU + 0.2;
            let r_rim = bell_r * pinch_rim * (1.0 + 0.022 * (phi * 5.0 + self.stroke * 0.7).sin());
            let mut p = center
                + vec3(
                    lat_max.sin() * phi.cos() * r_rim,
                    lat_max.cos() * r_rim * stretch,
                    lat_max.sin() * phi.sin() * r_rim,
                );
            // Sway in the tentacle's own frame: radial drape (in/out breathing)
            // plus a gentler tangential swirl — consistent all around the bell.
            let (rx, rz) = (phi.cos(), phi.sin());
            let (tx, tz) = (-phi.sin(), phi.cos());
            let jf = hash01(j as i32 * 29);
            for k in 0..links {
                let kf = k as f32 / links as f32;
                let amp = (0.04 + kf * 0.17) * (0.35 + feat.mid * 0.8) * self.sway;
                let drape = (t * 1.35 + kf * 7.8 + jf * std::f32::consts::TAU).sin();
                let swirl = (t * 0.9 + kf * 5.2 + jf * 9.0).cos();
                let shiver = (t * 9.0 + k as f32 * 1.7 + j as f32).sin() * feat.treble * 0.05;
                let dr = drape * amp * 0.5 + shiver;
                let dtn = swirl * amp * 0.225;
                let q = p + vec3(
                    rx * dr + tx * dtn,
                    -0.115 - squeeze * 0.015,
                    rz * dr + tz * dtn,
                );
                let a = (1.0 - kf) * 0.8 + 0.15;
                let c = mix(
                    mix(teal(), spec(), 0.35),
                    grade(0.6),
                    self.glow * (1.0 - kf),
                );
                let side = vec3(0.024 * (1. - kf) + 0.004, 0., 0.);
                let base = ribbon.vertices.len() as u16;
                for pt in [p - side, p + side, q + side, q - side] {
                    ribbon
                        .vertices
                        .push(Vertex::new(pt.x, pt.y, pt.z, 0., 0., with_alpha(c, a)));
                }
                ribbon.indices.extend([0, 1, 2, 0, 2, 3].map(|i| i + base));
                p = q;
            }
        }
        draw_mesh(&ribbon);
        // Four shorter, brighter oral arms rooted on the organ itself.
        for j in 0..4 {
            let phi = j as f32 / 4.0 * std::f32::consts::TAU + 0.6;
            let mut p = organ + vec3(phi.cos() * 0.20, -0.06, phi.sin() * 0.20);
            for k in 0..9 {
                let kf = k as f32 / 9.0;
                let sway = (t * 1.7 + k as f32 * 0.7 + j as f32 * 2.1).sin()
                    * (0.04 + kf * 0.12)
                    * self.sway;
                let q = p + vec3(sway * phi.cos(), -0.24, sway * phi.sin());
                draw_line_3d(
                    p,
                    q,
                    with_alpha(
                        mix(amber(), spec(), 0.3),
                        (1.0 - kf) * (0.35 + self.glow * 0.4),
                    ),
                );
                p = q;
            }
        }

        view::apply_screen_camera();
        style::finish();
        set_default_camera();
    }
}
