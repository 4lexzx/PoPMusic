//! Desenfoque de carátulas: tres pasadas de media móvil (casi gaussiano).
//! Coste fijo por píxel sea cual sea el radio.

pub fn blur(px: &mut [i32], w: usize, h: usize, r: usize) {
    let mut line = vec![0i32; w.max(h)];
    for _ in 0..3 {
        for y in 0..h {
            pass(px, y * w, 1, w, r, &mut line);
        }
        for x in 0..w {
            pass(px, x, w, h, r, &mut line);
        }
    }
}
fn pass(px: &mut [i32], start: usize, step: usize, n: usize, r: usize, line: &mut [i32]) {
    let at = |px: &[i32], i: isize| px[start + i.clamp(0, n as isize - 1) as usize * step] as u32;
    let ch = |c: u32| [c >> 16 & 255, c >> 8 & 255, c & 255];
    let mut sum = [0u32; 3];
    let ri = r as isize;
    for i in -ri..=ri {
        for (s, c) in sum.iter_mut().zip(ch(at(px, i))) {
            *s += c;
        }
    }
    let k = 2 * r as u32 + 1;
    for i in 0..n as isize {
        let [a, b, c] = sum.map(|s| (s + k / 2) / k);
        line[i as usize] = (0xff00_0000 | a << 16 | b << 8 | c) as i32;
        let (add, sub) = (ch(at(px, i + ri + 1)), ch(at(px, i - ri)));
        for j in 0..3 {
            sum[j] = sum[j] + add[j] - sub[j];
        }
    }
    for i in 0..n {
        px[start + i * step] = line[i];
    }
}

#[test]
fn suaviza_sin_cambiar_el_tono() {
    let mut v = vec![0xff40_8020u32 as i32; 30 * 20];
    blur(&mut v, 30, 20, 4);
    assert!(v.iter().all(|p| *p as u32 == 0xff40_8020));
    v[30 * 10 + 15] = -1;
    blur(&mut v, 30, 20, 4);
    assert!(v[30 * 10 + 15] as u32 & 255 < 60 && v[30 * 10 + 18] as u32 & 255 > 32);
}
