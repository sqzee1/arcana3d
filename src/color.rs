//! Tons derivados de uma cor: rampa de sombra/luz e vizinhos de matiz.

use crate::texture::Rgba;

/// RGB (0..255) -> (matiz em graus, saturação 0..1, valor 0..1).
pub fn rgb_to_hsv(c: Rgba) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max < 1e-6 { 0.0 } else { d / max }, max)
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Rgba {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let q = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [q(r), q(g), q(b), 255]
}

/// Leva a matiz `h` em direção a `target` por no máximo `amount` graus.
fn hue_toward(h: f32, target: f32, amount: f32) -> f32 {
    let d = (target - h + 540.0).rem_euclid(360.0) - 180.0;
    h + d.clamp(-amount, amount)
}

pub const RAMP: usize = 9;

/// Rampa de 9 tons com a cor base no meio: à esquerda sombras (mais escuras,
/// mais saturadas, puxando para o azul), à direita luzes (mais claras, menos
/// saturadas, puxando para o amarelo) — o jeito clássico de sombrear pixel art.
pub fn ramp(base: Rgba) -> [Rgba; RAMP] {
    let (h, s, v) = rgb_to_hsv(base);
    let gray = s < 0.04;
    let mut out = [base; RAMP];
    for (i, slot) in out.iter_mut().enumerate() {
        let k = i as i32 - (RAMP as i32 / 2);
        if k == 0 {
            continue;
        }
        let a = k.abs() as f32;
        *slot = if k < 0 {
            let nv = v * (1.0 - 0.16 * a).max(0.06);
            let ns = if gray { s } else { (s + 0.07 * a).min(1.0) };
            hsv_to_rgb(if gray { h } else { hue_toward(h, 250.0, 8.0 * a) }, ns, nv)
        } else {
            let nv = v + (1.0 - v) * (0.24 * a).min(1.0);
            let ns = s * (1.0 - 0.17 * a).max(0.0);
            hsv_to_rgb(if gray { h } else { hue_toward(h, 55.0, 8.0 * a) }, ns, nv.max(v + 0.03 * a).min(1.0))
        };
    }
    out
}

/// Mesma luz e saturação, matiz girada: -45°, -30°, -15°, base, +15°, +30°, +45°.
pub fn neighbors(base: Rgba) -> [Rgba; 7] {
    let (h, s, v) = rgb_to_hsv(base);
    let mut out = [base; 7];
    for (i, slot) in out.iter_mut().enumerate() {
        let k = i as i32 - 3;
        if k != 0 {
            *slot = hsv_to_rgb(h + 15.0 * k as f32, s, v);
        }
    }
    out
}
