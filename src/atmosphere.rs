//! Full-frame procedural backgrounds. Share noise, lighting and star fields
//! across scenes, with per-mode geometry and uniform audio response.
use crate::{modes::FrameCtx, postfx::QUAD, style, view};
use macroquad::prelude::*;
use std::cell::RefCell;

#[repr(u8)]
pub enum Scene {
    Galaxy,
    Nebula,
    Clouds,
    Sea,
    Mountains,
    Corona,
    Space,
    Studio,
    Lava,
}

thread_local! {
    static MATERIAL:RefCell<Option<Material>>=const { RefCell::new(None) };
}

pub fn draw(scene: Scene, ctx: &FrameCtx, params: Vec4) {
    MATERIAL.with(|slot| {
        let mut mat = slot.borrow_mut();
        let mat = mat.get_or_insert_with(|| {
            load_material(
                ShaderSource::Glsl {
                    vertex: QUAD,
                    fragment: include_str!("atmosphere.glsl"),
                },
                MaterialParams {
                    uniforms: ["Frame", "Audio", "Params", "Ink", "Cool", "Hot", "Pearl"]
                        .map(|name| UniformDesc::new(name, UniformType::Float4))
                        .to_vec(),
                    ..Default::default()
                },
            )
            .expect("atmosphere shader")
        });
        let f = ctx.feat;
        let (w, h) = (view::screen_w(), view::screen_h());
        let p = style::active();
        gl_use_material(mat);
        mat.set_uniform("Frame", vec4(ctx.time, scene as u8 as f32, w / h, h));
        mat.set_uniform("Audio", vec4(f.bass, f.mid, f.treble, f.rms));
        mat.set_uniform("Params", params);
        for (key, c) in [
            ("Ink", p.ink),
            ("Cool", p.teal),
            ("Hot", p.amber),
            ("Pearl", p.spec),
        ] {
            mat.set_uniform(key, vec4(c.r, c.g, c.b, 1.));
        }
        draw_rectangle(0., 0., w, h, WHITE);
        gl_use_default_material();
    });
}
