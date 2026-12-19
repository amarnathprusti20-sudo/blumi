//! Drawing helpers over a Direct2D context: boxes, rounded boxes, soft
//! shadows, text and icons, all in CSS pixels (DIPs) scaled to the window's
//! DPI. Whatever is drawn can be marked for the pointer with `hit`.

use std::cell::RefCell;
use std::collections::HashMap;

use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct2D::{
    Common::{D2D_RECT_F, D2D_SIZE_F, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP},
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE,
    D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    ID2D1Bitmap1, ID2D1Brush, ID2D1Geometry, ID2D1RenderTarget,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
    ID2D1SolidColorBrush,
};
use windows::core::Interface;

use super::{
    edit::{Edit, Look},
    text::{Style, Text},
    theme::Rgba,
};

/// One step of an SVG path, in its viewBox's units (absolute).
#[derive(Clone, Copy, Debug)]
pub enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Arc { x: f32, y: f32, r: f32, large: bool, sweep: bool },
    Close,
}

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
    /// The part of `self` inside `c`.
    pub fn clip(&self, c: &R) -> Self {
        let (x, y) = (self.x.max(c.x), self.y.max(c.y));
        let (r, b) = (self.right().min(c.right()), self.bottom().min(c.bottom()));
        R { x, y, w: (r - x).max(0.0), h: (b - y).max(0.0) }
    }
}

/// What the pointer can do at a spot: a part's id and its cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit<K> {
    pub r: R,
    pub key: K,
    /// What it is for UI Automation, when its drawing says (a switch's
    /// state, a name its text doesn't give).
    pub a: Option<super::a11y::Access>,
}

pub struct Painter<'a, K> {
    pub ctx: &'a ID2D1DeviceContext,
    pub text: &'a Text,
    /// Physical pixels per CSS pixel.
    pub scale: f32,
    brushes: RefCell<HashMap<[u32; 4], ID2D1SolidColorBrush>>,
    /// Parts under the pointer, last drawn on top (searched from the end).
    pub hits: Vec<Hit<K>>,
    /// Where drawing is moved to (a panel sliding, a row being dragged).
    pub dx: f32,
    pub dy: f32,
    /// Hits are kept only inside this box (a list scrolled under its edge).
    pub hit_clip: Option<R>,
    /// The text drawn and where (moved), for UI Automation's names.
    pub texts: RefCell<Vec<(R, String)>>,
}

fn key(c: Rgba) -> [u32; 4] {
    [c.0.to_bits(), c.1.to_bits(), c.2.to_bits(), c.3.to_bits()]
}

impl<'a, K: Clone> Painter<'a, K> {
    pub fn new(ctx: &'a ID2D1DeviceContext, text: &'a Text, scale: f32, dark: bool) -> Self {
        if let Some(p) = &text.params[dark as usize] {
            unsafe { ctx.SetTextRenderingParams(p) };
        }
        Painter { ctx, text, scale, brushes: RefCell::default(), hits: Vec::new(), dx: 0.0, dy: 0.0, hit_clip: None, texts: RefCell::default() }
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
        let (x, y) = (r.x + self.dx, r.y + self.dy);
        D2D_RECT_F { left: x * s, top: y * s, right: (x + r.w) * s, bottom: (y + r.h) * s }
    }

    fn rounded(&self, r: R, radius: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT { rect: self.px(r), radiusX: radius * self.scale, radiusY: radius * self.scale }
    }

    /// Mark `r` as `key` for the pointer (drawn later wins).
    pub fn hit(&mut self, r: R, key: K) {
        self.hit_as(r, key, None);
    }

    /// `hit`, saying what it is for UI Automation.
    pub fn hit_as(&mut self, r: R, key: K, a: Option<super::a11y::Access>) {
        let mut r = r.moved(self.dx, self.dy);
        if let Some(c) = self.hit_clip {
            r = r.clip(&c);
        }
        if r.w > 0.0 && r.h > 0.0 {
            self.hits.push(Hit { r, key, a });
        }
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

    /// A dashed `width` line inside `r` (CSS `outline: dashed`): dashes
    /// and gaps three widths long, as Chromium draws them.
    pub fn dashed(&self, r: R, radius: f32, c: Rgba, width: f32) {
        use windows::Win32::Graphics::Direct2D::{D2D1_DASH_STYLE_CUSTOM, D2D1_STROKE_STYLE_PROPERTIES};
        let Some(b) = self.brush(c) else { return };
        let Ok(factory) = (unsafe { self.ctx.GetFactory() }) else { return };
        let props = D2D1_STROKE_STYLE_PROPERTIES { dashStyle: D2D1_DASH_STYLE_CUSTOM, ..Default::default() };
        let style = unsafe { factory.CreateStrokeStyle(&props, Some(&[3.0, 3.0])) }.ok();
        let half = width / 2.0;
        let rr = self.rounded(r.inset(half), (radius - half).max(0.0));
        unsafe { self.ctx.DrawRoundedRectangle(&rr, &b, width * self.scale, style.as_ref()) };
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
        let scaled = Style { size: style.size * self.scale, opsz: if style.opsz > 0.0 { style.opsz } else { style.size }, ..*style };
        let Ok(layout) = self.text.layout(s, &scaled, r.w * self.scale, r.h * self.scale) else { return };
        // Icons (Segoe Fluent Icons' private-use characters) name nothing.
        if !s.chars().all(|ch| ('\u{E000}'..='\u{F8FF}').contains(&ch) || ch.is_whitespace()) {
            self.texts.borrow_mut().push((r.moved(self.dx, self.dy), s.to_string()));
        }
        if let Some(b) = self.brush(c) {
            let at = windows_numerics::Vector2 { X: (r.x + self.dx) * self.scale, Y: (r.y + self.dy) * self.scale };
            unsafe { self.ctx.DrawTextLayout(at, &layout, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
        }
    }

    /// An icon from Segoe Fluent Icons (`code` its private-use character),
    /// centred in `r`.
    pub fn glyph(&self, code: char, size: f32, r: R, c: Rgba) {
        self.text(&code.to_string(), &Style::glyph(size), r, c);
    }

    /// The box `r` in device pixels, moved like everything else (for layers).
    pub fn device(&self, r: R) -> D2D_RECT_F {
        self.px(r)
    }

    /// Drawing from here to `pop_layer` is seen at `opacity`, and only inside
    /// `clip` (rounded by `radius`) if given; `fade` fades it out towards the
    /// right edge of `clip`, from `fade.0` to `fade.1` pixels before it (the
    /// label's mask on a hovered tab).
    pub fn push_layer(&self, opacity: f32, clip: Option<(R, f32)>, fade: Option<(f32, f32)>) {
        let factory = unsafe { self.ctx.GetFactory() }.ok();
        let mask: Option<ID2D1Geometry> = match (clip, &factory) {
            (Some((r, radius)), Some(f)) => unsafe { f.CreateRoundedRectangleGeometry(&self.rounded(r, radius)) }.ok().and_then(|g| g.cast().ok()),
            _ => None,
        };
        let fader: Option<ID2D1Brush> = match (clip, fade) {
            (Some((r, _)), Some((from, to))) => {
                let d = self.px(r);
                let stops = [
                    D2D1_GRADIENT_STOP { position: 0.0, color: Rgba(0.0, 0.0, 0.0, 1.0).d2d() },
                    D2D1_GRADIENT_STOP { position: 1.0, color: Rgba(0.0, 0.0, 0.0, 0.0).d2d() },
                ];
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: windows_numerics::Vector2 { X: d.right - from * self.scale, Y: d.top },
                    endPoint: windows_numerics::Vector2 { X: d.right - to * self.scale, Y: d.top },
                };
                let rt: &ID2D1RenderTarget = self.ctx;
                unsafe {
                    rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                        .and_then(|c| self.ctx.CreateLinearGradientBrush(&props, None, &c))
                        .ok()
                        .and_then(|b| b.cast().ok())
                }
            }
            _ => None,
        };
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F { left: -1e7, top: -1e7, right: 1e7, bottom: 1e7 },
            geometricMask: ManuallyDrop::new(mask),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: windows_numerics::Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(fader),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe { self.ctx.PushLayer(&params, None) };
        let _ = ManuallyDrop::into_inner(params.geometricMask);
        let _ = ManuallyDrop::into_inner(params.opacityBrush);
    }

    pub fn pop_layer(&self) {
        unsafe { self.ctx.PopLayer() };
    }

    /// A text box (RichEdit) in `r`: its one line centred, `size` CSS px,
    /// cut off at `r`'s edges; the caret too when `caret`. `ground` is what
    /// it sits on (RichEdit's colours are opaque).
    pub fn edit(&self, e: &Edit, r: R, size: f32, ink: Rgba, sel: Rgba, ground: Rgba, caret: bool) {
        self.edit_in(e, r, size, None, ink, sel, ground, caret)
    }

    /// `edit` in a font of its own (Settings' filters are monospace).
    pub fn edit_in(&self, e: &Edit, r: R, size: f32, font: Option<&str>, ink: Rgba, sel: Rgba, ground: Rgba, caret: bool) {
        let d = self.px(r);
        let family = font.map(str::to_string).unwrap_or_else(|| self.text.ui_family());
        let px = size * self.scale;
        let line = self.text.line_px(&family, px).ceil();
        let top = ((d.top + d.bottom) / 2.0 - line / 2.0).round();
        let over = |c: Rgba| {
            let k = |a: f32, b: f32| ((a * c.3 + b * (1.0 - c.3)).clamp(0.0, 1.0) * 255.0).round() as u8;
            [k(c.0, ground.0), k(c.1, ground.1), k(c.2, ground.2)]
        };
        e.set_look(&Look { family, px, weight: 400, ink: over(ink), sel: over(sel), ground: over(ground) });
        // One line sits in the middle of `r`; several fill it from the top.
        let (top, bottom) = if e.lines() { (d.top.round(), d.bottom.round()) } else { (top, top + line) };
        e.place(windows::Win32::Foundation::RECT { left: d.left.round() as i32, top: top as i32, right: d.right.round() as i32, bottom: bottom as i32 });
        unsafe { self.ctx.PushAxisAlignedClip(&d, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED) };
        let rt: &ID2D1RenderTarget = self.ctx;
        if let Some(c) = e.draw(rt, caret) {
            if let Some(b) = self.brush(ink) {
                let cr = D2D_RECT_F { left: c.left as f32, top: c.top as f32, right: c.right as f32, bottom: c.bottom as f32 };
                unsafe { self.ctx.FillRectangle(&cr, &b) };
            }
        }
        unsafe { self.ctx.PopAxisAlignedClip() };
    }

    /// Drawing from here to `pop_clip` stays inside `r` (CSS `overflow: hidden`).
    pub fn push_clip(&self, r: R) {
        unsafe { self.ctx.PushAxisAlignedClip(&self.px(r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }

    pub fn pop_clip(&self) {
        unsafe { self.ctx.PopAxisAlignedClip() };
    }

    /// An icon in `r` (CSS `object-fit: contain`), rounded by `radius`.
    pub fn image(&self, bmp: &ID2D1Bitmap1, r: R, radius: f32, opacity: f32) {
        let size = unsafe { bmp.GetPixelSize() };
        if size.width == 0 || size.height == 0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let k = (r.w / size.width as f32).min(r.h / size.height as f32);
        let (w, h) = (size.width as f32 * k, size.height as f32 * k);
        let fit = R::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
        if radius > 0.0 {
            self.push_layer(1.0, Some((r, radius)), None);
        }
        unsafe { self.ctx.DrawBitmap(bmp, Some(&self.px(fit)), opacity, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
        if radius > 0.0 {
            self.pop_layer();
        }
    }

    /// `bmp` filling `r`, cut to fit (CSS `object-fit: cover;
    /// object-position: top`).
    pub fn cover(&self, bmp: &ID2D1Bitmap1, r: R) {
        let size = unsafe { bmp.GetPixelSize() };
        if size.width == 0 || size.height == 0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let (bw, bh) = (size.width as f32, size.height as f32);
        let k = (r.w / bw).max(r.h / bh);
        let (sw, sh) = (r.w / k, r.h / k);
        let src = D2D_RECT_F { left: (bw - sw) / 2.0, top: 0.0, right: (bw + sw) / 2.0, bottom: sh };
        unsafe { self.ctx.DrawBitmap(bmp, Some(&self.px(r)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&src), None) };
    }

    /// The loading ring (app.js RING): an arc of 78% of a circle of radius
    /// 4.3 in a 10×10 box, 1.4 wide with round ends, turned by `turn` (0..1).
    pub fn ring(&self, r: R, turn: f32, c: Rgba) {
        let Ok(factory) = (unsafe { self.ctx.GetFactory() }) else { return };
        let s = self.scale;
        let (cx, cy) = ((r.x + self.dx + r.w / 2.0) * s, (r.y + self.dy + r.h / 2.0) * s);
        let rad = 4.3 * s * r.w / 10.0;
        let sweep = 21.07 / 27.02 * std::f32::consts::TAU;
        let a0 = turn * std::f32::consts::TAU;
        let at = |a: f32| windows_numerics::Vector2 { X: cx + rad * a.cos(), Y: cy + rad * a.sin() };
        let Some(brush) = self.brush(c) else { return };
        unsafe {
            let Ok(path) = factory.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(at(a0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: at(a0 + sweep),
                size: D2D_SIZE_F { width: rad, height: rad },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sweep > std::f32::consts::PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            if sink.Close().is_err() {
                return;
            }
            let props = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() };
            let stroke = factory.CreateStrokeStyle(&props, None).ok();
            self.ctx.DrawGeometry(&path, &brush, 1.4 * s * r.w / 10.0, stroke.as_ref());
        }
    }

    /// An SVG path in `r` (its viewBox `vb` square): filled with `fill`
    /// and/or stroked `stroke.1` wide (in viewBox units) with round ends
    /// and joins.
    pub fn path(&self, r: R, vb: f32, segs: &[Seg], fill: Option<Rgba>, stroke: Option<(Rgba, f32)>) {
        use windows::Win32::Graphics::Direct2D::{Common::{D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED}, D2D1_LINE_JOIN_ROUND, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE};
        let Ok(factory) = (unsafe { self.ctx.GetFactory() }) else { return };
        let k = r.w / vb * self.scale;
        let (ox, oy) = ((r.x + self.dx) * self.scale, (r.y + self.dy) * self.scale);
        let pt = |x: f32, y: f32| windows_numerics::Vector2 { X: ox + x * k, Y: oy + y * k };
        unsafe {
            let Ok(path) = factory.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            let mut open = false;
            for seg in segs {
                match *seg {
                    Seg::Move(x, y) => {
                        if open {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        sink.BeginFigure(pt(x, y), D2D1_FIGURE_BEGIN_FILLED);
                        open = true;
                    }
                    Seg::Line(x, y) => sink.AddLine(pt(x, y)),
                    Seg::Arc { x, y, r: rad, large, sweep } => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(x, y),
                        size: D2D_SIZE_F { width: rad * k, height: rad * k },
                        rotationAngle: 0.0,
                        sweepDirection: if sweep { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    }),
                    Seg::Close => {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            if sink.Close().is_err() {
                return;
            }
            if let Some(b) = fill.and_then(|c| self.brush(c)) {
                self.ctx.FillGeometry(&path, &b, None);
            }
            if let Some((c, w)) = stroke {
                let Some(b) = self.brush(c) else { return };
                let props = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() };
                let style = factory.CreateStrokeStyle(&props, None).ok();
                self.ctx.DrawGeometry(&path, &b, w * k, style.as_ref());
            }
        }
    }

    /// CSS `linear-gradient(<angle>deg, stops…)` over `r`, evenly spaced
    /// stops, seen at `opacity`.
    pub fn gradient(&self, r: R, stops: &[Rgba], angle: f32, opacity: f32) {
        if stops.len() < 2 {
            return;
        }
        let d = self.px(r);
        let (w, h) = (d.right - d.left, d.bottom - d.top);
        let a = angle.to_radians();
        let (dx, dy) = (a.sin(), -a.cos());
        let len = (w * a.sin()).abs() + (h * a.cos()).abs();
        let (cx, cy) = (d.left + w / 2.0, d.top + h / 2.0);
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: windows_numerics::Vector2 { X: cx - dx * len / 2.0, Y: cy - dy * len / 2.0 },
            endPoint: windows_numerics::Vector2 { X: cx + dx * len / 2.0, Y: cy + dy * len / 2.0 },
        };
        let n = stops.len() - 1;
        let list: Vec<D2D1_GRADIENT_STOP> = stops.iter().enumerate().map(|(i, c)| D2D1_GRADIENT_STOP { position: i as f32 / n as f32, color: c.d2d() }).collect();
        let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: windows_numerics::Matrix3x2::identity() };
        let rt: &ID2D1RenderTarget = self.ctx;
        unsafe {
            if let Ok(b) = rt.CreateGradientStopCollection(&list, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|c| self.ctx.CreateLinearGradientBrush(&props, Some(&bp), &c)) {
                self.ctx.FillRectangle(&d, &b);
            }
        }
    }

    /// Draw with `m` (in device pixels, about the points given) applied:
    /// a chevron turned, a closing row shrinking.
    pub fn transformed(&mut self, m: windows_numerics::Matrix3x2, f: impl FnOnce(&mut Self)) {
        let mut cur = windows_numerics::Matrix3x2::identity();
        unsafe { self.ctx.GetTransform(&mut cur) };
        let next = m * cur;
        unsafe { self.ctx.SetTransform(&next) };
        f(self);
        unsafe { self.ctx.SetTransform(&cur) };
    }

    /// The centre of `r` in device pixels (for `transformed`).
    pub fn centre(&self, r: R) -> windows_numerics::Vector2 {
        let d = self.px(r);
        windows_numerics::Vector2 { X: (d.left + d.right) / 2.0, Y: (d.top + d.bottom) / 2.0 }
    }

    /// Text width in CSS pixels.
    pub fn width(&self, s: &str, style: &Style) -> f32 {
        self.text.width(s, style)
    }

    /// Wrapped text's height at width `w`, in CSS pixels.
    pub fn height(&self, s: &str, style: &Style, w: f32) -> f32 {
        self.text.height(s, style, w)
    }
}
