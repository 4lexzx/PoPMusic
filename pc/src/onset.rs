//! Pone la letra a tiempo escuchando la canción. Muchas letras están medidas
//! a mano, hasta un segundo antes o después de la voz: aquí se busca dónde
//! empieza de verdad cada frase y se corre la letra entera lo que haga falta.
use crate::types::LyricLine;
use std::f32::consts::TAU;

const N: usize = 1024;
const BANDS: usize = 24;
/// Primera casilla de la banda más grave (~160 Hz) y casillas por banda.
const LOW: usize = 15;
const WIDE: usize = 16;
/// Fotogramas (20 ms) que se comparan antes y después de cada instante.
const SIDE: usize = 8;
/// Hasta dónde se busca y cada cuánto, en ms.
const REACH: i32 = 1500;
const STEP: i32 = 10;

/// Oye la canción poco a poco y se queda con lo justo para comparar.
pub struct Ear {
    channels: usize,
    skip: usize,
    /// Muestras por segundo tras reducir.
    rate: f32,
    taps: Vec<f32>,
    raw: Vec<[f32; 2]>,
    low: Vec<[f32; 2]>,
    feats: Vec<[f32; BANDS]>,
    window: Vec<f32>,
    turns: Vec<(f32, f32)>,
}
impl Ear {
    pub fn new(rate: u32, channels: usize) -> Self {
        let skip = ((rate as f32 / 11025.0).round() as usize).max(1);
        // Filtro para poder quedarse con una de cada `skip` muestras.
        let n = skip * 8 + 1;
        let mid = (n / 2) as f32;
        let mut taps: Vec<f32> = (0..n)
            .map(|i| {
                let x = (i as f32 - mid) / skip as f32 * std::f32::consts::PI * 0.9;
                let s = if x == 0.0 { 1.0 } else { x.sin() / x };
                s * (0.5 - 0.5 * (TAU * (i as f32 + 0.5) / n as f32).cos())
            })
            .collect();
        let sum: f32 = taps.iter().sum();
        taps.iter_mut().for_each(|t| *t /= sum);
        Self {
            channels: channels.max(1),
            skip,
            rate: rate as f32 / skip as f32,
            taps,
            raw: vec![],
            low: vec![],
            feats: vec![],
            window: (0..N).map(|i| 0.5 - 0.5 * (TAU * i as f32 / N as f32).cos()).collect(),
            turns: (0..N / 2).map(|i| (TAU * i as f32 / N as f32).sin_cos()).map(|(s, c)| (c, -s)).collect(),
        }
    }
    fn hop(&self) -> usize {
        (self.rate / 50.0) as usize
    }
    /// Segundos ya oídos.
    pub fn secs(&self) -> f32 {
        (self.feats.len() * self.hop()) as f32 / self.rate
    }
    /// Muestras intercaladas.
    pub fn push(&mut self, pcm: impl Iterator<Item = f32>) {
        let (mut frame, mut k) = ([0.0; 2], 0);
        for v in pcm {
            if k < 2 {
                frame[k] = v;
            }
            k += 1;
            if k == self.channels {
                if k == 1 {
                    frame[1] = frame[0];
                }
                self.raw.push(frame);
                k = 0;
            }
        }
        let mut at = 0;
        while at + self.taps.len() <= self.raw.len() {
            let mut s = [0.0; 2];
            for (t, x) in self.taps.iter().zip(&self.raw[at..]) {
                s[0] += t * x[0];
                s[1] += t * x[1];
            }
            self.low.push(s);
            at += self.skip;
        }
        self.raw.drain(..at.min(self.raw.len()));
        let hop = self.hop();
        let mut at = 0;
        while at + N <= self.low.len() {
            let f = self.frame(at);
            self.feats.push(f);
            at += hop;
        }
        self.low.drain(..at.min(self.low.len()));
    }
    /// Energía por bandas de lo que suena en el centro, donde va la voz.
    fn frame(&self, at: usize) -> [f32; BANDS] {
        let mut z: Vec<(f32, f32)> = self.low[at..at + N].iter().zip(&self.window).map(|(x, w)| (x[0] * w, x[1] * w)).collect();
        fft(&mut z, &self.turns);
        std::array::from_fn(|b| {
            let from = LOW + b * WIDE;
            (from..from + WIDE)
                .map(|i| {
                    // Los dos canales se transforman juntos y aquí se separan.
                    let (a, c) = (z[i], z[N - i]);
                    let l = ((a.0 + c.0) / 2.0, (a.1 - c.1) / 2.0);
                    let r = ((a.1 + c.1) / 2.0, (c.0 - a.0) / 2.0);
                    let m = (l.0 + r.0).hypot(l.1 + r.1);
                    let d = (l.0 - r.0).hypot(l.1 - r.1);
                    (m - d).max(0.0) / 2.0
                })
                .sum::<f32>()
                / WIDE as f32
        })
    }

    /// Cuánto sube de golpe la energía en cada instante.
    fn rises(&self, n: usize) -> Vec<f32> {
        let mut med = [0.0f32; BANDS];
        for (b, m) in med.iter_mut().enumerate() {
            let mut v: Vec<f32> = self.feats[..n].iter().map(|f| f[b]).collect();
            *m = *v.select_nth_unstable_by(n / 2, f32::total_cmp).1 + 1e-4;
        }
        let mut sum = vec![[0f64; BANDS]; n + 1];
        for t in 0..n {
            for b in 0..BANDS {
                sum[t + 1][b] = sum[t][b] + (self.feats[t][b] / med[b]).ln_1p() as f64;
            }
        }
        let mut v: Vec<f32> = (0..n)
            .map(|t| {
                let (a, z) = (t.saturating_sub(SIDE), (t + SIDE).min(n));
                (0..BANDS).map(|b| (sum[z][b] - 2.0 * sum[t][b] + sum[a][b]).max(0.0)).sum::<f64>() as f32
            })
            .collect();
        level(&mut v);
        v
    }
    /// Qué corrimiento encaja mejor, cuánto destaca y cuánto saca al segundo.
    fn best(&self, lines: &[LyricLine], n: usize) -> Option<(f64, f32, f32)> {
        let v = self.rises(n);
        let hop = self.hop() as f32 * 1000.0 / self.rate;
        let mid = N as f32 * 500.0 / self.rate;
        let end = n as f64 * hop as f64 - REACH as f64;
        let sung = || lines.iter().filter(|l| l.time > 0.0 && l.time < end && !l.text.trim().is_empty());
        let starts: Vec<f32> = sung().map(|l| l.time as f32).collect();
        if starts.len() < 6 {
            return None;
        }
        let words: Vec<f32> = sung().filter(|l| l.estimated != Some(true)).flat_map(|l| l.words.iter().flatten()).map(|w| w.t as f32).collect();
        let curve = |t: &[f32]| -> Vec<f32> {
            let raw: Vec<f32> = (-REACH..=REACH)
                .step_by(STEP as usize)
                .map(|o| {
                    t.iter()
                        .map(|t| {
                            let x = ((t + o as f32 - mid) / hop).clamp(0.0, n as f32 - 1.001);
                            let (i, f) = (x as usize, x.fract());
                            (v[i] * (1.0 - f) + v[i + 1] * f).min(3.0)
                        })
                        .sum::<f32>()
                        / t.len() as f32
                })
                .collect();
            let g: Vec<f32> = (-12..=12).map(|i| (-0.5 * (i as f32 / 4.0).powi(2)).exp()).collect();
            let mut s: Vec<f32> = (0..raw.len())
                .map(|i| {
                    let (mut a, mut w) = (0.0, 0.0);
                    for (j, g) in g.iter().enumerate() {
                        if let Some(x) = (i + j).checked_sub(12).and_then(|k| raw.get(k)) {
                            a += x * g;
                            w += g;
                        }
                    }
                    a / w
                })
                .collect();
            level(&mut s);
            s
        };
        let mut s = curve(&starts);
        if words.len() >= 20 {
            for (a, b) in s.iter_mut().zip(curve(&words)) {
                *a = (*a + 1.3 * b) / 1.64;
            }
        }
        // Cuanto más lejos, más claro tiene que estar.
        let at = |i: usize| (i as i32 * STEP - REACH) as f32;
        for (i, x) in s.iter_mut().enumerate() {
            *x -= (at(i) / 900.0).powi(2);
        }
        let top = (0..s.len()).max_by(|a, b| s[*a].total_cmp(&s[*b]))?;
        let second = s.iter().enumerate().filter(|(i, _)| i.abs_diff(top) > 15).map(|x| *x.1).fold(f32::MIN, f32::max);
        Some((at(top) as f64, s[top], s[top] - second))
    }
    /// Milisegundos que hay que sumar a la letra. Nada si no queda claro.
    pub fn offset(&self, lines: &[LyricLine]) -> Option<f64> {
        let n = self.feats.len();
        if n < 1200 {
            return None;
        }
        let (a, z, m) = self.best(lines, n)?;
        if z >= 2.4 && m >= 1.0 {
            return Some(a);
        }
        // Dudoso: vale si con media canción sale lo mismo.
        let (b, z2, _) = self.best(lines, n * 3 / 5)?;
        (z >= 1.9 && z2 >= 1.9 && (a - b).abs() <= 60.0).then_some(a)
    }
}

/// Corre toda la letra.
pub fn shift(lines: &mut [LyricLine], by: f64) {
    for l in lines.iter_mut().filter(|l| l.time > 0.0) {
        l.time = (l.time + by).max(0.0);
        l.end = l.end.map(|e| (e + by).max(0.0));
        for w in l.words.iter_mut().flatten() {
            w.t = (w.t + by).max(0.0);
        }
    }
}

/// Media 0 y desviación 1.
fn level(v: &mut [f32]) {
    let n = v.len().max(1) as f32;
    let mean = v.iter().sum::<f32>() / n;
    let dev = (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt().max(1e-9);
    v.iter_mut().for_each(|x| *x = (*x - mean) / dev);
}
fn fft(z: &mut [(f32, f32)], turns: &[(f32, f32)]) {
    let n = z.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if i < j {
            z.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (half, jump) = (len / 2, n / len);
        for c in z.chunks_exact_mut(len) {
            let (a, b) = c.split_at_mut(half);
            for k in 0..half {
                let (w, x) = (turns[k * jump], b[k]);
                let t = (x.0 * w.0 - x.1 * w.1, x.0 * w.1 + x.1 * w.0);
                let u = a[k];
                a[k] = (u.0 + t.0, u.1 + t.1);
                b[k] = (u.0 - t.0, u.1 - t.1);
            }
        }
        len *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Una "voz" que entra cada pocos segundos; la letra llega 400 ms antes.
    #[test]
    fn encuentra_la_voz() {
        let rate = 44100;
        let mut seed = 7u32;
        let mut t = 2.0f32;
        let mut starts = vec![];
        while t < 88.0 {
            starts.push(t);
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            t += 2.2 + (seed >> 16) as f32 / 65536.0 * 2.5;
        }
        let mut ear = Ear::new(rate, 2);
        for s in 0..90 {
            let pcm: Vec<f32> = (0..rate)
                .flat_map(|i| {
                    let x = s as f32 + i as f32 / rate as f32;
                    let on = starts.iter().any(|a| x >= *a && x < a + 1.4);
                    let v = (1..14).map(|h| (TAU * 220.0 * h as f32 * x).sin()).sum::<f32>() * if on { 0.05 } else { 0.001 };
                    [v, v]
                })
                .collect();
            ear.push(pcm.into_iter());
        }
        let mut l: Vec<LyricLine> = starts.iter().map(|s| LyricLine { time: (*s as f64 - 0.4) * 1000.0, text: "la la la".into(), ..Default::default() }).collect();
        let by = ear.offset(&l).unwrap_or_else(|| panic!("no lo encontró: {:?}", ear.best(&l, ear.feats.len())));
        assert!((by - 400.0).abs() < 60.0, "{by}");
        shift(&mut l, by);
        assert!(ear.offset(&l).unwrap().abs() < 60.0);
    }
}
