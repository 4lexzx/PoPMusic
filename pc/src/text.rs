//! Funciones puras de texto: limpieza de títulos, claves de canción, parecido.
use crate::types::Track;
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};
use unicode_normalization::UnicodeNormalization;

macro_rules! re { ($name:ident, $pat:expr) => { static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap()); }; }

re!(HD_DZ, r"/\d+x\d+-(\d+-\d+-\d+-\d+)\.jpg");
re!(HD_IT, r"/\d+x\d+(?:bb|cc)?\.(?:jpg|png|webp)");
re!(BRACKETS, r"\s*[(\[].*?[)\]]\s*");
re!(DASH_TAIL, r"\s*-\s*.*$");
re!(FEAT_BR, r"(?i)\s*[(\[](feat|ft|with|con)\.?[^)\]]*[)\]]");
re!(REMASTER, r"(?i)\s*-\s*(remaster(ed)?|live|en vivo|single|radio edit).*$");
re!(SPLIT_ARTIST, r"(?i),|&| feat\.| ft\.| x ");
re!(SPLIT_ARTIST_LYR, r"(?i),|&| feat\.| ft\.");
re!(FEAT_TAIL, r"feat\.?.*$");
re!(NON_ALNUM, r"[^a-z0-9]+");
re!(V_BR, r"(?i)\s*[(\[][^)\]]*(?-u:\b)(official|oficial|video|v[ií]deo|audio|lyrics?|letra|visuali[sz]er|performance|en vivo|live|hd|4k|mv|m/v|remaster(ed)?)(?-u:\b)[^)\]]*[)\]]");
re!(V_PIPE, r"\s*\|.*$");
re!(V_SLASH, r"\s*//.*$");
re!(V_TAIL, r"(?i)\s*(official (music )?video|video oficial|lyrics?|letra)\s*$");
re!(SPACES, r"\s+");
re!(CH_TOPIC, r"(?i)\s*-\s*topic$");
re!(CH_VEVO, r"(?i)vevo$");
re!(CH_OFF, r"(?i)\s*(official|oficial)$");
re!(DASH_SEP, r"\s+[-–—]\s+");

/// Carátula al tamaño pedido (Deezer e iTunes aceptan el tamaño en la URL).
pub fn hd(url: &str, size: u32) -> String {
    if url.is_empty() { return String::new(); }
    if url.contains("dzcdn.net") {
        return HD_DZ.replace(url, format!("/{size}x{size}-${{1}}.jpg")).into_owned();
    }
    HD_IT.replace(url, format!("/{size}x{size}bb.jpg")).into_owned()
}

/// Artista principal (sin "feat.", "&", etc.).
pub fn main_artist(artists: &str) -> String { SPLIT_ARTIST.split(artists).next().unwrap_or("").trim_matches(blank).to_string() }
pub fn main_artist_lyrics(artists: &str) -> String { SPLIT_ARTIST_LYR.split(artists).next().unwrap_or("").trim_matches(blank).to_string() }

/// Clave para no repetir la misma canción aunque cambie la edición.
pub fn song_key(t: &Track) -> String {
    let low = t.title.to_lowercase();
    let a = BRACKETS.replace_all(&low, "");
    let b = DASH_TAIL.replace(&a, "");
    format!("{}|{}", b.trim_matches(blank), main_artist(&t.artists).to_lowercase())
}

/// Clave con la que PC y celular reconocen la misma canción, venga del catálogo
/// ("Good Feeling" · Flo Rida) o de un vídeo ("Flo Rida - Good Feeling (Official Video)").
/// Las dos apps la calculan aquí: cambiarla duplicaría bibliotecas ya guardadas.
pub fn cloud_key(title: &str, artist: &str) -> String {
    let norm = |s: &str| -> String { strip_marks(s).chars().filter(|c| c.is_alphanumeric()).collect() };
    let t = V_BR.replace_all(title, "");
    let t = V_PIPE.replace(&t, "");
    let mut title = V_TAIL.replace(&clean_title(&t), "").into_owned();
    let c = CH_TOPIC.replace(artist, "");
    let c = CH_VEVO.replace(&c, "");
    let mut who = norm(&main_artist(&CH_OFF.replace(&c, "")));
    let parts: Vec<&str> = DASH_SEP.splitn(&title, 2).collect();
    if let [a, b] = parts[..] {
        let (na, nb) = (norm(&main_artist(a)), norm(b));
        if !na.is_empty() && !nb.is_empty() {
            if !who.is_empty() && nb == who {
                title = a.into();
            } else {
                who = na;
                title = b.into();
            }
        }
    }
    format!("{}|{who}", norm(&title)).chars().take(280).collect()
}

/// Título de álbum sin "(Deluxe)" y similares.
pub fn album_key(title: &str) -> String { BRACKETS.replace_all(&title.to_lowercase(), "").into_owned() }

/// Quita "(feat. X)", "- Remastered"… para buscar la letra.
pub fn clean_title(title: &str) -> String {
    let a = FEAT_BR.replace_all(title, "");
    REMASTER.replace(&a, "").trim_matches(blank).to_string()
}

pub fn strip_marks(s: &str) -> String { s.to_lowercase().nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect() }

/// Solo letras y números, sin acentos.
pub fn norm_tight(s: &str) -> String { strip_marks(s).chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect() }

/// Palabras normalizadas separadas por un espacio (para comparar canciones importadas).
pub fn norm_words(s: &str) -> String {
    let s = strip_marks(s);
    let s = BRACKETS.replace_all(&s, " ");
    let s = FEAT_TAIL.replace(&s, "");
    NON_ALNUM.replace_all(&s, " ").trim_matches(blank).to_string()
}

/// Parecido por palabras compartidas (0-1).
pub fn similar(a: &str, b: &str) -> f64 {
    let (na, nb) = (norm_words(a), norm_words(b));
    let sa: HashSet<&str> = na.split(' ').filter(|w| !w.is_empty()).collect();
    let sb: HashSet<&str> = nb.split(' ').filter(|w| !w.is_empty()).collect();
    if sa.is_empty() || sb.is_empty() { return 0.0; }
    sa.intersection(&sb).count() as f64 / sa.len().max(sb.len()) as f64
}

/// "Artista - Canción (Official Video)" → (artista, título) limpios.
pub fn clean_video_title(raw_title: &str, channel: &str) -> (String, String) {
    let t = V_BR.replace_all(raw_title, "");
    let t = V_PIPE.replace(&t, "");
    let t = V_SLASH.replace(&t, "");
    let t = V_TAIL.replace(&t, "");
    let mut title = SPACES.replace_all(&t, " ").trim_matches(blank).to_string();
    let c = CH_TOPIC.replace(channel, "");
    let c = CH_VEVO.replace(&c, "");
    let mut artist = CH_OFF.replace(&c, "").trim_matches(blank).to_string();
    let norm = |x: &str| -> String { x.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect() };
    let parts: Vec<String> = DASH_SEP.split(&title).map(str::to_string).collect();
    if parts.len() >= 2 {
        let ch = norm(&artist);
        let last = parts.last().unwrap();
        let reversed = !ch.is_empty() && norm(last).contains(&ch) && !norm(&parts[0]).contains(&ch);
        if reversed {
            title = parts[..parts.len() - 1].join(" - ").trim_matches(blank).to_string();
            artist = last.trim_matches(blank).to_string();
        } else {
            title = parts[1..].join(" - ").trim_matches(blank).to_string();
            artist = parts[0].trim_matches(blank).to_string();
        }
    }
    (artist, title)
}

pub fn enc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) { o.push(b as char) } else { o.push_str(&format!("%{b:02X}")) }
    }
    o
}

pub fn fmt_time(ms: f64) -> String {
    let total = (ms / 1000.0).floor().max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}
pub fn fmt_length(ms: f64) -> String {
    let min = (ms / 60000.0).round() as u64;
    if min < 60 { format!("{min} min") } else { format!("{} h {} min", min / 60, min % 60) }
}
pub fn count_songs(n: usize) -> String { format!("{n} {}", if n == 1 { "canción" } else { "canciones" }) }

/// Lo mismo que recorta `trim()` de JS (incluye la marca BOM, no U+0085).
fn blank(c: char) -> bool { (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}' }
