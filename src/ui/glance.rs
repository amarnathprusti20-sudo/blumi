//! A glance at a tab and a peek into a folded folder or group (app.js's
//! glances), after Search's PinPreview.swift and FolderPeek.swift (MIT, see
//! LICENSE-Search).

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::paint::R;
use super::{Native, Part, on, pref};

/// The glance card's state (`glance` in app.js): the tab waited on and when
/// its picture is asked for, the tab asked for, the row it hangs from, and
/// the card once the picture came.
#[derive(Default)]
pub struct Glance {
    timer: Option<(u64, Instant)>,
    id: Option<u64>,
    anchor: Option<R>,
    pub card: Option<GlanceCard>,
}

pub struct GlanceCard {
    pub id: u64,
    /// The page's picture (a data: address), or empty.
    pub picture: String,
    pub at: (f32, f32),
}

/// The peek's state (`peek` in app.js): the heading waited on, when it goes
/// once the pointer has left, the heading shown, and its box.
#[derive(Default)]
pub struct Peek {
    timer: Option<(String, Value, bool, R, Instant)>,
    away: Option<Instant>,
    key: Option<String>,
    pub shown: Option<PeekBox>,
}

pub struct PeekBox {
    /// The pages, the one looked at last first, as they were when shown.
    pub tabs: Vec<Value>,
    pub at: (f32, f32),
}

const MAIL_HOSTS: [&str; 9] =
    ["mail.google.com", "outlook.live.com", "outlook.office.com", "outlook.office365.com", "mail.proton.me", "app.fastmail.com", "mail.yahoo.com", "mail.zoho.com", "app.hey.com"];

/// `(3) …` at the front of `t`: the count, "99+" past 99, None for none.
fn count(t: &str) -> Option<String> {
    let t = t.trim_start();
    let rest = t.strip_prefix('(')?;
    // \d[\d,.\s ]*\+?\)
    let mut chars = rest.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_digit() {
        return None;
    }
    let mut end = first.len_utf8();
    for (i, c) in chars {
        if c.is_ascii_digit() || c == ',' || c == '.' || c.is_whitespace() {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    let mut tail = &rest[end..];
    let body_end = if let Some(r) = tail.strip_prefix('+') {
        tail = r;
        end + 1
    } else {
        end
    };
    if !tail.starts_with(')') {
        return None;
    }
    // parseInt of what is left once , . spaces and + are gone.
    let digits: String = rest[..body_end].chars().filter(|c| !(*c == ',' || *c == '.' || c.is_whitespace() || *c == '+')).collect();
    let lead: String = digits.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: u64 = lead.parse().ok()?;
    if n == 0 {
        return None;
    }
    Some(if n > 99 { "99+".into() } else { n.to_string() })
}

/// The host of `url` as `new URL(url).hostname` gives it (lower case, no
/// port), or empty.
pub fn hostname(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return String::new() };
    if scheme.is_empty() {
        return String::new();
    }
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let auth = auth.rsplit_once('@').map(|a| a.1).unwrap_or(auth);
    let host = if auth.starts_with('[') { auth.split_inclusive(']').next().unwrap_or(auth) } else { auth.split(':').next().unwrap_or(auth) };
    host.to_lowercase()
}

/// unreadOf: what a title says is waiting.
pub fn unread_of(title: &str, url: &str) -> Option<String> {
    if let Some(n) = count(title) {
        return Some(n);
    }
    if !MAIL_HOSTS.contains(&hostname(url).as_str()) {
        return None;
    }
    let part = title.split(" - ").next().unwrap_or("");
    let part = part.split(" \u{2013} ").next().unwrap_or("");
    let at = part.find('(')?;
    count(&part[at..])
}

impl Native {
    /// wantsGlance.
    fn wants_glance(&self, t: &Value) -> bool {
        if !on(pref(&self.s, "pins.preview")) || on(&t["blank"]) || self.rename.is_some() {
            return false;
        }
        if t["pin"].is_null() && !on(pref(&self.s, "tabs.preview")) {
            return false;
        }
        let in_split = self.s["split"]["pages"].as_array().is_some_and(|l| l.iter().any(|p| p["id"] == t["id"]));
        t["id"] != self.s["active"] && !in_split
    }

    pub(super) fn hide_glance(&mut self) {
        let g = std::mem::take(&mut self.glance);
        if let Some(c) = g.card {
            self.images.borrow_mut().drop_url(&c.picture);
            self.dirty = true;
        }
    }

    /// The pointer onto `at` (its mouseover): a tab waited on 600 ms, or at
    /// once while a card is up; off the tabs, the card goes.
    pub(super) fn glance_hover(&mut self, at: Option<&Part>) {
        let id = match at {
            Some(Part::Tab(id) | Part::TabX(id) | Part::Square(id) | Part::PinRow(id)) => *id,
            _ => {
                if self.glance.id.is_some() {
                    self.hide_glance();
                }
                return;
            }
        };
        if Some(id) == self.glance.id {
            return;
        }
        let wants = self.tab_of(id).is_some_and(|t| self.wants_glance(t));
        if !wants {
            self.hide_glance();
            return;
        }
        let up = self.glance.card.is_some();
        let anchor = at.and_then(|p| self.rect_of_part(p));
        self.glance.anchor = anchor;
        self.glance.timer = Some((id, Instant::now() + Duration::from_millis(if up { 0 } else { 600 })));
    }

    /// gotPreview: the card beside the column, or under the strip's row.
    pub(super) fn got_preview(&mut self, m: &Value) {
        let Some(id) = m["id"].as_u64() else { return };
        let Some(anchor) = self.glance.anchor.filter(|_| self.glance.id == Some(id)) else { return };
        if self.tab_of(id).is_none() {
            return;
        }
        let sidebar = self.sidebar();
        let left = sidebar && pref(&self.s, "sidebar.position").as_str() != Some("right");
        let side = self.out.panel.unwrap_or_default();
        let x = if left { side.right() + 8.0 } else { anchor.x.max(8.0) };
        let y = (if sidebar { anchor.y } else { anchor.bottom() + 6.0 }).min(self.size.1 - 220.0).max(8.0);
        if let Some(old) = self.glance.card.take() {
            self.images.borrow_mut().drop_url(&old.picture);
        }
        self.glance.card = Some(GlanceCard { id, picture: m["picture"].as_str().unwrap_or("").to_string(), at: (x, y) });
        self.dirty = true;
    }

    /// The folder or group a heading is, if it is shut: its key, id, and
    /// whether it is a folder.
    fn peek_head(&self, at: Option<&Part>) -> Option<(String, Value, bool)> {
        let find = |list: &str, id: &Value| self.s[list].as_array().and_then(|l| l.iter().find(|f| f["id"] == *id)).is_some_and(|f| on(&f["collapsed"]));
        match at {
            Some(Part::Folder(id)) if find("folders", id) => Some((format!("f{}", key_of(id)), id.clone(), true)),
            Some(Part::Head(id)) if find("groups", id) => Some((format!("g{}", key_of(id)), id.clone(), false)),
            _ => None,
        }
    }

    /// The pointer onto `at`: a shut heading waited on 500 ms; off it and
    /// off the box, the box goes 300 ms later.
    pub(super) fn peek_hover(&mut self, at: Option<&Part>) {
        if matches!(at, Some(Part::PeekBox | Part::PeekRow(_))) {
            self.peek.away = None; // its mouseenter
            return;
        }
        if !on(pref(&self.s, "pins.peek")) || !self.sidebar() {
            if self.peek.shown.is_some() && self.peek.away.is_none() {
                self.peek.away = Some(Instant::now() + Duration::from_millis(300)); // its mouseleave
            }
            return;
        }
        let Some((key, id, folder)) = self.peek_head(at) else {
            if self.peek.key.is_some() {
                self.peek.timer = None;
                self.peek.away = Some(Instant::now() + Duration::from_millis(300));
            }
            return;
        };
        self.peek.away = None;
        if self.peek.key.as_ref() == Some(&key) {
            return;
        }
        let head = at.and_then(|p| self.rect_of_part(p)).unwrap_or_default();
        self.peek.timer = Some((key, id, folder, head, Instant::now() + Duration::from_millis(500)));
    }

    pub(super) fn hide_peek(&mut self) {
        let had = self.peek.shown.is_some();
        self.peek = Peek::default();
        if had {
            self.dirty = true;
        }
    }

    pub(super) fn peek_click(&mut self, i: usize) {
        let id = self.peek.shown.as_ref().and_then(|b| b.tabs.get(i)).map(|t| t["id"].clone());
        if let Some(id) = id {
            self.post(json!({"t": "activate", "id": id}));
            self.hide_peek();
        }
    }

    /// The glance's and the peek's timers, run as each frame is drawn.
    pub(super) fn glance_tick(&mut self) {
        let now = Instant::now();
        if let Some((id, at)) = self.glance.timer {
            if now >= at {
                self.glance.timer = None;
                self.glance.id = Some(id);
                self.post(json!({"t": "preview", "id": id}));
                self.dirty = true;
            }
        }
        if self.peek.away.is_some_and(|a| now >= a) {
            self.hide_peek();
        }
        if let Some((key, id, folder, head, at)) = self.peek.timer.clone() {
            if now >= at {
                self.peek.timer = None;
                let mut tabs: Vec<Value> = self.s["tabs"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .filter(|t| if folder { !t["pin"].is_null() && t["pin"]["folder"] == id } else { key_of(&t["group"]) == key_of(&id) && !t["group"].is_null() })
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                if tabs.is_empty() {
                    return;
                }
                tabs.sort_by(|a, b| b["touched"].as_f64().unwrap_or(0.0).total_cmp(&a["touched"].as_f64().unwrap_or(0.0)));
                let side = self.out.panel.unwrap_or_default();
                let y = head.y.min(self.size.1 - 40.0 - tabs.len() as f32 * 30.0).max(8.0);
                self.peek.key = Some(key);
                self.peek.shown = Some(PeekBox { tabs, at: (side.right() + 6.0, y) });
                self.dirty = true;
            }
        }
    }

    pub(super) fn glance_waiting(&self) -> bool {
        self.glance.timer.is_some() || self.peek.timer.is_some() || self.peek.away.is_some()
    }
}

/// An id as `dataset` gives it: a string's text, else its JSON.
fn key_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_matches_app_js() {
        assert_eq!(unread_of("(3) Inbox", "https://x.com"), Some("3".into()));
        assert_eq!(unread_of("  (1,234) feed", "https://x.com"), Some("99+".into()));
        assert_eq!(unread_of("(0) none", "https://x.com"), None);
        assert_eq!(unread_of("(12+) more", "https://x.com"), Some("12".into()));
        assert_eq!(unread_of("Inbox (7) - me@x - Gmail", "https://mail.google.com/mail/u/0/"), Some("7".into()));
        assert_eq!(unread_of("Inbox (7) - me@x - Gmail", "https://example.com/"), None);
        assert_eq!(unread_of("Inbox \u{2013} (2)", "https://outlook.live.com/mail"), None);
        assert_eq!(unread_of("Inbox", "https://mail.google.com/"), None);
        assert_eq!(unread_of("(a) x", "https://x.com"), None);
    }

    #[test]
    fn hostname_as_url_gives_it() {
        assert_eq!(hostname("https://WWW.Example.com:8080/a?b"), "www.example.com");
        assert_eq!(hostname("https://user:pw@mail.google.com/x"), "mail.google.com");
        assert_eq!(hostname("about:blank"), "");
    }
}
