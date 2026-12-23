//! Datos locales en %APPDATA%/PoP Music Native. La primera vez se copia la
//! biblioteca de la versión anterior (Electron); la original no se modifica.
use crate::types::*;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

static DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let d = std::env::var_os("POPMUSIC_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("PoP Music Native"));
    let _ = fs::create_dir_all(&d);
    d
});
pub fn dir() -> &'static Path {
    &DIR
}

pub fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(DIR.join(name)).ok()?).ok()
}
/// Escritura segura: archivo temporal y cambio de nombre (un corte no deja datos a medias).
pub fn save<T: Serialize>(name: &str, v: &T) {
    let Ok(b) = serde_json::to_vec(v) else { return };
    let tmp = DIR.join(format!("{name}.tmp"));
    if fs::write(&tmp, b).is_ok() {
        let _ = fs::rename(&tmp, DIR.join(name));
    }
}

pub struct Loaded {
    pub library: Library,
    pub settings: Settings,
    pub queue: QueueState,
    pub searches: Vec<String>,
}
pub fn load_all() -> Loaded {
    if !DIR.join("library.json").exists() {
        for (k, v) in migrate().unwrap_or_default() {
            let _ = fs::write(DIR.join(k), v);
        }
    }
    let library: Library = load("library.json").unwrap_or_default();
    if !DIR.join("library.json").exists() {
        save("library.json", &library);
    }
    let mut queue: QueueState = load("queue.json").unwrap_or_default();
    queue.index = queue.index.min(queue.tracks.len().saturating_sub(1));
    Loaded { library, settings: load("settings.json").unwrap_or_default(), queue, searches: load("searches.json").unwrap_or_default() }
}

/// Lee el almacenamiento de la app Electron desde una copia temporal.
fn migrate() -> Option<Vec<(&'static str, String)>> {
    let src = PathBuf::from(std::env::var_os("APPDATA")?).join("popmusic-client").join("Local Storage").join("leveldb");
    let tmp = std::env::temp_dir().join(format!("popmusic-migra-{}", std::process::id()));
    fs::create_dir_all(&tmp).ok()?;
    for e in fs::read_dir(&src).ok()?.flatten().filter(|e| e.file_name() != "LOCK") {
        let _ = fs::copy(e.path(), tmp.join(e.file_name()));
    }
    let mut out = vec![];
    let opt = rusty_leveldb::Options { create_if_missing: false, ..Default::default() };
    if let Ok(mut db) = rusty_leveldb::DB::open(&tmp, opt) {
        for (k, f) in [("library-v1", "library.json"), ("settings-v1", "settings.json"), ("queue-v1", "queue.json"), ("searches-v1", "searches.json")] {
            let key = [b"_file://\0\x01".as_slice(), format!("popmusic-client-{k}").as_bytes()].concat();
            let text = db.get(&key).and_then(|b| decode(&b));
            if let Some(t) = text.filter(|t| serde_json::from_str::<serde_json::Value>(t).is_ok()) {
                out.push((f, t));
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp);
    Some(out)
}

/// Chromium guarda el texto con un byte de formato: 0 = UTF-16, 1 = Latin-1.
pub fn decode(b: &[u8]) -> Option<String> {
    let (kind, r) = b.split_first()?;
    match kind {
        0 => String::from_utf16(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).ok(),
        1 => Some(r.iter().map(|c| *c as char).collect()),
        _ => None,
    }
}
