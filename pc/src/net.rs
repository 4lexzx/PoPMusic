//! Red: HTTP, catálogo (Deezer) con límite de peticiones, top por país y letras.
use crate::{lyrics::*, text::*, types::*};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

pub type Res<T> = Result<T, String>;
const API: &str = "https://backend-theta-one-73.vercel.app";
pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140 Safari/537.36";
pub const DZ: &str = "dz:";

pub static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(25)))
        .max_idle_connections(24)
        .max_idle_connections_per_host(10)
        .user_agent(UA)
        .build()
        .into()
});

/// YouTube ata cada dirección de audio a la IP que la pidió. En redes con IPv4
/// e IPv6 hay que bajarla por la misma vía: por la otra responde 403 o, si esa
/// vía no funciona, se queda esperando.
pub fn family(url: &str) -> Option<ureq::config::IpFamily> {
    use ureq::config::IpFamily::*;
    let ip = url.split(['?', '&']).find_map(|p| p.strip_prefix("ip=")).or_else(|| url.split("/ip/").nth(1)?.split('/').next())?;
    if ip.contains(':') || ip.contains("%3A") || ip.contains("%3a") {
        Some(Ipv6Only)
    } else {
        ip.contains('.').then_some(Ipv4Only)
    }
}
static ROADS: LazyLock<[ureq::Agent; 2]> = LazyLock::new(|| {
    use ureq::config::IpFamily::*;
    [Ipv4Only, Ipv6Only].map(|f| {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(25)))
            .max_idle_connections(24)
            .max_idle_connections_per_host(10)
            .user_agent(UA)
            .ip_family(f)
            .build()
            .into()
    })
});
/// Por dónde bajar esta dirección.
pub fn road(url: &str) -> &'static ureq::Agent {
    match family(url) {
        Some(ureq::config::IpFamily::Ipv4Only) => &ROADS[0],
        Some(ureq::config::IpFamily::Ipv6Only) => &ROADS[1],
        _ => &AGENT,
    }
}

pub fn get_bytes(url: &str, limit: u64) -> Res<Vec<u8>> {
    let mut r = road(url).get(url).call().map_err(|e| e.to_string())?;
    let mut v = vec![];
    r.body_mut().as_reader().take(limit).read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

pub fn get_json(url: &str, headers: &[(&str, &str)]) -> Res<Value> {
    let mut q = AGENT.get(url);
    for (k, v) in headers {
        q = q.header(*k, *v);
    }
    q.call().map_err(|e| e.to_string())?.body_mut().with_config().limit(40 << 20).read_json().map_err(|e| e.to_string())
}

// ---------------- Deezer ----------------

/// Deezer admite ~50 peticiones cada 5 s. Lo urgente (buscar, abrir un álbum)
/// pasa delante de lo que carga el inicio en segundo plano.
#[derive(Default)]
struct Limiter {
    stamps: VecDeque<Instant>,
    running: usize,
    urgent: usize,
}
static LIM: LazyLock<(Mutex<Limiter>, Condvar)> = LazyLock::new(Default::default);
const WINDOW: Duration = Duration::from_secs(5);
type Memo = Mutex<HashMap<String, (Instant, Value)>>;
static MEMO: LazyLock<Memo> = LazyLock::new(Default::default);

struct Slot;
impl Drop for Slot {
    fn drop(&mut self) {
        LIM.0.lock().unwrap().running -= 1;
        LIM.1.notify_all();
    }
}

fn slot(urgent: bool) -> Slot {
    let (m, cv) = &*LIM;
    let mut l = m.lock().unwrap();
    if urgent {
        l.urgent += 1;
    }
    loop {
        let now = Instant::now();
        while l.stamps.front().is_some_and(|t| now - *t > WINDOW) {
            l.stamps.pop_front();
        }
        if l.running < 10 && l.stamps.len() < 45 && (urgent || l.urgent == 0) {
            if urgent {
                l.urgent -= 1;
            }
            l.stamps.push_back(now);
            l.running += 1;
            cv.notify_all();
            return Slot;
        }
        l = cv.wait_timeout(l, Duration::from_millis(60)).unwrap().0;
    }
}

pub fn dz(path: &str, urgent: bool) -> Res<Value> {
    if let Some((at, v)) = MEMO.lock().unwrap().get(path)
        && at.elapsed() < Duration::from_secs(600)
    {
        return Ok(v.clone());
    }
    for attempt in 0..4 {
        let v = {
            let _s = slot(urgent);
            get_json(&format!("https://api.deezer.com/{path}"), &[("Accept-Language", "es")])
        }?;
        // code 4 = cuota superada: se espera y se reintenta.
        if v["error"]["code"].as_i64() == Some(4) && attempt < 3 {
            std::thread::sleep(Duration::from_millis(1200 * (attempt + 1)));
            continue;
        }
        if v["error"].is_object() {
            return Err(v["error"]["message"].as_str().unwrap_or("Catálogo no disponible").into());
        }
        let mut m = MEMO.lock().unwrap();
        if m.len() > 250 {
            m.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(120));
        }
        m.insert(path.into(), (Instant::now(), v.clone()));
        return Ok(v);
    }
    Err("Catálogo no disponible".into())
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn first(a: &Value, b: &Value) -> String {
    let x = s(a);
    if x.is_empty() { s(b) } else { x }
}
fn dz_id(v: &Value) -> Option<String> {
    v.as_u64().filter(|n| *n > 0).map(|n| format!("{DZ}{n}"))
}
fn raw(id: &str) -> &str {
    id.strip_prefix(DZ).unwrap_or(id)
}
pub fn is_dz(id: Option<&str>) -> bool {
    id.is_some_and(|i| i.starts_with(DZ))
}

pub fn map_track(t: &Value, album: Option<&Value>) -> Track {
    let null = Value::Null;
    let al = if t["album"].is_object() { &t["album"] } else { album.unwrap_or(&null) };
    let contrib: Vec<&str> = t["contributors"].as_array().map(|a| a.iter().filter_map(|c| c["name"].as_str()).collect()).unwrap_or_default();
    let (short, ver) = (s(&t["title_short"]), s(&t["title_version"]));
    Track {
        id: format!("{DZ}{}", t["id"].as_u64().unwrap_or(0)),
        title: if !short.is_empty() && !ver.is_empty() { format!("{short} {ver}").trim().to_string() } else { s(&t["title"]) },
        artists: if contrib.len() > 1 { contrib.join(", ") } else { s(&t["artist"]["name"]) },
        artist_id: dz_id(&t["artist"]["id"]),
        cover_url: first(&al["cover_xl"], &al["cover_big"]),
        duration_ms: t["duration"].as_f64().unwrap_or(0.0) * 1000.0,
        explicit: t["explicit_lyrics"].as_bool().unwrap_or(false),
        album: dz_id(&al["id"]).map(|id| AlbumRef { id, title: s(&al["title"]) }),
        cloud_key: None,
    }
}

fn map_album(a: &Value) -> Album {
    Album {
        id: format!("{DZ}{}", a["id"].as_u64().unwrap_or(0)),
        title: s(&a["title"]),
        artist: s(&a["artist"]["name"]),
        artist_id: dz_id(&a["artist"]["id"]),
        year: a["release_date"].as_str().and_then(|d| d.get(..4)?.parse().ok()),
        cover_url: first(&a["cover_xl"], &a["cover_big"]),
        kind: a["record_type"].as_str().map(Into::into),
        ..Default::default()
    }
}

pub fn map_artist(a: &Value) -> Artist {
    let p = first(&a["picture_xl"], &a["picture_big"]);
    Artist {
        id: format!("{DZ}{}", a["id"].as_u64().unwrap_or(0)),
        name: s(&a["name"]),
        picture: (!p.is_empty()).then_some(p),
        fans: a["nb_fan"].as_u64(),
        ..Default::default()
    }
}

fn map_playlist(p: &Value) -> RemotePlaylist {
    let au = first(&p["user"]["name"], &p["creator"]["name"]);
    RemotePlaylist {
        id: format!("{DZ}{}", p["id"].as_u64().unwrap_or(0)),
        title: s(&p["title"]),
        description: s(&p["description"]),
        cover_url: first(&p["picture_xl"], &p["picture_big"]),
        count: p["nb_tracks"].as_u64().unwrap_or(0),
        author: (!au.is_empty()).then_some(au),
        tracks: vec![],
    }
}

fn arr<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v["data"].as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}
fn tracks_of(v: &Value) -> Vec<Track> {
    v["data"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|t| t["readable"].as_bool() != Some(false) && !matches!(t["type"].as_str(), Some("podcast" | "episode")))
                .map(|t| map_track(t, None))
                .collect()
        })
        .unwrap_or_default()
}

/// Ejecuta varias peticiones a la vez y devuelve los resultados en orden.
pub fn par<T: Send, I: Sync, F: Fn(&I) -> T + Sync>(items: &[I], f: F) -> Vec<T> {
    let f = &f;
    std::thread::scope(|sc| {
        let hs: Vec<_> = items.iter().map(|i| sc.spawn(move || f(i))).collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

pub fn search_all(q: &str) -> Res<SearchAll> {
    let e = enc(q);
    let r = par(&[format!("search?q={e}&limit=40"), format!("search/album?q={e}&limit=24"), format!("search/artist?q={e}&limit=12")], |p| dz(p, true));
    let [t, al, ar]: [Res<Value>; 3] = r.try_into().unwrap();
    let tracks = tracks_of(&t?);
    let term = q.to_lowercase();
    let mut artists = ar.map(|v| arr(&v, map_artist)).unwrap_or_default();
    // Solo los artistas que de verdad coinciden con lo buscado.
    artists.retain(|a| {
        let n = a.name.to_lowercase();
        n.contains(&term) || term.contains(&n) || tracks.iter().any(|x| x.artists.to_lowercase() == n)
    });
    Ok(SearchAll { tracks, albums: al.map(|v| arr(&v, map_album)).unwrap_or_default(), artists })
}
pub fn search_tracks_raw(q: &str, limit: usize) -> Res<Vec<Track>> {
    Ok(arr(&dz(&format!("search?q={}&limit={limit}", enc(q)), false)?, |t| map_track(t, None)))
}
pub fn track(id: &str) -> Res<Track> {
    Ok(map_track(&dz(&format!("track/{}", raw(id)), true)?, None))
}

pub fn album(id: &str) -> Res<Album> {
    if !is_dz(Some(id)) {
        return backend_album(id);
    }
    let a = dz(&format!("album/{}", raw(id)), true)?;
    let mut al = map_album(&a);
    al.tracks = arr(&a["tracks"], |t| map_track(t, Some(&a)));
    al.genre = a["genres"]["data"][0]["name"].as_str().map(Into::into);
    Ok(al)
}

pub fn artist(id: &str, name: &str) -> Res<Artist> {
    let id = if is_dz(Some(id)) { id.to_string() } else { artist_id_by_name(name).ok_or("No se encontró el artista")? };
    let r = raw(&id);
    let v = par(
        &[format!("artist/{r}"), format!("artist/{r}/top?limit=25"), format!("artist/{r}/albums?limit=60"), format!("artist/{r}/related?limit=16")],
        |p| dz(p, true),
    );
    let [a, top, albums, rel]: [Res<Value>; 4] = v.try_into().unwrap();
    let mut out = map_artist(&a?);
    out.top = top.map(|v| tracks_of(&v)).unwrap_or_default();
    let mut seen = HashSet::new();
    out.albums = albums
        .map(|v| arr(&v, map_album))
        .unwrap_or_default()
        .into_iter()
        .filter(|a| seen.insert(album_key(&a.title)))
        .map(|a| Album { artist: out.name.clone(), artist_id: Some(out.id.clone()), ..a })
        .collect();
    out.albums.sort_by_key(|a| -a.year.unwrap_or(0));
    out.related = rel.map(|v| arr(&v, map_artist)).unwrap_or_default();
    Ok(out)
}
pub fn related(id: &str, limit: usize) -> Res<Vec<Artist>> {
    Ok(arr(&dz(&format!("artist/{}/related?limit={limit}", raw(id)), false)?, map_artist))
}
pub fn top(id: &str, limit: usize, index: usize) -> Res<Vec<Track>> {
    let ix = if index > 0 { format!("&index={index}") } else { String::new() };
    Ok(tracks_of(&dz(&format!("artist/{}/top?limit={limit}{ix}", raw(id)), false)?))
}
pub fn radio(id: &str, limit: usize) -> Res<Vec<Track>> {
    Ok(tracks_of(&dz(&format!("artist/{}/radio?limit={limit}", raw(id)), false)?))
}
pub fn artist_info(id: &str) -> Res<Artist> {
    Ok(map_artist(&dz(&format!("artist/{}", raw(id)), false)?))
}

#[derive(Default)]
pub struct Chart {
    pub tracks: Vec<Track>,
    pub artists: Vec<Artist>,
    pub playlists: Vec<RemotePlaylist>,
}
pub fn chart(genre: u32) -> Res<Chart> {
    let c = dz(&format!("chart/{genre}?limit=50"), false)?;
    Ok(Chart { tracks: tracks_of(&c["tracks"]), artists: arr(&c["artists"], map_artist), playlists: arr(&c["playlists"], map_playlist) })
}
pub fn playlist(id: &str) -> Res<RemotePlaylist> {
    let p = dz(&format!("playlist/{}", raw(id)), true)?;
    let mut pl = map_playlist(&p);
    pl.tracks = tracks_of(&p["tracks"]);
    Ok(pl)
}

static ARTIST_IDS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
pub fn artist_id_by_name(name: &str) -> Option<String> {
    let key = name.to_lowercase().trim().to_string();
    if key.is_empty() {
        return None;
    }
    if let Some(id) = ARTIST_IDS.lock().unwrap().get(&key) {
        return Some(id.clone());
    }
    let v = dz(&format!("search/artist?q={}&limit=1", enc(name)), false).ok()?;
    let id = dz_id(&v["data"][0]["id"])?;
    ARTIST_IDS.lock().unwrap().insert(key, id.clone());
    Some(id)
}
pub fn artist_id_for(t: &Track) -> Option<String> {
    if is_dz(t.artist_id.as_deref()) {
        return t.artist_id.clone();
    }
    artist_id_by_name(&main_artist(&t.artists))
}

// ---------------- backend propio (iTunes) ----------------

fn it_track(r: &Value) -> Track {
    Track {
        id: match &r["id"] {
            Value::String(x) => x.clone(),
            v => v.to_string(),
        },
        title: s(&r["title"]),
        artists: s(&r["artists"]),
        artist_id: r["artistId"].as_str().filter(|x| !x.is_empty()).map(Into::into),
        cover_url: first(&r["coverUrl"], &r["cover"]["url"]),
        duration_ms: r["durationMs"].as_f64().unwrap_or(0.0),
        explicit: r["explicit"].as_bool().unwrap_or(false),
        album: serde_json::from_value(r["album"].clone()).ok(),
        cloud_key: None,
    }
}
pub fn country_top(country: &str) -> Res<Vec<Track>> {
    let v = get_json(&format!("{API}/v1/explore/popular?country={}", enc(country)), &[])?;
    Ok(v["items"].as_array().map(|a| a.iter().map(it_track).collect()).unwrap_or_default())
}
fn backend_album(id: &str) -> Res<Album> {
    let v = get_json(&format!("{API}/v1/catalog/albums/{}", enc(id)), &[])?;
    Ok(Album {
        id: id.into(),
        title: s(&v["title"]),
        artist: s(&v["artists"][0]["name"]),
        year: v["year"].as_i64().map(|y| y as i32),
        cover_url: s(&v["cover"]["url"]),
        tracks: v["tracks"].as_array().map(|a| a.iter().map(it_track).collect()).unwrap_or_default(),
        ..Default::default()
    })
}

// ---------------- letras ----------------

fn netease_words(name: &str, artist: &str, dur: f64) -> Option<Vec<LyricLine>> {
    let h = [("Referer", "https://music.163.com/")];
    let q = enc(&format!("{name} {artist}"));
    let v = get_json(&format!("https://music.163.com/api/search/get?s={q}&type=1&limit=8"), &h).ok()?;
    let a = norm_tight(artist);
    let n: String = norm_tight(name).chars().take(12).collect();
    let pick = v["result"]["songs"].as_array()?.iter().find(|x| {
        x["artists"].as_array().is_some_and(|l| {
            l.iter().any(|y| {
                let z = norm_tight(y["name"].as_str().unwrap_or(""));
                z.contains(&a) || a.contains(&z)
            })
        }) && norm_tight(x["name"].as_str().unwrap_or("")).starts_with(&n)
            && (dur == 0.0 || (x["duration"].as_f64().unwrap_or(0.0) - dur).abs() < 4000.0)
    })?;
    let url = format!("https://music.163.com/api/song/lyric/v1?id={}&cp=false&tv=0&lv=0&rv=0&kv=0&yv=0&ytv=0&yrv=0", pick["id"]);
    let l = get_json(&url, &h).ok()?;
    let lines = parse_yrc(l["yrc"]["lyric"].as_str()?);
    (lines.len() > 3).then_some(lines)
}

fn first_sung(l: &[LyricLine]) -> Option<f64> {
    l.iter().find(|x| x.time >= 0.0 && !x.text.is_empty()).map(|x| x.time)
}
/// Entre varias letras de la misma grabación, la que empieza cuando dice la
/// mayoría: descarta las que alguien subió mal medidas.
pub fn agreed(all: Vec<Vec<LyricLine>>) -> Option<Vec<LyricLine>> {
    let all: Vec<_> = all.into_iter().filter(|l| l.len() > 3 && first_sung(l).is_some()).collect();
    let mut t: Vec<f64> = all.iter().filter_map(|l| first_sung(l)).collect();
    t.sort_by(f64::total_cmp);
    let mid = *t.get(t.len().checked_sub(1)? / 2)?;
    // La primera es la de duración más cercana: gana si coincide con las demás.
    let ok = |l: &Vec<LyricLine>| first_sung(l).is_some_and(|x| (x - mid).abs() < 700.0);
    let i = all.iter().position(ok)?;
    all.into_iter().nth(i)
}
/// Corre los tiempos por palabra hasta que sus frases empiecen como en `base`.
pub fn retime(mut l: Vec<LyricLine>, base: &[LyricLine]) -> Vec<LyricLine> {
    let mut d: Vec<f64> = vec![];
    let mut from = 0;
    for x in l.iter().filter(|x| x.time >= 0.0 && x.text.len() > 3) {
        let k = norm_tight(&x.text);
        if let Some(j) = base.iter().enumerate().skip(from).take(8).find(|(_, b)| b.time >= 0.0 && norm_tight(&b.text) == k).map(|x| x.0) {
            d.push(base[j].time - x.time);
            from = j + 1;
        }
    }
    if d.len() < 4 {
        return l;
    }
    d.sort_by(f64::total_cmp);
    let by = d[d.len() / 2];
    if by.abs() < 250.0 {
        return l;
    }
    for x in l.iter_mut().filter(|x| x.time >= 0.0) {
        x.time = (x.time + by).max(0.0);
        x.end = x.end.map(|e| e + by);
        for w in x.words.iter_mut().flatten() {
            w.t = (w.t + by).max(0.0);
        }
    }
    l
}

/// Letra de YouTube Music: sus frases van medidas sobre ese mismo vídeo.
pub fn timed(video: &str) -> Option<Vec<LyricLine>> {
    fn find<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
        match v {
            Value::Object(m) => m.get(k).or_else(|| m.values().find_map(|x| find(x, k))),
            Value::Array(a) => a.iter().find_map(|x| find(x, k)),
            _ => None,
        }
    }
    let ask = |what: &str, client: Value, key: &str, val: &str| -> Option<Value> {
        let body = serde_json::json!({ "context": { "client": client }, key: val });
        AGENT
            .post(format!("https://music.youtube.com/youtubei/v1/{what}?prettyPrint=false"))
            .header("Origin", "https://music.youtube.com")
            .send_json(body)
            .ok()?
            .body_mut()
            .read_json()
            .ok()
    };
    let web = serde_json::json!({ "clientName": "WEB_REMIX", "clientVersion": "1.20250310.01.00", "hl": "en", "gl": "US" });
    let app = serde_json::json!({ "clientName": "ANDROID_MUSIC", "clientVersion": "7.21.50", "hl": "en", "gl": "US" });
    let next = ask("next", web, "videoId", video)?;
    let id = find(&next, "tabs")?.as_array()?.iter().find_map(|t| {
        t["tabRenderer"]["endpoint"]["browseEndpoint"]["browseId"].as_str().filter(|b| b.starts_with("MPLY"))
    })?;
    let page = ask("browse", app, "browseId", id)?;
    let ms = |v: &Value| v.as_str().and_then(|x| x.parse().ok()).or_else(|| v.as_f64());
    let mut out: Vec<LyricLine> = vec![];
    for x in find(&page, "timedLyricsData")?.as_array()? {
        let cue = &x["cueRange"];
        let (Some(time), end) = (ms(&cue["startTimeMilliseconds"]), ms(&cue["endTimeMilliseconds"])) else { continue };
        // Sus frases se encienden un poco antes de que empiece la voz.
        let time = if time > 0.0 { time + 120.0 } else { time };
        let text = x["lyricLine"].as_str().unwrap_or("").trim().trim_matches('♪').trim().to_string();
        out.push(LyricLine { time, end, text, ..Default::default() });
    }
    (out.iter().filter(|l| !l.text.is_empty()).count() > 3).then_some(out)
}

/// Las dos frases son la misma aunque cambie alguna palabra.
fn alike(a: &str, b: &str) -> bool {
    let set = |s: &str| s.split_whitespace().map(norm_tight).filter(|w| !w.is_empty()).collect::<std::collections::HashSet<_>>();
    let (a, b) = (set(a), set(b));
    let same = a.intersection(&b).count();
    same * 10 >= a.len().max(b.len()) * 7 && same > 0
}

/// Compara `l` con `base`, medida sobre el audio que suena, y corrige los
/// tramos que van claramente a destiempo: letra de otra versión, o un vídeo
/// con intro o pausa que la canción no tiene. Lo que ya encaja no se toca.
pub fn fit(mut l: Vec<LyricLine>, base: &[LyricLine]) -> Vec<LyricLine> {
    let mut by: Vec<(usize, f64)> = vec![];
    let mut from = 0;
    for (i, x) in l.iter().enumerate().filter(|(_, x)| x.time >= 0.0 && x.text.len() > 3) {
        if let Some(j) = (from..base.len().min(from + 6)).find(|&j| alike(&base[j].text, &x.text)) {
            by.push((i, base[j].time - x.time));
            from = j + 1;
        }
    }
    if by.len() < 4 {
        return l;
    }
    // La mediana de las frases vecinas: un emparejado falso suelto no cuenta.
    let shift = |i: usize| {
        let at = by.partition_point(|x| x.0 < i);
        let lo = at.saturating_sub(3).min(by.len().saturating_sub(5));
        let mut d: Vec<f64> = by[lo..by.len().min(lo + 5)].iter().map(|x| x.1).collect();
        d.sort_by(f64::total_cmp);
        d[d.len() / 2]
    };
    let moves: Vec<f64> = (0..l.len()).map(shift).collect();
    for (x, d) in l.iter_mut().zip(moves).filter(|(x, d)| x.time >= 0.0 && d.abs() > 700.0) {
        x.time = (x.time + d).max(0.0);
        x.end = x.end.map(|e| e + d);
        for w in x.words.iter_mut().flatten() {
            w.t = (w.t + d).max(0.0);
        }
    }
    l.sort_by(|a, b| a.time.total_cmp(&b.time));
    l
}

/// Letra para el vídeo que suena. YouTube Music hace de árbitro: corrige las
/// que son de otra versión y da los tiempos cuando no hay otra. Con `dur` 0
/// (remixes, directos) solo vale la suya.
pub fn lyrics_for(title: &str, artists: &str, dur: f64, video: &str) -> Vec<LyricLine> {
    let (base, other) = std::thread::scope(|s| {
        let base = s.spawn(|| (!video.is_empty()).then(|| timed(video)).flatten());
        let other = if dur > 0.0 { lyrics(title, artists, dur) } else { vec![] };
        (base.join().ok().flatten(), other)
    });
    let Some(base) = base else { return repair(other) };
    if other.iter().any(|l| l.time >= 0.0 && l.words.is_some()) {
        return repair(fit(other, &base));
    }
    estimate_words(base)
}

/// Letra con los mejores tiempos disponibles (por palabra si existen).
pub fn lyrics(title: &str, artists: &str, dur: f64) -> Vec<LyricLine> {
    let (name, artist) = (clean_title(title), main_artist_lyrics(artists));
    let near = |r: &Value| if dur > 0.0 { (r["duration"].as_f64().unwrap_or(0.0) * 1000.0 - dur).abs() } else { 0.0 };
    let has = |r: &Value, k: &str| r[k].as_str().is_some_and(|x| !x.is_empty());
    let url = format!("https://lrclib.net/api/search?track_name={}&artist_name={}", enc(&name), enc(&artist));
    let rows = get_json(&url, &[]).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    let sorted = |f: &dyn Fn(&Value) -> bool| {
        let mut v: Vec<&Value> = rows.iter().filter(|r| f(r)).collect();
        v.sort_by(|a, b| near(a).total_cmp(&near(b)));
        v
    };
    let words = sorted(&|r| r["hasWordSync"].as_bool() == Some(true) && has(r, "syncedLyrics"));
    if let Some(w) = words.into_iter().find(|r| near(r) < 3000.0)
        && let Ok(full) = get_json(&format!("https://lrclib.net/api/get/{}", w["id"]), &[])
        && let Some(y) = full["lyricsfile"].as_str()
    {
        let l = parse_lyricsfile(y);
        if l.len() > 3 {
            return l;
        }
    }
    let synced: Vec<Vec<LyricLine>> = sorted(&|r| has(r, "syncedLyrics"))
        .into_iter()
        .filter(|r| near(r) < 3000.0)
        .take(9)
        .map(|r| parse_lyrics(r["syncedLyrics"].as_str()))
        .collect();
    let base = agreed(synced);
    if let Some(l) = netease_words(&name, &artist, dur) {
        return match &base {
            Some(b) => retime(l, b),
            None => l,
        };
    }
    if let Some(b) = base {
        return estimate_words(b);
    }
    // Solo hay letras de otra versión: sus tiempos no valen para este audio
    // salvo que dure casi lo mismo; mejor sin sincronizar que adelantada.
    let far = sorted(&|r| has(r, "syncedLyrics"));
    if let Some(b) = far.first() {
        let l = parse_lyrics(b["syncedLyrics"].as_str());
        return if near(b) < 8000.0 { estimate_words(l) } else { l.into_iter().map(|x| LyricLine { time: -1.0, words: None, end: None, ..x }).collect() };
    }
    let plain = sorted(&|r| has(r, "plainLyrics"));
    plain.first().map(|b| parse_lyrics(b["plainLyrics"].as_str())).unwrap_or_default()
}
