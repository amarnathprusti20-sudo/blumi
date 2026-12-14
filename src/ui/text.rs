//! Text through DirectWrite: blumi's font (the Font setting, else Windows'),
//! icons from Segoe Fluent Icons, one line with an ellipsis where it doesn't
//! fit, as the web page's `text-overflow: ellipsis` did.

use std::{cell::RefCell, collections::HashMap};

use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    },
    core::{HSTRING, Result},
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
}

impl Style {
    pub const fn ui(size: f32) -> Self {
        Style { face: Face::Ui, size, weight: 400, align: Align::Start }
    }
    pub const fn glyph(size: f32) -> Self {
        Style { face: Face::Glyph, size, weight: 400, align: Align::Center }
    }
    pub const fn weight(self, weight: u16) -> Self {
        Style { weight, ..self }
    }
    pub const fn align(self, align: Align) -> Self {
        Style { align, ..self }
    }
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
    formats: RefCell<HashMap<(String, u32, u16, Align), IDWriteTextFormat>>,
}

impl Text {
    pub fn new() -> Result<Self> {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        Ok(Self { dw, ui: RefCell::new(first_installed(&FALLBACK_FONTS)), glyphs: first_installed(&GLYPH_FONTS), formats: RefCell::default() })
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
        let key = (family.to_string(), (style.size * 100.0).round() as u32, style.weight, style.align);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let f = unsafe {
            let f = self.dw.CreateTextFormat(
                &HSTRING::from(family),
                None,
                DWRITE_FONT_WEIGHT(style.weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                &HSTRING::from("en-us"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            let align: DWRITE_TEXT_ALIGNMENT = match style.align {
                Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            f.SetTextAlignment(align)?;
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            f.SetTrimming(&trim, &sign)?;
            f
        };
        self.formats.borrow_mut().insert(key, f.clone());
        Ok(f)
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
        let Ok(l) = self.layout(s, style, 100_000.0, 100.0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.widthIncludingTrailingWhitespace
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
