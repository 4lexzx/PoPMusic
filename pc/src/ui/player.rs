//! Reproductor flotante, cola y pantalla completa con la letra palabra por palabra.
use super::{Act, App, GAP, Job, PLAYER_H, Route, glass::Backdrop, w::*};
use crate::{
    engine::Cmd,
    lyrics::active_line,
    net,
    text::fmt_time,
    types::*,
};
use eframe::egui::{self, Align2, Color32, CursorIcon, Galley, Id, Order, Rect, Sense, Ui, Vec2, epaint::TextShape, pos2, vec2};
use std::sync::Arc;

/// Reproductor: una sola pieza de cristal que se va coloreando con la canción.
pub fn bar(app: &mut App, ctx: &egui::Context, r: Rect, k: f32) {
    let Some(t) = app.cx.snap.current().cloned() else { return };
    super::layer(ctx, "reproductor", Order::Middle, r, |ui| {
        let p = ui.painter().clone();
        let id = Id::new("avance");
        // Arrastrar sobre el panel mueve la canción.
        let seek = ui.interact(r, id, Sense::click_and_drag());
        let hold: Option<f32> = ctx.data(|d| d.get_temp(id));
        let at = |x: f32| ((x - r.left()) / r.width()).clamp(0.0, 1.0);
        let ghost = seek.dragged().then(|| seek.interact_pointer_pos().map(|p| at(p.x))).flatten();
        if let Some(g) = ghost {
            ctx.data_mut(|d| d.insert_temp(id, g));
        } else if seek.drag_stopped() {
            if let Some(g) = hold {
                app.cx.cmd(Cmd::Seek(g as f64 * app.cx.snap.dur));
            }
            ctx.data_mut(|d| d.remove::<f32>(id));
        } else if seek.clicked()
            && let Some(p) = seek.interact_pointer_pos()
        {
            // Un clic en el fondo lleva la canción a ese punto.
            app.cx.cmd(Cmd::Seek(at(p.x) as f64 * app.cx.snap.dur));
        }
        let mut s = app.cx.pane_style(24.0, k);
        s.progress = ghost.unwrap_or(app.cx.snap.progress());
        s.fill = lift(app.cx.song, app.cx.pal.dark);
        s.fill_a = if app.cx.pal.dark { 0.72 } else { 0.55 };
        // En pausa el líquido se queda quieto (la ola se aplana poco a poco).
        s.flow = if app.cx.set.reduce_motion { 0.0 } else { app.cx.anim(id.with("ola"), app.cx.snap.playing, 0.5) };
        s.time = (app.cx.now % 1000.0) as f32;
        app.cx.glass.pane(&p, r, s);

        let cy = r.center().y;
        let wide = r.width() > 760.0;
        // Canción.
        let a = Rect::from_min_size(pos2(r.left() + 12.0, cy - 27.0), Vec2::splat(54.0));
        let ar = app.cx.hit(ui, a, id.with("art"));
        let h = app.cx.anim(ar.id, ar.hovered(), 0.16);
        app.cx.art(&p, a, &t.cover_url, 13.0, 0.06 * h, k);
        if h > 0.0 {
            p.rect_filled(a, cr(13.0), Color32::from_black_alpha((120.0 * h) as u8));
            app.cx.icon(&p, a.center(), ic::CORNERS_OUT, 18.0, Color32::WHITE.gamma_multiply(h), false);
        }
        if ar.on_hover_text("Pantalla completa").clicked() {
            app.cx.act(Act::Full(true));
        }
        let x = a.right() + 14.0;
        let mid = r.center().x;
        let tw = (mid - 122.0 - x - 40.0).max(70.0);
        // Al cambiar de canción el texto entra con un fundido.
        let tk = fresh(app, "tit", &t.id);
        let fg = app.cx.pal.fg.gamma_multiply(tk * k);
        let tr = app.cx.text(&p, pos2(x + (1.0 - tk) * 8.0, cy - 1.0), Align2::LEFT_BOTTOM, &t.title, F::Semi, 14.4, fg, tw);
        let g = app.cx.link(ui, pos2(x + (1.0 - tk) * 8.0, cy + 1.0), &t.artists, 12.6, tw, id.with("artista"), true);
        if g && let Some(i) = &t.artist_id {
            app.cx.act(Act::Go(Route::Artist(i.clone(), t.artists.clone())));
        }
        let aw = app.cx.galley(&p, &t.artists, F::Reg, 12.6, fg, tw, 1).size().x;
        let hx = (tr.right().max(x + aw) + 24.0).max(x + 90.0).min(mid - 128.0);
        if app.cx.heart(ui, pos2(hx, cy), 34.0, 17.0, app.cx.favs.contains(&t.id), id.with("fav")) {
            app.cx.act(Act::Fav(t.clone()));
        }
        controls(app, ui, pos2(mid, cy), 1.0);
        // Derecha.
        let mut x = r.right() - 30.0;
        if app.cx.icon_btn(ui, pos2(x, cy), 36.0, ic::QUEUE, 18.0, false, app.queue_open, "Cola", 1.0).clicked() {
            app.cx.act(Act::Queue);
        }
        x -= 40.0;
        let more = app.cx.icon_btn(ui, pos2(x, cy), 36.0, ic::PLUS, 18.0, false, false, "Añadir a una lista o a la cola", 1.0);
        if more.clicked() {
            app.cx.open_menu(&more, &t, None);
        }
        x -= 40.0;
        if app.cx.icon_btn(ui, pos2(x, cy), 36.0, ic::MICROPHONE_STAGE, 18.0, false, false, "Letra (L)", 1.0).clicked() {
            app.cx.act(Act::Full(true));
        }
        x -= 40.0;
        if wide {
            volume(app, ui, pos2(x, cy), 86.0);
        }
    });
}

/// Versión viva del color de la canción para el avance: siempre saturada y con
/// una luz que deja leer el texto encima. Carátulas grises: azul violeta suave.
pub fn lift(c: Color32, dark: bool) -> Color32 {
    let mut h = egui::ecolor::Hsva::from(c);
    if h.s < 0.16 {
        (h.h, h.s) = (0.69, 0.55);
    }
    h.s = h.s.clamp(0.62, 0.88);
    h.v = if dark { 0.80 } else { 0.72 };
    let c = Color32::from(h);
    // Amarillos y cianes brillan más a igual valor: se igualan por luminancia.
    let l = (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0;
    let top = if dark { 0.56 } else { 0.72 };
    let c = if l > top { mix(Color32::BLACK, c, top / l) } else { c };
    if l < 0.36 && dark { mix(c, Color32::WHITE, (0.36 - l) * 0.9) } else { c }
}

/// 0→1 cada vez que cambia `key`.
fn fresh(app: &App, id: &str, key: &str) -> f32 {
    let id = Id::new(("nuevo", id));
    let now = app.cx.now;
    let at = app.cx.ctx.data_mut(|d| match d.get_temp::<(String, f64)>(id) {
        Some((k, t)) if k == key => t,
        _ => {
            d.insert_temp(id, (key.to_string(), now));
            now
        }
    });
    let k = ((now - at) / 0.32).clamp(0.0, 1.0) as f32;
    if k < 1.0 {
        app.cx.ctx.request_repaint();
    }
    1.0 - (1.0 - k).powi(3)
}

fn controls(app: &mut App, ui: &Ui, c: egui::Pos2, z: f32) {
    let s = &app.cx.snap;
    let (shuffle, repeat, playing, loading) = (s.shuffle, s.repeat, s.playing, s.loading);
    let b = |app: &App, dx: f32, d: f32, i: &str, size: f32, fill: bool, on: bool, tip: &str| app.cx.icon_btn(ui, c + vec2(dx * z, 0.0), d * z, i, size * z, fill, on, tip, 1.0).clicked();
    if b(app, -94.0, 34.0, ic::SHUFFLE, 17.0, false, shuffle, "Aleatorio") {
        app.cx.cmd(Cmd::Shuffle);
    }
    if b(app, -51.0, 38.0, ic::SKIP_BACK, 20.0, true, false, "Anterior (Ctrl+←)") {
        app.cx.cmd(Cmd::Prev);
    }
    if b(app, 51.0, 38.0, ic::SKIP_FORWARD, 20.0, true, false, "Siguiente (Ctrl+→)") {
        app.cx.cmd(Cmd::Next);
    }
    let (i, t) = match repeat {
        Repeat::Off => (ic::REPEAT, "Repetir"),
        Repeat::All => (ic::REPEAT, "Repitiendo la cola"),
        Repeat::One => (ic::REPEAT_ONCE, "Repitiendo la canción"),
    };
    if b(app, 94.0, 34.0, i, 17.0, false, repeat != Repeat::Off, t) {
        app.cx.cmd(Cmd::Repeat);
    }
    let res = app.cx.hit(ui, Rect::from_center_size(c, Vec2::splat(48.0 * z)), Id::new(("play", (z * 10.0) as i32)));
    let h = app.cx.anim(res.id, res.hovered(), 0.14);
    let rad = (23.0 + h - if res.is_pointer_button_down_on() { 2.0 } else { 0.0 }) * z;
    let p = ui.painter();
    p.circle_filled(c, rad, app.cx.pal.accent);
    if loading && playing {
        app.cx.spinner(p, c, 9.0 * z, app.cx.pal.on_accent);
    } else {
        app.cx.icon(p, c, if playing { ic::PAUSE } else { ic::PLAY }, 20.0 * z, app.cx.pal.on_accent, true);
    }
    if res.clicked() {
        app.cx.cmd(Cmd::Toggle);
    }
}

fn volume(app: &mut App, ui: &Ui, right: egui::Pos2, w: f32) {
    let v = app.cx.set.volume;
    let r = Rect::from_min_max(pos2(right.x - w, right.y - 6.0), pos2(right.x, right.y + 6.0));
    let set = |app: &mut App, v: f32| {
        let s = Settings { volume: v, ..app.cx.set.clone() };
        app.cx.act(Act::Set(Box::new(s)));
    };
    if let Some(n) = app.cx.slider(ui, r, Id::new(("vol", w as i32)), v, 1.0)
        && n != v
    {
        set(app, n);
    }
    let c = pos2(r.left() - 24.0, right.y);
    let b = app.cx.icon_btn(ui, c, 34.0, if v > 0.0 { ic::SPEAKER_HIGH } else { ic::SPEAKER_X }, 18.0, false, false, "Silenciar", 1.0);
    if b.clicked() {
        let id = Id::new("vol-antes");
        if v > 0.0 {
            app.cx.ctx.data_mut(|d| d.insert_temp(id, v));
        }
        let n = if v > 0.0 { 0.0 } else { app.cx.ctx.data(|d| d.get_temp(id)).unwrap_or(0.8) };
        set(app, n);
    }
    if ui.rect_contains_pointer(r.expand2(vec2(40.0, 24.0))) {
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        if d != 0.0 {
            set(app, (v + d / 900.0).clamp(0.0, 1.0));
        }
    }
}

/// Cola: panel de cristal a la derecha.
pub fn queue_panel(app: &mut App, ctx: &egui::Context, st: Rect) {
    let r = Rect::from_min_max(pos2(st.right() - GAP - 350.0, st.top() + 66.0), pos2(st.right() - GAP, st.bottom() - GAP * 2.0 - PLAYER_H));
    super::layer(ctx, "cola", Order::Middle, r, |ui| {
        ui.interact(r, Id::new("cola-fondo"), Sense::click_and_drag());
        app.cx.pane(ui.painter(), r, 22.0, 1.0);
        let snap = app.cx.snap.clone();
        app.cx.text(ui.painter(), r.min + vec2(20.0, 30.0), Align2::LEFT_CENTER, "Cola", F::Bold, 18.0, app.cx.pal.fg, 100.0);
        if app.cx.icon_btn(ui, pos2(r.right() - 26.0, r.top() + 30.0), 32.0, ic::X, 14.0, false, false, "Cerrar", 1.0).clicked() {
            app.cx.act(Act::Queue);
        }
        if snap.index + 1 < snap.tracks.len() && app.cx.icon_btn(ui, pos2(r.right() - 62.0, r.top() + 30.0), 32.0, ic::TRASH, 15.0, false, false, "Vaciar lo que sigue", 1.0).clicked() {
            app.cx.cmd(Cmd::ClearRest);
        }
        let body = Rect::from_min_max(r.min + vec2(10.0, 56.0), r.max - vec2(8.0, 10.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body));
        c.set_clip_rect(body);
        const H: f32 = 54.0;
        let mut area = egui::ScrollArea::vertical().id_salt("cola-lista").auto_shrink(false);
        // Al abrir o cambiar de canción, la actual queda arriba.
        let k = (snap.index, snap.tracks.len());
        let id = Id::new("cola-en");
        if ctx.data(|d| d.get_temp::<(usize, usize)>(id)).is_none_or(|x| x.0 != k.0) {
            area = area.vertical_scroll_offset((snap.index as f32 * H - H * 0.5).max(0.0));
        }
        ctx.data_mut(|d| d.insert_temp(id, k));
        area.show_rows(&mut c, H, snap.tracks.len(), |ui, rg| {
            for i in rg {
                let t = &snap.tracks[i];
                let (q, res) = ui.allocate_exact_size(vec2(ui.available_width() - 4.0, H), Sense::click());
                let q = q.shrink2(vec2(0.0, 1.5));
                let p = ui.painter().clone();
                let (cur, over) = (i == snap.index, res.contains_pointer());
                if cur || over {
                    let base = app.cx.pal.a(if cur { 0.12 } else { 0.07 });
                    p.rect_filled(q, cr(13.0), if cur { mix(base, app.cx.song, 0.25).gamma_multiply(0.85) } else { base });
                }
                let past = if i < snap.index { 0.5 } else { 1.0 };
                let a = Rect::from_min_size(q.min + vec2(6.0, 5.5), Vec2::splat(40.0));
                app.cx.art(&p, a, &t.cover_url, 9.0, 0.0, past);
                if cur {
                    p.rect_filled(a, cr(9.0), Color32::from_black_alpha(120));
                    app.cx.bars(&p, a.center(), snap.playing, Color32::WHITE);
                }
                let tw = q.width() - 60.0 - if over && !cur { 34.0 } else { 6.0 };
                app.cx.text(&p, pos2(a.right() + 11.0, q.center().y - 0.5), Align2::LEFT_BOTTOM, &t.title, F::Semi, 13.4, app.cx.pal.a(past), tw);
                app.cx.text(&p, pos2(a.right() + 11.0, q.center().y + 0.5), Align2::LEFT_TOP, &t.artists, F::Reg, 12.0, app.cx.pal.a(0.58 * past), tw);
                if over && !cur && app.cx.icon_btn(ui, pos2(q.right() - 20.0, q.center().y), 28.0, ic::X, 12.0, false, false, "Quitar", 1.0).clicked() {
                    app.cx.cmd(Cmd::Remove(i));
                } else if res.clicked() && !cur {
                    app.cx.cmd(Cmd::Jump(i));
                } else if res.secondary_clicked() {
                    app.cx.open_menu(&res, t, None);
                }
            }
        });
    });
}

// ---------------- letra ----------------

struct Word {
    pos: Vec2,
    g: Arc<Galley>,
    /// Letras sueltas y su posición (solo en los efectos que las mueven).
    letters: Vec<(f32, Arc<Galley>)>,
    /// Palabra de `line.words` (o toda la línea).
    i: usize,
    /// Parte de la palabra que cubre este trozo.
    a: f32,
    b: f32,
}
struct Row {
    y: f32,
    h: f32,
    words: Vec<Word>,
}
#[derive(Default)]
pub struct Lyrics {
    id: String,
    pub lines: Vec<LyricLine>,
    job: Option<Job<Vec<LyricLine>>>,
    rows: Vec<Row>,
    laid: (u32, u32, bool, bool, u32),
    offs: Vec<f32>,
    scroll: f32,
    free: f64,
    last: f64,
    fx_open: bool,
    /// Corrimiento que sale de escuchar la canción.
    tune: Option<Job<f64>>,
    tuned: bool,
}

const LEAD: f64 = 120.0;
const WORD_LEAD: f64 = 40.0;
const PAUSE: f64 = 3500.0;
pub const EFFECTS: &[(LyricsEffect, &str, &str)] = &[
    (LyricsEffect::Karaoke, "Karaoke", "Se rellena al cantarse"),
    (LyricsEffect::Glow, "Brillo", "Se enciende y resplandece"),
    (LyricsEffect::Bounce, "Rebote", "Cada palabra da un salto"),
    (LyricsEffect::Wave, "Ola", "Las letras ondulan"),
    (LyricsEffect::Neon, "Neón", "Luz del color de la canción"),
    (LyricsEffect::Zoom, "Zoom", "La palabra se acerca"),
    (LyricsEffect::Type, "Escribir", "Letra a letra, con cursor"),
    (LyricsEffect::Color, "Arcoíris", "Colores que fluyen"),
    (LyricsEffect::Sparks, "Chispas", "Suelta destellos al sonar"),
    (LyricsEffect::Drop, "Caída", "Las letras caen a su sitio"),
    (LyricsEffect::Fade, "Aparecer", "Surge poco a poco"),
    (LyricsEffect::Line, "Por línea", "La frase completa"),
];
/// Efectos que mueven cada letra por separado.
fn by_letter(e: LyricsEffect) -> bool {
    matches!(e, LyricsEffect::Wave | LyricsEffect::Type | LyricsEffect::Drop | LyricsEffect::Color)
}

impl Lyrics {
    fn layout(&mut self, cx: &Cx, p: &egui::Painter, w: f32) {
        let size = match cx.set.lyrics_size.as_str() {
            "m" => 27.0,
            "xl" => 44.0,
            _ => 34.0,
        };
        let by_word = cx.set.lyrics_effect != LyricsEffect::Line;
        let key = (w as u32, size as u32, by_word, by_letter(cx.set.lyrics_effect), (cx.ctx.pixels_per_point() * 100.0) as u32);
        if self.laid == key && self.rows.len() == self.lines.len() {
            return;
        }
        self.laid = key;
        self.rows.clear();
        let mut y = 0.0;
        for l in &self.lines {
            let whole;
            let words: &[LyricWord] = match &l.words {
                Some(v) if by_word && !v.is_empty() => v,
                _ => {
                    // Sin tiempos por palabra: se parte por espacios solo para ajustar el ancho.
                    whole = l.text.split_inclusive(' ').map(|s| LyricWord { t: l.time, d: None, text: s.into() }).collect::<Vec<_>>();
                    &whole
                }
            };
            let (mut x, mut yy) = (0.0, 0.0);
            let lh = size * 1.24;
            let mut out = vec![];
            for (i, wd) in words.iter().enumerate() {
                let parts: Vec<&str> = wd.text.split_inclusive(' ').collect();
                let total = wd.text.chars().count().max(1) as f32;
                let mut done = 0.0;
                for s in parts {
                    let g = p.layout_no_wrap(s.to_string(), font(F::Bold, size), Color32::PLACEHOLDER);
                    let vis = p.layout_no_wrap(s.trim_end().to_string(), font(F::Bold, size), Color32::PLACEHOLDER).size().x;
                    if x > 0.0 && x + vis > w {
                        (x, yy) = (0.0, yy + lh);
                    }
                    let n = s.chars().count() as f32;
                    let gw = g.size().x;
                    let letters = if key.3 {
                        let row = &g.rows[0];
                        row.glyphs.iter().filter(|c| !c.chr.is_whitespace()).map(|c| (row.pos.x + c.pos.x, p.layout_no_wrap(c.chr.to_string(), font(F::Bold, size), Color32::PLACEHOLDER))).collect()
                    } else {
                        vec![]
                    };
                    out.push(Word { pos: vec2(x, yy), g, letters, i, a: done / total, b: (done + n) / total });
                    done += n;
                    x += gw;
                }
            }
            let h = if l.text.is_empty() { size * 0.9 } else { yy + lh };
            self.rows.push(Row { y, h, words: out });
            y += h + size * 0.62;
        }
        self.offs = vec![0.0; self.rows.len()];
    }
}

/// Busca la letra de lo que suena (una vez por canción, con la duración del
/// audio real) y luego la pone a tiempo escuchando la propia canción.
pub fn tend(app: &mut App, ctx: &egui::Context) {
    let snap = &app.cx.snap;
    let Some(t) = snap.current() else { return };
    if app.ly.id != t.id {
        if !snap.loading && (app.full || (snap.playing && app.cx.pos > 3000.0)) {
            let (a, b, d) = (t.title.clone(), t.artists.clone(), if snap.dur > 0.0 { snap.dur } else { t.duration_ms });
            let v = crate::audio::video(t);
            app.ly = Lyrics { id: t.id.clone(), job: Some(Job::run(ctx, move || net::lyrics_for(&a, &b, d, &v))), ..Default::default() };
        } else if !app.ly.id.is_empty() {
            app.ly = Lyrics::default();
        }
        return;
    }
    if let Some(v) = app.ly.job.as_ref().and_then(|j| j.take()) {
        app.ly.job = None;
        app.ly.lines = v;
    }
    if app.ly.job.is_some() || app.ly.tuned || !app.ly.lines.iter().any(|l| l.time > 0.0) {
        return;
    }
    if let Some(by) = app.ly.tune.as_ref().and_then(|j| j.take()) {
        (app.ly.tune, app.ly.tuned) = (None, true);
        crate::onset::shift(&mut app.ly.lines, by);
    } else if app.ly.tune.is_none()
        && let Some(audio) = snap.audio.clone()
    {
        let lines = app.ly.lines.clone();
        // El mismo vídeo con la misma letra ya se escuchó otro día.
        let key = format!("{}|{}|{}", crate::audio::video(t), lines.len(), lines.iter().map(|l| l.time.max(0.0)).sum::<f64>());
        app.ly.tune = Some(Job::run(ctx, move || {
            #[cfg(windows)]
            crate::win::lazy(true);
            static KNOWN: std::sync::Mutex<()> = std::sync::Mutex::new(());
            type Seen = std::collections::BTreeMap<String, f64>;
            let seen = || crate::store::load::<Seen>("letra-tiempos.json").unwrap_or_default();
            if let Some(by) = seen().get(&key) {
                return *by;
            }
            let Some(ear) = audio.hear() else { return 0.0 };
            let by = ear.offset(&lines).unwrap_or(0.0);
            let _g = KNOWN.lock();
            let mut all = seen();
            if all.len() > 3000 {
                all.clear();
            }
            all.insert(key, by);
            crate::store::save("letra-tiempos.json", &all);
            by
        }));
    }
}

pub fn full(app: &mut App, ctx: &egui::Context, all: Rect, k: f32, back: (Arc<Backdrop>, Arc<Backdrop>, f32)) {
    let Some(t) = app.cx.snap.current().cloned() else { return };
    let loading = app.ly.job.is_some() || app.ly.id != t.id;
    let old = app.cx.pal;
    // Sobre la carátula siempre va en oscuro: el texto se lee con cualquier tema.
    if !old.dark {
        app.cx.pal = Pal { dark: true, fg: Color32::WHITE, bg: Color32::BLACK, accent: Color32::WHITE, on_accent: Color32::from_gray(18) };
    }
    super::layer(ctx, "completa", Order::Foreground, all, |ui| {
        ui.interact(all, Id::new("completa-fondo"), Sense::click_and_drag());
        super::drag_zone(ui, ctx, Rect::from_min_size(all.min, vec2(all.width(), 64.0)), app.maximized);
        let p = ui.painter().clone();
        app.cx.glass.background(&p, all, back.0, back.1, back.2, Color32::BLACK, false, app.cx.set.backdrop.max(0.55) * 1.12, k);
        ui.multiply_opacity(k);
        let p = ui.painter().clone();
        let synced = app.ly.lines.iter().any(|l| l.time >= 0.0);
        let has = !app.ly.lines.is_empty();
        // Cabecera.
        let y = all.top() + 36.0;
        let b = Rect::from_center_size(pos2(all.left() + 42.0, y), Vec2::splat(42.0));
        app.cx.pane(&p, b, 21.0, k);
        if app.cx.icon_btn(ui, b.center(), 38.0, ic::CARET_DOWN, 17.0, false, false, "Cerrar (Esc)", k).clicked() {
            app.cx.act(Act::Full(false));
        }
        let narrow = all.width() < 860.0;
        let s = ctx.animate_value_with_time(Id::new("con-letra"), if has || loading { 1.0 } else { 0.0 }, 0.3);
        let lw = if narrow { 300.0 } else { (all.width() * 0.40).clamp(340.0, 560.0) };
        let left = egui::lerp(all.center().x - lw / 2.0..=all.left() + (all.width() * 0.055).max(26.0), s);
        let art = lw.min(all.height() - 330.0).max(140.0);
        left_side(app, ui, Rect::from_min_size(pos2(left, all.center().y - (art + 210.0) / 2.0 + 14.0), vec2(lw, art + 210.0)), art, &t, k * (1.0 - (1.0 - k) * 0.5));
        if s > 0.02 {
            let x = all.left() + (all.width() * 0.055).max(26.0) + lw + all.width() * 0.055;
            let r = Rect::from_min_max(pos2(x, all.top()), pos2(all.right() - (all.width() * 0.045).max(20.0), all.bottom()));
            if loading {
                app.cx.spinner(&p, pos2(r.center().x, all.center().y), 15.0, app.cx.pal.a(0.7));
            } else if has {
                lyric_view(app, ui, r, synced, k * s);
            }
        }
        if synced {
            effects(app, ui, ctx, pos2(b.right() + 12.0, y), k);
        }
    });
    app.cx.pal = old;
}

fn left_side(app: &mut App, ui: &Ui, r: Rect, side: f32, t: &Track, k: f32) {
    let p = ui.painter();
    let c = r.center().x;
    // La carátula respira: algo menor en pausa.
    let z = app.cx.anim(Id::new("respira"), app.cx.snap.playing, 0.4);
    let a = Rect::from_center_size(pos2(c, r.top() + side / 2.0), Vec2::splat(side * (0.94 + 0.06 * z)));
    p.add(egui::epaint::RectShape::filled(a.translate(vec2(0.0, 18.0)).shrink(14.0), cr(22.0), Color32::from_black_alpha((150.0 * k) as u8)).with_blur_width(48.0));
    let fk = fresh(app, "arte", &t.id);
    app.cx.art(p, a, &t.cover_url, 24.0, 0.05 * (1.0 - fk), 1.0);
    let mut y = r.top() + side + 26.0;
    let (l, rr) = (c - side.max(300.0) / 2.0, c + side.max(300.0) / 2.0);
    let w = rr - l;
    app.cx.text(p, pos2(l, y), Align2::LEFT_TOP, &t.title, F::Bold, 25.0, app.cx.pal.fg, w - 92.0);
    if app.cx.link(ui, pos2(l, y + 34.0), &t.artists, 15.0, w - 92.0, Id::new("fp-art"), true)
        && let Some(i) = &t.artist_id
    {
        app.cx.act(Act::Go(Route::Artist(i.clone(), t.artists.clone())));
    }
    if app.cx.heart(ui, pos2(rr - 18.0, y + 26.0), 40.0, 23.0, app.cx.favs.contains(&t.id), Id::new("fp-fav")) {
        app.cx.act(Act::Fav(t.clone()));
    }
    let more = app.cx.icon_btn(ui, pos2(rr - 60.0, y + 26.0), 40.0, ic::PLUS, 22.0, false, false, "Añadir a una lista o a la cola", 1.0);
    if more.clicked() {
        app.cx.open_menu(&more, t, None);
    }
    y += 78.0;
    let id = Id::new("fp-avance");
    let hold: Option<f32> = app.cx.ctx.data(|d| d.get_temp(id));
    let v = hold.unwrap_or(app.cx.snap.progress());
    let bar = Rect::from_min_max(pos2(l, y - 5.0), pos2(rr, y + 5.0));
    if let Some(n) = app.cx.slider(ui, bar, id.with("s"), v, 1.0) {
        app.cx.ctx.data_mut(|d| d.insert_temp(id, n));
    } else if let Some(n) = hold {
        app.cx.cmd(Cmd::Seek(n as f64 * app.cx.snap.dur));
        app.cx.ctx.data_mut(|d| d.remove::<f32>(id));
    }
    let pos = v as f64 * app.cx.snap.dur;
    app.cx.text(p, pos2(l, y + 12.0), Align2::LEFT_TOP, &fmt_time(pos), F::Reg, 12.5, app.cx.pal.a(0.65), 80.0);
    app.cx.text(p, pos2(rr, y + 12.0), Align2::RIGHT_TOP, &format!("-{}", fmt_time(app.cx.snap.dur - pos)), F::Reg, 12.5, app.cx.pal.a(0.65), 80.0);
    controls(app, ui, pos2(c, y + 62.0), 1.22);
    volume(app, ui, pos2(c + 96.0, y + 116.0), 170.0);
}

fn dots(cx: &Cx, p: &egui::Painter, at: egui::Pos2, f: f32, k: f32) {
    for i in 0..3 {
        let on = (f * 3.0 - i as f32).clamp(0.0, 1.0);
        let b = 1.0 + 0.14 * (cx.now as f32 * 3.0 - i as f32 * 0.5).sin();
        p.circle_filled(at + vec2(10.0 + i as f32 * 24.0, 0.0), 6.5 * b, cx.pal.fg.gamma_multiply((0.25 + 0.75 * on) * k));
    }
}

fn lyric_view(app: &mut App, ui: &Ui, r: Rect, synced: bool, k: f32) {
    let mut ly = std::mem::take(&mut app.ly);
    let cx = &mut app.cx;
    let p = ui.painter().with_clip_rect(r.expand2(vec2(20.0, 0.0)).intersect(ui.clip_rect()));
    ly.layout(cx, &p, r.width() - 10.0);
    let pos = cx.pos + cx.set.lyrics_offset;
    let now = cx.now;
    let act = if synced { active_line(&ly.lines, pos + LEAD) } else { -1 };
    let line = |i: i32| usize::try_from(i).ok().and_then(|i| ly.lines.get(i));
    let next = line(act + 1).map(|l| l.time);
    // Silencio largo tras la frase (o antes de la primera): puntos que respiran.
    let gap = match (line(act), next) {
        (Some(l), Some(n)) => l.end.filter(|e| n - e > PAUSE && pos > e + 400.0).map(|e| ((pos - e) / (n - e)) as f32),
        (None, Some(n)) if synced && n > 2500.0 => Some((pos / n) as f32),
        _ => None,
    };
    let anchor = r.top() + r.height() * 0.36;
    let total = ly.rows.last().map(|q| q.y + q.h).unwrap_or(0.0);
    // Rueda: se explora la letra a mano y al rato vuelve sola.
    if ui.rect_contains_pointer(r) {
        let d = ui.input(|i| i.smooth_scroll_delta().y);
        if d != 0.0 {
            ly.scroll = (ly.scroll - d).clamp(0.0, total);
            ly.offs.iter_mut().for_each(|o| *o = -ly.scroll);
            ly.free = now + 2.5;
        }
    }
    if synced && now > ly.free {
        let i = act.max(0) as usize;
        ly.scroll = ly.rows[i].y + if gap.is_some() && act >= 0 { ly.rows[i].h * 0.7 } else { 0.0 };
    }
    let jump = (pos - ly.last).abs() > 1500.0 || cx.set.reduce_motion;
    ly.last = pos;
    let dt = ui.input(|i| i.stable_dt).min(0.05);
    let mut seek = None;
    let fx = cx.set.lyrics_effect;
    let base = |d: i32| -> f32 {
        if !synced {
            return 0.92;
        }
        let far = if cx.set.lyrics_blur { (0.42 - 0.075 * (d.abs() - 1) as f32).max(0.10) } else { 0.36 };
        if d < 0 { far * 0.8 } else { far }
    };
    for (i, row) in ly.rows.iter().enumerate() {
        let d = i as i32 - act;
        // Cada línea persigue su sitio con un pequeño retraso: efecto de ola.
        let rate = 10.5 / (1.0 + 0.20 * d.clamp(0, 7) as f32);
        let o = &mut ly.offs[i];
        *o = if jump || !synced || *o == 0.0 { -ly.scroll } else { *o + (-ly.scroll - *o) * (1.0 - (-rate * dt).exp()) };
        let y = anchor + row.y + *o;
        if y + row.h < r.top() - 20.0 || y > r.bottom() + 20.0 {
            continue;
        }
        let l = &ly.lines[i];
        let q = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), row.h));
        if l.text.is_empty() {
            if d == 0 {
                let e = next.unwrap_or(l.time + 4000.0);
                dots(cx, &p, pos2(r.left(), q.center().y), ((pos - l.time) / (e - l.time).max(1.0)) as f32, k);
            }
            continue;
        }
        let id = Id::new(("letra", i));
        let res = synced.then(|| ui.interact(q.expand2(vec2(12.0, 6.0)), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand));
        let hov = res.as_ref().map(|x| cx.anim(id, x.hovered(), 0.15)).unwrap_or(0.0);
        if hov > 0.0 {
            p.rect_filled(q.expand2(vec2(14.0, 6.0)), cr(16.0), cx.pal.a(0.07 * hov * k));
        }
        if res.is_some_and(|x| x.clicked()) {
            seek = Some((l.time - cx.set.lyrics_offset).max(0.0));
        }
        let live = cx.ctx.animate_bool_with_time(id.with("viva"), d == 0 && gap.is_none(), 0.22);
        let dim = base(d).max(0.3 * hov + 0.2 * hov);
        let words = l.words.as_deref().unwrap_or(&[]);
        for w in &row.words {
            let at = q.min + w.pos;
            let paint = |off: Vec2, col: Color32, clip: Option<Rect>| {
                let s = TextShape::new(at + off, w.g.clone(), col).with_override_text_color(col);
                match clip {
                    Some(c) => p.with_clip_rect(c.intersect(p.clip_rect())).add(s),
                    None => p.add(s),
                };
            };
            // Arriba y abajo la letra se desvanece en vez de cortarse.
            let edge = ((at.y - r.top() - 26.0) / (r.height() * 0.13)).min((r.bottom() - at.y - w.g.size().y) / (r.height() * 0.2)).clamp(0.0, 1.0);
            if edge <= 0.0 {
                continue;
            }
            let white = |a: f32| cx.pal.fg.gamma_multiply(a * k * edge);
            if live <= 0.001 || fx == LyricsEffect::Line || words.is_empty() {
                paint(Vec2::ZERO, white(dim + (1.0 - dim) * live), None);
                continue;
            }
            let Some(wd) = words.get(w.i) else { continue };
            let f = ((pos + WORD_LEAD - wd.t) / wd.d.unwrap_or(300.0).max(1.0)).clamp(0.0, 1.0) as f32;
            // Parte cantada de este trozo.
            let g = if w.b > w.a { ((f - w.a) / (w.b - w.a)).clamp(0.0, 1.0) } else { f };
            let rest = dim.max(0.34 * live);
            let tone = lift(cx.song, true);
            let n = w.letters.len().max(1) as f32;
            let time = now as f32;
            let letter = |j: usize, off: Vec2, col: Color32| {
                let (x, g) = &w.letters[j];
                p.add(TextShape::new(at + vec2(*x, 0.0) + off, g.clone(), col).with_override_text_color(col));
            };
            // Halo: la misma palabra repetida alrededor, muy tenue.
            let halo = |rad: f32, col: Color32| {
                for q in 0..8 {
                    paint(Vec2::angled(q as f32 * std::f32::consts::FRAC_PI_4) * rad, col, None);
                }
            };
            let singing = f > 0.0 && f < 1.0;
            match fx {
                LyricsEffect::Wave => {
                    for j in 0..w.letters.len() {
                        let e = (g * n - j as f32).clamp(0.0, 1.0);
                        // La ola pasa por la letra que suena y se calma detrás.
                        let near = (-((g * n - j as f32 - 0.5) / 2.2).powi(2)).exp() * if singing { 1.0 } else { 0.0 };
                        let calm = 0.022 * (time * 3.4 - (at.x + w.letters[j].0) * 0.022).sin() * e;
                        letter(j, vec2(0.0, -(near * 0.17 + calm) * w.g.size().y * live), white(rest + (1.0 - rest) * e * live));
                    }
                }
                LyricsEffect::Neon => {
                    paint(Vec2::ZERO, white(rest * (1.0 - 0.4 * live)), None);
                    if g > 0.0 {
                        let e = g.sqrt() * live;
                        // Un parpadeo corto al encender, como un tubo de verdad.
                        let flick = if singing && f < 0.35 { 0.72 + 0.28 * (time * 46.0).sin() } else { 1.0 };
                        let c = |a: f32| tone.gamma_multiply(a * e * flick * k * edge);
                        halo(7.0, c(0.10));
                        halo(3.6, c(0.17));
                        halo(1.6, c(0.26));
                        paint(Vec2::ZERO, mix(tone, Color32::WHITE, 0.72).gamma_multiply(e * flick * k * edge), None);
                    }
                }
                LyricsEffect::Zoom => {
                    let b = if singing { (std::f32::consts::PI * f.powf(0.6)).sin() } else { 0.0 };
                    let z = 1.0 + 0.17 * b * live;
                    let col = white(rest + (1.0 - rest) * (g * 4.0).min(1.0) * live);
                    let s = w.g.size();
                    let c = at + vec2(s.x * 0.5, s.y * 0.62);
                    let mut sh = egui::Shape::Text(TextShape::new(at, w.g.clone(), col).with_override_text_color(col));
                    if z > 1.001 {
                        sh.transform(egui::emath::TSTransform::new(c.to_vec2() * (1.0 - z), z));
                    }
                    p.add(sh);
                }
                LyricsEffect::Type => {
                    let at_n = g * n;
                    for j in 0..w.letters.len() {
                        let on = at_n > j as f32;
                        let a = if d == 0 { if on { 1.0 } else { 0.10 } } else { dim };
                        letter(j, Vec2::ZERO, white(a * live + dim * (1.0 - live)));
                    }
                    if singing && g > 0.0 && g < 1.0 {
                        let j = (at_n as usize).min(w.letters.len().saturating_sub(1));
                        if let Some((x, lg)) = w.letters.get(j) {
                            let (x, h) = (at.x + x + lg.size().x * at_n.fract() + 2.0, w.g.size().y);
                            p.rect_filled(Rect::from_min_max(pos2(x, at.y + h * 0.16), pos2(x + 3.0, at.y + h * 0.9)), cr(1.5), tone.gamma_multiply(live * k * edge));
                        }
                    }
                }
                LyricsEffect::Color => {
                    for j in 0..w.letters.len() {
                        let e = (g * n - j as f32).clamp(0.0, 1.0) * live;
                        let hue = ((at.x + w.letters[j].0) * 0.0011 + at.y * 0.0006 - time * 0.11).rem_euclid(1.0);
                        let c = Color32::from(egui::ecolor::Hsva::new(hue, 0.74, 1.0, 1.0));
                        letter(j, Vec2::ZERO, mix(cx.pal.fg.gamma_multiply(rest), c, e).gamma_multiply(k * edge));
                    }
                }
                LyricsEffect::Sparks => {
                    paint(Vec2::ZERO, white(rest + (1.0 - rest) * g.sqrt() * live), None);
                    // Cada chispa nace donde va la voz, sube, se abre y se apaga.
                    let dur = wd.d.unwrap_or(300.0);
                    let since = (pos + WORD_LEAD - wd.t) as f32 / 1000.0;
                    let count = ((dur / 32.0) as usize).clamp(9, 40);
                    if since > 0.0 && since < dur as f32 / 1000.0 + 0.8 {
                        for q in 0..count {
                            let r = |m: f32| ((q as f32 * 12.9898 + m * 78.233 + wd.t as f32 * 0.013).sin() * 43758.547).fract().abs();
                            let u = q as f32 / count as f32;
                            if u < w.a || u >= w.b {
                                continue;
                            }
                            let age = (since - u * dur as f32 / 1000.0) / (0.45 + 0.35 * r(1.0));
                            if !(0.0..1.0).contains(&age) {
                                continue;
                            }
                            let s = w.g.size();
                            let x = at.x + s.x * (u - w.a) / (w.b - w.a).max(0.01) + (r(2.0) - 0.5) * 46.0 * age;
                            let y = at.y + s.y * (0.35 + 0.3 * r(3.0)) - s.y * (0.6 + 0.9 * r(4.0)) * age + 14.0 * age * age;
                            let a = (1.0 - age) * live * k * edge;
                            let c = mix(tone, Color32::WHITE, 0.3 + 0.6 * r(5.0));
                            let z = (2.0 + 2.8 * r(6.0)) * (1.0 - 0.5 * age);
                            p.circle_filled(pos2(x, y), z * 2.6, c.gamma_multiply(0.22 * a));
                            p.circle_filled(pos2(x, y), z, c.gamma_multiply(a));
                        }
                    }
                }
                LyricsEffect::Drop => {
                    for j in 0..w.letters.len() {
                        let e = ((g * (n + 1.5) - j as f32) / 2.5).clamp(0.0, 1.0);
                        // Cae, se pasa un poco y se asienta.
                        let t = e - 1.0;
                        let y = 1.0 + 2.7 * t * t * t + 1.7 * t * t;
                        let a = if d == 0 { (e * 2.2).min(1.0) } else { dim };
                        let low = if d == 0 { 0.07 } else { 0.0 };
                        if low > 0.0 && e < 1.0 {
                            letter(j, Vec2::ZERO, white(low * live));
                        }
                        letter(j, vec2(0.0, -(1.0 - y) * w.g.size().y * 0.55 * live), white(a * live + dim * (1.0 - live)));
                    }
                }
                LyricsEffect::Glow => {
                    if g > 0.0 {
                        // Cuanto más se sostiene la nota, más brilla.
                        let hold = (wd.d.unwrap_or(300.0) / 900.0).clamp(0.35, 1.0) as f32;
                        let pulse = (f * std::f32::consts::PI).sin().max(0.12) * hold * live;
                        for n in 0..8 {
                            let v = Vec2::angled(n as f32 * std::f32::consts::FRAC_PI_4) * (2.0 + 3.5 * pulse);
                            paint(v, white(0.075 * pulse), None);
                        }
                    }
                    paint(Vec2::ZERO, white(rest + (1.0 - rest) * g.sqrt() * live), None);
                }
                LyricsEffect::Bounce => {
                    let b = if f > 0.0 && f < 1.0 { (std::f32::consts::PI * (f / 0.7).min(1.0)).sin() } else { 0.0 };
                    paint(vec2(0.0, -b * w.g.size().y * 0.13 * live), white(rest + (1.0 - rest) * (g * 3.0).min(1.0) * live), None);
                }
                LyricsEffect::Fade => {
                    let e = 1.0 - (1.0 - g).powi(2);
                    let a = if d == 0 { 0.06 + 0.94 * e } else { dim };
                    paint(vec2(0.0, (1.0 - e) * 7.0 * live), white(a * live + dim * (1.0 - live)), None);
                }
                _ => {
                    paint(Vec2::ZERO, white(rest), None);
                    if g > 0.0 {
                        let s = w.g.size();
                        // El relleno acaba en un borde suave de tres pasos.
                        for (n, a) in [(0.0, 0.5), (5.0, 0.35), (10.0, 1.0)] {
                            let x = (at.x + s.x * g + 5.0 - n).min(at.x + s.x + 2.0);
                            let c = Rect::from_min_max(at - vec2(4.0, 10.0), pos2(x, at.y + s.y + 10.0));
                            paint(Vec2::ZERO, white(a * live * if n < 10.0 { 0.55 } else { 1.0 }), Some(c));
                        }
                    }
                }
            }
        }
    }
    if let Some(f) = gap {
        let y = if act < 0 { anchor + ly.offs[0] - 34.0 } else { let i = act as usize; anchor + ly.rows[i].y + ly.offs[i] + ly.rows[i].h + 10.0 };
        dots(cx, &p, pos2(r.left(), y), f.clamp(0.0, 1.0), k);
    }
    if let Some(ms) = seek {
        ly.free = 0.0;
        cx.cmd(Cmd::Seek(ms));
    }
    if cx.snap.playing || (ly.offs.iter().any(|o| (*o + ly.scroll).abs() > 0.5)) {
        cx.ctx.request_repaint();
    }
    app.ly = ly;
}

/// Selector de efecto y ajuste de sincronización.
fn effects(app: &mut App, ui: &mut Ui, ctx: &egui::Context, at: egui::Pos2, k: f32) {
    let cur = EFFECTS.iter().position(|e| e.0 == app.cx.set.lyrics_effect).unwrap_or(0);
    let p = ui.painter().clone();
    let r = Rect::from_min_size(at - vec2(0.0, 20.0), vec2(142.0, 40.0));
    app.cx.pane(&p, r, 20.0, k);
    let res = app.cx.hit(ui, r, Id::new("fx"));
    let ink = app.cx.pal.a(if res.hovered() { 1.0 } else { 0.85 });
    app.cx.icon(&p, pos2(r.left() + 21.0, at.y), ic::SPARKLE, 15.0, ink, true);
    app.cx.text(&p, pos2(r.left() + 36.0, at.y), Align2::LEFT_CENTER, EFFECTS[cur].1, F::Semi, 13.4, ink, 80.0);
    app.cx.icon(&p, pos2(r.right() - 18.0, at.y), ic::CARET_DOWN, 12.0, ink, false);
    let was = app.ly.fx_open;
    if res.clicked() {
        app.ly.fx_open = !was;
    }
    let o = Rect::from_min_size(pos2(r.right() + 10.0, r.top()), vec2(138.0, 40.0));
    app.cx.pane(&p, o, 20.0, k);
    let off = app.cx.set.lyrics_offset;
    app.cx.text(&p, o.center(), Align2::CENTER_CENTER, &format!("{:+.2} s", off / 1000.0), F::Semi, 13.0, app.cx.pal.a(0.85), 80.0);
    for (x, i, d, tip) in [(20.0, ic::MINUS, -250.0, "Atrasar la letra"), (118.0, ic::PLUS, 250.0, "Adelantar la letra")] {
        if app.cx.icon_btn(ui, pos2(o.left() + x, at.y), 30.0, i, 12.0, false, false, tip, k).clicked() {
            let s = Settings { lyrics_offset: (off + d).clamp(-10_000.0, 10_000.0), ..app.cx.set.clone() };
            app.cx.act(Act::Set(Box::new(s)));
        }
    }
    let a = app.cx.anim(Id::new("fx-menu"), app.ly.fx_open, 0.16);
    if a <= 0.0 {
        return;
    }
    let m = Rect::from_min_size(pos2(r.left(), r.bottom() + 8.0 - (1.0 - a) * 8.0), vec2(446.0, EFFECTS.len().div_ceil(2) as f32 * 52.0 + 12.0));
    super::layer(ctx, "fx-lista", Order::Tooltip, m, |ui| {
        let p = ui.painter().clone();
        app.cx.pane(&p, m, 20.0, a);
        ui.multiply_opacity(a);
        for (i, (fx, name, hint)) in EFFECTS.iter().enumerate() {
            let q = Rect::from_min_size(m.min + vec2(6.0 + (i % 2) as f32 * 217.0, 6.0 + (i / 2) as f32 * 52.0), vec2(215.0, 50.0));
            let res = app.cx.hit(ui, q, Id::new(("fx", i)));
            if res.hovered() || i == cur {
                ui.painter().rect_filled(q, cr(15.0), app.cx.pal.a(if i == cur { 0.14 } else { 0.08 }));
            }
            app.cx.text(ui.painter(), q.left_center() + vec2(16.0, -1.0), Align2::LEFT_BOTTOM, name, F::Semi, 14.0, app.cx.pal.fg, 160.0);
            app.cx.text(ui.painter(), q.left_center() + vec2(16.0, 1.0), Align2::LEFT_TOP, hint, F::Reg, 12.0, app.cx.pal.a(0.6), 185.0);
            if i == cur {
                app.cx.icon(ui.painter(), q.right_center() - vec2(20.0, 0.0), ic::CHECK, 15.0, app.cx.pal.fg, false);
            }
            if res.clicked() {
                let s = Settings { lyrics_effect: *fx, ..app.cx.set.clone() };
                app.cx.act(Act::Set(Box::new(s)));
                app.ly.fx_open = false;
            }
        }
    });
    if was && ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_latest_pos().is_some_and(|q| !m.contains(q) && !r.contains(q)) {
        app.ly.fx_open = false;
    }
}
