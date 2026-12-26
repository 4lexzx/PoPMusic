//! Audio completo: busca el vídeo por HTTP, yt-dlp saca la dirección y el
//! sonido se va leyendo por partes mientras suena. La siguiente canción se
//! prepara antes, así que pasar de canción es inmediato.
use crate::{
    net::{self, Res},
    song::{Control, Song},
    store,
    types::Track,
};
use rodio::{
    DeviceSinkBuilder, MixerDeviceSink, Player,
    cpal::traits::{DeviceTrait, HostTrait},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Condvar, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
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
/// Lo que se busca por adelantado cede el paso a todo lo demás.
fn later(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000 | 0x0000_4000);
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
            let read = |p: PathBuf| serde_json::from_slice::<HashMap<String, Hit>>(&std::fs::read(p).ok()?).ok();
            self.cache = read(cache_file()).unwrap_or_else(|| {
                // De la versión anterior solo vale saber qué vídeo es cada una.
                let mut c = read(store::dir().join("audio-v2.json")).unwrap_or_default();
                c.values_mut().for_each(|h| h.url.clear());
                c
            });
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
    let raw = url.split_once("/expire/").and_then(|x| x.1.split('/').next());
    let at = raw.or_else(|| url.split(['?', '&']).find_map(|p| p.strip_prefix("expire="))).and_then(|x| x.parse::<f64>().ok());
    at.map(|s| s * 1000.0).unwrap_or(now + 18_000_000.0) - 1_200_000.0
}
fn key(t: &Track) -> String {
    format!("{}|{}", t.artists, t.title).to_lowercase()
}
fn cache_file() -> PathBuf {
    store::dir().join("audio-v3.json")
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
    let Ok(mut child) = later(&mut command(&args)).stderr(std::process::Stdio::null()).spawn() else { return true };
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
pub fn remember(t: &Track, id: &str) {
    let mut r = RES.lock().unwrap();
    r.load();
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

/// Audio por segmentos (AAC 128 kbps). Las direcciones directas no sirven:
/// solo entregan el primer mega.
const FORMAT: &str = "234/bestaudio[protocol^=m3u8]";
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
    let mut c = command(&args);
    if play.is_none() {
        later(&mut c);
    }
    let mut child = c.spawn().map_err(|e| format!("yt-dlp: {e}"))?;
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

// ---------------- canción abierta ----------------

/// Canción lista para sonar: abierta con solo su primer segmento.
pub struct Ready {
    pub id: String,
    pub dur: f64,
    song: Song,
    ctl: Control,
}
fn open(t: &Track, url: &str) -> Res<Ready> {
    let again = t.clone();
    // Si la dirección deja de servir a media canción, se pide otra.
    let (ctl, song) = Control::open(url, move || resolve(&again, Some(LATEST.load(Ordering::SeqCst)), true))?;
    trace(format_args!("lista {}", t.title));
    Ok(Ready { id: t.id.clone(), dur: ctl.dur_ms(), song, ctl })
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
    ctl: Option<Control>,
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
        Ok(Self { sink, player, ctl: None, vol: 1.0 })
    }
    pub fn start(&mut self, r: Ready, play: bool) {
        r.ctl.go();
        let p = Player::connect_new(self.sink.mixer());
        p.set_volume(curve(self.vol));
        if !play {
            p.pause();
        }
        p.append(r.song);
        std::mem::replace(&mut self.player, p).stop();
        self.ctl = Some(r.ctl);
    }
    pub fn stop(&mut self) {
        self.player.stop();
        self.player = Player::connect_new(self.sink.mixer());
        self.ctl = None;
    }
    pub fn play(&self) {
        self.player.play()
    }
    pub fn pause(&self) {
        self.player.pause()
    }
    pub fn pos_ms(&self) -> f64 {
        self.ctl.as_ref().map(Control::pos_ms).unwrap_or(0.0)
    }
    pub fn listen(&self) -> Option<crate::song::Listen> {
        self.ctl.as_ref().map(Control::listen)
    }
    /// Cuánto hace que se leyó esa posición.
    pub fn age_ms(&self) -> f64 {
        self.ctl.as_ref().map(Control::age_ms).unwrap_or(0.0)
    }
    pub fn seek(&mut self, ms: f64) {
        if let Some(c) = &self.ctl {
            c.seek(ms);
        }
    }
    pub fn volume(&mut self, v: f32) {
        self.vol = v;
        self.player.set_volume(curve(v))
    }
    pub fn ended(&self) -> bool {
        self.player.empty()
    }
    /// Terminó porque se perdió la conexión, no porque acabara.
    pub fn failed(&self) -> bool {
        self.ctl.as_ref().is_some_and(Control::failed)
    }
}
/// El oído no es lineal: con esta curva el control de volumen se nota parejo.
fn curve(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.6)
}

/// Canciones enteras de verdad: `VIDEOS="id id" cargo test --release completas -- --ignored --nocapture`
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    #[test]
    #[ignore]
    fn completas() {
        let v = std::env::var("VIDEOS").unwrap();
        let hs: Vec<_> = v.split_whitespace().map(String::from).map(|i| {
            let (url, _) = run(&format!("https://www.youtube.com/watch?v={i}"), None).unwrap_or_else(|e| panic!("{i}: {e}"));
            std::thread::spawn(move || {
                let (c, mut s) = Control::open(&url, || Err("sin repuesto".into())).unwrap();
                c.go();
                let (t, mut heard, mut loud) = (Instant::now(), 0u64, 0u64);
                let k = (rodio::Source::sample_rate(&s).get() as f64) * rodio::Source::channels(&s).get() as f64;
                while let Some(x) = s.next() {
                    if x != 0.0 { heard += 1; loud += (x.abs() > 0.01) as u64 } else if heard == 0 || c.pos_ms() == 0.0 { std::thread::yield_now() }
                    assert!(t.elapsed().as_secs() < 50, "{i} atascada en {:.0} ms", c.pos_ms());
                }
                println!("{i}: dura {:.1}s, llega a {:.1}s, sonido {:.1}s ({:.1}s audibles), {:.1}s", c.dur_ms() / 1e3, c.pos_ms() / 1e3, heard as f64 / k, loud as f64 / k, t.elapsed().as_secs_f64());
                assert!(!c.failed() && c.pos_ms() > c.dur_ms() - 300.0, "{i} incompleta");
            })
        }).collect();
        hs.into_iter().for_each(|h| h.join().unwrap());
    }
}
