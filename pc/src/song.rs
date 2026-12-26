//! La canción que suena: YouTube la entrega en segmentos de ~5 s, que se bajan
//! por detrás y se decodifican según se escuchan. (La dirección directa del
//! archivo solo da el primer mega, ~1 min, y después responde 403.)
//!
//! Si un segmento no llega, hay silencio y el tiempo se detiene; al llegar
//! sigue en el mismo punto. Si la dirección caducó, se pide otra.
use crate::net::{self, Res};
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::{
    io::Read,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};
use symphonia::core::{
    audio::{AudioBufferRef, Channels, Signal},
    codecs::{CODEC_TYPE_AAC, CodecParameters, Decoder, DecoderOptions},
    formats::Packet,
};

const WORKERS: usize = 3;
/// Direcciones nuevas que se piden antes de rendirse (~3 min sin conexión).
const RENEWALS: u32 = 10;
/// Muestras entre dos anotaciones de la posición (~1,5 ms).
const STEP: u32 = 128;
/// Subida suave tras un salto o un hueco: sin chasquidos.
const RAMP: f32 = 1.0 / 1024.0;
const NONE: u64 = u64::MAX;

/// Segmento descargado: dónde está cada trama de AAC.
struct Seg {
    data: Vec<u8>,
    frames: Vec<(usize, usize)>,
    rate: u32,
    channels: u16,
}
#[derive(Default)]
struct State {
    urls: Vec<String>,
    segs: Vec<Option<Arc<Seg>>>,
    taken: Vec<bool>,
    want: usize,
    /// Cuántas veces se cambió de dirección.
    turn: u32,
    renewing: bool,
}
type Renew = Box<dyn Fn() -> Res<String> + Send + Sync>;
pub struct Shared {
    st: Mutex<State>,
    cv: Condvar,
    /// Segundo en que empieza cada segmento; el último valor es el final.
    starts: Vec<f64>,
    stop: AtomicBool,
    going: AtomicBool,
    failed: AtomicBool,
    /// Microsegundos.
    pos: AtomicU64,
    /// Cuándo se leyó `pos` (µs desde el arranque).
    when: AtomicU64,
    jump: AtomicU64,
    renew: Renew,
}
/// Mando de una canción abierta. Al soltar el último se corta la descarga.
#[derive(Clone)]
pub struct Control {
    sh: Arc<Shared>,
    _stop: Arc<StopOnDrop>,
}
struct StopOnDrop(Arc<Shared>);
impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
        self.0.cv.notify_all();
    }
}

/// Segmentos de una lista HLS: dirección y duración.
pub fn parse_list(s: &str) -> Vec<(String, f64)> {
    let mut d = 0.0;
    let mut v = vec![];
    for l in s.lines().map(str::trim) {
        if let Some(x) = l.strip_prefix("#EXTINF:") {
            d = x.split(',').next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        } else if l.starts_with("http") {
            v.push((l.into(), d));
        }
    }
    v
}
fn list(url: &str) -> Res<Vec<(String, f64)>> {
    let b = net::get_bytes(url, 8 << 20)?;
    let v = parse_list(&String::from_utf8_lossy(&b));
    if v.is_empty() { Err("El audio no respondió".into()) } else { Ok(v) }
}

const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
/// Separa las tramas de un segmento (etiqueta ID3 + ADTS).
fn split(data: Vec<u8>) -> Res<Seg> {
    let mut p = 0;
    while data.len() >= p + 10 && &data[p..p + 3] == b"ID3" {
        p += 10 + data[p + 6..p + 10].iter().fold(0, |a, b| a << 7 | (*b & 127) as usize);
    }
    let (mut frames, mut rate, mut channels) = (vec![], 0, 0);
    while p + 7 <= data.len() {
        let h = &data[p..p + 7];
        if h[0] != 0xff || h[1] & 0xf6 != 0xf0 {
            p += 1;
            continue;
        }
        let head = if h[1] & 1 == 1 { 7 } else { 9 };
        let len = (h[3] as usize & 3) << 11 | (h[4] as usize) << 3 | h[5] as usize >> 5;
        if len <= head || p + len > data.len() {
            p += 1;
            continue;
        }
        if frames.is_empty() {
            rate = RATES.get(h[2] as usize >> 2 & 15).copied().unwrap_or(0);
            channels = ((h[2] & 1) << 2 | h[3] >> 6) as u16;
        }
        frames.push((p + head, p + len));
        p += len;
    }
    if frames.is_empty() || rate == 0 || !(1..=2).contains(&channels) {
        return Err("Audio en un formato desconocido".into());
    }
    Ok(Seg { data, frames, rate, channels })
}
fn fetch(url: &str) -> Res<Seg> {
    let mut r = net::road(url).get(url).call().map_err(|e| e.to_string())?;
    let total = r.headers().get("content-length").and_then(|h| h.to_str().ok()?.parse::<usize>().ok());
    let mut v = vec![];
    r.body_mut().as_reader().take(8 << 20).read_to_end(&mut v).map_err(|e| e.to_string())?;
    if total.is_some_and(|n| n != v.len()) {
        return Err("Llegó a medias".into());
    }
    split(v)
}

impl Shared {
    fn nap(&self, ms: u64) {
        let mut left = ms;
        while left > 0 && !self.stop.load(Relaxed) {
            let k = left.min(100);
            std::thread::sleep(Duration::from_millis(k));
            left -= k;
        }
    }
    fn work(&self) {
        while !self.stop.load(Relaxed) {
            // El segmento que hace falta ahora va primero; luego el resto en orden.
            let i = {
                let mut g = self.st.lock().unwrap();
                let (w, n) = (g.want, g.taken.len());
                let Some(i) = (w..n).chain(0..w).find(|i| !g.taken[*i]) else { return };
                g.taken[i] = true;
                i
            };
            if !self.bring(i) {
                return;
            }
        }
    }
    /// Baja un segmento, insistiendo lo que haga falta. `false`: no hay manera.
    fn bring(&self, i: usize) -> bool {
        loop {
            let mut turn = 0;
            for k in 0..3 {
                let url = {
                    let g = self.st.lock().unwrap();
                    turn = g.turn;
                    g.urls[i].clone()
                };
                if self.stop.load(Relaxed) || self.failed.load(Relaxed) {
                    return false;
                }
                match fetch(&url) {
                    Ok(s) => {
                        self.st.lock().unwrap().segs[i] = Some(Arc::new(s));
                        return true;
                    }
                    Err(e) => eprintln!("segmento {i}: {e}"),
                }
                self.nap(300 * (k + 1));
            }
            self.renew(turn);
        }
    }
    /// Pide otra dirección; los demás hilos esperan a que llegue.
    fn renew(&self, seen: u32) {
        let mut g = self.st.lock().unwrap();
        while g.renewing && !self.stop.load(Relaxed) {
            g = self.cv.wait_timeout(g, Duration::from_millis(200)).unwrap().0;
        }
        if g.turn != seen || self.stop.load(Relaxed) {
            return;
        }
        g.renewing = true;
        drop(g);
        self.nap((seen as u64 * 3000).min(25_000));
        let new = if self.stop.load(Relaxed) { Err("detenida".into()) } else { (self.renew)().and_then(|u| list(&u)) };
        let mut g = self.st.lock().unwrap();
        g.turn += 1;
        g.renewing = false;
        match new {
            Ok(v) if v.len() == g.urls.len() => g.urls = v.into_iter().map(|x| x.0).collect(),
            Ok(_) => eprintln!("la dirección nueva es de otra versión"),
            Err(e) => eprintln!("dirección nueva: {e}"),
        }
        if g.turn >= RENEWALS {
            self.failed.store(true, Relaxed);
        }
        self.cv.notify_all();
    }
}

/// Permite oír la canción aparte, sin mantenerla abierta.
#[derive(Clone)]
pub struct Listen(std::sync::Weak<Shared>);
impl Listen {
    /// Espera a que esté bajada entera y la decodifica con calma.
    pub fn hear(&self) -> Option<crate::onset::Ear> {
        let segs = loop {
            {
                let sh = self.0.upgrade()?;
                let g = sh.st.lock().unwrap();
                if sh.stop.load(Relaxed) || sh.failed.load(Relaxed) {
                    return None;
                }
                if let Some(v) = g.segs.iter().cloned().collect::<Option<Vec<_>>>() {
                    break v;
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let n = segs[0].channels as usize;
        let mut dec = decoder(&segs[0]).ok()?;
        let mut ear = crate::onset::Ear::new(segs[0].rate, n);
        for s in &segs {
            if self.0.strong_count() == 0 {
                return None;
            }
            let mut pcm = Vec::with_capacity(s.frames.len() * 1024 * n);
            for &(a, b) in &s.frames {
                match dec.decode(&Packet::new_from_slice(0, 0, 1024, &s.data[a..b])) {
                    Ok(AudioBufferRef::F32(x)) => {
                        let last = x.spec().channels.count() - 1;
                        pcm.extend((0..x.frames()).flat_map(|k| (0..n).map(move |c| (k, c.min(last)))).map(|(k, c)| x.chan(c)[k]));
                    }
                    // Una trama dañada ocupa su sitio en silencio.
                    _ => pcm.resize(pcm.len() + 1024 * n, 0.0),
                }
            }
            ear.push(pcm.into_iter());
        }
        Some(ear)
    }
}

impl Control {
    pub fn listen(&self) -> Listen {
        Listen(Arc::downgrade(&self.sh))
    }
    /// Abre la canción con solo su primer segmento.
    pub fn open(url: &str, renew: impl Fn() -> Res<String> + Send + Sync + 'static) -> Res<(Self, Song)> {
        let l = list(url)?;
        let first = Arc::new(fetch(&l[0].0)?);
        let mut starts = vec![0.0];
        l.iter().for_each(|x| starts.push(starts[starts.len() - 1] + x.1));
        let n = l.len();
        let mut st = State { urls: l.into_iter().map(|x| x.0).collect(), segs: vec![None; n], taken: vec![false; n], ..Default::default() };
        (st.segs[0], st.taken[0]) = (Some(first.clone()), true);
        let sh = Arc::new(Shared {
            st: Mutex::new(st),
            cv: Condvar::new(),
            starts,
            stop: Default::default(),
            going: Default::default(),
            failed: Default::default(),
            pos: Default::default(),
            when: Default::default(),
            jump: AtomicU64::new(NONE),
            renew: Box::new(renew),
        });
        let c = Self { _stop: Arc::new(StopOnDrop(sh.clone())), sh };
        let song = Song {
            rate: SampleRate::new(first.rate).unwrap(),
            channels: ChannelCount::new(first.channels).unwrap(),
            dec: decoder(&first)?,
            ctl: c.clone(),
            seg: 0,
            frame: 0,
            cur: Some(first),
            buf: vec![],
            at: 0,
            base: 0.0,
            count: 0,
            gain: 1.0,
        };
        Ok((c, song))
    }
    /// Va a sonar: se baja el resto.
    pub fn go(&self) {
        if !self.sh.going.swap(true, Relaxed) {
            for _ in 0..WORKERS {
                let sh = self.sh.clone();
                std::thread::spawn(move || sh.work());
            }
        }
    }
    pub fn dur_ms(&self) -> f64 {
        self.sh.starts.last().unwrap() * 1000.0
    }
    pub fn pos_ms(&self) -> f64 {
        let j = self.sh.jump.load(Relaxed);
        (if j == NONE { self.sh.pos.load(Relaxed) } else { j }) as f64 / 1000.0
    }
    /// Milisegundos desde que se leyó la posición (hasta 250: después, no avanza).
    pub fn age_ms(&self) -> f64 {
        let now = crate::START.elapsed().as_micros() as u64;
        (now.saturating_sub(self.sh.when.load(Relaxed)) as f64 / 1000.0).min(250.0)
    }
    pub fn seek(&self, ms: f64) {
        self.sh.jump.store((ms.max(0.0) * 1000.0) as u64, Relaxed);
    }
    /// Se perdió la conexión y no volvió.
    pub fn failed(&self) -> bool {
        self.sh.failed.load(Relaxed)
    }
}

fn decoder(s: &Seg) -> Res<Box<dyn Decoder>> {
    let ch = if s.channels == 1 { Channels::FRONT_LEFT } else { Channels::FRONT_LEFT | Channels::FRONT_RIGHT };
    let mut p = CodecParameters::new();
    p.for_codec(CODEC_TYPE_AAC).with_sample_rate(s.rate).with_channels(ch);
    symphonia::default::get_codecs().make(&p, &DecoderOptions::default()).map_err(|e| e.to_string())
}

/// Lo que lee la salida de audio. Nunca se queda esperando a la red.
pub struct Song {
    ctl: Control,
    dec: Box<dyn Decoder>,
    rate: SampleRate,
    channels: ChannelCount,
    seg: usize,
    frame: usize,
    cur: Option<Arc<Seg>>,
    buf: Vec<f32>,
    at: usize,
    /// Segundo en que empieza `buf`.
    base: f64,
    count: u32,
    gain: f32,
}
enum Step {
    Ready,
    Wait,
    End,
}
impl Song {
    fn jump(&mut self) {
        let sh = &self.ctl.sh;
        let j = sh.jump.load(Relaxed);
        if j == NONE {
            return;
        }
        let s = j as f64 / 1e6;
        let i = sh.starts[1..].iter().position(|e| s < *e).unwrap_or(sh.starts.len() - 2);
        self.seg = i;
        self.frame = ((s - sh.starts[i]) * self.rate.get() as f64 / 1024.0) as usize;
        self.cur = None;
        self.buf.clear();
        (self.at, self.gain) = (0, 0.0);
        self.dec.reset();
        sh.pos.store(j, Relaxed);
        // Si mientras tanto se pidió otro salto, ese queda para la próxima.
        let _ = sh.jump.compare_exchange(j, NONE, Relaxed, Relaxed);
    }
    /// Decodifica la trama siguiente.
    fn fill(&mut self) -> Step {
        let sh = self.ctl.sh.clone();
        loop {
            if self.seg + 1 >= sh.starts.len() {
                return Step::End;
            }
            if self.cur.is_none() {
                // El hilo de audio no espera ni por el candado.
                let Ok(mut g) = sh.st.try_lock() else { return Step::Wait };
                g.want = self.seg;
                self.cur = g.segs[self.seg].clone();
            }
            let Some(c) = &self.cur else {
                return if sh.failed.load(Relaxed) { Step::End } else { Step::Wait };
            };
            let Some(&(a, b)) = c.frames.get(self.frame) else {
                (self.seg, self.frame, self.cur) = (self.seg + 1, 0, None);
                continue;
            };
            self.base = sh.starts[self.seg] + self.frame as f64 * 1024.0 / self.rate.get() as f64;
            self.frame += 1;
            self.buf.clear();
            self.at = 0;
            // Una trama dañada se salta.
            if let Ok(AudioBufferRef::F32(x)) = self.dec.decode(&Packet::new_from_slice(0, 0, 1024, &c.data[a..b])) {
                let n = self.channels.get() as usize;
                for k in 0..x.frames() {
                    for ch in 0..n {
                        self.buf.push(x.chan(ch.min(x.spec().channels.count() - 1))[k]);
                    }
                }
            }
            if !self.buf.is_empty() {
                return Step::Ready;
            }
        }
    }
}
impl Iterator for Song {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        // Solo entre muestras completas: si no, se cruzarían los canales.
        if self.count % STEP == 0 {
            self.jump();
            if self.at < self.buf.len() {
                let t = self.base + (self.at / self.channels.get() as usize) as f64 / self.rate.get() as f64;
                self.ctl.sh.pos.store((t * 1e6) as u64, Relaxed);
                self.ctl.sh.when.store(crate::START.elapsed().as_micros() as u64, Relaxed);
            }
        }
        let odd = self.count % self.channels.get() as u32 != 0;
        if self.at >= self.buf.len() {
            let r = if odd { Step::Wait } else if self.count % STEP == 0 || self.cur.is_some() { self.fill() } else { Step::Wait };
            match r {
                Step::Ready => {}
                Step::End => return None,
                Step::Wait => {
                    self.count = self.count.wrapping_add(1);
                    self.gain = 0.0;
                    return Some(0.0);
                }
            }
        }
        self.count = self.count.wrapping_add(1);
        let v = self.buf[self.at] * self.gain;
        self.at += 1;
        self.gain = (self.gain + RAMP).min(1.0);
        Some(v)
    }
}
impl Source for Song {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(self.ctl.dur_ms() / 1000.0))
    }
    fn try_seek(&mut self, d: Duration) -> Result<(), SeekError> {
        self.ctl.seek(d.as_secs_f64() * 1000.0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener, time::Instant};

    /// Tramas ADTS sin sonido válido: basta para recorrer el archivo.
    fn body() -> Vec<u8> {
        let mut v = b"ID3\x04\0\0\0\0\0\x02xx".to_vec();
        for _ in 0..4 {
            v.extend([0xff, 0xf1, 0x50, 0x80, 0x01, 0x5f, 0xfc, 0, 0, 0]);
        }
        v
    }
    #[test]
    fn separa_tramas() {
        let s = split(body()).unwrap();
        assert_eq!((s.frames.len(), s.rate, s.channels), (4, 44100, 2));
        assert!(split(vec![0; 50]).is_err());
    }
    /// La dirección `/a` deja de servir en el tercer segmento: hay que seguir con `/b`.
    #[test]
    fn sigue_con_otra_direccion() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let host = at.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let host = host.clone();
                std::thread::spawn(move || {
                    let mut b = [0; 2048];
                    let n = c.read(&mut b).unwrap_or(0);
                    let r = String::from_utf8_lossy(&b[..n]).into_owned();
                    let path = r.split(' ').nth(1).unwrap_or("").to_string();
                    let who = &path[1..2];
                    let (code, out) = match path.rsplit('/').next().unwrap() {
                        "lista" => (200, (0..8).map(|i| format!("#EXTINF:0.1,\n{host}/{who}/{i}\n")).collect::<String>().into_bytes()),
                        i if who == "a" && i.parse::<usize>().unwrap() >= 2 => (403, vec![]),
                        _ => (200, body()),
                    };
                    let _ = c.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len()).as_bytes());
                    let _ = c.write_all(&out);
                });
            }
        });
        let (c, mut s) = Control::open(&format!("{at}/a/lista"), move || Ok(format!("{at}/b/lista"))).unwrap();
        c.go();
        let t = Instant::now();
        while s.next().is_some() {
            assert!(t.elapsed().as_secs() < 20, "no siguió");
        }
        let g = c.sh.st.lock().unwrap();
        assert!(!c.failed() && g.turn == 1 && g.segs.iter().all(Option::is_some));
    }
}
