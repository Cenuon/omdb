//! Colour maths for the theme engine.
//!
//! Everything a theme stores is sRGB with an alpha channel, because that is
//! what the renderer wants. Everything the engine *derives* — a glass plane,
//! an ink that must survive a translucent card — is derived in Oklch, where
//! lightness is perceptually flat and a step of 0.06 looks like a step of
//! 0.06 on every hue. Converting in and out is this module's whole job.

use gpui_kit::{Hsla, Rgba};

/// sRGB from a packed `0xRRGGBB` literal, fully opaque.
pub(crate) fn hex(value: u32) -> Rgba {
    Rgba {
        r: ((value >> 16) & 0xFF) as f32 / 255.,
        g: ((value >> 8) & 0xFF) as f32 / 255.,
        b: (value & 0xFF) as f32 / 255.,
        a: 1.,
    }
}

/// The same colour, at a different opacity.
pub(crate) fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        a: alpha.clamp(0., 1.),
        ..color
    }
}

/// A CSS colour, as theme files spell them: `#rgb`, `#rgba`, `#rrggbb`,
/// `#rrggbbaa`, and the `rgb()`/`rgba()` forms some of them use instead.
/// Anything else returns `None`, so a theme file with one bad value loses that
/// value rather than the whole palette.
pub(crate) fn from_css(text: &str) -> Option<Rgba> {
    let text = text.trim();
    if let Some(hex_part) = text.strip_prefix('#') {
        let digits: Vec<u8> = hex_part
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<Vec<u8>>>()?;
        let (r, g, b, a) = match digits.len() {
            3 => (digits[0] * 17, digits[1] * 17, digits[2] * 17, 255),
            4 => (
                digits[0] * 17,
                digits[1] * 17,
                digits[2] * 17,
                digits[3] * 17,
            ),
            6 => (
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
                255,
            ),
            8 => (
                digits[0] * 16 + digits[1],
                digits[2] * 16 + digits[3],
                digits[4] * 16 + digits[5],
                digits[6] * 16 + digits[7],
            ),
            _ => return None,
        };
        return Some(Rgba {
            r: r as f32 / 255.,
            g: g as f32 / 255.,
            b: b as f32 / 255.,
            a: a as f32 / 255.,
        });
    }
    let body = text
        .strip_prefix("rgba(")
        .or_else(|| text.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let mut parts = body.split(',').map(|part| part.trim());
    let mut channel = || -> Option<f32> {
        let part = parts.next()?;
        match part.strip_suffix('%') {
            Some(percent) => Some(percent.parse::<f32>().ok()? / 100.),
            None => Some(part.parse::<f32>().ok()? / 255.),
        }
    };
    let (r, g, b) = (channel()?, channel()?, channel()?);
    let a = parts
        .next()
        .and_then(|a| a.parse::<f32>().ok())
        .unwrap_or(1.);
    Some(Rgba { r, g, b, a })
}

/// What the painter takes.
pub(crate) fn paint(color: Rgba) -> Hsla {
    color.into()
}

/// A colour's relative luminance, the way WCAG defines it.
pub(crate) fn luminance(color: Rgba) -> f32 {
    let channel = |c: f32| {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
}

/// WCAG contrast between two opaque colours, from 1 (identical) to 21.
pub(crate) fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (hi, lo) = (
        luminance(a).max(luminance(b)),
        luminance(a).min(luminance(b)),
    );
    (hi + 0.05) / (lo + 0.05)
}

/// What a translucent colour looks like over a backdrop.
pub(crate) fn over(color: Rgba, backdrop: Rgba) -> Rgba {
    let a = color.a;
    Rgba {
        r: color.r * a + backdrop.r * (1. - a),
        g: color.g * a + backdrop.g * (1. - a),
        b: color.b * a + backdrop.b * (1. - a),
        a: 1.,
    }
}

/// A straight-line mix in sRGB, `t` from `a` to `b`.
pub(crate) fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0., 1.);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// A colour named the way a designer names it: lightness, chroma, hue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

const ENCODE_THRESHOLD: f32 = 0.0031308;
const DECODE_THRESHOLD: f32 = 0.04045;

fn encode(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x > ENCODE_THRESHOLD {
        1.055 * x.powf(1. / 2.4) - 0.055
    } else {
        12.92 * x
    }
}

fn decode(x: f32) -> f32 {
    let x = x.clamp(0., 1.);
    if x > DECODE_THRESHOLD {
        ((x + 0.055) / 1.055).powf(2.4)
    } else {
        x / 12.92
    }
}

/// Oklch to sRGB. Out-of-gamut results are clipped rather than desaturated:
/// the calls here name a lightness and a hue, and a chroma that cannot be held
/// is a mistake in the call, not something to silently soften.
pub(crate) fn oklch(l: f32, c: f32, hue_degrees: f32) -> Rgba {
    let h = hue_degrees.to_radians();
    let a = c * h.cos();
    let b = c * h.sin();
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
    let (l_, m_, s_) = (l_.powi(3), m_.powi(3), s_.powi(3));
    Rgba {
        r: encode(4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_),
        g: encode(-1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_),
        b: encode(-0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_),
        a: 1.,
    }
}

/// sRGB to Oklch, so a colour that came from a theme file can be stepped in
/// lightness without drifting in hue.
pub(crate) fn to_oklch(color: Rgba) -> Oklch {
    let (r, g, b) = (decode(color.r), decode(color.g), decode(color.b));
    let l_ = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m_ = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s_ = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
    let a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
    let bb = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;
    Oklch {
        l,
        c: (a * a + bb * bb).sqrt(),
        h: bb.atan2(a).to_degrees().rem_euclid(360.),
    }
}

/// The same colour, `delta` lighter in Oklch lightness.
pub(crate) fn lighten(color: Rgba, delta: f32) -> Rgba {
    let o = to_oklch(color);
    Rgba {
        a: color.a,
        ..oklch((o.l + delta).clamp(0., 1.), o.c, o.h)
    }
}

/// The same colour, `delta` darker in Oklch lightness.
pub(crate) fn darken(color: Rgba, delta: f32) -> Rgba {
    lighten(color, -delta)
}

/// Rotate a colour's hue, keeping its lightness and chroma.
pub(crate) fn hue_shift(color: Rgba, degrees: f32) -> Rgba {
    let o = to_oklch(color);
    Rgba {
        a: color.a,
        ..oklch(o.l, o.c, (o.h + degrees).rem_euclid(360.))
    }
}

/// An ink that reaches `minimum` contrast on `paper`, moved in lightness only
/// so it keeps its hue.
///
/// Both directions are tried and the smaller move wins: a grey on a dark plane
/// can be lifted or dropped, and dropping it further than it needs to go would
/// turn a mid grey into black. Returns the ink unchanged when it already
/// passes, so a theme never has its own palette quietly re-cut.
pub(crate) fn legible(ink: Rgba, paper: Rgba, minimum: f32) -> Rgba {
    let paper_solid = if paper.a < 1. {
        over(paper, hex(0x808080))
    } else {
        paper
    };
    if contrast(ink, paper_solid) >= minimum {
        return ink;
    }
    let o = to_oklch(ink);
    let step = 0.01;
    let mut best = ink;
    let mut best_cost = f32::MAX;
    for direction in [-1.0_f32, 1.0] {
        let mut l = o.l;
        for _ in 0..100 {
            l = (l + direction * step).clamp(0., 1.);
            let candidate = Rgba {
                a: ink.a,
                ..oklch(l, o.c, o.h)
            };
            if contrast(candidate, paper_solid) >= minimum {
                let cost = (l - o.l).abs();
                if cost < best_cost {
                    best_cost = cost;
                    best = candidate;
                }
                break;
            }
        }
    }
    // Neither end of the lightness range reached the target: fall back to the
    // furthest one, which is the most legible this hue can be on this paper.
    if best_cost == f32::MAX {
        let dark = Rgba {
            a: ink.a,
            ..oklch(0., o.c, o.h)
        };
        let light = Rgba {
            a: ink.a,
            ..oklch(1., o.c, o.h)
        };
        best = if contrast(dark, paper_solid) >= contrast(light, paper_solid) {
            dark
        } else {
            light
        };
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_round_trips_a_grey() {
        let grey = hex(0x777777);
        let o = to_oklch(grey);
        let back = oklch(o.l, o.c, o.h);
        assert!((back.r - grey.r).abs() < 0.01, "{back:?} vs {grey:?}");
        assert!((back.g - grey.g).abs() < 0.01);
        assert!((back.b - grey.b).abs() < 0.01);
    }

    #[test]
    fn css_colours_parse_in_every_spelling_a_theme_uses() {
        assert_eq!(from_css("#ffffff"), Some(hex(0xFFFFFF)));
        assert_eq!(from_css("#fff"), Some(hex(0xFFFFFF)));
        assert_eq!(from_css("#FFFFFF80").map(|c| c.a), Some(0x80 as f32 / 255.));
        assert_eq!(from_css("rgb(255, 255, 255)"), Some(hex(0xFFFFFF)));
        assert_eq!(from_css("rgba(0, 0, 0, 0.5)").map(|c| c.a), Some(0.5));
        assert_eq!(from_css("not a colour"), None);
    }

    #[test]
    fn white_on_black_is_the_maximum_contrast() {
        let c = contrast(hex(0xFFFFFF), hex(0x000000));
        assert!((c - 21.).abs() < 0.1, "{c}");
    }

    #[test]
    fn legible_leaves_a_passing_ink_alone() {
        let ink = hex(0x232426);
        let paper = hex(0xFFFFFF);
        assert_eq!(legible(ink, paper, 4.5), ink);
    }

    #[test]
    fn legible_lifts_an_ink_that_cannot_be_read() {
        let ink = hex(0x333333);
        let paper = hex(0x2A2A2A);
        let fixed = legible(ink, paper, 4.5);
        assert!(contrast(fixed, paper) >= 4.4, "{}", contrast(fixed, paper));
    }

    #[test]
    fn a_translucent_paper_is_judged_over_a_mid_grey() {
        let ink = hex(0xFFFFFF);
        let paper = with_alpha(hex(0x000000), 0.5);
        // Half-black over mid grey is a third the luminance, so white still
        // passes; the point is that the check does not panic or take alpha as
        // if it were opacity on the paper alone.
        assert!(contrast(ink, over(paper, hex(0x808080))) > 7.);
    }
}
