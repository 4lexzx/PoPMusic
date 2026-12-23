//! Menú de cada canción y ventanas pequeñas: nueva lista, importar, confirmar y
//! actualización disponible.
use super::{Act, App, Dialog, Job, Route, UpState, w::*};
use crate::{engine::Cmd, importer, types::*, updater};
use eframe::egui::{self, Align2, Color32, Id, Key, Order, Rect, Sense, Ui, Vec2, ViewportCommand, pos2, vec2};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

pub fn menu(app: &mut App, ctx: &egui::Context, all: Rect) {
    let Some(m) = app.cx.menu.take() else { return };
    let t = m.track.clone();
    let mut items: Vec<(&str, String, Option<Act>)> = vec![];
    if m.pick {
        items.push((ic::CARET_LEFT, "Volver".into(), None));
        items.push((ic::PLUS, "Nueva lista…".into(), Some(Act::Ask(Box::new(Dialog::New { import: false, text: String::new(), error: String::new(), for_track: Some(t.clone()) })))));
        items.extend(app.cx.lists.iter().rev().take(9).map(|(id, n)| (ic::PLAYLIST, n.clone(), Some(Act::AddTo(id.clone(), t.clone())))));
    } else {
        let fav = app.cx.favs.contains(&t.id);
        items.push((ic::SKIP_FORWARD, "Reproducir a continuación".into(), Some(Act::PlayNext(t.clone()))));
        items.push((ic::QUEUE, "Añadir a la cola".into(), Some(Act::Enqueue(vec![t.clone()]))));
        items.push((ic::PLAYLIST, "Añadir a una lista…".into(), None));
        items.push((ic::HEART, if fav { "Quitar de Me gusta" } else { "Me gusta" }.into(), Some(Act::Fav(t.clone()))));
        items.push((ic::RADIO, "Iniciar radio".into(), Some(Act::Radio(t.clone()))));
        if let Some(a) = &t.album {
            items.push((ic::DISC, "Ir al álbum".into(), Some(Act::Go(Route::Album(a.id.clone())))));
        }
        if let Some(a) = &t.artist_id {
            items.push((ic::USER, "Ir al artista".into(), Some(Act::Go(Route::Artist(a.clone(), t.artists.clone())))));
        }
        if let Some(l) = &m.list {
            items.push((ic::TRASH, "Quitar de esta lista".into(), Some(Act::RemoveFrom(l.clone(), t.id.clone()))));
        }
    }
    let size = vec2(258.0, 66.0 + items.len() as f32 * 38.0 + 8.0);
    let min = pos2(m.pos.x.min(all.right() - size.x - 12.0), m.pos.y.min(all.bottom() - size.y - 12.0).max(all.top() + 8.0));
    let k = if app.cx.set.reduce_motion { 1.0 } else { ((app.cx.now - m.at) / 0.14).clamp(0.0, 1.0) as f32 };
    if k < 1.0 {
        ctx.request_repaint();
    }
    let r = Rect::from_min_size(min + vec2(0.0, (1.0 - k) * -6.0), size);
    let mut keep = true;
    let mut pick = m.pick;
    super::layer(ctx, "menu-cancion", Order::Tooltip, r, |ui| {
        ui.interact(r, Id::new("menu-fondo"), Sense::click_and_drag());
        app.cx.pane(ui.painter(), r, 18.0, k);
        ui.multiply_opacity(k);
        let p = ui.painter().clone();
        let a = Rect::from_min_size(r.min + vec2(12.0, 12.0), Vec2::splat(42.0));
        app.cx.art(&p, a, &t.cover_url, 10.0, 0.0, 1.0);
        app.cx.text(&p, pos2(a.right() + 11.0, a.center().y - 0.5), Align2::LEFT_BOTTOM, &t.title, F::Semi, 13.4, app.cx.pal.fg, 180.0);
        app.cx.text(&p, pos2(a.right() + 11.0, a.center().y + 0.5), Align2::LEFT_TOP, &t.artists, F::Reg, 12.0, app.cx.pal.a(0.6), 180.0);
        for (i, (icon, l, act)) in items.into_iter().enumerate() {
            let q = Rect::from_min_size(r.min + vec2(6.0, 64.0 + i as f32 * 38.0), vec2(size.x - 12.0, 37.0));
            let res = app.cx.hit(ui, q, Id::new(("menu", i)));
            if res.hovered() {
                p.rect_filled(q, cr(12.0), app.cx.pal.a(0.11));
            }
            app.cx.icon(&p, q.left_center() + vec2(20.0, 0.0), icon, 16.0, app.cx.pal.a(0.8), false);
            app.cx.text(&p, q.left_center() + vec2(40.0, 0.0), Align2::LEFT_CENTER, &l, F::Reg, 13.4, app.cx.pal.fg, q.width() - 50.0);
            if res.clicked() {
                match act {
                    Some(a) => {
                        app.cx.act(a);
                        keep = false;
                    }
                    None => pick = !pick,
                }
            }
        }
    });
    ctx.move_to_top(egui::LayerId::new(Order::Tooltip, Id::new("menu-cancion")));
    let out = app.cx.now - m.at > 0.05 && ctx.input(|i| i.pointer.any_pressed()) && ctx.pointer_latest_pos().is_some_and(|q| !r.contains(q));
    // Si en este mismo fotograma se abrió otro menú, manda el nuevo.
    if keep && !out && app.cx.menu.is_none() {
        app.cx.menu = Some(super::Menu { pick, ..m });
    }
}

pub fn show(app: &mut App, ctx: &egui::Context, all: Rect) {
    let on = app.dialog.is_some();
    let k = app.cx.anim(Id::new("dialogo"), on, 0.18);
    let Some(d) = app.dialog.take() else { return };
    super::layer(ctx, "dialogo-velo", Order::Foreground, all, |ui| {
        app.cx.glass.veil(ui.painter(), all, (-1.0, -0.5), app.cx.pal.bg, 0.5, k);
        ui.interact(all, Id::new("dialogo-fuera"), Sense::click_and_drag());
    });
    let h = match &d {
        Dialog::New { .. } => 282.0,
        Dialog::Confirm { .. } => 186.0,
        Dialog::Update { .. } => 214.0,
    };
    let r = Rect::from_center_size(all.center() + vec2(0.0, (1.0 - k) * 14.0), vec2(460.0, h));
    let next = super::layer(ctx, "dialogo", Order::Foreground, r, |ui| {
        ui.interact(r, Id::new("dialogo-dentro"), Sense::click_and_drag());
        app.cx.pane(ui.painter(), r, 24.0, k);
        ui.multiply_opacity(k);
        match d {
            Dialog::New { import, text, error, for_track } => new_list(app, ui, r, import, text, error, for_track),
            Dialog::Confirm { title, body, yes, act } => {
                titles(app, ui, r, &title, &body);
                let (a, b) = buttons(app, ui, r, "Cancelar", &yes, true);
                if b {
                    app.cx.act(act);
                    None
                } else {
                    (!a).then_some(Dialog::Confirm { title, body, yes, act })
                }
            }
            Dialog::Update { info } => update(app, ui, ctx, r, info),
        }
    });
    for l in ["dialogo-velo", "dialogo"] {
        ctx.move_to_top(egui::LayerId::new(Order::Foreground, Id::new(l)));
    }
    app.dialog = next;
}

fn titles(app: &App, ui: &Ui, r: Rect, a: &str, b: &str) {
    let p = ui.painter();
    app.cx.text(p, r.min + vec2(26.0, 24.0), Align2::LEFT_TOP, a, F::Bold, 19.0, app.cx.pal.fg, r.width() - 52.0);
    let g = app.cx.galley(p, b, F::Reg, 13.4, app.cx.pal.a(0.65), r.width() - 52.0, 2);
    p.galley(r.min + vec2(26.0, 54.0), g, app.cx.pal.fg);
}
fn buttons(app: &App, ui: &mut Ui, r: Rect, no: &str, yes: &str, live: bool) -> (bool, bool) {
    let area = Rect::from_min_max(pos2(r.left() + 26.0, r.bottom() - 62.0), r.max - vec2(24.0, 22.0));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::right_to_left(egui::Align::Center)));
    c.spacing_mut().item_spacing.x = 10.0;
    if !live {
        c.disable();
    }
    let b = app.cx.pill(&mut c, "", yes, true, false).clicked() && live;
    let a = app.cx.pill(&mut c, "", no, false, false).clicked() && live;
    (a, b)
}
fn progress(app: &App, ui: &Ui, r: Rect, f: f32, s: &str) {
    let p = ui.painter();
    p.rect_filled(r, cr(4.0), app.cx.pal.a(0.12));
    p.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * f.clamp(0.03, 1.0), r.height())), cr(4.0), app.cx.pal.accent);
    app.cx.text(p, r.left_bottom() + vec2(0.0, 7.0), Align2::LEFT_TOP, s, F::Reg, 12.4, app.cx.pal.a(0.65), r.width());
}

fn new_list(app: &mut App, ui: &mut Ui, r: Rect, mut import: bool, mut text: String, mut error: String, track: Option<Track>) -> Option<Dialog> {
    let busy = app.import.is_some();
    let (a, b) = if import { ("Importar una lista", "Pega el enlace de una lista, álbum o canción pública.") } else { ("Nueva lista", "Ponle un nombre y añade canciones cuando quieras.") };
    titles(app, ui, r, a, b);
    if track.is_none() {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + vec2(26.0, 86.0), vec2(400.0, 36.0))));
        if !busy && let Some(n) = app.cx.segment(&mut c, "modo-lista", &["Desde cero", "Importar"], import as usize) {
            import = n == 1;
            text.clear();
            error.clear();
        }
    }
    let f = Rect::from_min_size(r.min + vec2(26.0, 134.0), vec2(r.width() - 52.0, 44.0));
    ui.painter().rect_filled(f, cr(15.0), app.cx.pal.a(0.09));
    app.cx.icon(ui.painter(), f.left_center() + vec2(22.0, 0.0), if import { ic::LINK } else { ic::MUSIC_NOTES }, 16.0, app.cx.pal.a(0.65), false);
    let id = Id::new(("campo-lista", import));
    let res = app.cx.field(ui, Rect::from_min_max(f.min + vec2(42.0, 0.0), f.max - vec2(14.0, 0.0)), id, &mut text, if import { "https://…" } else { "Nombre de la lista" }, 14.4);
    let enter = res.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if !res.has_focus() && !busy {
        res.request_focus();
    }
    let hint = Rect::from_min_size(f.left_bottom() + vec2(2.0, 12.0), vec2(f.width() - 4.0, 6.0));
    if let Some((n, job)) = &app.import {
        let (d, t) = (n.0.load(Ordering::Relaxed), n.1.load(Ordering::Relaxed));
        let s = if t > 0 { format!("Buscando canciones… {d} de {t}") } else { "Leyendo la lista…".into() };
        progress(app, ui, hint, d as f32 / t.max(1) as f32, &s);
        app.cx.ctx.request_repaint_after(std::time::Duration::from_millis(80));
        if let Some(v) = job.take() {
            app.import = None;
            match v {
                Ok(v) if !v.tracks.is_empty() => {
                    if v.missing > 0 {
                        app.cx.act(Act::Toast(format!("{} canciones no estaban en el catálogo", v.missing), "Se guardaron igual, sin carátula HD".into()));
                    }
                    app.cx.act(Act::NewList { name: v.name, tracks: v.tracks, open: true, imported: true });
                    return None;
                }
                Ok(_) => error = "No se encontraron canciones en esa lista.".into(),
                Err(e) => {
                    let low = e.to_lowercase();
                    // Los mensajes técnicos se cambian por uno que se entienda.
                    let tech = ["json", "http", "status", "io:", "dns", "timeout", "expected"].iter().any(|k| low.contains(k));
                    error = if tech { "No se pudo leer esa lista. Revisa el enlace y que sea pública.".into() } else { e };
                }
            }
        }
    } else {
        let (s, c) = if !error.is_empty() { (error.as_str(), Color32::from_rgb(240, 128, 128)) } else if import { (importer::SOURCES, app.cx.pal.a(0.5)) } else { ("", app.cx.pal.a(0.5)) };
        app.cx.text(ui.painter(), hint.min, Align2::LEFT_TOP, s, F::Reg, 12.4, c, hint.width());
    }
    let (no, yes) = buttons(app, ui, r, "Cancelar", if import { "Importar" } else { "Crear" }, !busy);
    if no {
        return None;
    }
    if (yes || enter) && !busy {
        if !import {
            let name = if text.trim().is_empty() { "Nueva lista".into() } else { text.trim().chars().take(80).collect() };
            let open = track.is_none();
            app.cx.act(Act::NewList { name, tracks: track.into_iter().collect(), open, imported: false });
            return None;
        }
        error.clear();
        if importer::detect(&text).is_none() {
            error = format!("Pega un enlace de {}", importer::SOURCES);
        } else {
            let n = Arc::new((AtomicU32::new(0), AtomicU32::new(0)));
            let (m, link) = (n.clone(), text.clone());
            let job = Job::run(&app.cx.ctx, move || {
                importer::import(&link, |d, t| {
                    m.0.store(d as u32, Ordering::Relaxed);
                    m.1.store(t as u32, Ordering::Relaxed);
                })
            });
            app.import = Some((n, job));
        }
    }
    Some(Dialog::New { import, text, error, for_track: track })
}

fn update(app: &mut App, ui: &mut Ui, ctx: &egui::Context, r: Rect, info: updater::Update) -> Option<Dialog> {
    titles(app, ui, r, "Nueva actualización disponible", &format!("PoP Music {} está lista. Tienes la {}.", info.version, updater::VERSION));
    let bar = Rect::from_min_size(r.min + vec2(26.0, 100.0), vec2(r.width() - 52.0, 6.0));
    let mut next = None;
    match &app.up_state {
        UpState::Idle => {
            if app.cx.link(ui, r.min + vec2(26.0, 90.0), "Ver qué hay de nuevo", 13.2, 200.0, Id::new("cambios"), true) {
                ctx.open_url(egui::OpenUrl::new_tab(&info.page));
            }
        }
        UpState::Downloading(n, job) => {
            let f = f32::from_bits(n.load(Ordering::Relaxed));
            progress(app, ui, bar, f, &format!("Descargando… {}%", (f * 100.0) as u32));
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            next = job.take().map(|v| match v {
                Ok(p) if updater::install(&p) => UpState::Installing,
                _ => UpState::Failed,
            });
        }
        UpState::Installing => progress(app, ui, bar, 1.0, "Instalando… la app se volverá a abrir sola."),
        UpState::Failed => drop(app.cx.text(ui.painter(), bar.min, Align2::LEFT_TOP, "No se pudo descargar. Inténtalo más tarde.", F::Reg, 13.0, Color32::from_rgb(240, 128, 128), bar.width())),
    }
    if let Some(s) = next {
        if matches!(s, UpState::Installing) {
            app.save_now();
            app.eng.send(Cmd::SetPlaying(false));
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        app.up_state = s;
    }
    let live = matches!(app.up_state, UpState::Idle | UpState::Failed);
    let (no, yes) = buttons(app, ui, r, "Omitir", "Actualizar", live);
    if no {
        let s = Settings { skip_update: info.version.clone(), ..app.cx.set.clone() };
        app.cx.act(Act::Set(Box::new(s)));
        return None;
    }
    if yes {
        let n = Arc::new(AtomicU32::new(0));
        let (m, i) = (n.clone(), info.clone());
        app.up_state = UpState::Downloading(n, Job::run(ctx, move || updater::download(&i, |f| m.store(f.to_bits(), Ordering::Relaxed))));
    }
    Some(Dialog::Update { info })
}
