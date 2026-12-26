//! Piezas comunes: colores, textos, botones, tarjetas, filas y estantes.
use super::{
    Act, Menu, Route,
    art::{Images, c32},
    glass::{Glass, Pane},
};
use crate::{
    engine::{self, Cmd, Snap},
    text::fmt_time,
    theme,
    types::*,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    epaint::RectShape, pos2, text::{LayoutJob, TextFormat}, vec2,
};
pub use egui_phosphor::bold as ic;
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Copy, PartialEq)]
pub enum F {
    Reg,
    Semi,
    Bold,
    Icon,
    Fill,
}
pub fn font(f: F, size: f32) -> FontId {
    let fam = match f {
        F::Reg => return FontId::new(size, FontFamily::Proportional),
        F::Semi => "semi",
        F::Bold => "bold",
        F::Icon => "icon",
        F::Fill => "fill",
    };
    FontId::new(size, FontFamily::Name(fam.into()))
}

/// Colores listos para dibujar.
#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    pub fg: Color32,
    pub bg: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
}
impl Pal {
    pub fn new(p: theme::Palette) -> Self {
        Self { dark: p.dark, fg: c32(p.fg), bg: c32(p.bg), accent: c32(p.accent), on_accent: c32(p.on_accent) }
    }
    /// Color del texto con transparencia (superficies, líneas, textos suaves).
    pub fn a(&self, a: f32) -> Color32 {
        self.fg.gamma_multiply(if self.dark { a } else { (a * 1.12).min(1.0) })
    }
}

pub struct Cx {
    pub ctx: egui::Context,
    pub pal: Pal,
    pub img: Images,
    pub glass: Glass,
    pub acts: Vec<Act>,
    pub snap: Snap,
    clock: engine::Clock,
    /// Lo que se oye en este fotograma, en ms.
    pub pos: f64,
    pub set: Settings,
    pub favs: HashSet<String>,
    pub albums: HashSet<String>,
    pub follows: HashSet<String>,
    pub lists: Vec<(String, String)>,
    pub menu: Option<Menu>,
    pub now: f64,
    /// Hay una pantalla en plena animación (letra a pantalla completa).
    pub busy: bool,
    /// Color de la canción que suena.
    pub song: Color32,
    hover: (Id, f64, bool),
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}
pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

impl Cx {
    pub fn new(ctx: &egui::Context, set: Settings, pal: Pal) -> Self {
        Self {
            ctx: ctx.clone(),
            pal,
            img: Images::new(ctx),
            glass: Glass::default(),
            acts: vec![],
            snap: Snap::default(),
            clock: Default::default(),
            pos: 0.0,
            set,
            favs: HashSet::new(),
            albums: HashSet::new(),
            follows: HashSet::new(),
            lists: vec![],
            menu: None,
            now: 0.0,
            busy: false,
            song: Color32::from_gray(150),
            hover: (Id::NULL, 0.0, false),
        }
    }
    pub fn listen(&mut self, s: Snap) {
        self.pos = self.clock.tick(&s);
        self.snap = s;
    }
    pub fn act(&mut self, a: Act) {
        self.acts.push(a);
    }
    pub fn cmd(&mut self, c: Cmd) {
        self.acts.push(Act::cmd(c));
    }
    /// Animación 0-1 (instantánea si se redujeron los movimientos).
    pub fn anim(&self, id: Id, on: bool, secs: f32) -> f32 {
        let secs = if self.set.reduce_motion { 0.0 } else { secs };
        self.ctx.animate_bool_with_time_and_easing(id, on, secs, egui::emath::easing::cubic_out)
    }

    pub fn pane(&self, p: &Painter, r: Rect, radius: f32, opacity: f32) {
        self.glass.pane(p, r, self.pane_style(radius, opacity));
    }
    pub fn pane_style(&self, radius: f32, opacity: f32) -> Pane {
        let d = self.pal.dark;
        Pane {
            radius,
            tint: if d { Color32::from_rgb(16, 16, 20) } else { Color32::WHITE },
            tint_a: if d { 0.42 } else { 0.55 },
            opacity,
            shadow: if d { 0.34 } else { 0.14 },
            light: !d,
            progress: -1.0,
            fill: Color32::WHITE,
            fill_a: 0.0,
            flow: 0.0,
            time: 0.0,
        }
    }

    // ---------------- texto ----------------

    /// Texto en una línea con «…» si no cabe. Devuelve lo que ocupa.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, p: &Painter, pos: Pos2, al: Align2, s: &str, f: F, size: f32, color: Color32, max_w: f32) -> Rect {
        let g = self.galley(p, s, f, size, color, max_w, 1);
        let r = al.anchor_size(pos, g.size());
        p.galley(r.min, g, color);
        r
    }
    #[allow(clippy::too_many_arguments)]
    pub fn galley(&self, p: &Painter, s: &str, f: F, size: f32, color: Color32, max_w: f32, rows: usize) -> Arc<egui::Galley> {
        let mut j = LayoutJob::single_section(s.to_owned(), TextFormat::simple(font(f, size), color));
        j.wrap.max_width = max_w.max(8.0);
        j.wrap.max_rows = rows;
        j.wrap.break_anywhere = rows == 1;
        j.wrap.overflow_character = Some('…');
        p.layout_job(j)
    }
    pub fn icon(&self, p: &Painter, c: Pos2, i: &str, size: f32, color: Color32, fill: bool) {
        p.text(c, Align2::CENTER_CENTER, i, font(if fill { F::Fill } else { F::Icon }, size), color);
    }

    // ---------------- imágenes ----------------

    /// Carátula con esquinas redondeadas. `zoom` acerca un poco (al pasar el ratón).
    pub fn art(&mut self, p: &Painter, r: Rect, url: &str, radius: f32, zoom: f32, alpha: f32) {
        if !p.clip_rect().intersects(r) {
            return;
        }
        let ph = |a: f32| p.rect_filled(r, cr(radius), self.pal.a(0.07 * a));
        let px = r.width().max(r.height()) * p.pixels_per_point();
        match self.img.get(url, px) {
            Some((id, a)) => {
                if a < 1.0 {
                    ph(alpha);
                    self.ctx.request_repaint();
                }
                let z = 0.5 - 0.5 / (1.0 + zoom);
                let uv = Rect::from_min_max(pos2(z, z), pos2(1.0 - z, 1.0 - z));
                p.add(RectShape::filled(r, cr(radius), Color32::WHITE.gamma_multiply(a * alpha)).with_texture(id, uv));
            }
            None => {
                ph(alpha);
                self.icon(p, r.center(), ic::MUSIC_NOTE, r.width() * 0.3, self.pal.a(0.22 * alpha), true);
            }
        }
    }
    /// Portada de una lista: 1, 2, 3 o 4 carátulas distintas.
    pub fn collage(&mut self, p: &Painter, r: Rect, tracks: &[Track], radius: f32, alpha: f32) {
        let mut u: Vec<&str> = vec![];
        for t in tracks {
            if u.len() < 4 && !t.cover_url.is_empty() && !u.contains(&t.cover_url.as_str()) {
                u.push(&t.cover_url);
            }
        }
        if u.len() < 2 {
            return self.art(p, r, u.first().copied().unwrap_or(""), radius, 0.0, alpha);
        }
        let (c, g) = (r.center(), 0.5);
        let (l, rt) = (Rect::from_min_max(r.min, pos2(c.x - g, r.max.y)), Rect::from_min_max(pos2(c.x + g, r.min.y), r.max));
        let (tr, br) = (Rect::from_min_max(rt.min, pos2(r.max.x, c.y - g)), Rect::from_min_max(pos2(c.x + g, c.y + g), r.max));
        let (tl, bl) = (Rect::from_min_max(r.min, pos2(c.x - g, c.y - g)), Rect::from_min_max(pos2(r.min.x, c.y + g), pos2(c.x - g, r.max.y)));
        let cells: Vec<Rect> = match u.len() {
            2 => vec![l, rt],
            3 => vec![l, tr, br],
            _ => vec![tl, tr, bl, br],
        };
        let n = radius.round() as u8;
        for (q, url) in cells.into_iter().zip(u) {
            let k = |x: bool, y: bool| if x && y { n } else { 0 };
            let (le, ri, to, bo) = (q.min.x == r.min.x, q.max.x == r.max.x, q.min.y == r.min.y, q.max.y == r.max.y);
            let c = CornerRadius { nw: k(le, to), ne: k(ri, to), sw: k(le, bo), se: k(ri, bo) };
            match self.img.get(url, r.width() * p.pixels_per_point() * 0.6) {
                Some((id, a)) => {
                    // Las celdas altas recortan los lados de la carátula, no la deforman.
                    let k = (0.5 - 0.5 * (q.width() / q.height()).min(1.0)).max(0.0);
                    let uv = Rect::from_min_max(pos2(k, 0.0), pos2(1.0 - k, 1.0));
                    p.add(RectShape::filled(q, c, Color32::WHITE.gamma_multiply(a * alpha)).with_texture(id, uv));
                    if a < 1.0 {
                        self.ctx.request_repaint();
                    }
                }
                None => drop(p.rect_filled(q, c, self.pal.a(0.07 * alpha))),
            }
        }
    }
    pub fn liked_cover(&self, p: &Painter, r: Rect, radius: f32) {
        p.rect_filled(r, cr(radius), Color32::from_rgb(58, 30, 44));
        p.add(RectShape::filled(r.shrink(1.0), cr(radius - 1.0), Color32::from_rgb(74, 36, 54)));
        self.icon(p, r.center(), ic::HEART, r.width() * 0.42, Color32::from_rgb(244, 154, 184), true);
    }

    // ---------------- botones ----------------

    pub fn hit(&self, ui: &Ui, r: Rect, id: Id) -> Response {
        ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
    }
    /// Botón redondo solo con icono.
    #[allow(clippy::too_many_arguments)]
    pub fn icon_btn(&self, ui: &Ui, c: Pos2, d: f32, i: &str, size: f32, fill: bool, on: bool, tip: &str, alpha: f32) -> Response {
        let r = Rect::from_center_size(c, Vec2::splat(d));
        let id = ui.id().with(("ib", tip, i, (c.x as i32, c.y as i32)));
        let mut res = self.hit(ui, r, id);
        let h = self.anim(id.with("h"), res.hovered(), 0.14);
        let down = if res.is_pointer_button_down_on() { 0.92 } else { 1.0 };
        if h > 0.0 {
            ui.painter().circle_filled(c, d / 2.0 * down, self.pal.a(0.10 * h * alpha));
        }
        let col = if on { self.pal.accent } else { self.pal.a(0.68 + 0.32 * h) };
        self.icon(ui.painter(), c, i, size * down, col.gamma_multiply(alpha), fill);
        if on {
            ui.painter().circle_filled(c + vec2(0.0, d / 2.0 - 3.5), 1.8, self.pal.accent.gamma_multiply(alpha));
        }
        if !tip.is_empty() {
            res = res.on_hover_text(tip);
        }
        res
    }
    /// Botón de píldora con icono y texto. `solid` = botón principal.
    pub fn pill(&self, ui: &mut Ui, i: &str, label: &str, solid: bool, on: bool) -> Response {
        let p = ui.painter().clone();
        let g = (!label.is_empty()).then(|| self.galley(&p, label, F::Semi, 13.5, Color32::PLACEHOLDER, 400.0, 1));
        let tw = g.as_ref().map(|g| g.size().x).unwrap_or(0.0);
        let iw = if i.is_empty() { 0.0 } else { 17.0 };
        let gap = if iw > 0.0 && tw > 0.0 { 8.0 } else { 0.0 };
        let w = if tw == 0.0 { 38.0 } else { tw + iw + gap + 32.0 };
        let (r, res) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
        let en = ui.is_enabled();
        let h = self.anim(res.id, res.hovered() && en, 0.14);
        let k = if en { 1.0 } else { 0.4 };
        let r2 = if res.is_pointer_button_down_on() { r.shrink(1.0) } else { r };
        let (bg, fg) = match (solid, on) {
            (true, _) => (mix(self.pal.accent, self.pal.fg, h * 0.12), self.pal.on_accent),
            (_, true) => (self.pal.a(0.22 + 0.05 * h), self.pal.fg),
            _ => (self.pal.a(0.09 + 0.07 * h), self.pal.fg),
        };
        p.rect_filled(r2, cr(19.0), bg.gamma_multiply(k));
        if !solid {
            p.rect_stroke(r2, cr(19.0), Stroke::new(1.0, self.pal.a(0.09)), StrokeKind::Inside);
        }
        let x = r.center().x - (tw + iw + gap) / 2.0;
        if iw > 0.0 {
            self.icon(&p, pos2(x + iw / 2.0, r.center().y), i, 16.0, fg.gamma_multiply(k), solid || on);
        }
        if let Some(g) = g {
            p.galley(pos2(x + iw + gap, r.center().y - g.size().y / 2.0), g, fg.gamma_multiply(k));
        }
        res.on_hover_cursor(CursorIcon::PointingHand)
    }
    /// Interruptor.
    pub fn switch(&self, ui: &mut Ui, on: bool) -> bool {
        let (r, res) = ui.allocate_exact_size(vec2(44.0, 26.0), Sense::click());
        let t = self.anim(res.id, on, 0.16);
        ui.painter().rect_filled(r, cr(13.0), mix(self.pal.a(0.16), self.pal.accent, t));
        let x = r.left() + 13.0 + 18.0 * t;
        ui.painter().circle_filled(pos2(x, r.center().y), 9.5, mix(self.pal.a(0.75), self.pal.on_accent, t));
        res.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }
    /// Opciones en píldora; la elegida se desliza.
    pub fn segment(&self, ui: &mut Ui, id: &str, labels: &[&str], sel: usize) -> Option<usize> {
        let p = ui.painter().clone();
        let gs: Vec<_> = labels.iter().map(|l| self.galley(&p, l, F::Semi, 12.8, Color32::PLACEHOLDER, 260.0, 1)).collect();
        let w: f32 = gs.iter().map(|g| g.size().x + 26.0).sum::<f32>() + 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(w, 34.0), Sense::hover());
        p.rect_filled(r, cr(17.0), self.pal.a(0.07));
        let (mut x, mut out, id) = (r.left() + 3.0, None, ui.id().with(id));
        let mut cells = vec![];
        for g in &gs {
            let c = Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(g.size().x + 26.0, 28.0));
            x = c.right();
            cells.push(c);
        }
        let secs = if self.set.reduce_motion { 0.0 } else { 0.18 };
        let l = self.ctx.animate_value_with_time(id.with("l"), cells[sel].left() - r.left(), secs) + r.left();
        let cw = self.ctx.animate_value_with_time(id.with("w"), cells[sel].width(), secs);
        p.rect_filled(Rect::from_min_size(pos2(l, r.top() + 3.0), vec2(cw, 28.0)), cr(14.0), self.pal.a(0.18));
        for (n, (g, c)) in gs.into_iter().zip(cells).enumerate() {
            let res = self.hit(ui, c, id.with(n));
            let col = if n == sel { self.pal.fg } else { self.pal.a(if res.hovered() { 0.9 } else { 0.6 }) };
            p.galley(c.center() - g.size() / 2.0, g, col);
            if res.clicked() && n != sel {
                out = Some(n);
            }
        }
        out
    }
    /// Deslizador fino. Devuelve el valor nuevo (0-1) mientras se arrastra.
    pub fn slider(&self, ui: &Ui, r: Rect, id: Id, v: f32, alpha: f32) -> Option<f32> {
        let res = ui.interact(r.expand2(vec2(6.0, 8.0)), id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        let h = self.anim(id, res.hovered() || res.dragged(), 0.14);
        let (y, t) = (r.center().y, 4.0 + 2.0 * h);
        let bar = |a: f32, b: f32| Rect::from_min_max(pos2(a, y - t / 2.0), pos2(b, y + t / 2.0));
        let p = ui.painter();
        let x = r.left() + r.width() * v.clamp(0.0, 1.0);
        p.rect_filled(bar(r.left(), r.right()), cr(3.0), self.pal.a(0.18 * alpha));
        p.rect_filled(bar(r.left(), x), cr(3.0), self.pal.accent.gamma_multiply(alpha));
        p.circle_filled(pos2(x, y), 5.0 + 1.5 * h, self.pal.accent.gamma_multiply(alpha));
        let at = res.interact_pointer_pos().filter(|_| res.dragged() || res.clicked() || res.is_pointer_button_down_on())?;
        Some(((at.x - r.left()) / r.width()).clamp(0.0, 1.0))
    }
    pub fn spinner(&self, p: &Painter, c: Pos2, r: f32, color: Color32) {
        let t = self.now as f32 * 5.0;
        let pts = (0..=22).map(|i| c + Vec2::angled(t + i as f32 / 22.0 * 4.6) * r).collect();
        p.line(pts, Stroke::new((r * 0.24).max(1.6), color));
        self.ctx.request_repaint();
    }
    /// Barras que se mueven junto a la canción que suena.
    pub fn bars(&self, p: &Painter, c: Pos2, playing: bool, color: Color32) {
        for i in 0..3 {
            let t = self.now as f32 * (5.2 + i as f32 * 1.3) + i as f32 * 1.9;
            let h = if playing { 4.0 + 8.0 * (0.5 + 0.5 * t.sin()) } else { 4.0 };
            let x = c.x + (i as f32 - 1.0) * 5.0;
            p.rect_filled(Rect::from_min_max(pos2(x - 1.5, c.y + 6.0 - h), pos2(x + 1.5, c.y + 6.0)), cr(1.5), color);
        }
        if playing {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
    pub fn field(&self, ui: &mut Ui, r: Rect, id: Id, v: &mut String, hint: &str, size: f32) -> Response {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let e = egui::TextEdit::singleline(v)
            .id(id)
            .font(font(F::Reg, size))
            .text_color(self.pal.fg)
            .hint_text(egui::RichText::new(hint).font(font(F::Reg, size)).color(self.pal.a(0.5)))
            .frame(egui::Frame::NONE)
            .desired_width(r.width());
        c.add(e)
    }

    /// Al dejar el ratón un momento encima, la canción se va preparando.
    pub fn hover_intent(&mut self, res: &Response, t: &Track) {
        if !res.hovered() {
            return;
        }
        if self.hover.0 != res.id {
            self.hover = (res.id, self.now, false);
            self.ctx.request_repaint_after(std::time::Duration::from_millis(230));
        } else if !self.hover.2 && self.now - self.hover.1 > 0.2 {
            self.hover.2 = true;
            engine::prefetch(t);
        }
    }
    pub fn is_current(&self, t: &Track) -> bool {
        self.snap.current().is_some_and(|c| c.id == t.id)
    }
    pub fn play(&mut self, list: &[Track], i: usize) {
        if self.is_current(&list[i]) {
            self.cmd(Cmd::Toggle);
        } else {
            self.act(Act::Play(list.to_vec(), i));
        }
    }
    pub fn open_menu(&mut self, res: &Response, t: &Track, list: Option<&str>) {
        let pos = self.ctx.pointer_latest_pos().unwrap_or(res.rect.center());
        self.menu = Some(Menu { track: t.clone(), list: list.map(Into::into), pos, at: self.now, pick: false });
    }

    // ---------------- filas de canciones ----------------

    /// Lista de canciones; solo dibuja las filas visibles.
    pub fn rows(&mut self, ui: &mut Ui, tracks: &[Track], numbered: bool, album: bool, list: Option<&str>) {
        const H: f32 = 56.0;
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, H * tracks.len() as f32), Sense::hover());
        let clip = ui.clip_rect();
        let a = ((clip.top() - area.top()) / H).floor().max(0.0) as usize;
        let b = (((clip.bottom() - area.top()) / H).ceil().max(0.0) as usize).min(tracks.len());
        let p = ui.painter().clone();
        let album = album && w > 720.0;
        for i in a..b {
            let t = &tracks[i];
            let r = Rect::from_min_size(pos2(area.left(), area.top() + i as f32 * H), vec2(w, H)).shrink2(vec2(0.0, 1.0));
            let id = ui.id().with(("row", i, &t.id));
            let res = ui.interact(r, id, Sense::click());
            self.hover_intent(&res, t);
            let over = res.contains_pointer() && self.menu.is_none();
            let h = self.anim(id, over, 0.12);
            let cur = self.is_current(t);
            if cur {
                p.rect_filled(r, cr(14.0), mix(self.pal.a(0.10), self.song, 0.18).gamma_multiply(0.9));
            } else if h > 0.0 {
                p.rect_filled(r, cr(14.0), self.pal.a(0.065 * h));
            }
            let cy = r.center().y;
            // número / estado / reproducir
            let nc = pos2(r.left() + 24.0, cy);
            let nb = self.hit(ui, Rect::from_center_size(nc, vec2(40.0, H - 8.0)), id.with("n"));
            if over {
                let i = if cur && self.snap.playing { ic::PAUSE } else { ic::PLAY };
                self.icon(&p, nc, i, 15.0, self.pal.fg, true);
            } else if cur && self.snap.loading {
                self.spinner(&p, nc, 7.0, self.pal.fg);
            } else if cur {
                self.bars(&p, nc, self.snap.playing, self.pal.fg);
            } else {
                self.text(&p, nc, Align2::CENTER_CENTER, &(i + 1).to_string(), F::Reg, 13.0, self.pal.a(0.5), 40.0);
            }
            let mut x = r.left() + 48.0;
            if !numbered {
                self.art(&p, Rect::from_min_size(pos2(x, cy - 20.0), Vec2::splat(40.0)), &t.cover_url, 8.0, 0.0, 1.0);
                x += 52.0;
            }
            let right = r.right() - 132.0;
            let tw = if album { (right - x) * 0.58 } else { right - x };
            let mut tx = x;
            if t.explicit {
                let e = Rect::from_min_size(pos2(x, cy + 2.5), Vec2::splat(14.0));
                p.rect_filled(e, cr(3.0), self.pal.a(0.22));
                self.text(&p, e.center(), Align2::CENTER_CENTER, "E", F::Bold, 9.0, self.pal.a(0.85), 14.0);
                tx += 20.0;
            }
            self.text(&p, pos2(x, cy - 1.0), Align2::LEFT_BOTTOM, &t.title, F::Semi, 14.2, self.pal.fg, tw - 16.0);
            let ar = self.link(ui, pos2(tx, cy + 0.5), &t.artists, 12.6, tw - 36.0, id.with("ar"), over);
            if ar && t.artist_id.is_some() {
                self.act(Act::Go(Route::Artist(t.artist_id.clone().unwrap(), t.artists.clone())));
            }
            if let Some(al) = t.album.as_ref().filter(|_| album) {
                let ax = x + tw;
                let y = cy - 8.5;
                if self.link(ui, pos2(ax, y), &al.title, 12.8, right - ax - 12.0, id.with("al"), over) {
                    self.act(Act::Go(Route::Album(al.id.clone())));
                }
            }
            let fav = self.favs.contains(&t.id);
            if fav || over {
                let hb = self.heart(ui, pos2(r.right() - 112.0, cy), 32.0, 16.0, fav, id.with("fav"));
                if hb {
                    self.act(Act::Fav(t.clone()));
                }
            }
            self.text(&p, pos2(r.right() - 50.0, cy), Align2::RIGHT_CENTER, &if t.duration_ms > 0.0 { fmt_time(t.duration_ms) } else { String::new() }, F::Reg, 12.8, self.pal.a(0.55), 60.0);
            let mut menu = res.secondary_clicked();
            if over {
                menu |= self.icon_btn(ui, pos2(r.right() - 24.0, cy), 32.0, ic::DOTS_THREE_VERTICAL, 18.0, false, false, "Más opciones", 1.0).clicked();
            }
            if menu {
                self.open_menu(&res, t, list);
            }
            if nb.clicked() {
                self.play(tracks, i);
            } else if res.double_clicked() {
                if self.set.double_click == "queue" {
                    self.act(Act::Enqueue(vec![t.clone()]));
                } else {
                    self.act(Act::Play(tracks.to_vec(), i));
                }
            }
        }
    }
    /// Texto que lleva a otra página (se subraya al pasar).
    #[allow(clippy::too_many_arguments)]
    pub fn link(&self, ui: &Ui, pos: Pos2, s: &str, size: f32, max_w: f32, id: Id, live: bool) -> bool {
        let p = ui.painter();
        let g = self.galley(p, s, F::Reg, size, Color32::PLACEHOLDER, max_w, 1);
        let r = Rect::from_min_size(pos, g.size());
        if !live {
            p.galley(pos, g, self.pal.a(0.6));
            return false;
        }
        let res = self.hit(ui, r, id);
        p.galley(pos, g, self.pal.a(if res.hovered() { 1.0 } else { 0.66 }));
        if res.hovered() {
            p.hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, self.pal.a(0.7)));
        }
        res.clicked()
    }
    /// Corazón con un saltito al marcarlo.
    pub fn heart(&self, ui: &Ui, c: Pos2, d: f32, size: f32, on: bool, id: Id) -> bool {
        let res = self.hit(ui, Rect::from_center_size(c, Vec2::splat(d)), id);
        let t = self.anim(id.with("on"), on, 0.32);
        let pop = 1.0 + 0.32 * (t * std::f32::consts::PI).sin();
        let col = if on { Color32::from_rgb(244, 130, 168) } else { self.pal.a(if res.hovered() { 1.0 } else { 0.62 }) };
        self.icon(ui.painter(), c, ic::HEART, size * pop, col, on);
        res.on_hover_text(if on { "Quitar de Me gusta" } else { "Me gusta" }).clicked()
    }

    // ---------------- tarjetas ----------------

    /// Tarjeta genérica. Devuelve (abrir, reproducir, respuesta).
    #[allow(clippy::too_many_arguments)]
    pub fn card(&mut self, ui: &Ui, r: Rect, id: Id, title: &str, sub: &str, round: bool, playable: bool, active: bool, art: impl FnOnce(&mut Self, &Painter, Rect, f32)) -> (bool, bool, Response) {
        let res = self.hit(ui, r, id);
        let over = res.contains_pointer() && self.menu.is_none();
        let h = self.anim(id, over, 0.2);
        let p = ui.painter();
        let side = r.width();
        let a = Rect::from_min_size(r.min - vec2(0.0, 3.0 * h), Vec2::splat(side));
        if h > 0.0 {
            let sh = RectShape::filled(a.translate(vec2(0.0, 7.0)).shrink(6.0), cr(18.0), Color32::from_black_alpha((90.0 * h) as u8)).with_blur_width(20.0);
            p.add(sh);
        }
        art(self, p, a, h);
        let mut play = false;
        if playable && (h > 0.0 || active) {
            let k = h.max(active as u8 as f32);
            let c = a.right_bottom() - vec2(27.0, 27.0 - 6.0 * (1.0 - k));
            let pr = self.hit(ui, Rect::from_center_size(c, Vec2::splat(42.0)), id.with("p"));
            let z = if pr.hovered() { 21.5 } else { 20.0 };
            p.circle_filled(c + vec2(0.0, 2.0), z + 2.0, Color32::from_black_alpha((70.0 * k) as u8));
            p.circle_filled(c, z, Color32::WHITE.gamma_multiply(k));
            let ink = Color32::from_gray(16).gamma_multiply(k);
            if active && self.snap.loading {
                self.spinner(p, c, 8.0, ink);
            } else {
                self.icon(p, c, if active && self.snap.playing { ic::PAUSE } else { ic::PLAY }, 17.0, ink, true);
            }
            play = pr.clicked();
        }
        let y = r.top() + side + 10.0;
        if round {
            let x = r.center().x;
            self.text(p, pos2(x, y), Align2::CENTER_TOP, title, F::Semi, 13.8, self.pal.fg, side);
            self.text(p, pos2(x, y + 19.0), Align2::CENTER_TOP, sub, F::Reg, 12.3, self.pal.a(0.58), side);
        } else {
            self.text(p, pos2(r.left() + 2.0, y), Align2::LEFT_TOP, title, F::Semi, 13.8, self.pal.fg, side - 4.0);
            self.text(p, pos2(r.left() + 2.0, y + 19.0), Align2::LEFT_TOP, sub, F::Reg, 12.3, self.pal.a(0.58), side - 4.0);
        }
        (res.clicked(), play, res)
    }
    pub fn track_card(&mut self, ui: &Ui, r: Rect, id: Id, tracks: &[Track], i: usize) {
        let t = &tracks[i];
        let cur = self.is_current(t);
        let (a, b, res) = self.card(ui, r, id, &t.title, &t.artists, false, true, cur, |c, p, q, h| c.art(p, q, &t.cover_url, 14.0, 0.05 * h, 1.0));
        self.hover_intent(&res, t);
        // Con el ratón encima asoma el botón de opciones (lista, cola, radio…).
        let mut menu = res.secondary_clicked();
        if res.contains_pointer() && self.menu.is_none() {
            let c = pos2(r.right() - 22.0, r.top() + 19.0);
            let m = self.hit(ui, Rect::from_center_size(c, Vec2::splat(32.0)), id.with("mas")).on_hover_text("Más opciones");
            ui.painter().circle_filled(c, 15.0, Color32::from_black_alpha(if m.hovered() { 210 } else { 150 }));
            self.icon(ui.painter(), c, ic::DOTS_THREE_VERTICAL, 17.0, Color32::WHITE, true);
            menu |= m.clicked();
        }
        if menu {
            self.open_menu(&res, t, None);
        } else if a || b {
            self.play(tracks, i);
        }
    }
    pub fn album_card(&mut self, ui: &Ui, r: Rect, id: Id, al: &Album) {
        let sub = match al.year {
            Some(y) => format!("{} · {y}", al.artist),
            None => al.artist.clone(),
        };
        let (a, b, _) = self.card(ui, r, id, &al.title, &sub, false, true, false, |c, p, q, h| c.art(p, q, &al.cover_url, 14.0, 0.05 * h, 1.0));
        if b {
            self.act(Act::PlayAlbum(al.id.clone()));
        } else if a {
            self.act(Act::Go(Route::Album(al.id.clone())));
        }
    }
    pub fn artist_card(&mut self, ui: &Ui, r: Rect, id: Id, ar: &Artist) {
        let u = ar.picture.clone().unwrap_or_default();
        let (a, _, _) = self.card(ui, r, id, &ar.name, "Artista", true, false, false, |c, p, q, h| c.art(p, q, &u, q.width() / 2.0, 0.05 * h, 1.0));
        if a {
            self.act(Act::Go(Route::Artist(ar.id.clone(), ar.name.clone())));
        }
    }

    // ---------------- estantes ----------------

    /// Fila horizontal con título y flechas. Si no se ve, solo reserva el sitio.
    #[allow(clippy::too_many_arguments)]
    pub fn shelf(&mut self, ui: &mut Ui, key: &str, title: &str, sub: &str, icon: &str, n: usize, cw: f32, ch: f32, mut f: impl FnMut(&mut Self, &Ui, Rect, usize)) {
        const GAP: f32 = 18.0;
        let head = if title.is_empty() { 0.0 } else { 54.0 };
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, head + ch + 26.0), Sense::hover());
        if !ui.is_rect_visible(r) {
            return;
        }
        let id = Id::new(("shelf", key));
        let p = ui.painter().clone();
        let body = Rect::from_min_max(pos2(r.left(), r.top() + head), pos2(r.right(), r.top() + head + ch));
        let max = (n as f32 * (cw + GAP) - GAP - w).max(0.0);
        let (mut cur, mut goal): (f32, f32) = self.ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        if head > 0.0 {
            let mut x = r.left();
            let y = r.top() + 20.0;
            if !icon.is_empty() {
                self.icon(&p, pos2(x + 11.0, y), icon, 20.0, self.pal.a(0.9), true);
                x += 32.0;
            }
            let right = r.right() - if max > 0.0 { 84.0 } else { 0.0 };
            if !sub.is_empty() {
                self.text(&p, pos2(x, y - 9.0), Align2::LEFT_CENTER, sub, F::Reg, 12.3, self.pal.a(0.56), right - x);
                self.text(&p, pos2(x, y + 9.0), Align2::LEFT_CENTER, title, F::Bold, 19.0, self.pal.fg, right - x);
            } else {
                self.text(&p, pos2(x, y), Align2::LEFT_CENTER, title, F::Bold, 19.0, self.pal.fg, right - x);
            }
            if max > 0.0 {
                let step = ((w / (cw + GAP)).floor() - 1.0).max(1.0) * (cw + GAP);
                for (k, i, dx, live) in [(0, ic::CARET_LEFT, -step, goal > 1.0), (1, ic::CARET_RIGHT, step, goal < max - 1.0)] {
                    let c = pos2(r.right() - 56.0 + k as f32 * 38.0, y);
                    p.circle_filled(c, 16.0, self.pal.a(0.07));
                    let b = self.icon_btn(ui, c, 32.0, i, 14.0, false, false, "", if live { 1.0 } else { 0.3 });
                    if b.clicked() && live {
                        goal = (goal + dx).clamp(0.0, max);
                    }
                }
            }
        }
        // Rueda horizontal, o Mayús + rueda.
        if max > 0.0 && ui.rect_contains_pointer(body) {
            let dx = ui.input(|i| i.smooth_scroll_delta().x);
            if dx != 0.0 {
                goal = (goal - dx).clamp(0.0, max);
                cur = goal;
            }
        }
        goal = goal.min(max);
        if (cur - goal).abs() > 0.5 && !self.set.reduce_motion {
            let dt = ui.input(|i| i.stable_dt).min(0.05);
            cur += (goal - cur) * (1.0 - (-11.0 * dt).exp());
            self.ctx.request_repaint();
        } else {
            cur = goal;
        }
        self.ctx.data_mut(|d| d.insert_temp(id, (cur, goal)));
        // Deja aire para la sombra y el alzado de las tarjetas.
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(id));
        c.set_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(pos2(r.left() - 18.0, body.top() - 10.0), pos2(f32::INFINITY, r.bottom()))));
        let a = (cur / (cw + GAP)).floor().max(0.0) as usize;
        for i in a..n {
            let x = body.left() + i as f32 * (cw + GAP) - cur;
            if x > ui.clip_rect().right() {
                break;
            }
            f(self, &c, Rect::from_min_size(pos2(x, body.top()), vec2(cw, ch)), i);
        }
    }
    /// Cuadrícula que se adapta al ancho (solo dibuja lo visible).
    pub fn grid(&mut self, ui: &mut Ui, n: usize, min_w: f32, extra_h: f32, mut f: impl FnMut(&mut Self, &Ui, Rect, usize)) {
        const GAP: f32 = 20.0;
        let w = ui.available_width();
        let cols = (((w + GAP) / (min_w + GAP)).floor() as usize).max(1);
        let cw = (w - GAP * (cols - 1) as f32) / cols as f32;
        let ch = cw + extra_h;
        let rows = n.div_ceil(cols);
        let (r, _) = ui.allocate_exact_size(vec2(w, rows as f32 * (ch + 16.0)), Sense::hover());
        for i in 0..n {
            let (c, y) = (i % cols, i / cols);
            let q = Rect::from_min_size(r.min + vec2(c as f32 * (cw + GAP), y as f32 * (ch + 16.0)), vec2(cw, ch));
            if ui.is_rect_visible(q) {
                f(self, ui, q, i);
            }
        }
    }
    pub fn heading(&self, ui: &mut Ui, s: &str) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        self.text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, s, F::Bold, 19.0, self.pal.fg, r.width());
    }
    pub fn empty(&self, ui: &mut Ui, icon: &str, s: &str) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
        self.icon(ui.painter(), r.center() - vec2(0.0, 22.0), icon, 34.0, self.pal.a(0.35), true);
        self.text(ui.painter(), r.center() + vec2(0.0, 18.0), Align2::CENTER_CENTER, s, F::Reg, 14.5, self.pal.a(0.62), r.width());
    }
}
