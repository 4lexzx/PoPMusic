//! Canciones guardadas por trozos en disco.
//!
//! Cada canción es un archivo que se va rellenando. De las siguientes de la
//! cola se guarda solo el principio, así que al pasar suenan sin esperar a la
//! red; la que suena se descarga con varias conexiones, por delante de lo que
//! se escucha. Lo guardado sirve también en la próxima sesión.
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard, Weak,
        atomic::{AtomicI64, AtomicU64, Ordering},
    },
    time::Duration,
};

pub const CHUNK: u64 = 128 * 1024;
/// Trozos que se guardan de una canción que aún no suena (~20 s).
const HEAD: usize = 3;
/// Trozos que se bajan por delante de la lectura (~1,5 min).
const AHEAD: usize = 12;
const WORKERS: usize = 3;
/// Conexiones cuando se descarga entera para guardarla.
const WORKERS_FULL: usize = 6;

/// Respuestas negativas de [`Reader::read`] y [`Reader::len`].
pub const END: i64 = -1;
pub const FAILED: i64 = -2;
/// Falta la dirección (nunca se tuvo o caducó): hay que dar otra con `set_url`.
pub const NEED_URL: i64 = -3;
/// Todavía no ha llegado: se vuelve a preguntar.
pub const WAIT: i64 = -4;

#[derive(Default)]
struct State {
    url: Option<String>,
    /// Formato y tamaño de lo guardado: trozos de otro formato no se mezclan.
    tag: String,
    len: u64,
    have: Vec<bool>,
    taken: Vec<bool>,
    want: usize,
    readers: usize,
    head: bool,
    /// Se quiere entera (descarga).
    full: bool,
    workers: usize,
    failed: bool,
    /// Cambia si se descarta lo guardado con alguien leyendo.
    epoch: u32,
}
pub struct Song {
    path: PathBuf,
    file: File,
    st: Mutex<State>,
    cv: Condvar,
}

static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static LIMIT: AtomicU64 = AtomicU64::new(256 << 20);
static OPEN: LazyLock<Mutex<HashMap<String, Weak<Song>>>> = LazyLock::new(Default::default);
/// Descargas en marcha: mantienen viva su canción.
static SAVING: LazyLock<Mutex<HashMap<String, Arc<Song>>>> = LazyLock::new(Default::default);
static AGENT_NAME: Mutex<String> = Mutex::new(String::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn init(dir: &Path, limit: u64, user_agent: &str) {
    let _ = fs::create_dir_all(dir);
    *lock(&DIR) = Some(dir.into());
    *lock(&AGENT_NAME) = user_agent.into();
    LIMIT.store(limit, Ordering::Relaxed);
    trim();
}

#[cfg(unix)]
fn pread(f: &File, b: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, b, at)
}
#[cfg(unix)]
fn pwrite(f: &File, b: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, b, at)
}
#[cfg(windows)]
fn pread(f: &File, b: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, b, at)
}
#[cfg(windows)]
fn pwrite(f: &File, b: &[u8], at: u64) -> io::Result<()> {
    std::os::windows::fs::FileExt::seek_write(f, b, at).map(|_| ())
}

fn safe(key: &str) -> String {
    key.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '_' }).take(90).collect()
}
fn param<'a>(url: &'a str, name: &str) -> Option<&'a str> {
    url.split(['?', '&']).find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
}
fn tag_of(url: &str) -> String {
    format!("{}-{}", param(url, "itag").unwrap_or(""), param(url, "clen").unwrap_or(""))
}

pub fn song(key: &str) -> io::Result<Arc<Song>> {
    let mut open = lock(&OPEN);
    if let Some(s) = open.get(key).and_then(Weak::upgrade) {
        return Ok(s);
    }
    let dir = lock(&DIR).clone().ok_or_else(|| io::Error::other("sin carpeta"))?;
    let path = dir.join(safe(key));
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path.with_extension("snd"))?;
    let mut st = State::default();
    // Índice: tamaño, formato y un byte por trozo.
    if let Ok(t) = fs::read_to_string(path.with_extension("idx"))
        && let [len, tag, have] = t.split('|').collect::<Vec<_>>()[..]
        && let Ok(len) = len.parse::<u64>()
        && have.len() as u64 == len.div_ceil(CHUNK)
        && len > 0
    {
        st.len = len;
        st.tag = tag.into();
        st.have = have.bytes().map(|b| b == b'1').collect();
        st.taken = st.have.clone();
        // Marca de uso para saber cuáles borrar antes.
        let _ = file.set_modified(std::time::SystemTime::now());
    }
    let s = Arc::new(Song { path, file, st: Mutex::new(st), cv: Condvar::new() });
    open.retain(|_, w| w.strong_count() > 0);
    open.insert(key.into(), Arc::downgrade(&s));
    Ok(s)
}

/// 0 = nada guardado, 1 = el principio, 2 = entera.
pub fn ready(key: &str) -> i32 {
    let Ok(s) = song(key) else { return 0 };
    let g = lock(&s.st);
    if g.have.is_empty() || !g.have[0] {
        0
    } else if g.have.iter().all(|h| *h) {
        2
    } else {
        1
    }
}

/// Bytes seguidos que ya hay desde el principio.
pub fn prefix(key: &str) -> u64 {
    let Ok(s) = song(key) else { return 0 };
    let g = lock(&s.st);
    (g.have.iter().take_while(|h| **h).count() as u64 * CHUNK).min(g.len)
}

impl Song {
    fn save(&self, g: &State) {
        let have: String = g.have.iter().map(|h| if *h { '1' } else { '0' }).collect();
        let _ = fs::write(self.path.with_extension("idx"), format!("{}|{}|{have}", g.len, g.tag));
    }

    pub fn set_url(self: &Arc<Self>, url: &str) {
        let mut g = lock(&self.st);
        let tag = tag_of(url);
        if g.len > 0 && g.tag != tag {
            let epoch = g.epoch + 1;
            *g = State { readers: g.readers, head: g.head, full: g.full, workers: g.workers, want: g.want, epoch, ..Default::default() };
        }
        g.tag = tag;
        g.url = Some(url.into());
        g.failed = false;
        self.work(&mut g);
        self.cv.notify_all();
    }
    /// Guarda el principio para que empiece al instante cuando le toque.
    pub fn prepare(self: &Arc<Self>) {
        let mut g = lock(&self.st);
        g.head = true;
        self.work(&mut g);
    }
    /// Espera a que el principio esté guardado.
    pub fn wait_head(&self, max: Duration) -> bool {
        let end = std::time::Instant::now() + max;
        let mut g = lock(&self.st);
        loop {
            if g.have.first() == Some(&true) {
                return true;
            }
            let now = std::time::Instant::now();
            if g.failed || g.url.is_none() || now >= end {
                return false;
            }
            g = self.cv.wait_timeout(g, end - now).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// Siguiente trozo que hace falta, si hay alguno.
    fn pick(g: &State) -> Option<usize> {
        if g.len == 0 {
            return (g.workers == 0 && (g.readers > 0 || g.head || g.full)).then_some(0);
        }
        let free = |i: &usize| !g.taken[*i];
        let n = g.have.len();
        if g.readers > 0
            && let Some(i) = (g.want..(g.want + AHEAD).min(n)).find(free)
        {
            return Some(i);
        }
        if g.full {
            return (0..n).find(free);
        }
        if g.readers > 0 {
            return None;
        }
        if g.head { (0..HEAD.min(n)).find(free) } else { None }
    }
    fn work(self: &Arc<Self>, g: &mut State) {
        while g.workers < (if g.full { WORKERS_FULL } else { WORKERS }) && g.url.is_some() && !g.failed {
            let Some(i) = Self::pick(g) else { return };
            if let Some(t) = g.taken.get_mut(i) {
                *t = true;
            }
            g.workers += 1;
            let me = self.clone();
            std::thread::spawn(move || me.run(i));
        }
    }

    fn run(self: Arc<Self>, mut i: usize) {
        loop {
            let (url, len, epoch) = {
                let g = lock(&self.st);
                (g.url.clone(), g.len, g.epoch)
            };
            let got = url.as_deref().ok_or(Fail::Expired).and_then(|u| self.fetch(u, i, len));
            let mut g = lock(&self.st);
            if g.epoch == epoch {
                match got {
                    Ok((data, total)) => {
                        if g.len == 0 {
                            g.len = total;
                            g.have = vec![false; total.div_ceil(CHUNK) as usize];
                            g.taken = g.have.clone();
                        }
                        let ok = pwrite(&self.file, &data, i as u64 * CHUNK).is_ok();
                        (g.have[i], g.taken[i]) = (ok, ok);
                        g.failed |= !ok;
                        self.save(&g);
                    }
                    Err(e) => {
                        if let Some(t) = g.taken.get_mut(i) {
                            *t = false;
                        }
                        match e {
                            // Otra conexión pudo recibir ya una dirección nueva.
                            Fail::Expired if g.url == url => g.url = None,
                            Fail::Expired => {}
                            Fail::Net => g.failed = true,
                        }
                    }
                }
            }
            self.cv.notify_all();
            g.workers -= 1;
            let next = if g.failed || g.url.is_none() { None } else { Self::pick(&g) };
            let Some(n) = next else { return };
            if let Some(t) = g.taken.get_mut(n) {
                *t = true;
            }
            g.workers += 1;
            // Con el tamaño ya conocido se suman más conexiones.
            self.work(&mut g);
            i = n;
        }
    }

    fn fetch(&self, url: &str, i: usize, len: u64) -> Result<(Vec<u8>, u64), Fail> {
        let a = i as u64 * CHUNK;
        let b = if len > 0 { (a + CHUNK).min(len) - 1 } else { a + CHUNK - 1 };
        let ua = lock(&AGENT_NAME).clone();
        for k in 0..4 {
            if k > 0 {
                std::thread::sleep(Duration::from_millis(250 << k));
                // Ya no interesa (se pasó de canción): no se insiste.
                let g = lock(&self.st);
                if g.readers == 0 && !g.head && !g.full {
                    return Err(Fail::Net);
                }
            }
            // Si por la vía de la dirección no hay manera, por la que haya.
            let road = if k < 2 { crate::net::road(url) } else { &crate::net::AGENT };
            let r = road.get(url).header("Range", format!("bytes={a}-{b}")).header("User-Agent", &ua).call();
            let mut r = match r {
                Ok(r) => r,
                Err(ureq::Error::StatusCode(401 | 403 | 404 | 410)) => return Err(Fail::Expired),
                Err(_) => continue,
            };
            // Una página web en vez de audio: la dirección no sirve.
            if r.headers().get("content-type").is_some_and(|t| t.as_bytes().starts_with(b"text/")) {
                return Err(Fail::Expired);
            }
            let total = r.headers().get("content-range").and_then(|h| h.to_str().ok()?.rsplit('/').next()?.parse::<u64>().ok());
            let Some(total) = total.filter(|t| *t > 0) else { return Err(Fail::Net) };
            let need = (a + CHUNK).min(total).saturating_sub(a) as usize;
            let mut v = Vec::with_capacity(need);
            if r.body_mut().as_reader().take(need as u64).read_to_end(&mut v).is_ok() && v.len() == need {
                return Ok((v, total));
            }
        }
        Err(Fail::Net)
    }
}
/// Descarga la canción entera; se consulta con [`progress`].
pub fn download(key: &str, url: &str) -> bool {
    let Ok(s) = song(key) else { return false };
    lock(&SAVING).insert(key.into(), s.clone());
    lock(&s.st).full = true;
    if url.is_empty() {
        let mut g = lock(&s.st);
        s.work(&mut g);
    } else {
        s.set_url(url);
    }
    true
}
/// 0..=1, o [`FAILED`] / [`NEED_URL`].
pub fn progress(key: &str) -> f32 {
    let Some(s) = lock(&SAVING).get(key).cloned() else { return FAILED as f32 };
    let g = lock(&s.st);
    let done = g.have.iter().filter(|h| **h).count();
    if !g.have.is_empty() && done == g.have.len() {
        1.
    } else if g.failed {
        FAILED as f32
    } else if g.url.is_none() {
        NEED_URL as f32
    } else {
        (done as f32 / g.have.len().max(1) as f32).min(0.99)
    }
}
/// Copia la canción entera a `to`. Deja de retenerla en cualquier caso.
pub fn export(key: &str, to: &Path) -> bool {
    let Some(s) = lock(&SAVING).remove(key) else { return false };
    let whole = {
        let mut g = lock(&s.st);
        g.full = false;
        !g.have.is_empty() && g.have.iter().all(|h| *h)
    };
    whole && fs::copy(s.path.with_extension("snd"), to).is_ok_and(|n| n == lock(&s.st).len)
}
/// Código de formato de YouTube de lo guardado (`251`, `140`…).
pub fn format(key: &str) -> String {
    song(key).map(|s| lock(&s.st).tag.split('-').next().unwrap_or("").to_string()).unwrap_or_default()
}
enum Fail {
    Expired,
    Net,
}

/// Lectura de una canción. Al soltarla se deja de descargar.
pub struct Reader {
    song: Arc<Song>,
    pos: AtomicI64,
    epoch: u32,
}
impl Reader {
    pub fn open(key: &str, pos: u64) -> io::Result<Self> {
        let song = song(key)?;
        let epoch = {
            let mut g = lock(&song.st);
            g.readers += 1;
            g.want = (pos / CHUNK) as usize;
            g.failed = false;
            song.work(&mut g);
            g.epoch
        };
        Ok(Self { song, pos: AtomicI64::new(pos as i64), epoch })
    }
    pub fn set_url(&self, url: &str) {
        self.song.set_url(url);
    }
    fn missing(&self, g: MutexGuard<State>) -> i64 {
        if g.failed {
            return FAILED;
        }
        if g.url.is_none() {
            return NEED_URL;
        }
        drop(self.song.cv.wait_timeout(g, Duration::from_millis(60)));
        WAIT
    }
    pub fn len(&self) -> i64 {
        let g = lock(&self.song.st);
        if g.len > 0 { g.len as i64 } else { self.missing(g) }
    }
    pub fn read(&self, buf: &mut [u8]) -> i64 {
        let pos = self.pos.load(Ordering::Relaxed) as u64;
        let i = (pos / CHUNK) as usize;
        let mut g = lock(&self.song.st);
        if g.epoch != self.epoch && pos > 0 {
            return FAILED;
        }
        if g.len == 0 {
            return self.missing(g);
        }
        if pos >= g.len {
            return END;
        }
        if g.want != i {
            g.want = i;
            self.song.work(&mut g);
        }
        if !g.have[i] {
            self.song.work(&mut g);
            return self.missing(g);
        }
        let n = (((i as u64 + 1) * CHUNK).min(g.len) - pos).min(buf.len() as u64) as usize;
        drop(g);
        match pread(&self.song.file, &mut buf[..n], pos) {
            Ok(n) if n > 0 => {
                self.pos.fetch_add(n as i64, Ordering::Relaxed);
                n as i64
            }
            _ => FAILED,
        }
    }
}
impl Drop for Reader {
    fn drop(&mut self) {
        lock(&self.song.st).readers -= 1;
    }
}

/// Borra lo menos usado cuando se pasa del límite.
pub fn trim() {
    let Some(dir) = lock(&DIR).clone() else { return };
    let mut v: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "snd"))
        .filter_map(|e| {
            let idx = fs::read_to_string(e.path().with_extension("idx")).unwrap_or_default();
            let used = idx.rsplit('|').next().unwrap_or("").bytes().filter(|b| *b == b'1').count() as u64 * CHUNK;
            Some((e.metadata().ok()?.modified().ok()?, used, e.path()))
        })
        .collect();
    let mut total: u64 = v.iter().map(|x| x.1).sum();
    v.sort();
    let open = lock(&OPEN);
    let busy: Vec<PathBuf> = open.values().filter_map(Weak::upgrade).map(|s| s.path.with_extension("snd")).collect();
    for (_, used, path) in v {
        if total <= LIMIT.load(Ordering::Relaxed) {
            break;
        }
        if !busy.contains(&path) {
            let _ = fs::remove_file(path.with_extension("idx"));
            let _ = fs::remove_file(&path);
            total -= used;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::atomic::AtomicUsize,
        time::Instant,
    };

    #[test]
    fn misma_via() {
        use ureq::config::IpFamily::*;
        let f = crate::net::family;
        assert_eq!(f("https://x/videoplayback?expire=1&ip=190.1.2.3&id=o"), Some(Ipv4Only));
        assert_eq!(f("https://x/videoplayback?ip=2800%3A200%3A1&id=o"), Some(Ipv6Only));
        assert_eq!(f("https://x/hls/ip/2800:200:1/id/9"), Some(Ipv6Only));
        assert_eq!(f("https://x/hls/ip/190.1.2.3/id/9"), Some(Ipv4Only));
        assert_eq!(f("https://api.deezer.com/chart?limit=1"), None);
    }
    static HITS: AtomicUsize = AtomicUsize::new(0);
    fn body() -> Vec<u8> {
        (0..1_000_003u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect()
    }
    /// Servidor con `Range`; `/mala` responde 403.
    fn serve() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut r = BufReader::new(c.try_clone().unwrap());
                    let mut c = c;
                    loop {
                        let (mut first, mut range) = (String::new(), (0usize, 0usize));
                        loop {
                            let mut l = String::new();
                            if r.read_line(&mut l).unwrap_or(0) == 0 {
                                return;
                            }
                            if l.trim().is_empty() {
                                break;
                            }
                            if first.is_empty() {
                                first = l.clone();
                            }
                            if let Some(x) = l.to_lowercase().strip_prefix("range: bytes=") {
                                let (a, b) = x.trim().split_once('-').unwrap();
                                range = (a.parse().unwrap(), b.parse().unwrap());
                            }
                        }
                        HITS.fetch_add(1, Ordering::SeqCst);
                        if first.contains("mala") {
                            c.write_all(b"HTTP/1.1 403 No\r\nContent-Length: 0\r\n\r\n").unwrap();
                            continue;
                        }
                        let d = body();
                        let b = range.1.min(d.len() - 1);
                        let p = &d[range.0..=b];
                        let h = format!("HTTP/1.1 206 OK\r\nContent-Type: audio/mp4\r\nContent-Length: {}\r\nContent-Range: bytes {}-{b}/{}\r\n\r\n", p.len(), range.0, d.len());
                        std::thread::sleep(Duration::from_millis(15));
                        if c.write_all(h.as_bytes()).and_then(|_| c.write_all(p)).is_err() {
                            return;
                        }
                    }
                });
            }
        });
        at
    }
    fn all(r: &Reader) -> Vec<u8> {
        let (mut out, mut b) = (vec![], vec![0; 5000]);
        let t = Instant::now();
        loop {
            assert!(t.elapsed().as_secs() < 20, "atascado");
            match r.read(&mut b) {
                END => return out,
                WAIT => {}
                n if n > 0 => out.extend(&b[..n as usize]),
                e => panic!("error {e}"),
            }
        }
    }

    #[test]
    fn todo() {
        let dir = std::env::temp_dir().join(format!("popcore-{}", std::process::id()));
        init(&dir, 64 << 20, "prueba");
        let at = serve();

        // Sin dirección se pide; con una caducada, se vuelve a pedir.
        let r = Reader::open("a", 0).unwrap();
        assert_eq!(r.len(), NEED_URL);
        r.set_url(&format!("{at}/mala"));
        while r.len() == WAIT {}
        assert_eq!(r.len(), NEED_URL);
        r.set_url(&format!("{at}/ok?itag=140&clen=1000003"));
        assert_eq!(all(&r), body());
        drop(r);
        assert_eq!(ready("a"), 2);

        // Entera en disco: suena sin red ni dirección, y desde cualquier punto.
        let hits = HITS.load(Ordering::SeqCst);
        let r = Reader::open("a", 700_001).unwrap();
        assert_eq!(r.len(), 1_000_003);
        assert_eq!(all(&r), body()[700_001..]);
        assert_eq!(HITS.load(Ordering::SeqCst), hits);
        drop(r);

        // Preparada: solo baja el principio y se lee al momento.
        let s = song("b").unwrap();
        s.set_url(&format!("{at}/ok"));
        s.prepare();
        assert!(s.wait_head(Duration::from_secs(5)));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(lock(&s.st).have.iter().filter(|h| **h).count(), HEAD);
        assert_eq!(ready("b"), 1);
        let r = Reader::open("b", 0).unwrap();
        let t = Instant::now();
        assert!(r.read(&mut [0; 1000]) > 0);
        assert!(t.elapsed().as_millis() < 5);
        assert_eq!(all(&r).len(), 999_003);
        drop((r, s));

        // Saltar a otro punto mientras descarga.
        let r = Reader::open("c", 900_000).unwrap();
        r.set_url(&format!("{at}/ok"));
        assert_eq!(all(&r), body()[900_000..]);
        drop(r);

        // Descarga entera sin que suene.
        assert!(download("d", &format!("{at}/ok?itag=251")));
        while (0. ..1.).contains(&progress("d")) {}
        assert_eq!(progress("d"), 1.);
        let out = dir.join("d.webm");
        assert!(export("d", &out));
        assert_eq!(fs::read(&out).unwrap(), body());
        assert_eq!(format("d"), "251");
        assert!(!export("d", &out));

        // Al volver a abrir la app sigue guardada.
        while OPEN.lock().unwrap().values().any(|w| w.strong_count() > 0) {}
        OPEN.lock().unwrap().clear();
        assert_eq!(ready("a"), 2);

        LIMIT.store(1 << 20, Ordering::Relaxed);
        trim();
        assert!(ready("a") + ready("b") + ready("c") < 5);
        let _ = fs::remove_dir_all(dir);
    }
}
