//! blumi's own interface, drawn in Rust with Direct2D (Milestone 8). It reads
//! the same state the web page in `ui/` was sent and answers with the same
//! messages, so everything behind it behaves as before; only the drawing and
//! the pointer and keys are new. Each part follows the function of the same
//! name in `ui/app.js`.

// Parts still waiting for the pieces of Milestone 8 that use them.
#![allow(dead_code)]

pub mod anim;
pub mod gfx;
pub mod paint;
pub mod text;
pub mod theme;

use serde_json::{Value, json};
use windows::Win32::{Foundation::POINT, Graphics::Direct2D::ID2D1DeviceContext};

use crate::{
    app::{Rect, Regions},
    engine::{Button, Compositor, Layer, Mouse},
};
use paint::{Painter, R};
use text::Style;
use theme::{Rgba, Theme};

/// Segoe Fluent Icons' characters, as `G` in app.js.
pub mod glyph {
    pub const BACK: char = '\u{E72B}';
    pub const FORWARD: char = '\u{E72A}';
    pub const RELOAD: char = '\u{E72C}';
    pub const STOP: char = '\u{E711}';
    pub const MIN: char = '\u{E921}';
    pub const MAX: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const PLUS: char = '\u{E710}';
    pub const SEARCH: char = '\u{E721}';
    pub const CLOCK: char = '\u{E81C}';
    pub const MORE: char = '\u{E712}';
}

/// The parts of the interface the pointer can be on.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Back,
    Forward,
    Reload,
    More,
    Min,
    Max,
    Close,
    /// The band and other empty frame: drags the window.
    Band,
}

pub struct Native {
    gfx: gfx::Gfx,
    text: text::Text,
    /// The last state from blumi (`S` in app.js).
    s: Value,
    hits: Vec<paint::Hit<Part>>,
    hover: Option<Part>,
    pressed: Option<Part>,
    /// Something changed since it was last drawn.
    pub dirty: bool,
}

/// A state value by key, as `P(k)` in app.js reads a setting.
fn pref<'a>(s: &'a Value, k: &str) -> &'a Value {
    &s["prefs"][k]
}
fn on(v: &Value) -> bool {
    v.as_bool().unwrap_or(false)
}
fn num(v: &Value, d: f32) -> f32 {
    v.as_f64().map(|x| x as f32).unwrap_or(d)
}
fn rect_of(v: &Value) -> R {
    R::new(num(&v["x"], 0.0), num(&v["y"], 0.0), num(&v["w"], 0.0), num(&v["h"], 0.0))
}

/// A door: a 26×26 button with an icon (app.css `.door`).
const DOOR: f32 = 26.0;

impl Native {
    pub fn new(comp: &Compositor, layer: &Layer) -> windows::core::Result<Self> {
        Ok(Native { gfx: gfx::Gfx::new(comp, layer)?, text: text::Text::new()?, s: Value::Null, hits: Vec::new(), hover: None, pressed: None, dirty: true })
    }

    /// A message from blumi, as the web page got them.
    pub fn receive(&mut self, m: &Value) {
        match m["t"].as_str().unwrap_or("") {
            "state" => {
                self.s = m.clone();
                self.text.set_font(pref(&self.s, "font").as_str().unwrap_or(""));
                self.dirty = true;
            }
            _ => {}
        }
    }

    fn sidebar(&self) -> bool {
        on(pref(&self.s, "sidebar"))
    }

    fn theme(&self) -> Theme {
        let s = &self.s;
        let dark = crate::window::dark();
        let edge = self.sidebar() && !on(pref(s, "layout.cards"));
        Theme::new(dark, edge, on(pref(s, "sidebar.roomy")), &self.text.ui_family())
    }

    /// Draw everything again; the regions say where the pointer goes to the
    /// interface and where it drags the window.
    pub fn paint(&mut self, comp: &Compositor, (w, h): (i32, i32), scale: f32) -> Regions {
        self.dirty = false;
        if self.s.is_null() {
            return Regions::default();
        }
        let theme = self.theme();
        let (vw, vh) = (w as f32 / scale, h as f32 / scale);
        let mut hits = Vec::new();
        let hover = self.hover.clone();
        let pressed = self.pressed.clone();
        let s = self.s.clone();
        let text = &self.text;
        let _ = self.gfx.draw(comp, w as u32, h as u32, |ctx: &ID2D1DeviceContext| {
            let mut p = Painter::new(ctx, text, scale);
            let f = Frame { s: &s, t: &theme, hover: hover.as_ref(), pressed: pressed.as_ref(), w: vw, h: vh };
            f.paint(&mut p);
            hits = std::mem::take(&mut p.hits);
        });
        self.hits = hits;
        self.regions(scale)
    }

    /// Where things are, in physical pixels, for the window's hit-testing.
    fn regions(&self, scale: f32) -> Regions {
        let px = |r: &R| Rect { x: (r.x * scale).round() as i32, y: (r.y * scale).round() as i32, w: (r.w * scale).round() as i32, h: (r.h * scale).round() as i32 };
        let mut g = Regions::default();
        for hit in &self.hits {
            let r = px(&hit.r);
            match hit.key {
                Part::Band => g.drag.push(r),
                Part::Min => g.min = Some(r),
                Part::Max => g.max = Some(r),
                Part::Close => g.close = Some(r),
                _ => g.nodrag.push(r),
            }
        }
        g
    }

    fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        self.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.key.clone())
    }

    /// The pointer at `p` (physical pixels): what it hovers changes, and a
    /// click gives the messages to act on, as the web page posted them.
    pub fn mouse(&mut self, m: Mouse, p: POINT, scale: f32) -> Vec<Value> {
        let (x, y) = (p.x as f32 / scale, p.y as f32 / scale);
        let at = if matches!(m, Mouse::Leave) { None } else { self.part_at(x, y) };
        let mut out = Vec::new();
        match m {
            Mouse::Down(Button::Left) => {
                self.pressed = at.clone();
            }
            Mouse::Up(Button::Left) => {
                if let Some(pressed) = self.pressed.take() {
                    if at.as_ref() == Some(&pressed) {
                        out.extend(self.click(&pressed));
                    }
                }
            }
            _ => {}
        }
        if at != self.hover {
            self.hover = at;
            self.dirty = true;
        }
        if matches!(m, Mouse::Down(_) | Mouse::Up(_)) {
            self.dirty = true;
        }
        out
    }

    fn click(&self, part: &Part) -> Vec<Value> {
        let a = active(&self.s);
        let loading = a.map(|t| on(&t["loading"])).unwrap_or(false);
        match part {
            Part::Back if on(&self.s["back"]) => vec![json!({"t": "back", "how": "here"})],
            Part::Forward if on(&self.s["forward"]) => vec![json!({"t": "forward", "how": "here"})],
            Part::Reload if a.map(|t| !on(&t["blank"])).unwrap_or(false) => vec![json!({"t": if loading { "stop" } else { "reload" }})],
            // The window's own buttons act from WM_NC* in window.rs.
            _ => vec![],
        }
    }
}

fn active(s: &Value) -> Option<&Value> {
    let id = s["active"].as_u64()?;
    s["tabs"].as_array()?.iter().find(|t| t["id"].as_u64() == Some(id))
}

/// One drawing of the window's frame and what sits on it.
struct Frame<'a> {
    s: &'a Value,
    t: &'a Theme,
    hover: Option<&'a Part>,
    pressed: Option<&'a Part>,
    /// The window in CSS pixels.
    w: f32,
    h: f32,
}

impl Frame<'_> {
    fn p(&self, k: &str) -> &Value {
        pref(self.s, k)
    }
    fn sidebar(&self) -> bool {
        on(self.p("sidebar"))
    }

    fn paint(&self, p: &mut Painter<Part>) {
        if on(&self.s["fullscreen"]) {
            return; // body.full: only the page
        }
        let t = self.t;
        let cards = self.sidebar() && on(self.p("layout.cards"));
        let e2e = cards && on(&self.s["folded"]) && !on(self.p("sidebar.hides"));
        // The frame round the page's card (#hole's spread shadow).
        p.fill(R::new(0.0, 0.0, self.w, self.h), t.frame);
        p.hit(R::new(0.0, 0.0, self.w, self.h), Part::Band);
        let hole = rect_of(&self.s["hole"]);
        p.clear_round(hole, if cards && !e2e { 10.0 } else { 0.0 });
        if self.sidebar() {
            self.column(p);
        } else {
            self.strip(p);
        }
    }

    /// A door at `r` with `g`; hover and press fills, dimmed when it can't act.
    fn door(&self, p: &mut Painter<Part>, r: R, g: char, size: f32, part: Part, dim: bool) {
        let t = self.t;
        let hot = !dim && self.hover == Some(&part);
        let down = hot && self.pressed == Some(&part);
        let close = part == Part::Close;
        let (fill, ink) = match (close, hot, down) {
            (true, true, true) => (Theme::CLOSE_PRESS, Rgba::hex(0xFFFFFF)),
            (true, true, false) => (Theme::CLOSE_HOVER, Rgba::hex(0xFFFFFF)),
            (_, true, true) => (t.wash, t.ink),
            (_, true, false) => (t.hover, t.ink),
            _ => (Rgba(0.0, 0.0, 0.0, 0.0), t.ink),
        };
        p.round(r, 8.0, fill);
        p.glyph(g, size, r, if dim { ink.alpha(0.5) } else { ink });
        p.hit(r, part);
    }

    /// Back, Forward, Reload (or Stop) and More, as helmDoors() made them.
    fn helm(&self) -> Vec<(char, Part, bool)> {
        let a = active(self.s);
        let mut out = Vec::new();
        if !on(self.p("helm.back.hidden")) {
            out.push((glyph::BACK, Part::Back, !on(&self.s["back"])));
        }
        if !on(self.p("helm.forward.hidden")) {
            out.push((glyph::FORWARD, Part::Forward, !on(&self.s["forward"])));
        }
        if !on(self.p("helm.reload.hidden")) {
            let loading = a.map(|t| on(&t["loading"])).unwrap_or(false);
            let dim = !a.map(|t| !on(&t["blank"])).unwrap_or(false);
            out.push((if loading { glyph::STOP } else { glyph::RELOAD }, Part::Reload, dim));
        }
        out.push((glyph::MORE, Part::More, false));
        out
    }

    fn caps(&self) -> [(char, Part); 3] {
        let max = if on(&self.s["maximized"]) { glyph::RESTORE } else { glyph::MAX };
        [(glyph::MIN, Part::Min), (max, Part::Max), (glyph::CLOSE, Part::Close)]
    }

    /// The column (#col): its band with the window's buttons at the outer
    /// corner and Back, Forward, Reload next to the page.
    fn column(&self, p: &mut Painter<Part>) {
        let t = self.t;
        let folded = on(&self.s["folded"]);
        if folded {
            return; // slid out: piece 2
        }
        let width = num(self.p("sidebar.width"), 232.0);
        let right = self.p("sidebar.position").as_str() == Some("right");
        let x0 = if right { self.w - width } else { 0.0 };
        let edge = !on(self.p("layout.cards"));
        if edge {
            p.fill(R::new(x0, 0.0, width, self.h), t.ground);
            let line = if right { x0 } else { x0 + width - 1.0 };
            p.fill(R::new(line, 0.0, 1.0, self.h), t.hairline);
        }
        // Padding 0 10px; the band 52 high, its doors 4 apart (caps 2).
        let (inner_l, inner_r) = (x0 + 10.0, x0 + width - 10.0);
        let band_y = (52.0 - DOOR) / 2.0;
        let narrow = width < 176.0;
        let caps = self.caps();
        let helm = self.helm();
        let caps_w = 3.0 * DOOR + 2.0 * 2.0;
        if right {
            // Helm at the left, the window's buttons at the right corner.
            let mut x = inner_r - caps_w;
            for (g, part) in caps {
                self.door(p, R::new(x, band_y, DOOR, DOOR), g, 10.0, part, false);
                x += DOOR + 2.0;
            }
        } else {
            // Close at the very corner, then Maximise, Minimise (row-reverse).
            let mut x = inner_l;
            for (g, part) in caps.into_iter().rev() {
                self.door(p, R::new(x, band_y, DOOR, DOOR), g, 10.0, part, false);
                x += DOOR + 2.0;
            }
        }
        let helm_w = helm.len() as f32 * DOOR + (helm.len().saturating_sub(1)) as f32 * 4.0;
        let (mut x, y) = if narrow {
            // Too narrow for both: the helm gets its own row (#col .helmrow).
            (inner_l, 52.0 + (32.0 - DOOR) / 2.0)
        } else if right {
            (inner_l, band_y)
        } else {
            (inner_r - helm_w, band_y)
        };
        for (g, part, dim) in helm {
            self.door(p, R::new(x, y, DOOR, DOOR), g, 11.0, part, dim);
            x += DOOR + 4.0;
        }
        let _ = Style::ui(t.title);
    }

    /// The top strip (#strip): lead, tabs (piece 2), trail and the window's
    /// buttons at the right.
    fn strip(&self, p: &mut Painter<Part>) {
        if on(&self.s["folded"]) {
            return;
        }
        let height = if on(self.p("tabs.compact")) { 36.0 } else { 52.0 };
        let y = (height - DOOR) / 2.0;
        let caps = self.caps();
        let mut x = self.w - 10.0 - (3.0 * DOOR + 2.0 * 2.0);
        for (g, part) in caps {
            self.door(p, R::new(x, y, DOOR, DOOR), g, 10.0, part, false);
            x += DOOR + 2.0;
        }
        let helm = self.helm();
        let helm_w = helm.len() as f32 * DOOR + (helm.len().saturating_sub(1)) as f32 * 4.0;
        let left = on(self.p("toolbar.left"));
        let mut x = if left { 10.0 } else { self.w - 10.0 - (3.0 * DOOR + 4.0) - 8.0 - helm_w };
        for (g, part, dim) in helm {
            self.door(p, R::new(x, y, DOOR, DOOR), g, 11.0, part, dim);
            x += DOOR + 4.0;
        }
    }
}
