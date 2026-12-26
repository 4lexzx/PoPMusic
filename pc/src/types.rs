//! Tipos de datos. Se guardan con los mismos nombres que usaba la versión
//! Electron, así la biblioteca de siempre se lee tal cual.
use serde::{Deserialize, Serialize};

fn is_false(b: &bool) -> bool { !*b }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlbumRef { pub id: String, pub title: String }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artists: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    pub cover_url: String,
    pub duration_ms: f64,
    #[serde(skip_serializing_if = "is_false", deserialize_with = "nullable")]
    pub explicit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<AlbumRef>,
    /// Con qué clave está en la nube, si vino de ahí.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloud_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    pub cover_url: String,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub tracks: Vec<Track>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Artist {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fans: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub albums: Vec<Album>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub top: Vec<Track>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Artist>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemotePlaylist {
    pub id: String,
    pub title: String,
    pub description: String,
    pub cover_url: String,
    pub count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default)]
pub struct SearchAll { pub tracks: Vec<Track>, pub albums: Vec<Album>, pub artists: Vec<Artist> }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<Track>,
    pub created_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Datos que solo usa el celular; se devuelven tal cual.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    pub favorites: Vec<Track>,
    pub recent: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    /// Gustos elegidos en el celular: `genres` y `artists` (y lo de podcasts).
    #[serde(skip_serializing_if = "serde_json::Value::is_null")]
    pub taste: serde_json::Value,
}
impl Library {
    pub fn taste(&self, what: &str) -> Vec<&str> {
        self.taste[what].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat { #[default] Off, All, One }

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QueueState { pub tracks: Vec<Track>, pub index: usize, pub shuffle: bool, pub repeat: Repeat }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode { System, Light, #[default] Dark }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricsEffect { #[default] Karaoke, Glow, Bounce, Fade, Line, Wave, Neon, Zoom, Type, Color, Sparks, Drop }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub country: String,
    pub volume: f32,
    pub crossfade: f32,
    pub autoplay: bool,
    pub auto_radio: bool,
    /// "play" | "queue"
    pub double_click: String,
    /// "resume" | "empty"
    pub startup: String,
    pub output_device: String,
    pub overlay: bool,
    pub overlay_on_minimize: bool,
    /// "left" | "center" | "right"
    pub overlay_anchor: String,
    pub art_quality: u32,
    pub reduce_motion: bool,
    pub theme: ThemeMode,
    pub accent: String,
    /// "m" | "l" | "xl"
    pub lyrics_size: String,
    pub lyrics_offset: f64,
    pub lyrics_effect: LyricsEffect,
    pub lyrics_blur: bool,
    /// Cuánto tiñe la carátula el fondo (0 = negro liso).
    pub backdrop: f32,
    pub library_grid: bool,
    /// Versión que se eligió omitir.
    pub skip_update: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            country: "us".into(), volume: 0.8, crossfade: 0.0, autoplay: true, auto_radio: true,
            double_click: "play".into(), startup: "resume".into(), output_device: String::new(),
            overlay: true, overlay_on_minimize: true, overlay_anchor: "center".into(), art_quality: 1000,
            reduce_motion: false, theme: ThemeMode::Dark, accent: String::new(), lyrics_size: "l".into(),
            lyrics_offset: 0.0, lyrics_effect: LyricsEffect::Karaoke, lyrics_blur: true, backdrop: 0.7, library_grid: true, skip_update: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    pub t: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    pub time: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Vec<LyricWord>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated: Option<bool>,
}

/// Acepta `null` donde se espera un valor (JS guardaba `undefined`/`null`).
fn nullable<'de, D: serde::Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}
