//! Letras: lectura de LRC, `lyricsfile` (LrcLib) y YRC (NetEase), y reparto
//! por sílabas cuando no hay tiempos por palabra.
use crate::types::{LyricLine, LyricWord};
use regex::Regex;
use std::sync::LazyLock;

macro_rules! re { ($name:ident, $pat:expr) => { static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap()); }; }
re!(STAMP, r"\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]");
re!(OFFSET, r"(?i)\[offset:\s*([+-]?\d+)\s*\]");
re!(TAG, r"(?i)^\[[a-z]+:");
re!(Y_LINE, r"^- text:\s*(.*)$");
re!(Y_WORDS, r"^\s{2}words:\s*$");
re!(Y_WORD, r"^\s{2}- text:\s*(.*)$");
re!(Y_FIELD, r"^(\s*)(start_ms|end_ms):\s*(\d+)");
re!(YRC_HEAD, r"^\[(\d+),(\d+)\](.*)$");
re!(YRC_WORD, r"\((\d+),(\d+),\d+\)([^(]*)");
re!(YRC_CREDIT, r"^(作词|作曲|编曲|制作|混音|母带|和声|吉他|贝斯|鼓|录音)");
re!(VOWELS, r"[aeiouyáéíóúüàèìòùâêîôûäëïöå]+");
re!(TOKENS, r"\s+|\S+");

fn lines_of(s: &str) -> impl Iterator<Item = &str> { s.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) }
fn num(s: &str) -> f64 { s.parse().unwrap_or(0.0) }

/// LRC (o letra plana) → líneas con tiempo en ms.
pub fn parse_lyrics(raw: Option<&str>) -> Vec<LyricLine> {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else { return vec![] };
    let offset = OFFSET.captures(raw).map(|c| num(&c[1])).unwrap_or(0.0);
    let mut out: Vec<LyricLine> = vec![];
    for line in lines_of(raw).map(str::trim).filter(|l| !l.is_empty()) {
        let stamps: Vec<_> = STAMP.captures_iter(line).collect();
        if !stamps.is_empty() {
            let text = STAMP.replace_all(line, "").trim_matches(blank).to_string();
            for m in stamps {
                let frac = m.get(3).map(|f| num(&format!("{:0<3}", f.as_str())) / 1000.0).unwrap_or(0.0);
                let ms = js_round((num(&m[1]) * 60.0 + num(&m[2]) + frac) * 1000.0);
                // En LRC, un offset positivo adelanta la letra.
                out.push(LyricLine { time: (ms - offset).max(0.0), text: text.clone(), ..Default::default() });
            }
        } else if !TAG.is_match(line) {
            out.push(LyricLine { time: -1.0, text: line.into(), ..Default::default() });
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    clean_pauses(out)
}

/// Quita las vacías seguidas y las pausas que no duran nada.
fn clean_pauses(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    let keep: Vec<bool> = (0..lines.len()).map(|i| {
        if !lines[i].text.is_empty() { return true; }
        if i > 0 && lines[i - 1].text.is_empty() { return false; }
        lines.get(i + 1).is_some_and(|n| n.time - lines[i].time > 2500.0)
    }).collect();
    lines.into_iter().zip(keep).filter(|(_, k)| *k).map(|(l, _)| l).collect()
}

fn js_round(x: f64) -> f64 { (x + 0.5).floor() }

fn yaml_scalar(v: &str) -> String {
    let s = v.trim_matches(blank);
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') { return s[1..s.len() - 1].replace("''", "'"); }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        return serde_json::from_str(s).unwrap_or_else(|_| s[1..s.len() - 1].to_string());
    }
    s.to_string()
}

/// Formato `lyricsfile` de LrcLib (YAML) con tiempos por palabra.
pub fn parse_lyricsfile(yaml: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = vec![];
    let (mut in_words, mut has_word) = (false, false);
    for raw in lines_of(yaml) {
        if let Some(c) = Y_LINE.captures(raw) {
            lines.push(LyricLine { text: yaml_scalar(&c[1]), words: Some(vec![]), ..Default::default() });
            (in_words, has_word) = (false, false);
            continue;
        }
        let Some(line) = lines.last_mut() else { continue };
        if Y_WORDS.is_match(raw) { in_words = true; continue; }
        let words = line.words.as_mut().unwrap();
        if in_words && let Some(c) = Y_WORD.captures(raw) {
            words.push(LyricWord { t: 0.0, d: None, text: yaml_scalar(&c[1]) });
            has_word = true;
            continue;
        }
        if let Some(c) = Y_FIELD.captures(raw) {
            let v = num(&c[3]);
            if in_words && c[1].len() >= 4 && has_word {
                let w = words.last_mut().unwrap();
                if &c[2] == "start_ms" { w.t = v } else { w.d = Some(v - w.t) }
            } else if &c[2] == "start_ms" { line.time = v } else { line.end = Some(v) }
        }
    }
    finish_words(lines.into_iter().filter(|l| !l.text.is_empty() || l.words.as_ref().is_some_and(|w| !w.is_empty())).collect())
}

/// Formato YRC de NetEase: `[inicio,duración](inicio,duración,0)palabra…`.
pub fn parse_yrc(yrc: &str) -> Vec<LyricLine> {
    let mut lines = vec![];
    for raw in lines_of(yrc) {
        let Some(h) = YRC_HEAD.captures(raw.trim_matches(blank)) else { continue };
        let words: Vec<LyricWord> = YRC_WORD.captures_iter(&h[3]).filter(|m| !m[3].is_empty())
            .map(|m| LyricWord { t: num(&m[1]), d: Some(num(&m[2])), text: m[3].to_string() }).collect();
        let text = words.iter().map(|w| w.text.as_str()).collect::<String>().trim_matches(blank).to_string();
        if text.is_empty() || YRC_CREDIT.is_match(&text) { continue; }
        let t = num(&h[1]);
        lines.push(LyricLine { time: t, end: Some(t + num(&h[2])), text, words: Some(words), estimated: None });
    }
    finish_words(lines)
}

/// Completa las duraciones que faltan: lo que se tarda en cantar la palabra,
/// sin pasar del inicio de la siguiente.
fn finish_words(mut lines: Vec<LyricLine>) -> Vec<LyricLine> {
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    for i in 0..lines.len() {
        let next = lines.get(i + 1).map(|n| n.time);
        let line = &mut lines[i];
        if line.end.is_none_or(|e| e == 0.0) { line.end = Some(next.unwrap_or(line.time + 4000.0)); }
        let end = line.end.unwrap();
        if let Some(ws) = line.words.as_mut() {
            for j in 0..ws.len() {
                let after = ws.get(j + 1).map(|w| w.t).unwrap_or(end);
                let w = &mut ws[j];
                let gap = (after - w.t).max(60.0);
                if w.d.is_none_or(|d| d <= 0.0) { w.d = Some(gap.min((syllables(&w.text) * 210.0 + 90.0).max(200.0))); }
            }
        }
    }
    lines
}

fn syllables(word: &str) -> f64 { (VOWELS.find_iter(&word.to_lowercase()).count() as f64).max(1.0) }

/// Sin tiempos por palabra: se reparten según sus sílabas en el tramo cantado.
pub fn estimate_words(lines: Vec<LyricLine>) -> Vec<LyricLine> {
    let times: Vec<f64> = lines.iter().map(|l| l.time).collect();
    lines.into_iter().enumerate().map(|(i, line)| {
        if line.text.is_empty() || line.words.as_ref().is_some_and(|w| !w.is_empty()) || line.time < 0.0 { return line; }
        let next = times.get(i + 1).copied().filter(|n| *n > line.time).unwrap_or(line.time + 5000.0);
        let span = next - line.time;
        let mut tokens: Vec<String> = vec![];
        for p in TOKENS.find_iter(&line.text).map(|m| m.as_str()) {
            if p.trim_matches(blank).is_empty() && !tokens.is_empty() { tokens.last_mut().unwrap().push_str(p) } else { tokens.push(p.into()) }
        }
        let weights: Vec<f64> = tokens.iter().map(|t| syllables(t) + 0.35).collect();
        let total: f64 = weights.iter().sum();
        let sung = (span * 0.9).min((total * 260.0).max(800.0));
        let mut t = line.time;
        let words = tokens.into_iter().zip(&weights).map(|(text, w)| {
            let d = w / total * sung;
            let word = LyricWord { t: js_round(t), d: Some(js_round(d)), text };
            t += d;
            word
        }).collect();
        LyricLine { end: Some(line.time + sung), words: Some(words), estimated: Some(true), ..line }
    }).collect()
}

/// Hay letras con las palabras de una frase amontonadas en un instante: esas
/// frases se reparten otra vez por sílabas.
pub fn repair(mut lines: Vec<LyricLine>) -> Vec<LyricLine> {
    let mut bad = false;
    for l in &mut lines {
        let Some(w) = l.words.as_ref().filter(|w| w.len() > 2 && l.estimated != Some(true)) else { continue };
        let last = &w[w.len() - 1];
        let sung = last.t + last.d.unwrap_or(0.0) - w[0].t;
        if sung < w.iter().map(|w| syllables(&w.text)).sum::<f64>() * 65.0 {
            l.words = None;
            bad = true;
        }
    }
    if bad { estimate_words(lines) } else { lines }
}

/// Índice de la línea activa (búsqueda binaria); -1 si aún no empieza.
pub fn active_line(lines: &[LyricLine], ms: f64) -> i32 {
    let (mut lo, mut hi, mut found) = (0i32, lines.len() as i32 - 1, -1i32);
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        let t = lines[mid as usize].time;
        if t >= 0.0 && t <= ms { found = mid; lo = mid + 1 } else { hi = mid - 1 }
    }
    found
}

/// Lo mismo que recorta `trim()` de JS (incluye la marca BOM, no U+0085).
fn blank(c: char) -> bool { (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}' }
