//! Clouds — a slow nocturnal cloudscape. Three parallax layers of tileable
//! value-noise billow drift across the frame; the mids push the wind, bass
//! lights the near layer from within like a storm cell, and the strongest beats
//! strike a jagged lightning bolt through the deck. A small cream moon anchors
//! the calm. The quietest mode in the catalog — weather, not fireworks.

use macroquad::miniquad::TextureWrap;
use macroquad::prelude::*;

use crate::material3d::vnoise;
use crate::modes::{FrameCtx, Mode, Param};
use crate::style::{self, grade, hash01, mix, spec, teal_deep, with_alpha};
use crate::track::Track;
use crate::view;

pub struct Clouds {
    tex: Option<Texture2D>,
    phase: f32,
    flash: f32,
    bolt_seed: i32,
    bolt_x: f32,
    drift: f32,
    cover: f32,
    lightning: f32,
}

impl Clouds {
    pub fn new() -> Self {
        Clouds {
            tex: None,
            phase: 0.0,
            flash: 0.0,
            bolt_seed: 1,
            bolt_x: 0.5,
            drift: 1.0,
            cover: 1.0,
            lightning: 1.0,
        }
    }

    /// Bake one tileable billow texture: white RGB, cloud shape in ALPHA (so a
    /// single texture serves every layer via tinting).
    fn bake() -> Texture2D {
        let n = 256usize;
        let mut buf = vec![0u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
                let fbm = 0.5 * vnoise(fx, fy, 4.0, 101)
                    + 0.28 * vnoise(fx, fy, 8.0, 103)
                    + 0.15 * vnoise(fx, fy, 16.0, 107)
                    + 0.07 * vnoise(fx, fy, 32.0, 109);
                // Billow shaping: hollow out the thin haze, keep puffy cores.
                let a = style::smoothstep(0.42, 0.78, fbm).powf(1.3);
                // Slightly brighter texel at denser cloud -> soft self-shading.
                let lum = 200 + (a * 55.0) as u8;
                let o = (y * n + x) * 4;
                buf[o] = lum;
                buf[o + 1] = lum;
                buf[o + 2] = lum;
                buf[o + 3] = (a * 255.0) as u8;
            }
        }
        let t = Texture2D::from_rgba8(n as u16, n as u16, &buf);
        t.set_filter(FilterMode::Linear);
        // REPEAT so the layers can scroll forever through the source rect.
        unsafe {
            let gl = get_internal_gl();
            gl.quad_context.texture_set_wrap(t.raw_miniquad_id(), TextureWrap::Repeat, TextureWrap::Repeat);
        }
        t
    }
}

impl Mode for Clouds {
    fn name(&self) -> &'static str {
        "Clouds"
    }
    fn about(&self) -> &'static str {
        "A drifting night cloud deck — mids are the wind, bass glows inside the storm, big beats strike lightning."
    }

    fn params(&self) -> Vec<Param> {
        vec![
            Param::float("Drift", self.drift, 0.0, 3.0),
            Param::float("Cover", self.cover, 0.3, 1.5),
            Param::int("Lightning", self.lightning as i32, 0, 1),
        ]
    }
    fn set_param(&mut self, name: &str, v: f32) {
        match name {
            "Drift" => self.drift = v,
            "Cover" => self.cover = v,
            "Lightning" => self.lightning = v,
            _ => {}
        }
    }

    fn reset(&mut self, _t: &Track) {
        self.phase = 0.0;
        self.flash = 0.0;
    }

    fn update(&mut self, ctx: &FrameCtx) {
        if self.tex.is_none() {
            self.tex = Some(Self::bake());
        }
        self.phase += ctx.dt * (0.004 + ctx.feat.mid * 0.020) * self.drift;
        self.flash = (self.flash - ctx.dt * 5.0).max(0.0);
        if self.lightning > 0.5
            && let Some(s) = ctx.feat.beat
            && s > 2.1
            && self.flash < 0.3
        {
            self.flash = (s * 0.30).min(0.9);
            self.bolt_seed = self.bolt_seed.wrapping_add(1);
            self.bolt_x = 0.2 + hash01(self.bolt_seed * 17) * 0.6;
        }
    }

    fn draw(&self, ctx: &FrameCtx) {
        let Some(tex) = &self.tex else { return };
        let feat = ctx.feat;
        let (sw, sh) = (view::screen_w(), view::screen_h());
        let ts = 256.0;

        // The moon — a quiet cream anchor in the backdrop's key-light pool. The
        // halo is many low-alpha rings so it fades without visible banding.
        let (mx, my) = (sw * 0.30, sh * 0.26);
        for k in 0..7 {
            let f = 1.0 - k as f32 / 7.0;
            draw_circle(mx, my, sh * (0.042 + f * 0.075), with_alpha(spec(), 0.016 + 0.02 * (1.0 - f)));
        }
        draw_circle(mx, my, sh * 0.040, with_alpha(mix(spec(), teal_deep(), 0.12), 0.92));

        // Lightning pool: brightens the deck from WITHIN (drawn under the layers).
        if self.flash > 0.01 {
            let (bx, by) = (self.bolt_x * sw, sh * 0.34);
            draw_circle(bx, by, sh * 0.30, with_alpha(spec(), 0.10 * self.flash));
            draw_circle(bx, by, sh * 0.16, with_alpha(spec(), 0.22 * self.flash));
        }

        // Three parallax layers, far to near. Each picks a differently-scaled,
        // differently-scrolled window of the one tileable billow texture.
        // Far = thin cool haze on the mids, near = heavy deck lit by the bass.
        let layers: [(f32, f32, f32, Color, f32); 3] = [
            // (zoom, speed, y offset, tint, alpha) — moonlit tops brighten with
            // the music; the far haze stays deep so the deck keeps its depth.
            (0.9, 0.35, 0.05, mix(teal_deep(), style::teal(), 0.5), 0.44 + feat.mid * 0.18),
            (1.4, 0.65, 0.35, mix(style::teal(), spec(), 0.26 + feat.mid * 0.18), 0.44 + feat.mid * 0.24),
            (2.2, 1.0, 0.62, grade((0.42 + feat.bass * 0.40 + self.flash * 0.35).min(0.92)), 0.52 + feat.bass * 0.30),
        ];
        for (li, (zoom, speed, yoff, tint, alpha)) in layers.iter().enumerate() {
            let src_w = ts / zoom;
            let src_h = ts / zoom * (sh / sw) * 1.9; // clouds stretched wide
            let sx = self.phase * ts * speed * 60.0 + li as f32 * 97.0;
            let sy = yoff * ts + (ctx.time * (0.8 + li as f32 * 0.6)).sin() * 3.0;
            draw_texture_ex(
                tex,
                0.0,
                0.0,
                with_alpha(*tint, (alpha * self.cover).min(1.0)),
                DrawTextureParams {
                    dest_size: Some(vec2(sw, sh)),
                    source: Some(Rect::new(sx, sy, src_w, src_h)),
                    ..Default::default()
                },
            );
        }

        // The bolt itself, over the deck while the flash is fresh.
        if self.flash > 0.25 {
            let a = ((self.flash - 0.25) / 0.65).min(1.0);
            let (mut x, mut y) = (self.bolt_x * sw, sh * 0.30);
            for k in 0..7 {
                let nx = x + (hash01(self.bolt_seed * 31 + k * 7) - 0.5) * sw * 0.06;
                let ny = y + sh * (0.07 + hash01(self.bolt_seed * 13 + k * 5) * 0.04);
                draw_line(x, y, nx, ny, (sh * 0.004).max(1.5), with_alpha(spec(), a * 0.9));
                // A dim fork now and then.
                if hash01(self.bolt_seed * 7 + k * 11) > 0.6 {
                    let fx = nx + (hash01(self.bolt_seed * 5 + k) - 0.5) * sw * 0.08;
                    draw_line(nx, ny, fx, ny + sh * 0.05, (sh * 0.002).max(1.0), with_alpha(spec(), a * 0.45));
                }
                x = nx;
                y = ny;
            }
        }
    }
}
