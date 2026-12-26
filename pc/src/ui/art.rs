//! Carátulas: se bajan y decodifican en hilos aparte, se guardan en disco y se
//! sueltan de memoria cuando dejan de verse. También saca el fondo y el color.
use super::glass::{BD, Backdrop};
use crate::{net, store, text::hd};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureId, TextureOptions};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
};

type Key = (u64, u32);
enum Slot {
    Wait,
    Ready { tex: TextureHandle, since: f64, used: f64, bytes: usize },
    Failed(f64),
}
#[derive(Default)]
struct Shared {
    jobs: Mutex<Vec<(Key, String)>>,
    cv: Condvar,
    done: Mutex<Vec<(Key, Option<ColorImage>)>>,
}
pub struct Images {
    ctx: egui::Context,
    sh: Arc<Shared>,
    slots: HashMap<Key, Slot>,
    pub now: f64,
    swept: f64,
    /// Lado máximo elegido en Ajustes.
    pub quality: u32,
}

pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn cache_dir() -> PathBuf {
    let d = store::dir().join("img");
    let _ = std::fs::create_dir_all(&d);
    d
}
fn fetch(url: &str) -> Option<Vec<u8>> {
    let f = cache_dir().join(format!("{:016x}", hash(url)));
    if let Ok(b) = std::fs::read(&f)
        && !b.is_empty()
    {
        return Some(b);
    }
    let b = net::get_bytes(url, 12 << 20).ok()?;
    let _ = std::fs::write(f, &b);
    Some(b)
}
fn decode(url: &str, px: u32) -> Option<image::RgbImage> {
    let img = image::load_from_memory(&fetch(&hd(url, px))?).ok()?;
    let (w, h) = (img.width(), img.height());
    let img = if w > px || h > px || w != h {
        let n = px.min(w.min(h));
        img.resize_to_fill(n, n, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    Some(img.to_rgb8())
}

impl Images {
    pub fn new(ctx: &egui::Context) -> Self {
        let sh = Arc::new(Shared::default());
        for _ in 0..6 {
            let (sh, ctx) = (sh.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let (k, url) = {
                        let mut g = sh.jobs.lock().unwrap();
                        loop {
                            // Lo último pedido va primero: es lo que se está viendo.
                            match g.pop() {
                                Some(x) => break x,
                                None => g = sh.cv.wait(g).unwrap(),
                            }
                        }
                    };
                    // Con prioridad baja, pero nunca teniendo un candado que espere el dibujo.
                    #[cfg(windows)]
                    crate::win::lazy(true);
                    let tex = std::panic::catch_unwind(|| decode(&url, k.1)).ok().flatten().map(|i| ColorImage::from_rgb([i.width() as usize, i.height() as usize], &i));
                    #[cfg(windows)]
                    crate::win::lazy(false);
                    sh.done.lock().unwrap().push((k, tex));
                    ctx.request_repaint();
                }
            });
        }
        Self { ctx: ctx.clone(), sh, slots: HashMap::new(), now: 0.0, swept: 0.0, quality: 1000 }
    }

    pub fn frame(&mut self, now: f64) {
        self.now = now;
        // Unas pocas por fotograma: subir muchas de golpe daría un tirón.
        let done: Vec<_> = {
            let mut g = self.sh.done.lock().unwrap();
            let (mut n, mut px) = (0, 0);
            while n < g.len() && px < 700_000 {
                px += g[n].1.as_ref().map_or(0, |i| i.width() * i.height());
                n += 1;
            }
            let v = g.drain(..n).collect();
            if !g.is_empty() {
                self.ctx.request_repaint();
            }
            v
        };
        for (k, t) in done {
            let s = match t {
                Some(img) => {
                    let tex = self.ctx.load_texture("art", img, TextureOptions::LINEAR);
                    let [w, h] = tex.size();
                    Slot::Ready { tex, since: now, used: now, bytes: w * h * 4 }
                }
                None => Slot::Failed(now),
            };
            self.slots.insert(k, s);
        }
        if now - self.swept > 4.0 {
            self.swept = now;
            let total: usize = self.slots.values().map(|s| if let Slot::Ready { bytes, .. } = s { *bytes } else { 0 }).sum();
            let keep = if total > 90 << 20 { 6.0 } else { 90.0 };
            self.slots.retain(|_, s| match s {
                Slot::Ready { used, .. } => now - *used < keep,
                Slot::Failed(at) => now - *at < 20.0,
                Slot::Wait => true,
            });
        }
    }

    /// Textura para mostrar a `px` píxeles reales, con su opacidad de entrada.
    pub fn get(&mut self, url: &str, px: f32) -> Option<(TextureId, f32)> {
        if url.is_empty() {
            return None;
        }
        let size = [56, 120, 250, 500, 1000, 1400].into_iter().find(|s| *s as f32 >= px * 0.92).unwrap_or(1400).min(self.quality.max(250));
        let k = (hash(url), size);
        match self.slots.get_mut(&k) {
            Some(Slot::Ready { tex, since, used, .. }) => {
                *used = self.now;
                let a = ((self.now - *since) / 0.18).clamp(0.0, 1.0) as f32;
                return Some((tex.id(), a));
            }
            Some(_) => {}
            None => {
                self.slots.insert(k, Slot::Wait);
                let mut g = self.sh.jobs.lock().unwrap();
                g.push((k, url.into()));
                // Lo que quedó muy atrás ya no se ve: se olvida.
                if g.len() > 90 {
                    let old: Vec<_> = g.drain(..30).collect();
                    old.iter().for_each(|(k, _)| drop(self.slots.remove(k)));
                }
                self.sh.cv.notify_one();
            }
        }
        // Mientras llega, vale cualquier tamaño que ya esté.
        for s in [500, 250, 120, 1000, 56] {
            if let Some(Slot::Ready { tex, used, .. }) = self.slots.get_mut(&(k.0, s)) {
                *used = self.now;
                return Some((tex.id(), 1.0));
            }
        }
        None
    }
}

pub struct Look {
    pub back: Arc<Backdrop>,
    /// Color vivo de la carátula (relleno del reproductor).
    pub color: [i32; 3],
}
pub fn black() -> Arc<Backdrop> {
    Arc::new(Backdrop { id: 0, rgb: vec![0; BD * BD * 3] })
}

/// Fondo desenfocado y color principal de una carátula.
pub fn look(url: &str) -> Option<Look> {
    let img = decode(url, 120)?;
    Some(look_of(&img, hash(url)))
}
pub fn look_of(img: &image::RgbImage, id: u64) -> Look {
    let small = image::imageops::resize(img, BD as u32, BD as u32, image::imageops::FilterType::Triangle);
    // Color: media ponderada por saturación.
    let (mut sum, mut w) = ([0f32; 3], 0f32);
    for p in small.pixels() {
        let c = p.0.map(|v| v as f32);
        let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let k = ((hi - lo) / 255.0).powi(2) * (hi / 255.0) + 0.002;
        (0..3).for_each(|i| sum[i] += c[i] * k);
        w += k;
    }
    let mut c = sum.map(|v| v / w);
    // Ni muy oscuro ni casi blanco: siempre se nota el avance.
    let hi = c[0].max(c[1]).max(c[2]).max(1.0);
    let k = (175.0 / hi).max(1.0).min(4.0) * (230.0 / hi).min(1.0);
    c = c.map(|v| (v * k).min(255.0));
    let blur = image::imageops::blur(&small, 7.0);
    let mut rgb = Vec::with_capacity(BD * BD * 3);
    let mut top = 0f32;
    let px: Vec<[f32; 3]> = blur
        .pixels()
        .map(|p| {
            let c = p.0.map(|v| v as f32 / 255.0);
            let l = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
            let s = c.map(|v| (l + (v - l) * 1.55).clamp(0.0, 1.0));
            top = top.max(0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2]);
            s
        })
        .collect();
    // El punto más claro queda limitado: el texto blanco siempre se lee.
    let gain = (0.46 / top.max(0.12)).min(1.5);
    px.iter().for_each(|c| rgb.extend(c.map(|v| (v * gain * 255.0).clamp(0.0, 255.0) as u8)));
    Look { back: Arc::new(Backdrop { id: id | 1, rgb }), color: c.map(|v| v as i32) }
}
pub fn c32(c: [i32; 3]) -> Color32 {
    Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)
}

/// Espacio en disco de las carátulas y las direcciones guardadas.
pub fn cache_size() -> u64 {
    let d = std::fs::read_dir(cache_dir()).into_iter().flatten().flatten();
    d.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}
pub fn clear_cache() {
    std::fs::read_dir(cache_dir()).into_iter().flatten().flatten().for_each(|e| drop(std::fs::remove_file(e.path())));
}
/// Deja la caché por debajo de 300 MB quitando lo más antiguo.
pub fn trim_cache() {
    let mut v: Vec<_> = std::fs::read_dir(cache_dir()).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?, e.path()))).collect();
    let mut total: u64 = v.iter().map(|x| x.0.len()).sum();
    v.sort_by_key(|x| x.0.modified().ok());
    for (m, p) in v {
        if total < 300 << 20 {
            break;
        }
        total -= m.len();
        let _ = std::fs::remove_file(p);
    }
}
