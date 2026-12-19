//! Find Extensions (blumi://extensions), drawn by blumi: ui/addons.html in
//! Rust. One search for Firefox Add-ons (its public API, asked by blumi on a
//! thread) and a way into the Chrome Web Store, where each extension's page
//! gets an "Add to blumi" button.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::{
    Part,
    edit::Edit,
    field::Which,
    paint::{Painter, R},
    text::{Align, Style},
    theme::Rgba,
};

/// blumi://extensions, with or without its search (`?q=`).
pub fn is_addons_page(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("blumi://extensions").unwrap_or("x");
    rest.is_empty() || rest.starts_with(['/', '?', '#'])
}

/// The words of `blumi://extensions?q=…`.
pub fn query_of(url: &str) -> String {
    let Some((_, q)) = url.split_once("?q=") else { return String::new() };
    let q = q.split(['&', '#']).next().unwrap_or("");
    let mut out = Vec::new();
    let b = q.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `encodeURIComponent`.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|c| if c.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") })
        .collect()
}

/// Firefox Add-ons' search for `q` (its most used, with none).
pub fn search_url(q: &str) -> String {
    let base = "https://addons.mozilla.org/api/v5/addons/search/?type=extension&app=firefox&page_size=30&lang=en-US";
    if q.is_empty() { format!("{base}&sort=users") } else { format!("{base}&q={}", encode(q).replace("%20", "+")) }
}

/// addons.html's `count`: 1.2M, 34K, 812.
pub fn count(n: f64) -> String {
    if n >= 1e6 {
        let s = format!("{:.1}", n / 1e6);
        format!("{}M", s.strip_suffix(".0").unwrap_or(&s))
    } else if n >= 1e3 {
        format!("{}K", (n / 1e3).round())
    } else {
        format!("{n}")
    }
}

/// addons.html's `text`: a string, or the English of a translated one.
pub fn text(v: &Value) -> String {
    if let Some(s) = v.as_str() {
        return s.to_string();
    }
    let Some(o) = v.as_object() else { return String::new() };
    o.get("en-US").or_else(|| o.get("en-GB")).or_else(|| o.values().next()).and_then(Value::as_str).unwrap_or("").to_string()
}

/// addons.html's colours.
struct Look {
    ink: Rgba,
    soft: Rgba,
    ground: Rgba,
    card: Rgba,
    line: Rgba,
    accent: Rgba,
    on_accent: Rgba,
}

fn look(dark: bool) -> Look {
    if dark {
        Look { ink: Rgba::hex(0xF2F2F5), soft: Rgba::hex(0xA1A1A8), ground: Rgba::hex(0x17171A), card: Rgba::hex(0x222226), line: Rgba(1.0, 1.0, 1.0, 0.1), accent: Rgba::hex(0x9AA4FF), on_accent: Rgba::hex(0x121230) }
    } else {
        Look { ink: Rgba::hex(0x1D1D1F), soft: Rgba::hex(0x6E6E73), ground: Rgba::hex(0xFBFBFD), card: Rgba::hex(0xFFFFFF), line: Rgba(0.0, 0.0, 0.0, 0.09), accent: Rgba::hex(0x3A46A8), on_accent: Rgba::hex(0xFFFFFF) }
    }
}

pub struct AddonsPage {
    pub search: Edit,
    /// The words the list is for.
    shown_q: String,
    results: Vec<Value>,
    note: Option<String>,
    have: HashSet<String>,
    busy: HashSet<String>,
    pub scroll: f32,
    pub room: std::cell::Cell<(f32, R)>,
    pub out: Vec<Value>,
}

const MAX_W: f32 = 860.0;

impl AddonsPage {
    pub fn new(search: Edit, q: String) -> Self {
        search.set_text(&q);
        let page = AddonsPage { search, shown_q: q.clone(), results: Vec::new(), note: None, have: HashSet::new(), busy: HashSet::new(), scroll: 0.0, room: Default::default(), out: vec![json!({"t": "extHave"}), json!({"t": "search", "q": q})] };
        page
    }

    /// The form sent: a search for what is typed.
    pub fn submit(&mut self) {
        let q = self.search.text().trim().to_string();
        self.shown_q = q.clone();
        self.note = None;
        self.out.push(json!({"t": "search", "q": q}));
    }

    /// What blumi says: the search's answer, and which extensions it has.
    pub fn receive(&mut self, m: &Value) {
        match m["t"].as_str().unwrap_or("") {
            "addons" => {
                if m["q"].as_str() != Some(self.shown_q.as_str()) {
                    return; // an older search
                }
                if m["error"].is_string() {
                    self.results.clear();
                    self.note = Some("Firefox Add-ons didn\u{2019}t answer. Check your connection and try again.".into());
                } else {
                    self.results = m["results"].as_array().cloned().unwrap_or_default();
                    self.note = self.results.is_empty().then(|| "No Firefox add-ons found. Try the Chrome Web Store above.".to_string());
                }
                self.scroll = 0.0;
            }
            "extHave" => {
                self.have = m["firefox"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect();
                let have = self.have.clone();
                self.busy.retain(|s| !have.contains(s));
                if super::on(&m["failed"]) {
                    self.busy.clear();
                }
            }
            _ => {}
        }
    }

    /// A press on what `a` names.
    pub fn act(&mut self, a: &Value) {
        match a["do"].as_str().unwrap_or("") {
            "search" => self.submit(),
            "chrome" => {
                let q = self.search.text().trim().to_string();
                let url = if q.is_empty() { "https://chromewebstore.google.com/category/extensions".to_string() } else { format!("https://chromewebstore.google.com/search/{}", encode(&q)) };
                self.out.push(json!({"t": "go", "url": url}));
            }
            "details" => self.out.push(json!({"t": "go", "url": a["url"]})),
            "add" => {
                if let Some(slug) = a["slug"].as_str() {
                    self.busy.insert(slug.to_string());
                    self.out.push(json!({"t": "extAdd", "link": format!("https://addons.mozilla.org/firefox/addon/{slug}/")}));
                }
            }
            _ => {}
        }
    }

    pub fn wheel(&mut self, by: f32) {
        let (room, r) = self.room.get();
        self.scroll = (self.scroll + by).clamp(0.0, (room - r.h).max(0.0));
    }

    pub fn paint(&self, p: &mut Painter<Part>, r: R, dark: bool, look_: &super::prefs_page::Look, images: &std::cell::RefCell<super::images::Images>) {
        let l = look(dark);
        p.fill(r, l.ground);
        p.hit(r, Part::AddonsPage);
        let hot = |part: &Part| look_.hover == Some(part);
        let w = MAX_W.min(r.w);
        let x = r.x + (r.w - w) / 2.0 + 24.0;
        let cw = (w - 48.0).max(0.0);
        let scroll = self.scroll.min((self.room.get().0 - r.h).max(0.0));
        p.push_clip(r);
        let mut y = r.y + 48.0 - scroll;
        let h1 = Style { face: super::text::Face::Named("Segoe UI Variable Display"), ..Style::ui(26.0).weight(600) };
        p.text("Find Extensions", &h1, R::new(x, y, cw, 26.0 * 1.3), l.ink);
        y += 26.0 * 1.3 + 6.0;
        let body = Style::ui(14.0).wrapped(1.45);
        let lede = "Search Firefox Add-ons and the Chrome Web Store in one place. Firefox add-ons are converted to work in blumi when you add them.";
        let lh = p.height(lede, &body, cw).max(14.0 * 1.45);
        p.text(lede, &body, R::new(x, y, cw, lh + 1.0), l.soft);
        y += lh + 22.0;
        // The form: the search box and its button.
        let go_w = p.width("Search", &Style::ui(14.0)) + 28.0 + 2.0;
        let box_h = 15.0 * 1.45 + 22.0 + 2.0;
        let b = R::new(x, y, cw - go_w - 8.0, box_h);
        let focused = look_.focus_addons;
        p.round(b, 12.0, l.card);
        p.outline(b, 12.0, if focused { l.accent } else { l.line }, 1.0);
        let inner = R::new(b.x + 15.0, b.y + (b.h - 15.0 * 1.2) / 2.0, b.w - 30.0, 15.0 * 1.2);
        if self.search.text16().is_empty() {
            p.text("Search extensions, like \u{201C}dark mode\u{201D} or \u{201C}password\u{201D}", &Style::ui(15.0), inner, l.soft);
        }
        p.edit(&self.search, inner, 15.0, l.ink, Rgba(l.accent.0, l.accent.1, l.accent.2, 0.3), l.card, focused && look_.caret);
        p.hit_as(b, Part::Edit(Which::Addons), super::a11y::Access::new(super::a11y::Role::Edit, "Search extensions, like \u{201C}dark mode\u{201D} or \u{201C}password\u{201D}"));
        let go = R::new(b.right() + 8.0, y + (box_h - (14.0 * 1.45 + 14.0)) / 2.0, go_w, 14.0 * 1.45 + 14.0);
        self.button(p, go, "Search", true, false, json!({"do": "search"}), &l, hot);
        y += box_h + 22.0;
        // The Chrome Web Store's box.
        let q = &self.shown_q;
        let title = if q.is_empty() { "Chrome Web Store".to_string() } else { format!("Chrome Web Store results for \u{201C}{q}\u{201D}") };
        let label = if q.is_empty() { "Open the Chrome Web Store" } else { "Show Chrome results" };
        let bw = p.width(label, &Style::ui(14.0)) + 28.0 + 2.0;
        let tw = (cw - 32.0 - 14.0 - bw).max(40.0);
        let sub = "Opens the store here. Each extension's page gets an \u{201C}Add to blumi\u{201D} button.";
        let sub_s = Style::ui(13.0).wrapped(1.45);
        let th = 14.0 * 1.45 + p.height(sub, &sub_s, tw).max(13.0 * 1.45);
        let c = R::new(x, y, cw, th + 28.0 + 2.0);
        p.round(c, 14.0, l.card);
        p.outline(c, 14.0, l.line, 1.0);
        p.text(&title, &Style::ui(14.0).weight(700), R::new(c.x + 17.0, c.y + 15.0, tw, 14.0 * 1.45), l.ink);
        p.text(sub, &sub_s, R::new(c.x + 17.0, c.y + 15.0 + 14.0 * 1.45, tw, th), l.soft);
        let bh = 14.0 * 1.45 + 14.0 + 2.0;
        self.button(p, R::new(c.right() - 17.0 - bw, c.y + (c.h - bh) / 2.0, bw, bh), label, false, false, json!({"do": "chrome"}), &l, hot);
        y += c.h + 8.0 + 26.0;
        // The list of Firefox add-ons.
        let h2 = if q.is_empty() { "POPULAR ON FIREFOX ADD-ONS".to_string() } else { format!("FIREFOX ADD-ONS FOR \u{201C}{}\u{201D}", q.to_uppercase()) };
        p.text(&h2, &Style::ui(13.0).weight(600), R::new(x, y, cw, 13.0 * 1.45), l.soft);
        y += 13.0 * 1.45 + 10.0;
        let cols = (((cw + 10.0) / 390.0).floor() as usize).max(1);
        let card_w = (cw - 10.0 * (cols - 1) as f32) / cols as f32;
        let card_h = 14.0 + 14.0 * 1.45 + 2.0 + 2.0 * 13.0 * 1.45 + 8.0 + 30.0 + 14.0 + 2.0;
        for (i, a) in self.results.iter().enumerate() {
            let (col, row) = (i % cols, i / cols);
            let cr = R::new(x + col as f32 * (card_w + 10.0), y + row as f32 * (card_h + 10.0), card_w, card_h);
            if cr.bottom() < r.y || cr.y > r.bottom() {
                continue;
            }
            self.card(p, cr, a, &l, hot, images);
        }
        let rows = self.results.len().div_ceil(cols);
        y += rows as f32 * (card_h + 10.0) - if rows > 0 { 10.0 } else { 0.0 };
        if let Some(n) = &self.note {
            p.text(n, &Style::ui(14.0).wrapped(1.45), R::new(x, y + 18.0, cw, 14.0 * 1.45 * 2.0), l.soft);
            y += 18.0 + 14.0 * 1.45 + 18.0;
        }
        y += 64.0;
        p.pop_clip();
        let room = y + scroll - r.y;
        self.room.set((room, r));
        if room > r.h + 1.0 {
            let th = (r.h * r.h / room).max(24.0);
            let ty = r.y + (r.h - th) * (scroll / (room - r.h));
            p.round(R::new(r.right() - 7.0, ty + 2.0, 4.0, th - 4.0), 2.0, l.ink.alpha(0.25));
        }
    }

    fn card(&self, p: &mut Painter<Part>, r: R, a: &Value, l: &Look, hot: impl Fn(&Part) -> bool, images: &std::cell::RefCell<super::images::Images>) {
        p.round(r, 14.0, l.card);
        p.outline(r, 14.0, l.line, 1.0);
        let icon = R::new(r.x + 15.0, r.y + 15.0, 40.0, 40.0);
        if let Some(src) = a["icon_data"].as_str() {
            if let Some(bmp) = images.borrow_mut().get(p.ctx, src) {
                p.image(&bmp, icon, 8.0, 1.0);
            }
        }
        let bx = icon.right() + 12.0;
        let bw = (r.right() - 15.0 - bx).max(0.0);
        let mut y = r.y + 15.0;
        p.text(&text(&a["name"]), &Style::ui(14.0).weight(600), R::new(bx, y, bw, 14.0 * 1.45), l.ink);
        y += 14.0 * 1.45 + 2.0;
        // Two lines at most (-webkit-line-clamp: 2).
        let sum = Style::ui(13.0).wrapped(1.45);
        p.push_clip(R::new(bx, y, bw, 2.0 * 13.0 * 1.45));
        p.text(&text(&a["summary"]), &sum, R::new(bx, y, bw, 2.0 * 13.0 * 1.45 + 1.0), l.soft);
        p.pop_clip();
        y += 2.0 * 13.0 * 1.45 + 8.0;
        let slug = a["slug"].as_str().unwrap_or("");
        let added = self.have.contains(slug);
        let busy = self.busy.contains(slug);
        let label = if added { "Added" } else if busy { "Adding\u{2026}" } else { "Add to blumi" };
        let small = Style::ui(12.0);
        let bwid = p.width(label, &small) + 28.0 + 2.0;
        let bh = 12.0 * 1.45 + 14.0 + 2.0;
        let br = R::new(r.right() - 15.0 - bwid, y, bwid, bh);
        self.button(p, br, label, !added, added || busy, json!({"do": "add", "slug": slug}), l, &hot);
        let dw = p.width("Details", &small);
        let dr = R::new(br.x - 10.0 - dw, y, dw, bh);
        let dpart = Part::Addons(json!({"do": "details", "url": a["url"]}));
        p.text("Details", &small, dr, if hot(&dpart) { l.ink } else { l.soft });
        p.fill(R::new(dr.x, dr.y + bh / 2.0 + 7.0, dw, 1.0), l.soft);
        p.hit_as(dr, dpart, super::a11y::Access::new(super::a11y::Role::Link, "Details"));
        let users = a["average_daily_users"].as_f64().filter(|n| *n > 0.0).map(|n| format!("{} users", count(n))).unwrap_or_default();
        let rating = if a["ratings"]["count"].as_f64().unwrap_or(0.0) > 0.0 { format!(" \u{b7} \u{2605} {:.1}", a["ratings"]["average"].as_f64().unwrap_or(0.0)) } else { String::new() };
        p.text(&format!("{users}{rating}"), &small, R::new(bx, y, (dr.x - 10.0 - bx).max(0.0), bh), l.soft);
    }

    fn button(&self, p: &mut Painter<Part>, r: R, label: &str, strong: bool, off: bool, act: Value, l: &Look, hot: impl Fn(&Part) -> bool) {
        let part = Part::Addons(act);
        let a = if off { 0.55 } else { 1.0 };
        let (bg, ink) = if strong { (l.accent, l.on_accent) } else { (l.card, l.ink) };
        p.round(r, r.h / 2.0, bg.alpha(bg.3 * a));
        if !strong {
            p.outline(r, r.h / 2.0, l.line, 1.0);
        }
        if !off && hot(&part) {
            p.round(r, r.h / 2.0, Rgba(0.5, 0.5, 0.5, 0.1));
        }
        let size = r.h - 14.0 - 2.0;
        p.text(label, &Style::ui((size / 1.45).round()).align(Align::Center), r, ink.alpha(a));
        if !off {
            p.hit(r, part);
        }
    }
}

// ---- Find Extensions in a tab, as the interface holds it

impl super::Native {
    /// There while a tab shows blumi://extensions.
    pub(super) fn addons_sync(&mut self) {
        let url = self.s["tabs"].as_array().and_then(|a| a.iter().find(|t| is_addons_page(t["url"].as_str().unwrap_or("")))).and_then(|t| t["url"].as_str()).map(str::to_string);
        match (url, self.addons.is_some()) {
            (Some(url), false) => {
                if let Some(e) = self.new_edit() {
                    self.addons = Some(AddonsPage::new(e, query_of(&url)));
                }
            }
            (None, true) => {
                if self.focus == Some(Which::Addons) {
                    self.focus = None;
                }
                self.addons = None;
            }
            _ => {}
        }
        self.addons_flush();
    }

    pub(super) fn addons_flush(&mut self) {
        let said: Vec<Value> = self.addons.as_mut().map(|p| std::mem::take(&mut p.out)).unwrap_or_default();
        for m in said {
            self.post(json!({"t": "addonsPage", "m": m}));
        }
    }

    pub(super) fn addons_do(&mut self, a: &Value) {
        if let Some(p) = self.addons.as_mut() {
            p.act(a);
        }
        self.addons_flush();
        self.dirty = true;
    }

    pub(super) fn addons_key(&mut self, msg: u32, vk: usize, l: windows::Win32::Foundation::LPARAM) -> bool {
        use windows::Win32::{Foundation::WPARAM, UI::{Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_TAB}, WindowsAndMessaging::WM_KEYDOWN}};
        if msg == WM_KEYDOWN && vk == VK_RETURN.0 as usize {
            if let Some(p) = self.addons.as_mut() {
                p.submit();
            }
            self.addons_flush();
        } else if msg == WM_KEYDOWN && vk == VK_ESCAPE.0 as usize {
            self.focus_edit(None);
        } else if !(msg == WM_KEYDOWN && vk == VK_TAB.0 as usize) {
            if let Some(p) = &self.addons {
                p.search.send(msg, WPARAM(vk), l);
            }
        }
        self.dirty = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_addons_html() {
        assert_eq!(count(1_234_567.0), "1.2M");
        assert_eq!(count(2_000_000.0), "2M");
        assert_eq!(count(34_499.0), "34K");
        assert_eq!(count(812.0), "812");
        assert_eq!(text(&json!({"de": "x", "en-US": "Dark"})), "Dark");
        assert_eq!(text(&json!("Plain")), "Plain");
        assert_eq!(encode("dark mode&x"), "dark%20mode%26x");
        assert!(search_url("").ends_with("&sort=users"));
        assert!(search_url("dark mode").ends_with("&q=dark+mode"));
        assert_eq!(query_of("blumi://extensions?q=dark+mode%21"), "dark mode!");
        assert!(is_addons_page("blumi://extensions?q=x"));
        assert!(!is_addons_page("blumi://extensionsx"));
    }
}
