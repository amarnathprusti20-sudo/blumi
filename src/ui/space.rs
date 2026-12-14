//! A space's colour or gradient over the frame (washFrame and spaceTint in
//! app.js). Colour maths after Search's SpaceGradient.swift (MIT, see
//! LICENSE-Search): Oklab, colours held to a readable lightness and chroma.

use serde_json::Value;

use super::theme::Rgba;

/// The five older space colours (SPACE_RGB), by index; 0 is none.
pub const SPACE_RGB: [Option<(u8, u8, u8)>; 6] =
    [None, Some((66, 133, 245)), Some((51, 168, 115)), Some((245, 158, 51)), Some((230, 84, 102)), Some((158, 102, 230))];

pub fn space_rgb(i: &Value) -> Option<Rgba> {
    let (r, g, b) = (*SPACE_RGB.get(i.as_u64()? as usize)?)?;
    Some(Rgba(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

fn lin(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

impl Lab {
    pub fn from_rgb(r: f32, g: f32, b: f32) -> Lab {
        let (lr, lg, lb) = (lin(r), lin(g), lin(b));
        let l = (0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb).cbrt();
        let m = (0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb).cbrt();
        let s = (0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb).cbrt();
        Lab {
            l: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }

    pub fn from_hex(h: &str) -> Option<Lab> {
        let t = h.trim().trim_start_matches('#');
        if t.len() != 6 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(t, 16).ok()?;
        Some(Lab::from_rgb(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0))
    }

    pub fn chroma(&self) -> f32 {
        self.a.hypot(self.b)
    }

    fn linear(&self) -> [f32; 3] {
        let l = (self.l + 0.3963377774 * self.a + 0.2158037573 * self.b).powi(3);
        let m = (self.l - 0.1055613458 * self.a - 0.0638541728 * self.b).powi(3);
        let s = (self.l - 0.0894841775 * self.a - 1.2914855480 * self.b).powi(3);
        [
            4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
            -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
            -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
        ]
    }

    /// As sRGB, chroma reduced until it fits (as Lab.hex, rounded to bytes).
    pub fn rgba(&self) -> Rgba {
        let ok = |x: &Lab| x.linear().iter().all(|v| *v >= -1e-6 && *v <= 1.0 + 1e-6);
        let mut col = *self;
        if !ok(self) {
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..16 {
                let mid = (lo + hi) / 2.0;
                if ok(&Lab { l: self.l, a: self.a * mid, b: self.b * mid }) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            col = Lab { l: self.l, a: self.a * lo, b: self.b * lo };
        }
        let enc = |v: f32| {
            let v = v.clamp(0.0, 1.0);
            let e = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (e * 255.0).round() / 255.0
        };
        let [r, g, b] = col.linear();
        Rgba(enc(r), enc(g), enc(b), 1.0)
    }

    pub fn held(&self) -> Lab {
        let l = self.l.clamp(0.56, 0.80);
        let ch = self.chroma();
        let k = if ch > 0.20 { 0.20 / ch } else { 1.0 };
        Lab { l, a: self.a * k, b: self.b * k }
    }

    pub fn mix(x: &Lab, y: &Lab, t: f32) -> Lab {
        let mut out = Lab { l: x.l + (y.l - x.l) * t, a: x.a + (y.a - x.a) * t, b: x.b + (y.b - x.b) * t };
        let want = x.chroma() + (y.chroma() - x.chroma()) * t;
        let has = out.chroma();
        if has > 1e-4 {
            out.a *= want / has;
            out.b *= want / has;
        }
        out
    }

    pub fn along(list: &[Lab], t: f32) -> Lab {
        if list.len() < 2 {
            return list[0];
        }
        let spot = t.clamp(0.0, 1.0) * (list.len() - 1) as f32;
        let at = (spot.floor() as usize).min(list.len() - 2);
        Lab::mix(&list[at], &list[at + 1], spot - at as f32)
    }
}

pub fn opacity(s: &str, dark: bool) -> f32 {
    match s {
        "rich" => if dark { 0.22 } else { 0.18 },
        "vivid" => if dark { 0.40 } else { 0.30 },
        "bold" => if dark { 0.72 } else { 0.86 },
        _ => if dark { 0.11 } else { 0.07 },
    }
}

pub fn tone(s: &str, c: &Lab, dark: bool) -> Lab {
    let (boost, lo, hi) = match s {
        "subtle" => (1.0, 0.0, 1.0),
        "rich" => (1.15, 0.0, if dark { 0.72 } else { 1.0 }),
        "vivid" => (1.3, if dark { 0.48 } else { 0.62 }, if dark { 0.58 } else { 1.0 }),
        "bold" => (1.6, if dark { 0.40 } else { 0.66 }, if dark { 0.52 } else { 0.82 }),
        _ => (1.0, 0.0, 1.0),
    };
    let ch = c.chroma();
    let want = (ch * boost).min(ch.max(0.20));
    let k = if ch > 1e-9 { want / ch } else { 1.0 };
    Lab { l: c.l.clamp(lo, hi), a: c.a * k, b: c.b * k }
}

/// A gradient's colours as drawn: the first three that read, held.
pub fn drawn(g: &Value) -> Vec<Lab> {
    g["colours"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().and_then(Lab::from_hex)).take(3).map(|c| c.held()).collect()).unwrap_or_default()
}

/// The colour a space's button wears: its gradient's first, or its colour.
pub fn tint(sp: &Value) -> Option<Rgba> {
    let d = drawn(&sp["gradient"]);
    if d.len() >= 2 {
        return Some(d[0].rgba());
    }
    space_rgb(&sp["colour"])
}

/// What the space puts over the frame.
pub enum Wash {
    None,
    /// The frame's colour, mixed with the space's colour.
    Frame(Rgba),
    /// A gradient over the frame (stops, angle in degrees, opacity).
    Gradient(Vec<Rgba>, f32, f32),
}

/// `a` over `b` by `t` in sRGB (CSS color-mix in srgb).
pub fn mix_srgb(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba(b.0 + (a.0 - b.0) * t, b.1 + (a.1 - b.1) * t, b.2 + (a.2 - b.2) * t, b.3 + (a.3 - b.3) * t)
}

/// washFrame: the space on screen over a frame of colour `base`.
pub fn wash(s: &Value, base: Rgba, dark: bool) -> Wash {
    let Some(sp) = s["spaces"].as_array().and_then(|l| l.iter().find(|x| x["id"] == s["space"])) else { return Wash::None };
    let strength = sp["strength"].as_str().unwrap_or("subtle");
    let d = drawn(&sp["gradient"]);
    if d.len() >= 2 {
        let toned: Vec<Lab> = d.iter().map(|c| tone(strength, c, dark)).collect();
        let stops = (0..24).map(|i| Lab::along(&toned, i as f32 / 23.0).rgba()).collect();
        let angle = sp["gradient"]["angle"].as_f64().unwrap_or(135.0) as f32;
        return Wash::Gradient(stops, angle, opacity(strength, dark));
    }
    let Some(unit) = space_rgb(&sp["colour"]) else { return Wash::None };
    let colour = if strength == "subtle" { unit } else { tone(strength, &Lab::from_rgb(unit.0, unit.1, unit.2), dark).rgba() };
    // color-mix(in srgb, colour N%, base), N rounded to a whole percent.
    let pct = (opacity(strength, dark) * 100.0).round() / 100.0;
    Wash::Frame(mix_srgb(colour, base, pct))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_round_trips() {
        let c = Lab::from_hex("#3366CC").unwrap();
        let back = c.rgba();
        assert!((back.0 - 0x33 as f32 / 255.0).abs() < 0.003);
        assert!((back.1 - 0x66 as f32 / 255.0).abs() < 0.003);
        assert!((back.2 - 0xCC as f32 / 255.0).abs() < 0.003);
        assert!(Lab::from_hex("nope").is_none());
        let held = Lab { l: 0.95, a: 0.3, b: 0.0 }.held();
        assert!((held.l - 0.80).abs() < 1e-6 && (held.chroma() - 0.20).abs() < 1e-5);
    }
}
