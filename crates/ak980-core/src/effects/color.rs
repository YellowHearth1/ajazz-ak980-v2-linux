//! Colours as the effects compute them: floats per channel, hues, mixing and named palettes.

pub type Rgbf = [f32; 3];

pub fn hsv(h: f32, s: f32, v: f32) -> Rgbf {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32 % 6;
    let f = h - h.floor();
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

pub fn mix(a: Rgbf, b: Rgbf, w: f32) -> Rgbf {
    [a[0] * (1.0 - w) + b[0] * w, a[1] * (1.0 - w) + b[1] * w, a[2] * (1.0 - w) + b[2] * w]
}

pub(super) fn scale(c: Rgbf, k: f32) -> Rgbf {
    [c[0] * k, c[1] * k, c[2] * k]
}

fn palette_stops(name: &str) -> Option<&'static [(f32, [u8; 3])]> {
    match name {
        "fire" => Some(&[
            (0.0, [0, 0, 0]),
            (0.3, [180, 10, 0]),
            (0.6, [255, 90, 0]),
            (0.85, [255, 190, 40]),
            (1.0, [255, 250, 210]),
        ]),
        "ice" => Some(&[
            (0.0, [0, 0, 0]),
            (0.35, [0, 40, 160]),
            (0.7, [40, 170, 255]),
            (1.0, [230, 250, 255]),
        ]),
        "amber" => Some(&[(0.0, [0, 0, 0]), (0.5, [200, 70, 0]), (1.0, [255, 190, 60])]),
        "toxic" => Some(&[
            (0.0, [0, 0, 0]),
            (0.4, [0, 120, 30]),
            (0.75, [120, 255, 0]),
            (1.0, [240, 255, 160]),
        ]),
        _ => None,
    }
}

/// A colour from a named palette; for "rainbow" the hue comes from `hue_x`.
pub fn palette(name: &str, v: f32, hue_x: Option<f32>) -> Rgbf {
    let v = v.clamp(0.0, 1.0);
    let Some(stops) = palette_stops(name) else { return hsv(hue_x.unwrap_or(v), 1.0, v) };
    let k = stops.iter().position(|(x, _)| *x >= v).unwrap_or(stops.len() - 1).max(1);
    let ((x0, c0), (x1, c1)) = (stops[k - 1], stops[k]);
    let w = if x1 > x0 { ((v - x0) / (x1 - x0)).clamp(0.0, 1.0) } else { 1.0 };
    let f = |c: [u8; 3]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0];
    mix(f(c0), f(c1), w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes() {
        assert_eq!(palette("fire", 0.0, None), [0.0, 0.0, 0.0]);
        let top = palette("fire", 1.0, None);
        assert!((top[0] - 1.0).abs() < 1e-6 && top[2] > 0.8);
        assert_eq!(hsv(0.0, 1.0, 1.0), [1.0, 0.0, 0.0]);
    }
}
