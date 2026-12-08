//! Accent color from the artwork: the dominant hue, lightened for a dark island. Port of `ColorExtractor`.

pub const NEUTRAL: (u8, u8, u8) = (245, 245, 247);

fn to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (r, g, b) = (r / 255.0, g / 255.0, b / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d < 1e-9 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        (g - b) / d % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (if h < 0.0 { h + 360.0 } else { h }, s.min(1.0), l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h / 60.0 % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    (byte(r + m), byte(g + m), byte(b + m))
}

/// Saturation-weighted color around the dominant hue, lightened to L >= 0.55. Near-gray images give `NEUTRAL`.
pub fn dominant(bgra: &[u8], w: usize, h: usize) -> (u8, u8, u8) {
    const BUCKETS: usize = 24;
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return NEUTRAL;
    }
    let (mut weight, mut sr, mut sg, mut sb) = ([0.0; BUCKETS], [0.0; BUCKETS], [0.0; BUCKETS], [0.0; BUCKETS]);
    let step = (((w * h) as f64 / 4096.0).sqrt() as usize).max(1);
    let mut sampled = 0usize;
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = (y * w + x) * 4;
            if bgra[i + 3] < 128 {
                continue;
            }
            sampled += 1;
            let (b, g, r) = (bgra[i] as f64, bgra[i + 1] as f64, bgra[i + 2] as f64);
            let (hue, s, l) = to_hsl(r, g, b);
            if s < 0.2 || !(0.08..=0.95).contains(&l) {
                continue;
            }
            let k = (hue / 360.0 * BUCKETS as f64) as usize % BUCKETS;
            weight[k] += s;
            sr[k] += r * s;
            sg[k] += g * s;
            sb[k] += b * s;
        }
    }
    let total: f64 = weight.iter().sum();
    if sampled == 0 || total < sampled as f64 * 0.02 {
        return NEUTRAL;
    }
    let around = |k: usize| [(k + BUCKETS - 1) % BUCKETS, k, (k + 1) % BUCKETS];
    let best = (0..BUCKETS)
        .max_by(|a, b| {
            let sum = |k: usize| around(k).iter().map(|i| weight[*i]).sum::<f64>();
            sum(*a).total_cmp(&sum(*b))
        })
        .unwrap_or(0);
    let (mut wr, mut wg, mut wb, mut ws) = (0.0, 0.0, 0.0, 0.0);
    for k in around(best) {
        wr += sr[k];
        wg += sg[k];
        wb += sb[k];
        ws += weight[k];
    }
    let (hh, ss, ll) = to_hsl(wr / ws, wg / ws, wb / ws);
    from_hsl(hh, ss, ll.max(0.55))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BGRA buffer `width` wide, filled with `(r, g, b, count)` runs in order (C# `ColorExtractorTests.Image`).
    fn image(width: usize, fills: &[(u8, u8, u8, usize)]) -> (Vec<u8>, usize, usize) {
        let total: usize = fills.iter().map(|f| f.3).sum();
        assert_eq!(total % width, 0);
        let buf = fills.iter().flat_map(|&(r, g, b, n)| [b, g, r, 255].repeat(n)).collect();
        (buf, width, total / width)
    }

    fn near(expected: (u8, u8, u8), actual: (u8, u8, u8)) {
        let ok = |e: u8, a: u8| (e as i32 - a as i32).abs() <= 1;
        assert!(ok(expected.0, actual.0) && ok(expected.1, actual.1) && ok(expected.2, actual.2), "{expected:?} vs {actual:?}");
    }

    fn dom(img: (Vec<u8>, usize, usize)) -> (u8, u8, u8) {
        dominant(&img.0, img.1, img.2)
    }

    #[test]
    fn light_saturated_color_is_kept() {
        near((100, 180, 255), dom(image(10, &[(100, 180, 255, 100)])));
    }

    #[test]
    fn pure_red_is_lightened_to_l_055() {
        near((255, 26, 26), dom(image(10, &[(255, 0, 0, 100)])));
    }

    #[test]
    fn dark_navy_is_lightened_keeping_its_hue() {
        let c = dom(image(16, &[(0, 0, 128, 256)]));
        near((26, 26, 255), c);
        let (max, min) = (c.0.max(c.1).max(c.2) as f64, c.0.min(c.1).min(c.2) as f64);
        assert!((max + min) / 2.0 / 255.0 >= 0.55 - 0.005);
    }

    #[test]
    fn grayscale_image_gives_neutral_white() {
        let fills: Vec<_> = (0..10u8).map(|i| (i * 25, i * 25, i * 25, 10)).collect();
        assert_eq!(dom(image(10, &fills)), NEUTRAL);
        assert_eq!(dominant(&[], 0, 0), NEUTRAL);
    }

    #[test]
    fn saturated_pixels_win_over_a_gray_majority() {
        near((26, 255, 26), dom(image(10, &[(128, 128, 128, 80), (0, 200, 0, 20)])));
    }

    #[test]
    fn dominant_hue_wins_instead_of_a_muddy_blend() {
        let c = dom(image(10, &[(200, 30, 30, 60), (30, 30, 200, 40)]));
        assert!(c.0 > 200 && c.2 < 80, "expected red, got {c:?}");
    }
}
