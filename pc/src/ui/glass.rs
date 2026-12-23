//! Cristal líquido y fondo, dibujados en la tarjeta gráfica: se copia lo que hay
//! detrás del panel, se desenfoca a 1/4 de resolución y se vuelve a pintar con
//! los bordes doblando la luz.
use eframe::{
    egui::{self, Color32, Rect},
    egui_glow::CallbackFn,
    glow::{self, HasContext},
};
use std::sync::{Arc, Mutex};

const VERT: &str = r#"#version 330 core
uniform vec4 u_quad; // x0,y0,x1,y1 en NDC
out vec2 v_uv;
void main() {
  vec2 p = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  v_uv = p;
  gl_Position = vec4(mix(u_quad.xy, u_quad.zw, p), 0.0, 1.0);
}"#;

const DOWN: &str = r#"#version 330 core
in vec2 v_uv; out vec4 o; uniform sampler2D u_tex; uniform vec2 u_scale; uniform vec2 u_px;
void main() {
  vec2 uv = v_uv * u_scale, m = u_scale - u_px;
  o = 0.25 * (texture(u_tex, min(uv + u_px * vec2(-1., -1.), m)) + texture(u_tex, min(uv + u_px * vec2(1., -1.), m))
            + texture(u_tex, min(uv + u_px * vec2(-1., 1.), m)) + texture(u_tex, min(uv + u_px * vec2(1., 1.), m)));
}"#;

const BLUR: &str = r#"#version 330 core
in vec2 v_uv; out vec4 o; uniform sampler2D u_tex; uniform vec2 u_scale; uniform vec2 u_px; uniform vec2 u_dir;
void main() {
  vec2 uv = v_uv * u_scale, lo = u_px * 0.5, hi = u_scale - u_px * 0.5;
  vec4 c = texture(u_tex, clamp(uv, lo, hi)) * 0.1964825501511404;
  vec2 a = u_dir * 1.411764705882353, b = u_dir * 3.2941176470588234, d = u_dir * 5.176470588235294;
  c += (texture(u_tex, clamp(uv + a, lo, hi)) + texture(u_tex, clamp(uv - a, lo, hi))) * 0.2969069646728344;
  c += (texture(u_tex, clamp(uv + b, lo, hi)) + texture(u_tex, clamp(uv - b, lo, hi))) * 0.09447039785044732;
  c += (texture(u_tex, clamp(uv + d, lo, hi)) + texture(u_tex, clamp(uv - d, lo, hi))) * 0.010381362401148057;
  o = c;
}"#;

const GLASS: &str = r#"#version 330 core
out vec4 o;
uniform sampler2D u_tex;     // lo de detrás, desenfocado
uniform vec4 u_rect;         // x,y (abajo-izquierda), ancho, alto en px
uniform vec4 u_region;       // zona copiada en px
uniform vec2 u_scale;        // parte usada de la textura
uniform float u_radius, u_ppp, u_opacity, u_progress, u_light, u_shadow, u_flow, u_time;
uniform vec4 u_tint, u_fill;
float sd(vec2 p, vec2 b, float r) { vec2 q = abs(p) - b + r; return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r; }
vec3 back(vec2 f) {
  vec2 uv = (f - u_region.xy) / u_region.zw;
  return texture(u_tex, clamp(uv, vec2(0.002), vec2(0.998)) * u_scale).rgb;
}
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  vec2 h = u_rect.zw * 0.5, p = gl_FragCoord.xy - u_rect.xy - h;
  float d = sd(p, h, u_radius);
  if (d > 0.5) { // sombra suave alrededor
    float s = u_shadow * exp(-max(sd(p + vec2(0.0, 5.0 * u_ppp), h, u_radius), 0.0) / (11.0 * u_ppp));
    o = vec4(0.0, 0.0, 0.0, s * u_opacity * smoothstep(0.5, 1.5, d));
    return;
  }
  vec2 e = vec2(1.0, 0.0);
  vec2 n = vec2(sd(p + e.xy, h, u_radius) - sd(p - e.xy, h, u_radius), sd(p + e.yx, h, u_radius) - sd(p - e.yx, h, u_radius));
  n = length(n) > 0.001 ? normalize(n) : vec2(0.0);
  // Borde: la luz se dobla como en una gota.
  float edge = clamp(1.0 + d / (16.0 * u_ppp), 0.0, 1.0);
  float bend = edge * edge * edge * 26.0 * u_ppp;
  vec2 f = gl_FragCoord.xy - n * bend;
  float ca = edge * edge * 2.5 * u_ppp;
  vec3 c = vec3(back(f - n * ca).r, back(f).g, back(f + n * ca).b);
  float l = dot(c, vec3(0.299, 0.587, 0.114));
  c = max(mix(vec3(l), c, 1.35), 0.0);
  c = mix(c, u_tint.rgb, u_tint.a);
  // Avance de la canción: todo el panel se va coloreando.
  if (u_progress >= 0.0) {
    // Color vivo que avanza como un líquido: frente ondulado que brilla y
    // destellos que lo recorren. Lo que falta queda oscuro, así se distingue.
    float amp = 5.0 * u_ppp, X = p.x + h.x, y = p.y / u_ppp;
    float at = u_progress * (u_rect.z + 3.0 * amp) - 1.5 * amp;
    at += amp * (0.65 * sin(y * 0.105 + u_time * 2.3) + 0.35 * sin(y * 0.21 - u_time * 3.1)) * u_flow;
    float k = 1.0 - smoothstep(at - 1.6 * u_ppp, at + 1.6 * u_ppp, X);
    float near = (at - X) / u_ppp;
    vec3 deep = u_fill.rgb * (u_light > 0.5 ? 1.0 : 0.62);
    vec3 col = mix(u_fill.rgb, deep, clamp(near / 420.0, 0.0, 1.0));
    float band = pow(0.5 + 0.5 * sin(X / u_ppp * 0.013 - u_time * 1.5), 10.0);
    col += u_fill.rgb * band * 0.22 * u_flow;
    c = mix(c, u_light > 0.5 ? vec3(1.0) : vec3(0.03), (1.0 - k) * 0.5);
    c = mix(c, col, k * u_fill.a);
    float glow = exp(-max(near, 0.0) / 16.0) * k + exp(-max(-near, 0.0) / 13.0) * (1.0 - k) * 0.55;
    c += (u_light > 0.5 ? -0.12 * (1.0 - u_fill.rgb) : u_fill.rgb * 0.62) * glow * (0.55 + 0.45 * u_flow);
  }
  float up = clamp(p.y / h.y * 0.5 + 0.5, 0.0, 1.0);
  c += (u_light > 0.5 ? 0.05 : 0.028) * up;
  float rim = smoothstep(-1.6 * u_ppp, -0.2, d);
  float spec = 0.30 + 0.70 * pow(abs(dot(n, normalize(vec2(-0.55, 0.83)))), 2.5);
  c += rim * spec * (u_light > 0.5 ? 0.45 : 0.26) + edge * edge * 0.022;
  c += (hash(gl_FragCoord.xy) - 0.5) / 255.0;
  float a = clamp(0.5 - d, 0.0, 1.0) * u_opacity;
  o = vec4(clamp(c, 0.0, 1.0) * a, a);
}"#;

const VEIL: &str = r#"#version 330 core
in vec2 v_uv; out vec4 o; uniform sampler2D u_tex; uniform vec2 u_scale; uniform vec4 u_tint; uniform vec2 u_ramp; uniform float u_opacity;
void main() { // desenfoque que se desvanece hacia un lado
  vec3 c = mix(texture(u_tex, v_uv * u_scale).rgb, u_tint.rgb, u_tint.a);
  float a = smoothstep(u_ramp.x, u_ramp.y, v_uv.y) * u_opacity;
  o = vec4(c * a, a);
}"#;

const BACK: &str = r#"#version 330 core
in vec2 v_uv; out vec4 o; uniform sampler2D u_a, u_b; uniform float u_mix, u_light, u_gain, u_opacity; uniform vec3 u_base;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
void main() {
  vec2 uv = vec2(v_uv.x, 1.0 - v_uv.y) * 0.92 + 0.04;
  vec3 c = mix(texture(u_a, uv).rgb, texture(u_b, uv).rgb, u_mix);
  vec2 q = v_uv - vec2(0.55, 0.62);
  c *= 1.0 - 0.45 * dot(q, q);
  c = u_light > 0.5 ? mix(u_base, 1.0 - (1.0 - c) * 0.55, u_gain * 0.8) : u_base + c * u_gain;
  c += (hash(gl_FragCoord.xy) - 0.5) / 160.0;
  o = vec4(clamp(c, 0.0, 1.0), 1.0) * u_opacity;
}"#;

const MASK: &str = r#"#version 330 core
out vec4 o; uniform vec4 u_rect; uniform float u_radius;
void main() {
  vec2 h = u_rect.zw * 0.5, q = abs(gl_FragCoord.xy - u_rect.xy - h) - h + u_radius;
  float d = min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - u_radius;
  o = vec4(0.0, 0.0, 0.0, clamp(0.5 - d, 0.0, 1.0));
}"#;

/// Imagen de 64×64 ya desenfocada para el fondo.
pub struct Backdrop {
    pub id: u64,
    pub rgb: Vec<u8>,
}
pub const BD: usize = 64;

struct Tex {
    t: glow::Texture,
    w: i32,
    h: i32,
}
struct Res {
    vao: glow::VertexArray,
    fbo: glow::Framebuffer,
    down: glow::Program,
    blur: glow::Program,
    glass: glow::Program,
    veil: glow::Program,
    back: glow::Program,
    mask: glow::Program,
    full: Tex,
    small: [Tex; 2],
    cache: Vec<(u64, glow::Texture)>,
}

unsafe fn program(gl: &glow::Context, frag: &str) -> glow::Program {
    unsafe {
        let p = gl.create_program().unwrap();
        for (k, src) in [(glow::VERTEX_SHADER, VERT), (glow::FRAGMENT_SHADER, frag)] {
            let s = gl.create_shader(k).unwrap();
            gl.shader_source(s, src);
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                eprintln!("shader: {}", gl.get_shader_info_log(s));
            }
            gl.attach_shader(p, s);
            gl.delete_shader(s);
        }
        gl.link_program(p);
        p
    }
}
unsafe fn texture(gl: &glow::Context) -> glow::Texture {
    unsafe {
        let t = gl.create_texture().unwrap();
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        t
    }
}

impl Res {
    unsafe fn new(gl: &glow::Context) -> Self {
        unsafe {
            let tex = || Tex { t: texture(gl), w: 0, h: 0 };
            Self {
                vao: gl.create_vertex_array().unwrap(),
                fbo: gl.create_framebuffer().unwrap(),
                down: program(gl, DOWN),
                blur: program(gl, BLUR),
                glass: program(gl, GLASS),
                veil: program(gl, VEIL),
                back: program(gl, BACK),
                mask: program(gl, MASK),
                full: tex(),
                small: [tex(), tex()],
                cache: vec![],
            }
        }
    }
    unsafe fn fit(gl: &glow::Context, t: &mut Tex, w: i32, h: i32) {
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(t.t));
            if t.w < w || t.h < h {
                (t.w, t.h) = (t.w.max(w), t.h.max(h));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, t.w, t.h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            }
        }
    }
    unsafe fn backdrop(&mut self, gl: &glow::Context, b: &Backdrop) -> glow::Texture {
        if let Some(x) = self.cache.iter().find(|x| x.0 == b.id) {
            return x.1;
        }
        unsafe {
            let t = texture(gl);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let n = BD as i32;
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB8 as i32, n, n, 0, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&b.rgb)));
            self.cache.push((b.id, t));
            if self.cache.len() > 6 {
                gl.delete_texture(self.cache.remove(0).1);
            }
            t
        }
    }
    /// Copia la zona, la reduce a 1/4 y la desenfoca. Devuelve la parte usada.
    unsafe fn capture(&mut self, gl: &glow::Context, r: [i32; 4], passes: usize, out: Option<glow::Framebuffer>) -> (f32, f32) {
        unsafe {
            let [x, y, w, h] = r;
            gl.active_texture(glow::TEXTURE0);
            Self::fit(gl, &mut self.full, w, h);
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x, y, w, h);
            let (sw, sh) = ((w / 4).max(1), (h / 4).max(1));
            for t in &mut self.small {
                Self::fit(gl, t, sw, sh);
            }
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
            gl.viewport(0, 0, sw, sh);
            let pass = |p: glow::Program, from: &Tex, to: &Tex, uw: i32, uh: i32, dir: (f32, f32)| {
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(to.t), 0);
                gl.use_program(Some(p));
                gl.bind_texture(glow::TEXTURE_2D, Some(from.t));
                set4(gl, p, "u_quad", [-1.0, -1.0, 1.0, 1.0]);
                set2(gl, p, "u_scale", uw as f32 / from.w as f32, uh as f32 / from.h as f32);
                let px = (1.0 / from.w as f32, 1.0 / from.h as f32);
                set2(gl, p, "u_px", px.0, px.1);
                set2(gl, p, "u_dir", dir.0 * px.0, dir.1 * px.1);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            };
            let [a, b] = &self.small;
            pass(self.down, &self.full, a, w, h, (0.0, 0.0));
            for i in 0..passes {
                let s = 1.0 + i as f32 * 0.6;
                pass(self.blur, a, b, sw, sh, (s, 0.0));
                pass(self.blur, b, a, sw, sh, (0.0, s));
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, out);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.bind_texture(glow::TEXTURE_2D, Some(a.t));
            (sw as f32 / a.w as f32, sh as f32 / a.h as f32)
        }
    }
}
unsafe fn set1(gl: &glow::Context, p: glow::Program, n: &str, v: f32) {
    unsafe { gl.uniform_1_f32(gl.get_uniform_location(p, n).as_ref(), v) }
}
unsafe fn set2(gl: &glow::Context, p: glow::Program, n: &str, a: f32, b: f32) {
    unsafe { gl.uniform_2_f32(gl.get_uniform_location(p, n).as_ref(), a, b) }
}
unsafe fn set4(gl: &glow::Context, p: glow::Program, n: &str, v: [f32; 4]) {
    unsafe { gl.uniform_4_f32(gl.get_uniform_location(p, n).as_ref(), v[0], v[1], v[2], v[3]) }
}
fn rgba(c: Color32, a: f32) -> [f32; 4] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, a]
}

#[derive(Clone, Copy)]
pub struct Pane {
    pub radius: f32,
    pub tint: Color32,
    pub tint_a: f32,
    pub opacity: f32,
    pub shadow: f32,
    pub light: bool,
    /// Avance (0-1) y color con el que se va llenando; <0 = sin relleno.
    pub progress: f32,
    pub fill: Color32,
    pub fill_a: f32,
    pub flow: f32,
    pub time: f32,
}

#[derive(Clone, Default)]
pub struct Glass(Arc<Mutex<Option<Res>>>);
// Los recursos de GL solo se usan dentro de los callbacks del hilo de dibujo.

impl Glass {
    fn add(&self, p: &egui::Painter, rect: Rect, f: impl Fn(&mut Res, &glow::Context, &egui::PaintCallbackInfo, Option<glow::Framebuffer>) + Send + Sync + 'static) {
        let me = self.clone();
        let cb = CallbackFn::new(move |info, painter| {
            let gl = painter.gl();
            let mut g = me.0.lock().unwrap();
            unsafe {
                let r = g.get_or_insert_with(|| Res::new(gl));
                gl.bind_vertex_array(Some(r.vao));
                f(r, gl, &info, painter.intermediate_fbo());
                gl.bind_vertex_array(None);
            }
        });
        p.add(egui::PaintCallback { rect, callback: Arc::new(cb) });
    }

    /// Panel de cristal líquido.
    pub fn pane(&self, p: &egui::Painter, rect: Rect, s: Pane) {
        if s.opacity <= 0.003 || !rect.is_positive() {
            return;
        }
        let area = rect.expand(34.0);
        self.add(&p.with_clip_rect(p.clip_rect()), area, move |r, gl, i, fb| unsafe {
            let k = i.pixels_per_point;
            let [sw, sh] = i.screen_size_px;
            let (sw, sh) = (sw as i32, sh as i32);
            let px = |v: f32| (v * k).round();
            let (x, w, h) = (px(rect.left()), px(rect.width()), px(rect.height()));
            let y = sh as f32 - px(rect.top()) - h;
            let m = (26.0 * k) as i32;
            let (x0, y0) = ((x as i32 - m).max(0), (y as i32 - m).max(0));
            let (x1, y1) = (((x + w) as i32 + m).min(sw), ((y + h) as i32 + m).min(sh));
            if x1 - x0 < 8 || y1 - y0 < 8 {
                return;
            }
            let reg = [x0, y0, x1 - x0, y1 - y0];
            let sc = r.capture(gl, reg, 3, fb);
            gl.viewport(0, 0, sw, sh);
            clip(gl, i);
            let g = r.glass;
            gl.use_program(Some(g));
            let o = 34.0 * k;
            let ndc = |v: f32, t: i32| v / t as f32 * 2.0 - 1.0;
            set4(gl, g, "u_quad", [ndc(x - o, sw), ndc(y - o, sh), ndc(x + w + o, sw), ndc(y + h + o, sh)]);
            set4(gl, g, "u_rect", [x, y, w, h]);
            set4(gl, g, "u_region", reg.map(|v| v as f32));
            set2(gl, g, "u_scale", sc.0, sc.1);
            set4(gl, g, "u_tint", rgba(s.tint, s.tint_a));
            set4(gl, g, "u_fill", rgba(s.fill, s.fill_a));
            for (n, v) in [
                ("u_radius", (s.radius * k).min(w.min(h) / 2.0)),
                ("u_ppp", k),
                ("u_opacity", s.opacity),
                ("u_progress", s.progress),
                ("u_light", s.light as u8 as f32),
                ("u_shadow", s.shadow),
                ("u_flow", s.flow),
                ("u_time", s.time),
            ] {
                set1(gl, g, n, v);
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }

    /// Desenfoca una zona. `ramp` = de dónde a dónde aparece (0 abajo, 1 arriba).
    pub fn veil(&self, p: &egui::Painter, rect: Rect, ramp: (f32, f32), tint: Color32, tint_a: f32, opacity: f32) {
        if opacity <= 0.003 || !rect.is_positive() {
            return;
        }
        self.add(p, rect, move |r, gl, i, fb| unsafe {
            let k = i.pixels_per_point;
            let [sw, sh] = i.screen_size_px.map(|v| v as i32);
            let (x0, x1) = (((rect.left() * k) as i32).clamp(0, sw), ((rect.right() * k) as i32).clamp(0, sw));
            let (y0, y1) = ((sh - (rect.bottom() * k) as i32).clamp(0, sh), (sh - (rect.top() * k) as i32).clamp(0, sh));
            if x1 - x0 < 8 || y1 - y0 < 8 {
                return;
            }
            let sc = r.capture(gl, [x0, y0, x1 - x0, y1 - y0], 2, fb);
            gl.viewport(x0, y0, x1 - x0, y1 - y0);
            clip(gl, i);
            let g = r.veil;
            gl.use_program(Some(g));
            set4(gl, g, "u_quad", [-1.0, -1.0, 1.0, 1.0]);
            set2(gl, g, "u_scale", sc.0, sc.1);
            set2(gl, g, "u_ramp", ramp.0, ramp.1);
            set4(gl, g, "u_tint", rgba(tint, tint_a));
            set1(gl, g, "u_opacity", opacity);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }

    /// Fondo: la carátula muy desenfocada, con fundido entre canciones.
    #[allow(clippy::too_many_arguments)]
    pub fn background(&self, p: &egui::Painter, rect: Rect, a: Arc<Backdrop>, b: Arc<Backdrop>, mix: f32, base: Color32, light: bool, gain: f32, opacity: f32) {
        self.add(p, rect, move |r, gl, i, _| unsafe {
            let (ta, tb) = (r.backdrop(gl, &a), r.backdrop(gl, &b));
            let v = i.viewport_in_pixels();
            gl.viewport(v.left_px, v.from_bottom_px, v.width_px, v.height_px);
            let g = r.back;
            gl.use_program(Some(g));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(tb));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(ta));
            gl.uniform_1_i32(gl.get_uniform_location(g, "u_b").as_ref(), 1);
            set4(gl, g, "u_quad", [-1.0, -1.0, 1.0, 1.0]);
            let c = rgba(base, 1.0);
            gl.uniform_3_f32(gl.get_uniform_location(g, "u_base").as_ref(), c[0], c[1], c[2]);
            for (n, v) in [("u_mix", mix), ("u_light", light as u8 as f32), ("u_gain", gain), ("u_opacity", opacity)] {
                set1(gl, g, n, v);
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }

    /// Recorta las esquinas de la ventana (va lo último).
    pub fn corners(&self, p: &egui::Painter, rect: Rect, radius: f32) {
        self.add(p, rect, move |r, gl, i, _| unsafe {
            let [sw, sh] = i.screen_size_px;
            gl.viewport(0, 0, sw as i32, sh as i32);
            gl.disable(glow::SCISSOR_TEST);
            let g = r.mask;
            gl.use_program(Some(g));
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ZERO, glow::SRC_ALPHA);
            set4(gl, g, "u_quad", [-1.0, -1.0, 1.0, 1.0]);
            set4(gl, g, "u_rect", [0.0, 0.0, sw as f32, sh as f32]);
            set1(gl, g, "u_radius", radius * i.pixels_per_point);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        });
    }
}
unsafe fn clip(gl: &glow::Context, i: &egui::PaintCallbackInfo) {
    let c = i.clip_rect_in_pixels();
    unsafe { gl.scissor(c.left_px, c.from_bottom_px, c.width_px, c.height_px) }
}
