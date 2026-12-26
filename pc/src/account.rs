//! Tu cuenta: entrar con Google (la misma de la app del celular) y llevar la
//! biblioteca de este equipo a la nube y de vuelta. Las reglas de la
//! sincronización están en `cloud.rs`, que comparten las dos apps.
use crate::{
    audio,
    cloud::{self, Item, Outcome, Server, State},
    importer,
    net::{AGENT, Res},
    store,
    text::enc,
    types::*,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

const KEY: &str = match option_env!("POP_SUPABASE_KEY") {
    Some(k) => k,
    None => "",
};
/// Tiene que estar autorizada en Supabase > Authentication > URL Configuration.
const BACK: &str = "http://127.0.0.1:5600/callback";
const KINDS: &[&str] = &[cloud::FAVORITE, cloud::PLAYLIST, cloud::TASTE, "album", "artist"];
/// La sesión ya no vale: hay que volver a entrar.
pub const EXPIRED: &str = "sesion";

fn base() -> String {
    // En las pruebas se usa un servidor de este mismo equipo.
    if cfg!(feature = "prueba")
        && let Ok(u) = std::env::var("POPMUSIC_NUBE")
    {
        return u;
    }
    option_env!("POP_SUPABASE_URL").unwrap_or("").into()
}
pub fn available() -> bool {
    !base().is_empty()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    access: String,
    refresh: String,
    until: f64,
    pub user: String,
    pub email: String,
    pub name: String,
    pub avatar: String,
}
impl Session {
    pub fn load() -> Option<Self> {
        let b = std::fs::read(store::dir().join("cuenta.bin")).ok()?;
        serde_json::from_slice(&crate::win::unprotect(&b)?).ok()
    }
    /// Cifrada con la cuenta de Windows: el archivo no sirve en otro equipo.
    fn save(&self) {
        if let Some(b) = serde_json::to_vec(self).ok().and_then(|b| crate::win::protect(&b)) {
            let _ = std::fs::write(store::dir().join("cuenta.bin"), b);
        }
    }
    pub fn short(&self) -> &str {
        let n = if self.name.is_empty() { self.email.split('@').next().unwrap_or("") } else { &self.name };
        if n.is_empty() { "Tu cuenta" } else { n }
    }
    fn from(v: &Value) -> Option<Self> {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let (u, m) = (&v["user"], &v["user"]["user_metadata"]);
        let first = |k: &[&str]| k.iter().map(|k| s(&m[*k])).find(|x| !x.is_empty()).unwrap_or_default();
        let r = Self {
            access: s(&v["access_token"]),
            refresh: s(&v["refresh_token"]),
            until: audio::now_ms() + v["expires_in"].as_f64().unwrap_or(3600.0) * 1000.0,
            user: s(&u["id"]),
            email: s(&u["email"]),
            name: first(&["full_name", "name"]),
            avatar: first(&["avatar_url", "picture"]),
        };
        (!r.access.is_empty() && !r.user.is_empty()).then_some(r)
    }
    /// Renueva el permiso si está por vencer.
    fn fresh(&mut self) -> Res<()> {
        if self.until > audio::now_ms() + 90_000.0 {
            return Ok(());
        }
        let v = token("refresh_token", json!({ "refresh_token": self.refresh }))?;
        let n = Self::from(&v).ok_or(EXPIRED)?;
        *self = n;
        self.save();
        Ok(())
    }
    /// Cierra la sesión solo en este equipo.
    pub fn leave(self) {
        let _ = std::fs::remove_file(store::dir().join("cuenta.bin"));
        std::thread::spawn(move || {
            let _ = AGENT.post(format!("{}/auth/v1/logout?scope=local", base())).header("apikey", KEY).header("Authorization", format!("Bearer {}", self.access)).send_empty();
        });
    }
}
fn token(grant: &str, body: Value) -> Res<Value> {
    let r = AGENT.post(format!("{}/auth/v1/token?grant_type={grant}", base())).header("apikey", KEY).send_json(body);
    match r {
        Ok(mut r) => r.body_mut().read_json().map_err(|e| e.to_string()),
        Err(ureq::Error::StatusCode(400 | 401 | 403)) => Err(EXPIRED.into()),
        Err(_) => Err("Sin conexión con la nube".into()),
    }
}

fn b64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..=c.len()).for_each(|i| o.push(A[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    o
}
fn unescape(s: &str) -> String {
    let b = s.replace('+', " ").into_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        o.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// Abre Google en el navegador y espera la respuesta. `stop` la cancela.
pub fn sign_in(stop: &AtomicBool) -> Res<Session> {
    let l = TcpListener::bind("127.0.0.1:5600").map_err(|_| "Otro programa está usando el puerto 5600")?;
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    let mut r = [0u8; 32];
    getrandom::fill(&mut r).map_err(|e| e.to_string())?;
    let secret = b64(&r);
    let url = format!(
        "{}/auth/v1/authorize?provider=google&redirect_to={}&code_challenge={}&code_challenge_method=s256&prompt=select_account",
        base(),
        enc(BACK),
        b64(&Sha256::digest(&secret))
    );
    crate::win::open_url(&url);
    let t = Instant::now();
    let code = loop {
        if stop.load(Relaxed) {
            return Err(String::new());
        }
        if t.elapsed() > Duration::from_secs(300) {
            return Err("No llegó la respuesta de Google".into());
        }
        let Ok((mut c, _)) = l.accept() else {
            std::thread::sleep(Duration::from_millis(80));
            continue;
        };
        let _ = c.set_nonblocking(false);
        let _ = c.set_read_timeout(Some(Duration::from_secs(3)));
        let mut b = [0; 8192];
        let n = c.read(&mut b).unwrap_or(0);
        let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").to_string();
        let path = line.split(' ').nth(1).unwrap_or("");
        let arg = |k: &str| path.split(['?', '&']).find_map(|p| p.strip_prefix(k)).map(unescape).filter(|v| !v.is_empty());
        let got = if path.starts_with("/callback") { arg("code=").map(Ok).or_else(|| arg("error_description=").or(arg("error=")).map(Err)) } else { None };
        let (head, text) = match &got {
            Some(Ok(_)) => ("Listo, ya entraste", "Puedes cerrar esta pestaña y volver a PoP Music."),
            Some(Err(_)) => ("No se pudo entrar", "Vuelve a PoP Music e inténtalo otra vez."),
            None => ("PoP Music", ""),
        };
        let page = format!(
            "<!doctype html><meta charset=utf-8><title>PoP Music</title><style>body{{background:#0b0b0d;color:#f4f4f6;font:16px 'Segoe UI',sans-serif;display:grid;place-content:center;height:100vh;margin:0;text-align:center}}h1{{font-size:26px;margin:0 0 8px}}p{{opacity:.65;margin:0}}</style><h1>{head}</h1><p>{text}</p>"
        );
        let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
        match got {
            Some(Ok(c)) => break c,
            Some(Err(e)) if e.contains("denied") => return Err("Cancelaste el inicio de sesión".into()),
            Some(Err(e)) => return Err(e),
            None => {}
        }
    };
    let v = token("pkce", json!({ "auth_code": code, "code_verifier": secret })).map_err(|e| if e == EXPIRED { "Google no confirmó la entrada. Inténtalo otra vez".into() } else { e })?;
    let s = Session::from(&v).ok_or("La nube dio una respuesta inesperada")?;
    s.save();
    Ok(s)
}

// ---------------- biblioteca ----------------

fn put(t: &Track) -> Value {
    let mut m = cloud::song(t.cloud_key.as_deref(), &t.title, &t.artists, t.duration_ms, &t.cover_url);
    m.insert("pc".into(), json!(t.id));
    let v = match t.id.strip_prefix("yt:") {
        Some(x) => x.split(':').next().unwrap_or("").to_string(),
        None => audio::video(t),
    };
    if !v.is_empty() {
        m.insert("yt".into(), json!(v));
    }
    if let Some(a) = &t.artist_id {
        m.insert("artistId".into(), json!(a));
    }
    if let Some(a) = &t.album {
        m.insert("album".into(), json!(a));
    }
    m.into()
}
fn items(l: &Library) -> Vec<Item> {
    let mut v = vec![];
    let mut add = |kind: &str, id: String, data: Value| v.push(Item { kind: kind.into(), id, data });
    for (n, t) in l.favorites.iter().enumerate() {
        let mut d = put(t);
        d["n"] = json!(n);
        add(cloud::FAVORITE, d["key"].as_str().unwrap().into(), d);
    }
    for p in &l.playlists {
        let songs: Vec<Value> = p.tracks.iter().map(put).collect();
        add(cloud::PLAYLIST, p.id.clone(), json!({ "name": p.name, "songs": songs, "at": p.created_at, "source": p.source, "extra": p.extra }));
    }
    if !l.taste.is_null() {
        add(cloud::TASTE, "gustos".into(), l.taste.clone());
    }
    for (n, a) in l.albums.iter().enumerate() {
        let mut d = json!(a);
        d["n"] = json!(n);
        add("album", a.id.clone(), d);
    }
    for (n, a) in l.artists.iter().enumerate() {
        let mut d = json!(a);
        d["n"] = json!(n);
        add("artist", a.id.clone(), d);
    }
    v
}
/// Canción de la nube → canción del catálogo de la PC.
fn track(v: &Value, known: &HashMap<String, Track>) -> Track {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let key = s("key");
    if let Some(t) = known.get(&key) {
        return t.clone();
    }
    let yt = s("yt");
    let mut t = if v["pc"].is_string() {
        Track {
            id: s("pc"),
            title: s("title"),
            artists: s("artist"),
            artist_id: v["artistId"].as_str().map(str::to_string),
            cover_url: s("cover"),
            duration_ms: v["ms"].as_f64().unwrap_or(0.0),
            album: serde_json::from_value(v["album"].clone()).ok(),
            ..Default::default()
        }
    } else {
        // Guardada en el celular: se busca en el catálogo para tener carátula HD.
        let (artist, title) = crate::text::clean_video_title(&s("title"), &s("artist"));
        let it = importer::Item { title, artist, dur: v["ms"].as_f64().unwrap_or(0.0), cover: s("cover") };
        importer::find(&it).unwrap_or_else(|| Track { id: format!("yt:{yt}:{key}"), title: it.title, artists: it.artist, cover_url: it.cover, duration_ms: it.dur, ..Default::default() })
    };
    t.cloud_key = Some(key);
    // El mismo vídeo que suena en el celular.
    if !yt.is_empty() && audio::video(&t).is_empty() {
        audio::remember(&t, &yt);
    }
    t
}

pub enum Edit {
    Fav(String, Option<Track>),
    List(String, Option<Playlist>),
    Album(String, Option<Album>),
    Artist(String, Option<Artist>),
    Taste(Value),
}
pub struct Synced {
    pub session: Session,
    /// La biblioteca de la que se partió: si cambió mientras tanto, no se aplica.
    pub from: Library,
    pub edits: Vec<Edit>,
    pub switched: bool,
    pub first: bool,
    state: State,
}
/// Lo que se sincroniza (el historial es de cada equipo).
pub fn same(a: &Library, b: &Library) -> bool {
    a.favorites == b.favorites && a.playlists == b.playlists && a.taste == b.taste && a.albums == b.albums && a.artists == b.artists
}

/// Una pasada completa. Devuelve lo que hay que cambiar en este equipo.
pub fn sync(mut s: Session, lib: Library, full: bool, cleared: bool) -> Res<Synced> {
    s.fresh()?;
    let old: State = store::load("nube.json").unwrap_or_default();
    let first = old.user != s.user;
    let sv = Server { url: base(), key: KEY.into(), token: s.access.clone(), user: s.user.clone() };
    let Outcome { mut changes, switched, state, .. } = cloud::sync(&sv, "pc", KINDS, &old, items(&lib), full || first, cleared)?;
    if switched {
        // La música de la otra cuenta queda guardada aparte.
        store::save(&format!("biblioteca-{}.json", old.user), &lib);
    }
    // De la más antigua a la más nueva: al ponerlas arriba quedan en orden.
    changes.sort_by_key(|c| std::cmp::Reverse(c.data.as_ref().and_then(|d| d["n"].as_u64()).unwrap_or(0)));
    let mut known: HashMap<String, Track> = HashMap::new();
    if !switched {
        for t in lib.favorites.iter().chain(lib.playlists.iter().flat_map(|p| &p.tracks)) {
            let k = t.cloud_key.clone().unwrap_or_else(|| crate::text::cloud_key(&t.title, &t.artists));
            known.entry(k).or_insert_with(|| t.clone());
        }
    }
    // Buscar en el catálogo va por la red: varias a la vez.
    let mut want: HashMap<String, Value> = HashMap::new();
    for d in changes.iter().filter_map(|c| c.data.as_ref()) {
        for v in d["songs"].as_array().into_iter().flatten().chain(std::iter::once(d)) {
            if let Some(k) = v["key"].as_str().filter(|k| !known.contains_key(*k)) {
                want.entry(k.into()).or_insert_with(|| v.clone());
            }
        }
    }
    let (want, next, got) = (want.into_iter().collect::<Vec<_>>(), AtomicUsize::new(0), Mutex::new(vec![]));
    std::thread::scope(|sc| {
        for _ in 0..want.len().min(6) {
            sc.spawn(|| {
                while let Some((k, v)) = want.get(next.fetch_add(1, Relaxed)) {
                    let t = track(v, &known);
                    got.lock().unwrap().push((k.clone(), t));
                }
            });
        }
    });
    // Dos versiones distintas no pueden quedar como la misma canción: la
    // segunda conserva su propio vídeo.
    let mut used: HashMap<String, String> = known.iter().map(|(k, t)| (t.id.clone(), k.clone())).collect();
    let mut got = got.into_inner().unwrap();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    for (k, mut t) in got {
        let v = want.iter().find(|w| w.0 == k).map(|w| &w.1);
        let yt = v.and_then(|v| v["yt"].as_str()).unwrap_or("");
        if used.contains_key(&t.id) && !yt.is_empty() {
            let v = v.unwrap();
            let (artist, title) = crate::text::clean_video_title(v["title"].as_str().unwrap_or(""), v["artist"].as_str().unwrap_or(""));
            t = Track { id: format!("yt:{yt}:{k}"), title, artists: artist, cover_url: v["cover"].as_str().unwrap_or("").into(), duration_ms: v["ms"].as_f64().unwrap_or(0.0), cloud_key: Some(k.clone()), ..Default::default() };
            audio::remember(&t, yt);
        }
        used.insert(t.id.clone(), k.clone());
        known.insert(k, t);
    }
    let edits = changes
        .into_iter()
        .map(|c| {
            let get = |v: Value| -> Option<Value> { (!v.is_null()).then_some(v) };
            let d = c.data.and_then(get);
            match c.kind.as_str() {
                cloud::FAVORITE => Edit::Fav(c.id, d.map(|d| track(&d, &known))),
                cloud::PLAYLIST => {
                    let id = c.id.clone();
                    let p = d.map(|d| Playlist {
                        id,
                        name: d["name"].as_str().unwrap_or("Lista").into(),
                        tracks: d["songs"].as_array().into_iter().flatten().map(|v| track(v, &known)).collect(),
                        created_at: d["at"].as_f64().unwrap_or_else(audio::now_ms),
                        source: d["source"].as_str().map(str::to_string),
                        extra: get(d["extra"].clone()),
                    });
                    Edit::List(c.id, p)
                }
                cloud::TASTE => Edit::Taste(d.unwrap_or(Value::Null)),
                "album" => Edit::Album(c.id, d.and_then(|d| serde_json::from_value(d).ok())),
                _ => Edit::Artist(c.id, d.and_then(|d| serde_json::from_value(d).ok())),
            }
        })
        .collect();
    Ok(Synced { session: s, from: lib, edits, switched, first, state })
}
impl Synced {
    /// Aplica los cambios y da por buena la sincronización.
    pub fn apply(self, l: &mut Library) {
        if self.switched {
            *l = Library::default();
        }
        fn set<T>(v: &mut Vec<T>, is: impl Fn(&T) -> bool, new: Option<T>, front: bool) {
            let at = v.iter().position(&is);
            match (at, new) {
                (Some(i), Some(n)) => v[i] = n,
                (Some(_), None) => v.retain(|x| !is(x)),
                (None, Some(n)) if front => v.insert(0, n),
                (None, Some(n)) => v.push(n),
                (None, None) => {}
            }
        }
        for e in self.edits {
            match e {
                Edit::Fav(k, t) => set(&mut l.favorites, |x| x.cloud_key.clone().unwrap_or_else(|| crate::text::cloud_key(&x.title, &x.artists)) == k, t, true),
                Edit::List(k, p) => set(&mut l.playlists, |x| x.id == k, p, false),
                Edit::Taste(v) => l.taste = v,
                Edit::Album(k, a) => set(&mut l.albums, |x| x.id == k, a, true),
                Edit::Artist(k, a) => set(&mut l.artists, |x| x.id == k, a, true),
            }
        }
        // Primero la biblioteca: si algo falla, se repite la sincronización.
        store::save("library.json", l);
        store::save("nube.json", &self.state);
    }
}

/// Estado de la cuenta en la app.
#[derive(Default)]
pub struct Account {
    pub session: Option<Session>,
    pub entering: Option<(Arc<AtomicBool>, crate::ui::Job<Res<Session>>)>,
    pub job: Option<crate::ui::Job<Res<Synced>>>,
    pub error: String,
    /// Última sincronización correcta.
    pub done: Option<Instant>,
    /// Última vez que se miró entera (y no solo lo nuevo).
    pub full: Option<Instant>,
    pub tried: Option<Instant>,
    /// Hay cambios de este equipo por subir desde este momento.
    pub dirty: Option<Instant>,
    pub cleared: bool,
}
