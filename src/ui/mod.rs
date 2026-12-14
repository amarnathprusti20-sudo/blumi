//! blumi's own interface, drawn in Rust with Direct2D (Milestone 8). It reads
//! the same state the web page in `ui/` was sent and answers with the same
//! messages, so everything behind it behaves as before; only the drawing and
//! the pointer and keys are new. Each part follows the function of the same
//! name in `ui/app.js`.

// Parts still waiting for the pieces of Milestone 8 that use them.
#![allow(dead_code)]

pub mod anim;
pub mod frame;
pub mod gfx;
pub mod images;
pub mod paint;
pub mod space;
pub mod text;
pub mod theme;

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use serde_json::{Value, json};
use windows::Win32::{Foundation::POINT, Graphics::Direct2D::ID2D1DeviceContext};

use crate::engine::{Button, Compositor, Layer, Mouse};
use anim::{Ease, Fx, Tween};
use frame::{Frame, Out, View};
use images::Images;
use paint::{Painter, R};
use theme::Theme;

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
    /// A pinned extension's button, by key.
    Ext(String),
    Min,
    Max,
    Close,
    /// The column's band: drags the window.
    Band,
    /// The rest of the column, its list's empty part, the strip's.
    Column,
    List,
    Strip,
    Tab(u64),
    /// A tab's close button.
    TabX(u64),
    /// A pinned row in the column (no dragging, no editing).
    PinRow(u64),
    Square(u64),
    NewTab,
    /// The strip's + after the tabs.
    Add,
    Folder(Value),
    /// A live folder's post, by link.
    Post(String),
    Head(Value),
    Space(Value),
    SpaceNew,
    Spread,
    Profile,
    /// The strip's button for the space on screen.
    SpaceDoor,
    Grip,
    /// The address line, shown.
    Line,
}

/// A tab pressed: a click, or a drag once it moves 4 pixels.
struct Press {
    id: u64,
    start: f32,
    was_live: bool,
    moved: bool,
    d: f32,
}

/// The pointer's keys (MK_* of WM_*BUTTON*).
pub const MK_SHIFT: u32 = 0x4;
pub const MK_CONTROL: u32 = 0x8;

pub struct Native {
    gfx: gfx::Gfx,
    text: text::Text,
    images: RefCell<Images>,
    fx: RefCell<Fx>,
    /// The last state from blumi (`S` in app.js).
    s: Value,
    hits: Vec<paint::Hit<Part>>,
    hover: Option<Part>,
    pressed: Option<Part>,
    middle: Option<Part>,
    /// What the last drawing found out.
    out: Out,
    born: Instant,
    /// Slid out from the folded edge, and its motion: from, to (px hidden), tween.
    slide: bool,
    slide_tw: Option<(f32, f32, Tween)>,
    /// Ctrl+S under way: the card, its radius, how far (eased), folding.
    fold: Option<(R, f32, f32, bool)>,
    fold_panel: bool,
    scroll_to: f32,
    strip_to: f32,
    press: Option<Press>,
    /// The sidebar's edge dragged: the width last sent.
    grip: Option<f32>,
    ghosts: Vec<(Value, R, Tween)>,
    moves: HashMap<String, (f32, f32, Tween)>,
    /// Where things were before a tab closed: the next drawing slides from it.
    slide_from: Option<HashMap<String, R>>,
    size: (f32, f32),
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
fn active(s: &Value) -> Option<&Value> {
    let id = s["active"].as_u64()?;
    s["tabs"].as_array()?.iter().find(|t| t["id"].as_u64() == Some(id))
}
fn css(r: &R) -> Value {
    json!({"x": r.x, "y": r.y, "w": r.w, "h": r.h})
}

impl Native {
    pub fn new(comp: &Compositor, layer: &Layer) -> windows::core::Result<Self> {
        Ok(Native {
            gfx: gfx::Gfx::new(comp, layer)?,
            text: text::Text::new()?,
            images: RefCell::new(Images::new()),
            fx: RefCell::default(),
            s: Value::Null,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            middle: None,
            out: Out::default(),
            born: Instant::now(),
            slide: false,
            slide_tw: None,
            fold: None,
            fold_panel: true,
            scroll_to: 0.0,
            strip_to: 0.0,
            press: None,
            grip: None,
            ghosts: Vec::new(),
            moves: HashMap::new(),
            slide_from: None,
            size: (0.0, 0.0),
            dirty: true,
        })
    }

    fn sidebar(&self) -> bool {
        on(pref(&self.s, "sidebar"))
    }

    /// How far the column or strip goes to be out of sight.
    fn away(&self) -> f32 {
        if self.sidebar() {
            num(pref(&self.s, "sidebar.width"), 232.0) + 8.0
        } else if on(pref(&self.s, "tabs.compact")) {
            36.0
        } else {
            52.0
        }
    }

    /// A message from blumi, as the web page got them.
    pub fn receive(&mut self, m: &Value) {
        match m["t"].as_str().unwrap_or("") {
            "state" => {
                // A tab gone: its row fades where it was, the others slide up (closingStart).
                let had: Vec<u64> = self.s["tabs"].as_array().map(|a| a.iter().filter_map(|t| t["id"].as_u64()).collect()).unwrap_or_default();
                let now: Vec<u64> = m["tabs"].as_array().map(|a| a.iter().filter_map(|t| t["id"].as_u64()).collect()).unwrap_or_default();
                let gone: Vec<u64> = had.into_iter().filter(|id| !now.contains(id)).collect();
                if !gone.is_empty() && anim::motion_on() {
                    for id in &gone {
                        let row = self.out.layout.get(&format!("tab:{id}")).copied();
                        let tab = self.s["tabs"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_u64() == Some(*id))).cloned();
                        if let (Some(r), Some(t)) = (row, tab) {
                            self.ghosts.push((t, r, Tween::new(180, Ease::EASE_OUT)));
                        }
                    }
                    self.slide_from = Some(self.out.layout.clone());
                }
                if let Some(p) = &self.press {
                    if !now.contains(&p.id) {
                        self.press = None;
                    }
                }
                self.s = m.clone();
                if !on(&self.s["folded"]) {
                    self.slide = false;
                    self.slide_tw = None;
                }
                self.text.set_font(pref(&self.s, "font").as_str().unwrap_or(""));
                self.dirty = true;
            }
            "slide" => {
                let away = self.away();
                let at = self.slide_shift();
                if on(&m["on"]) {
                    if !self.slide || self.slide_tw.is_some_and(|t| t.1 > 0.0) {
                        let from = if self.slide { at } else { away };
                        self.slide = true;
                        self.slide_tw = Some((from, 0.0, Tween::new(220, Ease::SLIDE)));
                    }
                } else if self.slide {
                    self.slide_tw = Some((at, away, Tween::new(160, Ease::EASE_IN)));
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    /// The sliding panel's distance from where it rests, now.
    fn slide_shift(&self) -> f32 {
        match &self.slide_tw {
            Some((a, b, t)) => anim::mix(*a, *b, t.value()),
            None => 0.0,
        }
    }

    /// Ctrl+S under way (blumi's own frame of it: the page moves alike).
    /// `hole` in CSS px; `e` how far, eased; `folding` away or back.
    pub fn fold_frame(&mut self, hole: R, radius: f32, e: f32, folding: bool) {
        if self.fold.is_none() {
            // Slid out when Ctrl+S came: it doesn't fold away, it's just gone.
            self.fold_panel = !self.slide;
        }
        self.fold = Some((hole, radius, e, folding));
        self.dirty = true;
    }

    pub fn fold_done(&mut self) {
        self.fold = None;
        self.dirty = true;
    }

    /// Still moving: blumi draws again on the next frame.
    pub fn animating(&self) -> bool {
        self.fx.borrow().busy.get() || self.slide_tw.is_some() || !self.ghosts.is_empty() || !self.moves.is_empty() || self.out.spinning
    }

    /// The pointer's shape over the interface, if not the arrow.
    pub fn cursor(&self) -> Option<windows::core::PCWSTR> {
        use windows::Win32::UI::WindowsAndMessaging::IDC_SIZEWE;
        (self.grip.is_some() || self.hover == Some(Part::Grip)).then_some(IDC_SIZEWE)
    }

    fn view(&mut self) -> View {
        let folded = on(&self.s["folded"]);
        // A slide that has finished going away.
        if let Some((_, to, t)) = self.slide_tw {
            if t.done() {
                self.slide_tw = None;
                if to > 0.0 {
                    self.slide = false;
                }
            }
        }
        self.ghosts.retain(|g| !g.2.done());
        self.moves.retain(|_, m| !m.2.done());
        let folding = self.fold.filter(|_| self.fold_panel);
        let (shift, alpha) = match folding {
            Some((_, _, e, away)) => {
                let k = if away { e } else { 1.0 - e };
                let size = if self.sidebar() { self.away() - 8.0 } else { self.away() };
                (k * size, 1.0 - 0.6 * k)
            }
            None if folded && self.slide => (self.slide_shift(), 1.0),
            None => (0.0, 1.0),
        };
        let max_scroll = self.out.list.map(|(r, c)| (c - r.h).max(0.0)).unwrap_or(0.0);
        self.scroll_to = self.scroll_to.clamp(0.0, max_scroll);
        let max_strip = self.out.tabs.map(|(r, c)| (c - r.w).max(0.0)).unwrap_or(0.0);
        self.strip_to = self.strip_to.clamp(0.0, max_strip);
        let mut fx = self.fx.borrow_mut();
        let scroll = fx.get("scroll", self.scroll_to, 150, Ease::EASE_OUT);
        let strip_scroll = fx.get("strip", self.strip_to, 150, Ease::EASE_OUT);
        View {
            hole: self.fold.map(|f| (f.0, f.1)),
            shift,
            alpha,
            shown: !folded || self.slide || folding.is_some(),
            slid: folded && self.slide && folding.is_none(),
            scroll,
            strip_scroll,
            drag: self.press.as_ref().filter(|p| p.moved).map(|p| (p.id, p.d)),
            moves: self.moves.iter().map(|(k, (dx, dy, t))| (k.clone(), (dx * (1.0 - t.value()), dy * (1.0 - t.value())))).collect(),
            ghosts: self.ghosts.iter().map(|(t, r, tw)| (t.clone(), *r, tw.value())).collect(),
            grip_on: self.grip.is_some(),
            clock: self.born.elapsed().as_secs_f32(),
        }
    }

    fn theme(&self) -> Theme {
        let s = &self.s;
        let dark = crate::window::dark();
        let edge = self.sidebar() && !on(pref(s, "layout.cards"));
        Theme::new(dark, edge, on(pref(s, "sidebar.roomy")), &self.text.ui_family())
    }

    /// Draw everything again; the answer is the regions message the web
    /// page sent (where the pointer goes to the interface, where it drags
    /// the window, the folded sidebar's edge), in CSS px.
    pub fn paint(&mut self, comp: &Compositor, (w, h): (i32, i32), scale: f32) -> Option<Value> {
        self.dirty = false;
        if self.s.is_null() {
            return None;
        }
        self.fx.borrow().busy.set(false);
        let theme = self.theme();
        let (vw, vh) = (w as f32 / scale, h as f32 / scale);
        self.size = (vw, vh);
        let view = self.view();
        let mut hits = Vec::new();
        let mut out = Out::default();
        let s = &self.s;
        let text = &self.text;
        let (hover, pressed) = (self.hover.clone(), self.pressed.clone());
        let (fx, images) = (&self.fx, &self.images);
        let _ = self.gfx.draw(comp, w as u32, h as u32, |ctx: &ID2D1DeviceContext| {
            images.borrow_mut().use_device(ctx);
            let mut p = Painter::new(ctx, text, scale, theme.dark);
            let f = Frame { s, t: &theme, hover: hover.as_ref(), pressed: pressed.as_ref(), fx, images, view: &view, w: vw, h: vh };
            f.paint(&mut p, &mut out);
            hits = std::mem::take(&mut p.hits);
        });
        self.hits = hits;
        // After a tab closed, what moved slides from where it was.
        if let Some(was) = self.slide_from.take() {
            for (k, r) in &out.layout {
                if let Some(o) = was.get(k) {
                    let (dx, dy) = (o.x - r.x, o.y - r.y);
                    if dx.abs() > 0.5 || dy.abs() > 0.5 {
                        self.moves.insert(k.clone(), (dx, dy, Tween::new(180, Ease::SLIDE)));
                    }
                }
            }
            if !self.moves.is_empty() {
                self.dirty = true;
            }
        }
        self.out = out;
        // The pointer may be on something else now (a row slid under it).
        Some(self.regions())
    }

    /// sendRegions.
    fn regions(&self) -> Value {
        let o = &self.out;
        let list = |v: &[R]| v.iter().map(css).collect::<Vec<_>>();
        let mut capture = Vec::new();
        if self.slide {
            if let Some(p) = &o.panel {
                capture.push(css(p));
            }
        }
        let mut v = json!({
            "t": "regions",
            "drag": list(&o.drag),
            "nodrag": list(&o.nodrag),
            "capture": capture,
            "min": o.min.as_ref().map(css),
            "max": o.max.as_ref().map(css),
            "close": o.close.as_ref().map(css),
            "full": false,
        });
        if on(&self.s["folded"]) && !on(&self.s["fullscreen"]) {
            let side = if self.sidebar() { if pref(&self.s, "sidebar.position").as_str() == Some("right") { "right" } else { "left" } } else { "top" };
            let w = if self.sidebar() && on(pref(&self.s, "layout.cards")) { 8 } else { 6 };
            let panel = if self.slide { o.panel.as_ref().map(css) } else { None };
            v["edge"] = json!({"side": side, "w": w, "panel": panel, "hold": false});
        }
        if on(&self.s["fullscreen"]) {
            return json!({"t": "regions", "drag": [], "nodrag": [], "capture": [], "min": null, "max": null, "close": null, "full": false});
        }
        v
    }

    fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        self.hits.iter().rev().find(|h| h.r.contains(x, y)).map(|h| h.key.clone())
    }

    /// The pointer at `p` (physical pixels) with `keys` (MK_*): what it
    /// hovers changes, and it gives the messages to act on, as the web
    /// page posted them.
    pub fn mouse(&mut self, m: Mouse, p: POINT, scale: f32, keys: u32) -> Vec<Value> {
        let (x, y) = (p.x as f32 / scale, p.y as f32 / scale);
        let at = if matches!(m, Mouse::Leave) { None } else { self.part_at(x, y) };
        let vertical = self.sidebar();
        let mut out = Vec::new();
        match m {
            Mouse::Move => {
                if let Some(press) = &mut self.press {
                    let d = (if vertical { y } else { x }) - press.start;
                    if press.moved || d.abs() >= 4.0 {
                        press.moved = true;
                        press.d = d;
                        self.dirty = true;
                    }
                }
                if let Some(last) = self.grip {
                    let right = pref(&self.s, "sidebar.position").as_str() == Some("right");
                    let w = (if right { self.size.0 - x } else { x }).clamp(120.0, 440.0).round();
                    if w != last {
                        self.grip = Some(w);
                        out.push(json!({"t": "sidebarWidth", "w": w}));
                    }
                }
            }
            Mouse::Down(Button::Left) | Mouse::Double(Button::Left) => {
                self.pressed = at.clone();
                match &at {
                    Some(Part::Tab(id)) => {
                        let was_live = self.s["active"].as_u64() == Some(*id);
                        self.press = Some(Press { id: *id, start: if vertical { y } else { x }, was_live, moved: false, d: 0.0 });
                        if !was_live {
                            out.push(json!({"t": "activate", "id": id})); // selected on mouse-down
                        }
                    }
                    Some(Part::PinRow(id)) | Some(Part::Square(id)) => out.push(json!({"t": "activate", "id": id})),
                    Some(Part::Grip) => self.grip = Some(num(pref(&self.s, "sidebar.width"), 232.0)),
                    _ => {}
                }
                if matches!(m, Mouse::Double(_)) {
                    match &at {
                        Some(Part::List | Part::Strip) => out.push(json!({"t": "newTab"})),
                        Some(Part::Grip) => {
                            self.grip = None;
                            out.push(json!({"t": "sidebarWidth", "w": 232, "done": true}));
                        }
                        _ => {}
                    }
                }
            }
            Mouse::Up(Button::Left) => {
                if let Some(w) = self.grip.take() {
                    out.push(json!({"t": "sidebarWidth", "w": w, "done": true}));
                }
                let pressed = self.pressed.take();
                if let Some(press) = self.press.take() {
                    if press.moved {
                        out.extend(self.drop(press.id, if vertical { y } else { x }));
                    } else if press.was_live {
                        // The live tab: edit its address (Milestone 8, piece 3).
                    }
                } else if let Some(pressed) = pressed {
                    if at.as_ref() == Some(&pressed) {
                        out.extend(self.click(&pressed, keys));
                    }
                }
            }
            Mouse::Down(Button::Middle) | Mouse::Double(Button::Middle) => self.middle = at.clone(),
            Mouse::Up(Button::Middle) => {
                let tab = |p: &Option<Part>| match p {
                    Some(Part::Tab(id) | Part::TabX(id) | Part::PinRow(id)) => Some(*id),
                    _ => None,
                };
                if let (Some(a), Some(b)) = (tab(&self.middle.take()), tab(&at)) {
                    if a == b {
                        out.push(json!({"t": "close", "id": a}));
                    }
                }
            }
            Mouse::Wheel(d) | Mouse::HWheel(d) => {
                let by = -(d as f32) / 120.0 * 100.0;
                if let Some((r, _)) = self.out.list.filter(|(r, _)| r.contains(x, y)) {
                    let _ = r;
                    if matches!(m, Mouse::Wheel(_)) {
                        self.scroll_to += by;
                    }
                } else if self.out.tabs.is_some_and(|(r, _)| r.contains(x, y)) {
                    // Sideways in the strip, the wheel either way.
                    self.strip_to += if matches!(m, Mouse::HWheel(_)) { -by } else { by };
                }
                self.dirty = true;
            }
            _ => {}
        }
        if at != self.hover {
            self.hover = at;
            self.dirty = true;
        }
        if matches!(m, Mouse::Down(_) | Mouse::Up(_) | Mouse::Double(_)) {
            self.dirty = true;
        }
        out
    }

    /// A dragged tab let go at `pos`: it goes before the row whose middle
    /// is past the pointer (tabDown's up).
    fn drop(&self, id: u64, pos: f32) -> Vec<Value> {
        let vertical = self.sidebar();
        let others: Vec<&(u64, R)> = self.out.rows.iter().filter(|r| r.0 != id).collect();
        let to = others.iter().position(|(_, r)| pos < if vertical { r.y + r.h / 2.0 } else { r.x + r.w / 2.0 }).unwrap_or(others.len());
        let before = others.get(to).map(|r| json!(r.0)).unwrap_or(Value::Null);
        vec![json!({"t": "move", "id": id, "to": to, "before": before})]
    }

    fn click(&self, part: &Part, keys: u32) -> Vec<Value> {
        let a = active(&self.s);
        let loading = a.map(|t| on(&t["loading"])).unwrap_or(false);
        // Ctrl: in a new tab behind; Ctrl+Shift: in front.
        let how = if keys & MK_CONTROL != 0 { if keys & MK_SHIFT != 0 { "new" } else { "background" } } else { "here" };
        match part {
            Part::Back if on(&self.s["back"]) => vec![json!({"t": "back", "how": how})],
            Part::Forward if on(&self.s["forward"]) => vec![json!({"t": "forward", "how": how})],
            Part::Reload if a.map(|t| !on(&t["blank"])).unwrap_or(false) => vec![json!({"t": if loading { "stop" } else { "reload" }})],
            Part::Ext(key) => {
                let x = self.s["extensions"].as_array().and_then(|l| l.iter().find(|x| x["key"].as_str() == Some(key)));
                match x {
                    Some(x) if on(&x["popup"]) => vec![json!({"t": "extPress", "key": key})],
                    // "has no button page": the notice comes with piece 4.
                    _ => vec![],
                }
            }
            Part::TabX(id) => vec![json!({"t": "close", "id": id})],
            Part::NewTab | Part::Add => vec![json!({"t": "newTab"})],
            Part::Folder(id) => {
                let shut = self.s["folders"].as_array().and_then(|l| l.iter().find(|f| f["id"] == *id)).map(|f| on(&f["collapsed"])).unwrap_or(false);
                vec![json!({"t": "folderEdit", "id": id, "collapsed": !shut})]
            }
            Part::Post(link) => vec![json!({"t": "go", "text": link, "how": "new", "shift": false})],
            Part::Head(id) => {
                let shut = self.s["groups"].as_array().and_then(|l| l.iter().find(|g| g["id"] == *id)).map(|g| on(&g["collapsed"])).unwrap_or(false);
                vec![json!({"t": "groupEdit", "group": id, "collapsed": !shut})]
            }
            Part::Space(id) => vec![json!({"t": "spaceGo", "id": id})],
            Part::Spread => vec![json!({"t": "spread"})],
            // More, the space card, the profile and space menus, the
            // address line: Milestone 8, pieces 3 and 4. The window's own
            // buttons act from WM_NC* in window.rs.
            _ => vec![],
        }
    }
}
