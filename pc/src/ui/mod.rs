//! Aplicación: estado, navegación y los tres bloques de cristal (barra lateral,
//! barra superior y reproductor) flotando sobre el contenido.
#![allow(deprecated)]
pub mod art;
pub mod dialogs;
pub mod glass;
pub mod overlay;
pub mod pages;
pub mod player;
pub mod settings;
#[cfg(feature = "prueba")]
pub mod script;
pub mod w;

use crate::{
    account::{self, Account},
    engine::{self, Cmd, Event, Handle},
    importer, net, recommend, store,
    theme,
    types::*,
    updater,
};
use crossbeam_channel::Receiver;
use eframe::egui::{
    self, Align2, Color32, FontData, FontDefinitions, FontFamily, Id, Key, Modifiers, Order, Rect, ResizeDirection, Sense, Stroke, Ui, Vec2, ViewportCommand,
    pos2, vec2,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, atomic::AtomicU32},
    time::{Duration, Instant},
};
use w::*;

pub const GAP: f32 = 10.0;
pub const PLAYER_H: f32 = 78.0;
const TOP_H: f32 = 64.0;

#[derive(Clone, PartialEq, Debug)]
pub enum Route {
    Home,
    Search,
    Library,
    Liked,
    Recent,
    Playlist(String),
    Album(String),
    Artist(String, String),
    Remote(String),
}

/// Lo que piden las pantallas; se aplica al final del fotograma.
#[derive(Clone)]
pub enum Act {
    Cmd(CmdBox),
    Play(Vec<Track>, usize),
    PlayAlbum(String),
    Enqueue(Vec<Track>),
    PlayNext(Track),
    Radio(Track),
    Fav(Track),
    AddTo(String, Track),
    RemoveFrom(String, String),
    NewList { name: String, tracks: Vec<Track>, open: bool, imported: bool },
    Rename(String, String),
    DeleteList(String),
    SaveAlbum(Album),
    Follow(Artist),
    Go(Route),
    Back,
    Full(bool),
    Queue,
    Settings,
    Ask(Box<Dialog>),
    Set(Box<Settings>),
    ClearRecent,
    ClearLibrary,
    ClearSearches,
    CheckUpdate,
    SignIn,
    SignOut,
    Sync,
    /// Abre Ajustes en la cuenta.
    Account,
    Toast(String, String),
}
/// `Cmd` lleva datos que no se copian (audio abierto): se envuelve.
#[derive(Clone)]
pub struct CmdBox(Arc<Mutex<Option<Cmd>>>);
impl Act {
    #[allow(non_snake_case)]
    pub fn cmd(c: Cmd) -> Act {
        Act::Cmd(CmdBox(Arc::new(Mutex::new(Some(c)))))
    }
}

#[derive(Clone)]
pub enum Dialog {
    New { import: bool, text: String, error: String, for_track: Option<Track> },
    Confirm { title: String, body: String, yes: String, act: Act },
    Update { info: updater::Update },
}
pub struct Menu {
    pub track: Track,
    pub list: Option<String>,
    pub pos: egui::Pos2,
    pub at: f64,
    /// Mostrando la elección de lista.
    pub pick: bool,
}

/// Trabajo en segundo plano cuyo resultado se recoge al dibujar.
pub struct Job<T>(Arc<Mutex<Option<T>>>);
impl<T: Send + 'static> Job<T> {
    pub fn run(ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) -> Self {
        let (slot, ctx) = (Arc::new(Mutex::new(None)), ctx.clone());
        let s = slot.clone();
        std::thread::spawn(move || {
            let v = f();
            *s.lock().unwrap() = Some(v);
            ctx.request_repaint();
        });
        Self(slot)
    }
    pub fn take(&self) -> Option<T> {
        self.0.lock().unwrap().take()
    }
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct FeedDisk {
    key: String,
    sections: Vec<recommend::Section>,
}
pub struct Feed {
    key: String,
    at: Instant,
    pub sections: Vec<recommend::Section>,
    ready: Vec<recommend::Section>,
    engine: Option<recommend::Engine>,
    job: Option<Job<(recommend::Engine, Vec<recommend::Section>)>>,
    /// Feed nuevo que sustituirá al actual cuando tenga contenido.
    fresh: bool,
    stalled: Option<Instant>,
}

pub enum Page {
    Album(Album),
    Artist(Artist),
    Remote(RemotePlaylist),
}
pub enum Load {
    Wait(Job<net::Res<Page>>),
    Done(Page),
    Failed,
}

#[derive(Default)]
pub struct Search {
    pub text: String,
    shown: String,
    typed: f64,
    pub data: SearchAll,
    pub error: bool,
    job: Option<(String, Job<net::Res<SearchAll>>)>,
    pub open: bool,
    pub filter: usize,
    pub history: Vec<String>,
}

pub struct Toast {
    pub title: String,
    pub body: String,
    pub at: f64,
}

pub enum UpState {
    Idle,
    Downloading(Arc<AtomicU32>, Job<net::Res<std::path::PathBuf>>),
    Installing,
    Failed,
}

pub struct App {
    pub cx: Cx,
    pub eng: Handle,
    ev: Receiver<Event>,
    pub lib: Library,
    pub acc: Account,
    pub history: Vec<Route>,
    pub feed: Feed,
    pub search: Search,
    pub pages: HashMap<String, Load>,
    pub ly: player::Lyrics,
    pub full: bool,
    pub queue_open: bool,
    pub settings_open: bool,
    pub settings_tab: usize,
    pub settings_query: String,
    pub dialog: Option<Dialog>,
    pub import: Option<(Arc<(AtomicU32, AtomicU32)>, Job<net::Res<importer::Imported>>)>,
    pub filter: String,
    pub filter_for: Option<Route>,
    pub artist_all: bool,
    pub artist_filter: usize,
    pub lib_tab: usize,
    pub rename: Option<String>,
    toasts: Vec<Toast>,
    look_for: String,
    look_job: Option<Job<Option<art::Look>>>,
    backs: [Arc<glass::Backdrop>; 2],
    back_at: f64,
    song_from: Color32,
    song_to: Color32,
    plays: Vec<Job<Option<Vec<Track>>>>,
    update_job: Option<(bool, Job<net::Res<Option<updater::Update>>>)>,
    update_at: Instant,
    pub up_state: UpState,
    pub update_note: String,
    pub cache_job: Option<Job<u64>>,
    pub cache_bytes: Option<u64>,
    pub devices: Vec<String>,
    pub over: overlay::Overlay,
    #[cfg(windows)]
    media: Option<crate::win::Media>,
    #[cfg(feature = "prueba")]
    script: script::Script,
    maximized: bool,
    geometry: [f32; 4],
    save_at: Option<Instant>,
    side: bool,
    first: bool,
    last_frame: Instant,
}

fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    let mut add = |name: &str, file: &str| match std::fs::read(dir.join(file)) {
        Ok(b) => {
            f.font_data.insert(name.into(), Arc::new(FontData::from_owned(b)));
            true
        }
        Err(_) => false,
    };
    let ok = [add("reg", "segoeui.ttf"), add("semi", "seguisb.ttf"), add("bold", "segoeuib.ttf")];
    f.font_data.insert("icon".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Bold.font_bytes())));
    f.font_data.insert("fill".into(), Arc::new(FontData::from_static(egui_phosphor::Variant::Fill.font_bytes())));
    let base = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (n, fam) in [("reg", FontFamily::Proportional), ("semi", FontFamily::Name("semi".into())), ("bold", FontFamily::Name("bold".into()))] {
        let mut v = base.clone();
        let has = ok[["reg", "semi", "bold"].iter().position(|x| *x == n).unwrap()];
        if has {
            v.insert(0, n.into());
        } else if ok[0] {
            v.insert(0, "reg".into());
        }
        f.families.insert(fam, v);
    }
    for n in ["icon", "fill"] {
        f.families.insert(FontFamily::Name(n.into()), vec![n.into()]);
    }
    ctx.set_fonts(f);
}

fn feed_key(lib: &Library, country: &str) -> String {
    let songs = playlist_songs(lib);
    let mut n: Vec<String> = recommend::profile(&lib.favorites, &lib.recent, &songs).into_iter().take(6).map(|s| s.name).collect();
    n.sort();
    n.push(lib.taste("genres").join("/"));
    format!("{country}|{}", n.join(","))
}
fn playlist_songs(lib: &Library) -> Vec<Track> {
    // Los artistas elegidos en tus gustos cuentan como una canción guardada.
    let taste = lib.taste("artists").into_iter().map(|a| Track { artists: a.into(), ..Default::default() });
    lib.playlists.iter().flat_map(|p| p.tracks.iter().cloned()).chain(taste).collect()
}
fn new_engine(lib: &Library, country: &str) -> recommend::Engine {
    recommend::Engine::new(&lib.favorites, &lib.recent, country, &playlist_songs(lib)).liking(&lib.taste("genres"))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, data: store::Loaded, geometry: [f32; 4]) -> Self {
        let ctx = &cc.egui_ctx;
        fonts(ctx);
        ctx.options_mut(|o| {
            o.zoom_with_keyboard = false;
            o.input_options.max_double_click_delay = 0.35;
        });
        let store::Loaded { library: lib, settings: set, mut queue, searches } = data;
        if set.startup == "empty" {
            (queue.tracks, queue.index) = (vec![], 0);
        }
        let wake = ctx.clone();
        let (eng, ev) = engine::start(queue, &set, move || wake.request_repaint());
        let pal = Pal::new(theme::palette(set.theme, system_dark(ctx), &set.accent));
        let key = feed_key(&lib, &set.country);
        let mut engine = new_engine(&lib, &set.country);
        let disk: FeedDisk = store::load("feed.json").unwrap_or_default();
        let sections = if disk.key == key { disk.sections } else { vec![] };
        engine.mark_seen(&sections);
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(20));
            art::trim_cache();
        });
        let c = Color32::from_gray(150);
        let mut app = Self {
            over: overlay::Overlay::new(ctx, eng.clone()),
            #[cfg(windows)]
            media: crate::win::Media::new(cc, eng.clone()),
            #[cfg(feature = "prueba")]
            script: script::Script::load(),
            cx: Cx::new(ctx, set, pal),
            eng,
            ev,
            lib,
            acc: Account { session: account::Session::load(), ..Default::default() },
            history: vec![Route::Home],
            feed: Feed { key, at: Instant::now(), sections, ready: vec![], engine: Some(engine), job: None, fresh: false, stalled: None },
            search: Search { history: searches, ..Default::default() },
            pages: HashMap::new(),
            ly: Default::default(),
            full: false,
            queue_open: false,
            settings_open: false,
            settings_tab: 1,
            settings_query: String::new(),
            dialog: None,
            import: None,
            filter: String::new(),
            filter_for: None,
            artist_all: false,
            artist_filter: 0,
            lib_tab: 0,
            rename: None,
            toasts: vec![],
            look_for: String::new(),
            look_job: None,
            backs: [art::black(), art::black()],
            back_at: -10.0,
            song_from: c,
            song_to: c,
            plays: vec![],
            update_job: None,
            update_at: Instant::now() - Duration::from_secs(6 * 3600 - 6),
            up_state: UpState::Idle,
            update_note: String::new(),
            cache_job: None,
            cache_bytes: None,
            devices: vec![],
            maximized: false,
            geometry,
            save_at: None,
            side: true,
            first: true,
            last_frame: Instant::now(),
        };
        app.style();
        app.sync_library();
        app
    }

    pub fn route(&self) -> &Route {
        self.history.last().unwrap()
    }
    fn style(&mut self) {
        let p = Pal::new(theme::palette(self.cx.set.theme, system_dark(&self.cx.ctx), &self.cx.set.accent));
        self.cx.pal = p;
        self.cx.img.quality = self.cx.set.art_quality;
        self.cx.ctx.set_theme(if p.dark { egui::Theme::Dark } else { egui::Theme::Light });
        self.cx.ctx.all_styles_mut(|s| {
            s.visuals = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            s.visuals.override_text_color = Some(p.fg);
            s.visuals.selection.bg_fill = mix(p.accent, p.bg, 0.55);
            s.visuals.selection.stroke = Stroke::new(1.0, p.fg);
            s.visuals.window_fill = if p.dark { Color32::from_rgb(24, 24, 28) } else { Color32::WHITE };
            s.visuals.window_stroke = Stroke::new(1.0, p.a(0.12));
            s.visuals.menu_corner_radius = cr(10.0);
            s.visuals.panel_fill = Color32::TRANSPARENT;
            s.interaction.tooltip_delay = 0.55;
            s.interaction.selectable_labels = false;
            s.spacing.item_spacing = Vec2::ZERO;
            s.spacing.scroll = egui::style::ScrollStyle::floating();
            let sc = &mut s.spacing.scroll;
            (sc.dormant_background_opacity, sc.active_background_opacity, sc.interact_background_opacity) = (0.0, 0.0, 0.0);
            s.spacing.scroll.bar_width = 8.0;
            s.spacing.scroll.floating_width = 4.0;
        });
    }
    fn sync_library(&mut self) {
        let l = &self.lib;
        self.cx.favs = l.favorites.iter().map(|t| t.id.clone()).collect();
        for (old, t) in &self.acc.polish.now {
            if self.cx.favs.contains(&t.id) {
                self.cx.favs.insert(old.clone());
            }
        }
        self.cx.albums = l.albums.iter().map(|t| t.id.clone()).collect();
        self.cx.follows = l.artists.iter().map(|t| t.id.clone()).collect();
        self.cx.lists = l.playlists.iter().map(|p| (p.id.clone(), p.name.clone())).collect();
    }
    fn library_changed(&mut self) {
        self.acc.dirty = Some(Instant::now());
        self.library_seen();
    }
    fn library_seen(&mut self) {
        self.sync_library();
        self.save_at = Some(Instant::now());
        let key = feed_key(&self.lib, &self.cx.set.country);
        if key != self.feed.key {
            // Cambiaron tus artistas principales: se rehace sin vaciar lo que se ve.
            self.feed.key = key;
            self.feed.engine = Some(new_engine(&self.lib, &self.cx.set.country));
            (self.feed.job, self.feed.fresh) = (None, true);
            self.feed.ready.clear();
        }
    }
    pub fn save_now(&mut self) {
        self.save_at = None;
        store::save("library.json", &self.lib);
        store::save("settings.json", &self.cx.set);
        store::save("searches.json", &self.search.history);
    }
    pub fn toast(&mut self, a: &str, b: &str) {
        self.toasts.push(Toast { title: a.into(), body: b.into(), at: self.cx.now });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    // ---------------- acciones ----------------

    fn apply(&mut self, a: Act) {
        match a {
            Act::Cmd(c) => {
                if let Some(c) = c.0.lock().unwrap().take() {
                    self.eng.send(c);
                }
            }
            Act::Play(v, i) => self.eng.send(Cmd::Play(v, i)),
            Act::PlayAlbum(id) => self.plays.push(Job::run(&self.cx.ctx, move || net::album(&id).ok().map(|a| a.tracks))),
            Act::Enqueue(v) => {
                let n = v.len();
                if n > 0 {
                    let s = if n == 1 { v[0].title.clone() } else { String::new() };
                    self.eng.send(Cmd::Enqueue(v));
                    let t = if n == 1 { "Añadida a la cola".into() } else { format!("{n} canciones añadidas a la cola") };
                    self.toast(&t, &s);
                }
            }
            Act::PlayNext(t) => {
                self.toast("Sonará a continuación", &t.title);
                self.eng.send(Cmd::PlayNext(t));
            }
            Act::Radio(t) => {
                self.toast("Creando radio…", &t.title);
                self.plays.push(Job::run(&self.cx.ctx, move || {
                    let more = recommend::similar_to(&t, &[], 40);
                    (!more.is_empty()).then(|| std::iter::once(t).chain(more).collect())
                }));
            }
            Act::Fav(t) => {
                let t = self.acc.polish.now.get(&t.id).cloned().unwrap_or(t);
                let had = self.cx.favs.contains(&t.id);
                self.toast(if had { "Quitada de Me gusta" } else { "Añadida a Me gusta" }, &t.title);
                if had {
                    self.lib.favorites.retain(|x| x.id != t.id);
                } else {
                    self.lib.favorites.insert(0, t);
                }
                self.library_changed();
            }
            Act::AddTo(id, t) => {
                let t = self.acc.polish.now.get(&t.id).cloned().unwrap_or(t);
                if let Some(p) = self.lib.playlists.iter_mut().find(|p| p.id == id) {
                    let (dup, name) = (p.tracks.iter().any(|x| x.id == t.id), p.name.clone());
                    if !dup {
                        p.tracks.push(t);
                    }
                    self.toast(if dup { "Ya estaba en la lista" } else { "Añadida a la lista" }, &name);
                    self.library_changed();
                }
            }
            Act::RemoveFrom(id, t) => {
                if let Some(p) = self.lib.playlists.iter_mut().find(|p| p.id == id) {
                    p.tracks.retain(|x| x.id != t);
                    self.library_changed();
                }
            }
            Act::NewList { name, tracks, open, imported } => {
                let now = crate::audio::now_ms();
                let id = format!("{now}-{:x}", recommend::Rng::default().below(1 << 24));
                let n = tracks.len();
                self.toast(if imported { "Lista importada" } else { "Lista creada" }, &if n > 1 { format!("{name} · {n} canciones") } else { name.clone() });
                self.lib.playlists.push(Playlist { id: id.clone(), name, tracks, created_at: now, source: imported.then(|| "import".into()), extra: None });
                self.library_changed();
                if open {
                    self.go(Route::Playlist(id));
                }
            }
            Act::Rename(id, name) => {
                if let Some(p) = self.lib.playlists.iter_mut().find(|p| p.id == id) {
                    p.name = name;
                    self.library_changed();
                }
            }
            Act::DeleteList(id) => {
                self.lib.playlists.retain(|p| p.id != id);
                self.history.retain(|r| *r != Route::Playlist(id.clone()));
                self.go(Route::Library);
                self.library_changed();
                self.toast("Lista eliminada", "");
            }
            Act::SaveAlbum(a) => {
                let had = self.cx.albums.contains(&a.id);
                self.toast(if had { "Álbum quitado de tu biblioteca" } else { "Álbum guardado en tu biblioteca" }, &a.title);
                if had {
                    self.lib.albums.retain(|x| x.id != a.id);
                } else {
                    self.lib.albums.insert(0, Album { tracks: vec![], ..a });
                }
                self.library_changed();
            }
            Act::Follow(a) => {
                let had = self.cx.follows.contains(&a.id);
                self.toast(if had { "Dejaste de seguir" } else { "Ahora sigues a" }, &a.name);
                if had {
                    self.lib.artists.retain(|x| x.id != a.id);
                } else {
                    self.lib.artists.insert(0, Artist { id: a.id, name: a.name, picture: a.picture, fans: a.fans, ..Default::default() });
                }
                self.library_changed();
            }
            Act::Go(r) => self.go(r),
            Act::Back => {
                if self.history.len() > 1 {
                    self.history.pop();
                }
            }
            Act::Full(v) => self.full = v,
            Act::Queue => self.queue_open = !self.queue_open,
            Act::Settings => {
                self.search.open = false;
                self.settings_open = true;
                self.settings_query.clear();
                self.devices = crate::audio::devices();
                self.cache_job = Some(Job::run(&self.cx.ctx, art::cache_size));
            }
            Act::Ask(d) => self.dialog = Some(*d),
            Act::Set(s) => {
                let old = std::mem::replace(&mut self.cx.set, *s);
                let new = self.cx.set.clone();
                if old.volume != new.volume {
                    self.eng.send(Cmd::Volume(new.volume));
                }
                if engine::Config::from(&old) != engine::Config::from(&new) {
                    self.eng.send(Cmd::Config((&new).into()));
                }
                if (old.theme, &old.accent, old.art_quality) != (new.theme, &new.accent, new.art_quality) {
                    self.style();
                }
                if old.country != new.country {
                    self.library_changed();
                }
                self.save_at = Some(Instant::now());
            }
            Act::ClearRecent => {
                self.lib.recent.clear();
                self.library_changed();
                self.toast("Historial borrado", "");
            }
            Act::ClearLibrary => {
                self.lib = Library::default();
                self.acc.cleared = true;
                self.library_changed();
                self.toast("Biblioteca borrada", "");
            }
            Act::ClearSearches => {
                self.search.history.clear();
                self.save_at = Some(Instant::now());
            }
            Act::CheckUpdate => {
                self.update_note = "Buscando…".into();
                self.update_job = Some((true, Job::run(&self.cx.ctx, updater::check)));
            }
            Act::SignIn => {
                match self.acc.entering.take() {
                    // Pulsar otra vez cancela la espera.
                    Some((stop, _)) => stop.store(true, std::sync::atomic::Ordering::Relaxed),
                    None => {
                        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                        let s = stop.clone();
                        self.acc.error.clear();
                        self.acc.entering = Some((stop, Job::run(&self.cx.ctx, move || account::sign_in(&s))));
                    }
                }
            }
            Act::SignOut => {
                if let Some(s) = self.acc.session.take() {
                    s.leave();
                }
                self.acc = Account::default();
                self.toast("Sesión cerrada", "Tu música sigue en este equipo");
            }
            Act::Sync => (self.acc.done, self.acc.tried, self.acc.full) = (None, None, None),
            Act::Account => {
                self.apply(Act::Settings);
                self.settings_tab = 0;
            }
            Act::Toast(a, b) => self.toast(&a, &b),
        }
    }
    fn go(&mut self, r: Route) {
        self.full = false;
        self.search.open = false;
        if *self.route() == r {
            return;
        }
        if matches!(r, Route::Home | Route::Search | Route::Library) {
            self.history.clear();
            if r != Route::Home {
                self.history.push(Route::Home);
            }
        }
        self.history.push(r);
        if self.history.len() > 30 {
            self.history.remove(0);
        }
        (self.artist_all, self.artist_filter, self.rename) = (false, 0, None);
    }

    // ---------------- segundo plano ----------------

    fn background(&mut self) {
        while let Ok(e) = self.ev.try_recv() {
            match e {
                Event::Played(t) => {
                    self.lib.recent.retain(|x| x.id != t.id);
                    self.lib.recent.insert(0, t);
                    self.lib.recent.truncate(100);
                    self.library_seen();
                }
                Event::Toast(a, b) => self.toast(&a, &b),
            }
        }
        self.cx.listen(self.eng.snap());
        player::tend(self, &self.cx.ctx.clone());
        let mut got = vec![];
        self.plays.retain(|j| j.take().map(|v| got.push(v)).is_none());
        for v in got {
            match v {
                Some(v) if !v.is_empty() => self.eng.send(Cmd::Play(v, 0)),
                _ => self.toast("No hay canciones disponibles", ""),
            }
        }
        // Fondo y color de la canción.
        let url = self.cx.snap.current().map(|t| t.cover_url.clone()).unwrap_or_default();
        if url != self.look_for {
            self.look_for = url.clone();
            if url.is_empty() {
                self.look_job = None;
                self.fade_to(art::Look { back: art::black(), color: [150; 3] });
            } else {
                self.look_job = Some(Job::run(&self.cx.ctx, move || art::look(&url)));
            }
        }
        if let Some(l) = self.look_job.as_ref().and_then(|j| j.take()) {
            self.look_job = None;
            if let Some(l) = l {
                self.fade_to(l);
            }
        }
        let t = self.fade();
        self.cx.song = mix(self.song_from, self.song_to, t);
        if t < 1.0 {
            self.cx.ctx.request_repaint();
        }
        self.feed_tick();
        self.cloud_tick();
        self.polish_tick();
        // Actualizaciones: al abrir y cada 6 h.
        if self.update_job.is_none() && self.update_at.elapsed() > Duration::from_secs(6 * 3600) {
            self.update_at = Instant::now();
            self.update_job = Some((false, Job::run(&self.cx.ctx, updater::check)));
        }
        if let Some((manual, r)) = self.update_job.as_ref().and_then(|(m, j)| Some((*m, j.take()?))) {
            self.update_job = None;
            match r {
                Ok(Some(info)) if manual || info.version != self.cx.set.skip_update => {
                    self.update_note.clear();
                    self.settings_open = false;
                    self.up_state = UpState::Idle;
                    self.dialog = Some(Dialog::Update { info });
                }
                Ok(_) => self.update_note = "Tienes la última versión".into(),
                Err(_) => self.update_note = "No se pudo comprobar".into(),
            }
        }
        if let Some(b) = self.cache_job.as_ref().and_then(|j| j.take()) {
            self.cache_bytes = Some(b);
        }
        if self.save_at.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
            self.save_now();
        } else if self.save_at.is_some() {
            self.cx.ctx.request_repaint_after(Duration::from_millis(750));
        }
        #[cfg(windows)]
        if let Some(m) = &mut self.media {
            m.sync(&self.cx.snap);
        }
    }
    fn fade_to(&mut self, l: art::Look) {
        let t = self.fade();
        // Si llega otra a mitad del fundido, se parte de la que más se ve.
        self.backs = [self.backs[(t >= 0.5) as usize].clone(), l.back];
        self.song_from = mix(self.song_from, self.song_to, t);
        self.song_to = art::c32(l.color);
        self.back_at = self.cx.now;
    }
    fn fade(&self) -> f32 {
        let t = ((self.cx.now - self.back_at) / 0.55).clamp(0.0, 1.0) as f32;
        t * t * (3.0 - 2.0 * t)
    }

    /// Cuenta: termina de entrar y mantiene la biblioteca al día con la nube.
    fn cloud_tick(&mut self) {
        if let Some(r) = self.acc.entering.as_ref().and_then(|e| e.1.take()) {
            self.acc.entering = None;
            match r {
                Ok(s) => {
                    self.toast("Entraste con Google", s.short());
                    self.acc = Account { session: Some(s), ..Default::default() };
                }
                Err(e) => self.acc.error = e,
            }
            self.cx.ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if let Some(r) = self.acc.job.as_ref().and_then(|j| j.take()) {
            self.acc.job = None;
            match r {
                Ok(s) if self.acc.session.is_none() => drop(s),
                // Se tocó la biblioteca mientras tanto: se repite con lo último.
                Ok(s) if !account::same(&s.from, &self.lib) => {
                    self.acc.session = Some(s.session);
                    self.acc.dirty = Some(Instant::now());
                }
                Ok(s) => {
                    self.acc.session = Some(s.session.clone());
                    let (news, first) = (!s.edits.is_empty() || s.switched, s.first);
                    s.apply(&mut self.lib);
                    self.acc.error.clear();
                    (self.acc.done, self.acc.cleared) = (Some(Instant::now()), false);
                    if self.acc.full.is_none() {
                        self.acc.full = self.acc.done;
                    }
                    if news {
                        self.library_seen();
                        self.acc.polish.idle = false;
                    }
                    if first {
                        self.toast("Biblioteca sincronizada", "La misma en la PC y el celular");
                    }
                }
                Err(e) if e == account::EXPIRED => {
                    self.acc = Account { error: "La sesión venció. Vuelve a entrar con Google.".into(), ..Default::default() };
                    self.toast("Vuelve a entrar en tu cuenta", "La sesión de Google venció");
                }
                Err(e) => {
                    self.acc.error = e;
                    self.acc.dirty.get_or_insert_with(Instant::now);
                }
            }
        }
        let Some(s) = &self.acc.session else { return };
        if self.acc.job.is_some() {
            return;
        }
        let since = |t: Option<Instant>| t.map(|t| t.elapsed().as_secs_f64()).unwrap_or(f64::MAX);
        // Lo de aquí sube enseguida; lo de fuera se mira cada pocos segundos.
        let every = if self.acc.error.is_empty() { 6.0 } else { 30.0 };
        let ready = since(self.acc.tried) > if self.acc.error.is_empty() { 0.5 } else { 15.0 };
        let mine = self.acc.dirty.is_some_and(|t| t.elapsed().as_secs_f64() > 0.5);
        let watching = self.cx.ctx.input(|i| i.viewport().focused.unwrap_or(true)) || self.acc.done.is_none();
        if ready && (mine || (watching && since(self.acc.tried) > every)) {
            let full = since(self.acc.full) > 3600.0;
            if full {
                self.acc.full = None;
            }
            (self.acc.dirty, self.acc.tried) = (None, Some(Instant::now()));
            let (s, lib, cleared) = (s.clone(), Library { recent: vec![], ..self.lib.clone() }, self.acc.cleared);
            self.acc.job = Some(Job::run(&self.cx.ctx, move || account::sync(s, lib, full, cleared)));
        } else {
            self.cx.ctx.request_repaint_after(Duration::from_millis(if self.acc.dirty.is_some() { 300 } else { 6100 }));
        }
    }
    /// Canciones del celular → catálogo, poco a poco y sin molestar.
    fn polish_tick(&mut self) {
        let done = self.acc.polish.job.as_ref().and_then(|j| j.take());
        if let Some(v) = done {
            self.acc.polish.job = None;
            if v.is_empty() {
                // Sin red: se prueba más tarde.
                self.acc.polish.wait = Some(Instant::now());
            }
            let unknown = self.acc.polish.unknown.get_or_insert_default();
            let mut used: std::collections::HashSet<String> = self.lib.favorites.iter().chain(self.lib.playlists.iter().flat_map(|p| &p.tracks)).map(|t| t.id.clone()).collect();
            let mut swap = std::collections::HashMap::new();
            for (old, new) in v {
                match new {
                    // Dos versiones distintas no pueden quedar como la misma.
                    Some(n) if used.insert(n.id.clone()) => _ = swap.insert(old.id, n),
                    _ => _ = unknown.insert(old.id),
                }
            }
            store::save("sin-catalogo.json", unknown);
            for t in self.lib.favorites.iter_mut().chain(self.lib.playlists.iter_mut().flat_map(|p| &mut p.tracks)) {
                if let Some(n) = swap.get(&t.id) {
                    *t = n.clone();
                }
            }
            self.acc.polish.now.extend(swap);
            self.sync_library();
            self.save_at = Some(Instant::now());
        }
        let p = &mut self.acc.polish;
        if p.job.is_some() || p.idle || p.wait.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            return;
        }
        let unknown = p.unknown.get_or_insert_with(|| store::load("sin-catalogo.json").unwrap_or_default());
        let mut seen = std::collections::HashSet::new();
        let next: Vec<Track> = self.lib.favorites.iter().chain(self.lib.playlists.iter().flat_map(|p| &p.tracks)).filter(|t| account::plain(t) && !unknown.contains(&t.id) && seen.insert(&t.id)).take(8).cloned().collect();
        if next.is_empty() {
            p.idle = true;
            if !p.now.is_empty() {
                self.library_seen();
            }
        } else {
            p.job = Some(Job::run(&self.cx.ctx, move || account::improve(next)));
        }
    }

    fn feed_tick(&mut self) {
        let f = &mut self.feed;
        if f.at.elapsed() > Duration::from_secs(30 * 60) && f.job.is_none() {
            // Pasó media hora: se prepara un inicio nuevo sin tocar el visible.
            f.at = Instant::now();
            f.engine = Some(new_engine(&self.lib, &self.cx.set.country));
            f.fresh = true;
            f.ready.clear();
        }
        if let Some((e, v)) = f.job.as_ref().and_then(|j| j.take()) {
            f.job = None;
            f.engine = Some(e);
            f.stalled = v.is_empty().then(Instant::now);
            if f.fresh && !v.is_empty() {
                f.fresh = false;
                f.sections = v;
            } else {
                f.ready.extend(v);
            }
            if f.sections.is_empty() {
                f.sections.append(&mut f.ready);
            }
            self.save_feed();
        }
        let f = &mut self.feed;
        let want = f.fresh || f.ready.len() < 2;
        let ok = f.stalled.is_none_or(|t| t.elapsed() > Duration::from_secs(4));
        if want && ok && f.job.is_none()
            && let Some(mut e) = f.engine.take()
        {
            let n = if f.sections.is_empty() || f.fresh { 3 } else { 2 };
            f.job = Some(Job::run(&self.cx.ctx, move || {
                let v = e.next(n);
                (e, v)
            }));
        } else if f.stalled.is_some() {
            self.cx.ctx.request_repaint_after(Duration::from_secs(4));
        }
    }
    /// El final del inicio se acerca: se añade lo que ya estaba preparado.
    pub fn feed_more(&mut self) {
        if !self.feed.ready.is_empty() {
            let mut r = std::mem::take(&mut self.feed.ready);
            r.retain(|n| !self.feed.sections.iter().any(|s| s.key == n.key));
            self.feed.sections.append(&mut r);
            self.save_feed();
            self.cx.ctx.request_repaint();
        }
    }
    fn save_feed(&self) {
        let d = FeedDisk { key: self.feed.key.clone(), sections: self.feed.sections.iter().take(10).cloned().collect() };
        std::thread::spawn(move || store::save("feed.json", &d));
    }

    fn search_tick(&mut self) {
        let s = &mut self.search;
        let q = s.text.trim().to_string();
        if q.chars().count() < 2 {
            if !s.shown.is_empty() {
                (s.data, s.shown, s.job, s.error) = (Default::default(), String::new(), None, false);
            }
            return;
        }
        if let Some((k, r)) = s.job.as_ref().and_then(|(k, j)| Some((k.clone(), j.take()?))) {
            s.job = None;
            s.error = r.is_err();
            s.data = r.unwrap_or_default();
            s.shown = k;
            // El primer resultado es el más probable: su audio se prepara ya.
            if let Some(t) = s.data.tracks.first() {
                engine::prefetch(t);
            }
        }
        let busy = s.job.as_ref().is_some_and(|j| j.0 == q);
        if q != s.shown && !busy {
            let wait = 0.24 - (self.cx.now - s.typed);
            if wait > 0.0 {
                self.cx.ctx.request_repaint_after(Duration::from_secs_f64(wait));
            } else {
                let k = q.clone();
                s.job = Some((q, Job::run(&self.cx.ctx, move || net::search_all(&k))));
            }
        }
    }
    pub fn searching(&self) -> bool {
        self.search.job.is_some() || (self.search.text.trim().chars().count() >= 2 && self.search.text.trim() != self.search.shown)
    }
    /// Guarda la búsqueda en el historial (al usar un resultado o pulsar Intro).
    pub fn remember(&mut self) {
        let q = self.search.text.trim().to_string();
        if q.chars().count() >= 2 {
            self.search.history.retain(|h| h.to_lowercase() != q.to_lowercase());
            self.search.history.insert(0, q);
            self.search.history.truncate(10);
            self.save_at = Some(Instant::now());
        }
    }

    // ---------------- teclado ----------------

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if hit(Modifiers::CTRL, Key::K) || (!typing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Slash) || i.consume_key(Modifiers::SHIFT, Key::Num7))) {
            self.full = false;
            self.settings_open = false;
            self.search.open = true;
            ctx.memory_mut(|m| m.request_focus(Id::new("buscar")));
            return;
        }
        if hit(Modifiers::NONE, Key::Escape) {
            if self.cx.menu.take().is_some() {
            } else if self.dialog.is_some() {
                if self.import.is_none() && !matches!(self.up_state, UpState::Downloading(..) | UpState::Installing) {
                    self.dialog = None;
                }
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.search.open {
                self.search.open = false;
                ctx.memory_mut(|m| m.surrender_focus(Id::new("buscar")));
            } else if self.full {
                self.full = false;
            } else {
                self.queue_open = false;
            }
        }
        if typing || self.dialog.is_some() {
            return;
        }
        if hit(Modifiers::CTRL, Key::ArrowRight) {
            self.eng.send(Cmd::Next);
        } else if hit(Modifiers::CTRL, Key::ArrowLeft) {
            self.eng.send(Cmd::Prev);
        } else if hit(Modifiers::ALT, Key::ArrowLeft) || ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
            self.apply(Act::Back);
        } else if hit(Modifiers::NONE, Key::Space) {
            self.eng.send(Cmd::Toggle);
        } else if hit(Modifiers::NONE, Key::L) && self.cx.snap.current().is_some() {
            self.full = !self.full;
        }
    }

    // ---------------- marco ----------------

    fn shell(&mut self, ui: &mut Ui) {
        let ctx = self.cx.ctx.clone();
        let all = ctx.content_rect();
        let p = ui.painter().clone();
        let cur = self.cx.snap.current().is_some();
        // Fondo.
        let pal = self.cx.pal;
        let gain = self.cx.set.backdrop * if pal.dark { 1.0 } else { 0.55 };
        self.cx.glass.background(&p, all, self.backs[0].clone(), self.backs[1].clone(), self.fade(), pal.bg, !pal.dark, gain, 1.0);

        let full = self.cx.anim(Id::new("full"), self.full && cur, 0.3);
        let sw = 74.0 + 158.0 * self.cx.anim(Id::new("side"), self.side && all.width() > 940.0, 0.26);
        let side = Rect::from_min_max(all.min + Vec2::splat(GAP), pos2(all.left() + GAP + sw, all.bottom() - GAP));
        let stage = Rect::from_min_max(pos2(side.right(), all.top()), all.max);
        if full < 1.0 {
            self.stage(ui, stage, cur);
            self.top_bar(&ctx, stage);
            let sr = side;
            layer(&ctx, "lateral", Order::Middle, sr, |ui| self.sidebar(ui, sr));
        }
        if self.queue_open && cur && full < 1.0 {
            player::queue_panel(self, &ctx, stage);
        }
        let up = self.cx.anim(Id::new("player-in"), cur, 0.34);
        if up > 0.0 && full < 1.0 {
            let r = Rect::from_min_max(pos2(stage.left() + GAP, stage.bottom() - GAP - PLAYER_H), pos2(stage.right() - GAP, stage.bottom() - GAP));
            player::bar(self, &ctx, r.translate(vec2(0.0, (1.0 - up) * 110.0)), up);
        }
        if full > 0.0 {
            player::full(self, &ctx, all, full, (self.backs[0].clone(), self.backs[1].clone(), self.fade()));
        }
        settings::modal(self, &ctx, all);
        dialogs::show(self, &ctx, all);
        dialogs::menu(self, &ctx, all);
        self.toasts(&ctx, all, cur && full < 1.0);
        self.window_buttons(&ctx, all);
        self.edges(&ctx, all);
        if !self.maximized {
            let top = ctx.layer_painter(egui::LayerId::new(Order::Debug, Id::new("esquinas")));
            self.cx.glass.corners(&top, all, 14.0);
        }
    }

    fn stage(&mut self, ui: &mut Ui, r: Rect, cur: bool) {
        let route = self.route().clone();
        let id = Id::new(("pagina", format!("{route:?}")));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(id));
        c.set_clip_rect(r);
        // Entrada de cada página: aparece subiendo un poco.
        let t0 = self.cx.ctx.data_mut(|d| {
            let last: Option<(String, f64)> = d.get_temp(Id::new("ruta"));
            let k = format!("{route:?}");
            match last {
                Some((q, t)) if q == k => t,
                _ => {
                    d.insert_temp(Id::new("ruta"), (k, self.cx.now));
                    self.cx.now
                }
            }
        });
        let k = if self.cx.set.reduce_motion { 1.0 } else { ((self.cx.now - t0) / 0.26).clamp(0.0, 1.0) as f32 };
        let k = 1.0 - (1.0 - k).powi(3);
        if k < 1.0 {
            self.cx.ctx.request_repaint();
        }
        c.multiply_opacity(k);
        let bottom = if cur { PLAYER_H + 34.0 } else { 28.0 };
        let blocked = self.search.open;
        egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink(false)
            .scroll_source(egui::scroll_area::ScrollSource { mouse_wheel: !blocked, ..Default::default() })
            .show(&mut c, |ui| {
                let side = if r.width() > 1500.0 { (r.width() - 1440.0) / 2.0 } else { 30.0 };
                let w = r.width() - side * 2.0;
                ui.add_space(TOP_H + 12.0 + (1.0 - k) * 14.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        pages::page(self, ui, &route);
                    });
                });
                ui.add_space(bottom);
            });
        // Lo que pasa bajo la barra superior se difumina, no se corta.
        let p = ui.painter().with_clip_rect(r);
        let bg = self.cx.pal.bg;
        self.cx.glass.veil(&p, Rect::from_min_max(r.min, pos2(r.right(), r.top() + TOP_H + 8.0)), (0.0, 0.75), bg, 0.12, 1.0);
        if cur {
            let y = r.bottom() - PLAYER_H * 0.75;
            self.cx.glass.veil(&p, Rect::from_min_max(pos2(r.left(), y), r.max), (1.0, 0.2), bg, 0.12, 1.0);
        }
        // Con el buscador abierto, la página queda desenfocada detrás.
        let open = self.cx.anim(Id::new("buscar-abierto"), self.search.open, 0.2);
        if open > 0.0 {
            self.cx.glass.veil(&p, r, (-1.0, -0.5), bg, 0.42, open);
            if ui.interact(r, Id::new("cerrar-buscar"), Sense::click()).clicked() {
                self.search.open = false;
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        self.cx.pane(&p, r, 22.0, 1.0);
        let wide = ((r.width() - 74.0) / 158.0).clamp(0.0, 1.0);
        let pal = self.cx.pal;
        let p2 = p.with_clip_rect(r);
        // Logo.
        let lc = pos2(r.left() + 20.0, r.top() + 34.0);
        if wide > 0.0 {
            self.logo(&p2, lc, 30.0, wide);
        }
        let tc = pos2(r.right() - 27.0 - 10.0 * (1.0 - wide), r.top() + 34.0);
        if self.cx.icon_btn(ui, tc, 32.0, ic::SIDEBAR_SIMPLE, 17.0, false, false, "Contraer o ampliar", 1.0).clicked() {
            self.side = !self.side;
        }
        let route = self.route().clone();
        let mut y = r.top() + 66.0;
        let item = |me: &mut Self, ui: &Ui, y: &mut f32, icon: &str, label: &str, on: bool, tint: Option<Color32>| -> bool {
            let q = Rect::from_min_size(pos2(r.left() + 10.0, *y), vec2(r.width() - 20.0, 42.0));
            *y += 45.0;
            let id = Id::new(("nav", label));
            let res = me.cx.hit(ui, q, id);
            let (h, s) = (me.cx.anim(id.with("h"), res.hovered(), 0.12), me.cx.anim(id.with("s"), on, 0.2));
            p.rect_filled(q, cr(14.0), pal.a(0.06 * h * (1.0 - s) + 0.13 * s));
            if s > 0.0 {
                p.rect_stroke(q, cr(14.0), Stroke::new(1.0, pal.a(0.12 * s)), egui::StrokeKind::Inside);
            }
            let ink = pal.a(0.68 + 0.32 * h.max(s));
            me.cx.icon(&p, pos2(q.left() + 27.0 - 0.0 * wide, q.center().y), icon, 19.0, tint.unwrap_or(ink), on || tint.is_some());
            if wide > 0.3 {
                let f = if on { F::Bold } else { F::Semi };
                me.cx.text(&p2, pos2(q.left() + 50.0, q.center().y), Align2::LEFT_CENTER, label, f, 14.0, ink.gamma_multiply(wide), q.width() - 58.0);
            }
            let c = res.clicked();
            if wide < 0.3 {
                res.on_hover_text(label);
            }
            c
        };
        for (i, l, to) in [(ic::HOUSE, "Inicio", Route::Home), (ic::MAGNIFYING_GLASS, "Buscar", Route::Search), (ic::BOOKS, "Tu biblioteca", Route::Library)] {
            if item(self, ui, &mut y, i, l, route == to, None) {
                self.go(to);
            }
        }
        if item(self, ui, &mut y, ic::HEART, "Me gusta", route == Route::Liked, Some(Color32::from_rgb(240, 128, 164))) {
            self.go(Route::Liked);
        }
        if item(self, ui, &mut y, ic::CLOCK_COUNTER_CLOCKWISE, "Recientes", route == Route::Recent, None) {
            self.go(Route::Recent);
        }
        y += 6.0;
        p.hline(r.left() + 20.0..=r.right() - 20.0, y, Stroke::new(1.0, pal.a(0.10)));
        y += 12.0;
        let hy = y + 13.0;
        if wide > 0.3 {
            self.cx.text(&p2, pos2(r.left() + 22.0, hy), Align2::LEFT_CENTER, "TUS LISTAS", F::Bold, 11.0, pal.a(0.5 * wide), 120.0);
        }
        let ac = pos2(if wide > 0.5 { r.right() - 27.0 } else { r.center().x }, hy);
        if self.cx.icon_btn(ui, ac, 28.0, ic::PLUS, 15.0, false, false, "Nueva lista o importar", 1.0).clicked() {
            self.dialog = Some(Dialog::New { import: false, text: String::new(), error: String::new(), for_track: None });
        }
        y += 32.0;
        // Listas, álbumes y artistas guardados.
        let set_y = r.bottom() - 54.0 - if account::available() { 50.0 } else { 0.0 };
        let list = Rect::from_min_max(pos2(r.left() + 10.0, y), pos2(r.right() - 10.0, set_y - 8.0));
        enum It<'a> {
            P(&'a Playlist),
            Al(&'a Album),
            Ar(&'a Artist),
        }
        let lib = std::mem::take(&mut self.lib);
        let items: Vec<It> = lib.playlists.iter().map(It::P).chain(lib.artists.iter().map(It::Ar)).chain(lib.albums.iter().map(It::Al)).collect();
        let mut go = None;
        if list.height() > 40.0 {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(list));
            c.set_clip_rect(list.expand2(vec2(4.0, 0.0)));
            egui::ScrollArea::vertical().id_salt("mis-listas").auto_shrink(false).show_rows(&mut c, 50.0, items.len(), |ui, rg| {
                for i in rg {
                    let (q, res) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
                    let q = q.shrink2(vec2(0.0, 2.0));
                    let (name, sub, to) = match &items[i] {
                        It::P(x) => (&x.name, format!("Lista · {}", x.tracks.len()), Route::Playlist(x.id.clone())),
                        It::Al(x) => (&x.title, x.artist.clone(), Route::Album(x.id.clone())),
                        It::Ar(x) => (&x.name, "Artista".into(), Route::Artist(x.id.clone(), x.name.clone())),
                    };
                    let h = self.cx.anim(res.id, res.hovered(), 0.12);
                    let on = matches!((&route, &to), (Route::Artist(a, _), Route::Artist(b, _)) if a == b) || route == to;
                    let p = ui.painter().clone();
                    p.rect_filled(q, cr(13.0), pal.a(if on { 0.13 } else { 0.07 * h }));
                    let a = Rect::from_center_size(pos2(q.left() + 27.0, q.center().y), Vec2::splat(36.0));
                    match &items[i] {
                        It::P(x) => self.cx.collage(&p, a, &x.tracks, 9.0, 1.0),
                        It::Al(x) => self.cx.art(&p, a, &x.cover_url, 9.0, 0.0, 1.0),
                        It::Ar(x) => self.cx.art(&p, a, x.picture.as_deref().unwrap_or(""), 18.0, 0.0, 1.0),
                    }
                    if wide > 0.3 {
                        let x = q.left() + 55.0;
                        self.cx.text(&p, pos2(x, q.center().y - 0.5), Align2::LEFT_BOTTOM, name, F::Semi, 13.2, pal.a(0.95 * wide), q.right() - x - 6.0);
                        self.cx.text(&p, pos2(x, q.center().y + 0.5), Align2::LEFT_TOP, &sub, F::Reg, 11.6, pal.a(0.52 * wide), q.right() - x - 6.0);
                    }
                    if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        go = Some(to);
                    }
                }
            });
        }
        drop(items);
        self.lib = lib;
        if let Some(t) = go {
            self.go(t);
        }
        let mut y = set_y;
        if item(self, ui, &mut y, ic::GEAR_SIX, "Ajustes", self.settings_open, None) {
            self.settings_tab = self.settings_tab.max(1);
            self.apply(Act::Settings);
        }
        if account::available() {
            self.me(ui, Rect::from_min_size(pos2(r.left() + 10.0, y), vec2(r.width() - 20.0, 44.0)), wide);
        }
    }
    /// Tu cuenta, al pie de la barra lateral.
    fn me(&mut self, ui: &Ui, q: Rect, wide: f32) {
        let (p, pal) = (ui.painter().clone(), self.cx.pal);
        let res = self.cx.hit(ui, q, Id::new("mi-cuenta"));
        let h = self.cx.anim(res.id.with("h"), res.hovered(), 0.12);
        p.rect_filled(q, cr(14.0), pal.a(0.05 + 0.06 * h));
        let c = pos2(q.left() + 27.0, q.center().y);
        let s = self.acc.session.clone();
        let (a, b) = match &s {
            Some(s) => (s.short().to_string(), if self.acc.error.is_empty() { "Sincronizada" } else { "Sin sincronizar" }),
            None if self.acc.entering.is_some() => ("Esperando a Google…".into(), "Termina en el navegador"),
            None => ("Entrar con Google".into(), "Tu música en todas partes"),
        };
        match &s {
            Some(s) if !s.avatar.is_empty() => self.cx.art(&p, Rect::from_center_size(c, Vec2::splat(28.0)), &s.avatar, 14.0, 0.0, 1.0),
            Some(_) => self.cx.icon(&p, c, ic::USER, 18.0, pal.a(0.9), true),
            None => google(&p, c, 9.0),
        }
        if wide > 0.3 {
            let (x, w) = (q.left() + 50.0, q.width() - 56.0);
            let p = p.with_clip_rect(q);
            self.cx.text(&p, pos2(x, c.y - 0.5), Align2::LEFT_BOTTOM, &a, F::Semi, 13.0, pal.a(0.95 * wide), w);
            self.cx.text(&p, pos2(x, c.y + 0.5), Align2::LEFT_TOP, b, F::Reg, 11.4, pal.a(0.55 * wide), w);
        }
        let clicked = res.clicked();
        if wide < 0.3 {
            res.on_hover_text(a);
        }
        if clicked {
            let go = s.is_none() && self.acc.entering.is_none();
            self.apply(Act::Account);
            if go {
                self.apply(Act::SignIn);
            }
        }
    }
    /// Tu logo, teñido con el color de énfasis.
    pub fn logo(&self, p: &egui::Painter, left: egui::Pos2, h: f32, a: f32) -> f32 {
        // Se reduce una sola vez al tamaño exacto en píxeles: bordes nítidos.
        // (La textura se crea fuera del candado de `data`: dentro se bloquearía.)
        let k = self.cx.ctx.pixels_per_point();
        let ph = (h * k).round().max(1.0) as u32;
        let id = Id::new(("logo", ph));
        let t = self.cx.ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
            let i = image::load_from_memory(include_bytes!("../../assets/logo-glyph.png")).unwrap().to_rgba8();
            let a = image::GrayImage::from_fn(i.width(), i.height(), |x, y| image::Luma([i.get_pixel(x, y).0[3]]));
            let pw = (ph as f32 * i.width() as f32 / i.height() as f32).round() as u32;
            let a = image::imageops::resize(&a, pw, ph, image::imageops::FilterType::Lanczos3);
            let px: Vec<Color32> = a.pixels().map(|c| Color32::from_white_alpha(c.0[0])).collect();
            let t = self.cx.ctx.load_texture("logo", egui::ColorImage::new([pw as usize, ph as usize], px), egui::TextureOptions::NEAREST);
            self.cx.ctx.data_mut(|d| d.insert_temp(id, t.clone()));
            t
        });
        let size = t.size_vec2() / k;
        let w = size.x;
        let snap = |v: f32| (v * k).round() / k;
        let r = Rect::from_min_size(pos2(snap(left.x), snap(left.y - size.y / 2.0)), size);
        p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), self.cx.pal.accent.gamma_multiply(a));
        w
    }

    fn top_bar(&mut self, ctx: &egui::Context, st: Rect) {
        let bar = Rect::from_min_size(st.min, vec2(st.width(), TOP_H));
        let open = self.cx.anim(Id::new("buscar-abierto"), self.search.open, 0.2);
        let mut pick = None;
        layer(ctx, "barra", Order::Middle, bar, |ui| {
            let p = ui.painter().clone();
            drag_zone(ui, ctx, bar, self.maximized);
            let cy = bar.top() + 34.0;
            let back = Rect::from_min_size(pos2(bar.left() + 22.0, cy - 20.0), Vec2::splat(40.0));
            let live = self.history.len() > 1;
            self.cx.pane(&p, back, 20.0, 1.0);
            if self.cx.icon_btn(ui, back.center(), 34.0, ic::CARET_LEFT, 16.0, false, false, "Atrás (Alt+←)", if live { 1.0 } else { 0.35 }).clicked() && live {
                self.apply(Act::Back);
            }
            let w = (bar.width() - 330.0).clamp(220.0, 480.0) + 60.0 * open;
            let r = Rect::from_center_size(pos2(bar.center().x, cy), vec2(w, 42.0));
            self.cx.pane(&p, r, 21.0, 1.0);
            self.cx.icon(&p, pos2(r.left() + 23.0, cy), ic::MAGNIFYING_GLASS, 17.0, self.cx.pal.a(0.7), false);
            let mut t = std::mem::take(&mut self.search.text);
            let f = Rect::from_min_max(pos2(r.left() + 44.0, r.top()), pos2(r.right() - 46.0, r.bottom()));
            let res = self.cx.field(ui, f, Id::new("buscar"), &mut t, "Busca canciones, artistas o álbumes", 14.5);
            self.search.text = t;
            if res.changed() {
                self.search.typed = self.cx.now;
                self.search.open = *self.route() != Route::Search;
            }
            if res.gained_focus() || (res.clicked() && !self.search.open) {
                self.search.open = *self.route() != Route::Search;
            }
            if res.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && self.search.text.trim().chars().count() >= 2 {
                self.remember();
                self.go(Route::Search);
            }
            let c = pos2(r.right() - 24.0, cy);
            if self.searching() {
                self.cx.spinner(&p, c, 7.0, self.cx.pal.a(0.8));
            } else if !self.search.text.is_empty() && self.cx.icon_btn(ui, c, 30.0, ic::X, 13.0, false, false, "Borrar", 1.0).clicked() {
                self.search.text.clear();
                res.request_focus();
            }
            if open > 0.0 {
                pick = Some(r);
            }
        });
        if let Some(r) = pick {
            pages::dropdown(self, ctx, r, st, open);
        }
    }

    fn window_buttons(&mut self, ctx: &egui::Context, all: Rect) {
        let r = Rect::from_min_size(pos2(all.right() - 112.0, all.top() + 18.0), vec2(96.0, 32.0));
        layer(ctx, "ventana", Order::Tooltip, r, |ui| {
            let over = ui.rect_contains_pointer(r);
            let p = ui.painter();
            let b = [
                (Color32::from_rgb(244, 190, 79), ic::MINUS, "Minimizar"),
                (Color32::from_rgb(97, 197, 84), ic::CORNERS_OUT, "Agrandar"),
                (Color32::from_rgb(237, 106, 94), ic::X, "Cerrar"),
            ];
            for (i, (c, icon, tip)) in b.into_iter().enumerate() {
                let at = pos2(r.left() + 18.0 + i as f32 * 29.0, r.center().y);
                let res = ui.interact(Rect::from_center_size(at, vec2(28.0, 32.0)), Id::new(("vb", i)), Sense::click());
                p.circle_filled(at, if res.hovered() { 8.6 } else { 7.6 }, c);
                if over {
                    self.cx.icon(p, at, icon, 9.5, Color32::from_black_alpha(170), false);
                }
                if res.on_hover_text(tip).clicked() {
                    match i {
                        0 => {
                            self.over.on_minimize(ctx, &self.cx);
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }
                        1 => ctx.send_viewport_cmd(ViewportCommand::Maximized(!self.maximized)),
                        _ => ctx.send_viewport_cmd(ViewportCommand::Close),
                    }
                }
            }
        });
    }
    /// Bordes para cambiar el tamaño (la ventana no tiene marco del sistema).
    fn edges(&mut self, ctx: &egui::Context, all: Rect) {
        if self.maximized {
            return;
        }
        let Some(m) = ctx.pointer_latest_pos() else { return };
        const E: f32 = 6.0;
        let (l, r, t, b) = (m.x < all.left() + E, m.x > all.right() - E, m.y < all.top() + E, m.y > all.bottom() - E);
        use ResizeDirection as D;
        let d = match (l, r, t, b) {
            (true, _, true, _) => D::NorthWest,
            (_, true, true, _) => D::NorthEast,
            (true, _, _, true) => D::SouthWest,
            (_, true, _, true) => D::SouthEast,
            (true, ..) => D::West,
            (_, true, ..) => D::East,
            (_, _, true, _) => D::North,
            (_, _, _, true) => D::South,
            _ => return,
        };
        ctx.set_cursor_icon(match d {
            D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
            D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
            D::West | D::East => egui::CursorIcon::ResizeHorizontal,
            _ => egui::CursorIcon::ResizeVertical,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }

    fn toasts(&mut self, ctx: &egui::Context, all: Rect, cur: bool) {
        let now = self.cx.now;
        self.toasts.retain(|t| now - t.at < 2.8);
        let mut y = all.bottom() - GAP - 14.0 - if cur { PLAYER_H + 6.0 } else { 0.0 };
        for (i, t) in self.toasts.iter().enumerate().rev() {
            let age = now - t.at;
            let k = ((age / 0.2).min((2.8 - age) / 0.25)).clamp(0.0, 1.0) as f32;
            let h = if t.body.is_empty() { 44.0 } else { 58.0 };
            let r = Rect::from_min_size(pos2(all.center().x - 160.0, y - h + (1.0 - k) * 12.0), vec2(320.0, h));
            y -= h + 8.0;
            layer(ctx, ("aviso", i), Order::Tooltip, r, |ui| {
                let p = ui.painter();
                self.cx.pane(p, r, 18.0, k);
                let c = r.center();
                let col = self.cx.pal.fg.gamma_multiply(k);
                if t.body.is_empty() {
                    self.cx.text(p, c, Align2::CENTER_CENTER, &t.title, F::Semi, 13.8, col, 290.0);
                } else {
                    self.cx.text(p, c - vec2(0.0, 9.0), Align2::CENTER_CENTER, &t.title, F::Semi, 13.8, col, 290.0);
                    self.cx.text(p, c + vec2(0.0, 10.0), Align2::CENTER_CENTER, &t.body, F::Reg, 12.4, self.cx.pal.a(0.66 * k), 290.0);
                }
            });
        }
        if let Some(t) = self.toasts.first() {
            let age = now - t.at;
            if (0.2..2.5).contains(&age) {
                ctx.request_repaint_after(Duration::from_secs_f64(2.55 - age));
            } else {
                ctx.request_repaint();
            }
        }
    }
}

fn system_dark(ctx: &egui::Context) -> bool {
    ctx.system_theme() != Some(egui::Theme::Light)
}

/// Capa propia encima del contenido: lo de debajo no recibe el ratón.
pub fn layer<R>(ctx: &egui::Context, id: impl std::hash::Hash + std::fmt::Debug, order: Order, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Area::new(Id::new(id))
        .order(order)
        .fixed_pos(r.min)
        .default_size(r.size())
        .constrain(false)
        .movable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(ctx.content_rect());
            ui.allocate_rect(r, Sense::hover());
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r));
            c.set_clip_rect(ctx.content_rect());
            f(&mut c)
        })
        .inner
}
/// Mover la ventana arrastrando; doble clic la agranda.
pub fn drag_zone(ui: &Ui, ctx: &egui::Context, r: Rect, max: bool) {
    let d = ui.interact(r, ui.id().with("mover"), Sense::click_and_drag());
    if d.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!max));
    } else if d.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
    #[cfg(feature = "prueba")]
    fn raw_input_hook(&mut self, _: &egui::Context, i: &mut egui::RawInput) {
        self.script.feed(i);
    }
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        #[cfg(feature = "prueba")]
        let t0 = Instant::now();
        // Solo al animar seguido; un fotograma suelto no espera.
        #[cfg(windows)]
        if self.last_frame.elapsed() < Duration::from_millis(12) {
            crate::win::wait_vblank();
        }
        #[cfg(feature = "prueba")]
        {
            self.script.waited += t0.elapsed().as_secs_f32() * 1000.0;
        }
        self.last_frame = Instant::now();
        self.cx.now = ctx.input(|i| i.time);
        self.background();
        for a in self.over.logic(ctx, &self.cx) {
            self.apply(a);
        }
        let v = ctx.input(|i| i.viewport().clone());
        self.maximized = v.maximized.unwrap_or(false);
        if let (Some(r), false, false) = (v.outer_rect, self.maximized, v.minimized.unwrap_or(false)) {
            self.geometry = [r.left(), r.top(), r.width(), r.height()];
        }
        #[cfg(feature = "prueba")]
        self.script_tick(ctx);
    }
    fn ui(&mut self, ui: &mut Ui, fr: &mut eframe::Frame) {
        #[cfg(feature = "prueba")]
        self.script.frame(fr.info().cpu_usage);
        let _ = &fr;
        let ctx = ui.ctx().clone();
        self.cx.img.frame(self.cx.now);
        self.keys(&ctx);
        self.search_tick();
        self.shell(ui);
        let a = self.cx.snap.current().map(|t| t.cover_url.clone()).and_then(|u| self.cx.img.get(&u, 60.0)).map(|x| x.0);
        self.over.art(a);
        self.cx.busy = self.full;
        self.over.declare(&ctx, &self.cx);
        for a in std::mem::take(&mut self.cx.acts) {
            self.apply(a);
        }
        if self.first {
            self.first = false;
            if std::env::var_os("POPMUSIC_TIEMPO").is_some() {
                eprintln!("primer fotograma: {:?}", crate::START.elapsed());
            }
        }
        // La ola del reproductor: 30 veces por segundo bastan.
        if self.cx.snap.playing && !self.full {
            ctx.request_repaint_after(Duration::from_millis(if self.cx.set.reduce_motion { 200 } else { 33 }));
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        #[cfg(windows)]
        crate::win::hide("PoP Music");
        self.eng.send(Cmd::Quit);
        self.save_now();
        store::save("window.json", &(self.geometry, self.maximized));
        let t = Instant::now();
        while !engine::CLOSED.load(std::sync::atomic::Ordering::Acquire) && t.elapsed() < Duration::from_millis(400) {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Todo guardado: Windows libera el resto más rápido que desmontarlo pieza a pieza.
        std::process::exit(0);
    }
}

/// La "G" de Google con sus cuatro colores.
pub fn google(p: &egui::Painter, c: egui::Pos2, r: f32) {
    let w = r * 0.42;
    let m = r - w / 2.0;
    let arc = |a: f32, b: f32, col: Color32| {
        let pts = (0..=14).map(|i| (a + (b - a) * i as f32 / 14.0).to_radians()).map(|t| c + vec2(t.cos(), t.sin()) * m).collect();
        p.add(egui::Shape::line(pts, Stroke::new(w, col)));
    };
    arc(196.0, 316.0, Color32::from_rgb(234, 67, 53));
    arc(149.0, 203.0, Color32::from_rgb(251, 188, 5));
    arc(48.0, 152.0, Color32::from_rgb(52, 168, 83));
    let blue = Color32::from_rgb(66, 133, 244);
    arc(4.0, 51.0, blue);
    p.rect_filled(Rect::from_min_max(pos2(c.x, c.y - w / 2.0), pos2(c.x + r, c.y + w / 2.0)), 0.0, blue);
}
