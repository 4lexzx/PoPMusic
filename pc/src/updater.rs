//! Avisos de versión nueva: busca releases `pc-vX.Y.Z` con instalador .exe.
use crate::net::{self, Res};
use std::{
    io::{Read, Write},
    path::PathBuf,
};

const REPO: &str = "4lexzx/PoPMusic";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Update {
    pub version: String,
    pub page: String,
    url: String,
    size: u64,
}

fn parse(v: &str) -> Option<[u32; 3]> {
    let mut it = v.trim_start_matches("pc-v").split('.').map(|n| n.parse().ok());
    let r = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(r)
}
pub fn newer(a: &str, b: &str) -> bool {
    parse(a) > parse(b)
}

pub fn check() -> Res<Option<Update>> {
    let v = net::get_json(&format!("https://api.github.com/repos/{REPO}/releases?per_page=30"), &[("Accept", "application/vnd.github+json")])?;
    // POP_FAKE_VERSION (solo en desarrollo) permite probar el aviso.
    let current = std::env::var("POP_FAKE_VERSION").ok().filter(|_| cfg!(debug_assertions)).unwrap_or(VERSION.into());
    let on = |r: &serde_json::Value, k: &str| r[k].as_bool() == Some(true);
    let best = v
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| !on(r, "draft") && !on(r, "prerelease"))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let n = tag.strip_prefix("pc-v").and_then(parse)?;
            let a = r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.to_lowercase().ends_with(".exe")))?;
            let u = Update {
                version: tag.trim_start_matches("pc-v").into(),
                page: r["html_url"].as_str()?.into(),
                url: a["browser_download_url"].as_str()?.into(),
                size: a["size"].as_u64().unwrap_or(0),
            };
            Some((n, u))
        })
        .max_by_key(|x| x.0);
    Ok(best.map(|x| x.1).filter(|u| newer(&u.version, &current)))
}

/// Descarga el instalador y devuelve su ruta.
pub fn download(u: &Update, progress: impl Fn(f32)) -> Res<PathBuf> {
    if !u.url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
        return Err("Origen de descarga no permitido".into());
    }
    let mut r = net::AGENT
        .get(&u.url)
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(1800)))
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    let file = std::env::temp_dir().join(format!("PoPMusic-Setup-{}.exe", u.version));
    let mut out = std::fs::File::create(&file).map_err(|e| e.to_string())?;
    let (mut body, mut buf, mut done) = (r.body_mut().as_reader(), vec![0; 128 * 1024], 0u64);
    loop {
        let n = body.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        progress(done as f32 / u.size.max(1) as f32);
    }
    if u.size > 0 && done != u.size {
        return Err("La descarga quedó incompleta".into());
    }
    Ok(file)
}
/// Instala en silencio; el instalador vuelve a abrir la app al terminar.
pub fn install(file: &std::path::Path) -> bool {
    std::process::Command::new(file).args(["/S", "--force-run"]).spawn().is_ok()
}
