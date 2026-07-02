//! Blob — the classic audio blob: one lit organic sphere, breathing with the
//! bass, its skin rippled by drifting value-noise and ridged by the spectrum
//! (bass swells the base, treble crinkles the crown). Beats send a spike-burst
//! shiver across the surface. A real mesh with per-vertex normals through the
//! PBR material, slowly turning under a warm key light.

use macroquad::prelude::*;

use crate::material3d::{self, vnoise};
use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, amber, grade, hash01, mix, spec, teal_deep, with_alpha};
use crate::track::Track;
use crate::view;

const RINGS: usize = 36;
const SECTORS: usize = 56;
const HORIZON: Color = Color::new(0.10, 0.10, 0.13, 1.0);

pub struct Blob {
    spin: f32,
    spike: f32,
    size: f32,
    ripple: f32,
}

impl Blob {
    pub fn new() -> Self {
        Blob { spin: 0.0, spike: 0.0, size: 1.9, ripple: 1.0 }
    }
}

impl Mode for Blob {
    fn name(&self) -> &'static str {
        "Blob"
    }
    fn about(&self) -> &'static str {
        "A living audio blob — bass breathes it, the spectrum ridges its skin, beats shiver spikes across it."
    }
    fn own_background(&self) -> bool {
        true
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Size", self.size, 1.4, 3.0),
            Param::float("Ripple", self.ripple, 0.0, 2.0),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Size" => self.size = v,
            "Ripple" => self.ripple = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.spin = 0.0;
        self.spike = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        self.spin += ctx.dt * (0.12 + ctx.feat.mid * 0.35);
        self.spike = (self.spike - ctx.dt * 3.2).max(0.0);
        if let Some(s) = ctx.feat.beat
            && s > 1.6 {
                self.spike = (self.spike + s * 0.22).min(0.8);
            }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let feat = ctx.feat;
        let t = ctx.time;

        // ---- backdrop: deep gradient + a scatter of drifting motes ----------
        view::apply_screen_camera();
        clear_background(style::ink());
        let (sw, sh) = (view::screen_w(), view::screen_h());
        let strips = 12;
        for i in 0..strips {
            let f = i as f32 / strips as f32;
            draw_rectangle(0.0, sh * f, sw, sh / strips as f32 + 1.0, mix(style::ink(), HORIZON, f * 0.8));
        }
        let mote_px = (sh / 760.0 * 2.0).max(1.5);
        for i in 0..36 {
            let x = hash01(i * 3 + 1) * sw;
            let y = (hash01(i * 3 + 2) + t * 0.008 * (1.0 + hash01(i) * 2.0)).fract() * sh;
            let tw = 0.5 + 0.5 * ((t * (1.0 + hash01(i) * 2.5) + i as f32).sin());
            draw_rectangle(x, y, mote_px, mote_px, with_alpha(spec(), (0.05 + 0.2 * feat.treble) * tw));
        }

        // ---- the blob mesh --------------------------------------------------
        // The skin is pure drifting noise — NO per-latitude spectrum ridge.
        // dB-scale bands differ sharply between neighbours, and laying them
        // along the latitude rings steps the radius ring-to-ring: lathe-ring
        // ledges and notched silhouettes (the Terrain's cliff-wall trap in
        // spherical clothes). Bass breathes the whole body, mids power the slow
        // lobes, treble shivers the fine octave, beats swell it for a moment.
        let breath = 1.0 + feat.bass.powf(1.6) * 0.15 + self.spike * 0.06;
        let r0 = self.size * breath;
        let mut verts: Vec<Vertex> = Vec::with_capacity((RINGS + 1) * (SECTORS + 1));
        for ri in 0..=RINGS {
            let lat = ri as f32 / RINGS as f32; // 0 top .. 1 bottom
            let theta = lat * std::f32::consts::PI;
            // Displacement fades at the poles: every sector shares the pole
            // vertex position, so any per-sector offset there tears a crown.
            let pole = theta.sin();
            for si in 0..=SECTORS {
                let lon = si as f32 / SECTORS as f32; // seam at 0 == 1
                let phi = lon * std::f32::consts::TAU + self.spin;
                let dir = vec3(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
                let u = (phi / std::f32::consts::TAU).rem_euclid(1.0);
                // Two octaves of drifting noise: slow lobes + fine treble shiver.
                let lobe = (vnoise(u, lat + t * 0.035, 3.0, 71) - 0.5) * 2.0 * 0.16 * (0.45 + feat.mid * 0.75);
                let fine = (vnoise(u, lat - t * 0.05, 9.0, 73) - 0.5) * 2.0 * 0.05 * (0.3 + feat.treble * 1.2);
                let amp = (lobe + fine) * self.ripple * pole;
                let r = r0 * (1.0 + amp);
                // Energy color: cool body; crests warm toward amber, never cream.
                let heat = 0.14 + feat.mid * 0.16 + amp.max(0.0) * 1.9 + self.spike * 0.15;
                let col = grade(heat.min(0.72));
                verts.push(Vertex::new(dir.x * r, dir.y * r + 0.35, dir.z * r, lon, lat, col));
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

        let cam_pos = vec3(0.0, 1.2, 8.4);
        set_camera(&Camera3D {
            position: cam_pos,
            target: vec3(0.0, 0.35, 0.0),
            up: vec3(0.0, 1.0, 0.0),
            fovy: (48.0 + feat.rms * 7.0).to_radians(),
            aspect: Some(view::screen_w() / view::screen_h()),
            render_target: view::export_target(),
            ..Default::default()
        });

        material3d::bind(
            material3d::Surface::Rock,
            &material3d::LitParams {
                cam: cam_pos,
                // More frontal key so the body models instead of reading as a
                // dark disc inside its fresnel rim.
                light_dir: vec3(-0.45, -0.5, -0.74),
                light_color: { let a = mix(amber(), spec(), 0.5); vec3(a.r, a.g, a.b) * 1.55 },
                ambient: { let s = teal_deep(); vec3(s.r, s.g, s.b) * 1.65 },
                horizon: HORIZON,
                metal: 0.22,
                rough: 0.85,
                tile: vec2(1.0, 1.0),
                pulse: feat.bass * 0.45 + feat.beat.unwrap_or(0.0) * 0.35,
            },
        );
        draw_mesh(&Mesh { vertices: verts, indices: idx, texture: None });
        material3d::unbind();

        view::apply_screen_camera();
        style::finish();
        set_default_camera();
    }
}
