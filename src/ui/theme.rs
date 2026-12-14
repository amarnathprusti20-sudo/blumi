//! blumi's colours and sizes, as `ui/app.css` had them (after Search for
//! Mac, MIT: see LICENSE-Search). Sizes are in CSS pixels (DIPs); the
//! painter scales them for the window's DPI.

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

impl Rgba {
    pub const fn hex(v: u32) -> Self {
        Rgba(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }
    /// Black or white (`rgb` is 0 or 1) at alpha `a`: the CSS `rgba(var(--rgb), a)`.
    pub const fn ink(rgb: f32, a: f32) -> Self {
        Rgba(rgb, rgb, rgb, a)
    }
    pub fn alpha(self, a: f32) -> Self {
        Rgba(self.0, self.1, self.2, self.3 * a)
    }
    /// The colour for Direct2D (straight alpha; Direct2D premultiplies).
    pub fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: self.0, g: self.1, b: self.2, a: self.3 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub ground: Rgba,
    pub ink: Rgba,
    pub muted: Rgba,
    pub faint: Rgba,
    pub hairline: Rgba,
    pub frame: Rgba,
    pub wash: Rgba,
    pub hover: Rgba,
    pub muted_ink: Rgba,
    pub faint_ink: Rgba,
    pub sel: Rgba,
    /// Row height, title size and favicon size (Roomy makes them bigger).
    pub row: f32,
    pub title: f32,
    pub mark: f32,
    /// The font family for blumi's own text (the Font setting, or Windows').
    pub font: String,
}

/// Windows' own UI fonts, after the one chosen in Settings.
pub const FALLBACK_FONTS: [&str; 2] = ["Segoe UI Variable Text", "Segoe UI"];
/// Icons: Windows 11's, then Windows 10's.
pub const GLYPH_FONTS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];

impl Theme {
    /// `dark` from the Look setting (or Windows'), `edge` for the page edge to
    /// edge (the column takes the page's white), `roomy` for bigger rows.
    pub fn new(dark: bool, edge: bool, roomy: bool, font: &str) -> Self {
        let rgb = if dark { 1.0 } else { 0.0 };
        let mut t = if dark {
            Theme {
                dark,
                ground: Rgba::hex(0x1C1C1C),
                ink: Rgba::hex(0xEDEDED),
                muted: Rgba::hex(0x949494),
                faint: Rgba::hex(0x525252),
                hairline: Rgba::hex(0x333333),
                frame: Rgba::hex(0x131313),
                wash: Rgba::ink(rgb, 0.0865),
                hover: Rgba::ink(rgb, 0.0595),
                muted_ink: Rgba::ink(rgb, 0.5459),
                faint_ink: Rgba::ink(rgb, 0.2649),
                sel: Rgba(237.0 / 255.0, 237.0 / 255.0, 237.0 / 255.0, 0.12),
                row: 28.0,
                title: 12.5,
                mark: 15.0,
                font: String::new(),
            }
        } else {
            Theme {
                dark,
                ground: Rgba::hex(0xFFFFFF),
                ink: Rgba::hex(0x171717),
                muted: Rgba::hex(0x8C8C8C),
                faint: Rgba::hex(0xD4D4D4),
                hairline: Rgba::hex(0xE8E8E8),
                frame: Rgba::hex(0xF4F4F4),
                wash: Rgba::ink(rgb, 0.0628),
                hover: Rgba::ink(rgb, 0.0419),
                muted_ink: Rgba::ink(rgb, 0.4241),
                faint_ink: Rgba::ink(rgb, 0.1309),
                sel: Rgba(23.0 / 255.0, 23.0 / 255.0, 23.0 / 255.0, 0.12),
                row: 28.0,
                title: 12.5,
                mark: 15.0,
                font: String::new(),
            }
        };
        if edge {
            t.frame = t.ground;
            if dark {
                t.wash = Rgba::ink(rgb, 0.073);
                t.hover = Rgba::ink(rgb, 0.045);
                t.muted_ink = Rgba::ink(rgb, 0.528);
            } else {
                t.wash = Rgba::ink(rgb, 0.063);
                t.hover = Rgba::ink(rgb, 0.035);
                t.muted_ink = Rgba::ink(rgb, 0.45);
            }
        }
        if roomy {
            t.row = 36.0;
            t.title = 14.0;
            t.mark = 17.0;
        }
        t.font = font.to_string();
        t
    }

    /// The window's close button turns this red when pointed at (Windows').
    pub const CLOSE_HOVER: Rgba = Rgba::hex(0xC42B1C);
    pub const CLOSE_PRESS: Rgba = Rgba::hex(0xB0261A);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_match_app_css() {
        let l = Theme::new(false, false, false, "");
        assert_eq!(l.frame, Rgba::hex(0xF4F4F4));
        assert_eq!(l.wash, Rgba(0.0, 0.0, 0.0, 0.0628));
        let d = Theme::new(true, true, true, "Playpen Sans");
        assert_eq!(d.frame, d.ground); // edge to edge: the page's colour
        assert_eq!(d.hover, Rgba(1.0, 1.0, 1.0, 0.045));
        assert_eq!((d.row, d.title, d.mark), (36.0, 14.0, 17.0));
        assert_eq!(d.font, "Playpen Sans");
        assert_eq!(Rgba::hex(0xC42B1C), Rgba(196.0 / 255.0, 43.0 / 255.0, 28.0 / 255.0, 1.0));
    }
}
