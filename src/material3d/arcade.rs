//! Geometry, lighting and sky shared by the chase-camera games.
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};

use super::{LitParams, Surface, bind, unbind, v3};
use crate::{
    modes::FrameCtx,
    style::{amber, amber_glow, mix, slate, spec, teal, teal_deep},
    view,
};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq)]
pub enum World {
    Metro,
    Orbit,
}

// A visible stretch of track can exceed a single macroquad draw. Split only
// between primitives to respect the configured index and vertex limits.
#[derive(Default)]
pub struct Batch {
    chunks: Vec<Mesh>,
}

impl Batch {
    fn reserve(&mut self, n: usize, i: usize) -> &mut Mesh {
        if self
            .chunks
            .last()
            .is_none_or(|c| c.vertices.len() + n > 32_000 || c.indices.len() + i > 64_000)
        {
            self.chunks.push(Mesh {
                vertices: Vec::new(),
                indices: Vec::new(),
                texture: None,
            });
        }
        self.chunks.last_mut().unwrap()
    }

    /// Material tag is positive for luminous paint and negative for deck mirrors.
    pub fn face(&mut self, p: [Vec3; 4], n: Vec3, c: Color, uv: Rect, tag: f32) {
        let mesh = self.reserve(4, 6);
        let b = mesh.vertices.len() as u16;
        for (i, pos) in p.into_iter().enumerate() {
            let u = uv.x + if i == 1 || i == 2 { uv.w } else { 0.0 };
            let v = uv.y + if i >= 2 { uv.h } else { 0.0 };
            let mut v = Vertex::new2(pos, vec2(u, v), c);
            v.normal = n.extend(tag);
            mesh.vertices.push(v);
        }
        mesh.indices
            .extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }

    fn prism(&mut self, p: Vec3, axes: [Vec3; 3], c: Color, glow: f32) {
        for i in 0..3 {
            let u = axes[(i + 1) % 3] * 0.5;
            let v = axes[(i + 2) % 3] * 0.5;
            let w = axes[i] * 0.5;
            for side in [-1.0, 1.0] {
                let q = p + w * side;
                self.face(
                    [q - u - v, q + u - v, q + u + v, q - u + v],
                    w.normalize() * side,
                    c,
                    Rect::new(0.0, 0.0, u.length() * 0.4, v.length() * 0.4),
                    glow,
                );
            }
        }
    }

    pub fn block(&mut self, p: Vec3, size: Vec3, c: Color) {
        self.prism(
            p,
            [Vec3::X * size.x, Vec3::Y * size.y, Vec3::Z * size.z],
            c,
            0.0,
        );
    }

    /// A bright rectangular strip oriented along a line segment.
    pub fn beam(&mut self, a: Vec3, b: Vec3, width: f32, c: Color, glow: f32) {
        let z = b - a;
        if z.length_squared() < 1e-8 {
            return;
        }
        let n = z.normalize();
        let ref_axis = if n.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
        let x = n.cross(ref_axis).normalize();
        self.prism((a + b) * 0.5, [x * width, n.cross(x) * width, z], c, glow);
    }

    /// Surface of revolution with an elliptical section, in a local frame.
    /// Each section is (axial position, radius x, radius y). A zero end
    /// radius closes a cap; duplicate positions give a crisp shoulder.
    pub fn loft(
        &mut self,
        center: Vec3,
        basis: [Vec3; 3],
        profile: &[(f32, f32, f32)],
        steps: usize,
        c: Color,
    ) {
        let [x, y, z] = basis;
        let mesh = self.reserve(steps * profile.len(), steps * (profile.len() - 1) * 6);
        let start = mesh.vertices.len() as u16;
        for (j, &(d, rx, ry)) in profile.iter().enumerate() {
            let prev = profile[j.saturating_sub(1)];
            let next = profile[(j + 1).min(profile.len() - 1)];
            for i in 0..steps {
                let (s, co) = (TAU * i as f32 / steps as f32).sin_cos();
                let p = center + z * d + x * (rx * co) + y * (ry * s);
                let n = if rx == 0.0 && ry == 0.0 {
                    if j == 0 { -z } else { z }
                } else {
                    let radial = x * (co * ry) + y * (s * rx);
                    let slope = ry * co * co * (next.1 - prev.1) + rx * s * s * (next.2 - prev.2);
                    (radial * (next.0 - prev.0) - z * slope).normalize_or_zero()
                };
                let mut v = Vertex::new2(p, vec2(i as f32 / steps as f32 * 0.18, d * 0.2), c);
                v.normal = n.extend(0.0);
                mesh.vertices.push(v);
                if j > 0 {
                    let m = steps as u16;
                    let a = start + (j as u16 - 1) * m;
                    let l = a + i as u16;
                    let r = a + ((i + 1) % steps) as u16;
                    mesh.indices
                        .extend_from_slice(&[l, r, l + m, l + m, r, r + m]);
                }
            }
        }
    }

    pub fn oval(&mut self, p: Vec3, radii: Vec3, c: Color) {
        let mut sections = [(0.0, 0.0, 0.0); 9];
        for (i, sec) in sections.iter_mut().enumerate() {
            let (s, co) = (PI * i as f32 / 8.0).sin_cos();
            let r = if i == 8 { 0.0 } else { s };
            *sec = (-co * radii.y, r * radii.x, r * radii.z);
        }
        self.loft(p, [Vec3::X, Vec3::Z, Vec3::Y], &sections, 14, c);
    }

    pub fn limb(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, c: Color) {
        let z = (b - a).normalize();
        let x = z
            .cross(if z.z.abs() < 0.98 { Vec3::Z } else { Vec3::X })
            .normalize();
        let len = b.distance(a);
        self.loft(
            a,
            [x, z.cross(x), z],
            &[
                (-r0 * 0.65, 0.0, 0.0),
                (0.0, r0, r0),
                (len, r1, r1),
                (len + r1 * 0.65, 0.0, 0.0),
            ],
            10,
            c,
        );
    }

    fn draw(self, surface: Surface, params: &LitParams) {
        if !self.chunks.is_empty() {
            bind(surface, params);
            for c in &self.chunks {
                draw_mesh(c);
            }
        }
    }
}

#[derive(Default)]
pub struct Scene {
    pub panels: Batch,
    pub alloy: Batch,
    pub enamel: Batch,
    pub stone: Batch,
}

fn horizon(world: World) -> Color {
    if world == World::Metro {
        mix(mix(teal_deep(), amber(), 0.45), spec(), 0.18)
    } else {
        mix(slate(), teal_deep(), 0.63)
    }
}

impl Scene {
    pub fn deck(&mut self, world: World, half: f32, dist: f32, far: f32, actor_x: f32) {
        let z = 6.0;
        let mut color = mix(slate(), teal_deep(), 0.43);
        color.a = 0.5 + actor_x / 8.;
        self.alloy.face(
            [
                vec3(-half, 0., z),
                vec3(half, 0., z),
                vec3(half, 0., -far),
                vec3(-half, 0., -far),
            ],
            Vec3::Y,
            color,
            Rect::new(0.0, (dist - z) / 10., 1.0, (far + z) / 10.),
            if world == World::Metro { -1.0 } else { -2.0 },
        );
    }

    pub fn draw(self, world: World, cam: Vec3, pulse: f32) {
        let mut p = LitParams {
            cam,
            light_dir: if world == World::Metro {
                vec3(-0.27, -0.53, 0.6)
            } else {
                vec3(0.48, -0.66, 0.3)
            },
            light_color: v3(mix(amber_glow(), spec(), 0.5)) * 1.07,
            ambient: v3(mix(teal_deep(), teal(), 0.55)) * 0.63,
            horizon: horizon(world),
            metal: 1.0,
            rough: 1.35,
            tile: Vec2::ONE,
            pulse,
        };
        self.alloy.draw(Surface::Chrome, &p);
        p.metal = 0.55;
        p.rough = 0.96;
        self.panels.draw(Surface::Panel, &p);
        p.metal = 0.13;
        p.rough = 1.25;
        self.enamel.draw(Surface::Ribbon, &p);
        p.metal = 0.0;
        p.rough = 1.0;
        self.stone.draw(Surface::Rock, &p);
        unbind();
    }
}

pub const SCREEN_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec4 color0;
attribute vec2 texcoord;
attribute vec4 normal;
varying highp vec2 uv;
varying highp vec4 data;
varying lowp vec4 tint;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    uv = texcoord;
    data = normal;
    tint = color0 / 255.0;
    gl_Position = Projection * Model * vec4(position,1.0);
}
"#;

thread_local! {
    static SKY:RefCell<Option<Material>>=const {RefCell::new(None)};
}

/// A subtle parallax drift follows the camera. The sky occupies the whole
/// render target to avoid a seam when the chase camera pitches or banks.
pub fn sky(world: World, x: f32, ctx: &FrameCtx) {
    view::apply_screen_camera();
    clear_background(slate());
    let (w, h) = (view::screen_w(), view::screen_h());
    SKY.with(|s| {
        let mut slot = s.borrow_mut();
        let mat = slot.get_or_insert_with(|| {
            load_material(
                ShaderSource::Glsl {
                    vertex: SCREEN_VERTEX,
                    fragment: include_str!("sky.glsl"),
                },
                MaterialParams {
                    uniforms: vec![
                        UniformDesc::new("Cool", UniformType::Float3),
                        UniformDesc::new("Warm", UniformType::Float3),
                        UniformDesc::new("Horizon", UniformType::Float3),
                        UniformDesc::new("SkyParams", UniformType::Float4),
                        UniformDesc::new("Energy", UniformType::Float2),
                    ],
                    ..Default::default()
                },
            )
            .expect("game sky shader")
        });
        gl_use_material(mat);
        mat.set_uniform("Cool", v3(teal()));
        mat.set_uniform("Warm", v3(amber()));
        mat.set_uniform("Horizon", v3(horizon(world)));
        mat.set_uniform(
            "SkyParams",
            vec4(
                w / h,
                x * 0.008,
                ctx.time,
                if world == World::Metro { 1.0 } else { 0.0 },
            ),
        );
        mat.set_uniform("Energy", vec2(ctx.feat.bass, ctx.feat.treble));
        draw_rectangle(0., 0., w, h, WHITE);
        unbind();
    });
}
