//! Ajustes: ventana de cristal con buscador, secciones a la izquierda y opciones.
use super::{Act, App, Dialog, art, player::EFFECTS, w::*};
use crate::{theme::{self, ACCENTS}, types::*, updater};
use eframe::egui::{self, Align2, Color32, Id, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

const COUNTRIES: &[(&str, &str)] = &[
    ("us", "Estados Unidos"), ("mx", "México"), ("es", "España"), ("pe", "Perú"), ("co", "Colombia"), ("ar", "Argentina"),
    ("cl", "Chile"), ("ec", "Ecuador"), ("gb", "Reino Unido"), ("br", "Brasil"), ("fr", "Francia"), ("de", "Alemania"),
];
const TABS: &[(&str, &str, &str)] = &[
    ("Cuenta", ic::USER, "Tu biblioteca, igual en la PC y en el celular."),
    ("Reproducción", ic::PLAY, "Comportamiento de la cola, acciones de clic y transiciones."),
    ("Audio", ic::HEADPHONES, "Volumen y dispositivo de salida."),
    ("Superposición", ic::PICTURE_IN_PICTURE, "Una píldora flotante con la canción, encima de cualquier ventana."),
    ("Letras", ic::MICROPHONE_STAGE, "Cómo se ve la letra sincronizada."),
    ("Atajos", ic::KEYBOARD, "Teclas para controlar la música sin el ratón."),
    ("Apariencia", ic::PALETTE, "Tema, fondo y color de énfasis. Los textos se ajustan solos para leerse bien."),
    ("Personalización", ic::PAINT_BRUSH, "Carátulas y movimiento."),
    ("Almacenamiento", ic::HARD_DRIVES, "Datos guardados en este equipo."),
    ("Acerca de", ic::INFO, "PoP Music para PC, nativo en Rust."),
];

struct Rows<'a> {
    app: &'a mut App,
    ui: &'a mut Ui,
    q: String,
    tab: usize,
    s: Settings,
    shown: usize,
}
impl Rows<'_> {
    /// Fila con título y explicación; el control va a la derecha.
    fn row(&mut self, title: &str, hint: &str, words: &str, f: impl FnOnce(&mut App, &mut Ui, &mut Settings)) {
        self.block(title, hint, words, 0.0, f);
    }
    fn block(&mut self, title: &str, hint: &str, words: &str, extra: f32, f: impl FnOnce(&mut App, &mut Ui, &mut Settings)) {
        if !self.q.is_empty() && !format!("{title} {hint} {words} {}", TABS[self.tab].0).to_lowercase().contains(&self.q) {
            return;
        }
        if self.shown == 0 {
            let (r, _) = self.ui.allocate_exact_size(vec2(self.ui.available_width(), 78.0), Sense::hover());
            let c = &self.app.cx;
            c.text(self.ui.painter(), r.min + vec2(0.0, 8.0), Align2::LEFT_TOP, TABS[self.tab].0, F::Bold, 24.0, c.pal.fg, r.width());
            c.text(self.ui.painter(), r.min + vec2(0.0, 42.0), Align2::LEFT_TOP, TABS[self.tab].2, F::Reg, 13.2, c.pal.a(0.6), r.width());
        }
        self.shown += 1;
        let w = self.ui.available_width();
        let h = 66.0 + extra;
        let (r, _) = self.ui.allocate_exact_size(vec2(w, h + 8.0), Sense::hover());
        let r = Rect::from_min_size(r.min, vec2(w, h));
        let c = &self.app.cx;
        let p = self.ui.painter();
        p.rect_filled(r, cr(16.0), c.pal.a(0.055));
        let tw = if extra > 0.0 { w - 36.0 } else { w * 0.52 };
        let y = r.top() + 33.0;
        if hint.is_empty() {
            c.text(p, pos2(r.left() + 18.0, y), Align2::LEFT_CENTER, title, F::Semi, 14.0, c.pal.fg, tw);
        } else {
            c.text(p, pos2(r.left() + 18.0, y - 1.0), Align2::LEFT_BOTTOM, title, F::Semi, 14.0, c.pal.fg, tw);
            c.text(p, pos2(r.left() + 18.0, y + 2.0), Align2::LEFT_TOP, hint, F::Reg, 12.2, c.pal.a(0.58), tw);
        }
        let (area, lay) = if extra > 0.0 {
            (Rect::from_min_max(pos2(r.left() + 18.0, r.top() + 60.0), r.max - vec2(18.0, 12.0)), egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true))
        } else {
            (Rect::from_min_max(r.min, r.max - vec2(18.0, 0.0)), egui::Layout::right_to_left(egui::Align::Center))
        };
        let mut u = self.ui.new_child(egui::UiBuilder::new().max_rect(area).layout(lay).id_salt((self.tab, title)));
        f(self.app, &mut u, &mut self.s);
    }
    fn switch(&mut self, title: &str, hint: &str, words: &str, get: impl Fn(&mut Settings) -> &mut bool) {
        self.row(title, hint, words, |a, ui, s| {
            let b = get(s);
            if a.cx.switch(ui, *b) {
                *b = !*b;
            }
        });
    }
    fn choice(&mut self, title: &str, hint: &str, words: &str, opts: &[(&str, &str)], get: impl Fn(&mut Settings) -> &mut String) {
        self.row(title, hint, words, |a, ui, s| {
            let v = get(s);
            let i = opts.iter().position(|o| o.0 == v).unwrap_or(0);
            if let Some(n) = a.cx.segment(ui, title, &opts.iter().map(|o| o.1).collect::<Vec<_>>(), i) {
                *v = opts[n].0.into();
            }
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn slide(&mut self, title: &str, hint: &str, words: &str, v: f32, (lo, hi, step): (f32, f32, f32), label: String, set: impl FnOnce(&mut Settings, f32)) {
        self.row(title, hint, words, |a, ui, s| {
            let (l, _) = ui.allocate_exact_size(vec2(64.0, 30.0), Sense::hover());
            a.cx.text(ui.painter(), l.right_center(), Align2::RIGHT_CENTER, &label, F::Semi, 13.0, a.cx.pal.a(0.8), 64.0);
            ui.add_space(10.0);
            let (r, _) = ui.allocate_exact_size(vec2(180.0, 12.0), Sense::hover());
            if let Some(k) = a.cx.slider(ui, r, Id::new(("aj", title)), (v - lo) / (hi - lo), 1.0) {
                set(s, ((lo + k * (hi - lo)) / step).round() * step);
            }
        });
    }
    fn pick(&mut self, title: &str, hint: &str, words: &str, opts: &[(String, String)], get: impl Fn(&mut Settings) -> &mut String) {
        self.row(title, hint, words, |a, ui, s| {
            let v = get(s);
            let name = opts.iter().find(|o| o.0 == *v).or(opts.first()).map(|o| o.1.clone()).unwrap_or_default();
            let short: String = if name.chars().count() > 30 { name.chars().take(29).chain(['…']).collect() } else { name };
            let b = a.cx.pill(ui, ic::CARET_DOWN, &short, false, false);
            egui::Popup::menu(&b).gap(6.0).show(|ui| {
                ui.set_min_width(220.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    for (k, l) in opts {
                        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width().max(220.0), 34.0), Sense::click());
                        if res.hovered() || k == v {
                            ui.painter().rect_filled(r, cr(9.0), a.cx.pal.a(if k == v { 0.14 } else { 0.08 }));
                        }
                        a.cx.text(ui.painter(), r.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, l, F::Reg, 13.2, a.cx.pal.fg, r.width() - 20.0);
                        if res.clicked() {
                            *v = k.clone();
                            ui.close();
                        }
                    }
                });
            });
        });
    }
    fn button(&mut self, title: &str, hint: &str, label: &str, act: Act) {
        self.row(title, hint, "borrar", |a, ui, _| {
            if a.cx.pill(ui, "", label, false, false).clicked() {
                a.cx.act(act);
            }
        });
    }
    fn keys(&mut self, title: &str, keys: &[&str]) {
        self.row(title, "", "teclado tecla", |a, ui, _| {
            for k in keys.iter().rev() {
                let g = a.cx.galley(ui.painter(), k, F::Semi, 12.5, a.cx.pal.fg, 90.0, 1);
                let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::hover());
                ui.painter().rect_filled(r, cr(8.0), a.cx.pal.a(0.12));
                ui.painter().rect_stroke(r, cr(8.0), Stroke::new(1.0, a.cx.pal.a(0.12)), StrokeKind::Inside);
                ui.painter().galley(r.center() - g.size() / 2.0, g, a.cx.pal.fg);
                ui.add_space(6.0);
            }
        });
    }
}

pub fn modal(app: &mut App, ctx: &egui::Context, all: Rect) {
    let k = app.cx.anim(Id::new("ajustes"), app.settings_open, 0.2);
    if k <= 0.0 {
        return;
    }
    super::layer(ctx, "ajustes-velo", Order::Foreground, all, |ui| {
        app.cx.glass.veil(ui.painter(), all, (-1.0, -0.5), app.cx.pal.bg, 0.45, k);
        if ui.interact(all, Id::new("aj-fuera"), Sense::click_and_drag()).clicked() {
            app.settings_open = false;
        }
    });
    let size = vec2((all.width() - 60.0).min(940.0), (all.height() - 80.0).min(680.0));
    let r = Rect::from_center_size(all.center() + vec2(0.0, (1.0 - k) * 16.0), size);
    super::layer(ctx, "ajustes", Order::Foreground, r, |ui| {
        ui.interact(r, Id::new("aj-dentro"), Sense::click_and_drag());
        let p = ui.painter().clone();
        app.cx.pane(&p, r, 26.0, k);
        ui.multiply_opacity(k);
        let nav = Rect::from_min_max(r.min + vec2(14.0, 16.0), pos2(r.left() + 226.0, r.bottom() - 14.0));
        // Buscador de ajustes.
        let f = Rect::from_min_size(nav.min, vec2(nav.width(), 38.0));
        ui.painter().rect_filled(f, cr(19.0), app.cx.pal.a(0.08));
        app.cx.icon(ui.painter(), f.left_center() + vec2(19.0, 0.0), ic::MAGNIFYING_GLASS, 14.0, app.cx.pal.a(0.6), false);
        let mut q = std::mem::take(&mut app.settings_query);
        app.cx.field(ui, Rect::from_min_max(f.min + vec2(36.0, 0.0), f.max - vec2(12.0, 0.0)), Id::new("buscar-ajuste"), &mut q, "Buscar ajustes", 13.2);
        app.settings_query = q;
        for (i, (l, icon, _)) in TABS.iter().enumerate() {
            let b = Rect::from_min_size(nav.min + vec2(0.0, 54.0 + i as f32 * 43.0), vec2(nav.width(), 40.0));
            let res = app.cx.hit(ui, b, Id::new(("aj-tab", i)));
            let on = i == app.settings_tab && app.settings_query.is_empty();
            let (h, s) = (app.cx.anim(res.id.with("h"), res.hovered(), 0.12), app.cx.anim(res.id.with("s"), on, 0.18));
            ui.painter().rect_filled(b, cr(13.0), app.cx.pal.a(0.06 * h * (1.0 - s) + 0.13 * s));
            let ink = app.cx.pal.a(0.68 + 0.32 * h.max(s));
            app.cx.icon(ui.painter(), b.left_center() + vec2(22.0, 0.0), icon, 17.0, ink, on);
            app.cx.text(ui.painter(), b.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, l, F::Semi, 13.6, ink, 150.0);
            if res.clicked() {
                app.settings_tab = i;
                app.settings_query.clear();
            }
        }
        let body = Rect::from_min_max(pos2(nav.right() + 20.0, r.top() + 8.0), r.max - vec2(10.0, 8.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(body));
        c.set_clip_rect(body);
        let q = app.settings_query.trim().to_lowercase();
        let before = app.cx.set.clone();
        let mut s = before.clone();
        let one = app.settings_tab;
        egui::ScrollArea::vertical().id_salt(("aj", one, &q)).auto_shrink(false).show(&mut c, |ui| {
            ui.set_width(body.width() - 14.0);
            ui.add_space(10.0);
            let mut any = false;
            for tab in 0..TABS.len() {
                if q.is_empty() && tab != one {
                    continue;
                }
                let mut rows = Rows { app, ui, q: q.clone(), tab, s: s.clone(), shown: 0 };
                section(&mut rows);
                any |= rows.shown > 0;
                s = rows.s;
                ui.add_space(10.0);
            }
            if !any {
                app.cx.empty(ui, ic::MAGNIFYING_GLASS, "Ningún ajuste coincide.");
            }
        });
        if s != before {
            app.cx.act(Act::Set(Box::new(s)));
        }
        if app.cx.icon_btn(ui, pos2(r.right() - 30.0, r.top() + 30.0), 34.0, ic::X, 14.0, false, false, "Cerrar (Esc)", 1.0).clicked() {
            app.settings_open = false;
        }
    });
}

fn section(r: &mut Rows) {
    let s = r.s.clone();
    if r.tab == 0 {
        return account(r);
    }
    match r.tab - 1 {
        0 => {
            r.switch("Canciones similares al acabar", "Cuando la cola termina, sigue con música parecida.", "radio autoplay infinito", |s| &mut s.auto_radio);
            r.choice("Doble clic en una canción", "Qué pasa en las listas.", "", &[("play", "Reproducir"), ("queue", "Añadir a la cola")], |s| &mut s.double_click);
            r.choice("Al abrir la aplicación", "Retoma la última cola o empieza sin nada.", "inicio arranque", &[("resume", "Última cola"), ("empty", "Vacío")], |s| &mut s.startup);
            r.switch("Seguir con la cola", "Al terminar una canción pasa a la siguiente.", "autoplay", |s| &mut s.autoplay);
            let l = if s.crossfade > 0.0 { format!("{} s", s.crossfade) } else { "No".into() };
            r.slide("Transición", "Fundido al final de cada canción.", "crossfade fundido", s.crossfade, (0.0, 8.0, 1.0), l, |s, v| s.crossfade = v);
            let c: Vec<_> = COUNTRIES.iter().map(|c| (c.0.to_string(), c.1.to_string())).collect();
            r.pick("País del catálogo", "Para el top del inicio.", "region", &c, |s| &mut s.country);
        }
        1 => {
            r.slide("Volumen", "", "", s.volume, (0.0, 1.0, 0.01), format!("{}%", (s.volume * 100.0).round()), |s, v| s.volume = v);
            let mut d = vec![(String::new(), "Predeterminado del sistema".to_string())];
            d.extend(r.app.devices.iter().map(|x| (x.clone(), x.clone())));
            r.pick("Dispositivo de salida", "Por dónde suena la música.", "altavoz auriculares salida", &d, |s| &mut s.output_device);
        }
        2 => {
            r.switch("Activar superposición", "Se muestra y oculta también con Alt+Mayús+O.", "overlay flotante segundo plano", |s| &mut s.overlay);
            r.switch("Mostrar al minimizar", "Aparece sola si algo está sonando.", "overlay", |s| &mut s.overlay_on_minimize);
            r.choice("Posición", "Parte superior de la pantalla.", "", &[("left", "Izquierda"), ("center", "Centro"), ("right", "Derecha")], |s| &mut s.overlay_anchor);
        }
        3 => {
            r.block("Efecto", "Cómo se anima la letra mientras suena.", "karaoke animacion palabra neon ola chispas", 96.0, |a, ui, s| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                for (fx, name, hint) in EFFECTS {
                    if a.cx.pill(ui, "", name, false, s.lyrics_effect == *fx).on_hover_text(*hint).clicked() {
                        s.lyrics_effect = *fx;
                    }
                }
            });
            r.choice("Tamaño del texto", "", "letra", &[("m", "Mediano"), ("l", "Grande"), ("xl", "Enorme")], |s| &mut s.lyrics_size);
            r.switch("Atenuar líneas lejanas", "Resalta la línea que está sonando.", "desenfocar", |s| &mut s.lyrics_blur);
            r.slide("Sincronización", "Si la letra no coincide con el audio.", "adelantar atrasar", s.lyrics_offset as f32, (-3000.0, 3000.0, 250.0), format!("{:+.2} s", s.lyrics_offset / 1000.0), |s, v| s.lyrics_offset = v as f64);
        }
        4 => {
            for (t, k) in [
                ("Reproducir o pausar", &["Espacio"][..]), ("Siguiente canción", &["Ctrl", "→"]), ("Canción anterior", &["Ctrl", "←"]), ("Buscar", &["Ctrl", "K"]),
                ("Letra a pantalla completa", &["L"]), ("Atrás", &["Alt", "←"]), ("Mostrar u ocultar la superposición", &["Alt", "Mayús", "O"]), ("Cerrar lo que esté abierto", &["Esc"]),
            ] {
                r.keys(t, k);
            }
        }
        5 => {
            r.row("Tema", "La apariencia general.", "claro oscuro sistema", |a, ui, s| {
                let m = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];
                let i = m.iter().position(|x| *x == s.theme).unwrap_or(2);
                if let Some(n) = a.cx.segment(ui, "tema", &["Sistema", "Claro", "Oscuro"], i) {
                    s.theme = m[n];
                }
            });
            let l = if s.backdrop < 0.02 { "Liso".into() } else { format!("{}%", (s.backdrop * 100.0).round()) };
            r.slide("Fondo con la carátula", "El color de la canción tiñe toda la app.", "fondo negro color desenfoque", s.backdrop, (0.0, 1.0, 0.05), l, |s, v| s.backdrop = v);
            r.block("Color de énfasis", "Para el logo, los botones principales y los indicadores.", "acento color", 128.0, |a, ui, s| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for (n, v) in ACCENTS {
                    let col = theme::hex_to_rgb(v).map(art::c32).unwrap_or(if a.cx.pal.dark { Color32::from_gray(236) } else { Color32::from_gray(26) });
                    let g = a.cx.galley(ui.painter(), n, F::Semi, 12.6, a.cx.pal.fg, 120.0, 1);
                    let (b, res) = ui.allocate_exact_size(vec2(g.size().x + 42.0, 32.0), Sense::click());
                    let on = s.accent == *v;
                    ui.painter().rect_filled(b, cr(16.0), a.cx.pal.a(if on { 0.18 } else if res.hovered() { 0.12 } else { 0.07 }));
                    ui.painter().circle_filled(b.left_center() + vec2(17.0, 0.0), 7.5, col);
                    ui.painter().galley(pos2(b.left() + 31.0, b.center().y - g.size().y / 2.0), g, a.cx.pal.fg);
                    if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        s.accent = v.to_string();
                    }
                }
                let mut c = theme::hex_to_rgb(&s.accent).map(|c| c.map(|v| v as u8)).unwrap_or([138, 92, 255]);
                ui.spacing_mut().interact_size = vec2(44.0, 30.0);
                if egui::color_picker::color_edit_button_srgb(ui, &mut c).on_hover_text("Elige cualquier color").changed() {
                    s.accent = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                }
            });
        }
        6 => {
            r.row("Calidad de las carátulas", "Más resolución usa más datos.", "hd imagen", |a, ui, s| {
                let v = [600, 1000, 1400];
                let i = v.iter().position(|x| *x == s.art_quality).unwrap_or(1);
                if let Some(n) = a.cx.segment(ui, "cal", &["Normal", "HD", "Máxima"], i) {
                    s.art_quality = v[n];
                }
            });
            r.switch("Reducir animaciones", "Quita los movimientos.", "", |s| &mut s.reduce_motion);
        }
        7 => {
            let size = r.app.cache_bytes.map(|b| format!("Ocupa {:.1} MB.", b as f64 / 1048576.0)).unwrap_or("Calculando…".into());
            let mut clear = false;
            r.row("Caché de carátulas", &size, "", |a, ui, _| clear = a.cx.pill(ui, "", "Vaciar", false, false).clicked());
            if clear {
                art::clear_cache();
                r.app.cache_bytes = Some(0);
            }
            let (rec, fav, pl) = (r.app.lib.recent.len(), r.app.lib.favorites.len(), r.app.lib.playlists.len());
            r.button("Historial de escucha", &format!("{rec} canciones. Se usa para tus recomendaciones."), "Borrar", Act::ClearRecent);
            r.button("Búsquedas recientes", "", "Borrar", Act::ClearSearches);
            let d = Dialog::Confirm {
                title: "¿Borrar toda la biblioteca?".into(),
                body: if r.app.acc.session.is_some() {
                    "Se borra aquí, en tu cuenta y en tu celular. No se puede deshacer.".into()
                } else {
                    "Se borran tus me gusta, listas, álbumes, artistas e historial. No se puede deshacer.".into()
                },
                yes: "Borrar todo".into(),
                act: Act::ClearLibrary,
            };
            r.button("Biblioteca local", &format!("{fav} me gusta · {pl} listas"), "Borrar todo", Act::Ask(Box::new(d)));
        }
        _ => {
            let note = if r.app.update_note.is_empty() { "Se comprueba sola al abrir y cada 6 horas.".into() } else { r.app.update_note.clone() };
            r.row(&format!("PoP Music {}", updater::VERSION), &note, "version actualizar", |a, ui, _| {
                if a.cx.pill(ui, "", "Buscar actualizaciones", false, false).clicked() {
                    a.cx.act(Act::CheckUpdate);
                }
            });
            r.row("Música sin anuncios, letras y carátulas en HD", "Catálogo: Deezer e iTunes · Letras: LrcLib y NetEase · Audio: yt-dlp", "creditos", |_, _, _| {});
        }
    }
}

fn account(r: &mut Rows) {
    if !crate::account::available() {
        r.row("No disponible", "Esta copia se compiló sin los datos de la nube.", "google cuenta", |_, _, _| {});
        return;
    }
    let (me, waiting, err) = (r.app.acc.session.clone(), r.app.acc.entering.is_some(), r.app.acc.error.clone());
    let Some(me) = me else {
        let hint = if waiting {
            "Se abrió tu navegador. Elige tu cuenta y vuelve aquí.".into()
        } else if err.is_empty() {
            "Usa la misma cuenta que en la app del celular.".into()
        } else {
            err
        };
        r.row("Entrar con Google", &hint, "google cuenta sesion login", |a, ui, _| {
            if a.cx.pill(ui, "", if waiting { "Cancelar" } else { "Entrar" }, !waiting, false).clicked() {
                a.cx.act(Act::SignIn);
            }
        });
        r.row("Qué se guarda", "Me gusta, listas, álbumes y artistas. La primera vez se juntan sin borrar nada.", "nube", |_, _, _| {});
        return;
    };
    r.row(me.short(), &me.email, "google cuenta sesion salir", |a, ui, _| {
        if a.cx.pill(ui, "", "Cerrar sesión", false, false).clicked() {
            a.cx.act(Act::SignOut);
        }
    });
    let (g, a) = (r.app.lib.taste("genres").join(", "), r.app.lib.taste("artists").join(", "));
    let taste = [g, a].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
    r.row("Tus gustos", if taste.is_empty() { "Elígelos en la app del celular y aparecerán aquí." } else { &taste }, "generos artistas", |_, _, _| {});
    // Las pasadas rutinarias duran un instante: no se anuncian.
    let busy = r.app.acc.job.is_some() && r.app.acc.tried.is_some_and(|t| t.elapsed().as_secs_f32() > 0.8);
    let hint = match r.app.acc.done {
        _ if !err.is_empty() => format!("{err}. Se reintenta sola."),
        None => "Sincronizando…".into(),
        Some(t) if t.elapsed().as_secs() < 60 => "Al día.".into(),
        Some(t) => format!("Al día hace {} min.", t.elapsed().as_secs() / 60),
    };
    r.row("Biblioteca en la nube", &hint, "sincronizar", |a, ui, _| {
        if a.cx.pill(ui, "", if busy { "Sincronizando…" } else { "Sincronizar ahora" }, false, false).clicked() && !busy {
            a.cx.act(Act::Sync);
        }
    });
}
