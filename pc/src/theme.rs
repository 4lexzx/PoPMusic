//! Tema y color de énfasis con contraste calculado (WCAG): el énfasis se
//! corrige si se confunde con el fondo y el texto encima se elige por contraste.
use crate::types::ThemeMode;

pub type Rgb = [i32; 3];

pub const ACCENTS: &[(&str, &str)] = &[
    ("Predeterminado", ""), ("Grafito", "#8e8e99"), ("Rosa", "#e8799f"), ("Lavanda", "#a993e0"), ("Azul", "#6f9bea"),
    ("Cian", "#5cbcc9"), ("Menta", "#6cc59a"), ("Oliva", "#a7b56a"), ("Ámbar", "#e0aa5a"), ("Coral", "#e6866f"),
    ("Granate", "#b4566a"), ("Índigo", "#5c63c9"),
];

pub fn hex_to_rgb(hex: &str) -> Option<Rgb> {
    let h = hex.trim();
    let h = h.strip_prefix('#').unwrap_or(h);
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
    let n = i32::from_str_radix(h, 16).ok()?;
    Some([(n >> 16) & 255, (n >> 8) & 255, n & 255])
}

fn luminance(c: Rgb) -> f64 {
    let f = |v: i32| { let s = v as f64 / 255.0; if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) } };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (a[i] as f64 + (b[i] - a[i]) as f64 * t + 0.5).floor() as i32)
}
/// Acerca el color al del texto hasta que se distinga del fondo.
pub fn readable_on(color: Rgb, bg: Rgb, fg: Rgb, min: f64) -> Rgb {
    let (mut out, mut t) = (color, 0.1);
    while contrast(out, bg) < min && t <= 1.0 { out = mix(color, fg, t); t += 0.1; }
    out
}
pub fn text_on(color: Rgb) -> Rgb {
    let (w, b) = ([255, 255, 255], [18, 18, 22]);
    if contrast(color, w) >= contrast(color, b) { w } else { b }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette { pub dark: bool, pub fg: Rgb, pub bg: Rgb, pub panel: Rgb, pub accent: Rgb, pub on_accent: Rgb }

pub fn palette(mode: ThemeMode, system_dark: bool, accent: &str) -> Palette {
    let dark = match mode { ThemeMode::Dark => true, ThemeMode::Light => false, ThemeMode::System => system_dark };
    let (fg, bg, panel, solid) = if dark { ([255, 255, 255], [0, 0, 0], [14, 14, 16], [236, 236, 241]) }
        else { ([22, 22, 28], [244, 244, 247], [253, 253, 255], [24, 24, 30]) };
    let accent = hex_to_rgb(accent).map(|c| readable_on(c, bg, fg, 3.0)).unwrap_or(solid);
    Palette { dark, fg, bg, panel, accent, on_accent: text_on(accent) }
}
