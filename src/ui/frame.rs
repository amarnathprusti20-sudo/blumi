//! The window's frame and what sits on it: the column (#col) or the strip
//! (#strip), with the tabs, pins, folders, groups and spaces, as app.css
//! lays them out and app.js's render functions fill them.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::Value;

use super::{
    Part, active, glyph,
    anim::{Ease, Fx},
    edit::Edit,
    field::{Field, Kind, Rename, Row, Typing, Which},
    images::Images,
    num, on, pref,
    paint::{Painter, R},
    rect_of,
    space::{self, Wash},
    text::{Align, Style},
    theme::{Rgba, Theme},
};

/// A door: a 26×26 button with an icon (app.css `.door`).
pub const DOOR: f32 = 26.0;

/// The interface's own state that the drawing needs (`ui` in app.js).
#[derive(Default)]
pub struct View {
    /// The page's card while Ctrl+S moves it (CSS px, corner radius).
    pub hole: Option<(R, f32)>,
    /// The column or strip moved from where it rests (sliding or folding)
    /// and how opaque it is.
    pub shift: f32,
    pub alpha: f32,
    /// It is drawn at all (unfolded, slid out, or folding away).
    pub shown: bool,
    /// Slid out over the page from the folded edge.
    pub slid: bool,
    /// The column's list scrolled by, and the strip's tabs.
    pub scroll: f32,
    pub strip_scroll: f32,
    /// The tab being dragged, and by how far along the list.
    pub drag: Option<(u64, f32)>,
    /// Rows sliding into place after a tab closed: key → offset now.
    pub moves: HashMap<String, (f32, f32)>,
    /// Closed tabs fading where they were: the tab, its row, how far (0..1).
    pub ghosts: Vec<(Value, R, f32)>,
    /// The sidebar's edge is being dragged.
    pub grip_on: bool,
    /// Seconds, for the loading ring's turn.
    pub clock: f32,
}

/// What a drawing found out, for the pointer and the next drawing.
#[derive(Default)]
pub struct Out {
    /// The regions message, as sendRegions made it (CSS px).
    pub drag: Vec<R>,
    pub nodrag: Vec<R>,
    pub capture: Vec<R>,
    pub min: Option<R>,
    pub max: Option<R>,
    pub close: Option<R>,
    /// Where each row, group head and New tab row rests (closing slides).
    pub layout: HashMap<String, R>,
    /// The tab rows a dragged tab can go between, in order.
    pub rows: Vec<(u64, R)>,
    /// The list's box and how tall its content is; the same for the strip's tabs.
    pub list: Option<(R, f32)>,
    pub tabs: Option<(R, f32)>,
    /// The column or strip where it rests.
    pub panel: Option<R>,
    /// The list under an inline or line field (#pop), and what it hangs from.
    pub pop: Option<R>,
    pub anchor: Option<R>,
    /// A loading ring is turning.
    pub spinning: bool,
}

/// One drawing of the window's frame and what sits on it.
pub struct Frame<'a> {
    pub s: &'a Value,
    pub t: &'a Theme,
    pub hover: Option<&'a Part>,
    pub pressed: Option<&'a Part>,
    pub fx: &'a RefCell<Fx>,
    pub images: &'a RefCell<Images>,
    pub view: &'a View,
    pub typing: Typing<'a>,
    /// The window in CSS pixels.
    pub w: f32,
    pub h: f32,
}

/// What a list holds, top to bottom.
enum Item<'a> {
    NewTab,
    Head(&'a Value, usize),
    Tab(&'a Value),
    Folder(&'a Value, usize),
    Post(&'a Value, usize),
    PinRow(&'a Value, usize),
}

impl Item<'_> {
    fn key(&self) -> String {
        match self {
            Item::NewTab => "new".into(),
            Item::Head(g, _) => format!("head:{}", g["id"]),
            Item::Tab(t) | Item::PinRow(t, _) => format!("tab:{}", t["id"]),
            Item::Folder(f, _) => format!("folder:{}", f["id"]),
            Item::Post(p, _) => format!("post:{}", p["link"]),
        }
    }
}

fn group_of<'a>(s: &'a Value, t: &Value) -> Option<&'a Value> {
    if t["group"].is_null() {
        return None;
    }
    s["groups"].as_array()?.iter().find(|g| g["id"] == t["group"])
}

/// `rgba(var(--rgb), a)`: black in light, white in dark.
fn rgb(t: &Theme, a: f32) -> Rgba {
    Rgba::ink(if t.dark { 1.0 } else { 0.0 }, a)
}

impl<'a> Frame<'a> {
    fn p(&self, k: &str) -> &Value {
        pref(self.s, k)
    }
    fn sidebar(&self) -> bool {
        on(self.p("sidebar"))
    }
    fn hot(&self, part: &Part) -> bool {
        self.hover == Some(part)
    }
    fn fade(&self, key: &str, to: f32, ms: u64) -> f32 {
        self.fx.borrow_mut().get(key, to, ms, Ease::LINEAR)
    }
    fn letters(&self) -> bool {
        self.p("glyph").as_str() == Some("letters")
    }

    pub fn paint(&self, p: &mut Painter<Part>, out: &mut Out) {
        if on(&self.s["fullscreen"]) {
            return; // body.full: only the page
        }
        let t = self.t;
        let cards = self.sidebar() && on(self.p("layout.cards"));
        let e2e = cards && on(&self.s["folded"]) && !on(self.p("sidebar.hides"));
        let whole = R::new(0.0, 0.0, self.w, self.h);
        // The frame round the page's card, with the space's colour.
        let mut frame = t.frame;
        let wash = space::wash(self.s, t.frame, t.dark);
        if let Wash::Frame(c) = wash {
            frame = c;
        }
        p.fill(whole, frame);
        if let Wash::Gradient(stops, angle, opacity) = &wash {
            p.gradient(whole, stops, *angle, *opacity);
        }
        let (hole, radius) = self.view.hole.unwrap_or((rect_of(&self.s["hole"]), if cards && !e2e { 10.0 } else { 0.0 }));
        p.clear_round(hole, radius);
        self.page_row(p, out);
        self.blank_page(p, out);
        if self.sidebar() {
            self.column(p, out, frame);
        } else {
            self.strip(p, out, frame);
        }
        self.float(p, out);
        self.pop(p, out);
    }

    // ---- doors

    /// A door at `r` with `g`; hover and press fills, dimmed when it can't act.
    fn door(&self, p: &mut Painter<Part>, r: R, g: &str, size: f32, part: Part, dim: bool) {
        let t = self.t;
        let hot = !dim && self.hot(&part);
        let down = hot && self.pressed == Some(&part);
        let close = part == Part::Close;
        let key = format!("door:{part:?}");
        let level = self.fade(&key, if down { 2.0 } else if hot { 1.0 } else { 0.0 }, 120);
        let (fill, ink) = if close {
            let fill = if level > 1.0 { Theme::CLOSE_PRESS } else { Theme::CLOSE_HOVER.alpha(level) };
            (fill, mix(t.ink, Rgba::hex(0xFFFFFF), level.min(1.0)))
        } else if level > 1.0 {
            (mix(t.hover, t.wash, level - 1.0), t.ink)
        } else {
            (t.hover.alpha(level), t.ink)
        };
        p.round(r, 8.0, fill);
        p.text(g, &Style::glyph(size), r, if dim { ink.alpha(0.5) } else { ink });
        if !dim {
            p.hit(r, part);
        }
    }

    /// An extension's button: its icon, or its name's first letter.
    fn ext_door(&self, p: &mut Painter<Part>, r: R, x: &Value) {
        let part = Part::Ext(x["key"].as_str().unwrap_or("").to_string());
        self.door(p, r, "", 11.0, part, false);
        let icon = x["icon"].as_str().unwrap_or("");
        let bmp = self.images.borrow_mut().get(p.ctx, icon);
        match bmp {
            Some(b) => p.image(&b, R::new(r.x + 5.0, r.y + 5.0, 16.0, 16.0), 0.0, 1.0),
            None => {
                let letter: String = x["name"].as_str().unwrap_or("?").chars().next().unwrap_or('?').to_uppercase().collect();
                p.text(&letter, &Style::ui(11.0).align(Align::Center), r, self.t.ink);
            }
        }
    }

    /// Back, Forward, Reload (or Stop), the pinned extensions and More, as
    /// helmDoors() made them; each with its icon and whether it's dim.
    fn helm(&self) -> Vec<(String, Part, bool, Option<&Value>)> {
        let a = active(self.s);
        let mut out = Vec::new();
        if !on(self.p("helm.back.hidden")) {
            out.push((glyph::BACK.to_string(), Part::Back, !on(&self.s["back"]), None));
        }
        if !on(self.p("helm.forward.hidden")) {
            out.push((glyph::FORWARD.to_string(), Part::Forward, !on(&self.s["forward"]), None));
        }
        if !on(self.p("helm.reload.hidden")) {
            let loading = a.map(|t| on(&t["loading"])).unwrap_or(false);
            let dim = !a.map(|t| !on(&t["blank"])).unwrap_or(false);
            out.push(((if loading { glyph::STOP } else { glyph::RELOAD }).to_string(), Part::Reload, dim, None));
        }
        for x in self.s["extensions"].as_array().into_iter().flatten().filter(|x| on(&x["pinned"])) {
            out.push((String::new(), Part::Ext(x["key"].as_str().unwrap_or("").to_string()), false, Some(x)));
        }
        out.push((glyph::MORE.to_string(), Part::More, false, None));
        out
    }

    fn helm_doors(&self, p: &mut Painter<Part>, out: &mut Out, mut x: f32, y: f32) {
        for (g, part, dim, ext) in self.helm() {
            let r = R::new(x, y, DOOR, DOOR);
            match ext {
                Some(e) => self.ext_door(p, r, e),
                None => self.door(p, r, &g, 11.0, part, dim),
            }
            out.nodrag.push(r.moved(p.dx, p.dy));
            x += DOOR + 4.0;
        }
    }

    fn helm_width(&self) -> f32 {
        let n = self.helm().len() as f32;
        n * DOOR + (n - 1.0).max(0.0) * 4.0
    }

    /// Minimise, Maximise (or Restore) and Close from `x`, in that order or
    /// reversed (the column's left corner).
    fn caps(&self, p: &mut Painter<Part>, out: &mut Out, x: f32, y: f32, reverse: bool) {
        let max = if on(&self.s["maximized"]) { glyph::RESTORE } else { glyph::MAX };
        let mut caps = vec![(glyph::MIN, Part::Min), (max, Part::Max), (glyph::CLOSE, Part::Close)];
        if reverse {
            caps.reverse();
        }
        let mut x = x;
        for (g, part) in caps {
            let r = R::new(x, y, DOOR, DOOR);
            self.door(p, r, &g.to_string(), 10.0, part.clone(), false);
            let at = Some(r.moved(p.dx, p.dy));
            match part {
                Part::Min => out.min = at,
                Part::Max => out.max = at,
                _ => out.close = at,
            }
            x += DOOR + 2.0;
        }
    }

    // ---- the column

    fn column(&self, p: &mut Painter<Part>, out: &mut Out, frame: Rgba) {
        let t = self.t;
        let v = self.view;
        let width = num(self.p("sidebar.width"), 232.0);
        let right = self.p("sidebar.position").as_str() == Some("right");
        let rest = if v.slid {
            R::new(if right { self.w - 8.0 - width } else { 8.0 }, 8.0, width, self.h - 16.0)
        } else {
            R::new(if right { self.w - width } else { 0.0 }, 0.0, width, self.h)
        };
        if !v.shown {
            return;
        }
        out.panel = Some(rest);
        p.dx = if right { v.shift } else { -v.shift };
        let faded = v.alpha < 1.0;
        if faded {
            p.push_layer(v.alpha, None, None);
        }
        let edge = !on(self.p("layout.cards"));
        if v.slid {
            p.shadow(rest, 12.0, 10.0, 40.0, 0.18);
            p.round(rest.inset(-1.0), 13.0, t.hairline);
            p.round(rest, 12.0, frame);
            if edge {
                p.push_layer(1.0, Some((rest, 12.0)), None);
                p.fill(R::new(if right { rest.x } else { rest.right() - 1.0 }, rest.y, 1.0, rest.h), t.hairline);
                p.pop_layer();
            }
        } else if edge {
            p.fill(rest, t.ground);
            p.fill(R::new(if right { rest.x } else { rest.right() - 1.0 }, 0.0, 1.0, self.h), t.hairline);
        }
        p.hit(rest, Part::Column);
        let (x0, cw) = (rest.x + 10.0, width - 20.0);
        let mut y = rest.y;

        // The band: the window's buttons at the outer corner, the helm by the page.
        let band = R::new(x0, y, cw, 52.0);
        p.hit(band, Part::Band);
        out.drag.push(band.moved(p.dx, p.dy));
        let narrow = width < 176.0;
        let dy = y + (52.0 - DOOR) / 2.0;
        let caps_w = 3.0 * DOOR + 4.0;
        if right {
            self.caps(p, out, x0 + cw - caps_w, dy, false);
        } else {
            self.caps(p, out, x0, dy, true);
        }
        if !narrow {
            let hx = if right { x0 } else { x0 + cw - self.helm_width() };
            self.helm_doors(p, out, hx, dy);
        }
        y += 52.0;
        if narrow {
            self.helm_doors(p, out, x0, y + (32.0 - DOOR) / 2.0);
            y += 32.0;
        }

        // The address line, if it's shown here.
        let line_here = on(self.p("address.shown")) && !(self.p("address.place").as_str() == Some("page") && on(self.p("layout.cards")));
        if line_here {
            let r = R::new(x0, y, cw, t.row);
            self.line(p, out, r);
            y += t.row + 6.0;
        }

        // Pins: squares in a grid, then the pinned rows and folders.
        let sv: &'a Value = self.s;
        let tabs: Vec<&'a Value> = sv["tabs"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let squares: Vec<&Value> = tabs.iter().copied().filter(|t| t["pin"].is_object() && !on(&t["pin"]["row"])).collect();
        if !squares.is_empty() {
            let n = (((cw + 6.0) / 50.0).floor() as usize).max(1);
            let col_w = (cw - 6.0 * (n - 1) as f32) / n as f32;
            for (i, tab) in squares.iter().enumerate() {
                let r = R::new(x0 + (i % n) as f32 * (col_w + 6.0), y + (i / n) as f32 * 46.0, col_w, 40.0);
                self.square(p, tab, r);
            }
            let rows = squares.len().div_ceil(n);
            y += rows as f32 * 46.0 - 6.0 + 6.0;
        }
        let pin_items = self.pin_items(&tabs);
        if !pin_items.is_empty() || !squares.is_empty() {
            let mut yy = y;
            for (i, it) in pin_items.iter().enumerate() {
                if i > 0 {
                    yy += 2.0;
                }
                self.item(p, out, it, R::new(x0, yy, cw, t.row), false);
                yy += t.row;
            }
            let bottom = yy + 6.0;
            p.fill(R::new(x0, bottom, cw, 1.0), t.hairline);
            y = bottom + 1.0 + 6.0;
        }

        // The list of tabs, scrolled, and the spaces at the foot.
        let foot = R::new(x0, rest.bottom() - 40.0, cw, 40.0);
        let list = R::new(x0, y, cw, (foot.y - y).max(0.0));
        p.hit(list, Part::List);
        let items = self.list_items(&tabs, true);
        let content = self.list(p, out, &items, list, v.scroll, true);
        out.list = Some((list, content));
        self.spaces(p, out, foot);

        // The edge that resizes it.
        if !v.slid {
            let g = R::new(if right { rest.x - 6.0 } else { rest.right() - 6.0 }, rest.y, 12.0, rest.h);
            let on_grip = self.hot(&Part::Grip) || v.grip_on;
            let k = self.fade("grip", if on_grip { 1.0 } else { 0.0 }, 150);
            let ph = 28.0 + 12.0 * k;
            p.round(R::new(g.x + 4.0, g.y + (g.h - ph) / 2.0, 4.0, ph), 2.0, t.faint_ink.alpha(k));
            p.hit(g, Part::Grip);
        }
        if faded {
            p.pop_layer();
        }
        p.dx = 0.0;
    }

    /// The pinned rows and folders (renderPins' walk), depth for each.
    fn pin_items(&self, tabs: &[&'a Value]) -> Vec<Item<'a>> {
        let sv: &'a Value = self.s;
        let folders: Vec<&'a Value> = sv["folders"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let listed: Vec<&'a Value> = tabs.iter().copied().filter(|t| t["pin"].is_object() && on(&t["pin"]["row"])).collect();
        let mut out = Vec::new();
        fn walk<'c>(parent: &Value, depth: usize, folders: &[&'c Value], listed: &[&'c Value], out: &mut Vec<Item<'c>>) {
            for f in folders.iter().filter(|f| f["parent"] == *parent || (parent.is_null() && f["parent"].is_null())) {
                out.push(Item::Folder(f, depth));
                if on(&f["collapsed"]) {
                    continue;
                }
                if on(&f["feed"]) {
                    for it in f["items"].as_array().into_iter().flatten() {
                        out.push(Item::Post(it, depth));
                    }
                    continue;
                }
                walk(&f["id"], depth + 1, folders, listed, out);
            }
            for t in listed.iter().filter(|t| t["pin"]["folder"] == *parent || (parent.is_null() && t["pin"]["folder"].is_null())) {
                out.push(Item::PinRow(t, depth));
            }
        }
        walk(&Value::Null, 0, &folders, &listed, &mut out);
        out
    }

    /// The list's rows: New tab, group heads, tabs (renderColumn and
    /// placeGroups; tabs in a folded group are left out).
    fn list_items(&self, tabs: &[&'a Value], column: bool) -> Vec<Item<'a>> {
        let s: &'a Value = self.s;
        let mut out = Vec::new();
        let add = !column || !on(self.p("column.newTab.hidden"));
        let top = column && self.p("tabs.newPlace").as_str() == Some("top");
        if add && top {
            out.push(Item::NewTab);
        }
        let mut seen: Vec<&Value> = Vec::new();
        for t in tabs.iter().copied().filter(|t| !column || !t["pin"].is_object()) {
            let g = group_of(s, t);
            if let Some(g) = g.filter(|_| !t["pin"].is_object()) {
                if !seen.contains(&&g["id"]) {
                    seen.push(&g["id"]);
                    let n = tabs.iter().filter(|x| x["group"] == g["id"]).count();
                    out.push(Item::Head(g, n));
                }
                if on(&g["collapsed"]) {
                    continue;
                }
            }
            out.push(Item::Tab(t));
        }
        if add && column && !top {
            out.push(Item::NewTab);
        }
        out
    }

    /// The column's list in `r`, scrolled by `scroll`; its content's height.
    fn list(&self, p: &mut Painter<Part>, out: &mut Out, items: &[Item], r: R, scroll: f32, column: bool) -> f32 {
        let t = self.t;
        let mut y = r.y - scroll;
        let mut placed: Vec<(usize, R)> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if i > 0 {
                y += 2.0;
            }
            let (h, top) = match it {
                Item::Head(..) => (26.0, 4.0),
                _ => (t.row, 0.0),
            };
            y += top;
            let indent = match it {
                Item::Tab(tab) if group_of(self.s, tab).is_some() => 8.0,
                _ => 0.0,
            };
            placed.push((i, R::new(r.x + indent, y, r.w - indent, h)));
            y += h;
        }
        let content = y + 10.0 + scroll - r.y;
        p.push_clip(r);
        let clip = p.hit_clip.replace(r.moved(p.dx, p.dy));
        let dragged = self.view.drag.map(|d| d.0);
        for (i, row) in &placed {
            let it = &items[*i];
            let key = it.key();
            out.layout.insert(key.clone(), *row);
            if let Item::Tab(tab) = it {
                out.rows.push((tab["id"].as_u64().unwrap_or(0), *row));
                if tab["id"].as_u64() == dragged {
                    continue; // drawn last, over the others
                }
            }
            let (mx, my) = self.view.moves.get(&key).copied().unwrap_or((0.0, 0.0));
            self.item(p, out, it, row.moved(mx, my), !column);
        }
        for (tab, row, k) in &self.view.ghosts {
            self.ghost(p, tab, *row, *k, !column);
        }
        if let Some((id, d)) = self.view.drag {
            if let Some((i, row)) = placed.iter().find(|(i, _)| matches!(items[*i], Item::Tab(tab) if tab["id"].as_u64() == Some(id))) {
                let moved = if column { row.moved(0.0, d) } else { row.moved(d, 0.0) };
                p.shadow(moved, 9.0, 4.0, 14.0, 0.14);
                if let Item::Tab(tab) = &items[*i] {
                    self.tab(p, out, tab, moved, !column, true);
                }
            }
        }
        // A thin bar when the list runs past its box.
        if column && content > r.h + 0.5 {
            let k = self.fade("bar", if self.hover.is_some_and(|h| matches!(h, Part::List | Part::Tab(_) | Part::TabX(_) | Part::NewTab | Part::Head(_))) { 1.0 } else { 0.0 }, 150);
            let bh = (r.h * r.h / content).max(24.0);
            let by = r.y + (r.h - bh) * (scroll / (content - r.h)).clamp(0.0, 1.0);
            p.round(R::new(r.right() - 4.0, by, 3.0, bh), 1.5, rgb(t, 0.3 * k));
        }
        p.hit_clip = clip;
        p.pop_clip();
        content
    }

    /// One row of a list.
    fn item(&self, p: &mut Painter<Part>, out: &mut Out, it: &Item, r: R, strip: bool) {
        match it {
            Item::NewTab => self.new_tab(p, r),
            Item::Head(g, n) => self.head(p, g, *n, r, strip),
            Item::Tab(tab) => self.tab(p, out, tab, r, strip, false),
            Item::PinRow(tab, depth) => {
                let ml = 14.0 * *depth as f32;
                self.tab(p, out, tab, R::new(r.x + ml, r.y, r.w - ml, r.h), false, false);
            }
            Item::Folder(f, depth) => self.folder(p, f, *depth, r),
            Item::Post(post, depth) => self.post(p, post, *depth, r),
        }
    }

    // ---- rows

    /// A tab's mark: its icon, or its letter on a soft square.
    fn mark(&self, p: &Painter<Part>, tab: &Value, r: R, alpha: f32) {
        let t = self.t;
        if on(&tab["blank"]) {
            return;
        }
        let radius = r.w * 0.22;
        if !self.letters() {
            let bmp = self.images.borrow_mut().get(p.ctx, tab["icon"].as_str().unwrap_or(""));
            if let Some(b) = bmp {
                p.image(&b, r, radius, alpha);
                return;
            }
        }
        p.round(r, radius, rgb(t, 0.06 * alpha));
        let letter = tab["letter"].as_str().unwrap_or("");
        p.text(letter, &Style::ui(r.w * 0.56).weight(500).align(Align::Center), r, t.muted.alpha(alpha));
    }

    /// A tab's row (fillRow), in the column or the strip.
    fn tab(&self, p: &mut Painter<Part>, out: &mut Out, tab: &Value, r: R, strip: bool, dragging: bool) {
        let t = self.t;
        let id = tab["id"].as_u64().unwrap_or(0);
        let live = tab["id"] == self.s["active"];
        let pinned = tab["pin"].is_object();
        let part = if pinned && !strip { Part::PinRow(id) } else { Part::Tab(id) };
        let hot = self.hot(&part) || self.hot(&Part::TabX(id));
        let narrow = strip && (pinned || r.w < 104.0);
        let fill = if dragging || live { t.wash } else if hot { t.hover } else { Rgba(0.0, 0.0, 0.0, 0.0) };
        p.round(r, 9.0, fill);
        p.hit(r, part);
        out.nodrag.push(r.moved(p.dx, p.dy));
        // The group's band beside it.
        if !strip {
            if let Some(g) = group_of(self.s, tab) {
                let band = space::space_rgb(&g["colour"]).unwrap_or(t.hairline);
                p.round(R::new(r.x - 6.0, r.y + 6.0, 2.0, r.h - 12.0), 1.0, band);
            }
        }
        let dim = on(self.p("tabs.sleep.dim")) && on(&tab["asleep"]) && !live && !hot;
        let alpha = if dim { 0.45 } else { 1.0 };
        let m = t.mark;
        if narrow {
            self.mark(p, tab, R::new(r.x + (r.w - m) / 2.0, r.y + (r.h - m) / 2.0, m, m), alpha);
            return;
        }
        let (pl, pr, gap) = if strip { (11.0, 7.0, 6.0) } else { (10.0, 10.0, 8.0) };
        self.mark(p, tab, R::new(r.x + pl, r.y + (r.h - m) / 2.0, m, m), alpha);
        let private = on(&tab["private"]);
        let shy_w = if private { p.width("\u{ED1A}", &Style::glyph(11.0)) } else { 0.0 };
        let lx = r.x + pl + m + gap;
        let lr = r.right() - pr - if private { gap + 4.0 + shy_w } else { 0.0 };
        let label = R::new(lx, r.y, (lr - lx).max(0.0), r.h);
        // The label: the title, or the address at rest on the live tab.
        let contrast = on(self.p("tabs.highContrast"));
        let (ink, op) = if hot && !live { (t.ink, 0.7) } else if live || contrast { (t.ink, 1.0) } else { (t.muted_ink, 1.0) };
        let style = Style::ui(t.title);
        // The label gives way to a box: the address being edited, or a rename.
        if let Some(f) = self.typing.field.filter(|f| f.kind == Kind::Inline && f.tab == id) {
            self.inline_edit(p, out, f, r, label);
        } else if let Some(rn) = self.typing.rename.filter(|rn| rn.id == id) {
            self.rename_box(p, rn, label);
        } else {
            self.label(p, tab, r, label, &style, hot, live, alpha, ink, op);
        }
        if private {
            p.text("\u{ED1A}", &Style::glyph(11.0), R::new(lr + gap + 4.0 - gap, r.y, shy_w, r.h), t.muted);
        }
        self.slot(p, out, tab, r, hot, dragging);
    }

    /// A tab's label: the title, or the address at rest on the live tab.
    #[allow(clippy::too_many_arguments)]
    fn label(&self, p: &mut Painter<Part>, tab: &Value, r: R, label: R, style: &Style, hot: bool, live: bool, alpha: f32, ink: Rgba, op: f32) {
        let t = self.t;
        let style = *style;
        if hot {
            p.push_layer(1.0, Some((label, 0.0)), Some((30.0, 14.0)));
        }
        let rest = &tab["rest"];
        if live && rest.is_object() && !hot {
            let mut x = label.x;
            let mut run = |s: &str, c: Rgba, after: f32| {
                if s.is_empty() || x >= label.right() {
                    return;
                }
                let w = p.width(s, &style);
                p.text(s, &style, R::new(x, r.y, label.right() - x, r.h), c.alpha(alpha));
                x += w + after;
            };
            if on(&rest["insecure"]) {
                run("Not secure", t.muted, 5.0);
            }
            run(rest["lead"].as_str().unwrap_or(""), t.muted, 0.0);
            run(rest["name"].as_str().unwrap_or(""), ink.alpha(op), 0.0);
            run(rest["tail"].as_str().unwrap_or(""), t.muted, 0.0);
        } else {
            p.text(tab["title"].as_str().unwrap_or(""), &style, label, ink.alpha(op * alpha));
        }
        if hot {
            p.pop_layer();
        }
    }

    /// A tab's slot: a close button on hover, the loading ring otherwise.
    fn slot(&self, p: &mut Painter<Part>, out: &mut Out, tab: &Value, r: R, hot: bool, dragging: bool) {
        let t = self.t;
        let id = tab["id"].as_u64().unwrap_or(0);
        let slot = R::new(r.right() - 7.0 - 15.0, r.y, 15.0, r.h);
        let ball = R::new(slot.x, r.y + (r.h - 15.0) / 2.0, 15.0, 15.0);
        if hot && !dragging {
            p.round(ball, 7.5, rgb(t, 0.07));
            p.text(&glyph::CLOSE.to_string(), &Style::glyph(7.0).weight(600), ball, t.muted);
            p.hit(R::new(slot.x - 8.0, r.y, 30.0, r.h), Part::TabX(id));
        } else if on(&tab["loading"]) {
            let ring = R::new(slot.x + 2.5, r.y + (r.h - 10.0) / 2.0, 10.0, 10.0);
            p.ring(ring, (self.view.clock / 0.85).fract(), t.muted.alpha(0.7));
            out.spinning = true;
        }
    }

    /// A closed tab's row fading out where it was (fadeGhost).
    fn ghost(&self, p: &mut Painter<Part>, tab: &Value, r: R, k: f32, strip: bool) {
        let scale = 1.0 - 0.04 * k;
        let m = windows_numerics::Matrix3x2::scale_around(scale, scale, p.centre(r));
        let hits = p.hits.len();
        let quiet = Frame { hover: None, pressed: None, ..*self };
        p.push_layer(1.0 - k, None, None);
        p.transformed(m, |p| quiet.tab(p, &mut Out::default(), tab, r, strip, false));
        p.pop_layer();
        p.hits.truncate(hits); // a ghost can't be clicked
    }

    /// The quiet "New tab" row.
    fn new_tab(&self, p: &mut Painter<Part>, r: R) {
        let t = self.t;
        let hot = self.hot(&Part::NewTab);
        if hot {
            p.round(r, 9.0, t.hover);
        }
        let ink = if hot { t.muted_ink } else { t.faint_ink };
        p.text(&glyph::PLUS.to_string(), &Style::glyph(10.0).weight(500), R::new(r.x + 10.0, r.y, 15.0, r.h), ink);
        p.text("New tab", &Style::ui(t.title), R::new(r.x + 33.0, r.y, r.w - 43.0, r.h), ink);
        p.hit(r, Part::NewTab);
    }

    /// A chevron, turned a quarter back when shut (with a short turn).
    fn chevron(&self, p: &mut Painter<Part>, key: &str, shut: bool, size: f32, r: R, c: Rgba) {
        let deg = self.fx.borrow_mut().get(key, if shut { -90.0 } else { 0.0 }, 120, Ease::LINEAR);
        let m = windows_numerics::Matrix3x2::rotation_around(deg, p.centre(r));
        p.transformed(m, |p| p.text("\u{E70D}", &Style::glyph(size), r, c));
    }

    /// A tab group's name above its tabs (groupHead).
    fn head(&self, p: &mut Painter<Part>, g: &Value, n: usize, r: R, strip: bool) {
        let t = self.t;
        let part = Part::Head(g["id"].clone());
        let hot = self.hot(&part);
        let band = space::space_rgb(&g["colour"]);
        if strip {
            let base = band.unwrap_or(rgb(t, 0.3));
            p.round(r, 8.0, base.alpha(0.18));
        }
        if hot {
            p.round(r, 8.0, t.hover);
        }
        let ink = if hot { t.ink } else { t.muted };
        let pad = if strip { 8.0 } else { 10.0 };
        let shut = on(&g["collapsed"]);
        let chev_w = p.width("\u{E70D}", &Style::glyph(7.0));
        self.chevron(p, &format!("head:{}", g["id"]), shut, 7.0, R::new(r.x + pad, r.y, chev_w, r.h), ink);
        let style = Style::ui(12.0).weight(600);
        let count = if shut { n.to_string() } else { String::new() };
        let cw = if shut { 6.0 + p.width(&count, &Style::ui(12.0)) } else { 0.0 };
        let nx = r.x + pad + chev_w + 6.0;
        let name = g["name"].as_str().unwrap_or("");
        let nw = p.width(name, &style).min((r.right() - pad - cw - nx).max(0.0));
        p.text(name, &style, R::new(nx, r.y, nw, r.h), band.unwrap_or(ink));
        if shut {
            p.text(&count, &Style::ui(12.0), R::new(nx + nw + 6.0, r.y, cw, r.h), ink.alpha(0.7));
        }
        p.hit(r, part);
    }

    /// How wide a group's head is in the strip.
    fn head_width(&self, p: &Painter<Part>, g: &Value, n: usize) -> f32 {
        let shut = on(&g["collapsed"]);
        let mut w = 16.0 + p.width("\u{E70D}", &Style::glyph(7.0)) + 6.0 + p.width(g["name"].as_str().unwrap_or(""), &Style::ui(12.0).weight(600));
        if shut {
            w += 6.0 + p.width(&n.to_string(), &Style::ui(12.0));
        }
        w
    }

    /// A pinned tab's square (pinSquare).
    fn square(&self, p: &mut Painter<Part>, tab: &Value, r: R) {
        let t = self.t;
        let id = tab["id"].as_u64().unwrap_or(0);
        let live = tab["id"] == self.s["active"];
        if live {
            p.shadow(r, 10.0, 1.0, 3.0, 0.12);
            p.round(r.inset(-1.0), 11.0, t.hairline);
            p.round(r, 10.0, t.ground);
        } else {
            p.round(r, 10.0, rgb(t, if self.hot(&Part::Square(id)) { 0.1 } else { 0.06 }));
        }
        let alpha = if on(&tab["asleep"]) { 0.7 } else { 1.0 };
        let icon = if self.letters() { None } else { self.images.borrow_mut().get(p.ctx, tab["icon"].as_str().unwrap_or("")) };
        match icon {
            Some(b) => p.image(&b, R::new(r.x + (r.w - 18.0) / 2.0, r.y + 11.0, 18.0, 18.0), 0.0, alpha),
            None => p.text(tab["pin"]["letter"].as_str().unwrap_or(""), &Style::ui(13.0).weight(600).align(Align::Center), r, t.ink.alpha(alpha)),
        }
        p.hit(r, Part::Square(id));
    }

    /// A pin folder's row (folderRow).
    fn folder(&self, p: &mut Painter<Part>, f: &Value, depth: usize, r: R) {
        let t = self.t;
        let part = Part::Folder(f["id"].clone());
        if self.hot(&part) {
            p.round(r, 9.0, t.hover);
        }
        let mut x = r.x + 10.0 + 14.0 * depth as f32;
        let cw = p.width("\u{E70D}", &Style::glyph(8.0));
        self.chevron(p, &format!("folder:{}", f["id"]), on(&f["collapsed"]), 8.0, R::new(x, r.y, cw, r.h), t.muted);
        x += cw + 7.0;
        let g = if on(&f["feed"]) { "\u{E789}" } else { "\u{E8B7}" };
        let gw = p.width(g, &Style::glyph(13.0));
        p.text(g, &Style::glyph(13.0), R::new(x, r.y, gw, r.h), t.muted);
        x += gw + 7.0;
        p.text(f["name"].as_str().unwrap_or(""), &Style::ui(t.title), R::new(x, r.y, (r.right() - 10.0 - x).max(0.0), r.h), t.ink);
        p.hit(r, part);
    }

    /// A live folder's post (feedRow).
    fn post(&self, p: &mut Painter<Part>, item: &Value, depth: usize, r: R) {
        let t = self.t;
        let link = item["link"].as_str().unwrap_or("").to_string();
        let part = Part::Post(link);
        if self.hot(&part) {
            p.round(r, 9.0, t.hover);
        }
        let x = r.x + 24.0 + 14.0 * depth as f32;
        p.text(item["title"].as_str().unwrap_or(""), &Style::ui(12.5), R::new(x, r.y, (r.right() - 10.0 - x).max(0.0), r.h), t.muted_ink);
        p.hit(r, part);
    }

    /// The spaces at the foot of the column (renderSpaces).
    fn spaces(&self, p: &mut Painter<Part>, out: &mut Out, r: R) {
        let t = self.t;
        let list: Vec<&Value> = self.s["spaces"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let several = list.len() >= 2;
        let mut doors: Vec<(Part, f32)> = Vec::new();
        if several {
            if !self.s["profiles"].is_null() {
                doors.push((Part::Profile, 28.0 + 4.0));
            }
            for sp in &list {
                doors.push((Part::Space(sp["id"].clone()), 28.0));
            }
        }
        doors.push((Part::SpaceNew, 28.0));
        if several {
            doors.push((Part::Spread, 28.0));
        }
        let total: f32 = doors.iter().map(|d| d.1).sum::<f32>() + 2.0 * (doors.len() - 1) as f32;
        let mut x = r.x + (r.w - total) / 2.0;
        let y = r.y + 6.0;
        p.push_clip(r);
        for (part, w) in doors {
            let b = R::new(x, y, 28.0, 28.0);
            let hot = self.hot(&part);
            match &part {
                Part::Profile => {
                    let here = self.s["profiles"].as_array().and_then(|l| l.iter().find(|q| q["id"].as_str().map(str::to_uppercase) == self.s["profile"].as_str().map(str::to_uppercase)));
                    let name = here.and_then(|h| h["name"].as_str()).unwrap_or("?").trim();
                    let letter: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
                    if hot {
                        p.round(b, 8.0, t.hover);
                    }
                    p.text(&letter, &Style::ui(13.0).align(Align::Center), b, t.muted);
                }
                Part::Space(id) => {
                    let sp = list.iter().find(|s| s["id"] == *id).copied().unwrap_or(&Value::Null);
                    let here = *id == self.s["space"];
                    let tint = space::tint(sp);
                    let ink = if here { tint.unwrap_or(t.ink) } else { tint.map(|c| space::mix_srgb(c, t.muted, 0.7)).unwrap_or(t.muted) };
                    if here {
                        p.round(b, 8.0, t.wash);
                    } else if hot {
                        p.round(b, 8.0, t.hover);
                    }
                    p.text(sp["glyph"].as_str().unwrap_or(""), &Style::glyph(13.0), b, ink);
                }
                Part::SpaceNew => {
                    if hot {
                        p.round(b, 8.0, t.hover);
                    }
                    p.text(&glyph::PLUS.to_string(), &Style::glyph(13.0), b, t.muted.alpha(if hot { 1.0 } else { 0.55 }));
                }
                _ => {
                    if hot {
                        p.round(b, 8.0, t.hover);
                    }
                    p.text("\u{E8A9}", &Style::glyph(13.0), b, t.muted);
                }
            }
            p.hit(b, part);
            out.nodrag.push(b.moved(p.dx, p.dy));
            x += w + 2.0;
        }
        p.pop_clip();
    }

    // ---- the address line

    fn line(&self, p: &mut Painter<Part>, out: &mut Out, r: R) {
        let t = self.t;
        out.nodrag.push(r.moved(p.dx, p.dy));
        if let Some(f) = self.typing.field.filter(|f| f.kind == Kind::Line) {
            p.hit(r, Part::Line);
            self.line_edit(p, out, f, r);
            return;
        }
        p.round(r, 9.0, t.hover);
        let inner = R::new(r.x + 10.0, r.y, (r.w - 20.0).max(0.0), r.h);
        let style = Style::ui(t.title);
        let a = active(self.s);
        let rest = a.map(|a| &a["rest"]).filter(|r| r.is_object());
        if let Some(rest) = rest {
            let mut x = inner.x;
            let mut run = |s: &str, c: Rgba, after: f32| {
                if s.is_empty() || x >= inner.right() {
                    return;
                }
                let w = p.width(s, &style);
                p.text(s, &style, R::new(x, r.y, inner.right() - x, r.h), c);
                x += w + after;
            };
            if on(&rest["insecure"]) {
                run("Not secure", t.muted, 5.0);
            }
            run(rest["lead"].as_str().unwrap_or(""), t.muted, 0.0);
            run(rest["name"].as_str().unwrap_or(""), t.ink, 0.0);
            run(rest["tail"].as_str().unwrap_or(""), t.muted, 0.0);
        } else {
            let shown = a.filter(|a| !on(&a["blank"])).and_then(|a| a["edit"].as_str()).unwrap_or("");
            if shown.is_empty() {
                p.text("Enter a web address", &style, inner, t.ink.alpha(0.5));
            } else {
                p.text(shown, &style, inner, t.ink);
            }
        }
        p.hit(r, Part::Line);
    }

    /// The row above the page for the address (#row), when it goes there.
    fn page_row(&self, p: &mut Painter<Part>, out: &mut Out) {
        let page = self.sidebar() && on(self.p("layout.cards")) && on(self.p("address.shown")) && self.p("address.place").as_str() == Some("page");
        if !page {
            return;
        }
        let hole = rect_of(&self.s["hole"]);
        let card = rect_of(&self.s["card"]);
        let r = R::new(hole.x, hole.y, hole.w, card.y - hole.y);
        if r.h <= 0.0 {
            return;
        }
        let t = self.t;
        p.push_layer(1.0, Some((R::new(r.x, r.y, r.w, r.h + 10.0), 10.0)), None);
        p.fill(r, t.ground);
        p.pop_layer();
        p.fill(R::new(r.x, r.bottom() - 1.0, r.w, 1.0), t.hairline);
        let lh = t.row;
        self.line(p, out, R::new(r.x + 6.0, r.y + (r.h - 1.0 - lh) / 2.0, r.w - 12.0, lh));
    }

    // ---- the strip

    fn strip(&self, p: &mut Painter<Part>, out: &mut Out, frame: Rgba) {
        let t = self.t;
        let v = self.view;
        let height = if on(self.p("tabs.compact")) { 36.0 } else { 52.0 };
        let rest = R::new(0.0, 0.0, self.w, height);
        if !v.shown {
            return;
        }
        out.panel = Some(rest);
        p.dy = -v.shift;
        let faded = v.alpha < 1.0;
        if faded {
            p.push_layer(v.alpha, None, None);
        }
        if v.slid {
            p.shadow(rest, 0.0, 8.0, 30.0, 0.16);
            p.fill(rest, frame);
        }
        p.hit(rest, Part::Strip);
        out.drag.push(rest.moved(p.dx, p.dy));
        let y = (height - DOOR) / 2.0;
        let left = on(self.p("toolbar.left"));
        // From the left: lead (the helm, if it's on the left), the line,
        // the tabs; from the right: the window's buttons, the trail.
        let mut x = 10.0;
        let helm_w = self.helm_width();
        if left {
            self.helm_doors(p, out, x, y);
            x += helm_w;
        }
        x += 8.0;
        if on(self.p("address.shown")) {
            let lw = if self.p("address.width").as_str() == Some("medium") { 340.0 } else { 220.0 };
            self.line(p, out, R::new(x, (height - t.row) / 2.0, lw, t.row));
            x += lw + 8.0;
        }
        let caps_x = self.w - 10.0 - (3.0 * DOOR + 4.0);
        self.caps(p, out, caps_x, y, false);
        let here = self.s["spaces"].as_array().and_then(|l| l.iter().find(|s| s["id"] == self.s["space"]));
        let trail_w = if left { 0.0 } else { helm_w } + if here.is_some() { DOOR + if left { 0.0 } else { 4.0 } } else { 0.0 };
        let trail_x = caps_x - 8.0 - trail_w;
        let mut tx = trail_x;
        if let Some(sp) = here {
            self.door(p, R::new(tx, y, DOOR, DOOR), sp["glyph"].as_str().unwrap_or(""), 12.0, Part::SpaceDoor, false);
            out.nodrag.push(R::new(tx, y, DOOR, DOOR).moved(p.dx, p.dy));
            tx += DOOR + 4.0;
        }
        if !left {
            self.helm_doors(p, out, tx, y);
        }
        // The tabs: 186 wide, giving way evenly when crowded, 36 at least.
        let sv: &'a Value = self.s;
        let tabs: Vec<&'a Value> = sv["tabs"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        let items = self.list_items(&tabs, false);
        let room = (trail_x - 8.0 - 8.0 - x).max(0.0); // the spring's gap and the trail's
        let heads: f32 = items.iter().map(|it| if let Item::Head(g, n) = it { self.head_width(p, g, *n) } else { 0.0 }).sum();
        let shown: Vec<&Value> = items.iter().filter_map(|it| if let Item::Tab(t) = it { Some(*t) } else { None }).collect();
        let pins = shown.iter().filter(|t| t["pin"].is_object()).count() as f32;
        let free = shown.len() as f32 - pins;
        let gaps = 2.0 * items.len() as f32; // between items and before the + door
        let w = if free > 0.0 { ((room - DOOR - gaps - heads - 40.0 * pins) / free).clamp(36.0, 186.0) } else { 186.0 };
        let mut placed = Vec::new();
        let mut cx = 0.0;
        for it in &items {
            let iw = match it {
                Item::Head(g, n) => self.head_width(p, g, *n),
                Item::Tab(tab) if tab["pin"].is_object() => 40.0,
                _ => w,
            };
            let ih = if matches!(it, Item::Head(..)) { 26.0 } else { t.row };
            placed.push((cx, iw, ih));
            cx += iw + 2.0;
        }
        let content = cx + DOOR;
        let box_w = content.min(room);
        let tbox = R::new(x, (height - 30.0) / 2.0, box_w, 30.0);
        out.tabs = Some((tbox, content));
        let scroll = v.strip_scroll.clamp(0.0, (content - box_w).max(0.0));
        p.push_clip(tbox);
        let clip = p.hit_clip.replace(tbox.moved(p.dx, p.dy));
        let dragged = v.drag.map(|d| d.0);
        let mut drag_row = None;
        for (it, (ix, iw, ih)) in items.iter().zip(&placed) {
            let r = R::new(tbox.x + ix - scroll, tbox.y + (30.0 - ih) / 2.0, *iw, *ih);
            let key = it.key();
            out.layout.insert(key.clone(), r);
            if let Item::Tab(tab) = it {
                out.rows.push((tab["id"].as_u64().unwrap_or(0), r));
                if tab["id"].as_u64() == dragged {
                    drag_row = Some((*tab, r));
                    continue;
                }
            }
            let (mx, my) = v.moves.get(&key).copied().unwrap_or((0.0, 0.0));
            self.item(p, out, it, r.moved(mx, my), true);
        }
        for (tab, row, k) in &v.ghosts {
            self.ghost(p, tab, *row, *k, true);
        }
        // The + door after the tabs: seen only while the pointer is on the strip.
        let add = R::new(tbox.x + cx - scroll, y, DOOR, DOOR);
        let on_strip = self.hover.is_some_and(|h| !matches!(h, Part::Grip | Part::Column | Part::List));
        let k = self.fade("add", if on_strip { 1.0 } else { 0.0 }, 120);
        p.push_layer(k, None, None);
        self.door(p, add, &glyph::PLUS.to_string(), 11.0, Part::Add, false);
        p.pop_layer();
        out.nodrag.push(add.moved(p.dx, p.dy));
        if let (Some((tab, r)), Some((_, d))) = (drag_row, v.drag) {
            let moved = r.moved(d, 0.0);
            p.shadow(moved, 9.0, 4.0, 14.0, 0.14);
            self.tab(p, out, tab, moved, true, true);
        }
        p.hit_clip = clip;
        p.pop_clip();
        if faded {
            p.pop_layer();
        }
        p.dy = 0.0;
    }
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    space::mix_srgb(b, a, t)
}

// ---- typing (Milestone 8, piece 3): the fields, their lists, renaming

/// How far an element that pops in (app.css `pop-in`, `fade-in`: 120 ms,
/// ease-out) has come since `born`; 1 when Windows' animations are off.
fn pop_in(fx: &RefCell<Fx>, born: std::time::Instant) -> f32 {
    if !super::anim::motion_on() {
        return 1.0;
    }
    let k = (born.elapsed().as_secs_f32() / 0.12).min(1.0);
    if k < 1.0 {
        fx.borrow().busy.set(true);
    }
    Ease::EASE_OUT.at(k)
}

impl<'a> Frame<'a> {
    /// A text box: its placeholder while empty, the text, the caret.
    fn edit_box(&self, p: &mut Painter<Part>, e: &Edit, which: Which, r: R, size: f32, placeholder: &str, holder: Rgba, ground: Rgba) {
        let t = self.t;
        if e.text16().is_empty() && !placeholder.is_empty() {
            p.text(placeholder, &Style::ui(size), r, holder);
        }
        let caret = self.typing.focus == Some(which) && self.typing.caret;
        p.edit(e, r, size, t.ink, t.sel, ground, caret);
        p.hit(r, Part::Edit(which));
    }

    fn holder(&self) -> Rgba {
        self.t.ink.alpha(0.3)
    }

    /// A line of `size` px text: the page's `line-height: 1.2` (body's,
    /// which `font: inherit` gives inputs too).
    fn line_h(&self, _p: &Painter<Part>, size: f32) -> f32 {
        1.2 * size
    }

    /// The blank tab's page (#blank): the ground, and the field in the middle.
    pub(super) fn blank_page(&self, p: &mut Painter<Part>, out: &mut Out) {
        let Some(f) = self.typing.blank else { return };
        let t = self.t;
        let card = rect_of(&self.s["card"]);
        let hole = rect_of(&self.s["hole"]);
        let page = self.s["split"]["pages"].as_array().and_then(|ps| ps.iter().find(|x| x["id"] == self.s["active"])).map(rect_of);
        let r = page.unwrap_or(card);
        let cards = self.sidebar() && on(self.p("layout.cards"));
        if cards {
            // Rounded below only when the address row sits above it.
            let clip = if card.y > hole.y { R::new(r.x, r.y - 10.0, r.w, r.h + 10.0) } else { r };
            p.push_layer(1.0, Some((clip, 10.0)), None);
            p.fill(r, t.ground);
            p.pop_layer();
        } else {
            p.fill(r, t.ground);
        }
        p.hit(r, Part::BlankPage);
        self.field_centre(p, out, f, Which::Blank, r.x, r.w, r.y + r.h / 2.0 - 85.0);
    }

    /// The field and its list, centred across `x`..`x + w` from `top`
    /// (`.center` of #blank and #float).
    fn field_centre(&self, p: &mut Painter<Part>, _out: &mut Out, f: &Field, which: Which, x: f32, w: f32, top: f32) {
        let t = self.t;
        let fw = 560f32.min(w - 40.0).max(0.0);
        let fx = x + (w - fw) / 2.0;
        let line = self.line_h(p, 15.5);
        let b = R::new(fx, top, fw, line + 28.0 + 2.0);
        p.shadow(b, 14.0, 8.0, 24.0, 0.06);
        p.round(b, 14.0, t.ground);
        p.outline(b, 14.0, t.hairline, 1.0);
        p.hit(b, Part::FieldBox);
        let inner = R::new(b.x + 23.0, b.y + 15.0, (b.w - 46.0).max(0.0), line);
        self.edit_box(p, &f.edit, which, inner, 15.5, f.placeholder, self.holder(), t.ground);
        self.sugg(p, f, fx, b.bottom() + 8.0, fw);
    }

    /// The suggestion list (.sugg) at `x`, `y`, `w` wide; its box, if any.
    fn sugg(&self, p: &mut Painter<Part>, f: &Field, x: f32, y: f32, w: f32) -> Option<R> {
        let t = self.t;
        let rows = f.rows();
        let note = f.note();
        if rows.is_empty() && note.is_none() {
            return None;
        }
        let item_h = self.line_h(p, 13.0).max(14.0) + 18.0;
        let note_h = if note.is_some() { self.line_h(p, 12.5) + 18.0 } else { 0.0 };
        let r = R::new(x, y, w, 2.0 + 12.0 + item_h * rows.len() as f32 + note_h);
        p.shadow(r, 14.0, 8.0, 24.0, 0.08);
        p.round(r, 14.0, t.ground);
        p.outline(r, 14.0, t.hairline, 1.0);
        p.hit(r, Part::FieldBox);
        let mut iy = r.y + 7.0;
        for (i, row) in rows.iter().enumerate() {
            let ir = R::new(r.x + 7.0, iy, (r.w - 14.0).max(0.0), item_h);
            iy += item_h;
            let part = Part::Sugg(i);
            let fill = if i as i32 == f.pick { t.wash } else { Rgba(t.hover.0, t.hover.1, t.hover.2, t.hover.3 * self.fade(&format!("sugg:{i}"), if self.hot(&part) { 1.0 } else { 0.0 }, 120)) };
            p.round(ir, 9.0, fill);
            p.hit(ir, part);
            let mut cx = ir.x + 12.0;
            let room = |cx: f32| (ir.right() - 12.0 - cx).max(0.0);
            let (title, key): (&str, String) = match row {
                Row::Search { title } | Row::Fallback { title, .. } => {
                    p.text(&glyph::SEARCH.to_string(), &Style::glyph(11.0).align(Align::Center), R::new(cx, ir.y, 14.0, ir.h), t.muted);
                    let u = if matches!(row, Row::Search { .. }) { format!("— Search with {}", f.engine) } else { String::new() };
                    (title, u)
                }
                Row::Tab { title, key, icon, letter, .. } => {
                    let mark = serde_json::json!({"icon": icon, "letter": letter});
                    self.mark(p, &mark, R::new(cx, ir.y + (ir.h - 14.0) / 2.0, 14.0, 14.0), 1.0);
                    (title, key.clone())
                }
                Row::Url { title, key, .. } => {
                    let l = key.trim_start_matches("www.").chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
                    let mark = serde_json::json!({"icon": "", "letter": l});
                    self.mark(p, &mark, R::new(cx, ir.y + (ir.h - 14.0) / 2.0, 14.0, 14.0), 1.0);
                    (title, key.clone())
                }
            };
            cx += 14.0 + 10.0;
            // The title as wide as it is, giving way; the address the rest.
            let ts = Style::ui(13.0);
            let left = room(cx);
            let gap = if key.is_empty() { 0.0 } else { 10.0 };
            let tw = p.width(title, &ts).min((left - gap).max(0.0));
            p.text(title, &ts, R::new(cx, ir.y, tw, ir.h), t.ink);
            if !key.is_empty() {
                let ux = cx + tw + gap;
                p.text(&key, &Style::ui(12.0), R::new(ux, ir.y, room(ux), ir.h), t.muted);
            }
        }
        if let Some(n) = note {
            p.text(n, &Style::ui(12.5), R::new(r.x + 1.0 + 12.0, iy, (r.w - 26.0).max(0.0), note_h), t.muted);
        }
        Some(r)
    }

    /// Ctrl+L or Ctrl+K over a page (#float): the page dims, the field
    /// in the middle of it.
    pub(super) fn float(&self, p: &mut Painter<Part>, out: &mut Out) {
        let Some(f) = self.typing.field.filter(|f| f.kind == Kind::Float) else { return };
        let t = self.t;
        let card = rect_of(&self.s["card"]);
        let k = pop_in(self.fx, f.born);
        p.fill(card, t.ground.alpha(0.74 * k));
        p.hit(card, Part::Cover);
        let top = card.y + card.h / 2.0 - 85.0;
        // The .center box, from 97% at its middle.
        let line = self.line_h(p, 15.5);
        let rows = f.rows().len() as f32 + if f.note().is_some() { 1.0 } else { 0.0 };
        let h = line + 30.0 + if rows > 0.0 { 8.0 + 14.0 + rows * (self.line_h(p, 13.0) + 18.0) } else { 0.0 };
        let s = 0.97 + 0.03 * k;
        let c = p.centre(R::new(card.x, top, card.w, h));
        p.push_layer(k, None, None);
        p.transformed(windows_numerics::Matrix3x2::scale_around(s, s, c), |p| self.field_centre(p, out, f, Which::Field, card.x, card.w, top));
        p.pop_layer();
    }

    /// The list under an inline or line field (#pop), over everything.
    pub(super) fn pop(&self, p: &mut Painter<Part>, out: &mut Out) {
        let Some(f) = self.typing.field.filter(|f| matches!(f.kind, Kind::Inline | Kind::Line)) else { return };
        let Some(a) = out.anchor else { return };
        if f.rows().is_empty() && f.note().is_none() {
            // The site card stands here before anything is typed: piece 4.
            return;
        }
        let w = a.w.max(360.0);
        let x = a.x.min(self.w - w - 8.0);
        let y = a.bottom() + 6.0;
        let k = pop_in(self.fx, f.pop_born);
        let origin = windows_numerics::Vector2 { X: x * p.scale, Y: y * p.scale };
        let s = 0.97 + 0.03 * k;
        p.push_layer(k, None, None);
        let mut drawn = None;
        p.transformed(windows_numerics::Matrix3x2::scale_around(s, s, origin), |p| drawn = self.sugg(p, f, x, y, w));
        p.pop_layer();
        out.pop = drawn;
    }

    /// The live tab's row editing its address (`.tab input.edit`), in `label`.
    fn inline_edit(&self, p: &mut Painter<Part>, out: &mut Out, f: &Field, row: R, label: R) {
        out.anchor = Some(row.moved(p.dx, p.dy));
        self.edit_box(p, &f.edit, Which::Field, label, self.t.title, f.placeholder, self.holder(), self.t.frame);
    }

    /// A tab being renamed (`.tab .rename`) in place of its label.
    fn rename_box(&self, p: &mut Painter<Part>, r: &Rename, label: R) {
        let t = self.t;
        let line = self.line_h(p, t.title);
        let h = line + 4.0 + 2.0;
        let b = R::new(label.x, label.y + (label.h - h) / 2.0, label.w, h);
        p.round(b, 6.0, t.ground);
        p.outline(b, 6.0, t.hairline, 1.0);
        let inner = R::new(b.x + 7.0, b.y + 3.0, (b.w - 14.0).max(0.0), line);
        // Chromium's own placeholder grey (the page didn't style this one).
        let holder = if t.dark { Rgba::hex(0xA9A9A9) } else { Rgba::hex(0x757575) };
        self.edit_box(p, &r.edit, Which::Rename, inner, t.title, &r.placeholder, holder, t.ground);
    }

    /// The address line as a field (`.line:focus-within`).
    fn line_edit(&self, p: &mut Painter<Part>, out: &mut Out, f: &Field, r: R) {
        let t = self.t;
        p.round(r, 9.0, t.ground);
        p.outline(r.inset(-1.0), 10.0, t.hairline, 1.0);
        out.anchor = Some(r.moved(p.dx, p.dy));
        let inner = R::new(r.x + 10.0, r.y, (r.w - 20.0).max(0.0), r.h);
        self.edit_box(p, &f.edit, Which::Field, inner, t.title, f.placeholder, self.holder(), t.ground);
    }
}
