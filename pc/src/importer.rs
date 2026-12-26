//! Importar listas desde un enlace: Spotify, YouTube, YouTube Music,
//! SoundCloud, Apple Music y Deezer.
use crate::{
    audio,
    net::{self, Res},
    text::*,
    types::Track,
};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

pub const SOURCES: &str = "Spotify, YouTube, YouTube Music, SoundCloud, Apple Music o Deezer";

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub title: String,
    pub artist: String,
    pub dur: f64,
    pub cover: String,
}
pub struct Imported {
    pub name: String,
    pub tracks: Vec<Track>,
    pub missing: usize,
}

macro_rules! re {
    ($n:ident, $p:expr) => {
        static $n: LazyLock<Regex> = LazyLock::new(|| Regex::new($p).unwrap());
    };
}
re!(SP, r"/(playlist|album|track)/([A-Za-z0-9]+)");
re!(DZR, r"/(playlist|album|track)/(\d+)");
re!(NEXT, r#"(?s)<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#);
re!(APPLE, r#"(?s)id="serialized-server-data">(.*?)</script>"#);
re!(OG, r#"<meta property="og:title" content="([^"]+)""#);

fn host(link: &str) -> Option<String> {
    let h = link.trim().split_once("://")?.1.split(['/', '?', '#']).next()?.to_lowercase();
    Some(h.strip_prefix("www.").unwrap_or(&h).to_string())
}

/// Qué plataforma es (y si se admite).
pub fn detect(link: &str) -> Option<&'static str> {
    let h = host(link)?;
    let is = |d: &str| h == d || h.ends_with(&format!(".{d}"));
    if is("youtube.com") || h == "youtu.be" {
        Some("youtube")
    } else if is("soundcloud.com") {
        Some("soundcloud")
    } else if is("spotify.com") || h == "spotify.link" {
        Some("spotify")
    } else if is("deezer.com") || h == "deezer.page.link" {
        Some("deezer")
    } else if is("music.apple.com") {
        Some("apple")
    } else {
        None
    }
}

fn html(url: &str) -> Res<(String, String)> {
    use ureq::ResponseExt;
    let mut r = net::AGENT.get(url).header("Accept-Language", "es,en;q=0.8").call().map_err(|e| e.to_string())?;
    let end = r.get_uri().to_string();
    Ok((r.body_mut().read_to_string().map_err(|e| e.to_string())?, end))
}

pub fn import(link: &str, progress: impl Fn(usize, usize) + Sync) -> Res<Imported> {
    let link = link.trim();
    let kind = detect(link).ok_or_else(|| format!("Pega un enlace de {SOURCES}"))?;
    if kind == "deezer" {
        return deezer(link);
    }
    let (name, items) = match kind {
        "spotify" => spotify(link)?,
        "apple" => apple(link)?,
        k => with_ytdlp(link, k)?,
    };
    if items.is_empty() {
        return Err("La lista está vacía o es privada".into());
    }
    let total = items.len();
    progress(0, total);
    let (next, done, missing) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let out: Mutex<Vec<Option<Track>>> = Mutex::new(vec![None; total]);
    std::thread::scope(|sc| {
        for _ in 0..total.min(6) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(it) = items.get(i) else { break };
                    let t = find(it).unwrap_or_else(|| {
                        missing.fetch_add(1, Ordering::Relaxed);
                        Track {
                            id: format!("imp:{}:{}:{i}", norm_words(&it.artist), norm_words(&it.title)),
                            title: it.title.clone(),
                            artists: it.artist.clone(),
                            cover_url: it.cover.clone(),
                            duration_ms: it.dur,
                            ..Default::default()
                        }
                    });
                    out.lock().unwrap()[i] = Some(t);
                    progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                }
            });
        }
    });
    let mut seen = HashSet::new();
    let tracks = out.into_inner().unwrap().into_iter().flatten().filter(|t| seen.insert(t.id.clone())).collect();
    Ok(Imported { name: if name.is_empty() { "Lista importada".into() } else { name }, tracks, missing: missing.into_inner() })
}

fn deezer(link: &str) -> Res<Imported> {
    let full = if DZR.is_match(link) { link.to_string() } else { html(link)?.1 };
    let c = DZR.captures(&full).ok_or("Enlace de Deezer no reconocido")?;
    let id = format!("dz:{}", &c[2]);
    let (name, tracks) = match &c[1] {
        "album" => {
            let a = net::album(&id)?;
            (a.title, a.tracks)
        }
        "track" => {
            let t = net::track(&id)?;
            (t.title.clone(), vec![t])
        }
        _ => {
            let p = net::playlist(&id)?;
            (p.title, p.tracks)
        }
    };
    Ok(Imported { name, tracks, missing: 0 })
}

/// Parecido entre una canción del catálogo y la importada (0-1).
pub fn score(t: &Track, it: &Item) -> f64 {
    let title = similar(&t.title, &it.title);
    let both = similar(&format!("{} {}", t.title, t.artists), &format!("{} {}", it.artist, it.title));
    let artist = similar(&t.artists, &it.artist).max(both);
    let dur = if it.dur > 0.0 && t.duration_ms > 0.0 { (1.0 - (t.duration_ms - it.dur).abs() / 15000.0).max(0.0) } else { 0.5 };
    title * 0.55 + artist * 0.3 + dur * 0.15
}

pub fn find(it: &Item) -> Option<Track> {
    lookup(it).ok().flatten()
}
/// Como `find`, pero distingue "no está" de "no se pudo preguntar".
pub fn lookup(it: &Item) -> Res<Option<Track>> {
    let mut failed = None;
    for q in [format!("artist:\"{}\" track:\"{}\"", it.artist, it.title), format!("{} {}", it.artist, it.title)] {
        let v = match net::search_tracks_raw(&q, 6) {
            Ok(v) => v,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        let mut best: Option<(f64, Track)> = None;
        for t in v {
            let s = score(&t, it);
            if best.as_ref().is_none_or(|b| s > b.0) {
                best = Some((s, t));
            }
        }
        if let Some((s, t)) = best
            && s >= 0.55
        {
            return Ok(Some(t));
        }
    }
    failed.map_or(Ok(None), Err)
}

fn st(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn spotify(link: &str) -> Res<(String, Vec<Item>)> {
    let full = if host(link).as_deref() == Some("spotify.link") { html(link)?.1 } else { link.into() };
    let c = SP.captures(&full).ok_or("Enlace de Spotify no reconocido")?;
    let (h, _) = html(&format!("https://open.spotify.com/embed/{}/{}", &c[1], &c[2]))?;
    let fail = "Spotify no devolvió la lista (¿es pública?)";
    let j: Value = NEXT.captures(&h).and_then(|m| serde_json::from_str(&m[1]).ok()).ok_or(fail)?;
    let e = &j["props"]["pageProps"]["state"]["data"]["entity"];
    if !e.is_object() {
        return Err(fail.into());
    }
    let name = if e["name"].is_string() { st(&e["name"]) } else { st(&e["title"]) };
    let mut items: Vec<Item> = vec![];
    for t in e["trackList"].as_array().into_iter().flatten() {
        let artist = st(&t["subtitle"]).replace('\u{a0}', " ");
        items.push(Item {
            title: st(&t["title"]),
            artist: artist.split(',').next().unwrap_or("").trim().into(),
            dur: t["duration"].as_f64().unwrap_or(0.0),
            cover: String::new(),
        });
    }
    if items.is_empty() {
        items.push(Item { title: name.clone(), artist: st(&e["artists"][0]["name"]), dur: e["duration"].as_f64().unwrap_or(0.0), cover: String::new() });
    }
    Ok((name, items))
}

fn walk_apple(v: &Value, items: &mut Vec<Item>, seen: &mut HashSet<String>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| walk_apple(x, items, seen)),
        Value::Object(o) => {
            if let (Some(t), Some(a), Some(d)) = (v["title"].as_str(), v["artistName"].as_str(), v["duration"].as_f64())
                && seen.insert(format!("{t}|{a}"))
            {
                let art = v["artwork"]["dictionary"]["url"].as_str().or(v["artwork"]["url"].as_str()).unwrap_or("");
                let cover = art.replace("{w}", "600").replace("{h}", "600").replace("{f}", "jpg");
                items.push(Item { title: t.into(), artist: a.into(), dur: d, cover });
            }
            o.values().for_each(|x| walk_apple(x, items, seen));
        }
        _ => {}
    }
}
fn apple(link: &str) -> Res<(String, Vec<Item>)> {
    let (h, _) = html(link)?;
    let j: Value = APPLE.captures(&h).and_then(|m| serde_json::from_str(&m[1]).ok()).ok_or("Apple Music no devolvió la lista")?;
    let mut items = vec![];
    walk_apple(&j, &mut items, &mut HashSet::new());
    let t = OG.captures(&h).map(|c| c[1].to_string()).unwrap_or("Lista de Apple Music".into());
    Ok((t.replace(" on Apple Music", "").replace(" en Apple Music", ""), items))
}

fn with_ytdlp(link: &str, kind: &str) -> Res<(String, Vec<Item>)> {
    let out = audio::ytdlp(&["--flat-playlist", "-J", "--no-warnings", link]).map_err(|_| "No se pudo leer la lista (¿es pública?)")?;
    let d: Value = serde_json::from_str(&out).map_err(|_| "Respuesta no válida")?;
    let one = [d.clone()];
    let entries: &[Value] = d["entries"].as_array().map(|a| a.as_slice()).unwrap_or(&one);
    let mut items = vec![];
    for e in entries.iter().filter(|e| e.is_object()) {
        let channel = if e["channel"].is_string() { st(&e["channel"]) } else { st(&e["uploader"]) };
        let (artist, title) = if kind == "soundcloud" { (st(&e["uploader"]), st(&e["title"])) } else { clean_video_title(&st(&e["title"]), &channel) };
        if title.is_empty() {
            continue;
        }
        let cover = e["thumbnails"].as_array().and_then(|a| a.last()).map(|t| st(&t["url"])).unwrap_or_default();
        items.push(Item { title, artist, dur: (e["duration"].as_f64().unwrap_or(0.0) * 1000.0).round(), cover });
    }
    Ok((st(&d["title"]), items))
}
