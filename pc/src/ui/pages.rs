//! Pantallas: inicio, buscar (y su desplegable), biblioteca y fichas.
use super::{Act, App, Dialog, Job, Load, Page, Route, w::*};
use crate::{
    engine::Cmd,
    net,
    recommend::{Items, Mix, Rng, Section},
    text::*,
    types::*,
};
use eframe::egui::{self, Align2, Color32, Id, Order, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, epaint::Mesh, pos2, vec2};

const CARD: f32 = 158.0;

const GENRES: &[(&str, &str, [u8; 3])] = &[
    ("Pop", "pop hits", [168, 74, 128]), ("Reggaetón", "reggaeton", [190, 112, 44]), ("Rock", "rock classics", [158, 58, 58]),
    ("Hip-Hop", "hip hop", [44, 128, 96]), ("Indie", "indie", [74, 98, 168]), ("Electrónica", "electronic dance", [40, 128, 152]),
    ("Salsa", "salsa", [196, 84, 60]), ("K-pop", "k-pop", [142, 84, 176]), ("Baladas", "baladas romanticas", [150, 66, 92]),
    ("Regional", "regional mexicano", [150, 128, 48]), ("R&B", "r&b", [92, 72, 160]), ("Jazz", "jazz", [70, 110, 120]),
];

pub fn page(app: &mut App, ui: &mut Ui, r: &Route) {
    match r {
        Route::Home => home(app, ui),
        Route::Search => search(app, ui),
        Route::Library => library(app, ui),
        Route::Liked => {
            let t = std::mem::take(&mut app.lib.favorites);
            head(app, ui, Head { kind: "Colección", title: "Me gusta", tracks: &t, art: Art::Liked, ..Default::default() }, |_, _| {});
            list(app, ui, r, &t, false, None, "Toca el corazón de una canción para guardarla aquí.");
            app.lib.favorites = t;
        }
        Route::Recent => {
            let t = std::mem::take(&mut app.lib.recent);
            head(app, ui, Head { kind: "Colección", title: "Escuchado hace poco", tracks: &t, art: Art::Mosaic, ..Default::default() }, |_, _| {});
            list(app, ui, r, &t, false, None, "Lo que escuches aparecerá aquí.");
            app.lib.recent = t;
        }
        Route::Playlist(id) => playlist(app, ui, r, id),
        Route::Album(id) => {
            let id = id.clone();
            remote(app, ui, r, &format!("al-{id}"), move || net::album(&id).map(Page::Album));
        }
        Route::Artist(id, name) => {
            let (id, name) = (id.clone(), name.clone());
            remote(app, ui, r, &format!("ar-{id}"), move || net::artist(&id, &name).map(Page::Artist));
        }
        Route::Remote(id) => {
            let id = id.clone();
            remote(app, ui, r, &format!("pl-{id}"), move || net::playlist(&id).map(Page::Remote));
        }
    }
}

// ---------------- inicio ----------------

fn home(app: &mut App, ui: &mut Ui) {
    quick(app, ui);
    ui.add_space(18.0);
    let secs = std::mem::take(&mut app.feed.sections);
    for s in &secs {
        section(app, ui, s);
        ui.add_space(12.0);
    }
    let empty = secs.is_empty();
    app.feed.sections = secs;
    if empty {
        skeleton(app, ui);
    } else {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        // Se pide la siguiente tanda mucho antes de llegar al final.
        if r.top() < ui.clip_rect().bottom() + 1100.0 {
            app.feed_more();
        }
        if ui.is_rect_visible(r) {
            app.cx.spinner(ui.painter(), r.center(), 10.0, app.cx.pal.a(0.5));
        }
    }
}

/// Acceso rápido: me gusta, tus listas y lo último que sonó.
fn quick(app: &mut App, ui: &mut Ui) {
    let lib = std::mem::take(&mut app.lib);
    enum Q<'a> {
        Liked,
        List(&'a Playlist),
        Song(usize),
    }
    let mut v = vec![];
    if !lib.favorites.is_empty() {
        v.push(Q::Liked);
    }
    v.extend(lib.playlists.iter().rev().take(3).map(Q::List));
    v.extend((0..lib.recent.len()).take(8usize.saturating_sub(v.len())).map(Q::Song));
    if !v.is_empty() {
        app.cx.heading(ui, "Acceso rápido");
        let w = ui.available_width();
        let cols = ((w / 250.0).floor() as usize).clamp(1, 4);
        let cw = (w - 10.0 * (cols - 1) as f32) / cols as f32;
        let (area, _) = ui.allocate_exact_size(vec2(w, v.len().div_ceil(cols) as f32 * 64.0), Sense::hover());
        for (i, q) in v.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2((i % cols) as f32 * (cw + 10.0), (i / cols) as f32 * 64.0), vec2(cw, 54.0));
            if !ui.is_rect_visible(r) {
                continue;
            }
            let id = Id::new(("rapido", i));
            let cx = &mut app.cx;
            let res = cx.hit(ui, r, id);
            let h = cx.anim(id, res.hovered(), 0.14);
            let p = ui.painter();
            let song = if let Q::Song(n) = q { Some(&lib.recent[*n]) } else { None };
            let cur = song.is_some_and(|t| cx.is_current(t));
            let base = cx.pal.a(0.075 + 0.05 * h);
            p.rect_filled(r, cr(15.0), if cur { mix(base, cx.song, 0.28).gamma_multiply(0.8) } else { base });
            p.rect_stroke(r, cr(15.0), Stroke::new(1.0, cx.pal.a(0.06 + 0.05 * h)), StrokeKind::Inside);
            let a = Rect::from_min_size(r.min + vec2(6.0, 6.0), Vec2::splat(42.0));
            let (title, sub) = match q {
                Q::Liked => {
                    cx.liked_cover(p, a, 10.0);
                    ("Me gusta".to_string(), count_songs(lib.favorites.len()))
                }
                Q::List(l) => {
                    cx.collage(p, a, &l.tracks, 10.0, 1.0);
                    (l.name.clone(), format!("Lista · {}", l.tracks.len()))
                }
                Q::Song(n) => {
                    let t = &lib.recent[*n];
                    cx.art(p, a, &t.cover_url, 10.0, 0.0, 1.0);
                    cx.hover_intent(&res, t);
                    (t.title.clone(), t.artists.clone())
                }
            };
            let k = if song.is_some() { h.max(cur as u8 as f32) } else { 0.0 };
            let tw = cw - 66.0 - 38.0 * k;
            cx.text(p, pos2(a.right() + 11.0, r.center().y - 0.5), Align2::LEFT_BOTTOM, &title, F::Semi, 13.6, cx.pal.fg, tw);
            cx.text(p, pos2(a.right() + 11.0, r.center().y + 1.0), Align2::LEFT_TOP, &sub, F::Reg, 12.0, cx.pal.a(0.58), tw);
            if k > 0.0 {
                let c = pos2(r.right() - 24.0, r.center().y);
                p.circle_filled(c, 15.0, Color32::WHITE.gamma_multiply(k));
                let i = if cur && cx.snap.playing { ic::PAUSE } else { ic::PLAY };
                cx.icon(p, c, i, 13.0, Color32::from_gray(18).gamma_multiply(k), true);
            }
            if res.clicked() {
                match q {
                    Q::Liked => cx.act(Act::Go(Route::Liked)),
                    Q::List(l) => cx.act(Act::Go(Route::Playlist(l.id.clone()))),
                    Q::Song(n) => cx.play(&lib.recent, *n),
                }
            } else if let Some(t) = song.filter(|_| res.secondary_clicked()) {
                cx.open_menu(&res, t, None);
            }
        }
    }
    app.lib = lib;
}

fn section(app: &mut App, ui: &mut Ui, s: &Section) {
    let cx = &mut app.cx;
    let icon = match (&s.items, s.key.as_str()) {
        (_, "trending") => ic::FIRE,
        (_, "country") => ic::TREND_UP,
        (Items::Tracks(_), _) => ic::SPARKLE,
        (Items::Mixes(_), _) => ic::SHAPES,
        (Items::Artists(_), _) => ic::USER,
        (Items::Playlists(_), _) => ic::PLAYLIST,
    };
    let h = CARD + 50.0;
    match &s.items {
        Items::Tracks(v) => cx.shelf(ui, &s.key, &s.title, &s.subtitle, icon, v.len(), CARD, h, |c, u, r, i| c.track_card(u, r, u.id().with(i), v, i)),
        Items::Mixes(v) => cx.shelf(ui, &s.key, &s.title, &s.subtitle, icon, v.len(), 186.0, 236.0, |c, u, r, i| mix_card(c, u, r, i, &v[i])),
        Items::Artists(v) => cx.shelf(ui, &s.key, &s.title, &s.subtitle, icon, v.len(), CARD, h, |c, u, r, i| c.artist_card(u, r, u.id().with(i), &v[i])),
        Items::Playlists(v) => cx.shelf(ui, &s.key, &s.title, &s.subtitle, icon, v.len(), CARD, h, |c, u, r, i| {
            let l = &v[i];
            let (a, b, _) = c.card(u, r, u.id().with(i), &l.title, &count_songs(l.count as usize), false, false, false, |c, p, q, h| c.art(p, q, &l.cover_url, 14.0, 0.05 * h, 1.0));
            if a || b {
                c.act(Act::Go(Route::Remote(l.id.clone())));
            }
        }),
    }
}
fn mix_card(c: &mut Cx, u: &Ui, r: Rect, i: usize, m: &Mix) {
    let on = c.snap.current().is_some_and(|t| m.tracks.iter().any(|x| x.id == t.id) && c.snap.tracks.len() == m.tracks.len());
    let (a, b, res) = c.card(u, r, u.id().with(i), &m.title, &m.subtitle, false, true, on, |c, p, q, h| {
        c.art(p, q, &m.cover, 16.0, 0.05 * h, 1.0);
        // Degradado inferior con la palabra «Mezcla».
        let mut g = Mesh::default();
        let t = q.bottom() - 74.0;
        let dark = Color32::from_black_alpha(170);
        for (p, col) in [(pos2(q.left(), t), Color32::TRANSPARENT), (pos2(q.right(), t), Color32::TRANSPARENT), (pos2(q.left(), q.bottom() - 16.0), dark), (pos2(q.right(), q.bottom() - 16.0), dark)] {
            g.colored_vertex(p, col);
        }
        g.add_triangle(0, 1, 2);
        g.add_triangle(1, 2, 3);
        p.add(Shape::mesh(g));
        let low = Rect::from_min_max(pos2(q.left(), q.bottom() - 16.0), q.max);
        p.rect_filled(low, egui::CornerRadius { sw: 16, se: 16, ..Default::default() }, dark);
        c.text(p, q.left_bottom() + vec2(14.0, -13.0), Align2::LEFT_BOTTOM, "MEZCLA", F::Bold, 12.0, Color32::from_white_alpha(230), 100.0);
    });
    if let Some(t) = m.tracks.first() {
        c.hover_intent(&res, t);
    }
    if a || b {
        if on { c.cmd(Cmd::Toggle) } else { c.act(Act::Play(m.tracks.clone(), 0)) }
    }
}
fn skeleton(app: &mut App, ui: &mut Ui) {
    let k = 0.5 + 0.5 * (app.cx.now as f32 * 2.6).sin();
    let col = app.cx.pal.a(0.05 + 0.03 * k);
    for _ in 0..3 {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 280.0), Sense::hover());
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect_filled(Rect::from_min_size(r.min + vec2(0.0, 12.0), vec2(210.0, 20.0)), cr(8.0), col);
        for i in 0..12 {
            let q = Rect::from_min_size(r.min + vec2(i as f32 * (CARD + 18.0), 54.0), Vec2::splat(CARD));
            p.rect_filled(q, cr(14.0), col);
            p.rect_filled(Rect::from_min_size(q.left_bottom() + vec2(0.0, 12.0), vec2(110.0, 11.0)), cr(5.0), col);
        }
    }
    app.cx.ctx.request_repaint_after(std::time::Duration::from_millis(40));
}

// ---------------- búsqueda ----------------

/// Panel de cristal bajo el buscador: historial o resultados al vuelo.
pub fn dropdown(app: &mut App, ctx: &egui::Context, bar: Rect, stage: Rect, k: f32) {
    let q = app.search.text.trim().to_string();
    let typing = q.chars().count() >= 2;
    let has = !app.search.data.tracks.is_empty() || !app.search.data.artists.is_empty();
    let max = stage.height() - 88.0 - if app.cx.snap.current().is_some() { super::PLAYER_H + 18.0 } else { 0.0 };
    let h = if !typing {
        if app.search.history.is_empty() { 74.0 } else { 58.0 + app.search.history.len().min(8) as f32 * 40.0 }
    } else if has {
        max.min(640.0)
    } else {
        120.0
    };
    let w = if typing { (stage.width() - 60.0).min(820.0) } else { bar.width() };
    let secs = if app.cx.set.reduce_motion { 0.0 } else { 0.2 };
    let h = ctx.animate_value_with_time(Id::new("dd-h"), h.min(max), secs);
    let w = ctx.animate_value_with_time(Id::new("dd-w"), w, secs);
    let r = Rect::from_min_size(pos2(stage.center().x - w / 2.0, bar.bottom() + 10.0 - (1.0 - k) * 10.0), vec2(w, h));
    super::layer(ctx, "resultados", Order::Foreground, r, |ui| {
        ui.interact(r, Id::new("dd-fondo"), Sense::click_and_drag());
        app.cx.pane(ui.painter(), r, 22.0, k);
        ui.multiply_opacity(k);
        let inner = r.shrink2(vec2(16.0, 0.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner));
        c.set_clip_rect(r.shrink(1.0));
        if !typing {
            c.add_space(8.0);
            if app.search.history.is_empty() {
                app.cx.text(c.painter(), r.center(), Align2::CENTER_CENTER, "Escribe para buscar en todo el catálogo", F::Reg, 13.5, app.cx.pal.a(0.6), w);
                return;
            }
            for (i, s) in app.search.history.clone().into_iter().take(8).enumerate() {
                if line(&app.cx, &mut c, ("h", i), ic::CLOCK_COUNTER_CLOCKWISE, &s, false) {
                    app.search.text = s;
                    ctx.memory_mut(|m| m.request_focus(Id::new("buscar")));
                }
            }
            if line(&app.cx, &mut c, ("h", 99), ic::TRASH, "Borrar historial de búsqueda", true) {
                app.cx.act(Act::ClearSearches);
            }
            return;
        }
        if !has {
            let t = if app.search.error { "No se pudo buscar. Revisa tu conexión.".into() } else { format!("No encontramos música para «{q}»") };
            if app.searching() {
                app.cx.spinner(ui.painter(), r.center(), 11.0, app.cx.pal.a(0.8));
            } else {
                app.cx.text(ui.painter(), r.center(), Align2::CENTER_CENTER, &t, F::Reg, 13.8, app.cx.pal.a(0.65), w - 40.0);
            }
            return;
        }
        let data = std::mem::take(&mut app.search.data);
        let n0 = app.cx.acts.len();
        egui::ScrollArea::vertical().id_salt(("dd", &q)).auto_shrink(false).show(&mut c, |ui| {
            ui.add_space(14.0);
            if !data.artists.is_empty() {
                chips(app, ui, &data.artists);
                ui.add_space(6.0);
            }
            if !data.tracks.is_empty() {
                app.cx.heading(ui, "Canciones");
                app.cx.rows(ui, &data.tracks[..data.tracks.len().min(6)], false, false, None);
                ui.add_space(14.0);
            }
            if !data.albums.is_empty() {
                let v = &data.albums;
                app.cx.shelf(ui, "dd-alb", "Álbumes", "", "", v.len().min(12), 132.0, 180.0, |c, u, r, i| c.album_card(u, r, u.id().with(i), &v[i]));
            }
            ui.vertical_centered(|ui| {
                if app.cx.pill(ui, ic::ARROW_RIGHT, "Ver todos los resultados", false, false).clicked() {
                    app.cx.act(Act::Go(Route::Search));
                }
            });
            ui.add_space(16.0);
        });
        app.search.data = data;
        if app.cx.acts[n0..].iter().any(|a| matches!(a, Act::Play(..) | Act::Go(_) | Act::PlayAlbum(_))) {
            app.remember();
            app.search.open = false;
        }
    });
}
fn line(cx: &Cx, ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, icon: &str, s: &str, soft: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let res = cx.hit(ui, r, Id::new(("linea", id)));
    if res.hovered() {
        ui.painter().rect_filled(r.expand2(vec2(8.0, -1.0)), cr(12.0), cx.pal.a(0.08));
    }
    cx.icon(ui.painter(), pos2(r.left() + 10.0, r.center().y), icon, 15.0, cx.pal.a(0.55), false);
    cx.text(ui.painter(), pos2(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, s, F::Reg, 13.8, cx.pal.a(if soft { 0.6 } else { 0.95 }), r.width() - 36.0);
    res.clicked()
}
fn chips(app: &mut App, ui: &mut Ui, v: &[Artist]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for a in v.iter().take(6) {
            let g = app.cx.galley(ui.painter(), &a.name, F::Semi, 13.2, app.cx.pal.fg, 220.0, 1);
            let (r, res) = ui.allocate_exact_size(vec2(g.size().x + 54.0, 38.0), Sense::click());
            ui.painter().rect_filled(r, cr(19.0), app.cx.pal.a(if res.hovered() { 0.16 } else { 0.09 }));
            let c = Rect::from_min_size(r.min + vec2(4.0, 4.0), Vec2::splat(30.0));
            app.cx.art(ui.painter(), c, a.picture.as_deref().unwrap_or(""), 15.0, 0.0, 1.0);
            ui.painter().galley(pos2(c.right() + 8.0, r.center().y - g.size().y / 2.0), g, app.cx.pal.fg);
            if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                app.cx.act(Act::Go(Route::Artist(a.id.clone(), a.name.clone())));
            }
        }
    });
}

fn search(app: &mut App, ui: &mut Ui) {
    let q = app.search.text.trim().to_string();
    if q.chars().count() < 2 {
        if !app.search.history.is_empty() {
            app.cx.heading(ui, "Búsquedas recientes");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for h in app.search.history.clone() {
                    if app.cx.pill(ui, ic::CLOCK_COUNTER_CLOCKWISE, &h, false, false).clicked() {
                        app.search.text = h;
                    }
                }
                if app.cx.pill(ui, ic::TRASH, "Borrar", false, false).clicked() {
                    app.cx.act(Act::ClearSearches);
                }
            });
            ui.add_space(20.0);
        }
        app.cx.heading(ui, "Explorar géneros");
        let w = ui.available_width();
        let cols = ((w / 230.0).floor() as usize).max(1);
        let cw = (w - 14.0 * (cols - 1) as f32) / cols as f32;
        let (area, _) = ui.allocate_exact_size(vec2(w, GENRES.len().div_ceil(cols) as f32 * 126.0), Sense::hover());
        // Cada género lleva la carátula de algo tuyo.
        let covers: Vec<String> = app.lib.recent.iter().chain(&app.lib.favorites).map(|t| t.cover_url.clone()).fold(vec![], |mut v, u| {
            if !v.contains(&u) {
                v.push(u);
            }
            v
        });
        for (i, (name, query, c)) in GENRES.iter().enumerate() {
            let r = Rect::from_min_size(area.min + vec2((i % cols) as f32 * (cw + 14.0), (i / cols) as f32 * 126.0), vec2(cw, 112.0));
            let res = app.cx.hit(ui, r, Id::new(("genero", i)));
            let h = app.cx.anim(res.id, res.hovered(), 0.18);
            let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
            let col = Color32::from_rgb(c[0], c[1], c[2]);
            p.rect_filled(r, cr(18.0), mix(col, Color32::BLACK, 0.18 - 0.14 * h));
            if !covers.is_empty() {
                let a = Rect::from_center_size(r.right_bottom() - vec2(38.0 + 4.0 * h, 30.0 + 5.0 * h), Vec2::splat(80.0));
                if let Some((t, al)) = app.cx.img.get(&covers[i % covers.len()], 160.0) {
                    let s = egui::epaint::RectShape::filled(a, cr(12.0), Color32::WHITE.gamma_multiply(al)).with_texture(t, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
                    p.add(s.with_angle(0.28));
                }
            }
            app.cx.text(&p, r.min + vec2(16.0, 14.0), Align2::LEFT_TOP, name, F::Bold, 18.0, Color32::WHITE, cw - 30.0);
            if res.clicked() {
                app.search.text = query.to_string();
                app.search.filter = 1;
            }
        }
        return;
    }
    let sel = app.search.filter;
    if let Some(n) = app.cx.segment(ui, "filtro", &["Todo", "Canciones", "Álbumes", "Artistas"], sel) {
        app.search.filter = n;
    }
    ui.add_space(18.0);
    let d = std::mem::take(&mut app.search.data);
    if d.tracks.is_empty() && d.albums.is_empty() && d.artists.is_empty() {
        if app.searching() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
            app.cx.spinner(ui.painter(), r.center(), 13.0, app.cx.pal.a(0.7));
        } else if app.search.error {
            app.cx.empty(ui, ic::MAGNIFYING_GLASS, "No se pudo buscar. Revisa tu conexión.");
        } else {
            app.cx.empty(ui, ic::MAGNIFYING_GLASS, &format!("No encontramos música para «{q}»."));
        }
    }
    let n0 = app.cx.acts.len();
    match sel {
        1 => app.cx.rows(ui, &d.tracks, false, true, None),
        2 => app.cx.grid(ui, d.albums.len(), 170.0, 50.0, |c, u, r, i| c.album_card(u, r, u.id().with(("ga", i)), &d.albums[i])),
        3 => app.cx.grid(ui, d.artists.len(), 170.0, 50.0, |c, u, r, i| c.artist_card(u, r, u.id().with(("gr", i)), &d.artists[i])),
        _ => {
            if !d.tracks.is_empty() {
                let w = ui.available_width();
                if w > 760.0 {
                    let (area, _) = ui.allocate_exact_size(vec2(w, 330.0), Sense::hover());
                    top_result(app, ui, Rect::from_min_size(area.min, vec2(300.0, 322.0)), &d.tracks);
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(area.min + vec2(324.0, 0.0), area.max)));
                    app.cx.heading(&mut c, "Canciones");
                    app.cx.rows(&mut c, &d.tracks[..d.tracks.len().min(5)], false, false, None);
                } else {
                    app.cx.heading(ui, "Canciones");
                    app.cx.rows(ui, &d.tracks[..d.tracks.len().min(6)], false, false, None);
                }
                ui.add_space(16.0);
            }
            if !d.artists.is_empty() {
                app.cx.shelf(ui, "s-art", "Artistas", "", "", d.artists.len(), CARD, CARD + 50.0, |c, u, r, i| c.artist_card(u, r, u.id().with(i), &d.artists[i]));
            }
            if !d.albums.is_empty() {
                app.cx.shelf(ui, "s-alb", "Álbumes", "", "", d.albums.len(), CARD, CARD + 50.0, |c, u, r, i| c.album_card(u, r, u.id().with(i), &d.albums[i]));
            }
        }
    }
    if app.cx.acts.len() > n0 {
        app.remember();
    }
    app.search.data = d;
}
fn top_result(app: &mut App, ui: &mut Ui, r: Rect, v: &[Track]) {
    let t = &v[0];
    let mut h = ui.new_child(egui::UiBuilder::new().max_rect(r));
    app.cx.heading(&mut h, "Mejor resultado");
    let q = Rect::from_min_max(r.min + vec2(0.0, 40.0), r.max);
    let res = app.cx.hit(ui, q, Id::new("mejor"));
    app.cx.hover_intent(&res, t);
    let k = app.cx.anim(res.id, res.hovered(), 0.16);
    let p = ui.painter();
    p.rect_filled(q, cr(20.0), app.cx.pal.a(0.07 + 0.04 * k));
    p.rect_stroke(q, cr(20.0), Stroke::new(1.0, app.cx.pal.a(0.08)), StrokeKind::Inside);
    app.cx.art(p, Rect::from_min_size(q.min + vec2(20.0, 20.0), Vec2::splat(132.0)), &t.cover_url, 14.0, 0.0, 1.0);
    app.cx.text(p, q.left_bottom() + vec2(20.0, -56.0), Align2::LEFT_BOTTOM, &t.title, F::Bold, 24.0, app.cx.pal.fg, q.width() - 40.0);
    app.cx.text(p, q.left_bottom() + vec2(20.0, -28.0), Align2::LEFT_BOTTOM, &format!("Canción · {}", t.artists), F::Reg, 13.5, app.cx.pal.a(0.65), q.width() - 90.0);
    let cur = app.cx.is_current(t);
    let c = q.right_bottom() - vec2(38.0, 40.0);
    p.circle_filled(c, 23.0 + k, app.cx.pal.accent);
    app.cx.icon(p, c, if cur && app.cx.snap.playing { ic::PAUSE } else { ic::PLAY }, 19.0, app.cx.pal.on_accent, true);
    if res.clicked() {
        app.cx.play(v, 0);
    } else if res.secondary_clicked() {
        app.cx.open_menu(&res, t, None);
    }
}

// ---------------- biblioteca ----------------

fn library(app: &mut App, ui: &mut Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 58.0), Sense::hover());
    app.cx.text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, "Biblioteca", F::Bold, 32.0, app.cx.pal.fg, w);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if let Some(n) = app.cx.segment(ui, "bib", &["Listas", "Álbumes", "Artistas"], app.lib_tab) {
            app.lib_tab = n;
            app.filter.clear();
        }
        ui.add_space(12.0);
        if app.cx.pill(ui, ic::PLUS, "Nueva lista", false, false).clicked() {
            app.dialog = Some(Dialog::New { import: false, text: String::new(), error: String::new(), for_track: None });
        }
        ui.add_space(8.0);
        if app.cx.pill(ui, ic::LINK, "Importar", false, false).clicked() {
            app.dialog = Some(Dialog::New { import: true, text: String::new(), error: String::new(), for_track: None });
        }
        let rest = ui.available_width();
        if rest > 260.0 {
            ui.add_space(rest - 254.0);
            filter_box(app, ui, &Route::Library, "Buscar en tu biblioteca");
            ui.add_space(8.0);
            let (b, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            let g = app.cx.set.library_grid;
            if app.cx.icon_btn(ui, b.center(), 36.0, if g { ic::LIST_BULLETS } else { ic::SQUARES_FOUR }, 18.0, false, false, if g { "Ver como lista" } else { "Ver como cuadrícula" }, 1.0).clicked() {
                let s = Settings { library_grid: !g, ..app.cx.set.clone() };
                app.cx.act(Act::Set(Box::new(s)));
            }
        }
    });
    ui.add_space(22.0);
    let lib = std::mem::take(&mut app.lib);
    struct It<'a> {
        title: &'a str,
        sub: String,
        to: Route,
        art: Pic<'a>,
    }
    enum Pic<'a> {
        Liked,
        Mosaic(&'a [Track]),
        Url(&'a str, bool),
    }
    let mut v: Vec<It> = vec![];
    match app.lib_tab {
        0 => {
            v.push(It { title: "Me gusta", sub: count_songs(lib.favorites.len()), to: Route::Liked, art: Pic::Liked });
            v.extend(lib.playlists.iter().map(|p| It { title: &p.name, sub: count_songs(p.tracks.len()), to: Route::Playlist(p.id.clone()), art: Pic::Mosaic(&p.tracks) }));
            if !lib.recent.is_empty() {
                v.push(It { title: "Escuchado hace poco", sub: count_songs(lib.recent.len()), to: Route::Recent, art: Pic::Mosaic(&lib.recent) });
            }
        }
        1 => v.extend(lib.albums.iter().map(|a| It {
            title: &a.title,
            sub: a.year.map(|y| format!("{} · {y}", a.artist)).unwrap_or(a.artist.clone()),
            to: Route::Album(a.id.clone()),
            art: Pic::Url(&a.cover_url, false),
        })),
        _ => v.extend(lib.artists.iter().map(|a| It { title: &a.name, sub: "Artista".into(), to: Route::Artist(a.id.clone(), a.name.clone()), art: Pic::Url(a.picture.as_deref().unwrap_or(""), true) })),
    }
    let q = app.filter.trim().to_lowercase();
    if !q.is_empty() {
        v.retain(|i| format!("{} {}", i.title, i.sub).to_lowercase().contains(&q));
    }
    if v.is_empty() {
        let (i, t) = match (q.is_empty(), app.lib_tab) {
            (false, _) => (ic::MAGNIFYING_GLASS, "Nada coincide con tu búsqueda."),
            (_, 1) => (ic::DISC, "Guarda álbumes con el corazón de su página."),
            _ => (ic::USER, "Sigue a tus artistas desde su página."),
        };
        app.cx.empty(ui, i, t);
    }
    let draw = |c: &mut Cx, p: &egui::Painter, r: Rect, a: &Pic, rad: f32, h: f32| match a {
        Pic::Liked => c.liked_cover(p, r, rad),
        Pic::Mosaic(t) => c.collage(p, r, t, rad, 1.0),
        Pic::Url(u, round) => c.art(p, r, u, if *round { r.width() / 2.0 } else { rad }, 0.05 * h, 1.0),
    };
    if app.cx.set.library_grid {
        let round = app.lib_tab == 2;
        app.cx.grid(ui, v.len(), 170.0, 50.0, |c, u, r, i| {
            let it = &v[i];
            let (a, _, _) = c.card(u, r, u.id().with(("bib", i)), it.title, &it.sub, round, false, false, |c, p, q, h| draw(c, p, q, &it.art, 16.0, h));
            if a {
                c.act(Act::Go(it.to.clone()));
            }
        });
    } else {
        for (i, it) in v.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(w, 66.0), Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let res = app.cx.hit(ui, r, Id::new(("bl", i)));
            if res.hovered() {
                ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), cr(16.0), app.cx.pal.a(0.07));
            }
            let a = Rect::from_min_size(r.min + vec2(10.0, 8.0), Vec2::splat(50.0));
            draw(&mut app.cx, ui.painter(), a, &it.art, 11.0, 0.0);
            app.cx.text(ui.painter(), pos2(a.right() + 14.0, r.center().y - 0.5), Align2::LEFT_BOTTOM, it.title, F::Semi, 14.5, app.cx.pal.fg, w - 100.0);
            app.cx.text(ui.painter(), pos2(a.right() + 14.0, r.center().y + 1.0), Align2::LEFT_TOP, &it.sub, F::Reg, 12.6, app.cx.pal.a(0.58), w - 100.0);
            if res.clicked() {
                app.cx.act(Act::Go(it.to.clone()));
            }
        }
    }
    drop(v);
    app.lib = lib;
}
fn filter_box(app: &mut App, ui: &mut Ui, route: &Route, hint: &str) {
    if app.filter_for.as_ref() != Some(route) {
        app.filter_for = Some(route.clone());
        app.filter.clear();
    }
    let (r, _) = ui.allocate_exact_size(vec2(210.0, 36.0), Sense::hover());
    ui.painter().rect_filled(r, cr(18.0), app.cx.pal.a(0.08));
    app.cx.icon(ui.painter(), pos2(r.left() + 18.0, r.center().y), ic::MAGNIFYING_GLASS, 14.0, app.cx.pal.a(0.6), false);
    let mut t = std::mem::take(&mut app.filter);
    app.cx.field(ui, Rect::from_min_max(pos2(r.left() + 34.0, r.top()), pos2(r.right() - 12.0, r.bottom())), Id::new("filtro-lista"), &mut t, hint, 13.0);
    app.filter = t;
}

// ---------------- fichas ----------------

#[derive(Default)]
enum Art<'a> {
    #[default]
    Mosaic,
    Liked,
    Url(&'a str),
    Round(&'a str),
}
#[derive(Default)]
struct Head<'a> {
    kind: &'a str,
    title: &'a str,
    sub: &'a str,
    to: Option<Route>,
    chips: Vec<String>,
    tracks: &'a [Track],
    art: Art<'a>,
}

fn head(app: &mut App, ui: &mut Ui, h: Head, extra: impl FnOnce(&mut App, &mut Ui)) {
    let w = ui.available_width();
    let side = if w > 900.0 { 232.0 } else { 176.0 };
    ui.add_space(12.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, side + 26.0), Sense::hover());
    let p = ui.painter().clone();
    let a = Rect::from_min_size(r.min, Vec2::splat(side));
    let rad = if matches!(h.art, Art::Round(_)) { side / 2.0 } else { 22.0 };
    p.add(egui::epaint::RectShape::filled(a.translate(vec2(0.0, 12.0)).shrink(10.0), cr(rad - 6.0), Color32::from_black_alpha(130)).with_blur_width(34.0));
    match h.art {
        Art::Mosaic => app.cx.collage(&p, a, h.tracks, rad, 1.0),
        Art::Liked => app.cx.liked_cover(&p, a, rad),
        Art::Url(u) | Art::Round(u) => app.cx.art(&p, a, u, rad, 0.0, 1.0),
    }
    let x = a.right() + 30.0;
    let tw = r.right() - x;
    // El nombre se achica hasta caber en dos líneas.
    let mut size = if w > 900.0 { 58.0 } else { 38.0 };
    let g = loop {
        let g = app.cx.galley(&p, h.title, F::Bold, size, app.cx.pal.fg, tw, 2);
        if (g.rows.len() < 2 && !g.elided) || size <= 26.0 || (g.rows.len() == 2 && !g.elided && size <= 40.0) {
            break g;
        }
        size -= 4.0;
    };
    let mut chips = h.chips;
    if chips.is_empty() && !h.tracks.is_empty() {
        let ms: f64 = h.tracks.iter().map(|t| t.duration_ms).sum();
        chips.push(format!("{} · {}", count_songs(h.tracks.len()), fmt_length(ms)));
    }
    let hh = 20.0 + g.size().y + if h.sub.is_empty() { 0.0 } else { 26.0 } + if chips.is_empty() { 0.0 } else { 26.0 } + 60.0;
    let mut y = a.center().y - hh / 2.0;
    app.cx.text(&p, pos2(x + 2.0, y), Align2::LEFT_TOP, &h.kind.to_uppercase(), F::Bold, 11.5, app.cx.pal.a(0.62), tw);
    y += 20.0;
    let gh = g.size().y;
    p.galley(pos2(x, y), g, app.cx.pal.fg);
    y += gh + 4.0;
    if !h.sub.is_empty() {
        let live = h.to.is_some();
        if app.cx.link(ui, pos2(x + 2.0, y), h.sub, 15.0, tw, Id::new("ficha-sub"), live)
            && let Some(t) = h.to
        {
            app.cx.act(Act::Go(t));
        }
        y += 26.0;
    }
    if !chips.is_empty() {
        app.cx.text(&p, pos2(x + 2.0, y), Align2::LEFT_TOP, &chips.join("   ·   "), F::Reg, 13.2, app.cx.pal.a(0.62), tw);
        y += 26.0;
    }
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, y + 8.0), vec2(tw, 48.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    c.spacing_mut().item_spacing.x = 9.0;
    let any = !h.tracks.is_empty();
    // Botón redondo principal.
    let mine = any && app.cx.snap.current().is_some_and(|t| h.tracks.iter().any(|x| x.id == t.id));
    let (b, res) = c.allocate_exact_size(Vec2::splat(48.0), Sense::click());
    let k = app.cx.anim(res.id, res.hovered(), 0.14);
    let al = if any { 1.0 } else { 0.35 };
    p.circle_filled(b.center(), 23.0 + k, app.cx.pal.accent.gamma_multiply(al));
    let (i, ink) = (if mine && app.cx.snap.playing { ic::PAUSE } else { ic::PLAY }, app.cx.pal.on_accent.gamma_multiply(al));
    if mine && app.cx.snap.loading { app.cx.spinner(&p, b.center(), 9.0, ink) } else { app.cx.icon(&p, b.center(), i, 20.0, ink, true) }
    if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && any {
        if mine { app.cx.cmd(Cmd::Toggle) } else { app.cx.act(Act::Play(h.tracks.to_vec(), 0)) }
    }
    if any {
        if app.cx.pill(&mut c, ic::SHUFFLE, "", false, false).on_hover_text("Aleatorio").clicked() {
            app.cx.act(Act::Play(Rng::default().shuffled(h.tracks.to_vec()), 0));
        }
        if app.cx.pill(&mut c, ic::QUEUE, "", false, false).on_hover_text("Añadir a la cola").clicked() {
            app.cx.act(Act::Enqueue(h.tracks.to_vec()));
        }
    }
    extra(app, &mut c);
    ui.add_space(6.0);
}

/// Lista con su filtro.
fn list(app: &mut App, ui: &mut Ui, route: &Route, t: &[Track], numbered: bool, pl: Option<&str>, empty: &str) {
    if t.is_empty() {
        return app.cx.empty(ui, ic::MUSIC_NOTES, empty);
    }
    if t.len() > 6 {
        filter_box(app, ui, route, "Buscar en la lista");
        ui.add_space(12.0);
        let q = app.filter.trim().to_lowercase();
        if !q.is_empty() {
            let f: Vec<Track> = t.iter().filter(|x| format!("{} {} {}", x.title, x.artists, x.album.as_ref().map(|a| a.title.as_str()).unwrap_or("")).to_lowercase().contains(&q)).cloned().collect();
            if f.is_empty() {
                return app.cx.empty(ui, ic::MAGNIFYING_GLASS, "Nada coincide con tu búsqueda.");
            }
            return app.cx.rows(ui, &f, false, true, pl);
        }
    }
    app.cx.rows(ui, t, numbered, true, pl);
}

fn playlist(app: &mut App, ui: &mut Ui, r: &Route, id: &str) {
    let Some(i) = app.lib.playlists.iter().position(|p| p.id == id) else {
        return app.cx.empty(ui, ic::PLAYLIST, "Esta lista ya no existe.");
    };
    let pl = std::mem::take(&mut app.lib.playlists[i]);
    head(app, ui, Head { kind: "Lista", title: &pl.name, tracks: &pl.tracks, ..Default::default() }, |app, ui| {
        if let Some(mut s) = app.rename.take() {
            let (b, _) = ui.allocate_exact_size(vec2(230.0, 38.0), Sense::hover());
            ui.painter().rect_filled(b, cr(19.0), app.cx.pal.a(0.12));
            let res = app.cx.field(ui, b.shrink2(vec2(16.0, 0.0)), Id::new("renombrar"), &mut s, "Nombre de la lista", 14.0);
            let ok = app.cx.pill(ui, ic::CHECK, "", true, false).clicked() || (res.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if ok && !s.trim().is_empty() {
                app.cx.act(Act::Rename(pl.id.clone(), s.trim().into()));
            } else if !res.lost_focus() {
                app.rename = Some(s);
            }
        } else if app.cx.pill(ui, ic::PENCIL_SIMPLE, "", false, false).on_hover_text("Cambiar nombre").clicked() {
            app.rename = Some(pl.name.clone());
            ui.memory_mut(|m| m.request_focus(Id::new("renombrar")));
        }
        if app.cx.pill(ui, ic::TRASH, "", false, false).on_hover_text("Eliminar lista").clicked() {
            app.dialog = Some(Dialog::Confirm {
                title: "¿Eliminar esta lista?".into(),
                body: format!("«{}» se borrará de tu biblioteca. No se puede deshacer.", pl.name),
                yes: "Eliminar".into(),
                act: Act::DeleteList(pl.id.clone()),
            });
        }
    });
    list(app, ui, r, &pl.tracks, false, Some(&pl.id), "Añade canciones desde el menú ⋮ de cualquier canción.");
    app.lib.playlists[i] = pl;
}

fn remote(app: &mut App, ui: &mut Ui, r: &Route, key: &str, f: impl FnOnce() -> net::Res<Page> + Send + 'static) {
    if !app.pages.contains_key(key) {
        if app.pages.len() > 40 {
            app.pages.clear();
        }
        app.pages.insert(key.into(), Load::Wait(Job::run(&app.cx.ctx, f)));
    }
    let mut l = app.pages.remove(key).unwrap();
    if let Load::Wait(j) = &l
        && let Some(v) = j.take()
    {
        l = v.map(Load::Done).unwrap_or(Load::Failed);
    }
    match &l {
        Load::Wait(_) => {
            let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 380.0), Sense::hover());
            app.cx.spinner(ui.painter(), q.center(), 14.0, app.cx.pal.a(0.7));
        }
        Load::Failed => {
            app.cx.empty(ui, ic::MUSIC_NOTES, "No se pudo cargar. Revisa tu conexión.");
            let mut again = false;
            ui.vertical_centered(|ui| again = app.cx.pill(ui, ic::REPEAT, "Reintentar", false, false).clicked());
            if again {
                return;
            }
        }
        Load::Done(Page::Album(a)) => {
            let ms: f64 = a.tracks.iter().map(|t| t.duration_ms).sum();
            let mut chips: Vec<String> = a.year.iter().map(|y| y.to_string()).chain(a.genre.clone()).collect();
            chips.push(format!("{} · {}", count_songs(a.tracks.len()), fmt_length(ms)));
            let kind = match a.kind.as_deref() {
                Some("single") => "Sencillo",
                Some("ep") => "EP",
                _ => "Álbum",
            };
            let to = a.artist_id.clone().map(|i| Route::Artist(i, a.artist.clone()));
            head(app, ui, Head { kind, title: &a.title, sub: &a.artist, to, chips, tracks: &a.tracks, art: Art::Url(&a.cover_url) }, |app, ui| {
                let on = app.cx.albums.contains(&a.id);
                if app.cx.pill(ui, ic::HEART, "", false, on).on_hover_text(if on { "Quitar de tu biblioteca" } else { "Guardar en tu biblioteca" }).clicked() {
                    app.cx.act(Act::SaveAlbum(a.clone()));
                }
            });
            list(app, ui, r, &a.tracks, true, None, "Este álbum no tiene canciones disponibles.");
        }
        Load::Done(Page::Remote(p)) => {
            let sub = if p.description.is_empty() { p.author.as_deref().unwrap_or("") } else { &p.description };
            head(app, ui, Head { kind: "Lista", title: &p.title, sub, tracks: &p.tracks, art: Art::Url(&p.cover_url), ..Default::default() }, |app, ui| {
                if app.cx.pill(ui, ic::PLUS, "Guardar copia", false, false).clicked() {
                    app.cx.act(Act::NewList { name: p.title.clone(), tracks: p.tracks.clone(), open: false, imported: false });
                }
            });
            list(app, ui, r, &p.tracks, false, None, "Esta lista no tiene canciones disponibles.");
        }
        Load::Done(Page::Artist(a)) => artist(app, ui, a),
    }
    app.pages.insert(key.into(), l);
}

fn artist(app: &mut App, ui: &mut Ui, a: &Artist) {
    let mut chips = vec![];
    if let Some(f) = a.fans {
        chips.push(format!("{} fans", thousands(f)));
    }
    if !a.albums.is_empty() {
        chips.push(format!("{} lanzamientos", a.albums.len()));
    }
    let pic = a.picture.as_deref().or(a.top.first().map(|t| t.cover_url.as_str())).unwrap_or("");
    head(app, ui, Head { kind: "Artista", title: &a.name, chips, tracks: &a.top, art: Art::Round(pic), ..Default::default() }, |app, ui| {
        let on = app.cx.follows.contains(&a.id);
        if app.cx.pill(ui, if on { ic::CHECK } else { ic::PLUS }, if on { "Siguiendo" } else { "Seguir" }, false, on).clicked() {
            app.cx.act(Act::Follow(a.clone()));
        }
        if let Some(t) = a.top.first()
            && app.cx.pill(ui, ic::RADIO, "Radio", false, false).clicked()
        {
            app.cx.act(Act::Radio(t.clone()));
        }
    });
    if !a.top.is_empty() {
        app.cx.heading(ui, "Populares");
        let n = if app.artist_all { a.top.len() } else { a.top.len().min(5) };
        app.cx.rows(ui, &a.top[..n], false, true, None);
        if a.top.len() > 5 {
            ui.add_space(8.0);
            if app.cx.pill(ui, ic::CARET_DOWN, if app.artist_all { "Ver menos" } else { "Ver más" }, false, false).clicked() {
                app.artist_all = !app.artist_all;
            }
        }
        ui.add_space(20.0);
    }
    if !a.albums.is_empty() {
        app.cx.heading(ui, "Discografía");
        if let Some(n) = app.cx.segment(ui, "disco", &["Todo", "Álbumes", "Sencillos y EP"], app.artist_filter) {
            app.artist_filter = n;
        }
        ui.add_space(16.0);
        let f = app.artist_filter;
        let v: Vec<&Album> = a.albums.iter().filter(|x| f == 0 || (f == 2) == matches!(x.kind.as_deref(), Some("single" | "ep"))).collect();
        app.cx.grid(ui, v.len(), 170.0, 50.0, |c, u, r, i| c.album_card(u, r, u.id().with(("dis", i)), v[i]));
        ui.add_space(12.0);
    }
    if !a.related.is_empty() {
        let v = &a.related;
        app.cx.shelf(ui, &format!("rel-{}", a.id), "Artistas similares", "", "", v.len(), CARD, CARD + 50.0, |c, u, r, i| c.artist_card(u, r, u.id().with(i), &v[i]));
    }
}
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push('.');
        }
        o.push(c);
    }
    o
}
