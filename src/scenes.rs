//! Small landscapes, made by the computer: the pictures of the materials, and
//! the sky behind the weather.
use crate::gfx::Pix;

type Rgb = [f32; 3];
fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k.clamp(0., 1.))
}
fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}
/// Soft noise, from 0 to 1.
fn soft(x: f32, y: f32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let s = |t: f32| t * t * (3. - 2. * t);
    let (u, v) = (s(x - i), s(y - j));
    let (i, j) = (i as i32, j as i32);
    let row = |j| hash(i, j) + (hash(i + 1, j) - hash(i, j)) * u;
    row(j) + (row(j + 1) - row(j)) * v
}
fn cloud(x: f32, y: f32) -> f32 {
    (0..4).map(|o| { let k = (1 << o) as f32; soft(x * k, y * k) / k }).sum::<f32>() / 1.875
}
/// Where a ridge of hills stands at `x`, from the top.
fn ridge(x: f32, at: f32, high: f32, seed: f32, fine: f32) -> f32 {
    let n = |k: f32| soft(x * k + seed * 17., seed) - 0.5;
    at - high * (n(3.) * 1.3 + n(7.) * 0.6 + n(17.) * 0.28 * fine + n(41.) * 0.12 * fine)
}
/// A row of firs along a line; how high they reach over it.
fn firs(x: f32, many: f32, high: f32, seed: i32) -> f32 {
    let (i, f) = ((x * many).floor(), (x * many).fract());
    let t = hash(i as i32, seed);
    let up = 1. - (f - 0.5).abs() * 2.;
    let steps = (up * 5.).fract() * 0.16;
    if t < 0.25 { 0. } else { (up - steps).max(0.) * high * (0.45 + t * 0.55) }
}
fn paint(w: u32, h: u32, f: impl Fn(f32, f32) -> (Rgb, f32)) -> Pix {
    let px = (0..w * h).flat_map(|i| {
        // `x` in heights, so that hills keep their shape.
        let (c, a) = f(((i % w) as f32 + 0.5) / h as f32, ((i / w) as f32 + 0.5) / h as f32);
        let b = |v: f32| (v.clamp(0., 1.) * a * 255.).round() as u8;
        [b(c[2]), b(c[1]), b(c[0]), (a * 255.).round() as u8]
    }).collect();
    Pix { w, h, px }
}

/// The picture of a material: dusk at a lake, snow, a field, northern lights.
pub fn material(kind: usize, w: u32, h: u32) -> Pix {
    paint(w, h, |x, y| (land(kind, x, y), 1.))
}
fn land(kind: usize, x: f32, y: f32) -> Rgb {
    if kind == 4 {
        // Waves of colour, as on a wallpaper, for the clear glass.
        let wave = (x * 5. + (y * 3. + 0.6).sin() * 1.3).sin() * 0.5 + 0.5;
        let c = mix([0.16, 0.3, 0.95], [0.98, 0.42, 0.62], wave);
        return mix(c, [1., 0.78, 0.42], ((x * 3.1 - y * 2.2).sin() * 0.5 + 0.5).powi(3) * 0.8);
    }
    let sky = |y: f32| match kind {
        0 => mix([0.1, 0.27, 0.5], [0.95, 0.62, 0.5], ((y - 0.08) * 2.1).powi(2)),
        1 => mix([0.5, 0.68, 0.9], [0.88, 0.93, 0.98], y * 1.7),
        2 => mix([0.9, 0.55, 0.38], [1., 0.84, 0.56], y * 1.8),
        _ => mix([0.05, 0.06, 0.2], [0.1, 0.16, 0.36], y * 1.4),
    };
    let mut c = sky(y);
    let n = cloud(x * 2.2 + kind as f32 * 9., y * 7.);
    match kind {
        3 => {
            // Curtains of light, with stars where they are thin.
            let band = |at: f32, lean: f32| { let d = y - at - (x * 2.3 + lean).sin() * 0.11 - (soft(x * 9., lean) - 0.5) * 0.1; if d < 0. { (-d * d * 24.).exp() * (0.55 + 0.45 * soft(x * 30., 3.)) } else { (-d * d * 300.).exp() } };
            c = mix(c, [0.25, 0.95, 0.7], band(0.46, 0.4) * 0.75);
            c = mix(c, [0.6, 0.35, 0.9], band(0.3, 2.1) * 0.45);
            if hash((x * 90.) as i32, (y * 90.) as i32) > 0.992 && y < 0.5 {
                c = mix(c, [1., 1., 1.], 0.7);
            }
        }
        _ => c = mix(c, [[0.98, 0.66, 0.56], [1., 1., 1.], [1., 0.72, 0.56]][kind], ((n - 0.5) * 3.2).clamp(0., 0.6)),
    }
    if kind == 2 {
        let d = (x - 0.42).hypot(y - 0.42);
        c = mix(c, [1., 0.95, 0.75], if d < 0.055 { 1. } else { (-(d - 0.055) * 7.).exp() * 0.6 });
    }
    let hills: [[Rgb; 3]; 4] = [
        [[0.3, 0.42, 0.62], [0.16, 0.28, 0.46], [0.05, 0.12, 0.22]],
        [[0.72, 0.82, 0.93], [0.55, 0.68, 0.84], [0.17, 0.27, 0.4]],
        [[0.78, 0.5, 0.42], [0.58, 0.38, 0.32], [0.72, 0.48, 0.2]],
        [[0.13, 0.17, 0.36], [0.09, 0.13, 0.28], [0.03, 0.05, 0.13]],
    ];
    let level = if kind == 0 { 0.72 } else { 0.78 };
    // In the lake everything stands on its head, a little blurred.
    let (yy, wet) = if kind == 0 && y > level { (2. * level - y + (soft(x * 4., y * 60.) - 0.5) * 0.03, true) } else { (y, false) };
    if wet {
        c = sky(yy);
    }
    let far = ridge(x, 0.5, 0.26, kind as f32 + 1., 0.45);
    if yy > far {
        c = hills[kind][0];
        // Snow on the heights.
        if kind < 2 && yy < far + 0.1 + (soft(x * 24., 5.) - 0.5) * 0.1 {
            c = mix(c, [0.93, 0.95, 1.], if kind == 1 { 0.85 } else { 0.26 });
        }
        c = mix(c, sky(0.6), ((yy - far) * 2.).min(0.5));
    }
    if yy > ridge(x, 0.63, 0.13, kind as f32 + 5., 0.5) {
        c = mix(hills[kind][1], sky(0.55), ((yy - 0.6) * 1.6).clamp(0., 0.35));
    }
    if kind == 2 {
        if y > ridge(x, 0.8, 0.05, 3., 0.) {
            let ear = soft(x * 70., y * 9.);
            c = mix(hills[2][2], [1., 0.82, 0.45], ear * (1.25 - y) * 1.6);
        }
    } else {
        let foot = match kind { 0 => level + 0.005, _ => ridge(x, 0.84, 0.06, 8., 0.) };
        let tall = firs(x, 15., 0.34, kind as i32) * (1. - ((x - 0.35) * 1.15).abs()).clamp(0.25, 1.);
        let small = firs(x + 0.03, 27., 0.16, kind as i32 + 9);
        if yy > foot - tall.max(small) && (yy < foot || kind != 0 && y < foot) {
            c = hills[kind][2];
        } else if kind != 0 && y >= foot {
            c = if kind == 1 { mix([0.97, 0.98, 1.], [0.78, 0.86, 0.95], (y - foot) * 3.) } else { mix([0.16, 0.24, 0.46], [0.06, 0.1, 0.24], (y - foot) * 4.) };
        }
        // A house with its light on.
        if kind == 0 && (0.58..0.66).contains(&x) && yy > foot - 0.05 && yy < foot {
            c = if (x - 0.62).abs() < 0.022 && yy > foot - 0.034 { [1., 0.72, 0.32] } else { [0.09, 0.1, 0.15] };
        }
    }
    if wet {
        c = mix(c, [0.07, 0.17, 0.33], 0.34);
    }
    c
}

/// The sky for a kind of weather, clear at its edges so it lies in the glass.
pub fn sky(code: i64, day: bool, w: u32, h: u32) -> Pix {
    let wide = w as f32 / h as f32;
    let (top, low, lit): (Rgb, Rgb, Rgb) = match (day, code) {
        (true, 0..=2) => ([0.25, 0.5, 0.85], [0.75, 0.88, 1.], [1., 1., 1.]),
        (false, 0..=2) => ([0.2, 0.19, 0.42], [0.98, 0.66, 0.5], [0.92, 0.66, 0.72]),
        (true, _) => ([0.36, 0.45, 0.57], [0.66, 0.73, 0.8], [0.84, 0.88, 0.92]),
        _ => ([0.14, 0.17, 0.28], [0.36, 0.4, 0.52], [0.5, 0.54, 0.66]),
    };
    let much = match code { 0 => 0.66, 1 | 2 => 0.52, _ => 0.38 };
    paint(w, h, move |x, y| {
        let mut c = mix(top, low, (y * 1.25).powf(1.7));
        let (mx, my) = (wide * 0.84, 0.24);
        let d = (x - mx).hypot(y - my);
        if day && code <= 2 {
            c = mix(c, [1., 0.95, 0.75], if d < 0.1 { 1. } else { (-(d - 0.1) * 7.).exp() * 0.5 });
        } else if !day && code <= 2 {
            // A moon with a piece missing.
            let cut = (x - mx + 0.05).hypot(y - my + 0.025);
            if d < 0.085 && cut > 0.075 {
                c = [1., 0.96, 0.86];
            }
        }
        let n = cloud(x * 1.7 + 3., y * 4.2 + 2.);
        c = mix(c, lit, ((n - much) * 5.).clamp(0., 0.82) * (1.15 - y));
        match code {
            51..=67 | 80..=82 | 95..=99 if hash((x * 46. + y * 9.) as i32, (y * 7.) as i32) > 0.9 => c = mix(c, [0.8, 0.88, 1.], 0.28),
            71..=77 | 85 | 86 if hash((x * 50.) as i32, (y * 50.) as i32) > 0.975 => c = [1., 1., 1.],
            _ => {}
        }
        for (i, k) in [(0., 0.42f32), (1., 0.68)] {
            if y > ridge(x, 0.72 + i * 0.1, 0.2, 21. + i, 0.4) {
                c = mix(mix(low, top, 0.7), [0.08, 0.09, 0.17], k);
            }
        }
        let side = (x / 0.35).min((wide - x) / 0.35).clamp(0., 1.);
        let up = (y / 0.34).min((1. - y) / 0.3).clamp(0., 1.);
        let s = |k: f32| k * k * (3. - 2. * k);
        (c, s(side) * s(up))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skies_end_softly() {
        for (code, day) in [(0, true), (2, false), (61, true), (75, false), (95, true)] {
            let p = sky(code, day, 120, 48);
            assert!(p.px.chunks_exact(4).all(|q| q[0] <= q[3] && q[1] <= q[3] && q[2] <= q[3]));
            assert!(p.px[3] < 9 && p.px[(24 * 120 + 60) * 4 + 3] > 240);
        }
    }
}
