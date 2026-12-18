//! Text through DirectWrite: blumi's font (the Font setting, else Windows'),
//! icons from Segoe Fluent Icons, one line with an ellipsis where it doesn't
//! fit, as the web page's `text-overflow: ellipsis` did.

use std::{cell::RefCell, collections::HashMap};

use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
        DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, DWRITE_FONT_AXIS_TAG_WEIGHT, DWRITE_FONT_AXIS_VALUE, DWRITE_FONT_METRICS, DWRITE_LINE_SPACING_METHOD_UNIFORM, IDWriteFontFace5, IDWriteRenderingParams, IDWriteRenderingParams1, IDWriteFactory1, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_DEFAULT, IDWriteTextFormat3,
    },
    core::{HSTRING, Interface, Result},
};

use super::theme::{FALLBACK_FONTS, GLYPH_FONTS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// blumi's own text.
    Ui,
    /// Icons (Segoe Fluent Icons' private-use characters).
    Glyph,
    /// Any other font (each font's name in the Font list is shown in itself).
    Named(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Start,
    Center,
    End,
}

/// How a piece of text looks: face, size (DIPs) and weight (400 normal, 600
/// semibold).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub face: Face,
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    /// The size the font's optical size axis is set to (CSS px; 0 none), as
    /// Chromium's `font-optical-sizing: auto` did; the painter sets it.
    pub opsz: f32,
    /// Wrapped text's line height as a multiple of `size` (CSS
    /// `line-height`); 0 for one line, as everywhere else.
    pub line: f32,
}

impl Style {
    pub const fn ui(size: f32) -> Self {
        Style { face: Face::Ui, size, weight: 400, align: Align::Start, opsz: 0.0, line: 0.0 }
    }
    pub const fn glyph(size: f32) -> Self {
        Style { face: Face::Glyph, size, weight: 400, align: Align::Center, opsz: 0.0, line: 0.0 }
    }
    pub const fn weight(self, weight: u16) -> Self {
        Style { weight, ..self }
    }
    pub const fn align(self, align: Align) -> Self {
        Style { align, ..self }
    }
    /// Wrapped at its box's width, lines `line` × size apart.
    pub const fn wrapped(self, line: f32) -> Self {
        Style { line, ..self }
    }
}

/// A font's name kept for good, for `Face::Named` (the Font menu shows
/// each font in itself). Each name is kept once.
pub fn intern(name: &str) -> &'static str {
    use std::{collections::HashSet, sync::Mutex};
    static NAMES: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let set = names.get_or_insert_with(HashSet::new);
    if let Some(n) = set.get(name) {
        return n;
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    set.insert(n);
    n
}

/// The installed font out of `wanted`, else the last of them.
fn first_installed(wanted: &[&str]) -> String {
    let have = crate::fonts::installed();
    wanted
        .iter()
        .find(|w| have.iter().any(|h| h.eq_ignore_ascii_case(w)))
        .or(wanted.last())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

pub struct Text {
    dw: IDWriteFactory,
    /// The Font setting's family if it's installed, else Windows' UI font.
    ui: RefCell<String>,
    glyphs: String,
    formats: RefCell<HashMap<(String, u32, u16, Align, u32, u32), IDWriteTextFormat>>,
    /// How text is drawn, for light and for dark looks: Windows' gamma and
    /// contrast; on dark, gamma 2.2 (DirectWrite's most), which brings light
    /// text on dark nearest to the weight Chromium drew it at.
    pub params: [Option<IDWriteRenderingParams>; 2],
    /// Each family's face_info.
    faces: RefCell<HashMap<String, (bool, f32, f32)>>,
}

impl Text {
    pub fn new() -> Result<Self> {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        Ok(Self { dw, ui: RefCell::new(first_installed(&FALLBACK_FONTS)), glyphs: first_installed(&GLYPH_FONTS), formats: RefCell::default(), faces: RefCell::default(), params: [None, None] }.with_params())
    }

    /// Use the Font setting (`""` for Windows' own).
    pub fn set_font(&self, chosen: &str) {
        let family = match crate::fonts::chosen(chosen) {
            "" => first_installed(&FALLBACK_FONTS),
            f => f.to_string(),
        };
        if *self.ui.borrow() != family {
            *self.ui.borrow_mut() = family;
        }
    }

    pub fn ui_family(&self) -> String {
        self.ui.borrow().clone()
    }

    fn family(&self, face: Face) -> String {
        match face {
            Face::Ui => self.ui.borrow().clone(),
            Face::Glyph => self.glyphs.clone(),
            Face::Named(n) => n.to_string(),
        }
    }

    fn format(&self, style: &Style, family: &str) -> Result<IDWriteTextFormat> {
        let key = (family.to_string(), (style.size * 100.0).round() as u32, style.weight, style.align, (style.opsz * 100.0).round() as u32, (style.line * 100.0).round() as u32);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let (variable, ascent, descent) = self.face_info(family);
        let varied = style.face != Face::Glyph && variable;
        let f = unsafe {
            let f = self.dw.CreateTextFormat(
                &HSTRING::from(family),
                None,
                DWRITE_FONT_WEIGHT(if varied { 400 } else { style.weight as i32 }),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                &HSTRING::from("en-us"),
            )?;
            let wraps = style.line > 0.0;
            f.SetWordWrapping(if wraps { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            f.SetParagraphAlignment(if wraps { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            // blumi's text has CSS's `line-height: 1.2` (body's), and its
            // baseline where Blink put it: ascent and descent rounded to
            // whole pixels, the leading shared above and below.
            if style.face != Face::Glyph && ascent > 0.0 {
                let (asc, desc) = ((ascent * style.size).round(), (descent * style.size).round());
                let line = if wraps { style.line } else { 1.2 } * style.size;
                f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, (line - (asc + desc)) / 2.0 + asc)?;
            }
            let align: DWRITE_TEXT_ALIGNMENT = match style.align {
                Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            f.SetTextAlignment(align)?;
            if !wraps {
                let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                f.SetTrimming(&trim, &sign)?;
            }
            // A variable font (Segoe UI Variable) at its own weight and
            // optical size, as Chromium drew it: its regular face, varied;
            // not a face DirectWrite makes bolder itself.
            if varied {
                if let Ok(f3) = f.cast::<IDWriteTextFormat3>() {
                    let mut axes = vec![DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: style.weight as f32 }];
                    if style.opsz > 0.0 {
                        axes.push(DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, value: style.opsz });
                    }
                    let _ = f3.SetFontAxisValues(&axes);
                }
            }
            f
        };
        self.formats.borrow_mut().insert(key, f.clone());
        Ok(f)
    }

    fn with_params(mut self) -> Self {
        unsafe {
            let sys = self.dw.CreateRenderingParams().ok();
            let (g, c, gc) = sys.as_ref().map(|p| (p.GetGamma(), p.GetEnhancedContrast(), p.cast::<IDWriteRenderingParams1>().map(|p1| p1.GetGrayscaleEnhancedContrast()).unwrap_or(1.0))).unwrap_or((1.8, 0.5, 1.0));
            let env = |k: &str, d: f32| if cfg!(debug_assertions) { std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d) } else { d };
            let (g, c, gc) = (env("BLUMI_TEXT_GAMMA", g), env("BLUMI_TEXT_CONTRAST", c), env("BLUMI_TEXT_GRAY", gc));
            let dark_g = env("BLUMI_TEXT_DARK_GAMMA", 2.2);
            let make = |g: f32| self.dw.cast::<IDWriteFactory1>().ok().and_then(|f| f.CreateCustomRenderingParams(g, c, gc, 0.0, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_DEFAULT).ok()).and_then(|p| p.cast().ok());
            self.params = [make(g), make(dark_g)];
        }
        self
    }

    /// One line's height for `family` at `px`: its ascent and descent, as
    /// RichEdit lays a line out.
    pub fn line_px(&self, family: &str, px: f32) -> f32 {
        let (_, a, d) = self.face_info(family);
        if a > 0.0 { (a + d) * px } else { 1.33 * px }
    }

    /// What blumi needs to know of `family`: whether it is a variable font
    /// (it has a weight axis to set), and its ascent and descent (in ems).
    fn face_info(&self, family: &str) -> (bool, f32, f32) {
        if let Some(v) = self.faces.borrow().get(family) {
            return *v;
        }
        let v = unsafe {
            (|| -> Option<(bool, f32, f32)> {
                let mut c = None;
                self.dw.GetSystemFontCollection(&mut c, false).ok()?;
                let c = c?;
                let (mut i, mut ok) = (0u32, windows::core::BOOL(0));
                c.FindFamilyName(&HSTRING::from(family), &mut i, &mut ok).ok()?;
                if !ok.as_bool() {
                    return None;
                }
                let font = c.GetFontFamily(i).ok()?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT(400), DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok()?;
                let mut m = DWRITE_FONT_METRICS::default();
                font.GetMetrics(&mut m);
                let em = m.designUnitsPerEm.max(1) as f32;
                let face = font.CreateFontFace().ok()?.cast::<IDWriteFontFace5>().ok()?;
                Some((face.HasVariations().as_bool(), m.ascent as f32 / em, m.descent as f32 / em))
            })()
            .unwrap_or((false, 0.0, 0.0))
        };
        self.faces.borrow_mut().insert(family.to_string(), v);
        v
    }

    /// `s` laid out on one line in a box `w` by `h`, centred vertically,
    /// ending in "…" where it runs out of room.
    pub fn layout(&self, s: &str, style: &Style, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let family = self.family(style.face);
        let format = self.format(style, &family)?;
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.dw.CreateTextLayout(&wide, &format, w.max(0.0), h.max(0.0)) }
    }

    /// How wide `s` is in `style`, untrimmed (DIPs).
    pub fn width(&self, s: &str, style: &Style) -> f32 {
        let style = Style { opsz: if style.opsz > 0.0 { style.opsz } else { style.size }, ..*style };
        let Ok(l) = self.layout(s, &style, 100_000.0, 100.0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.widthIncludingTrailingWhitespace
    }

    /// How tall wrapped `s` is at width `w` (DIPs).
    pub fn height(&self, s: &str, style: &Style, w: f32) -> f32 {
        let style = Style { opsz: if style.opsz > 0.0 { style.opsz } else { style.size }, ..*style };
        let Ok(l) = self.layout(s, &style, w, 100_000.0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_and_measures() {
        let t = Text::new().unwrap();
        let s = Style::ui(12.5);
        let short = t.width("Gmail", &s);
        let long = t.width("Gmail: Secure, AI-Powered Email for Everyone", &s);
        assert!(short > 10.0 && long > short * 4.0, "{short} {long}");
        // Bigger text is wider.
        assert!(t.width("Gmail", &Style::ui(25.0)) > short * 1.8);
        // A font that isn't installed falls back to Windows' own.
        t.set_font("No Such Font 123");
        assert!(FALLBACK_FONTS.contains(&t.ui_family().as_str()));
        // Icons come from an icon font.
        assert!(GLYPH_FONTS.contains(&t.family(Face::Glyph).as_str()));
    }
}

