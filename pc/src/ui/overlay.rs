//! Píldora flotante: segunda ventana, siempre encima, con la canción y sus
//! controles. Habla directo con el reproductor, así responde al instante.
use super::{Act, w::*};
use crate::{
    engine::{Cmd, Handle, Snap},
    types::Track,
};
use eframe::egui::{self, Align2, Color32, Context, Id, Rect, Sense, Stroke, StrokeKind, TextureId, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

const TITLE: &str = "PoP Music · superposición";
const SIZE: Vec2 = vec2(367.0, 58.0);
const ROW: f32 = 34.0;

#[derive(Default)]
struct State {
    shown: bool,
    art: Option<TextureId>,
    liked: bool,
    song: Color32,
    /// Dibujos hechos desde que se pidió mostrarla.
    fresh: u8,
    /// Desplegado con la cola y las listas.
    menu: bool,
    lists: Vec<(String, String)>,
    /// Aviso corto en lugar del artista y hasta cuándo.
    note: Option<(String, f64)>,
    acts: Vec<Cmd2>,
}
enum Cmd2 {
    Like(Track),
    Queue(Track),
    Add(String, Track),
    New(Track),
    Open,
    Hide,
}
pub struct Overlay {
    st: Arc<Mutex<State>>,
    eng: Handle,
    shown: bool,
    /// La mostró el atajo (no se esconde al volver a la app).
    manual: bool,
    mini: bool,
    born: bool,
    /// Última vez que se tocó algo en la app.
    touched: f64,
    hooked: bool,
    #[cfg(windows)]
    _keys: Option<global_hotkey::GlobalHotKeyManager>,
    toggled: Arc<Mutex<bool>>,
}
pub fn id() -> ViewportId {
    ViewportId::from_hash_of("superposicion")
}

impl Overlay {
    pub fn new(ctx: &Context, eng: Handle) -> Self {
        let toggled = Arc::new(Mutex::new(false));
        #[cfg(windows)]
        let keys = {
            use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::*};
            let m = GlobalHotKeyManager::new().ok();
            if let Some(m) = &m {
                let _ = m.register(HotKey::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyO));
            }
            let (t, c) = (toggled.clone(), ctx.clone());
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state() == HotKeyState::Pressed {
                    *t.lock().unwrap() = true;
                    c.request_repaint();
                }
            }));
            m
        };
        Self {
            st: Default::default(),
            eng,
            shown: false,
            manual: false,
            mini: false,
            born: false,
            touched: 0.0,
            hooked: false,
            #[cfg(windows)]
            _keys: keys,
            toggled,
        }
    }

    fn set(&mut self, ctx: &Context, on: bool) {
        if self.shown != on {
            self.shown = on;
            {
                let mut s = self.st.lock().unwrap();
                (s.shown, s.fresh) = (on, 0);
                if std::mem::take(&mut s.menu) {
                    ctx.send_viewport_cmd_to(id(), ViewportCommand::InnerSize(SIZE));
                }
            }
            // La ventana sigue abierta y tapada: aparece cuando ya está pintada.
            crate::win::accessory(TITLE, false);
            if on {
                ctx.send_viewport_cmd_to(id(), ViewportCommand::Visible(true));
            }
            ctx.request_repaint_of(id());
        }
    }
    pub fn on_minimize(&mut self, ctx: &Context, cx: &Cx) {
        if cx.set.overlay && cx.set.overlay_on_minimize && cx.snap.current().is_some() && cx.snap.playing {
            self.set(ctx, true);
        }
    }

    /// También corre con la ventana principal minimizada.
    pub fn logic(&mut self, ctx: &Context, cx: &Cx) -> Vec<Act> {
        let mini = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if mini && !self.mini {
            self.on_minimize(ctx, cx);
        } else if !mini && self.mini && !self.manual {
            self.set(ctx, false);
        }
        self.mini = mini;
        if std::mem::take(&mut *self.toggled.lock().unwrap()) && cx.set.overlay && cx.snap.current().is_some() {
            self.manual = !self.shown;
            self.set(ctx, !self.shown);
        }
        if !cx.set.overlay || cx.snap.current().is_none() {
            self.set(ctx, false);
        }
        let mut s = self.st.lock().unwrap();
        s.liked = cx.snap.current().is_some_and(|t| cx.favs.contains(&t.id));
        s.song = super::player::lift(cx.song, true);
        s.lists = cx.lists.iter().rev().take(8).cloned().collect();
        let acts = std::mem::take(&mut s.acts);
        drop(s);
        let mut out = vec![];
        for a in acts {
            match a {
                Cmd2::Like(t) => out.push(Act::Fav(t)),
                Cmd2::Queue(t) => out.push(Act::Enqueue(vec![t])),
                Cmd2::Add(l, t) => out.push(Act::AddTo(l, t)),
                Cmd2::New(t) => {
                    self.st.lock().unwrap().acts.push(Cmd2::Open);
                    ctx.request_repaint();
                    out.push(Act::Ask(Box::new(super::Dialog::New { import: false, text: String::new(), error: String::new(), for_track: Some(t) })));
                }
                Cmd2::Hide => {
                    self.manual = false;
                    self.set(ctx, false);
                }
                Cmd2::Open => {
                    self.manual = false;
                    self.set(ctx, false);
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
                }
            }
        }
        out
    }

    /// Declara la ventana (oculta mientras no haga falta).
    pub fn declare(&mut self, ctx: &Context, cx: &Cx) {
        if !cx.set.overlay || cx.snap.current().is_none() {
            self.born = false;
            self.hooked = false;
            return;
        }
        // Crearla para el dibujo un tercio de segundo: se espera a que no haya
        // nadie moviendo nada, o a que haga falta ya.
        if !self.born && !self.shown {
            if ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving() || i.pointer.any_down() || i.smooth_scroll_delta() != Vec2::ZERO) {
                self.touched = cx.now;
            }
            let away = !ctx.input(|i| i.focused);
            let rest = cx.now - self.touched;
            if cx.now < 2.0 || (rest < 4.0 && !away) || cx.busy {
                ctx.request_repaint_after(Duration::from_millis(500));
                return;
            }
        }
        self.born = true;
        let mon = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1536.0, 864.0));
        let x = match cx.set.overlay_anchor.as_str() {
            "left" => 18.0,
            "right" => mon.x - SIZE.x - 18.0,
            _ => (mon.x - SIZE.x) / 2.0,
        };
        let b = ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(SIZE)
            .with_position(pos2(x, 18.0))
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_active(false)
            .with_always_on_top()
            .with_visible(self.hooked);
        let (st, eng) = (self.st.clone(), self.eng.clone());
        ctx.show_viewport_deferred(id(), b, move |ui, _| draw(ui, &st, &eng));
        // Buscar la ventana cuesta: basta con acertar una vez.
        if !self.hooked {
            self.hooked = crate::win::accessory(TITLE, false);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
    /// Carátula ya cargada por la ventana principal.
    pub fn art(&self, t: Option<TextureId>) {
        self.st.lock().unwrap().art = t;
    }
}

fn draw(ui: &mut egui::Ui, st: &Mutex<State>, eng: &Handle) {
    let ctx = ui.ctx().clone();
    let s: Snap = eng.snap();
    let r = Rect::from_min_size(pos2(0.0, 0.0), SIZE).shrink(2.0);
    let p = ui.painter().clone();
    let mut st = st.lock().unwrap();
    // Se destapa cuando ya hay un dibujo entero en la ventana.
    if st.shown && st.fresh < 3 {
        st.fresh += 1;
        if st.fresh == 3 {
            crate::win::accessory(TITLE, true);
        }
        ctx.request_repaint();
    }
    let now = ctx.input(|i| i.time);
    p.rect_filled(r, cr(27.0), Color32::from_rgb(12, 12, 14));
    // Misma idea que el reproductor: la píldora se va coloreando.
    let (base, soft, n) = (Color32::from_rgb(12, 12, 14), 22.0, 11);
    let at = (r.width() + soft) * s.progress();
    for i in 0..n {
        // Frente suave: capas que se van sumando.
        let w = (at - soft * i as f32 / n as f32).min(r.width());
        if w > 0.0 {
            let k = (i + 1) as f32 / n as f32;
            let q = p.with_clip_rect(Rect::from_min_size(r.min, vec2(w, r.height())));
            q.rect_filled(r, cr(27.0), mix(base, st.song, 0.62 * k * k * (3.0 - 2.0 * k)));
        }
    }
    p.rect_stroke(r, cr(27.0), Stroke::new(1.0, Color32::from_white_alpha(34)), StrokeKind::Inside);
    let d = ui.interact(r, Id::new("mover-pildora"), Sense::click_and_drag());
    if d.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    let Some(t) = s.current().cloned() else { return };
    let cy = r.center().y;
    let text = |x: f32, y: f32, al: Align2, s: &str, f: F, size: f32, c: Color32, w: f32| {
        let mut j = egui::text::LayoutJob::single_section(s.into(), egui::TextFormat::simple(font(f, size), c));
        (j.wrap.max_width, j.wrap.max_rows, j.wrap.break_anywhere) = (w, 1, true);
        let g = p.layout_job(j);
        let at = al.anchor_size(pos2(x, y), g.size());
        p.galley(at.min, g, c);
    };
    let a = Rect::from_center_size(pos2(r.left() + 28.0, cy), Vec2::splat(40.0));
    let ar = ui.interact(a, Id::new("abrir"), Sense::click());
    match st.art {
        Some(id) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.add(egui::epaint::RectShape::filled(a, cr(20.0), Color32::WHITE).with_texture(id, uv));
        }
        None => drop(p.circle_filled(a.center(), 20.0, Color32::from_gray(44))),
    }
    if ar.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        st.acts.push(Cmd2::Open);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
    st.note.take_if(|n| n.1 < now);
    let note = st.note.is_some();
    let sub = st.note.as_ref().map_or_else(|| t.artists.clone(), |n| n.0.clone());
    text(a.right() + 10.0, cy - 0.5, Align2::LEFT_BOTTOM, &t.title, F::Semi, 13.0, Color32::WHITE, 112.0);
    text(a.right() + 10.0, cy + 0.5, Align2::LEFT_TOP, &sub, F::Reg, 11.4, Color32::from_gray(if note { 235 } else { 165 }), 112.0);
    let mut x = r.right() - 20.0;
    let mut btn = |i: &str, size: f32, fill: bool, col: Color32, step: f32| -> bool {
        let q = Rect::from_center_size(pos2(x, cy), Vec2::splat(30.0));
        let res = ui.interact(q, Id::new(("ob", i, x as i32)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if res.hovered() {
            p.circle_filled(q.center(), 15.0, Color32::from_white_alpha(28));
        }
        p.text(q.center(), Align2::CENTER_CENTER, i, font(if fill { F::Fill } else { F::Icon }, size), col);
        x -= step;
        res.clicked()
    };
    if btn(ic::X, 11.0, false, Color32::from_gray(150), 29.0) {
        st.acts.push(Cmd2::Hide);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
    if btn(ic::SKIP_FORWARD, 16.0, true, Color32::WHITE, 31.0) {
        eng.send(Cmd::Next);
    }
    if btn(if s.playing { ic::PAUSE } else { ic::PLAY }, 18.0, true, Color32::WHITE, 31.0) {
        eng.send(Cmd::Toggle);
    }
    if btn(ic::SKIP_BACK, 16.0, true, Color32::WHITE, 31.0) {
        eng.send(Cmd::Prev);
    }
    let liked = st.liked;
    if btn(ic::HEART, 15.0, liked, if liked { Color32::from_rgb(244, 130, 168) } else { Color32::from_gray(190) }, 31.0) {
        st.acts.push(Cmd2::Like(t.clone()));
        ctx.request_repaint_of(ViewportId::ROOT);
    }
    let open = st.menu;
    if btn(ic::PLUS, 15.0, false, if open { Color32::WHITE } else { Color32::from_gray(190) }, 0.0) {
        st.menu = !open;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(if open { SIZE } else { SIZE + vec2(0.0, 18.0 + ROW * (2 + st.lists.len()) as f32) }));
        ctx.request_repaint();
    }
    if st.menu {
        let mut rows = vec![(ic::QUEUE, "Añadir a la cola".to_string(), Cmd2::Queue(t.clone())), (ic::PLUS, "Nueva lista…".into(), Cmd2::New(t.clone()))];
        rows.extend(st.lists.iter().map(|(id, n)| (ic::PLAYLIST, n.clone(), Cmd2::Add(id.clone(), t.clone()))));
        let m = Rect::from_min_size(pos2(r.left(), SIZE.y + 4.0), vec2(r.width(), 10.0 + ROW * rows.len() as f32));
        p.rect_filled(m, cr(20.0), Color32::from_rgb(12, 12, 14));
        p.rect_stroke(m, cr(20.0), Stroke::new(1.0, Color32::from_white_alpha(34)), StrokeKind::Inside);
        for (i, (icon, name, act)) in rows.into_iter().enumerate() {
            let q = Rect::from_min_size(m.min + vec2(5.0, 5.0 + ROW * i as f32), vec2(m.width() - 10.0, ROW));
            let res = ui.interact(q, Id::new(("fila", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if res.hovered() {
                p.rect_filled(q, cr(15.0), Color32::from_white_alpha(24));
            }
            p.text(q.left_center() + vec2(22.0, 0.0), Align2::CENTER_CENTER, icon, font(F::Icon, 14.5), Color32::from_gray(200));
            text(q.left() + 42.0, q.center().y, Align2::LEFT_CENTER, &name, F::Reg, 13.0, Color32::WHITE, q.width() - 56.0);
            if res.clicked() {
                st.note = match &act {
                    Cmd2::Queue(_) => Some(("Añadida a la cola".into(), now + 1.8)),
                    Cmd2::Add(..) => Some((format!("En {name}"), now + 1.8)),
                    _ => None,
                };
                st.acts.push(act);
                st.menu = false;
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(SIZE));
                ctx.request_repaint_of(ViewportId::ROOT);
                ctx.request_repaint();
            }
        }
    }
    if st.shown {
        ctx.request_repaint_after(Duration::from_millis(if s.playing { 200 } else { 700 }));
    }
}
