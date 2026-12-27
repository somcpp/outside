//! Paints the wallpaper: a mountain valley under the sky that is outside now.
use crate::sky::{Kind, Season};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look { pub alt: f32, pub rising: bool, pub moon: f32, pub kind: Kind, pub season: Season, /** Snow on the ground. */ pub snow: bool }

type V = [f32; 3];
fn hex(c: u32) -> V { [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0] }
fn mix(a: V, b: V, t: f32) -> V { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }
fn mul(a: V, k: f32) -> V { a.map(|v| v * k) }
fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn lum(a: V) -> f32 { 0.3 * a[0] + 0.59 * a[1] + 0.11 * a[2] }
fn smooth(a: f32, b: f32, x: f32) -> f32 { let t = ((x - a) / (b - a)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ s.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}
fn noise(x: f32, y: f32, s: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (ix as i32, iy as i32);
    let a = hash(i, j, s) + (hash(i + 1, j, s) - hash(i, j, s)) * fx;
    let b = hash(i, j + 1, s) + (hash(i + 1, j + 1, s) - hash(i, j + 1, s)) * fx;
    a + (b - a) * fy
}
fn fbm(mut x: f32, mut y: f32, oct: u32, s: u32) -> f32 {
    let (mut v, mut a) = (0.0, 0.5);
    for i in 0..oct { v += a * noise(x, y, s + i); a *= 0.5; x = x * 2.03 + 3.1; y = y * 2.03 + 1.7; }
    v
}
/// Noise with sharp crests, for mountain faces and ridgelines.
fn ridged(mut x: f32, mut y: f32, oct: u32, s: u32) -> f32 {
    let (mut v, mut a) = (0.0, 0.5);
    for i in 0..oct { v += a * (1.0 - (noise(x, y, s + i) * 2.0 - 1.0).abs()); a *= 0.5; x = x * 2.1 + 5.3; y = y * 2.1 + 2.9; }
    v
}

/// Sky colours (top, middle, horizon) by sun height.
const SKY: [(f32, [u32; 3]); 7] = [
    (-14.0, [0x060a1e, 0x0f1a40, 0x2a3a6c]),
    (-8.0, [0x0c1434, 0x283062, 0x6a5a8c]),
    (-3.0, [0x1e2a5c, 0x6a4e8a, 0xf09a78]),
    (2.0, [0x3a5a98, 0xc88a98, 0xffc48c]),
    (8.0, [0x4a82c0, 0xa4c0dc, 0xffe4c4]),
    (20.0, [0x3a7cc4, 0x86b8e2, 0xd8ebf6]),
    (60.0, [0x2f74c2, 0x74aee2, 0xcfe6f6]),
];
fn sky_colours(alt: f32) -> [V; 3] {
    let i = SKY.iter().rposition(|k| k.0 <= alt).unwrap_or(0).min(SKY.len() - 2);
    let t = smooth(SKY[i].0, SKY[i + 1].0, alt);
    [0, 1, 2].map(|c| mix(hex(SKY[i].1[c]), hex(SKY[i + 1].1[c]), t))
}

struct Layer { top: Vec<f32>, depth: f32, rock: f32, seed: u32 }

/// Bottom-up 24-bit rows, ready for a BMP file.
pub fn paint(w: usize, h: usize, l: &Look) -> Vec<u8> {
    let (wf, hf) = (w as f32, h as f32);
    let day = smooth(-9.0, 9.0, l.alt);
    let cover = match l.kind { Kind::Clear => 0.12, Kind::Cloudy => 0.62, Kind::Fog => 0.7, Kind::Rain => 0.9, Kind::Storm => 1.0, Kind::Snow => 0.72 };
    let grey = match l.kind { Kind::Clear => 0.0, Kind::Cloudy => 0.35, Kind::Snow => 0.35, _ => 0.7 };
    let mut sky = sky_colours(l.alt);
    for c in &mut sky {
        let g = lum(*c) * if l.kind == Kind::Storm { 0.6 } else { 0.92 };
        *c = mix(*c, [g * 0.92, g, g * 1.10], grey);
    }
    let haze = mix(sky[2], sky[1], 0.25);
    let ambient = add(mul(mix(sky[1], [0.8, 0.85, 1.0], 0.35), 0.22 + 0.78 * day), [0.012, 0.018, 0.045]);
    // Low sun lights the slopes warmly; at night the moon does, coldly.
    let moonlit = (0.5 - (l.moon - 0.5).abs()) * 2.0 * (1.0 - day) * (1.0 - cover * 0.7);
    let warm = smooth(-6.0, 3.0, l.alt) * (1.0 - smooth(12.0, 28.0, l.alt));
    let light = mul(add(mul(mix([1.0, 0.97, 0.9], [1.0, 0.62, 0.42], warm), smooth(-5.0, 6.0, l.alt) * 0.85), mul([0.55, 0.68, 1.0], moonlit * 0.55)), 1.0 - grey * 0.75);

    let ridge = |base: f32, amp: f32, freq: f32, seed: u32| -> Vec<f32> {
        (0..w).map(|x| { let u = x as f32 / hf; hf * (base - amp * (ridged(u * freq + seed as f32 * 7.7, 0.0, 6, seed) - 0.55) * 1.7) }).collect()
    };
    let layers = [
        Layer { top: ridge(0.60, 0.30, 1.35, 11), depth: 0.72, rock: 1.0, seed: 101 },
        Layer { top: ridge(0.665, 0.22, 1.9, 27), depth: 0.45, rock: 1.0, seed: 131 },
        Layer { top: ridge(0.735, 0.12, 2.4, 35), depth: 0.27, rock: 0.35, seed: 161 },
    ];
    let hill = |x: f32, k: f32, s: u32| hf * (k + 0.035 * (fbm(x / hf * 1.3, 0.0, 3, s) - 0.45) * 2.0);
    let (ground, needle) = match (l.snow, l.season) {
        (true, _) => (hex(0xeaf1ff), hex(0x24384a)),
        (_, Season::Autumn) => (hex(0x8a6a3c), hex(0x7a4526)),
        (_, Season::Spring) => (hex(0x6f9a52), hex(0x2f5a3c)),
        (_, Season::Summer) => (hex(0x5a8a46), hex(0x24503a)),
        _ => (hex(0x77805c), hex(0x2c4438)),
    };
    let rock = hex(0x4a5468);

    // The sun rises on the left and sets on the right; the moon keeps to the upper right.
    let sun_x = if l.rising { 0.24 } else { 0.76 } * wf;
    let sun_y = hf * (0.60 - l.alt.clamp(-8.0, 24.0) * 0.019);
    let (mx, my, mr) = (wf * 0.735, hf * 0.19, hf * 0.034);
    let night = 1.0 - smooth(-10.0, -1.0, l.alt);
    let seen = 1.0 - smooth(0.35, 0.85, cover);

    let mut img = vec![[0f32; 3]; w * h];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 4);
    let rows = h.div_ceil(threads);
    std::thread::scope(|sc| {
        for (part, chunk) in img.chunks_mut(rows * w).enumerate() {
            let (layers, sky) = (&layers, &sky);
            sc.spawn(move || for (i, out) in chunk.iter_mut().enumerate() {
                let (x, y) = (i % w, i / w + part * rows);
                let (xf, yf) = (x as f32, y as f32);
                let (u, v) = (xf / hf, yf / hf);
                let t = v / 0.66;
                let mut c = if t < 0.55 { mix(sky[0], sky[1], smooth(0.0, 0.55, t)) } else { mix(sky[1], sky[2], smooth(0.55, 1.0, t)) };
                if v < 0.75 {
                    if night > 0.0 && seen > 0.0 {
                        // Milky Way, then stars, denser along it.
                        let band = (-((u * 0.55 + v - 0.72) * 4.2).powi(2)).exp() * smooth(0.35, 0.75, fbm(u * 3.0, v * 3.0, 4, 71));
                        c = add(c, mul([0.10, 0.11, 0.19], band * night * seen * 0.75));
                        let cell = hf / 90.0;
                        let (ci, cj) = ((xf / cell) as i32, (yf / cell) as i32);
                        let p = hash(ci, cj, 5);
                        if p > 0.80 - band * 0.25 {
                            let (sx, sy) = ((ci as f32 + 0.2 + 0.6 * hash(ci, cj, 6)) * cell, (cj as f32 + 0.2 + 0.6 * hash(ci, cj, 7)) * cell);
                            let b = hash(ci, cj, 8).powi(5);
                            let r = hf / 1080.0 * (0.65 + 1.0 * b);
                            let d2 = (xf - sx).powi(2) + (yf - sy).powi(2);
                            let tint = mix([0.75, 0.85, 1.0], [1.0, 0.88, 0.72], hash(ci, cj, 9));
                            c = add(c, mul(tint, (-d2 / (r * r)).exp() * (0.25 + 0.9 * b) * night * seen * (1.0 - smooth(0.40, 0.66, v))));
                        }
                    }
                    // Moon with its true phase.
                    if night > 0.0 {
                        let (dx, dy) = ((xf - mx) / mr, (yf - my) / mr);
                        let d = dx.hypot(dy);
                        let full = (0.5 - (l.moon - 0.5).abs()) * 2.0;
                        let veil = 1.0 - 0.75 * smooth(0.4, 1.0, cover);
                        c = add(c, mul([0.62, 0.70, 0.95], (0.20 * (-d * 0.55).exp() + 0.05 * (-d * 0.13).exp()) * full * night * veil));
                        if d < 1.05 {
                            let limb = (1.0 - dy * dy).max(0.0).sqrt();
                            let k = (l.moon * std::f32::consts::TAU).cos() * limb;
                            let lit = if l.moon < 0.5 { smooth(-0.06, 0.06, dx - k) } else { smooth(-0.06, 0.06, -dx - k) };
                            let seas = 0.80 + 0.28 * fbm(dx * 1.7 + 4.0, dy * 1.7, 4, 55);
                            let face = mul([1.0, 0.97, 0.90], seas);
                            c = mix(c, face, (1.0 - smooth(0.96, 1.04, d)) * night * veil * (0.03 + 0.97 * lit));
                        }
                    }
                    if l.alt > -9.0 {
                        let d = (xf - sun_x).hypot(yf - sun_y) / hf;
                        let k = smooth(-9.0, 0.0, l.alt) * (1.0 - cover * 0.85);
                        let col = mix([1.0, 0.94, 0.82], [1.0, 0.58, 0.34], 1.0 - smooth(0.0, 14.0, l.alt));
                        c = add(c, mul(col, k * (0.50 * (-d * 5.0).exp() + 1.2 * (1.0 - smooth(0.022, 0.030, d)) * smooth(-2.0, 0.0, l.alt))));
                    }
                    // Clouds, lit from below when the sun is low.
                    let n = fbm(u * 1.5 + 9.0, v * 4.6, 6, 201) * 0.75 + fbm(u * 0.7, v * 2.0 + 4.0, 3, 231) * 0.25;
                    let edge = 0.62 - 0.36 * cover;
                    let m = smooth(edge, edge + 0.24, n) * (0.55 + 0.4 * cover) * (1.0 - 0.6 * smooth(0.45, 0.70, v));
                    let base = mix(mul(sky[1], 0.72), mix(sky[2], [1.0; 3], 0.35 * day), smooth(edge + 0.05, edge + 0.42, n + 0.12 * (1.0 - v)));
                    let glow = mul([1.0, 0.45, 0.32], warm * (1.0 - grey) * 0.35 * smooth(0.12, 0.5, v));
                    c = mix(c, add(mul(base, if l.kind == Kind::Storm { 0.72 } else { 1.0 }), glow), m);
                }
                // Mountains, far to near, sinking into haze.
                for q in layers.iter() {
                    let top = q.top[x];
                    let k = (yf - top + 0.5).clamp(0.0, 1.0);
                    if k <= 0.0 { continue }
                    let down = (yf - top) / hf;
                    let f = 7.0 + 4.0 * (1.0 - q.depth);
                    let warp = fbm(u * f, v * f, 3, q.seed) * 0.8;
                    let here = ridged(u * f + warp, v * f * 0.62, 5, q.seed + 9);
                    let side = ridged(u * f + warp + 0.10, v * f * 0.62 - 0.03, 5, q.seed + 9);
                    let slope = q.top[(x + w / 160).min(w - 1)] - q.top[x.saturating_sub(w / 160)];
                    // Lit from the right in the evening and by the moon, from the left at sunrise.
                    let dir = if l.rising && l.alt > -6.0 { -1.0 } else { 1.0 };
                    let face = (0.5 + dir * ((here - side) * 5.5 + slope / hf * 9.0)).clamp(0.0, 1.0);
                    let snowy = if l.snow { 0.96 - 0.5 * smooth(0.10, 0.34, down) } else { 0.85 * (1.0 - smooth(0.05, 0.13, down + (here - 0.5) * 0.12)) } * q.rock.max(if l.snow { 0.55 } else { 0.0 });
                    let bare = smooth(0.30, 0.52, here + 0.28 * snowy);
                    let below = mix(rock, mul(ground, 0.62), if l.snow { 0.0 } else { (1.0 - q.rock * 0.6) * smooth(0.02, 0.15, down) });
                    let skin = mix(below, hex(0xf2f6ff), snowy * bare);
                    let lit = add(mul(ambient, 0.72 + 0.2 * here), mul(light, face * face));
                    let mut m = [skin[0] * lit[0], skin[1] * lit[1], skin[2] * lit[2]];
                    let foggy = match l.kind { Kind::Fog => 0.42, Kind::Rain | Kind::Storm | Kind::Snow => 0.16, _ => 0.0 };
                    m = mix(m, haze, (q.depth * 0.62 + foggy + 0.5 * smooth(0.02, 0.30, down)).min(0.93));
                    c = mix(c, m, k);
                }
                *out = c;
            });
        }
    });

    // Foreground, painted back to front: two forest hills, then the clearing.
    let shade = |c: V, k: f32| -> V { let a = add(ambient, mul(light, k)); [c[0] * a[0], c[1] * a[1], c[2] * a[2]] };
    let s = hf / 1080.0;
    let veil = if l.kind == Kind::Fog { 0.30 } else { 0.0 };
    for (row, (base, size, count, fade)) in [(0.775, 62.0, 190, 0.40), (0.815, 96.0, 120, 0.20), (0.87, 165.0, 54, 0.05)].into_iter().enumerate() {
        let seed = 300 + row as u32 * 17;
        let fade = (fade + veil * (1.0 - row as f32 * 0.25)) as f32;
        for x in 0..w {
            let y0 = hill(x as f32, base, seed);
            for y in (y0 as usize).min(h)..h {
                let d = (y as f32 - y0) / hf;
                let soft = fbm(x as f32 / hf * 2.2, y as f32 / hf * 7.0, 4, seed + 5);
                let c = mix(shade(ground, 0.18 + 0.55 * soft), mul(shade(ground, 0.05), 0.8), smooth(0.03, 0.35, d) * 0.45);
                let k = (y as f32 - y0).clamp(0.0, 1.0);
                img[y * w + x] = mix(img[y * w + x], mix(c, haze, fade), k);
            }
        }
        let mut trees: Vec<(f32, f32, f32)> = (0..count).filter_map(|i| {
            let r = |k| hash(i, k, seed);
            let x = (i as f32 + r(1)) / count as f32 * wf;
            // Thin out the middle so the valley stays open, and leave room for the cabin.
            let mid = (x / wf - 0.52).abs();
            if row == 2 && (mid < 0.27 || r(2) < 0.18) || row == 1 && mid < 0.10 + 0.08 * r(2) { return None }
            Some((x, hill(x, base, seed) + (4.0 + 26.0 * r(3) * (row as f32 + 0.4)) * s, size * s * (0.6 + 0.75 * r(4))))
        }).collect();
        trees.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (n, (tx, ty, th)) in trees.into_iter().enumerate() {
            let tiers = 5.0 + (hash(n as i32, 9, seed) * 3.0).floor();
            for y in ((ty - th).max(0.0) as usize)..(ty as usize).min(h) {
                let v = (y as f32 - (ty - th)) / th;
                let f = (v * tiers).fract();
                let rough = 0.75 + 0.5 * noise(y as f32 / (1.6 * s), n as f32, seed + 3);
                let half = if v > 0.93 { 0.022 * th } else { th * 0.23 * (v + 0.05) * (0.52 + 0.48 * f) * rough };
                for x in ((tx - half - 1.0).max(0.0) as usize)..((tx + half + 2.0).max(0.0) as usize).min(w) {
                    let dx = x as f32 - tx;
                    let k = (half - dx.abs() + 0.5).clamp(0.0, 1.0);
                    if k <= 0.0 { continue }
                    let side = 0.5 + 0.5 * dx / half.max(1.0);
                    let grain = noise(x as f32 / (2.2 * s), y as f32 / (2.2 * s), seed + 4);
                    let mut skin = mul(needle, 0.55 + 0.5 * grain);
                    if l.snow { skin = mix(skin, hex(0xf0f5ff), smooth(0.35, 0.80, (1.0 - f) * 0.75 + 0.45 * grain - 0.10) * 0.88) }
                    let c = mix(shade(skin, 0.10 + 0.45 * side), haze, fade * 0.9);
                    let p = &mut img[y * w + x];
                    *p = mix(*p, c, k);
                }
            }
        }
    }
    cabin(&mut img, w, h, l, &shade, |x| hill(x, 0.87, 334), 1.0 - smooth(-4.0, 7.0, l.alt).min(1.0 - grey * 0.6));

    // Fine dither hides banding in the smooth sky.
    let stride = (w * 3).div_ceil(4) * 4;
    let mut out = vec![0u8; stride * h];
    for y in 0..h {
        let row = &mut out[(h - 1 - y) * stride..];
        for x in 0..w {
            let n = (hash(x as i32, y as i32, 1) + hash(x as i32, y as i32, 2) - 1.0) * 1.1;
            let c = img[y * w + x];
            for k in 0..3 {
                let v = c[2 - k].max(0.0);
                let v = if v > 0.8 { 0.8 + 0.2 * (1.0 - (-(v - 0.8) / 0.2).exp()) } else { v }; // roll highlights off
                row[x * 3 + k] = (v * 255.0 + n).clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// A small cabin whose windows light up as it gets dark.
fn cabin(img: &mut [V], w: usize, h: usize, l: &Look, shade: &dyn Fn(V, f32) -> V, ground: impl Fn(f32) -> f32, lamp: f32) {
    let s = h as f32 / 1080.0;
    let cx = w as f32 * 0.355;
    let gy = ground(cx) + 34.0 * s;
    let mut put = |x: f32, y: f32, c: V, k: f32, plus: bool| {
        if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 || k <= 0.0 { return }
        let p = &mut img[y as usize * w + x as usize];
        *p = if plus { add(*p, mul(c, k)) } else { mix(*p, c, k.min(1.0)) };
    };
    let (hw, wall, roof, eave) = (58.0 * s, 46.0 * s, 46.0 * s, 14.0 * s);
    let (x0, x1) = ((cx - 130.0 * s) as i32, (cx + 130.0 * s) as i32);
    // Light spilling over the ground.
    if lamp > 0.0 {
        for y in (gy - 20.0 * s) as i32..(gy + 120.0 * s) as i32 {
            for x in (cx - 260.0 * s) as i32..(cx + 260.0 * s) as i32 {
                let d = ((x as f32 - cx) / (150.0 * s)).powi(2) + ((y as f32 - gy - 8.0 * s) / (42.0 * s)).powi(2);
                put(x as f32, y as f32, [1.0, 0.56, 0.22], 0.42 * lamp * (-d * 1.6).exp() * smooth(gy - 14.0 * s, gy + 6.0 * s, y as f32), true);
            }
        }
    }
    // Chimney.
    for y in (gy - wall - roof - 8.0 * s) as i32..(gy - wall - 10.0 * s) as i32 {
        for x in (cx + 22.0 * s) as i32..(cx + 36.0 * s) as i32 {
            let cap = l.snow && (y as f32) < gy - wall - roof - 3.0 * s;
            put(x as f32, y as f32, shade(if cap { [0.95, 0.97, 1.0] } else { [0.34, 0.27, 0.25] }, 0.3), 1.0, false);
        }
    }
    for y in (gy - wall - roof - 9.0 * s) as i32..gy as i32 {
        for x in x0..x1 {
            let (dx, up) = ((x as f32 - cx).abs(), gy - y as f32);
            if up <= wall {
                let k = hw - dx;
                let log = 0.75 + 0.35 * ((up / (7.0 * s)).fract() - 0.5).abs() * 2.0;
                put(x as f32, y as f32, shade(mul([0.42, 0.27, 0.18], log), 0.25), k, false);
                // Two windows and a door.
                let wx = (dx - 33.0 * s).abs() / (11.0 * s);
                let wy = (up - 26.0 * s).abs() / (10.0 * s);
                if wx < 1.0 && wy < 1.0 {
                    let bar = (dx - 33.0 * s).abs() < 1.0 * s || (up - 26.0 * s).abs() < 1.0 * s || wx > 0.86 || wy > 0.84;
                    let glass = mix(shade([0.30, 0.38, 0.48], 0.4), [1.0, 0.74, 0.36], lamp);
                    put(x as f32, y as f32, if bar { shade([0.20, 0.13, 0.09], 0.2) } else { glass }, 1.0, false);
                }
                if dx < 9.0 * s && up < 32.0 * s { put(x as f32, y as f32, shade([0.26, 0.15, 0.10], 0.2), 1.0, false) }
            }
            // Pitched roof with a soft slab of snow on it.
            let line = wall + roof * (1.0 - dx / (hw + eave));
            let thick = if l.snow { 13.0 * s } else { 5.0 * s };
            if dx < hw + eave && up <= line + thick * 0.45 && up > line - thick * 0.75 {
                let c = if l.snow { [0.95, 0.97, 1.0] } else { [0.26, 0.20, 0.20] };
                put(x as f32, y as f32, shade(c, 0.45), (line + thick * 0.45 - up).min(1.0), false);
            } else if dx < hw && up > wall && up < line {
                put(x as f32, y as f32, shade([0.36, 0.23, 0.16], 0.2), 1.0, false);
            }
        }
    }
    if lamp > 0.0 {
        for y in (gy - 110.0 * s) as i32..(gy + 40.0 * s) as i32 {
            for x in x0..x1 {
                let d = |c: f32| ((x as f32 - c).powi(2) + (y as f32 - gy + 26.0 * s).powi(2)) / (38.0 * s).powi(2);
                put(x as f32, y as f32, [1.0, 0.58, 0.24], 0.26 * lamp * ((-d(cx - 33.0 * s)).exp() + (-d(cx + 33.0 * s)).exp()), true);
            }
        }
    }
    // Smoke leaning gently away.
    for y in ((gy - 260.0 * s).max(0.0)) as i32..(gy - wall - roof - 8.0 * s) as i32 {
        let up = (gy - wall - roof - 8.0 * s - y as f32) / (150.0 * s);
        let mid = cx + 29.0 * s + (up * 34.0 + (up * 7.0).sin() * 7.0 * up) * s;
        let half = (5.0 + 20.0 * up) * s;
        for x in (mid - half * 2.0) as i32..(mid + half * 2.0) as i32 {
            let d = (x as f32 - mid) / half;
            let k = (-d * d).exp() * 0.30 * (1.0 - up).max(0.0) * (0.5 + fbm(x as f32 / (16.0 * s), y as f32 / (20.0 * s), 3, 77));
            put(x as f32, y as f32, shade([0.95, 0.96, 1.0], 0.5), k, false);
        }
    }
}

/// A complete .bmp file.
pub fn bmp(w: usize, h: usize, l: &Look) -> Vec<u8> {
    let px = paint(w, h, l);
    let mut f = b"BM".to_vec();
    for v in [54 + px.len() as u32, 0, 54, 40, w as u32, h as u32, 1 | 24 << 16, 0, px.len() as u32, 3780, 3780, 0, 0] { f.extend_from_slice(&v.to_le_bytes()) }
    f.extend(px);
    f
}
