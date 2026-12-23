//! Audio completo: busca el vídeo por HTTP, yt-dlp saca la dirección y el
//! sonido se va leyendo por partes mientras suena. La siguiente canción se
//! prepara antes, así que pasar de canción es inmediato.
use crate::{
    net::{self, Res},
    store,
    types::Track,
};
use rodio::{
    Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source,
    cpal::traits::{DeviceTrait, HostTrait},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// ---------------- yt-dlp ----------------

fn ytdlp_path() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut c: Vec<PathBuf> = exe.ancestors().skip(1).take(4).map(|d| d.join("yt-dlp").join("yt-dlp.exe")).collect();
    c.push(store::dir().join("yt-dlp").join("yt-dlp.exe"));
    c.into_iter().find(|p| p.exists()).unwrap_or("yt-dlp".into())
}
fn command(args: &[&str]) -> Command {
    let mut c = Command::new(ytdlp_path());
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // sin ventana de consola
    }
    c
}
pub fn ytdlp(args: &[&str]) -> Res<String> {
    let o = command(args).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("yt-dlp falló").into());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

// ---------------- dirección del audio ----------------

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Hit {
    url: String,
    until: f64,
    id: String,
}
type Slot = Arc<Mutex<Option<Child>>>;
#[derive(Default)]
struct Resolver {
    cache: HashMap<String, Hit>,
    bad: HashSet<String>,
    waiting: HashMap<String, Arc<Cell>>,
    prefetch: Vec<Slot>,
    play: Vec<Slot>,
    /// Precargas que fallaron: no se repiten solas (al pulsarlas sí).
    failed: HashSet<String>,
    loaded: bool,
}
#[derive(Default)]
struct Cell {
    v: Mutex<Option<Res<String>>>,
    cv: Condvar,
}
impl Resolver {
    fn load(&mut self) {
        if !self.loaded {
            self.loaded = true;
            if let Some(c) = std::fs::read(cache_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
                self.cache = c;
            }
        }
    }
    fn url(&self, k: &str) -> Option<&Hit> {
        self.cache.get(k).filter(|h| !h.url.is_empty() && h.until > now_ms())
    }
    fn put(&mut self, k: String, url: &str, id: String) {
        let now = now_ms();
        self.cache.insert(k, Hit { until: expiry_of(url, now), url: url.into(), id });
        self.cache.values_mut().filter(|h| h.until < now).for_each(|h| h.url.clear());
    }
    fn save(&self) {
        if let Ok(b) = serde_json::to_vec(&self.cache) {
            let _ = std::fs::write(cache_file(), b);
        }
    }
}
static RES: LazyLock<Mutex<Resolver>> = LazyLock::new(Default::default);
static PLAY_JOBS: AtomicU64 = AtomicU64::new(0);
/// Última canción elegida: los trabajos de una anterior se abandonan.
pub static LATEST: AtomicU64 = AtomicU64::new(0);
/// YouTube pidió parar (403/429): hasta entonces no se le busca nada por
/// adelantado; solo se atiende lo que se pulsa.
static PAUSED_UNTIL: AtomicU64 = AtomicU64::new(0);
pub fn paused() -> bool {
    (now_ms() as u64) < PAUSED_UNTIL.load(Ordering::Relaxed)
}
/// Traza de tiempos (solo en la compilación de prueba).
fn trace(what: std::fmt::Arguments) {
    if cfg!(feature = "prueba") {
        eprintln!("  · {:.2} {what}", (now_ms() % 1e6) / 1000.0);
    }
}
fn stale(play: Option<u64>) -> bool {
    play.is_some_and(|k| k != LATEST.load(Ordering::SeqCst))
}
static PREFETCH_GATE: Mutex<()> = Mutex::new(());
pub const STOPPED: &str = "detenida";

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0)
}
/// Las direcciones traen `expire=`: se usan hasta 20 min antes.
pub fn expiry_of(url: &str, now: f64) -> f64 {
    let at = url.split(['?', '&']).find_map(|p| p.strip_prefix("expire=")).and_then(|x| x.parse::<f64>().ok());
    at.map(|s| s * 1000.0).unwrap_or(now + 18_000_000.0) - 1_200_000.0
}
fn key(t: &Track) -> String {
    format!("{}|{}", t.artists, t.title).to_lowercase()
}
fn cache_file() -> PathBuf {
    store::dir().join("audio-v2.json")
}

/// `play`: lo pidió el usuario; las precargas en marcha se detienen para que
/// extraiga en solitario (en paralelo solo se frenan entre sí).
fn resolve(t: &Track, play: Option<u64>, fresh: bool) -> Res<String> {
    let k = key(t);
    let (cell, owner, id) = {
        let mut r = RES.lock().unwrap();
        r.load();
        if fresh && let Some(h) = r.cache.get_mut(&k) {
            h.url.clear();
        }
        if let Some(h) = r.url(&k) {
            return Ok(h.url.clone());
        }
        let id = r.cache.get(&k).map(|h| h.id.clone()).filter(|i| !i.is_empty() && !r.bad.contains(i));
        match r.waiting.get(&k) {
            Some(c) => (c.clone(), false, id),
            None => {
                let c = Arc::new(Cell::default());
                r.waiting.insert(k.clone(), c.clone());
                (c, true, id)
            }
        }
    };
    if !owner {
        let v = {
            let mut g = cell.v.lock().unwrap();
            while g.is_none() {
                g = cell.cv.wait(g).unwrap();
            }
            g.clone().unwrap()
        };
        // La precarga que lo estaba resolviendo pudo ser detenida: se intenta aquí.
        return if v.is_err() && play.is_some() && !stale(play) { resolve(t, play, false) } else { v };
    }
    let _gate;
    if play.is_some() {
        PLAY_JOBS.fetch_add(1, Ordering::SeqCst);
    } else {
        _gate = PREFETCH_GATE.lock().unwrap_or_else(|e| e.into_inner());
        while PLAY_JOBS.load(Ordering::SeqCst) > 0 {
            std::thread::sleep(Duration::from_millis(80));
        }
    }
    let out = extract(t, id, play);
    if play.is_some() {
        PLAY_JOBS.fetch_sub(1, Ordering::SeqCst);
    }
    let mut r = RES.lock().unwrap();
    r.waiting.remove(&k);
    let v = out.map(|(url, id)| {
        r.failed.remove(&k);
        r.put(k, &url, id);
        r.save();
        url
    });
    drop(r);
    *cell.v.lock().unwrap() = Some(v.clone());
    cell.cv.notify_all();
    v
}

/// ¿Ya se sabe de dónde suena? Abrirla entonces es inmediato.
pub fn cached(t: &Track) -> bool {
    let mut r = RES.lock().unwrap();
    r.load();
    r.url(&key(t)).is_some()
}
/// Vídeo de YouTube del que sale su audio, si ya se conoce.
pub fn video(t: &Track) -> String {
    let mut r = RES.lock().unwrap();
    r.load();
    r.cache.get(&key(t)).map(|h| h.id.clone()).unwrap_or_default()
}
/// ¿Merece la pena buscarla por adelantado?
pub fn worth(t: &Track) -> bool {
    !cached(t) && !RES.lock().unwrap().failed.contains(&key(t))
}
/// Detiene las búsquedas adelantadas en marcha.
pub fn stop_prefetch() {
    kill(std::mem::take(&mut RES.lock().unwrap().prefetch));
}
fn kill(v: Vec<Slot>) {
    for slot in v {
        if let Some(mut c) = slot.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Localiza varias canciones con un solo arranque de yt-dlp: ~1 s cada una en
/// vez de ~2,6 s. `false` si un clic la detuvo (lo que falte se repite luego).
pub fn resolve_many(ts: &[Track]) -> bool {
    let gate = PREFETCH_GATE.lock().unwrap_or_else(|e| e.into_inner());
    while PLAY_JOBS.load(Ordering::SeqCst) > 0 {
        std::thread::sleep(Duration::from_millis(60));
    }
    let bad = RES.lock().unwrap().bad.clone();
    let mut todo: Vec<(String, String)> = vec![];
    for t in ts {
        if PLAY_JOBS.load(Ordering::SeqCst) > 0 {
            return false;
        }
        let known = RES.lock().unwrap().cache.get(&key(t)).map(|h| h.id.clone()).filter(|i| !i.is_empty() && !bad.contains(i));
        let id = known.or_else(|| find_video(t, &bad, None).ok().flatten());
        if let Some(i) = id {
            remember(t, &i);
            todo.push((i, key(t)));
        }
    }
    if todo.is_empty() {
        // En pausa solo se deja lista la siguiente, al ritmo en que se escucha.
        if paused() && let Some(t) = ts.first() {
            drop(gate);
            return !resolve(t, None, false).is_err_and(|e| e == STOPPED);
        }
        return true;
    }
    let urls: Vec<String> = todo.iter().map(|(i, _)| format!("https://www.youtube.com/watch?v={i}")).collect();
    let mut args = vec!["-f", FORMAT, "--no-warnings", "--ignore-errors", "--no-playlist", "--socket-timeout", "10", "--print", "%(id)s|||%(url)s"];
    args.extend(urls.iter().map(String::as_str));
    let Ok(mut child) = command(&args).stderr(std::process::Stdio::null()).spawn() else { return true };
    let so = child.stdout.take().unwrap();
    let slot: Slot = Arc::new(Mutex::new(Some(child)));
    RES.lock().unwrap().prefetch.push(slot.clone());
    // Cada dirección se guarda en cuanto sale, sin esperar al lote.
    for l in io::BufRead::lines(io::BufReader::new(so)).map_while(Result::ok) {
        if let Some((id, url)) = l.split_once("|||").filter(|x| x.1.starts_with("https://")) {
            let mut r = RES.lock().unwrap();
            todo.retain(|(i, k)| {
                if i == id {
                    r.put(k.clone(), url.trim(), id.into());
                }
                i != id
            });
        }
    }
    let done = slot.lock().unwrap().take().map(|mut c| c.wait()).is_some();
    let mut r = RES.lock().unwrap();
    r.prefetch.retain(|c| !Arc::ptr_eq(c, &slot));
    if done {
        r.failed.extend(todo.into_iter().map(|x| x.1));
    }
    r.save();
    done
}

/// Guarda qué vídeo es: si se interrumpe la carga, no hay que buscarlo otra vez.
fn remember(t: &Track, id: &str) {
    let mut r = RES.lock().unwrap();
    let h = r.cache.entry(key(t)).or_default();
    if h.id != id {
        *h = Hit { id: id.into(), ..Default::default() };
    }
}
fn extract(t: &Track, known: Option<String>, play: Option<u64>) -> Res<(String, String)> {
    let q = format!("{} {} official audio", t.artists, t.title);
    let id = known.or_else(|| {
        let bad = RES.lock().unwrap().bad.clone();
        let i = find_video(t, &bad, play).ok().flatten()?;
        remember(t, &i);
        Some(i)
    });
    if let Some(i) = &id {
        match run(&format!("https://www.youtube.com/watch?v={i}"), play) {
            Err(e) if e != STOPPED => {
                RES.lock().unwrap().bad.insert(i.clone());
            }
            r => return r,
        }
    }
    run(&format!("ytsearch1:{q}"), play)
}

const FORMAT: &str = "bestaudio[ext=m4a][protocol=https]/bestaudio[acodec^=mp4a]";
fn run(target: &str, play: Option<u64>) -> Res<(String, String)> {
    if stale(play) {
        return Err(STOPPED.into());
    }
    if play.is_some() {
        // Solo importa la última que se eligió: lo anterior se detiene.
        let old = {
            let mut r = RES.lock().unwrap();
            let mut v = std::mem::take(&mut r.prefetch);
            v.append(&mut r.play);
            v
        };
        kill(old);
    }
    let args = [
        "-f", FORMAT, "--no-warnings", "--no-playlist", "--socket-timeout", "10",
        "--print", "%(id)s|||%(url)s", target,
    ];
    trace(format_args!("yt-dlp {play:?} {target}"));
    let mut child = command(&args).spawn().map_err(|e| format!("yt-dlp: {e}"))?;
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let slot: Slot = Arc::new(Mutex::new(Some(child)));
    {
        let mut r = RES.lock().unwrap();
        if play.is_some() { r.play.push(slot.clone()) } else { r.prefetch.push(slot.clone()) }
    }
    let eh = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = se.read_to_string(&mut s);
        s
    });
    let mut out = String::new();
    let _ = so.read_to_string(&mut out);
    let errs = eh.join().unwrap_or_default();
    trace(format_args!("yt-dlp {play:?} fin: {} {}", out.len(), errs.trim()));
    let child = slot.lock().unwrap().take();
    match child {
        Some(mut c) => {
            let _ = c.wait();
        }
        None => return Err(STOPPED.into()),
    }
    {
        let mut r = RES.lock().unwrap();
        r.prefetch.retain(|c| !Arc::ptr_eq(c, &slot));
        r.play.retain(|c| !Arc::ptr_eq(c, &slot));
    }
    out.lines()
        .find_map(|l| l.split_once("|||"))
        .filter(|(_, u)| u.starts_with("https://"))
        .map(|(i, u)| (u.trim().to_string(), i.trim().to_string()))
        .ok_or_else(|| errs.lines().last().unwrap_or("Sin audio").chars().take(200).collect())
}

pub fn parse_dur(s: &str) -> f64 {
    let mut a = 0.0;
    for p in s.split(':') {
        match p.trim().parse::<f64>() {
            Ok(n) => a = a * 60.0 + n,
            Err(_) => return 0.0,
        }
    }
    a * 1000.0
}
fn walk_videos(v: &Value, out: &mut Vec<(String, f64)>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| walk_videos(x, out)),
        Value::Object(o) => {
            if let Some(r) = o.get("videoRenderer")
                && let Some(id) = r["videoId"].as_str()
            {
                out.push((id.into(), parse_dur(r["lengthText"]["simpleText"].as_str().unwrap_or(""))));
            }
            o.values().for_each(|x| walk_videos(x, out));
        }
        _ => {}
    }
}
fn ask(url: &str, body: Value, play: Option<u64>) -> Res<Value> {
    // De una en una: varias a la vez hacen que YouTube corte el servicio.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // Mientras esperaba turno se eligió otra canción (o hay una elegida esperando).
    if stale(play) || (play.is_none() && PLAY_JOBS.load(Ordering::SeqCst) > 0) {
        return Err(STOPPED.into());
    }
    if paused() {
        return Err("en pausa".into());
    }
    trace(format_args!("busca {}", body["query"]));
    let mut r = net::AGENT.post(url).send_json(body).map_err(|e| {
        if matches!(e, ureq::Error::StatusCode(403 | 429)) {
            PAUSED_UNTIL.store(now_ms() as u64 + 30 * 60_000, Ordering::Relaxed);
        }
        trace(format_args!("busca: {e}"));
        e.to_string()
    })?;
    trace(format_args!("busca ok"));
    r.body_mut().with_config().limit(20 << 20).read_json().map_err(|e| e.to_string())
}
/// Primero YouTube Music: ahí está la grabación del disco, con la que coinciden
/// las letras. Un videoclip suele traer una introducción que las descuadra.
fn find_video(t: &Track, bad: &HashSet<String>, play: Option<u64>) -> Res<Option<String>> {
    let body = json!({
        "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250310.01.00", "hl": "en", "gl": "US" } },
        "query": format!("{} {}", t.artists, t.title),
        "params": "EgWKAQIIAWoKEAkQBRAKEAMQBA==",
    });
    match ask("https://music.youtube.com/youtubei/v1/search?prettyPrint=false", body, play) {
        Ok(v) => {
            let mut list = vec![];
            walk_songs(&v, &mut list);
            list.retain(|s| !bad.contains(&s.id));
            if let Some(id) = pick_song(&list, t) {
                return Ok(Some(id));
            }
        }
        Err(e) if e == STOPPED => return Err(e),
        Err(_) => {}
    }
    search_video(&format!("{} {} official audio", t.artists, t.title), t.duration_ms, bad, play)
}
pub struct Found {
    pub id: String,
    pub title: String,
    pub info: String,
    pub dur: f64,
}
fn walk_songs(v: &Value, out: &mut Vec<Found>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| walk_songs(x, out)),
        Value::Object(o) => {
            if let Some(r) = o.get("musicResponsiveListItemRenderer")
                && let Some(id) = r["playlistItemData"]["videoId"].as_str()
            {
                let col = |i: usize| -> String {
                    let runs = &r["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"];
                    runs.as_array().map(|a| a.iter().filter_map(|x| x["text"].as_str()).collect()).unwrap_or_default()
                };
                let info = col(1);
                let dur = info.rsplit('•').map(parse_dur).find(|d| *d > 0.0).unwrap_or(0.0);
                out.push(Found { id: id.into(), title: col(0), info, dur });
            }
            o.values().for_each(|x| walk_songs(x, out));
        }
        _ => {}
    }
}
/// La misma canción, del mismo artista y con la misma duración (±4 s).
pub fn pick_song(list: &[Found], t: &Track) -> Option<String> {
    use crate::text::{main_artist, norm_tight, similar};
    let artist = norm_tight(&main_artist(&t.artists));
    let far = |s: &Found| if t.duration_ms > 0.0 { (s.dur - t.duration_ms).abs() } else { 0.0 };
    list.iter()
        .filter(|s| far(s) <= 4000.0 && similar(&s.title, &t.title) >= 0.5)
        .filter(|s| artist.is_empty() || norm_tight(&s.info).contains(&artist))
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .map(|s| s.id.clone())
}
fn search_video(q: &str, expected: f64, bad: &HashSet<String>, play: Option<u64>) -> Res<Option<String>> {
    let body = json!({ "context": { "client": { "clientName": "WEB", "clientVersion": "2.20250310.00.00", "hl": "en", "gl": "US" } }, "query": q });
    let v = ask("https://www.youtube.com/youtubei/v1/search?prettyPrint=false", body, play)?;
    let mut list = vec![];
    walk_videos(&v, &mut list);
    list.retain(|(i, d)| *d > 0.0 && *d <= 1_200_000.0 && !bad.contains(i));
    Ok(pick_video(&list, expected))
}
/// Vídeo que más se parece a la canción (por duración; ±20 s basta).
pub fn pick_video(list: &[(String, f64)], expected: f64) -> Option<String> {
    let mut best = list.first()?;
    if expected > 0.0 {
        let mut diff = (best.1 - expected).abs();
        for v in list {
            let d = (v.1 - expected).abs();
            if d < diff {
                (best, diff) = (v, d);
            }
            // Con 3 s basta; si no lo hay, el más parecido de todos.
            if diff <= 3_000.0 {
                break;
            }
        }
    }
    Some(best.0.clone())
}

// ---------------- lectura por partes ----------------

const CHUNK: usize = 256 * 1024;
struct Buf {
    data: Vec<u8>,
    have: Vec<bool>,
    taken: Vec<bool>,
    want: usize,
    err: Option<String>,
}
struct Shared {
    b: Mutex<Buf>,
    cv: Condvar,
    stop: AtomicBool,
    len: usize,
    url: String,
    /// Ya se está bajando entera (hasta entonces solo tiene el principio).
    going: AtomicBool,
}
/// Archivo remoto que se descarga en segundo plano y se lee como uno local.
/// Se puede clonar: todos los lectores comparten lo ya descargado.
#[derive(Clone)]
pub struct Stream {
    sh: Arc<Shared>,
    pos: usize,
    /// Lector del decodificador de saltos: termina si la canción se descartó.
    tied: Option<std::sync::Weak<Mutex<Option<Source_>>>>,
    _stop: Arc<StopOnDrop>,
}
/// Al soltar el último lector se corta la descarga.
struct StopOnDrop(Arc<Shared>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
        self.0.cv.notify_all();
    }
}

fn range(url: &str, a: usize, b: usize) -> Res<(Vec<u8>, usize)> {
    let mut r = net::AGENT.get(url).header("Range", format!("bytes={a}-{b}")).call().map_err(|e| e.to_string())?;
    let total = r.headers().get("content-range").and_then(|h| h.to_str().ok()?.rsplit('/').next()?.parse().ok()).unwrap_or(0);
    let mut v = Vec::with_capacity(b - a + 1);
    r.body_mut().as_reader().take((b - a + 1) as u64).read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok((v, total))
}

fn download(sh: &Shared, url: &str, n: usize) {
    while !sh.stop.load(Ordering::Relaxed) {
        // El trozo que hace falta ahora va primero; luego el resto en orden.
        let i = {
            let mut g = sh.b.lock().unwrap();
            let w = g.want;
            let Some(i) = (w..n).chain(0..w).find(|i| !g.taken[*i]) else { return };
            g.taken[i] = true;
            i
        };
        let (a, b) = (i * CHUNK, ((i + 1) * CHUNK).min(sh.len) - 1);
        let mut got = None;
        for k in 0..4 {
            match range(url, a, b) {
                Ok((v, _)) if v.len() == b - a + 1 => {
                    got = Some(v);
                    break;
                }
                _ if sh.stop.load(Ordering::Relaxed) => return,
                _ => std::thread::sleep(Duration::from_millis(300 * (k + 1))),
            }
        }
        let mut g = sh.b.lock().unwrap();
        match got {
            Some(v) => {
                g.data[a..=b].copy_from_slice(&v);
                g.have[i] = true;
            }
            None => g.err = Some("Se cortó la conexión".into()),
        }
        sh.cv.notify_all();
    }
}

impl Stream {
    pub fn open(url: &str) -> Res<Self> {
        let (first, len) = range(url, 0, CHUNK - 1)?;
        if len == 0 || first.is_empty() {
            return Err("El audio no respondió".into());
        }
        let n = len.div_ceil(CHUNK);
        let mut data = vec![0; len];
        data[..first.len()].copy_from_slice(&first);
        let mut have = vec![false; n];
        have[0] = true;
        let b = Mutex::new(Buf { data, taken: have.clone(), have, want: 0, err: None });
        let sh = Arc::new(Shared { b, cv: Condvar::new(), stop: AtomicBool::new(false), len, url: url.into(), going: AtomicBool::new(false) });
        Ok(Self { _stop: Arc::new(StopOnDrop(sh.clone())), sh, pos: 0, tied: None })
    }
}
impl Stream {
    /// Empieza a bajar el resto del archivo.
    fn go(&self) {
        if self.sh.going.swap(true, Ordering::SeqCst) {
            return;
        }
        let n = self.sh.len.div_ceil(CHUNK);
        for _ in 0..3.min(n - 1) {
            let sh = self.sh.clone();
            std::thread::spawn(move || download(&sh, &sh.url, n));
        }
    }
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.sh.len || buf.is_empty() {
            return Ok(0);
        }
        if self.tied.as_ref().is_some_and(|w| w.strong_count() == 0) {
            return Err(io::Error::other("descartada"));
        }
        let i = self.pos / CHUNK;
        let t0 = Instant::now();
        let mut g = self.sh.b.lock().unwrap();
        g.want = i;
        if !g.have[i] {
            self.go();
        }
        while !g.have[i] {
            if let Some(e) = &g.err {
                return Err(io::Error::other(e.clone()));
            }
            if t0.elapsed() > Duration::from_secs(25) {
                return Err(io::Error::other("sin respuesta"));
            }
            g = self.sh.cv.wait_timeout(g, Duration::from_millis(500)).unwrap().0;
        }
        let end = ((i + 1) * CHUNK).min(self.sh.len).min(self.pos + buf.len());
        let n = end - self.pos;
        buf[..n].copy_from_slice(&g.data[self.pos..end]);
        self.pos = end;
        Ok(n)
    }
}
impl Seek for Stream {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        let n = match p {
            SeekFrom::Start(x) => x as i64,
            SeekFrom::End(x) => self.sh.len as i64 + x,
            SeekFrom::Current(x) => self.pos as i64 + x,
        };
        if n < 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.pos = n as usize;
        Ok(n as u64)
    }
}

type Source_ = Decoder<io::BufReader<Stream>>;
/// Canción lista para sonar. Empieza con el primer trozo descargado; el
/// decodificador que permite saltar (tiene que recorrer el archivo entero) se
/// prepara por detrás.
pub struct Ready {
    pub id: String,
    pub dur: f64,
    source: Source_,
    stream: Stream,
    jump: Arc<Mutex<Option<Source_>>>,
}
fn decoder(s: Stream, seekable: bool) -> Res<Source_> {
    let len = s.sh.len as u64;
    let b = Decoder::builder().with_data(io::BufReader::with_capacity(64 * 1024, s)).with_hint("m4a").with_seekable(seekable);
    if seekable { b.with_byte_len(len).build() } else { b.build() }.map_err(|e| e.to_string())
}
fn open(t: &Track, url: &str) -> Res<Ready> {
    let s = Stream::open(url)?;
    trace(format_args!("trozo {}", t.title));
    let source = decoder(s.clone(), false)?;
    trace(format_args!("lista {}", t.title));
    let dur = source.total_duration().map(|d| d.as_secs_f64() * 1000.0).filter(|d| *d > 1000.0).unwrap_or(t.duration_ms);
    Ok(Ready { id: t.id.clone(), dur, source, stream: s, jump: Default::default() })
}
impl Ready {
    /// Va a sonar: se baja el resto y se prepara el decodificador de saltos.
    fn launch(&self) {
        self.stream.go();
        let slot = Arc::downgrade(&self.jump);
        let s = Stream { tied: Some(slot.clone()), ..self.stream.clone() };
        std::thread::spawn(move || {
            if let Ok(d) = decoder(s, true)
                && let Some(slot) = slot.upgrade()
            {
                *slot.lock().unwrap() = Some(d);
            }
        });
    }
}
/// `play`: número de la elección del usuario; `None` = por adelantado.
pub fn prepare(t: &Track, play: Option<u64>) -> Res<Ready> {
    let url = resolve(t, play, false)?;
    if stale(play) {
        return Err(STOPPED.into());
    }
    // La dirección guardada pudo caducar: se pide otra una vez.
    open(t, &url).or_else(|_| open(t, &resolve(t, play, true)?))
}

// ---------------- salida ----------------

pub struct Output {
    sink: MixerDeviceSink,
    player: Player,
    jump: Arc<Mutex<Option<Source_>>>,
    /// La fuente actual ya admite saltos.
    seekable: bool,
    /// Salto pedido antes de que estuviera listo el decodificador.
    pending: Option<f64>,
    vol: f32,
}
pub fn devices() -> Vec<String> {
    let Ok(d) = rodio::cpal::default_host().output_devices() else { return vec![] };
    d.filter_map(|d| Some(d.description().ok()?.name().to_string())).collect()
}
pub fn default_device() -> String {
    let d = rodio::cpal::default_host().default_output_device();
    d.and_then(|d| Some(d.description().ok()?.name().to_string())).unwrap_or_default()
}
impl Output {
    pub fn open(device: &str) -> Res<Self> {
        let named = |n: &str| rodio::cpal::default_host().output_devices().ok()?.find(|d| d.description().is_ok_and(|x| x.name() == n));
        let dev = if device.is_empty() { None } else { named(device) };
        let b = match dev {
            Some(d) => DeviceSinkBuilder::from_device(d),
            None => DeviceSinkBuilder::from_default_device(),
        };
        let mut sink = b.and_then(|b| b.open_sink_or_fallback()).map_err(|e| e.to_string())?;
        sink.log_on_drop(false);
        let player = Player::connect_new(sink.mixer());
        Ok(Self { sink, player, jump: Default::default(), seekable: false, pending: None, vol: 1.0 })
    }
    pub fn start(&mut self, r: Ready, play: bool) {
        self.stop();
        r.launch();
        self.jump = r.jump;
        self.replace(r.source, play);
    }
    fn replace(&mut self, s: Source_, play: bool) {
        let p = Player::connect_new(self.sink.mixer());
        p.set_volume(curve(self.vol));
        if !play {
            p.pause();
        }
        p.append(s);
        std::mem::replace(&mut self.player, p).stop();
    }
    pub fn stop(&mut self) {
        self.player.stop();
        self.player = Player::connect_new(self.sink.mixer());
        (self.seekable, self.pending, self.jump) = (false, None, Default::default());
    }
    pub fn play(&self) {
        self.player.play()
    }
    pub fn pause(&self) {
        self.player.pause()
    }
    pub fn pos_ms(&self) -> f64 {
        self.pending.unwrap_or_else(|| self.player.get_pos().as_secs_f64() * 1000.0)
    }
    pub fn seek(&mut self, ms: f64) {
        self.pending = Some(ms.max(0.0));
        self.tick();
    }
    /// Aplica el salto pendiente en cuanto se puede. `true` si sigue esperando.
    pub fn tick(&mut self) -> bool {
        let Some(ms) = self.pending else { return false };
        if !self.seekable {
            let Some(s) = self.jump.lock().unwrap().take() else { return true };
            let play = !self.player.is_paused();
            self.replace(s, play);
            self.seekable = true;
        }
        let _ = self.player.try_seek(Duration::from_secs_f64(ms / 1000.0));
        self.pending = None;
        false
    }
    pub fn volume(&mut self, v: f32) {
        self.vol = v;
        self.player.set_volume(curve(v))
    }
    pub fn ended(&self) -> bool {
        self.pending.is_none() && self.player.empty()
    }
}
/// El oído no es lineal: con esta curva el control de volumen se nota parejo.
fn curve(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.6)
}
