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
    cards::{SpaceCard, Spread, Veils, spread_panel},
    glance::{GlanceCard, PeekBox, hostname, unread_of},
    bookmarks::{self as bms, Bm, Row as BmRowKind},
    menu::{self as menus, AskCard, Icon, Menu},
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
    pub menu: Option<&'a Menu>,
    pub notice: Option<&'a (String, std::time::Instant)>,
    pub veils: Option<&'a Veils>,
    pub spread: Option<&'a Spread>,
    pub glance: Option<&'a GlanceCard>,
    pub peek: Option<&'a PeekBox>,
    pub bm: Option<&'a Bm>,
    /// Settings, while a tab shows it.
    pub prefs: Option<&'a crate::ui::prefs_page::PrefsPage>,
    /// Drawing Settings' own window.
    pub window_page: bool,
    /// A pop-up window's band (popup.html): what it shows.
    pub band: Option<&'a Value>,
    /// Find Extensions, while a tab shows it.
    pub addons: Option<&'a crate::ui::addons_page::AddonsPage>,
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
        if let Some(b) = self.band {
            return self.popup_band(p, b);
        }
        if self.window_page {
            return self.window_page(p, out);
        }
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
        self.seams(p, out, false);
        self.page_row(p, out);
        self.blank_page(p, out);
        self.prefs_page(p, out);
        self.addons_page(p, out);
        // The seams' grips stand over the pages (z-index 4).
        self.seams(p, out, true);
        if self.sidebar() {
            self.column(p, out, frame);
        } else {
            self.strip(p, out, frame);
        }
        self.float(p, out);
        // Over the page, in CSS's z-index order: the chip and the look
        // (6), the hint and the notice (7), the list under a field (9).
        self.chip(p, out);
        self.look(p, out);
        if let Some(v) = self.veils {
            self.veils(p, out, v);
        }
        self.hint(p);
        self.notice(p);
        self.pop(p, out);
        if let Some(sp) = self.spread {
            self.spread(p, sp);
        }
        self.pw_card(p, out);
        if let Some(b) = self.bm {
            self.bookmarks(p, out, b);
        }
        if let Some(c) = self.typing.ask {
            self.ask_card(p, out, c);
        }
        if let Some(c) = self.typing.space {
            self.space_card(p, out, c);
        }
        // The glance and the peek (z-index 40).
        if let Some(g) = self.glance {
            self.glance(p, g);
        }
        if let Some(b) = self.peek {
            self.peek(p, out, b);
        }
        // Menus over everything: the space card's direction menu stands in
        // for its `<select>`, whose list Chromium drew over the page.
        if let Some(m) = self.menu {
            self.menu(p, m);
        }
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
        } else {
            // Dimmed: still a button to UI Automation, as the page's
            // `pointer-events: none` left it; the pointer goes through.
            p.hit_as(r, part, Some(crate::ui::a11y::Access { dead: true, ..Default::default() }));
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

    /// Settings' own window (settings.html): the title band with its
    /// doors on the right, the page under it, and a menu over both.
    fn window_page(&self, p: &mut Painter<Part>, out: &mut Out) {
        let t = self.t;
        p.fill(R::new(0.0, 0.0, self.w, self.h), t.frame);
        let Some(page) = self.prefs else { return };
        let mut x = self.w - 7.0 - 26.0;
        let max = if page.max { super::glyph::RESTORE } else { super::glyph::MAX };
        for (g, part) in [(super::glyph::CLOSE, Part::Close), (max, Part::Max), (super::glyph::MIN, Part::Min)] {
            self.door(p, R::new(x, 7.0, 26.0, 26.0), &g.to_string(), 10.0, part, false);
            x -= 26.0 + 2.0;
        }
        let focus = match self.typing.focus {
            Some(Which::Pref(b)) => Some(b),
            _ => None,
        };
        let look = crate::ui::prefs_page::Look { hover: self.hover, pressed: self.pressed, focus, caret: self.typing.caret, focus_addons: false };
        page.paint(p, R::new(0.0, 40.0, self.w, (self.h - 40.0).max(0.0)), t, &look);
        if let Some(m) = self.menu {
            self.menu(p, m);
        }
        let _ = out;
    }

    /// A pop-up window's band (popup.css): its site, then blumi's doors.
    /// `top` is the window's own resizing edge above it.
    fn popup_band(&self, p: &mut Painter<Part>, b: &Value) {
        let t = self.t;
        p.fill(R::new(0.0, 0.0, self.w, 36.0), t.frame);
        let top = num(&b["top"], 0.0);
        let cy = top + (36.0 - top) / 2.0;
        // .caps: padding-right 5, the doors 26 wide and 2 apart.
        let mut x = self.w - 5.0 - 26.0;
        let max = if on(&b["max"]) { super::glyph::RESTORE } else { super::glyph::MAX };
        for (g, part) in [(super::glyph::CLOSE, Part::Close), (max, Part::Max), (super::glyph::MIN, Part::Min)] {
            self.door(p, R::new(x, cy - 13.0, 26.0, 26.0), &g.to_string(), 10.0, part, false);
            x -= 26.0 + 2.0;
        }
        let caps = x + 26.0 + 2.0;
        // #site: padding-left 12, 8 before the doors; its spans 6 apart.
        let site_w = (caps - 8.0 - 12.0).max(0.0);
        let (h, y) = (20.0, cy - 10.0);
        let mut sx = 12.0;
        if let Some(secure) = b["secure"].as_bool() {
            let g = if secure { "\u{E72E}" } else { "\u{E7BA}" };
            let warn = if t.dark { Rgba::hex(0xFF6B5E) } else { Rgba::hex(0xC42B1C) };
            let gw = p.width(g, &Style::glyph(11.0));
            p.text(g, &Style::glyph(11.0), R::new(sx, y, gw, h), if secure { t.muted } else { warn });
            sx += gw;
        }
        sx += 6.0;
        let host = b["host"].as_str().unwrap_or("");
        let hs = Style::ui(12.0).weight(600);
        let hw = p.width(host, &hs).min(site_w * 0.6);
        p.text(host, &hs, R::new(sx, y, hw + 1.0, h), t.ink);
        sx += hw + 6.0;
        let title = b["title"].as_str().unwrap_or("");
        let end = 12.0 + site_w;
        if !title.is_empty() && title != host && end > sx {
            p.text(title, &Style::ui(12.0), R::new(sx, y, end - sx, h), t.muted);
        }
    }

    /// Settings in the active tab: drawn where its page would be, and the
    /// pointer there is the interface's (the tab has no page of its own).
    fn prefs_page(&self, p: &mut Painter<Part>, out: &mut Out) {
        let Some(page) = self.prefs else { return };
        let Some(tab) = super::active(self.s) else { return };
        if !crate::engine::is_settings_page(tab["url"].as_str().unwrap_or("")) {
            return;
        }
        let card = rect_of(&self.s["card"]);
        let hole = rect_of(&self.s["hole"]);
        let r = self.s["split"]["pages"].as_array().and_then(|ps| ps.iter().find(|x| x["id"] == self.s["active"])).map(rect_of).unwrap_or(card);
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let focus = match self.typing.focus {
            Some(Which::Pref(b)) => Some(b),
            _ => None,
        };
        let look = crate::ui::prefs_page::Look { hover: self.hover, pressed: self.pressed, focus, caret: self.typing.caret, focus_addons: false };
        let cards = self.sidebar() && on(self.p("layout.cards"));
        if cards {
            let clip = if card.y > hole.y { R::new(r.x, r.y - 10.0, r.w, r.h + 10.0) } else { r };
            p.push_layer(1.0, Some((clip, 10.0)), None);
            page.paint(p, r, self.t, &look);
            p.pop_layer();
        } else {
            page.paint(p, r, self.t, &look);
        }
        out.capture.push(r);
    }

    /// Find Extensions in the active tab, drawn where its page would be.
    fn addons_page(&self, p: &mut Painter<Part>, out: &mut Out) {
        let Some(page) = self.addons else { return };
        let Some(tab) = super::active(self.s) else { return };
        if !crate::ui::addons_page::is_addons_page(tab["url"].as_str().unwrap_or("")) {
            return;
        }
        let card = rect_of(&self.s["card"]);
        let hole = rect_of(&self.s["hole"]);
        let r = self.s["split"]["pages"].as_array().and_then(|ps| ps.iter().find(|x| x["id"] == self.s["active"])).map(rect_of).unwrap_or(card);
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let look = crate::ui::prefs_page::Look { hover: self.hover, pressed: self.pressed, focus: None, caret: self.typing.caret, focus_addons: self.typing.focus == Some(Which::Addons) };
        let cards = self.sidebar() && on(self.p("layout.cards"));
        if cards {
            let clip = if card.y > hole.y { R::new(r.x, r.y - 10.0, r.w, r.h + 10.0) } else { r };
            p.push_layer(1.0, Some((clip, 10.0)), None);
            page.paint(p, r, self.t.dark, &look, self.images);
            p.pop_layer();
        } else {
            page.paint(p, r, self.t.dark, &look, self.images);
        }
        out.capture.push(r);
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
            // The site card stands here before anything is typed.
            let text = f.edit.text();
            let edit = active(self.s).and_then(|a| a["edit"].as_str()).unwrap_or("");
            let shown = (text.is_empty() || text == edit) && !self.s["site"].is_null() && active(self.s).is_some();
            if shown || self.typing.site_flip.is_some() {
                let k = pop_in(self.fx, f.pop_born);
                let x = a.x.min(self.w - 240.0 - 8.0);
                let y = a.bottom() + 6.0;
                let origin = windows_numerics::Vector2 { X: x * p.scale, Y: y * p.scale };
                let s = 0.97 + 0.03 * k;
                p.push_layer(k, None, None);
                let mut drawn = None;
                p.transformed(windows_numerics::Matrix3x2::scale_around(s, s, origin), |p| drawn = Some(self.site_card(p, x, y)));
                p.pop_layer();
                out.pop = drawn;
            }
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

// ---- menus and cards (Milestone 8, piece 4)

impl<'a> Frame<'a> {
    /// #menu: rows (`.mi`), separators, icons and keys; it pops in from
    /// its top-left corner.
    fn menu(&self, p: &mut Painter<Part>, m: &Menu) {
        let t = self.t;
        let r = m.rect();
        let k = pop_in(self.fx, m.born);
        let origin = windows_numerics::Vector2 { X: r.x * p.scale, Y: r.y * p.scale };
        let s = 0.97 + 0.03 * k;
        p.push_layer(k, None, None);
        p.transformed(windows_numerics::Matrix3x2::scale_around(s, s, origin), |p| {
            p.shadow(r, 10.0, 10.0, 30.0, 0.16);
            p.round(r, 10.0, t.ground);
            p.outline(r, 10.0, t.hairline, 1.0);
            // A press on the menu but not on a row it can act on stays in it.
            p.hit(r, Part::MenuBox);
            p.push_clip(r.inset(1.0));
            for (i, it) in m.items.iter().enumerate() {
                let row = m.row(i);
                if row.bottom() < r.y || row.y > r.bottom() {
                    continue;
                }
                let Some(it) = it else {
                    p.fill(R::new(row.x + 6.0, row.y + 4.0, row.w - 12.0, 1.0), t.hairline);
                    continue;
                };
                let part = Part::Menu(i);
                let a = if it.on { 1.0 } else { 0.4 };
                if it.on {
                    let h = self.fade(&format!("mi:{i}"), if self.hot(&part) { 1.0 } else { 0.0 }, 120);
                    p.round(row, 6.0, Rgba(t.wash.0, t.wash.1, t.wash.2, t.wash.3 * h));
                }
                let mut x = row.x + 10.0;
                if let Some(icon) = &it.icon {
                    let b = R::new(x, row.y + (row.h - 16.0) / 2.0, 16.0, 16.0);
                    let img = match icon {
                        Icon::Image(src) => self.images.borrow_mut().get(p.ctx, src),
                        Icon::Globe => None,
                    };
                    match img {
                        Some(bmp) => p.image(&bmp, b, 3.0, a),
                        None => p.text("\u{E774}", &Style::glyph(12.0), b, t.muted.alpha(a)),
                    }
                    x += 16.0 + 8.0;
                }
                let right = row.right() - 10.0;
                let kw = if it.keys.is_empty() { 0.0 } else { p.width(&it.keys, &Style::ui(12.0)) };
                let lw = (right - x - if kw > 0.0 { kw + 32.0 } else { 0.0 }).max(0.0);
                let style = match it.font {
                    Some(f) => Style { face: crate::ui::text::Face::Named(f), ..Style::ui(13.0) },
                    None => Style::ui(13.0),
                };
                p.text(&it.label, &style, R::new(x, row.y, lw, row.h), t.ink.alpha(a));
                if kw > 0.0 {
                    p.text(&it.keys, &Style::ui(12.0), R::new(right - kw, row.y, kw + 1.0, row.h), t.ink.alpha(a * 0.55));
                }
                if it.on {
                    p.hit(row.clip(&r), part);
                }
            }
            p.pop_clip();
        });
        p.pop_layer();
        let _ = menus::PAD;
    }

    /// askText's card (#spacecard): title, the box (two for a live
    /// folder), Cancel and Done.
    fn ask_card(&self, p: &mut Painter<Part>, out: &mut Out, c: &AskCard) {
        let t = self.t;
        let w = 320.0;
        let box_h = 1.2 * 14.0 + 14.0 + 2.0;
        let pill_h = 1.2 * 12.0 + 10.0 + 2.0;
        let boxes = if c.extra.is_some() { 2.0 } else { 1.0 };
        let h = 16.0 + 1.2 * 14.0 + (10.0 + box_h) * boxes + 10.0 + 4.0 + pill_h + 16.0;
        let r = R::new(((self.w - w) / 2.0).round(), (self.h * 0.12).round(), w, h);
        let k = pop_in(self.fx, c.born);
        p.push_layer(k, None, None);
        p.shadow(r, 14.0, 18.0, 60.0, 0.28);
        p.round(r, 14.0, t.frame);
        p.outline(r.inset(-1.0), 15.0, t.hairline, 1.0);
        p.hit(r, Part::AskCard);
        out.capture.push(r.moved(p.dx, p.dy));
        let mut y = r.y + 16.0;
        let inner = r.x + 16.0;
        let iw = w - 32.0;
        p.text(&c.ask.title, &Style::ui(14.0).weight(600), R::new(inner, y, iw, 1.2 * 14.0), t.ink);
        y += 1.2 * 14.0 + 10.0;
        let fields = [(Some(&c.name), Which::Ask, c.ask.placeholder.as_str()), (c.extra.as_ref(), Which::Ask2, c.ask.second.as_deref().unwrap_or(""))];
        for (e, which, holder) in fields {
            let Some(e) = e else { continue };
            let b = R::new(inner, y, iw, box_h);
            let focused = self.typing.focus == Some(which);
            p.outline(b, 8.0, if focused { t.ink.alpha(0.35) } else { t.hairline }, 1.0);
            let text = R::new(b.x + 10.0, b.y + 8.0, b.w - 20.0, 1.2 * 14.0);
            self.edit_box(p, e, which, text, 14.0, holder, self.holder(), t.frame);
            p.hit(b, Part::Edit(which));
            y += box_h + 10.0;
        }
        y += 4.0;
        // The pills, at the right: Cancel, then Done.
        let pw = |s: &str| p.width(s, &Style::ui(12.0)) + 28.0 + 2.0;
        let (dw, cw) = (pw("Done"), pw("Cancel"));
        let done = R::new(r.right() - 16.0 - dw, y, dw, pill_h);
        let cancel = R::new(done.x - 8.0 - cw, y, cw, pill_h);
        p.round(cancel, pill_h / 2.0, t.ground);
        p.outline(cancel, pill_h / 2.0, t.hairline, 1.0);
        p.text("Cancel", &Style::ui(12.0).align(Align::Center), cancel, t.ink);
        p.hit(cancel, Part::AskCancel);
        p.round(done, pill_h / 2.0, t.ink);
        p.text("Done", &Style::ui(12.0).align(Align::Center), done, t.ground);
        p.hit(done, Part::AskDone);
        p.pop_layer();
    }

    /// #notice: a pill at the foot of the page that says one thing and
    /// goes (fades and grows in over 200 ms, stays 1.7 s, goes in 220 ms).
    fn notice(&self, p: &mut Painter<Part>) {
        let Some((text, born)) = self.notice else { return };
        let t = self.t;
        let card = rect_of(&self.s["card"]);
        let ms = born.elapsed().as_millis() as f32;
        let motion = super::anim::motion_on();
        let k = if !motion {
            if ms < 1700.0 { 1.0 } else { 0.0 }
        } else if ms < 200.0 {
            Ease::EASE.at(ms / 200.0)
        } else if ms < 1700.0 {
            1.0
        } else {
            1.0 - Ease::EASE.at(((ms - 1700.0) / 220.0).min(1.0))
        };
        if k <= 0.0 {
            return;
        }
        if motion && k < 1.0 {
            self.fx.borrow().busy.set(true);
        }
        let style = Style::ui(12.0);
        let w = p.width(text, &style) + 30.0 + 2.0;
        let h = 1.2 * 12.0 + 18.0 + 2.0;
        let cx = card.x + card.w / 2.0;
        let bottom = card.y + card.h - 20.0;
        let r = R::new(cx - w / 2.0, bottom - h, w, h);
        let s = if motion { 0.9 + 0.1 * k } else { 1.0 };
        let origin = windows_numerics::Vector2 { X: cx * p.scale, Y: bottom * p.scale };
        p.push_layer(k, None, None);
        p.transformed(windows_numerics::Matrix3x2::scale_around(s, s, origin), |p| {
            p.shadow(r, h / 2.0, 6.0, 18.0, 0.10);
            p.round(r, h / 2.0, t.ground);
            p.outline(r, h / 2.0, t.hairline, 1.0);
            p.text(text, &style.align(Align::Center), r, t.ink);
        });
        p.pop_layer();
    }
}

// ---- the space card (#spacecard as openSpaceCard fills it)

type Block<'b> = (f32, Box<dyn Fn(&mut Painter<Part>, f32) + 'b>);

/// CSS's `--accent` fallback, which the space card's choices wear.
const ACCENT: Rgba = Rgba(0x34 as f32 / 255.0, 0x78 as f32 / 255.0, 0xf6 as f32 / 255.0, 1.0);
const DANGER: Rgba = Rgba(0xd4 as f32 / 255.0, 0x47 as f32 / 255.0, 0x3f as f32 / 255.0, 1.0);
const WHITE: Rgba = Rgba(1.0, 1.0, 1.0, 1.0);

#[derive(Clone, Copy, PartialEq)]
enum Pill {
    Plain,
    Strong,
    Danger,
    On,
}

impl<'a> Frame<'a> {
    /// `.pill` in the space card (12 px, 5/14 padding, round).
    fn pill_w(&self, p: &Painter<Part>, label: &str) -> f32 {
        p.width(label, &Style::ui(12.0)) + 28.0 + 2.0
    }

    fn pill(&self, p: &mut Painter<Part>, r: R, label: &str, kind: Pill, part: Part) {
        let t = self.t;
        let (bg, border, ink) = match kind {
            Pill::Plain => (t.ground, t.hairline, t.ink),
            Pill::Strong => (t.ink, t.ink, t.ground),
            Pill::Danger => (DANGER, DANGER, WHITE),
            Pill::On => (ACCENT, t.hairline, WHITE),
        };
        p.round(r, r.h / 2.0, bg);
        p.outline(r, r.h / 2.0, border, 1.0);
        p.text(label, &Style::ui(12.0).align(Align::Center), r, ink);
        p.hit(r, part);
    }

    /// Chromium's checkbox (13 px, `color-scheme: light dark`).
    fn checkbox(&self, p: &mut Painter<Part>, r: R, on: bool) {
        let dark = self.t.dark;
        if on {
            let fill = if dark { Rgba::hex(0x99c8ff) } else { Rgba::hex(0x0075ff) };
            p.round(r, 2.0, fill);
            let mark = if dark { Rgba::hex(0x3b3b3b) } else { WHITE };
            p.text("\u{E73E}", &Style::glyph(10.0), r, mark);
        } else {
            p.round(r, 2.0, if dark { Rgba::hex(0x3b3b3b) } else { WHITE });
            p.outline(r, 2.0, if dark { Rgba::hex(0x858585) } else { Rgba::hex(0x767676) }, 1.0);
        }
    }

    fn space_card(&self, p: &mut Painter<Part>, out: &mut Out, c: &SpaceCard) {
        let t = self.t;
        let (w, iw) = (320.0, 288.0);
        let lh = |size: f32| 1.2 * size;
        let note = Style::ui(12.0).wrapped(1.4);
        let label_h = 10.0 + lh(11.0) + 4.0;
        let pill_h = lh(12.0) + 10.0 + 2.0;
        let mut blocks: Vec<Block> = Vec::new();
        let sp = c.sp.as_ref();
        // Its downloads folder as it is now (openSpaceCard.refresh).
        let live = sp.and_then(|sp| self.s["spaces"].as_array().and_then(|a| a.iter().find(|x| x["id"] == sp["id"])));
        let label = |text: &'static str| -> Block {
            (label_h, Box::new(move |p: &mut Painter<Part>, y: f32| {
                p.text(text, &Style::ui(11.0), R::new(0.0, y + 10.0, iw, lh(11.0)), t.ink.alpha(0.65));
            }))
        };
        let note_block = |text: String, p: &Painter<Part>| -> Block {
            let h = p.height(&text, &note, iw).max(lh(12.0) * 1.4 / 1.2);
            (h, Box::new(move |p: &mut Painter<Part>, y: f32| {
                p.text(&text, &note, R::new(0.0, y, iw, h + 1.0), t.muted);
            }))
        };
        if c.deleting {
            let name = sp.and_then(|s| s["name"].as_str()).unwrap_or("");
            let title = format!("Delete \u{201C}{name}\u{201D}?");
            let ts = Style::ui(14.0).weight(600).wrapped(1.2);
            let th = p.height(&title, &ts, iw).max(lh(14.0));
            blocks.push((th, Box::new(move |p: &mut Painter<Part>, y: f32| p.text(&title, &ts, R::new(0.0, y, iw, th + 1.0), t.ink))));
            let own = sp.is_some_and(|s| super::on(&s["own"]));
            blocks.push(note_block(if own { "Its tabs go, and so do its own cookies and sign-ins.".into() } else { "Its tabs go. Its sign-ins are shared with your other spaces, so they stay.".into() }, p));
        } else {
            let title = if sp.is_some() { "Edit Space" } else { "New Space" };
            blocks.push((lh(14.0), Box::new(move |p: &mut Painter<Part>, y: f32| p.text(title, &Style::ui(14.0).weight(600), R::new(0.0, y, iw, lh(14.0)), t.ink))));
            let box_h = lh(14.0) + 14.0 + 2.0;
            if let Some(e) = &c.name {
                blocks.push((box_h, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    let b = R::new(0.0, y, iw, box_h);
                    let focused = self.typing.focus == Some(Which::Space);
                    p.outline(b, 8.0, if focused { t.ink.alpha(0.35) } else { t.hairline }, 1.0);
                    let text = R::new(b.x + 10.0, b.y + 8.0, b.w - 20.0, lh(14.0));
                    self.edit_box(p, e, Which::Space, text, 14.0, "Name", self.holder(), t.frame);
                    p.hit(b, Part::Edit(Which::Space));
                })));
            }
            if sp.is_some() {
                // The icons: nine to a row.
                let icons: Vec<(Value, String)> = self.s["icons"].as_array().map(|a| a.iter().map(|i| (i[0].clone(), i[2].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
                let rows = icons.len().div_ceil(9) as f32;
                let cell = (iw - 8.0 * 3.0) / 9.0;
                blocks.push(((rows * 28.0 + (rows - 1.0).max(0.0) * 3.0).max(0.0), Box::new(move |p: &mut Painter<Part>, y: f32| {
                    for (i, (n, g)) in icons.iter().enumerate() {
                        let r = R::new((i % 9) as f32 * (cell + 3.0), y + (i / 9) as f32 * 31.0, cell, 28.0);
                        let part = Part::SpIcon(i);
                        if *n == c.icon && !n.is_null() {
                            p.round(r, 7.0, t.wash);
                            p.outline(r.inset(-1.0), 8.0, t.hairline, 1.0);
                        } else if self.hot(&part) {
                            p.round(r, 7.0, t.hover);
                        }
                        p.text(g, &Style::glyph(13.0), r, t.ink);
                        p.hit(r, part);
                    }
                })));
                // The older colours.
                let n = self.s["colours"].as_array().map_or(0, |a| a.len());
                blocks.push((20.0, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    for k in 0..n {
                        let r = R::new(k as f32 * 28.0, y, 20.0, 20.0);
                        if k == c.colour {
                            p.round(r.inset(-4.0), 14.0, t.ink);
                            p.round(r.inset(-2.0), 12.0, t.frame);
                        }
                        if let Some(rgb) = super::space::space_rgb(&serde_json::json!(k)) {
                            p.round(r, 10.0, rgb);
                        }
                        p.outline(r, 10.0, t.hairline, 1.0);
                        p.hit(r, Part::SpColour(k));
                    }
                })));
                blocks.push(label("Gradient"));
                // None, then the ready-made gradients.
                let line = Rgba(0.0, 0.0, 0.0, 0.15);
                let none_w = p.width("None", &Style::ui(10.0)) + 16.0 + 2.0;
                blocks.push((22.0, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    let mut x = 0.0;
                    let none = R::new(x, y, none_w, 22.0);
                    if c.grad.is_none() {
                        p.outline(none.inset(-4.0), 10.0, ACCENT, 2.0);
                    }
                    p.outline(none, 6.0, line, 1.0);
                    p.text("None", &Style::ui(10.0).align(Align::Center), none, t.ink);
                    p.hit(none, Part::SpLook(0));
                    x += none_w + 6.0;
                    for (i, (_, cs)) in menus_presets().iter().enumerate() {
                        let r = R::new(x, y, 34.0, 22.0);
                        if c.grad.as_ref().is_some_and(|g| g.colours == *cs) {
                            p.outline(r.inset(-4.0), 10.0, ACCENT, 2.0);
                        }
                        let stops: Vec<Rgba> = cs.iter().filter_map(|h| super::space::Lab::from_hex(h)).map(|l| l.rgba()).collect();
                        p.push_layer(1.0, Some((r, 6.0)), None);
                        p.gradient(r, &stops, 135.0, 1.0);
                        p.pop_layer();
                        p.outline(r, 6.0, line, 1.0);
                        p.hit(r, Part::SpLook(i + 1));
                        x += 34.0 + 6.0;
                    }
                })));
                blocks.push(note_block("Or pick two or three colours:".into(), p));
                // The swatches: as many to a row as fit.
                let sw = super::cards::swatches();
                let per = (((iw + 6.0) / 24.0).floor() as usize).max(1);
                let rows = sw.len().div_ceil(per) as f32;
                blocks.push((rows * 18.0 + (rows - 1.0) * 6.0, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    for (i, (_, hex)) in sw.iter().enumerate() {
                        let r = R::new((i % per) as f32 * 24.0, y + (i / per) as f32 * 24.0, 18.0, 18.0);
                        let k = c.grad.as_ref().and_then(|g| g.colours.iter().position(|h| h == hex));
                        if k.is_some() {
                            p.outline(r.inset(-4.0), 13.0, ACCENT, 2.0);
                        }
                        if let Some(l) = super::space::Lab::from_hex(hex) {
                            p.round(r, 9.0, l.rgba());
                        }
                        if let Some(k) = k {
                            p.text(&(k + 1).to_string(), &Style::ui(10.0).weight(600).align(Align::Center), r, Rgba(0.0, 0.0, 0.0, 1.0));
                        }
                        p.hit(r, Part::SpSwatch(i));
                    }
                })));
                // The direction box and Grain, with a gradient.
                if let Some(g) = &c.grad {
                    // An angle not in the list leaves the box empty, as `<select>` did.
                    let dir = super::cards::DIRS.iter().find(|d| d.0 == g.angle).map_or("", |d| d.1);
                    let sel_style = Style::ui(13.333);
                    let widest = super::cards::DIRS.iter().map(|d| p.width(d.1, &sel_style)).fold(0.0, f32::max);
                    let sel_w = (widest + 4.0 + 24.0).ceil();
                    let grain = g.grain;
                    blocks.push((6.0 + 20.0, Box::new(move |p: &mut Painter<Part>, y: f32| {
                        let y = y + 6.0;
                        let dark = t.dark;
                        let b = R::new(0.0, y, sel_w, 20.0);
                        p.round(b, 3.0, if dark { Rgba::hex(0x3b3b3b) } else { WHITE });
                        p.outline(b, 3.0, if dark { Rgba::hex(0x858585) } else { Rgba::hex(0x767676) }, 1.0);
                        let ink = if dark { WHITE } else { Rgba(0.0, 0.0, 0.0, 1.0) };
                        p.text(dir, &sel_style, R::new(b.x + 4.0, b.y, b.w - 24.0, b.h), ink);
                        p.text("\u{E70D}", &Style::glyph(8.0), R::new(b.right() - 18.0, b.y, 14.0, b.h), ink);
                        p.hit(b, Part::SpDir);
                        // Grain: the box (margins 3/3/3/4), 8, the word.
                        let x = b.right() + 6.0;
                        let boxr = R::new(x + 4.0, y + 3.5, 13.0, 13.0);
                        self.checkbox(p, boxr, grain);
                        let gw = p.width("Grain", &Style::ui(13.0));
                        let word = R::new(boxr.right() + 3.0 + 8.0, y, gw + 1.0, 20.0);
                        p.text("Grain", &Style::ui(13.0), word, t.ink);
                        p.hit(R::new(x, y, word.right() - x, 20.0), Part::SpGrain);
                    })));
                }
                blocks.push(label("Strength"));
                let widths: Vec<f32> = super::cards::STRENGTHS.iter().map(|s| self.pill_w(p, &cap(s))).collect();
                blocks.push((pill_h, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    let mut x = 0.0;
                    for (i, st) in super::cards::STRENGTHS.iter().enumerate() {
                        let r = R::new(x, y, widths[i], pill_h);
                        self.pill(p, r, &cap(st), if c.strength == *st { Pill::On } else { Pill::Plain }, Part::SpStrength(i));
                        x += widths[i] + 6.0;
                    }
                })));
                // The preview: the gradient, or the colour.
                blocks.push((10.0 + 18.0, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    let r = R::new(0.0, y + 10.0, iw, 18.0);
                    match &c.grad {
                        Some(g) => {
                            let stops: Vec<Rgba> = super::space::drawn(&g.as_json()).iter().map(|l| l.rgba()).collect();
                            p.push_layer(1.0, Some((r, 6.0)), None);
                            p.gradient(r, &stops, g.angle as f32, 1.0);
                            p.pop_layer();
                        }
                        None => {
                            if let Some(rgb) = super::space::space_rgb(&serde_json::json!(c.colour)) {
                                p.round(r, 6.0, rgb);
                            }
                        }
                    }
                })));
                blocks.push(label("Downloads"));
                let folder = live.and_then(|l| l["downloads"].as_str()).filter(|d| !d.is_empty()).map(String::from);
                let text = folder.clone().unwrap_or_else(|| "Downloads go to the usual folder.".into());
                let (pick_w, clear_w) = (self.pill_w(p, "Choose\u{2026}"), self.pill_w(p, "Usual Folder"));
                let text_w = p.width(&text, &Style::ui(12.0)).min(iw);
                let text_h = lh(12.0) * 1.4 / 1.2;
                // flex-wrap: the note, then the pills, wrapping where they don't fit.
                let mut items: Vec<f32> = vec![text_w, pick_w];
                if folder.is_some() {
                    items.push(clear_w);
                }
                let mut spots = Vec::new();
                let (mut x, mut row, mut row_h, mut rows_h) = (0.0f32, 0.0f32, 0.0f32, Vec::new());
                for (i, wi) in items.iter().enumerate() {
                    let h = if i == 0 { text_h } else { pill_h };
                    if x > 0.0 && x + wi > iw + 0.01 {
                        rows_h.push(row_h);
                        row += row_h + 6.0;
                        x = 0.0;
                        row_h = 0.0;
                    }
                    spots.push((x, row, rows_h.len()));
                    x += wi + 6.0;
                    row_h = row_h.max(h);
                }
                rows_h.push(row_h);
                let total = row + row_h;
                let has_clear = folder.is_some();
                blocks.push((6.0 + total, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    let y = y + 6.0;
                    for (i, (x, ry, line)) in spots.iter().enumerate() {
                        let rh = rows_h[*line];
                        if i == 0 {
                            p.text(&text, &Style::ui(12.0), R::new(*x, y + ry + (rh - text_h) / 2.0, text_w + 1.0, text_h), t.muted);
                        } else {
                            let (label, wi, part) = if i == 1 { ("Choose\u{2026}", pick_w, Part::SpDlPick) } else { ("Usual Folder", clear_w, Part::SpDlClear) };
                            if i == 2 && !has_clear {
                                continue;
                            }
                            self.pill(p, R::new(*x, y + ry + (rh - pill_h) / 2.0, wi, pill_h), label, Pill::Plain, part);
                        }
                    }
                })));
            } else {
                // A new space: its own cookies or not.
                let text = "Signed in with your other spaces";
                blocks.push((19.0, Box::new(move |p: &mut Painter<Part>, y: f32| {
                    let boxr = R::new(4.0, y + 3.0, 13.0, 13.0);
                    self.checkbox(p, boxr, c.shares);
                    let tw = p.width(text, &Style::ui(13.0));
                    let word = R::new(boxr.right() + 3.0 + 8.0, y, tw + 1.0, 19.0);
                    p.text(text, &Style::ui(13.0), word, t.ink);
                    p.hit(R::new(0.0, y, word.right(), 19.0), Part::SpShares);
                })));
                blocks.push(note_block("Off: this space starts with no cookies or sign-ins of its own.".into(), p));
            }
        }
        // Cancel, then Done, Create or Delete, at the right.
        let yes = if c.deleting { "Delete" } else if sp.is_some() { "Done" } else { "Create" };
        let (no_w, yes_w) = (self.pill_w(p, "Cancel"), self.pill_w(p, yes));
        let deleting = c.deleting;
        blocks.push((4.0 + pill_h, Box::new(move |p: &mut Painter<Part>, y: f32| {
            let yes_r = R::new(iw - yes_w, y + 4.0, yes_w, pill_h);
            self.pill(p, yes_r, yes, if deleting { Pill::Danger } else { Pill::Strong }, Part::SpDone);
            self.pill(p, R::new(yes_r.x - 8.0 - no_w, y + 4.0, no_w, pill_h), "Cancel", Pill::Plain, Part::SpCancel);
        })));

        let content = 32.0 + blocks.iter().map(|b| b.0).sum::<f32>() + 10.0 * (blocks.len() as f32 - 1.0);
        let h = content.min((self.h * 0.8).floor());
        c.room.set((content - h).max(0.0));
        let scroll = c.scroll.min(c.room.get());
        let r = R::new(((self.w - w) / 2.0).round(), (self.h * 0.12).round(), w, h);
        let k = pop_in(self.fx, c.born);
        p.push_layer(k, None, None);
        p.shadow(r, 14.0, 18.0, 60.0, 0.28);
        p.round(r, 14.0, t.frame);
        p.outline(r.inset(-1.0), 15.0, t.hairline, 1.0);
        p.hit(r, Part::SpCard);
        out.capture.push(r.moved(p.dx, p.dy));
        p.push_layer(1.0, Some((r, 14.0)), None);
        let (ox, oy) = (p.dx, p.dy);
        p.dx += r.x + 16.0;
        let mut y = r.y + 16.0 - scroll;
        for (bh, draw) in &blocks {
            draw(p, y);
            y += bh + 10.0;
        }
        p.dx = ox;
        p.dy = oy;
        p.pop_layer();
        p.pop_layer();
    }
}

fn menus_presets() -> Vec<(&'static str, Vec<String>)> {
    super::cards::presets()
}

/// "subtle" → "Subtle".
fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ---- the site card (siteCard: #pop .card)

impl<'a> Frame<'a> {
    fn site_card(&self, p: &mut Painter<Part>, x: f32, y: f32) -> R {
        let t = self.t;
        let site = self.typing.site_flip.map_or(&self.s["site"], |f| f.1);
        let name = site["name"].as_str().unwrap_or("");
        let secure = site["secure"].as_bool();
        let blocker = site["blocker"].as_str().is_some();
        let blocking = self.typing.site_flip.map_or_else(|| super::on(&site["blocking"]), |f| f.0);
        let (head, row) = (Style::ui(11.0).weight(600), Style::ui(13.0));
        let keys = Style::ui(12.0);
        let ch_h = 1.2 * 11.0 + 8.0;
        let ci_h = 1.2 * 13.0 + 12.0;
        let sw_h = 18.0f32.max(1.2 * 13.0) + 12.0;
        let secure_text = secure.map(|s| if s { "Connection is secure" } else { "Connection is not secure" });
        // Width: the widest line, inside min-width 220 and max-width 320.
        let mut widest = p.width(name, &head) + 20.0;
        if let Some(s) = secure_text {
            widest = widest.max(p.width(s, &row) + 20.0);
        }
        widest = widest.max(p.width("Copy Address", &row) + 24.0 + p.width("Ctrl+Shift+C", &keys) + 20.0);
        if blocker {
            widest = widest.max(p.width("Block Ads and Trackers", &row) + 24.0 + 30.0 + 20.0);
        }
        let w = (widest + 12.0).clamp(220.0, 320.0);
        let h = 12.0 + ch_h + if secure.is_some() { ci_h } else { 0.0 } + ci_h + if blocker { 9.0 + sw_h } else { 0.0 };
        let r = R::new(x, y, w, h);
        p.shadow(r, 10.0, 10.0, 30.0, 0.16);
        p.round(r, 10.0, t.ground);
        p.outline(r, 10.0, t.hairline, 1.0);
        p.hit(r, Part::SiteCard);
        let (ix, iw) = (x + 6.0, w - 12.0);
        let mut cy = y + 6.0;
        p.text(name, &head, R::new(ix + 10.0, cy + 5.0, iw - 20.0, 1.2 * 11.0), t.muted_ink);
        cy += ch_h;
        if let Some(s) = secure_text {
            let ink = if secure == Some(false) { Rgba::hex(0xd93025) } else { t.ink };
            p.text(s, &row, R::new(ix + 10.0, cy, iw - 20.0, ci_h), ink);
            cy += ci_h;
        }
        let line = R::new(ix, cy, iw, ci_h);
        let h1 = self.fade("site:copy", if self.hot(&Part::SiteCopy) { 1.0 } else { 0.0 }, 120);
        p.round(line, 6.0, Rgba(t.wash.0, t.wash.1, t.wash.2, t.wash.3 * h1));
        let kw = p.width("Ctrl+Shift+C", &keys);
        p.text("Copy Address", &row, R::new(ix + 10.0, cy, iw - 20.0 - kw - 24.0, ci_h), t.ink);
        p.text("Ctrl+Shift+C", &keys, R::new(line.right() - 10.0 - kw, cy, kw + 1.0, ci_h), t.muted_ink);
        p.hit(line, Part::SiteCopy);
        cy += ci_h;
        if blocker {
            p.fill(R::new(ix + 6.0, cy + 4.0, iw - 12.0, 1.0), t.hairline);
            cy += 9.0;
            let line = R::new(ix, cy, iw, sw_h);
            let h2 = self.fade("site:block", if self.hot(&Part::SiteBlock) { 1.0 } else { 0.0 }, 120);
            p.round(line, 6.0, Rgba(t.wash.0, t.wash.1, t.wash.2, t.wash.3 * h2));
            p.text("Block Ads and Trackers", &row, R::new(ix + 10.0, cy, iw - 20.0 - 30.0 - 24.0, sw_h), t.ink);
            // The switch: 30 by 18, its knob 14 across, sliding 12.
            let k = self.fade("site:switch", if blocking { 1.0 } else { 0.0 }, 150);
            let sw = R::new(line.right() - 10.0 - 30.0, cy + (sw_h - 18.0) / 2.0, 30.0, 18.0);
            // rgba(var(--rgb), .18): black on light, white on dark.
            let off = if t.dark { Rgba(1.0, 1.0, 1.0, 0.18) } else { Rgba(0.0, 0.0, 0.0, 0.18) };
            p.round(sw, 9.0, super::space::mix_srgb(Rgba::hex(0x2f7bf5), off, k));
            let knob = R::new(sw.x + 2.0 + 12.0 * k, sw.y + 2.0, 14.0, 14.0);
            p.shadow(knob, 7.0, 1.0, 2.0, 0.25);
            p.round(knob, 7.0, Rgba(1.0, 1.0, 1.0, 1.0));
            p.hit(line, Part::SiteBlock);
        }
        r.moved(p.dx, p.dy)
    }
}

// ---- over the page: the blocked pop-up sign, reading mode's look, the hint

/// LOOKS: reading mode's light, dark and as-the-window-is, as SVG paths
/// in a 16 box (stroked 1.3, round).
fn look_icon(p: &mut Painter<Part>, i: usize, r: R, c: Rgba) {
    use super::paint::Seg::*;
    match i {
        0 => {
            let circle = [Move(8.0 - 2.8, 8.0), Arc { x: 8.0 + 2.8, y: 8.0, r: 2.8, large: false, sweep: true }, Arc { x: 8.0 - 2.8, y: 8.0, r: 2.8, large: false, sweep: true }, Close];
            p.path(r, 16.0, &circle, None, Some((c, 1.3)));
            let rays = [
                Move(8.0, 1.5), Line(8.0, 3.1), Move(8.0, 12.9), Line(8.0, 14.5), Move(1.5, 8.0), Line(3.1, 8.0), Move(12.9, 8.0), Line(14.5, 8.0),
                Move(3.4, 3.4), Line(4.5, 4.5), Move(11.5, 11.5), Line(12.6, 12.6), Move(3.4, 12.6), Line(4.5, 11.5), Move(11.5, 4.5), Line(12.6, 3.4),
            ];
            p.path(r, 16.0, &rays, None, Some((c, 1.3)));
        }
        1 => {
            // M13.2 9.6 A5.6 5.6 0 0 1 6.4 2.8 a5.6 5.6 0 1 0 6.8 6.8 z
            let moon = [Move(13.2, 9.6), Arc { x: 6.4, y: 2.8, r: 5.6, large: false, sweep: true }, Arc { x: 13.2, y: 9.6, r: 5.6, large: true, sweep: false }, Close];
            p.path(r, 16.0, &moon, None, Some((c, 1.3)));
        }
        _ => {
            let circle = [Move(2.4, 8.0), Arc { x: 13.6, y: 8.0, r: 5.6, large: false, sweep: true }, Arc { x: 2.4, y: 8.0, r: 5.6, large: false, sweep: true }, Close];
            p.path(r, 16.0, &circle, None, Some((c, 1.3)));
            // M8 2.4 a5.6 5.6 0 0 1 0 11.2 z, filled.
            let half = [Move(8.0, 2.4), Arc { x: 8.0, y: 13.6, r: 5.6, large: false, sweep: true }, Close];
            p.path(r, 16.0, &half, Some(c), None);
        }
    }
}

impl<'a> Frame<'a> {
    fn fullscreen(&self) -> bool {
        on(&self.s["fullscreen"])
    }

    /// #chip: "Pop-up blocked", Open, and a door that dismisses it, in the
    /// card's top right corner; it fades in over 200 ms.
    fn chip(&self, p: &mut Painter<Part>, out: &mut Out) {
        let a = active(self.s);
        let shown = a.is_some_and(|a| !a["blocked"].is_null() && a["blocked"] != false) && !self.fullscreen();
        let k = self.fx.borrow_mut().get("chip:in", if shown { 1.0 } else { 0.0 }, if shown { 200 } else { 0 }, Ease::EASE_OUT);
        if !shown {
            return;
        }
        let t = self.t;
        let card = rect_of(&self.s["card"]);
        let style = Style::ui(12.5);
        let (tw, ow) = (p.width("Pop-up blocked", &style), p.width("Open", &style) + 20.0);
        let w = 12.0 + tw + 8.0 + ow + 8.0 + 22.0 + 6.0 + 2.0;
        let h = 22.0 + 12.0 + 2.0;
        let r = R::new(card.x + card.w - 10.0 - w, card.y + 10.0, w, h);
        p.push_layer(k, None, None);
        p.shadow(r, 10.0, 6.0, 20.0, 0.12);
        p.round(r, 10.0, t.ground);
        p.outline(r, 10.0, t.hairline, 1.0);
        p.hit(r, Part::Chip);
        out.capture.push(r.moved(p.dx, p.dy));
        let mid = r.y + 1.0 + 6.0;
        p.text("Pop-up blocked", &style, R::new(r.x + 13.0, mid, tw + 1.0, 22.0), t.ink);
        let open = R::new(r.x + 13.0 + tw + 8.0, mid + (22.0 - (1.2 * 12.5 + 6.0)) / 2.0, ow, 1.2 * 12.5 + 6.0);
        let hv = self.fade("chip:open", if self.hot(&Part::ChipOpen) { 1.0 } else { 0.0 }, 120);
        p.round(open, 7.0, mix(t.wash, t.faint_ink, hv));
        p.text("Open", &style.align(Align::Center), open, t.ink);
        p.hit(open, Part::ChipOpen);
        let x = R::new(open.right() + 8.0, mid, 22.0, 22.0);
        self.door(p, x, "\u{E8BB}", 8.0, Part::ChipX, false);
        p.pop_layer();
    }

    /// #look: while the page is its article, a quiet pill in the card's
    /// top right corner, in the article's own colours.
    fn look(&self, p: &mut Painter<Part>, out: &mut Out) {
        if !on(&self.s["reader"]) || self.fullscreen() {
            return;
        }
        let look = self.p("reader.look").as_str().unwrap_or("system");
        let t = self.t;
        // #look.as-light and .as-dark: the article's colours, not blumi's.
        let (ground, ink, muted, hairline, wash) = match look {
            "light" => (Rgba::hex(0xFFFFFF), Rgba::hex(0x171717), Rgba::hex(0x8C8C8C), Rgba::hex(0xE8E8E8), Rgba(0.0, 0.0, 0.0, 0.0628)),
            "dark" => (Rgba::hex(0x1C1C1C), Rgba::hex(0xEDEDED), Rgba::hex(0x949494), Rgba::hex(0x333333), Rgba(1.0, 1.0, 1.0, 0.08)),
            _ => (t.ground, t.ink, t.muted, t.hairline, t.wash),
        };
        let card = rect_of(&self.s["card"]);
        let (w, h) = (3.0 * 24.0 + 2.0 * 2.0 + 6.0 + 2.0, 22.0 + 6.0 + 2.0);
        let r = R::new(card.x + card.w - 14.0 - w, card.y + 14.0, w, h);
        let over = matches!(self.hover, Some(Part::LookBox | Part::Look(_)));
        let k = self.fade("look:hover", if over { 1.0 } else { 0.55 }, 150);
        p.push_layer(k, None, None);
        p.round(r, h / 2.0, ground);
        p.outline(r, h / 2.0, hairline, 1.0);
        p.hit(r, Part::LookBox);
        out.capture.push(r.moved(p.dx, p.dy));
        for (i, value) in ["light", "dark", "system"].iter().enumerate() {
            let b = R::new(r.x + 4.0 + i as f32 * 26.0, r.y + 4.0, 24.0, 22.0);
            let here = *value == look;
            if here {
                p.round(b, 11.0, wash);
            }
            look_icon(p, i, R::new(b.x + 6.0, b.y + 5.0, 12.0, 12.0), if here { ink } else { muted });
            p.hit(b, Part::Look(i));
        }
        p.pop_layer();
    }

    /// #hint: while pointing to hide things, a dark pill at the foot of
    /// the page (no pointer events).
    fn hint(&self, p: &mut Painter<Part>) {
        if !on(&self.s["picking"]) || self.fullscreen() {
            return;
        }
        let text = "Click anything to hide it   Alt-click all like it   \u{2191}\u{2193} wider, narrower   Ctrl+Z undo   Esc done";
        let style = Style::ui(11.5);
        let card = rect_of(&self.s["card"]);
        let w = p.width(text, &style) + 30.0;
        let h = 1.2 * 11.5 + 18.0;
        let r = R::new(card.x + card.w / 2.0 - w / 2.0, card.y + card.h - 20.0 - h, w, h);
        let (bg, ink) = if self.t.dark { (Rgba(237.0 / 255.0, 237.0 / 255.0, 237.0 / 255.0, 0.92), Rgba(28.0 / 255.0, 28.0 / 255.0, 28.0 / 255.0, 0.92)) } else { (Rgba(23.0 / 255.0, 23.0 / 255.0, 23.0 / 255.0, 0.92), Rgba(1.0, 1.0, 1.0, 0.92)) };
        p.shadow(r, h / 2.0, 6.0, 18.0, 0.18);
        p.round(r, h / 2.0, bg);
        p.text(text, &style.align(Align::Center), r, ink);
    }
}

impl<'a> Frame<'a> {
    /// #veils (renderVeils): the site, what is hidden on it with a Restore
    /// each, Hide something… and Restore all; 380 wide, where it was put.
    fn veils(&self, p: &mut Painter<Part>, out: &mut Out, v: &Veils) {
        let t = self.t;
        let hd = &self.s["hidden"];
        let none = Vec::new();
        let list = hd["veils"].as_array().unwrap_or(&none);
        let lh = |size: f32| 1.2 * size;
        let w = 380.0;
        // .head: 10/10/6/16 round a 26 px door.
        let head_h = 10.0 + 26.0 + 6.0;
        // .rows: each .vrow 8/10, a label and maybe a note; lines between.
        let row_h = |v: &Value| 16.0 + lh(13.0) + if v["note"].as_str().is_some_and(|n| !n.is_empty()) { lh(11.5) } else { 0.0 };
        let rows: f32 = list.iter().enumerate().map(|(i, r)| row_h(r) + if i > 0 { 1.0 } else { 0.0 }).sum();
        let body_h = if list.is_empty() { 14.0 + lh(13.0) + 14.0 + 2.0 } else { 2.0 + lh(11.5) + 6.0 + (rows + 2.0).min(320.0) };
        let pill_h = lh(12.0) + 10.0 + 2.0;
        let foot_h = 12.0 + pill_h + 12.0;
        let r = R::new(v.at.0, v.at.1, w, head_h + body_h + foot_h);
        v.boxed.set(Some(r));
        p.shadow(r, 14.0, 10.0, 30.0, 0.16);
        p.round(r, 14.0, t.ground);
        p.outline(r, 14.0, t.hairline, 1.0);
        p.hit(r, Part::VeilBox);
        out.capture.push(r.moved(p.dx, p.dy));
        // The head: the host, and the door that closes it.
        let head = R::new(r.x, r.y, w, head_h);
        p.hit(head, Part::VeilHead);
        let door = R::new(r.right() - 1.0 - 10.0 - 26.0, r.y + 1.0 + 10.0, 26.0, 26.0);
        let host = hd["host"].as_str().unwrap_or("");
        p.text(host, &Style::ui(13.0).weight(600), R::new(r.x + 1.0 + 16.0, door.y, door.x - r.x - 17.0, 26.0), t.ink);
        self.door(p, door, "\u{E8BB}", 11.0, Part::VeilX, false);
        // The body, 12 in from each side.
        let (bx, bw) = (r.x + 1.0 + 12.0, w - 2.0 - 24.0);
        let mut y = r.y + 1.0 + head_h;
        if list.is_empty() {
            let b = R::new(bx, y, bw, body_h);
            p.outline(b, 10.0, t.hairline, 1.0);
            p.text("Nothing is hidden here.", &Style::ui(13.0), R::new(b.x + 15.0, b.y + 15.0, b.w - 30.0, lh(13.0)), t.muted);
        } else {
            p.text("Hidden on this site \u{2014} rest on a line to see it", &Style::ui(11.5), R::new(bx + 4.0, y + 2.0, bw - 8.0, lh(11.5)), t.muted);
            y += 2.0 + lh(11.5) + 6.0;
            let b = R::new(bx, y, bw, (rows + 2.0).min(320.0));
            v.room.set((rows + 2.0 - b.h).max(0.0));
            let scroll = v.scroll.min(v.room.get());
            p.hit(b, Part::VeilRows);
            let inner = R::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0);
            p.push_layer(1.0, Some((inner, 9.0)), None);
            let mut ry = inner.y - scroll;
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    p.fill(R::new(inner.x, ry, inner.w, 1.0), t.hairline);
                    ry += 1.0;
                }
                let rh = row_h(item);
                let row = R::new(inner.x, ry, inner.w, rh);
                ry += rh;
                if row.bottom() < inner.y || row.y > inner.bottom() {
                    continue;
                }
                let over = matches!(self.hover, Some(Part::VeilRow(j) | Part::VeilRestore(j)) if *j == i);
                let k = self.fade(&format!("veil:{i}"), if over { 1.0 } else { 0.0 }, 120);
                if k > 0.0 {
                    p.fill(row, t.wash.alpha(t.wash.3 * k));
                }
                p.hit(row.clip(&inner), Part::VeilRow(i));
                // .quick: Restore, 12 px, 3/8 padding.
                let qs = Style::ui(12.0);
                let qw = p.width("Restore", &qs) + 16.0;
                let q = R::new(row.right() - 10.0 - qw, row.y + (rh - (lh(12.0) + 6.0)) / 2.0, qw, lh(12.0) + 6.0);
                let qk = self.fade(&format!("veil:q{i}"), if self.hot(&Part::VeilRestore(i)) { 1.0 } else { 0.0 }, 120);
                if qk > 0.0 {
                    p.round(q, 6.0, t.wash.alpha(t.wash.3 * qk));
                }
                p.text("Restore", &qs.align(Align::Center), q, mix(t.muted, t.ink, qk));
                p.hit(q.clip(&inner), Part::VeilRestore(i));
                let words = R::new(row.x + 10.0, row.y + 8.0, q.x - 10.0 - row.x - 10.0, lh(13.0));
                p.text(item["label"].as_str().unwrap_or(""), &Style::ui(13.0), words, t.ink);
                if let Some(note) = item["note"].as_str().filter(|n| !n.is_empty()) {
                    p.text(note, &Style::ui(11.5), R::new(words.x, words.bottom(), words.w, lh(11.5)), t.muted);
                }
            }
            p.pop_layer();
            p.outline(b, 10.0, t.hairline, 1.0);
        }
        // .foot: Hide something… (filled), and Restore all when there is any.
        let fy = r.y + 1.0 + head_h + body_h + 12.0;
        let mut fx = r.x + 1.0 + 12.0;
        let mut pill = |p: &mut Painter<Part>, label: &str, filled: bool, part: Part| {
            let pw = p.width(label, &Style::ui(12.0)) + 24.0 + 2.0;
            let b = R::new(fx, fy, pw, pill_h);
            let (bg, border, ink) = if filled { (t.ink, t.ink, t.ground) } else { (t.ground, t.hairline, t.ink) };
            p.round(b, b.h / 2.0, bg);
            p.outline(b, b.h / 2.0, border, 1.0);
            p.text(label, &Style::ui(12.0).align(Align::Center), b, ink);
            p.hit(b, part);
            fx += pw + 8.0;
        };
        pill(p, "Hide something\u{2026}", true, Part::VeilPick);
        if !list.is_empty() {
            pill(p, "Restore all", false, Part::VeilAll);
        }
    }
}

impl<'a> Frame<'a> {
    /// #spread (renderSpread): over the card, a 240 px panel for each space
    /// with its name and its tabs, side by side, scrolling sideways.
    fn spread(&self, p: &mut Painter<Part>, sp: &Spread) {
        let t = self.t;
        let card = rect_of(&self.s["card"]);
        let none = Vec::new();
        let rows = self.s["spread"].as_array().unwrap_or(&none);
        let spaces = self.s["spaces"].as_array().unwrap_or(&none);
        p.round(card, 10.0, t.frame);
        p.hit(card, Part::SpreadBox);
        let shown: Vec<(usize, &Value, &Value)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| spaces.iter().find(|s| s["id"] == row["space"]).map(|s| (i, row, s)))
            .collect();
        let n = shown.len() as f32;
        let content = 12.0 + n * 240.0 + (n - 1.0).max(0.0) * 10.0 + 12.0;
        sp.room_x.set((content - card.w).max(0.0));
        let sx = sp.x.min(sp.room_x.get());
        let carry = sp.carry.as_ref().filter(|c| c.moved);
        let over = carry.and_then(|_| spread_panel(self.hover));
        p.push_layer(1.0, Some((card, 10.0)), None);
        let accent = Rgba::hex(0x3478f6);
        let title = Style::ui(t.title);
        for (k, (i, row, space)) in shown.iter().enumerate() {
            let i = *i;
            let r = R::new(card.x + 12.0 + k as f32 * 250.0 - sx, card.y + 12.0, 240.0, card.h - 24.0);
            if r.right() < card.x || r.x > card.right() {
                continue;
            }
            let tint = space::tint(space);
            let here = row["space"] == self.s["space"];
            let bg = match tint {
                Some(c) => space::mix_srgb(c, t.ground, 0.1),
                None => t.ground.alpha(t.ground.3 * 0.9),
            };
            // The ring: 2 px in the space's colour on the one on screen.
            if here {
                p.round(r.inset(-2.0), 12.0, tint.unwrap_or(accent));
            } else {
                p.round(r.inset(-1.0), 11.0, t.hairline);
            }
            p.round(r, 10.0, t.frame);
            p.round(r, 10.0, bg);
            p.hit(r.clip(&card), Part::SpreadPanel(i));
            // .phead: the space's glyph and name, 6/8 in.
            let hh = 1.2 * t.title + 12.0;
            let head = R::new(r.x + 6.0, r.y + 8.0, r.w - 12.0, hh);
            let hk = self.fade(&format!("spread:h{i}"), if self.hot(&Part::SpreadHead(i)) { 1.0 } else { 0.0 }, 120);
            if hk > 0.0 {
                p.round(head, 8.0, t.hover.alpha(t.hover.3 * hk));
            }
            let gw = 14.0;
            p.text(space["glyph"].as_str().unwrap_or(""), &Style::glyph(14.0), R::new(head.x + 8.0, head.y, gw, hh), tint.unwrap_or(t.ink));
            p.text(space["name"].as_str().unwrap_or(""), &title.weight(600), R::new(head.x + 8.0 + gw + 8.0, head.y, head.w - 16.0 - gw - 8.0, hh), t.ink);
            p.hit(head.clip(&card), Part::SpreadHead(i));
            // .plist: the rows, a pixel apart, scrolling.
            let list = R::new(head.x, head.bottom(), head.w, r.bottom() - 8.0 - head.bottom());
            let tabs = row["tabs"].as_array().unwrap_or(&none);
            let rh = t.row;
            let full = if tabs.is_empty() { 8.0 + 1.2 * 12.0 + 8.0 } else { tabs.len() as f32 * (rh + 1.0) - 1.0 };
            let room = (full - list.h).max(0.0);
            sp.rooms.borrow_mut().insert(i, room);
            let ly = sp.lists.get(&i).copied().unwrap_or(0.0).min(room);
            let lclip = list.clip(&card);
            p.hit(lclip, Part::SpreadList(i));
            p.push_layer(1.0, Some((lclip, 0.0)), None);
            if tabs.is_empty() {
                p.text("No tabs", &Style::ui(12.0), R::new(list.x + 8.0, list.y + 8.0, list.w - 16.0, 1.2 * 12.0), t.ink.alpha(0.5));
            }
            for (j, tab) in tabs.iter().enumerate() {
                let b = R::new(list.x, list.y + j as f32 * (rh + 1.0) - ly, list.w, rh);
                if b.bottom() < list.y || b.y > list.bottom() {
                    continue;
                }
                let id = tab["id"].as_u64().unwrap_or(0);
                let part = Part::SpreadRow(id, i);
                let live = tab["id"] == row["active"];
                let rk = self.fade(&format!("spread:r{id}"), if self.hot(&part) && carry.is_none() { 1.0 } else { 0.0 }, 120);
                if live {
                    p.round(b, 8.0, t.wash);
                } else if rk > 0.0 {
                    p.round(b, 8.0, t.hover.alpha(t.hover.3 * rk));
                }
                self.spread_row(p, tab, b);
                p.hit(b.clip(&lclip), part);
            }
            p.pop_layer();
            // .drop: a dashed ring 4 px in while a tab is carried over it.
            if over == Some(i) {
                p.dashed(r.inset(4.0), 7.0, tint.unwrap_or(accent), 2.0);
            }
        }
        p.pop_layer();
        // The row carried, under the pointer, as the page's drag image.
        if let Some(c) = carry {
            if let Some(tab) = rows.get(c.panel).and_then(|r| r["tabs"].as_array()).and_then(|l| l.iter().find(|t| t["id"].as_u64() == Some(c.id))) {
                let b = R::new(c.at.0 - c.grab.0, c.at.1 - c.grab.1, 228.0, t.row);
                p.push_layer(0.7, None, None);
                p.round(b, 8.0, t.wash);
                self.spread_row(p, tab, b);
                p.pop_layer();
            }
        }
    }

    /// A tab's row in the spread: its icon or letter, and its title.
    fn spread_row(&self, p: &mut Painter<Part>, tab: &Value, b: R) {
        let t = self.t;
        let ic = R::new(b.x + 8.0, b.y + (b.h - 16.0) / 2.0, 16.0, 16.0);
        let icon = tab["icon"].as_str().filter(|s| !s.is_empty()).and_then(|u| self.images.borrow_mut().get(p.ctx, u));
        match icon {
            Some(bmp) => p.image(&bmp, ic, 0.0, 1.0),
            None => p.text(tab["letter"].as_str().unwrap_or(""), &Style::ui(10.0).align(Align::Center), ic, t.ink),
        }
        let title = if on(&tab["blank"]) { "New Tab" } else { tab["title"].as_str().filter(|s| !s.is_empty()).or(tab["url"].as_str()).unwrap_or("") };
        p.text(title, &Style::ui(t.title), R::new(ic.right() + 8.0, b.y, b.right() - 8.0 - ic.right() - 8.0, b.h), t.ink);
    }
}

impl<'a> Frame<'a> {
    /// #seams (renderSplit): the gaps between Split View's pages, each a
    /// grip 4 px wider each side with a bar on hover, and a ring round the
    /// page with the keyboard.
    fn seams(&self, p: &mut Painter<Part>, out: &mut Out, grips: bool) {
        let sp = &self.s["split"];
        if sp.is_null() || self.fullscreen() {
            return;
        }
        let t = self.t;
        let none = Vec::new();
        for page in sp["pages"].as_array().unwrap_or(&none).iter().filter(|_| !grips) {
            if page["id"] == self.s["active"] {
                let r = rect_of(page);
                p.outline(r.inset(-2.0), 8.0, t.ink.alpha(t.ink.3 * 0.22), 2.0);
            }
        }
        for (k, s) in sp["seams"].as_array().unwrap_or(&none).iter().enumerate() {
            let gap = rect_of(s);
            let upright = on(&s["upright"]);
            let grip = if upright { R::new(gap.x - 4.0, gap.y, gap.w + 8.0, gap.h) } else { R::new(gap.x, gap.y - 4.0, gap.w, gap.h + 8.0) };
            // ::before: the frame's colour across the gap, 4 px in at its ends.
            let fill = if upright { R::new(grip.x + 4.0, grip.y, grip.w - 8.0, grip.h) } else { R::new(grip.x, grip.y + 4.0, grip.w, grip.h - 8.0) };
            if !grips {
                p.fill(fill, t.frame);
                continue;
            }
            let k_on = self.fade(&format!("seam:{k}"), if self.hot(&Part::Seam(k)) { 1.0 } else { 0.0 }, 120);
            if k_on > 0.0 {
                let (bw, bh) = if upright { (4.0, 32.0) } else { (32.0, 4.0) };
                let bar = R::new(grip.x + (grip.w - bw) / 2.0, grip.y + (grip.h - bh) / 2.0, bw, bh);
                p.round(bar, 2.0, rgb(t, 0.18 * k_on));
            }
            p.hit(grip, Part::Seam(k));
            out.capture.push(grip.moved(p.dx, p.dy));
        }
    }
}

impl<'a> Frame<'a> {
    /// #glance (gotPreview): the page's picture as it last left the screen,
    /// its title, its host and what is waiting; drawn only.
    fn glance(&self, p: &mut Painter<Part>, g: &GlanceCard) {
        let t = self.t;
        let Some(tab) = self.s["tabs"].as_array().and_then(|l| l.iter().find(|x| x["id"].as_u64() == Some(g.id))) else { return };
        let pic = if g.picture.is_empty() { None } else { self.images.borrow_mut().get(p.ctx, &g.picture) };
        let pic_h = if g.picture.is_empty() { 0.0 } else { 161.0 + 1.0 };
        let h = pic_h + 8.0 + 1.2 * 12.0 + 2.0 + 1.2 * 11.0 + 8.0;
        let r = R::new(g.at.0, g.at.1, 260.0, h);
        p.shadow(r, 12.0, 12.0, 40.0, 0.25);
        p.round(r.inset(-1.0), 13.0, t.hairline);
        p.round(r, 12.0, t.frame);
        p.push_layer(1.0, Some((r, 12.0)), None);
        if pic_h > 0.0 {
            if let Some(b) = pic {
                p.cover(&b, R::new(r.x, r.y, 260.0, 161.0));
            }
            p.fill(R::new(r.x, r.y + 161.0, 260.0, 1.0), t.hairline);
        }
        let title = tab["title"].as_str().filter(|s| !s.is_empty()).or(tab["url"].as_str()).unwrap_or("");
        let x = r.x + 10.0;
        let y = r.y + pic_h + 8.0;
        p.text(title, &Style::ui(12.0).weight(600), R::new(x, y, 240.0, 1.2 * 12.0), t.ink);
        let url = tab["url"].as_str().unwrap_or("");
        let host = hostname(url);
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let unread = if on(&tab["asleep"]) { None } else { unread_of(tab["title"].as_str().unwrap_or(""), url) };
        let line = match unread {
            Some(n) => format!("{host} \u{00B7} {n} unread"),
            None => host.to_string(),
        };
        p.text(&line, &Style::ui(11.0), R::new(x, y + 1.2 * 12.0 + 2.0, 240.0, 1.2 * 11.0), t.muted);
        p.pop_layer();
    }

    /// #peek (showPeek): a shut folder's or group's pages beside the column.
    fn peek(&self, p: &mut Painter<Part>, out: &mut Out, b: &PeekBox) {
        let t = self.t;
        let style = Style::ui(t.title);
        let label = |tab: &Value| tab["title"].as_str().filter(|s| !s.is_empty()).or(tab["url"].as_str()).unwrap_or("").to_string();
        let widest = b.tabs.iter().map(|tab| p.width(&label(tab), &style)).fold(0.0f32, f32::max);
        let w = (8.0 + 16.0 + 8.0 + widest + 8.0 + 10.0).clamp(220.0, 300.0);
        let r = R::new(b.at.0, b.at.1, w, 10.0 + b.tabs.len() as f32 * 30.0);
        p.shadow(r, 10.0, 12.0, 40.0, 0.25);
        p.round(r.inset(-1.0), 11.0, t.hairline);
        p.round(r, 10.0, t.frame);
        p.hit(r, Part::PeekBox);
        out.capture.push(r.moved(p.dx, p.dy));
        for (i, tab) in b.tabs.iter().enumerate() {
            let row = R::new(r.x + 5.0, r.y + 5.0 + i as f32 * 30.0, r.w - 10.0, 30.0);
            let k = self.fade(&format!("peek:{i}"), if self.hot(&Part::PeekRow(i)) { 1.0 } else { 0.0 }, 120);
            if k > 0.0 {
                p.round(row, 7.0, t.hover.alpha(t.hover.3 * k));
            }
            let ic = R::new(row.x + 8.0, row.y + 7.0, 16.0, 16.0);
            let icon = tab["icon"].as_str().filter(|s| !s.is_empty()).and_then(|u| self.images.borrow_mut().get(p.ctx, u));
            match icon {
                Some(bmp) => p.image(&bmp, ic, 0.0, 1.0),
                None => {
                    let letter = tab["pin"]["letter"].as_str().filter(|s| !s.is_empty()).or(tab["letter"].as_str()).unwrap_or("");
                    p.text(letter, &Style::ui(10.0).align(Align::Center), ic, t.ink);
                }
            }
            p.text(&label(tab), &style, R::new(ic.right() + 8.0, row.y, row.right() - 8.0 - ic.right() - 8.0, 30.0), t.ink);
            p.hit(row, Part::PeekRow(i));
        }
    }
}

impl<'a> Frame<'a> {
    /// A text box of #bookmarks (28 px, 7 px round, 8 px in), with
    /// Chromium's focus ring while it has the keyboard.
    fn bm_box(&self, p: &mut Painter<Part>, e: &Edit, which: Which, r: R, placeholder: &str) {
        let t = self.t;
        p.round(r, 7.0, t.ground);
        p.outline(r, 7.0, t.hairline, 1.0);
        if self.typing.focus == Some(which) {
            p.outline(r.inset(-2.0), 9.0, t.ink, 2.0);
        }
        let size = t.title;
        let text = R::new(r.x + 9.0, r.y + (r.h - 1.2 * size) / 2.0, r.w - 18.0, 1.2 * size);
        self.edit_box(p, e, which, text, size, placeholder, self.holder(), t.ground);
        p.hit(r, Part::Edit(which));
    }

    fn bm_pill(&self, p: &mut Painter<Part>, r: R, label: &str, strong: bool, part: Part) {
        let t = self.t;
        let (bg, border, ink) = if strong { (t.ink, t.ink, t.ground) } else { (t.ground, t.hairline, t.ink) };
        p.round(r, r.h / 2.0, bg);
        p.outline(r, r.h / 2.0, border, 1.0);
        p.text(label, &Style::ui(12.0).align(Align::Center), r, ink);
        p.hit(r, part);
    }

    /// #bookmarks (renderBookmarks): over the card, a plate with the search
    /// box, New Folder and a door; the card for the page just kept; and the
    /// list, its folders opened in place.
    fn bookmarks(&self, p: &mut Painter<Part>, out: &mut Out, b: &Bm) {
        let t = self.t;
        let card = rect_of(&self.s["card"]);
        let accent = Rgba::hex(0x3478f6);
        p.round(card, 10.0, Rgba(0.0, 0.0, 0.0, 0.18));
        p.hit(card, Part::BmBox);
        let pw = 600.0f32.min(card.w * 0.92);
        let max_h = card.h - 64.0;
        let head_h = 12.0 + 28.0 + 8.0;
        let card_h = if b.name.is_some() { 12.0 + 1.2 * 12.0 + 8.0 + 28.0 + 8.0 + 28.0 + 8.0 + 26.4 + 12.0 + 8.0 } else { 0.0 };
        let rows = bms::rows(&self.s["bookmarks"], &b.open, &b.filter);
        let note = Style::ui(12.0).wrapped(1.4);
        let row_h = |p: &Painter<Part>, r: &BmRowKind| match r {
            BmRowKind::Node { .. } => 32.0,
            BmRowKind::Empty(_) => 20.0 + 1.4 * 12.0,
            BmRowKind::Note(text) => 20.0 + p.height(text, &note, pw - 12.0 - 20.0),
        };
        let content: f32 = rows.iter().map(|r| row_h(p, r)).sum();
        let list_h = (4.0 + content + 10.0).max(60.0).min((max_h - head_h - card_h).max(0.0));
        let plate = R::new(card.x + (card.w - pw) / 2.0, card.y + 32.0, pw, head_h + card_h + list_h);
        p.shadow(plate, 14.0, 18.0, 60.0, 0.28);
        p.round(plate.inset(-1.0), 15.0, t.hairline);
        p.round(plate, 14.0, t.frame);
        p.hit(plate, Part::BmPlate);
        p.push_layer(1.0, Some((plate, 14.0)), None);
        // .bmhead
        let hy = plate.y + 12.0;
        let heading = Style::ui(14.0).weight(600);
        let hw = p.width("Bookmarks", &heading);
        p.text("Bookmarks", &heading, R::new(plate.x + 16.0, hy, hw + 1.0, 28.0), t.ink);
        let door = R::new(plate.right() - 12.0 - 26.0, hy + 1.0, 26.0, 26.0);
        self.door(p, door, "\u{E8BB}", 11.0, Part::BmX, false);
        let nfw = p.width("New Folder", &Style::ui(12.0)) + 28.0 + 2.0;
        let nf = R::new(door.x - 8.0 - nfw, hy + (28.0 - 26.4) / 2.0, nfw, 26.4);
        self.bm_pill(p, nf, "New Folder", false, Part::BmNewFolder);
        let sx = plate.x + 16.0 + hw + 6.0 + 8.0;
        self.bm_box(p, &b.search, Which::BmSearch, R::new(sx, hy, nf.x - 8.0 - sx, 28.0), "Search bookmarks");
        // .bmcard
        let mut y = plate.y + head_h;
        if let Some((id, name)) = &b.name {
            let c = R::new(plate.x + 12.0, y, pw - 24.0, card_h - 8.0);
            p.round(c, 10.0, t.wash);
            let found = bms::find(&self.s["bookmarks"], id);
            let parent = found.as_ref().and_then(|f| f.1.as_ref());
            let title = match parent {
                Some(f) => format!("Bookmarked in {}", f["title"].as_str().unwrap_or("")),
                None => "Bookmarked".to_string(),
            };
            let (ix, iw) = (c.x + 12.0, c.w - 24.0);
            let mut cy = c.y + 12.0;
            p.text(&title, &Style::ui(12.0).weight(600), R::new(ix, cy, iw, 1.2 * 12.0), t.ink);
            cy += 1.2 * 12.0 + 8.0;
            self.bm_box(p, name, Which::BmName, R::new(ix, cy, iw, 28.0), "Name");
            cy += 28.0 + 8.0;
            // The folder box (a blumi menu stands in for its `<select>`).
            let sel = R::new(ix, cy, iw, 28.0);
            p.round(sel, 7.0, t.ground);
            p.outline(sel, 7.0, t.hairline, 1.0);
            let label = parent.and_then(|f| f["title"].as_str()).unwrap_or("Top Level");
            p.text(label, &Style::ui(t.title), R::new(sel.x + 9.0, sel.y, sel.w - 36.0, 28.0), t.ink);
            p.text("\u{E70D}", &Style::glyph(8.0), R::new(sel.right() - 24.0, sel.y, 16.0, 28.0), t.ink);
            p.hit(sel, Part::BmFolderPick);
            cy += 28.0 + 8.0;
            let dw = p.width("Done", &Style::ui(12.0)) + 30.0;
            let rw = p.width("Remove", &Style::ui(12.0)) + 30.0;
            let done = R::new(c.right() - 12.0 - dw, cy, dw, 26.4);
            self.bm_pill(p, done, "Done", true, Part::BmDone);
            self.bm_pill(p, R::new(done.x - 8.0 - rw, cy, rw, 26.4), "Remove", false, Part::BmRemove);
            y += card_h;
        }
        // .bmlist
        let list = R::new(plate.x, y, pw, list_h);
        b.room.set((4.0 + content + 10.0 - list_h).max(0.0));
        let scroll = b.scroll.min(b.room.get());
        p.hit(list, Part::BmList);
        p.push_layer(1.0, Some((list, 0.0)), None);
        let drag = b.drag.as_ref().filter(|d| d.moved);
        let mut ry = list.y + 4.0 - scroll;
        for (i, row) in rows.iter().enumerate() {
            let h = row_h(p, row);
            let r = R::new(list.x + 6.0, ry, pw - 12.0, h);
            ry += h;
            if r.bottom() < list.y || r.y > list.bottom() {
                continue;
            }
            match row {
                BmRowKind::Note(text) => p.text(text, &note, R::new(r.x + 10.0, r.y + 10.0, r.w - 20.0, h - 20.0), t.muted),
                BmRowKind::Empty(d) => p.text("Empty", &Style::ui(12.0), R::new(r.x + 28.0 + *d as f32 * 18.0, r.y + 10.0, r.w, 1.4 * 12.0), t.muted),
                BmRowKind::Node { node, depth, .. } => {
                    let part = Part::BmRow(i);
                    let dragged = drag.is_some_and(|d| node["id"].as_str() == Some(d.id.as_str()));
                    let target = drag.filter(|_| !dragged && self.hot(&part)).map(|d| bms::drop_into(node["url"].is_null(), d.at.1 - r.y, r.h));
                    let k = self.fade(&format!("bm:{i}"), if self.hot(&part) && drag.is_none() { 1.0 } else { 0.0 }, 120);
                    if target == Some(true) {
                        p.round(r, 8.0, t.wash);
                    } else if k > 0.0 {
                        p.round(r, 8.0, t.hover.alpha(t.hover.3 * k));
                    }
                    self.bm_row(p, node, *depth, r, b);
                    match target {
                        Some(true) => p.outline(r, 8.0, accent, 2.0),
                        Some(false) => {
                            p.push_layer(1.0, Some((r, 8.0)), None);
                            p.fill(R::new(r.x, r.y, r.w, 2.0), accent);
                            p.pop_layer();
                        }
                        None => {}
                    }
                    p.hit(r.clip(&list), part);
                }
            }
        }
        p.pop_layer();
        p.pop_layer();
        out.capture.push(card.moved(p.dx, p.dy));
        // The row carried, under the pointer.
        if let Some(d) = drag {
            if let Some((node, _, _)) = bms::find(&self.s["bookmarks"], &d.id) {
                let r = R::new(d.at.0 - d.grab.0, d.at.1 - d.grab.1, pw - 12.0, 32.0);
                p.push_layer(0.7, None, None);
                p.round(r, 8.0, t.wash);
                self.bm_row(p, &node, 0, r, b);
                p.pop_layer();
            }
        }
    }

    /// A line of the list: a site's icon, name and address, or a folder's
    /// chevron, glyph, name and how many sites are in it.
    fn bm_row(&self, p: &mut Painter<Part>, node: &Value, depth: usize, r: R, b: &Bm) {
        let t = self.t;
        let x0 = r.x + 10.0 + depth as f32 * 18.0;
        let title_style = Style::ui(t.title);
        let host_style = Style::ui(11.0);
        let (lead, right) = if let Some(url) = node["url"].as_str() {
            let ic = R::new(x0, r.y + 8.0, 16.0, 16.0);
            let icon = bms::icon_url(url).and_then(|u| self.images.borrow_mut().get(p.ctx, &u));
            match icon {
                Some(bmp) => p.image(&bmp, ic, 0.0, 1.0),
                None => {
                    let host = hostname(url);
                    let letter: String = host.strip_prefix("www.").unwrap_or(&host).chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    p.text(&letter, &Style::ui(10.0).weight(600).align(Align::Center), ic, t.ink);
                }
            }
            let title = node["title"].as_str().filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| bms::pretty(url));
            (ic.right() + 8.0, (title, bms::pretty(url)))
        } else {
            let id = node["id"].as_str().unwrap_or("");
            let opened = b.open.contains(id);
            self.chevron(p, &format!("bm:chev:{id}"), !opened, 9.0, R::new(x0, r.y, 12.0, r.h), t.ink);
            let gw = p.width("\u{E8B7}", &Style::glyph(14.0));
            p.text("\u{E8B7}", &Style::glyph(14.0), R::new(x0 + 20.0, r.y, gw, r.h), t.ink);
            let mut inside = Vec::new();
            bms::sites(&node["children"], &mut inside);
            (x0 + 20.0 + gw + 8.0, (node["title"].as_str().unwrap_or("").to_string(), inside.len().to_string()))
        };
        let (title, host) = right;
        let hw = (p.width(&host, &host_style) + 1.0).min(r.w * 0.4);
        let hx = r.right() - 10.0 - hw;
        p.text(&host, &host_style, R::new(hx, r.y, hw, r.h), t.muted);
        p.text(&title, &title_style, R::new(lead, r.y, (hx - 8.0 - lead).max(0.0), r.h), t.ink);
    }
}

impl<'a> Frame<'a> {
    /// #pwcard (renderPasswordCard): at the page's top right, the offer to
    /// keep a password just sent, or the accounts kept for this sign-in.
    fn pw_card(&self, p: &mut Painter<Part>, out: &mut Out) {
        if self.fullscreen() {
            return;
        }
        let t = self.t;
        let offer = &self.s["pwOffer"];
        let fill = &self.s["pwFill"];
        let accounts = fill["accounts"].as_array().filter(|a| !a.is_empty());
        if offer.is_null() && accounts.is_none() {
            return;
        }
        let card = rect_of(&self.s["card"]);
        let q_style = Style::ui(12.5).wrapped(1.35);
        let (w, iw) = (300.0, 300.0 - 28.0);
        let pill_h = 1.2 * 12.0 + 10.0 + 2.0;
        let host = |v: &Value| v["host"].as_str().unwrap_or("").to_string();
        let mut h = 12.0 + 12.0;
        let q;
        let acct_h = 16.0 + 1.2 * 12.5;
        if !offer.is_null() {
            let user = offer["user"].as_str().unwrap_or("");
            q = if on(&offer["changed"]) {
                format!("Update the password for {user} on {}?", host(offer))
            } else if !user.is_empty() {
                format!("Save the password for {user} on {}?", host(offer))
            } else {
                format!("Save this password for {}?", host(offer))
            };
            h += p.height(&q, &q_style, iw) + 8.0 + pill_h;
        } else {
            q = format!("Sign in to {}", host(fill));
            let n = accounts.map(|a| a.len()).unwrap_or(0) as f32;
            h += p.height(&q, &q_style, iw - 26.0 - 6.0).max(26.0) + n * (8.0 + acct_h);
        }
        let r = R::new(card.x + card.w - 10.0 - w, card.y + 10.0, w, h);
        p.shadow(r, 14.0, 10.0, 34.0, 0.22);
        p.round(r.inset(-1.0), 15.0, t.hairline);
        p.round(r, 14.0, t.frame);
        p.hit(r, Part::PwCard);
        out.capture.push(r.moved(p.dx, p.dy));
        let (x, mut y) = (r.x + 14.0, r.y + 12.0);
        if !offer.is_null() {
            let qh = p.height(&q, &q_style, iw);
            p.text(&q, &q_style, R::new(x, y, iw, qh), t.ink);
            y += qh + 8.0;
            let changed = on(&offer["changed"]);
            let keep = if changed { "Update" } else { "Save" };
            let kw = p.width(keep, &Style::ui(12.0)) + 30.0;
            self.bm_pill(p, R::new(x, y, kw, pill_h), keep, true, Part::PwKeep);
            let mut px = x + kw + 8.0;
            let mut quiet = |p: &mut Painter<Part>, label: &str, part: Part| {
                let qw = p.width(label, &Style::ui(12.0)) + 14.0;
                let b = R::new(px, y, qw, pill_h);
                p.text(label, &Style::ui(12.0).align(Align::Center), b, t.muted);
                p.hit(b, part);
                px += qw + 8.0;
            };
            quiet(p, "Not now", Part::PwDrop);
            if !changed {
                quiet(p, "Never here", Part::PwNever);
            }
        } else {
            let qh = p.height(&q, &q_style, iw - 26.0 - 6.0);
            let head_h = qh.max(26.0);
            p.text(&q, &q_style, R::new(x, y + (head_h - qh) / 2.0, iw - 32.0, qh), t.ink);
            self.door(p, R::new(r.right() - 14.0 - 26.0, y + (head_h - 26.0) / 2.0, 26.0, 26.0), "\u{E8BB}", 11.0, Part::PwX, false);
            y += head_h;
            for (i, a) in accounts.into_iter().flatten().enumerate() {
                y += 8.0;
                let b = R::new(x, y, iw, acct_h);
                let k = self.fade(&format!("pw:{i}"), if self.hot(&Part::PwAcct(i)) { 1.0 } else { 0.0 }, 120);
                p.round(b, 8.0, mix(t.wash, t.hover, k));
                let kw = p.width("\u{1F511}", &Style::ui(12.0));
                p.text("\u{1F511}", &Style::ui(12.0), R::new(b.x + 10.0, b.y, kw + 1.0, b.h), t.ink);
                let name = a.as_str().filter(|s| !s.is_empty()).unwrap_or("(no account name)");
                p.text(name, &Style::ui(12.5), R::new(b.x + 10.0 + kw + 8.0, b.y, b.w - 28.0 - kw, b.h), t.ink);
                p.hit(b, Part::PwAcct(i));
                y += acct_h;
            }
        }
    }
}
