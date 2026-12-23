//! Reproductor: vive en su propio hilo, así la música sigue y pasa de canción
//! aunque la ventana esté minimizada u ocupada dibujando.
use crate::{
    audio::{self, Output, Ready},
    net::Res,
    recommend::{self, Rng},
    store,
    types::*,
};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use std::sync::atomic::Ordering;
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

pub enum Cmd {
    Play(Vec<Track>, usize),
    Jump(usize),
    Toggle,
    SetPlaying(bool),
    Next,
    Prev,
    Seek(f64),
    Volume(f32),
    Shuffle,
    Repeat,
    PlayNext(Track),
    Enqueue(Vec<Track>),
    Remove(usize),
    ClearRest,
    Config(Config),
    Loaded { token: u64, at: f64, res: Res<Ready> },
    NextReady { id: String, res: Res<Ready> },
    More { seed: String, tracks: Vec<Track> },
    Quit,
}

/// El reproductor ya guardó la cola y terminó.
pub static CLOSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, PartialEq)]
pub struct Config {
    pub autoplay: bool,
    pub auto_radio: bool,
    pub crossfade: f32,
    pub device: String,
}
impl From<&Settings> for Config {
    fn from(s: &Settings) -> Self {
        Self { autoplay: s.autoplay, auto_radio: s.auto_radio, crossfade: s.crossfade, device: s.output_device.clone() }
    }
}

pub enum Event {
    Played(Track),
    Toast(String, String),
}

/// Lo que la interfaz lee en cada fotograma.
#[derive(Clone)]
pub struct Snap {
    pub tracks: Arc<Vec<Track>>,
    pub index: usize,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub playing: bool,
    pub loading: bool,
    pub dur: f64,
    base: f64,
    at: Instant,
    moving: bool,
}
impl Default for Snap {
    fn default() -> Self {
        Self { tracks: Default::default(), index: 0, shuffle: false, repeat: Repeat::Off, playing: false, loading: false, dur: 0.0, base: 0.0, at: Instant::now(), moving: false }
    }
}
impl Snap {
    pub fn current(&self) -> Option<&Track> {
        self.tracks.get(self.index)
    }
    /// Posición exacta en este instante (se interpola entre lecturas del audio).
    pub fn pos(&self) -> f64 {
        let p = self.base + if self.moving { self.at.elapsed().as_secs_f64() * 1000.0 } else { 0.0 };
        if self.dur > 0.0 { p.min(self.dur) } else { p }
    }
    pub fn progress(&self) -> f32 {
        if self.dur > 0.0 { (self.pos() / self.dur).clamp(0.0, 1.0) as f32 } else { 0.0 }
    }
}

#[derive(Clone)]
pub struct Handle {
    tx: Sender<Cmd>,
    snap: Arc<Mutex<Snap>>,
}
impl Handle {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    pub fn snap(&self) -> Snap {
        self.snap.lock().unwrap().clone()
    }
}

struct Engine {
    tx: Sender<Cmd>,
    ev: Sender<Event>,
    snap: Arc<Mutex<Snap>>,
    wake: Box<dyn Fn() + Send>,
    out: Option<Output>,
    /// Dispositivo abierto ahora mismo.
    opened: String,
    checked: Instant,
    tracks: Arc<Vec<Track>>,
    index: usize,
    shuffle: bool,
    repeat: Repeat,
    playing: bool,
    loading: bool,
    loaded: bool,
    dur: f64,
    token: u64,
    volume: f32,
    faded: f32,
    cfg: Config,
    /// Canciones ya abiertas alrededor de la actual: pasar a ellas es inmediato.
    pool: Vec<Ready>,
    pool_busy: Vec<String>,
    pool_bad: Vec<(String, Instant)>,
    /// Posición para la que ya se pidieron las siguientes.
    ahead: Option<(usize, usize)>,
    /// Canción elegida pendiente de cargar (si se salta rápido, solo la última).
    due: Option<f64>,
    /// Último salto a una canción sin abrir.
    jumped: Instant,
    unsaved: bool,
    /// Ya se anotó en Recientes.
    noted: bool,
    extending: Option<String>,
    /// Punto en que se perdió la conexión: al darle a reproducir sigue ahí.
    resume: f64,
    last_pos: f64,
}

pub fn start(q: QueueState, s: &Settings, wake: impl Fn() + Send + 'static) -> (Handle, Receiver<Event>) {
    let (tx, rx) = unbounded();
    let (ev, evr) = unbounded();
    let snap = Arc::new(Mutex::new(Snap::default()));
    let mut e = Engine {
        tx: tx.clone(),
        ev,
        snap: snap.clone(),
        wake: Box::new(wake),
        out: None,
        opened: String::new(),
        checked: Instant::now(),
        dur: q.tracks.get(q.index).map(|t| t.duration_ms).unwrap_or(0.0),
        tracks: Arc::new(q.tracks),
        index: q.index,
        shuffle: q.shuffle,
        repeat: q.repeat,
        playing: false,
        loading: false,
        loaded: false,
        token: 0,
        volume: s.volume,
        faded: 1.0,
        cfg: s.into(),
        pool: vec![],
        pool_busy: vec![],
        pool_bad: vec![],
        ahead: None,
        due: None,
        jumped: Instant::now() - Duration::from_secs(1),
        unsaved: false,
        noted: true,
        extending: None,
        resume: 0.0,
        last_pos: 0.0,
    };
    // La cabeza de la cola se localiza ya: el primer clic suena al instante.
    prefetch_all(e.tracks.iter().skip(e.index).take(4));
    e.publish(false);
    std::thread::Builder::new().name("reproductor".into()).spawn(move || e.run(rx)).unwrap();
    (Handle { tx, snap }, evr)
}

impl Engine {
    fn run(&mut self, rx: Receiver<Cmd>) {
        loop {
            let wait = if self.playing || self.loading { 15 } else { 300 };
            let mut dirty = false;
            match rx.recv_timeout(Duration::from_millis(wait)) {
                Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(c) => {
                    self.handle(c);
                    // Varios saltos seguidos se atienden de una vez.
                    loop {
                        match rx.try_recv() {
                            Ok(Cmd::Quit) => return self.close(),
                            Ok(c) => self.handle(c),
                            Err(_) => break,
                        }
                    }
                    if let Some(at) = self.due.take() {
                        self.load(at);
                    }
                    dirty = true;
                }
                Err(_) => {}
            }
            dirty |= self.tick();
            if let Some(at) = self.due.take() {
                self.load(at);
            }
            self.publish(dirty);
            if self.unsaved && self.loaded {
                self.save();
            }
        }
        self.close();
    }
    fn close(&mut self) {
        self.save();
        CLOSED.store(true, std::sync::atomic::Ordering::Release);
        self.out = None;
    }

    fn publish(&mut self, wake: bool) {
        let base = match &self.out {
            Some(o) if self.loaded => o.pos_ms(),
            _ => 0.0,
        };
        // Sin avance real (cargando o esperando un salto) no se interpola.
        let moving = self.playing && self.loaded && base > 0.0 && (base != self.last_pos || base == 0.0);
        self.last_pos = base;
        *self.snap.lock().unwrap() = Snap {
            tracks: self.tracks.clone(),
            index: self.index,
            shuffle: self.shuffle,
            repeat: self.repeat,
            playing: self.playing,
            loading: self.loading,
            dur: self.dur,
            base,
            at: Instant::now(),
            moving,
        };
        if wake {
            (self.wake)();
        }
    }

    fn save(&mut self) {
        self.unsaved = false;
        store::save("queue.json", &QueueState { tracks: (*self.tracks).clone(), index: self.index, shuffle: self.shuffle, repeat: self.repeat });
    }
    fn toast(&self, a: &str, b: &str) {
        let _ = self.ev.send(Event::Toast(a.into(), b.into()));
    }

    fn output(&mut self) -> Option<&mut Output> {
        if self.out.is_none() {
            match Output::open(&self.cfg.device) {
                Ok(mut o) => {
                    o.volume(self.volume);
                    self.opened = audio::default_device();
                    self.out = Some(o);
                }
                Err(e) => {
                    eprintln!("salida de audio: {e}");
                    self.toast("No se pudo abrir la salida de audio", "Revisa los altavoces o auriculares");
                    self.playing = false;
                }
            }
        }
        self.out.as_mut()
    }

    /// Carga la canción actual. Lo que sonaba se corta en el acto.
    fn load(&mut self, at: f64) {
        let Some(t) = self.tracks.get(self.index).cloned() else { return };
        self.token += 1;
        audio::LATEST.store(self.token, Ordering::SeqCst);
        self.loaded = false;
        self.dur = t.duration_ms;
        if let Some(o) = &mut self.out {
            o.stop();
        }
        if let Some(i) = self.pool.iter().position(|r| r.id == t.id) {
            let r = self.pool.swap_remove(i);
            self.begin(r, at);
            return;
        }
        self.loading = true;
        let rush = self.jumped.elapsed() < Duration::from_millis(450);
        self.jumped = Instant::now();
        let (tx, token) = (self.tx.clone(), self.token);
        std::thread::spawn(move || {
            // Si hay que buscarla, espera un instante por si se sigue saltando.
            std::thread::sleep(Duration::from_millis(match audio::cached(&t) {
                true if rush => 90,
                true => 0,
                false => 220,
            }));
            if audio::LATEST.load(Ordering::SeqCst) != token {
                return;
            }
            let res = audio::prepare(&t, Some(token));
            let _ = tx.send(Cmd::Loaded { token, at, res });
        });
    }
    fn begin(&mut self, r: Ready, at: f64) {
        let (dur, play, vol) = (r.dur, self.playing, self.volume);
        self.loading = false;
        self.faded = 1.0;
        if let Some(o) = self.output() {
            o.volume(vol);
            o.start(r, play);
            if at > 0.0 {
                o.seek(at);
            }
            self.dur = dur;
            self.loaded = true;
        }
    }
    fn go(&mut self, i: usize) {
        let Some(t) = self.tracks.get(i) else { return };
        self.dur = t.duration_ms;
        self.index = i;
        self.playing = true;
        self.resume = 0.0;
        self.noted = false;
        // Lo anterior calla ya; la carga ocurre al acabar de atender los clics.
        if let Some(o) = &mut self.out {
            o.stop();
        }
        self.loaded = false;
        self.loading = true;
        self.unsaved = true;
        self.token += 1;
        self.due = Some(0.0);
    }
    fn advance(&mut self, auto: bool) {
        if self.tracks.is_empty() {
            return;
        }
        if auto && self.repeat == Repeat::One {
            return self.go(self.index);
        }
        let end = self.index + 1 >= self.tracks.len();
        if (auto && !self.cfg.autoplay) || (end && self.repeat != Repeat::All) {
            if auto {
                self.playing = false;
                self.loaded = false;
            }
            return;
        }
        self.go(if end { 0 } else { self.index + 1 });
    }

    fn handle(&mut self, c: Cmd) {
        match c {
            Cmd::Play(t, i) => {
                self.tracks = Arc::new(t);
                self.shuffle = false;
                self.go(i);
            }
            Cmd::Jump(i) => self.go(i),
            Cmd::Toggle => {
                let p = !self.playing;
                self.handle(Cmd::SetPlaying(p));
            }
            Cmd::SetPlaying(p) => {
                if self.tracks.is_empty() || p == self.playing {
                    return;
                }
                self.playing = p;
                if self.loaded {
                    if let Some(o) = &self.out {
                        if p { o.play() } else { o.pause() }
                    }
                } else if p && !self.loading {
                    let at = self.resume;
                    self.go(self.index);
                    self.due = Some(at);
                }
            }
            Cmd::Next => self.advance(false),
            Cmd::Prev => {
                if self.loaded && self.out.as_ref().is_some_and(|o| o.pos_ms() > 4000.0) {
                    self.handle(Cmd::Seek(0.0));
                } else {
                    self.go(self.index.saturating_sub(1));
                }
            }
            Cmd::Seek(ms) => {
                let max = (self.dur - 500.0).max(0.0);
                if let Some(o) = self.out.as_mut().filter(|_| self.loaded) {
                    o.seek(ms.clamp(0.0, max));
                }
            }
            Cmd::Volume(v) => {
                self.volume = v;
                if let Some(o) = &mut self.out {
                    o.volume(v * self.faded);
                }
            }
            Cmd::Shuffle => {
                self.shuffle = !self.shuffle;
                if self.shuffle && self.index + 1 < self.tracks.len() {
                    // Mezcla lo que queda; lo ya escuchado se queda atrás.
                    let t = Arc::make_mut(&mut self.tracks);
                    Rng::default().shuffle(&mut t[self.index + 1..]);
                }
                self.save();
            }
            Cmd::Repeat => {
                self.repeat = match self.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
                self.save();
            }
            Cmd::PlayNext(t) => {
                if self.tracks.is_empty() {
                    return self.handle(Cmd::Play(vec![t], 0));
                }
                let at = self.index + 1;
                Arc::make_mut(&mut self.tracks).insert(at, t);
                self.save();
            }
            Cmd::Enqueue(v) => {
                if self.tracks.is_empty() {
                    return self.handle(Cmd::Play(v, 0));
                }
                Arc::make_mut(&mut self.tracks).extend(v);
                self.save();
            }
            Cmd::Remove(i) => {
                if i < self.tracks.len() && i != self.index {
                    Arc::make_mut(&mut self.tracks).remove(i);
                    if i < self.index {
                        self.index -= 1;
                    }
                    self.save();
                }
            }
            Cmd::ClearRest => {
                let n = self.index + 1;
                Arc::make_mut(&mut self.tracks).truncate(n);
                self.extending = self.tracks.last().map(|t| t.id.clone());
                self.save();
            }
            Cmd::Config(c) => {
                let device = c.device != self.cfg.device;
                self.cfg = c;
                if device {
                    self.reopen();
                }
            }
            Cmd::Loaded { token, at, res } => {
                if token != self.token {
                    return;
                }
                match res {
                    Ok(r) => self.begin(r, at),
                    Err(e) => {
                        eprintln!("audio: {e}");
                        self.loading = false;
                        self.playing = false;
                        let name = self.tracks.get(self.index).map(|t| t.title.clone()).unwrap_or_default();
                        self.toast("No se encontró la canción completa", &name);
                    }
                }
            }
            Cmd::NextReady { id, res } => {
                self.pool_busy.retain(|x| *x != id);
                match res {
                    Ok(r) => self.pool.push(r),
                    Err(_) => self.pool_bad.push((id, Instant::now())),
                }
            }
            Cmd::More { seed, tracks } => {
                if !tracks.is_empty() && self.tracks.last().is_some_and(|t| t.id == seed) {
                    Arc::make_mut(&mut self.tracks).extend(tracks);
                    self.save();
                }
            }
            Cmd::Quit => {}
        }
    }

    /// Cambia de salida sin perder el punto de la canción.
    fn reopen(&mut self) {
        let at = self.out.as_ref().filter(|_| self.loaded).map(|o| o.pos_ms());
        self.out = None;
        self.pool.clear();
        if let Some(at) = at {
            self.load(at);
        }
    }

    fn tick(&mut self) -> bool {
        let mut dirty = false;
        // Se conectaron o quitaron unos auriculares: se sigue por la salida nueva.
        if self.out.is_some() && self.checked.elapsed() > Duration::from_secs(3) {
            self.checked = Instant::now();
            if self.cfg.device.is_empty() {
                let d = audio::default_device();
                if !d.is_empty() && d != self.opened {
                    self.reopen();
                    dirty = true;
                }
            }
        }
        if let Some(o) = self.out.as_mut().filter(|_| self.loaded) {
            let pos = o.pos_ms();
            // Transición: se atenúa el final.
            let span = self.cfg.crossfade as f64 * 1000.0;
            let f = if span > 0.0 && self.dur > span { ((self.dur - pos) / span).clamp(0.0, 1.0) as f32 } else { 1.0 };
            if (f - self.faded).abs() > 0.004 {
                self.faded = f;
                o.volume(self.volume * f);
            }
            if self.playing && o.ended() {
                dirty = true;
                if o.failed() {
                    self.resume = pos;
                    (self.playing, self.loaded) = (false, false);
                    self.toast("Se perdió la conexión", "Dale a reproducir para seguir donde iba");
                } else {
                    self.advance(true);
                }
            }
        }
        self.prepare_next();
        self.extend();
        dirty
    }

    /// Deja abiertas las 8 siguientes (solo su principio) y la anterior, y localiza las 8 que vienen.
    fn prepare_next(&mut self) {
        let n = self.tracks.len();
        // Recién abierta la app: la canción pendiente queda lista para el primer clic.
        let first = !self.playing && !self.loaded && !self.loading && self.index < n;
        if !self.playing && !first {
            return;
        }
        if !first && self.ahead != Some((self.index, n)) && !self.loading {
            self.ahead = Some((self.index, n));
            prefetch_all(self.tracks.iter().skip(self.index + 1).take(8).chain(self.tracks.first().filter(|_| self.repeat == Repeat::All)));
        }
        // La que acaba de sonar unos segundos cuenta como escuchada; las saltadas no.
        if !self.noted && self.loaded && self.out.as_ref().is_some_and(|o| o.pos_ms() > 2500.0) {
            self.noted = true;
            let _ = self.ev.send(Event::Played(self.tracks[self.index].clone()));
        }
        if self.loading {
            return;
        }
        let mut near: Vec<usize> = (self.index + 1..n).take(8).collect();
        if near.is_empty() && self.repeat == Repeat::All && n > 1 {
            near.push(0);
        }
        near.extend(self.index.checked_sub(1));
        if first {
            near = vec![self.index];
        }
        let tracks = self.tracks.clone();
        self.pool.retain(|r| near.iter().any(|i| tracks[*i].id == r.id));
        self.pool_bad.retain(|b| b.1.elapsed() < Duration::from_secs(20));
        for i in near {
            let t = &tracks[i];
            if self.pool_busy.len() >= 3 {
                break;
            }
            if self.pool.iter().any(|r| r.id == t.id) || self.pool_busy.contains(&t.id) || self.pool_bad.iter().any(|b| b.0 == t.id) || !audio::cached(t) {
                continue;
            }
            self.pool_busy.push(t.id.clone());
            let (tx, t) = (self.tx.clone(), t.clone());
            std::thread::spawn(move || {
                let res = audio::prepare(&t, None);
                let _ = tx.send(Cmd::NextReady { id: t.id.clone(), res });
            });
        }
    }

    /// Sin fin: cuando quedan pocas canciones se añaden parecidas.
    fn extend(&mut self) {
        if !self.cfg.auto_radio || !self.playing || self.repeat != Repeat::Off || self.index + 2 < self.tracks.len() {
            return;
        }
        let Some(seed) = self.tracks.last().cloned() else { return };
        if self.extending.as_ref() == Some(&seed.id) {
            return;
        }
        self.extending = Some(seed.id.clone());
        let tail: Vec<Track> = self.tracks.iter().rev().take(60).cloned().collect();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let tracks = recommend::similar_to(&seed, &tail, 25);
            let _ = tx.send(Cmd::More { seed: seed.id, tracks });
        });
    }
}

// ---------------- precarga ----------------

type Pending = (Mutex<VecDeque<Track>>, Condvar);
static PENDING: LazyLock<&'static Pending> = LazyLock::new(|| {
    let q: &'static Pending = Box::leak(Box::default());
    std::thread::spawn(move || {
        loop {
            let mut v: Vec<Track> = {
                let mut g = q.0.lock().unwrap();
                loop {
                    if !g.is_empty() {
                        // Una tanda corta: lo que se pida después no espera mucho.
                        let k = g.len().min(3);
                        break g.drain(..k).collect();
                    }
                    g = q.1.wait(g).unwrap();
                }
            };
            v.retain(audio::worth);
            if v.is_empty() {
                continue;
            }
            *BATCH.lock().unwrap() = v.iter().map(|t| t.id.clone()).collect();
            // La detuvo un clic: lo que falte vuelve a la cola, detrás de lo nuevo.
            if !audio::resolve_many(&v) {
                let mut g = q.0.lock().unwrap();
                for t in v {
                    if audio::worth(&t) && !g.iter().any(|x| x.id == t.id) {
                        g.push_back(t);
                    }
                }
                g.truncate(10);
            }
            BATCH.lock().unwrap().clear();
        }
    });
    q
});
static BATCH: Mutex<Vec<String>> = Mutex::new(vec![]);

/// Localiza el audio por adelantado; lo último que se pide va primero.
pub fn prefetch(t: &Track) {
    if audio::paused() {
        return;
    }
    push(vec![t.clone()]);
}
fn prefetch_all<'a>(v: impl Iterator<Item = &'a Track>) {
    push(v.cloned().collect());
}
fn push(mut v: Vec<Track>) {
    v.retain(audio::worth);
    let Some(first) = v.first().map(|t| t.id.clone()) else { return };
    let mut g = PENDING.0.lock().unwrap();
    let busy = BATCH.lock().unwrap().clone();
    v.retain(|t| !busy.contains(&t.id));
    g.retain(|x| !v.iter().any(|t| t.id == x.id));
    v.into_iter().rev().for_each(|t| g.push_front(t));
    g.truncate(10);
    PENDING.1.notify_one();
    drop(g);
    // Lo más urgente no está en la tanda en marcha: se adelanta.
    if !busy.is_empty() && !busy.contains(&first) {
        audio::stop_prefetch();
    }
}
