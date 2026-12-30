//! The envelope lining: security-tint patterns printed in one ink on the window stock.
//! Each account has its own pattern and ink. Rendered analytically (antialiased distance
//! functions) straight into device pixels, so it stays crisp at any scale and tiles forever.

use rune::Color;
use rune::color::srgb_encode;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pat {
    Weave,
    Hatch,
    Wave,
    Dots,
    Plus,
    Herring,
    Basket,
    Scale,
    Confetti,
}

fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85eb_ca6b) ^ (y as u32).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Coverage of a line of width `w` repeating every `period`, at signed coordinate `d`.
fn stripe(d: f32, period: f32, w: f32, aa: f32) -> f32 {
    let m = (d.rem_euclid(period) - period * 0.5).abs();
    ((w * 0.5 - m) / aa + 0.5).clamp(0.0, 1.0)
}

fn edge(d: f32, aa: f32) -> f32 {
    (d / aa + 0.5).clamp(0.0, 1.0)
}

const R2: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Ink coverage (0..1) of pattern `p` at point (x, y), in points. `aa` is one device pixel in points.
pub fn coverage(p: Pat, x: f32, y: f32, aa: f32) -> f32 {
    match p {
        Pat::Weave => {
            // plain weave on the bias: each thread dips under every other crossing
            let u = (x + y) * R2;
            let v = (x - y) * R2;
            let p = 6.0;
            let (iu, iv) = ((u / p).floor() as i32, (v / p).floor() as i32);
            let (lu, lv) = ((u.rem_euclid(p) - p * 0.5).abs(), (v.rem_euclid(p) - p * 0.5).abs());
            let over = (iu + iv) & 1 == 0;
            let gap = 1.55;
            let a = edge(0.38 - lu, aa) * if over { 1.0 } else { edge(lv - gap, aa) };
            let b = edge(0.38 - lv, aa) * if over { edge(lu - gap, aa) } else { 1.0 };
            a.max(b)
        }
        Pat::Hatch => {
            let u = (x + y) * R2;
            let v = (x - y) * R2;
            stripe(u, 5.5, 0.75, aa).max(stripe(v, 5.5, 0.75, aa))
        }
        Pat::Wave => {
            let k = std::f32::consts::TAU / 20.0;
            let a = 2.4;
            let yy = y + a * (x * k).sin();
            let slope = a * k * (x * k).cos();
            let norm = (1.0 + slope * slope).sqrt();
            let m = (yy.rem_euclid(5.0) - 2.5).abs() / norm;
            ((0.4 - m) / aa + 0.5).clamp(0.0, 1.0)
        }
        Pat::Dots => {
            let cell = 5.5;
            let j = (y / cell).floor();
            let xo = if (j as i32) & 1 == 0 { 0.0 } else { cell * 0.5 };
            let cx = ((x + xo) / cell).floor() * cell + cell * 0.5 - xo;
            let cy = j * cell + cell * 0.5;
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            edge(1.0 - d, aa)
        }
        Pat::Plus => {
            let cell = 8.0;
            let j = (y / cell).floor();
            let xo = if (j as i32) & 1 == 0 { 0.0 } else { cell * 0.5 };
            let dx = ((x + xo).rem_euclid(cell) - cell * 0.5).abs();
            let dy = (y.rem_euclid(cell) - cell * 0.5).abs();
            let arm = 2.1;
            let w = 0.4;
            let h = edge(arm - dx, aa).min(edge(w - dy, aa));
            let v = edge(arm - dy, aa).min(edge(w - dx, aa));
            h.max(v)
        }
        Pat::Herring => {
            let colw = 9.0;
            let c = (x / colw).floor() as i32;
            let lx = x.rem_euclid(colw);
            let dir = if c & 1 == 0 { 1.0 } else { -1.0 };
            let u = (y + dir * lx) * R2;
            let gap = edge(lx - 0.7, aa).min(edge(colw - 0.7 - lx, aa));
            stripe(u, 3.4, 0.8, aa) * gap
        }
        Pat::Basket => {
            let cell = 9.0;
            let cx = (x / cell).floor() as i32;
            let cy = (y / cell).floor() as i32;
            let lx = x.rem_euclid(cell);
            let ly = y.rem_euclid(cell);
            let inset = edge(lx - 0.9, aa).min(edge(cell - 0.9 - lx, aa)).min(edge(ly - 0.9, aa)).min(edge(cell - 0.9 - ly, aa));
            let s = if (cx + cy) & 1 == 0 { stripe(ly, cell / 3.0, 0.8, aa) } else { stripe(lx, cell / 3.0, 0.8, aa) };
            s * inset
        }
        Pat::Scale => {
            // seigaiha: overlapping concentric arcs, lower rows drawn over upper ones.
            let r = 9.0;
            let rows = r * 0.5;
            let j0 = (y / rows).floor() as i32;
            let mut out = 0.0;
            for j in (j0 - 1..=j0 + 2).rev() {
                let cy = j as f32 * rows + r;
                let xo = if j & 1 == 0 { 0.0 } else { r };
                let cx = ((x - xo) / (2.0 * r)).round() * 2.0 * r + xo;
                let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
                if d < r && y <= cy {
                    out = stripe(d + r / 6.0, r / 3.0, 0.75, aa);
                    break;
                }
            }
            out
        }
        Pat::Confetti => {
            let cell = 6.5;
            let ci = (x / cell).floor() as i32;
            let cj = (y / cell).floor() as i32;
            let mut out: f32 = 0.0;
            for dj in -1..=1 {
                for di in -1..=1 {
                    let (i, j) = (ci + di, cj + dj);
                    let ang = hash2(i, j) * std::f32::consts::PI;
                    let cx = (i as f32 + 0.25 + 0.5 * hash2(i + 91, j - 17)) * cell;
                    let cy = (j as f32 + 0.25 + 0.5 * hash2(i - 53, j + 29)) * cell;
                    let (s, c) = ang.sin_cos();
                    let (px, py) = (x - cx, y - cy);
                    let t = (px * c + py * s).clamp(-1.7, 1.7);
                    let d = ((px - t * c).powi(2) + (py - t * s).powi(2)).sqrt();
                    out = out.max(edge(0.42 - d, aa));
                }
            }
            out
        }
    }
}

pub struct Lining {
    pub pat: Pat,
    pub stock: Color,
    pub ink: Color,
    /// Ink fraction between the printed lines (the overall tint of the lining).
    pub tint: f32,
    /// Ink fraction on the printed lines.
    pub print: f32,
}

/// Renders `w × h` points at `scale` into straight-alpha sRGB bytes. `mask(x, y)` scales the
/// print strength (so the lining can quieten behind text) and returns it with a tint multiplier.
pub fn render(l: &Lining, w: f32, h: f32, scale: f32, mask: impl Fn(f32, f32) -> (f32, f32)) -> (u32, u32, Vec<u8>) {
    let pw = (w * scale).round() as u32;
    let ph = (h * scale).round() as u32;
    let aa = 1.0 / scale;
    let mut out = vec![0u8; (pw * ph * 4) as usize];
    for py in 0..ph {
        let y = (py as f32 + 0.5) / scale;
        for px in 0..pw {
            let x = (px as f32 + 0.5) / scale;
            let (m_print, m_tint) = mask(x, y);
            let cov = coverage(l.pat, x, y, aa);
            let t = (l.tint * m_tint + cov * l.print * m_print).clamp(0.0, 1.0);
            let c = l.stock.mix(l.ink, t);
            // paper tooth: a little luminance grain so flat areas never look digital
            let g = (hash2(px as i32, py as i32) - 0.5) * 0.006;
            let i = ((py * pw + px) * 4) as usize;
            out[i] = ((srgb_encode(c.r) + g).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out[i + 1] = ((srgb_encode(c.g) + g).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out[i + 2] = ((srgb_encode(c.b) + g).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out[i + 3] = 255;
        }
    }
    (pw, ph, out)
}
