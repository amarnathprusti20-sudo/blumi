//! Drawing helpers over a Direct2D context: boxes, rounded boxes, soft
//! shadows, text and icons, all in CSS pixels (DIPs) scaled to the window's
//! DPI. Whatever is drawn can be marked for the pointer with `hit`.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Graphics::Direct2D::{
    Common::{D2D_RECT_F, D2D1_COLOR_F},
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
    ID2D1SolidColorBrush,
};

use super::{
    text::{Style, Text},
    theme::Rgba,
};

/// A box in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        R { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    /// Smaller by `d` on every side (bigger for a negative `d`).
    pub fn inset(&self, d: f32) -> Self {
        R { x: self.x + d, y: self.y + d, w: (self.w - 2.0 * d).max(0.0), h: (self.h - 2.0 * d).max(0.0) }
    }
    pub fn moved(&self, dx: f32, dy: f32) -> Self {
        R { x: self.x + dx, y: self.y + dy, ..*self }
    }
}

/// What the pointer can do at a spot: a part's id and its cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit<K> {
    pub r: R,
    pub key: K,
}

pub struct Painter<'a, K> {
    pub ctx: &'a ID2D1DeviceContext,
    pub text: &'a Text,
    /// Physical pixels per CSS pixel.
    pub scale: f32,
    brushes: RefCell<HashMap<[u32; 4], ID2D1SolidColorBrush>>,
    /// Parts under the pointer, last drawn on top (searched from the end).
    pub hits: Vec<Hit<K>>,
}

fn key(c: Rgba) -> [u32; 4] {
    [c.0.to_bits(), c.1.to_bits(), c.2.to_bits(), c.3.to_bits()]
}

impl<'a, K: Clone> Painter<'a, K> {
    pub fn new(ctx: &'a ID2D1DeviceContext, text: &'a Text, scale: f32) -> Self {
        Painter { ctx, text, scale, brushes: RefCell::default(), hits: Vec::new() }
    }

    fn brush(&self, c: Rgba) -> Option<ID2D1SolidColorBrush> {
        if let Some(b) = self.brushes.borrow().get(&key(c)) {
            return Some(b.clone());
        }
        let col: D2D1_COLOR_F = c.d2d();
        let b = unsafe { self.ctx.CreateSolidColorBrush(&col, None) }.ok()?;
        self.brushes.borrow_mut().insert(key(c), b.clone());
        Some(b)
    }

    fn px(&self, r: R) -> D2D_RECT_F {
        let s = self.scale;
        D2D_RECT_F { left: r.x * s, top: r.y * s, right: (r.x + r.w) * s, bottom: (r.y + r.h) * s }
    }

    fn rounded(&self, r: R, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT { rect: self.px(r), radiusX: radius * self.scale, radiusY: radius * self.scale }
    }

    /// Mark `r` as `key` for the pointer (drawn later wins).
    pub fn hit(&mut self, r: R, key: K) {
        self.hits.push(Hit { r, key });
    }

    pub fn fill(&self, r: R, c: Rgba) {
        if c.3 <= 0.0 {
            return;
        }
        if let Some(b) = self.brush(c) {
            unsafe { self.ctx.FillRectangle(&self.px(r), &b) };
        }
    }

    pub fn round(&self, r: R, radius: f32, c: Rgba) {
        if c.3 <= 0.0 {
            return;
        }
        if let Some(b) = self.brush(c) {
            unsafe { self.ctx.FillRoundedRectangle(&self.rounded(r, radius), &b) };
        }
    }

    /// A 1px line round `r` (as CSS's `border`: inside the box).
    pub fn outline(&self, r: R, radius: f32, c: Rgba, width: f32) {
        if c.3 <= 0.0 {
            return;
        }
        if let Some(b) = self.brush(c) {
            let half = width / 2.0;
            let rr = self.rounded(r.inset(half), (radius - half).max(0.0));
            unsafe { self.ctx.DrawRoundedRectangle(&rr, &b, width * self.scale, None) };
        }
    }

    /// Make `r` see-through (rounded), whatever was drawn there: the page's
    /// card in the frame.
    pub fn clear_round(&self, r: R, radius: f32) {
        if let Some(b) = self.brush(Rgba(0.0, 0.0, 0.0, 0.0)) {
            unsafe {
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                self.ctx.FillRoundedRectangle(&self.rounded(r, radius), &b);
                self.ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
            }
        }
    }

    /// A soft shadow under a rounded box: CSS's `box-shadow: 0 dy blur rgba(0,0,0,a)`,
    /// drawn as rings that fade out over `blur`.
    pub fn shadow(&self, r: R, radius: f32, dy: f32, blur: f32, a: f32) {
        let steps = (blur / 2.0).clamp(3.0, 12.0) as i32;
        let base = r.moved(0.0, dy);
        for i in (0..steps).rev() {
            let t = (i as f32 + 1.0) / steps as f32;
            let spread = blur * 0.5 * t;
            // Each ring adds a little; together about `a` at the edge.
            let ring_a = a * (1.0 - t).powi(2) * 2.4 / steps as f32;
            self.round(base.inset(-spread), radius + spread, Rgba(0.0, 0.0, 0.0, ring_a));
        }
    }

    /// `s` in `style`, one line in `r`, with an ellipsis if it doesn't fit.
    pub fn text(&self, s: &str, style: &Style, r: R, c: Rgba) {
        if s.is_empty() || c.3 <= 0.0 || r.w <= 0.0 {
            return;
        }
        let scaled = Style { size: style.size * self.scale, ..*style };
        let Ok(layout) = self.text.layout(s, &scaled, r.w * self.scale, r.h * self.scale) else { return };
        if let Some(b) = self.brush(c) {
            let at = windows_numerics::Vector2 { X: r.x * self.scale, Y: r.y * self.scale };
            unsafe { self.ctx.DrawTextLayout(at, &layout, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
        }
    }

    /// An icon from Segoe Fluent Icons (`code` its private-use character),
    /// centred in `r`.
    pub fn glyph(&self, code: char, size: f32, r: R, c: Rgba) {
        self.text(&code.to_string(), &Style::glyph(size), r, c);
    }

    /// Text width in CSS pixels.
    pub fn width(&self, s: &str, style: &Style) -> f32 {
        self.text.width(s, style)
    }
}
