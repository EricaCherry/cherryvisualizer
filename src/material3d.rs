//! World-space, metallic / roughness shading. Meshes and analytic impostors
//! share a GGX BRDF. The fourth normal component is zero for a standard draw,
//! positive for luminous strips, negative for the two game decks and illuminated facades.

pub mod arcade;

use std::cell::RefCell;

use macroquad::miniquad::{MipmapFilterMode, TextureWrap};
use macroquad::prelude::*;

use crate::style::hash01;

const VERT: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;
varying highp vec3 wpos;
varying highp vec4 wnrm;
varying highp vec2 uv;
varying lowp vec4 tint;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    vec4 wp = Model * vec4(position, 1.0);
    wpos = wp.xyz;
    wnrm = normal;
    uv = texcoord;
    tint = color0 / 255.0;
    gl_Position = Projection * wp;
}
"#;

const BRDF: &str = include_str!("material3d/brdf.glsl");
const FRAG: &str = r#"#version 100
precision highp float;
varying highp vec3 wpos;
varying highp vec4 wnrm;
varying highp vec2 uv;
varying lowp vec4 tint;
uniform sampler2D NormalTex;
uniform sampler2D MatTex;
uniform vec3 CamPos;
uniform vec3 LightDir;
uniform vec3 LightColor;
uniform vec3 Ambient;
uniform vec3 Horizon;
uniform vec2 MetalRough;   // x = metallic scale, y = roughness scale
uniform vec2 Tile;
uniform float Pulse;        // bass/beat 0..1 -> rim + emissive throb
// BRDF

// Mirror the runway luminaires analytically in the wet deck. Intersect the
// reflected view ray with the side light banks; spread the highlight over
// the rough surface. Uses the same longitudinal coordinates as the geometry.
vec3 deck(vec3 r, float dist, float rough) {
    bool metro = wnrm.w > -1.5;
    float side = r.x >= 0.0 ? 1.0 : -1.0;
    float t = ((metro ? 4.1 : 4.6) - wpos.x * side) / max(abs(r.x), 0.0001);
    float size = 0.13 + min(t, 20.0) * rough * 0.13;
    float y = wpos.y + r.y * t;
    float z = uv.y * 10.0 - r.z * t;
    float period = metro ? 12.0 : 10.0;
    float space = abs(mod(z + period * 0.5, period) - period * 0.5);
    float strip = exp2(-abs(y - (metro ? 0.72 : 1.0)) / size);
    float spots = exp2(-abs(y - (metro ? 3.3 : 3.4)) / size);
    vec3 lit = mix(Ambient, LightColor, step(0.0, side));
    return (0.08 + Pulse * 0.12) * exp2(-0.035 * dist) *
        (lit * strip + (lit + 0.4) * spots * exp2(-space / size));
}

// Facade UVs count window cells. Keep distant floors from crawling by
// widening the mullions' filter footprint with camera distance.
float cellHash(vec2 p) {
    vec3 v = fract(p.xyx * vec3(0.1031,0.1030,0.0973));
    v += dot(v,v.yzx+33.33);
    return fract((v.x+v.y)*v.z);
}
vec3 facade(float dist) {
    vec2 st = fract(uv);
    float seed = cellHash(floor(uv));
    float level = -wnrm.w - 4.0;
    vec2 edge = min(st,1.0-st);
    float aa = 0.012 + 0.002 * dist;
    float glass = smoothstep(0.06-aa,0.06+aa,edge.x) *
                  smoothstep(0.15-aa,0.15+aa,edge.y);
    float shade = 0.10 + 0.6*step(0.44,seed);
    vec3 base = tint.rgb*(0.22+0.18*max(wnrm.x,0.0));
    vec3 reflected = mix(Ambient,Horizon,0.54)*smoothstep(0.0,14.0,wpos.y)*0.24;
    vec3 lamps = mix(Ambient,LightColor,step(0.80,seed));
    float lit = smoothstep(0.42,0.55,seed)*shade*(0.30+0.7*level);
    return base + glass*(reflected + lamps*lit*mix(0.43,0.9,st.y));
}

void main() {
    float dist = length(CamPos - wpos);
    float fog = 1.0 - exp2(-dist * dist * 0.00066);
    if (wnrm.w < -3.5) {
        gl_FragColor = vec4(mix(facade(dist),Horizon,fog),1.0);
        return;
    }
    if (wnrm.w > 0.0) {
        vec3 light = film(linearize(tint.rgb) * wnrm.w * (1.0 + Pulse * 0.5));
        gl_FragColor = vec4(mix(light, Horizon, fog), tint.a);
        return;
    }
    vec2 tuv = uv * Tile;
    vec3 n = normalize(wnrm.xyz);
    vec3 up = abs(n.y) < 0.99 ? vec3(0.0, 1.0, 0.0) : vec3(0.0, 0.0, -1.0);
    vec3 T = normalize(cross(up, n));
    vec3 B = cross(n, T);
    vec3 nt = texture2D(NormalTex, tuv).xyz * 2.0 - 1.0;
    vec3 map = texture2D(MatTex, tuv).rgb;
    // Mipmap filtering shortens normals. Fold that variance into roughness
    // to keep distant seams from sparkling during a fast camera move.
    float variance = max(1.0 - dot(nt, nt), 0.0);
    n = normalize(T * nt.x + B * nt.y + n * nt.z);
    float rough = clamp(map.g * MetalRough.y + variance * 0.48, 0.16, 1.0);
    float metal = clamp(map.b * MetalRough.x, 0.0, 1.0);
    vec3 v = normalize(CamPos - wpos);
    vec3 base = linearize(tint.rgb) * (0.55 + map.r * 0.55);
    vec3 sky = Ambient + 0.12;
    vec3 col = indirect(n, v, base, metal, rough, sky, LightColor);
    col += LightColor * 2.5 * direct(n, v, normalize(-LightDir), base, metal, rough);
    col += sky * 1.8 * direct(n, v, normalize(vec3(-0.65, 0.4, 0.6)), base, metal, rough);
    col += base * Pulse * 0.12;
    if (wnrm.w < 0.0) {
        col = col * 0.42 + deck(reflect(-v, n), dist, rough);
        // On the two deck meshes only, alpha encodes the hero's lateral
        // position. Project contact darkening and engine spill onto the deck.
        bool metro = wnrm.w > -1.5;
        float x = wpos.x - (tint.a - 0.5) * 8.0;
        vec2 p = vec2(x, wpos.z);
        p *= metro ? vec2(2.4, 1.75) : vec2(0.73, 1.06);
        col *= 1.0 - 0.89 * exp2(-dot(p,p)*2.1);
        if (!metro) {
            vec2 spot = vec2(abs(x)-0.54,wpos.z-1.22)*vec2(2.8,0.94);
            col += Ambient*(0.09+0.13*Pulse)*exp2(-dot(spot,spot));
        }
    }
    gl_FragColor = vec4(mix(film(col), Horizon, fog), wnrm.w < 0.0 ? 1.0 : tint.a);
}
"#;

/// Which baked map set to bind.
#[derive(Clone, Copy)]
pub enum Surface {
    /// Greeble sci-fi panels — the Rail Shooter corridor.
    Panel,
    /// Sleek brushed grooves — the Beat Surfer ribbon.
    Ribbon,
    /// Matte multi-octave rock — the Terrain landscape (isotropic, no metal:
    /// the ribbon's lengthwise grooves read as scratches at mountain scale).
    Rock,
    /// Near-mirror chrome: long-wave waviness in the normals (wavy reflections
    /// are what sell chrome) + faint panel joins. Beat Surfer's trains + floor.
    Chrome,
}

/// World-space light + look parameters for one bound draw.
pub struct LitParams {
    pub cam: Vec3,
    pub light_dir: Vec3,
    pub light_color: Vec3,
    pub ambient: Vec3,
    pub horizon: Color,
    pub metal: f32,
    pub rough: f32,
    pub tile: Vec2,
    pub pulse: f32,
}

struct Lit {
    mats: [Material; 4],
    panel: (Texture2D, Texture2D),
    ribbon: (Texture2D, Texture2D),
    rock: (Texture2D, Texture2D),
    chrome: (Texture2D, Texture2D),
}

thread_local! {
    static LIT: RefCell<Option<Lit>> = const { RefCell::new(None) };
}

fn v3(c: Color) -> Vec3 {
    vec3(c.r, c.g, c.b)
}

/// Bilinear value-noise sample at a frequency. The lattice is hashed MODULO the
/// frequency so the map is seamless under REPEAT wrap — without this every
/// texture repeat shows up as a bright seam line across smooth surfaces.
/// (Also used by the Clouds / Blob modes for their organic shapes.)
pub fn vnoise(fx: f32, fy: f32, freq: f32, seed: i32) -> f32 {
    let m = (freq as i32).max(1);
    let val = |ix: i32, iy: i32| {
        hash01(
            ix.rem_euclid(m).wrapping_mul(73856093)
                ^ iy.rem_euclid(m).wrapping_mul(19349663)
                ^ seed,
        )
    };
    let (gx, gy) = (fx * freq, fy * freq);
    let (x0, y0) = (gx.floor() as i32, gy.floor() as i32);
    let (tx, ty) = (gx - x0 as f32, gy - y0 as f32);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let a = val(x0, y0);
    let b = val(x0 + 1, y0);
    let c = val(x0, y0 + 1);
    let d = val(x0 + 1, y0 + 1);
    (a + (b - a) * sx) * (1.0 - sy) + (c + (d - c) * sx) * sy
}

/// Bake a (normal, material) texture pair for one surface kind. The material map
/// packs r=grey-albedo, g=roughness, b=metalness. REPEAT wrap is enabled so the
/// maps tile along the ribbon/corridor.
fn bake(kind: Surface) -> (Texture2D, Texture2D) {
    let n = 256usize;
    let mut h = vec![0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
            h[y * n + x] = match kind {
                Surface::Panel => {
                    let row = x / 64;
                    let seam = if x % 64 < 2 || (y + row * 32) % 128 < 2 {
                        0.0
                    } else {
                        1.0
                    };
                    let grime = 0.55 * vnoise(fx, fy, 8.0, 7)
                        + 0.3 * vnoise(fx, fy, 24.0, 11)
                        + 0.15 * vnoise(fx, fy, 64.0, 19);
                    (0.28 + 0.27 * seam * grime).clamp(0.0, 1.0)
                }
                Surface::Ribbon => {
                    // Brushed lengthwise grooves + a WHISPER of tooth — heavier
                    // noise smears into static stripes at road scale.
                    let groove = 0.5 + 0.22 * (fx * std::f32::consts::TAU * 7.0).sin();
                    let fine = 0.07 * vnoise(fx, fy, 48.0, 23) + 0.04 * vnoise(fx, fy, 120.0, 31);
                    (groove * 0.8 + fine).clamp(0.0, 1.0)
                }
                Surface::Rock => {
                    // Directionless fBm — rolling undulation with fine grit.
                    (0.50 * vnoise(fx, fy, 4.0, 41)
                        + 0.28 * vnoise(fx, fy, 9.0, 43)
                        + 0.15 * vnoise(fx, fy, 21.0, 47)
                        + 0.07 * vnoise(fx, fy, 47.0, 53))
                    .clamp(0.0, 1.0)
                }
                Surface::Chrome => {
                    // Mostly flat with a slow swell — the reflections wobble,
                    // which is the chrome tell — plus crisp panel join lines.
                    let join = if x % 64 < 2 { 0.35 } else { 1.0 };
                    (0.5 + 0.32 * vnoise(fx, fy, 3.0, 61) + 0.08 * vnoise(fx, fy, 11.0, 67)) * join
                }
            };
        }
    }

    // Normal map: Sobel of the height field, encoded xyz -> RGB.
    let strength = match kind {
        Surface::Panel => 0.36,
        Surface::Ribbon => 1.4,
        // Gentle: under a raking light a strong bump reads as static on the
        // flat plains, not as rock.
        Surface::Rock => 1.4,
        // Barely-there: chrome is judged by its reflections, not its bumps.
        Surface::Chrome => 0.27,
    };
    let at =
        |x: i32, y: i32| h[(y.rem_euclid(n as i32) as usize) * n + x.rem_euclid(n as i32) as usize];
    let mut nbuf = vec![0u8; n * n * 4];
    let mut mbuf = vec![0u8; n * n * 4];
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let dx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1))
                - (at(x - 1, y - 1) + 2.0 * at(x - 1, y) + at(x - 1, y + 1));
            let dy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1))
                - (at(x - 1, y - 1) + 2.0 * at(x, y - 1) + at(x + 1, y - 1));
            let nrm = vec3(-dx * strength, -dy * strength, 1.0).normalize();
            let o = (y as usize * n + x as usize) * 4;
            nbuf[o] = ((nrm.x * 0.5 + 0.5) * 255.0) as u8;
            nbuf[o + 1] = ((nrm.y * 0.5 + 0.5) * 255.0) as u8;
            nbuf[o + 2] = ((nrm.z * 0.5 + 0.5) * 255.0) as u8;
            nbuf[o + 3] = 255;

            let hv = at(x, y);
            let (metal, rough) = match kind {
                Surface::Panel => {
                    let seam = x % 64 < 2 || (y + (x / 64) * 32) % 128 < 2;
                    let m = if seam { 0.85 } else { 0.18 + 0.3 * hv };
                    (m, (0.85 - 0.45 * m).clamp(0.1, 0.95))
                }
                Surface::Ribbon => (0.55 + 0.35 * hv, (0.4 - 0.25 * hv).clamp(0.06, 0.6)),
                // Matte stone: essentially dielectric, rough everywhere; the
                // grey channel carries the mottling instead of the specular.
                Surface::Rock => (0.04, (0.72 + 0.24 * hv).clamp(0.1, 0.96)),
                // Full metal, polished; the joins stay a little duller so the
                // panelling reads in the reflections.
                Surface::Chrome => {
                    let join = (x % 64) < 2;
                    (
                        0.98,
                        if join {
                            0.5
                        } else {
                            (0.10 + 0.16 * hv).clamp(0.06, 0.4)
                        },
                    )
                }
            };
            let grey = match kind {
                // Compress the ribbon's albedo banding — the relief lives in
                // the normal map; the color should stay sleek.
                Surface::Ribbon => 0.5 + (hv - 0.5) * 0.5,
                // Bright, even base: for metal the albedo IS the mirror tint.
                Surface::Chrome => 0.8 + hv * 0.15,
                _ => hv,
            };
            mbuf[o] = (grey * 255.0) as u8;
            mbuf[o + 1] = (rough * 255.0) as u8;
            mbuf[o + 2] = (metal * 255.0) as u8;
            mbuf[o + 3] = 255;
        }
    }

    let mk = |buf: &[u8]| {
        let t = Texture2D::from_rgba8(n as u16, n as u16, buf);
        t.set_filter(FilterMode::Linear);
        t
    };
    let (ntex, mtex) = (mk(&nbuf), mk(&mbuf));
    // Enable REPEAT so UV > 1 tiles cleanly (from_rgba8 hardcodes Clamp).
    unsafe {
        let gl = get_internal_gl();
        let ctx = gl.quad_context;
        for t in [&ntex, &mtex] {
            ctx.texture_set_wrap(
                t.raw_miniquad_id(),
                TextureWrap::Repeat,
                TextureWrap::Repeat,
            );
            ctx.texture_generate_mipmaps(t.raw_miniquad_id());
            ctx.texture_set_min_filter(
                t.raw_miniquad_id(),
                FilterMode::Linear,
                MipmapFilterMode::Linear,
            );
        }
    }
    (ntex, mtex)
}

impl Lit {
    fn load() -> Lit {
        // macroquad snapshots uniforms for each draw but looks up texture
        // bindings at flush. Keep one material per map pair so later chrome
        // draws cannot change the queued floor / walls' maps.
        let fragment = FRAG.replace("// BRDF", BRDF);
        let mats = std::array::from_fn(|_| {
            load_material(
                ShaderSource::Glsl {
                    vertex: VERT,
                    fragment: &fragment,
                },
                MaterialParams {
                    pipeline_params: PipelineParams {
                        // A custom material uses ITS OWN depth params (macroquad's are
                        // bypassed), so replicate the 3D pipeline or it won't z-sort.
                        depth_test: Comparison::LessOrEqual,
                        depth_write: true,
                        ..Default::default()
                    },
                    uniforms: vec![
                        UniformDesc::new("CamPos", UniformType::Float3),
                        UniformDesc::new("LightDir", UniformType::Float3),
                        UniformDesc::new("LightColor", UniformType::Float3),
                        UniformDesc::new("Ambient", UniformType::Float3),
                        UniformDesc::new("Horizon", UniformType::Float3),
                        UniformDesc::new("MetalRough", UniformType::Float2),
                        UniformDesc::new("Tile", UniformType::Float2),
                        UniformDesc::new("Pulse", UniformType::Float1),
                    ],
                    textures: vec!["NormalTex".into(), "MatTex".into()],
                },
            )
            .expect("PBR material failed to compile")
        });
        Lit {
            mats,
            panel: bake(Surface::Panel),
            ribbon: bake(Surface::Ribbon),
            rock: bake(Surface::Rock),
            chrome: bake(Surface::Chrome),
        }
    }
}

/// Bind the lit material for the given surface with these light parameters.
/// MUST be paired with [`unbind`] before any 2D / wireframe / egui draws.
pub fn bind(surface: Surface, p: &LitParams) {
    LIT.with(|c| {
        let mut slot = c.borrow_mut();
        if slot.is_none() {
            *slot = Some(Lit::load());
        }
        let lit = slot.as_ref().unwrap();
        let (ntex, mtex) = match surface {
            Surface::Panel => &lit.panel,
            Surface::Ribbon => &lit.ribbon,
            Surface::Rock => &lit.rock,
            Surface::Chrome => &lit.chrome,
        };
        let mat = &lit.mats[surface as usize];
        gl_use_material(mat);
        mat.set_texture("NormalTex", ntex.clone());
        mat.set_texture("MatTex", mtex.clone());
        mat.set_uniform("CamPos", p.cam);
        mat.set_uniform("LightDir", p.light_dir.normalize_or_zero());
        mat.set_uniform("LightColor", p.light_color);
        mat.set_uniform("Ambient", p.ambient);
        mat.set_uniform("Horizon", v3(p.horizon));
        mat.set_uniform("MetalRough", vec2(p.metal, p.rough));
        mat.set_uniform("Tile", p.tile);
        mat.set_uniform("Pulse", p.pulse.clamp(0.0, 1.5));
    });
}

/// Restore the default material. Call after the lit mesh draw, before wires/HUD.
pub fn unbind() {
    gl_use_default_material();
}

/// Fill per-vertex world normals by accumulating face normals — the standard
/// prep for any mesh headed into [`bind`] (macroquad's draw helpers leave
/// `normal` zeroed, and the lit shader needs a real frame to perturb).
pub fn accumulate_normals(verts: &mut [Vertex], idx: &[u16]) {
    let mut nrm = vec![Vec3::ZERO; verts.len()];
    let mut i = 0;
    while i + 2 < idx.len() {
        let (a, b, c) = (idx[i] as usize, idx[i + 1] as usize, idx[i + 2] as usize);
        let f =
            (verts[b].position - verts[a].position).cross(verts[c].position - verts[a].position);
        nrm[a] += f;
        nrm[b] += f;
        nrm[c] += f;
        i += 3;
    }
    for (v, n) in verts.iter_mut().zip(nrm) {
        let u = n.normalize_or_zero();
        v.normal = vec4(u.x, u.y, u.z, 0.0);
    }
}
