//! Blend modes by definition, to hold the backends against: the formulas of
//! <https://www.w3.org/TR/compositing-1/>, written from the text and with nothing of Vello in them.

/// Red, green, blue and alpha from 0 to 1, not premultiplied.
pub type Rgba = [f64; 4];
type Rgb = [f64; 3];

pub const MODES: [&str; 17] = [
    "normal",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "color-dodge",
    "color-burn",
    "hard-light",
    "soft-light",
    "difference",
    "exclusion",
    "hue",
    "saturation",
    "color",
    "luminosity",
    "plus-lighter",
];

fn each(b: Rgb, s: Rgb, f: impl Fn(f64, f64) -> f64) -> Rgb {
    [f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])]
}

fn hard_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 {
        b * 2.0 * s
    } else {
        let s = 2.0 * s - 1.0;
        b + s - b * s
    }
}

fn soft_light(b: f64, s: f64) -> f64 {
    if s <= 0.5 {
        return b - (1.0 - 2.0 * s) * b * (1.0 - b);
    }
    let d = if b <= 0.25 {
        ((16.0 * b - 12.0) * b + 4.0) * b
    } else {
        b.sqrt()
    };
    b + (2.0 * s - 1.0) * (d - b)
}

fn dodge(b: f64, s: f64) -> f64 {
    if b == 0.0 {
        0.0
    } else if s == 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

fn burn(b: f64, s: f64) -> f64 {
    if b == 1.0 {
        1.0
    } else if s == 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

fn lum(c: Rgb) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn sat(c: Rgb) -> f64 {
    c.iter().copied().fold(0.0, f64::max) - c.iter().copied().fold(1.0, f64::min)
}

fn clip_color(c: Rgb) -> Rgb {
    let l = lum(c);
    let n = c.iter().copied().fold(f64::INFINITY, f64::min);
    let x = c.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut c = c;
    if n < 0.0 {
        c = c.map(|v| l + (v - l) * l / (l - n));
    }
    if x > 1.0 {
        c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
    }
    c
}

fn set_lum(c: Rgb, l: f64) -> Rgb {
    let d = l - lum(c);
    clip_color(c.map(|v| v + d))
}

fn set_sat(c: Rgb, s: f64) -> Rgb {
    let low = c.iter().copied().fold(f64::INFINITY, f64::min);
    let range = sat(c);
    c.map(|v| {
        if range > 0.0 {
            (v - low) * s / range
        } else {
            0.0
        }
    })
}

/// `B(cb, cs)`.
fn mixed(mode: &str, b: Rgb, s: Rgb) -> Rgb {
    match mode {
        "normal" => s,
        "multiply" => each(b, s, |b, s| b * s),
        "screen" => each(b, s, |b, s| b + s - b * s),
        "overlay" => each(b, s, |b, s| hard_light(s, b)),
        "darken" => each(b, s, f64::min),
        "lighten" => each(b, s, f64::max),
        "color-dodge" => each(b, s, dodge),
        "color-burn" => each(b, s, burn),
        "hard-light" => each(b, s, hard_light),
        "soft-light" => each(b, s, soft_light),
        "difference" => each(b, s, |b, s| (b - s).abs()),
        "exclusion" => each(b, s, |b, s| b + s - 2.0 * b * s),
        "hue" => set_lum(set_sat(s, sat(b)), lum(b)),
        "saturation" => set_lum(set_sat(b, sat(s)), lum(b)),
        "color" => set_lum(s, lum(b)),
        "luminosity" => set_lum(b, lum(s)),
        other => panic!("{other}"),
    }
}

/// What `mode` makes of `source` over `backdrop`.
pub fn blend(mode: &str, backdrop: Rgba, source: Rgba) -> Rgba {
    let ([br, bg, bb, ab], [sr, sg, sb, a]) = (backdrop, source);
    let (b, s) = ([br, bg, bb], [sr, sg, sb]);
    // Premultiplied.
    let (color, alpha) = if mode == "plus-lighter" {
        let sum = each(b, s, |b, s| (ab * b + a * s).min(1.0));
        (sum, (ab + a).min(1.0))
    } else {
        let blended = mixed(mode, b, s);
        let own: Rgb = std::array::from_fn(|k| (1.0 - ab) * s[k] + ab * blended[k]);
        let put = std::array::from_fn(|k| a * own[k] + (1.0 - a) * ab * b[k]);
        (put, a + ab * (1.0 - a))
    };
    let [r, g, b] = color.map(|v| if alpha > 0.0 { v / alpha } else { 0.0 });
    [r, g, b, alpha]
}

/// Premultiplied, of 255, as pictures have it.
pub fn bytes([r, g, b, a]: Rgba) -> [f64; 4] {
    [r * a, g * a, b * a, a].map(|v| v * 255.0)
}

/// Of premultiplied bytes.
pub fn straight([r, g, b, a]: [u8; 4]) -> Rgba {
    let [r, g, b, a] = [r, g, b, a].map(f64::from);
    if a == 0.0 {
        return [0.0; 4];
    }
    [r / a, g / a, b / a, a / 255.0]
}
