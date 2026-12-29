//! One depth-tested scene target for live, still and movie output. Bloom is
//! extracted after feedback so its halo never feeds back into the next frame.
use crate::{
    modes::{FrameCtx, Mode},
    style, view,
};
use macroquad::prelude::*;

pub const QUAD: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
uniform mat4 Projection, Model;
varying highp vec2 uv;
void main(){
    gl_Position = Projection * Model * vec4(position,1.);
    uv = texcoord;
}
"#;

const REDUCE: &str = r#"#version 100
precision highp float;
varying vec2 uv;
uniform sampler2D Texture;
uniform vec3 Step;
vec3 tap(vec2 d){
    vec3 v = texture2D(Texture,uv+d*Step.xy).rgb;
    return v * mix(1.,smoothstep(.28,.88,max(max(v.r,v.g),v.b)),Step.z);
}
void main(){
    vec3 c = tap(vec2(0.))*4.;
    c += tap(vec2(1.,1.))+tap(vec2(1.,-1.))+tap(vec2(-1.,1.))+tap(vec2(-1.,-1.));
    c += tap(vec2(0.,1.5))+tap(vec2(0.,-1.5))+tap(vec2(1.5,0.))+tap(vec2(-1.5,0.));
    gl_FragColor = vec4(c/12.,1.);
}
"#;

const COMPOSITE: &str = r#"#version 100
precision highp float;
varying vec2 uv;
uniform sampler2D Texture, NearGlow, FarGlow;
uniform vec2 Pixel;
vec3 tent(sampler2D tex,vec2 d){
    vec2 e = d*vec2(1.,-1.);
    return .25*(texture2D(tex,uv+d).rgb + texture2D(tex,uv-d).rgb
                + texture2D(tex,uv+e).rgb + texture2D(tex,uv-e).rgb);
}
void main(){
    vec3 base = texture2D(Texture,uv).rgb;
    vec3 bloom = tent(NearGlow,Pixel*2.7)*.26 + tent(FarGlow,Pixel*8.5)*.43;
    vec3 c = base + (1.-base) * bloom;
    vec2 p = uv-.5;
    c *= 1. - .24*smoothstep(.14,.51,dot(p,p));
    // Sub-LSB dither for the dark gradients on 8-bit output.
    c += (fract(52.982*fract(dot(gl_FragCoord.xy,vec2(.06711,.005838))))-.5)/255.;
    gl_FragColor=vec4(c,1.);
}
"#;

pub struct PostFx {
    scene: RenderTarget,
    near: RenderTarget,
    far: RenderTarget,
    reduce: Material,
    composite: Material,
    fresh: bool,
}

fn blit(src: &RenderTarget, rect: Rect) {
    draw_texture_ex(
        &src.texture,
        rect.x,
        rect.y,
        WHITE,
        DrawTextureParams {
            dest_size: Some(rect.size()),
            flip_y: true,
            ..Default::default()
        },
    );
}

impl PostFx {
    pub fn new(w: u32, h: u32) -> Self {
        let target = |div: u32, depth| {
            let rt = render_target_ex(
                (w / div).max(1),
                (h / div).max(1),
                RenderTargetParams {
                    depth,
                    sample_count: 1,
                },
            );
            rt.texture.set_filter(FilterMode::Linear);
            rt
        };
        let shader = |fragment, name, ty, textures| {
            load_material(
                ShaderSource::Glsl {
                    vertex: QUAD,
                    fragment,
                },
                MaterialParams {
                    uniforms: vec![UniformDesc::new(name, ty)],
                    textures,
                    ..Default::default()
                },
            )
            .expect("post-process shader")
        };
        Self {
            scene: target(1, true),
            near: target(4, false),
            far: target(12, false),
            reduce: shader(REDUCE, "Step", UniformType::Float3, vec![]),
            composite: shader(
                COMPOSITE,
                "Pixel",
                UniformType::Float2,
                vec!["NearGlow".into(), "FarGlow".into()],
            ),
            fresh: true,
        }
    }
    pub fn size(&self) -> (u32, u32) {
        (
            self.scene.texture.width() as u32,
            self.scene.texture.height() as u32,
        )
    }
    pub fn reset(&mut self) {
        self.fresh = true;
    }

    pub fn render(
        &mut self,
        mode: &dyn Mode,
        ctx: &FrameCtx,
        dest: Option<&RenderTarget>,
        rect: Rect,
    ) {
        let (w, h) = self.size();
        let size = (w as f32, h as f32);
        if self.fresh || ctx.dt > 0.0 {
            view::set_render_size(Some(size));
            view::set_export_target(Some(self.scene.clone()));
            view::apply_screen_camera();
            if !mode.own_background() {
                let fade = mode.trail().clamp(0., 0.5);
                if self.fresh || fade == 0.0 {
                    style::backdrop();
                } else {
                    style::backdrop_blend(1.0 - (1.0 - fade).powf(ctx.dt * 60.0));
                }
            }
            mode.draw(ctx);
            self.fresh = false;
            for (src, dst, threshold) in
                [(&self.scene, &self.near, 1.), (&self.near, &self.far, 0.)]
            {
                let (dx, dy) = (dst.texture.width(), dst.texture.height());
                view::set_render_size(Some((dx, dy)));
                view::set_export_target(Some(dst.clone()));
                view::apply_screen_camera();
                gl_use_material(&self.reduce);
                self.reduce
                    .set_uniform("Step", vec3(0.31 / dx, 0.31 / dy, threshold));
                blit(src, Rect::new(0., 0., dx, dy));
                gl_use_default_material();
            }
        }
        view::set_render_size(dest.map(|_| size));
        view::set_export_target(dest.cloned());
        view::apply_screen_camera();
        clear_background(Color::from_hex(0x080910));
        gl_use_material(&self.composite);
        self.composite
            .set_uniform("Pixel", vec2(1. / size.0, 1. / size.1));
        self.composite
            .set_texture("NearGlow", self.near.texture.clone());
        self.composite
            .set_texture("FarGlow", self.far.texture.clone());
        blit(&self.scene, rect);
        gl_use_default_material();
        set_default_camera();
        view::set_export_target(None);
        view::set_render_size(None);
    }
}
