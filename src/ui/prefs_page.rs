//! Settings, drawn by blumi: ui/settings.js and settings.css in Rust. The
//! wording follows Search for Mac's own settings (MIT, see LICENSE-Search),
//! with Ctrl for Cmd. Every change goes to blumi as settings.js sent it
//! (`set`, `passwordAdd`…), and blumi answers with the new values.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde_json::{Value, json};

use super::{
    Part,
    edit::Edit,
    field::Which,
    menu::{Act, Item, Items},
    paint::{Painter, R},
    text::{Align, Style},
    theme::{Rgba, Theme},
};

/// Settings' text boxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoxId {
    Site,
    List,
    Mine,
    Route,
    Profile,
    Custom,
    ExtLink,
    PwFilter,
    PwSite,
    PwUser,
    PwPass,
    /// A profile's name, by its place in the list.
    ProfileName(usize),
}

impl BoxId {
    const FIXED: [BoxId; 11] = [BoxId::Site, BoxId::List, BoxId::Mine, BoxId::Route, BoxId::Profile, BoxId::Custom, BoxId::ExtLink, BoxId::PwFilter, BoxId::PwSite, BoxId::PwUser, BoxId::PwPass];
}

/// What a press on the page does: a pill, a switch, a choice. Kept as JSON
/// so a menu row can carry it too.
pub type Do = Value;

/// What the host does after an action.
pub enum Effect {
    None,
    /// A <select>: a blumi menu under the box.
    Menu(Items),
    /// The keyboard to a box.
    Focus(BoxId),
}

/// A password shown or copied: what is said, and until when.
struct Shown {
    text: String,
    code: bool,
    until: Instant,
}

pub struct PrefsPage {
    p: Value,
    fonts: Vec<String>,
    engines: Value,
    filters: Value,
    spaces: Value,
    profiles: Value,
    upd: Value,
    sync: Value,
    pw_list: Vec<Value>,
    pw_never: Vec<String>,
    pw_shown: HashMap<String, Shown>,
    pw_adding: bool,
    pw_eye: bool,
    ex_list: Vec<Value>,
    ex_busy: bool,
    ex_note: String,
    ex_open: Option<String>,
    im_sources: Vec<Value>,
    im_pick: Option<String>,
    im_profile: Option<String>,
    im_what: [bool; 3],
    im_busy: bool,
    im_note: String,
    /// "Delete…" pressed once: the second press does it.
    sure: HashSet<String>,
    pub boxes: HashMap<BoxId, Edit>,
    bad: HashSet<BoxId>,
    /// The route line's space, before Add.
    route_to: Option<String>,
    /// The column width slider while dragged.
    pub slider: Option<f32>,
    pub scroll: f32,
    /// How tall the content was, and the box it was drawn in.
    pub room: std::cell::Cell<(f32, R)>,
    /// The slider's track as last drawn.
    pub track: std::cell::Cell<R>,
    /// In a tab (no title band).
    pub tab: bool,
    /// Its window is maximised (the band's middle door restores).
    pub max: bool,
    hwnd: windows::Win32::Foundation::HWND,
    family: String,
    /// What it said, for blumi (settings.js's posts).
    pub out: Vec<Value>,
}

const MAX_W: f32 = 640.0;
const LINE: f32 = 1.4;
const ROW_PAD: f32 = 11.0;
const IN_H: f32 = 13.0 * LINE + 10.0 + 2.0;
const PILL_H: f32 = 12.0 * LINE + 8.0;

/// One control on a row's right, or in a line of them.
enum W {
    Switch(bool, Do),
    Seg(Vec<(String, bool, Do)>),
    Select(String, Do),
    Pill(String, Do, bool),
    Input(BoxId, f32, &'static str),
    Check(bool, String, Do),
    Slider(f32),
    Muted(String),
    Code(String),
}

/// What sits under a row's title, in its text column.
enum Below {
    Input(BoxId, &'static str),
    Adder(BoxId, &'static str, Do),
    Area(BoxId, String),
    Line(Vec<W>),
    Report(Vec<(&'static str, Vec<String>)>),
}

struct Row {
    title: String,
    detail: Option<String>,
    ctl: Vec<W>,
    sub: bool,
    below: Vec<Below>,
    url: bool,
}

fn row(title: impl Into<String>, detail: Option<&str>, ctl: Vec<W>) -> Row {
    Row { title: title.into(), detail: detail.map(str::to_string), ctl, sub: false, below: Vec::new(), url: false }
}

impl Row {
    fn sub(mut self) -> Self {
        self.sub = true;
        self
    }
    fn below(mut self, b: Below) -> Self {
        self.below.push(b);
        self
    }
    fn detail(mut self, d: String) -> Self {
        self.detail = Some(d);
        self
    }
}

fn set(key: &str, value: Value) -> Do {
    json!({"set": key, "value": value})
}
fn post(m: Value) -> Do {
    json!({"post": m})
}
fn local(a: &str) -> Do {
    json!({"local": a})
}

/// settings.js's siteOf: the site a typed address or name is.
pub fn site_of(text: &str) -> Option<String> {
    let mut v = text.trim().to_lowercase();
    if let Some(i) = v.find("://") {
        let scheme = &v[..i];
        if !scheme.is_empty() && scheme.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) {
            let rest = &v[i + 3..];
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let host = &rest[..end];
            let host = host.rsplit('@').next().unwrap_or(host);
            let host = host.split(':').next().unwrap_or(host);
            v = host.to_string();
        }
    }
    let v = v.strip_prefix("*.").unwrap_or(&v).to_string();
    let v = v.strip_prefix("www.").unwrap_or(&v).to_string();
    let v = match v.find(['/', '?', '#']) {
        Some(i) => v[..i].to_string(),
        None => v,
    };
    let v = v.strip_suffix('.').unwrap_or(&v).to_string();
    (!v.is_empty() && v.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-') && v.contains('.')).then_some(v)
}

/// A filter list's address, as settings.js accepted it.
pub fn list_ok(v: &str) -> bool {
    let Some(rest) = v.strip_prefix("https://").or_else(|| v.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).map(|_| &v[8..])) else { return false };
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..host_end];
    !host.is_empty() && !host.contains(char::is_whitespace) && !host.contains('@') && !rest[host_end..].contains(char::is_whitespace)
}

/// The custom search address, as settings.js checked it: None when wrong.
pub fn custom_ok(text: &str) -> Option<String> {
    let v = text.trim().replace("{searchTerms}", "%s");
    let lower = v.to_ascii_lowercase();
    let rest = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://"));
    let ok = rest.is_some_and(|r| !r.is_empty()) && !v.contains(char::is_whitespace) && v.contains("%s");
    ok.then_some(v)
}

/// A time as settings.js's `when` and the sync line showed it.
fn when(secs: f64, time_only: bool) -> String {
    use windows::Win32::{Foundation::FILETIME, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    let ticks = ((secs + 11_644_473_600.0) * 10_000_000.0) as u64;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut st) = Default::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut st).is_err() {
            return String::new();
        }
    }
    let h = if st.wHour % 12 == 0 { 12 } else { st.wHour % 12 };
    let ampm = if st.wHour < 12 { "am" } else { "pm" };
    let time = format!("{h}:{:02} {ampm}", st.wMinute);
    if time_only {
        return time;
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {}, {}, {time}", st.wDay, MONTHS[(st.wMonth as usize).clamp(1, 12) - 1], st.wYear)
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl PrefsPage {
    pub fn new(hwnd: windows::Win32::Foundation::HWND, family: String, tab: bool) -> Self {
        let mut page = PrefsPage {
            p: Value::Null,
            fonts: Vec::new(),
            engines: Value::Null,
            filters: Value::Null,
            spaces: Value::Null,
            profiles: Value::Null,
            upd: Value::Null,
            sync: Value::Null,
            pw_list: Vec::new(),
            pw_never: Vec::new(),
            pw_shown: HashMap::new(),
            pw_adding: false,
            pw_eye: false,
            ex_list: Vec::new(),
            ex_busy: false,
            ex_note: String::new(),
            ex_open: None,
            im_sources: Vec::new(),
            im_pick: None,
            im_profile: None,
            im_what: [true; 3],
            im_busy: false,
            im_note: String::new(),
            sure: HashSet::new(),
            boxes: HashMap::new(),
            bad: HashSet::new(),
            route_to: None,
            slider: None,
            scroll: 0.0,
            room: Default::default(),
            track: Default::default(),
            tab,
            max: false,
            hwnd,
            family,
            out: Vec::new(),
        };
        for id in BoxId::FIXED {
            page.add_box(id);
        }
        if let Some(e) = page.boxes.get(&BoxId::Mine) {
            e.set_mode(true, false);
        }
        if let Some(e) = page.boxes.get(&BoxId::PwPass) {
            e.set_mode(false, true);
        }
        // settings.js's first posts.
        page.out.extend([json!({"t": "ready"}), json!({"t": "passwords"}), json!({"t": "importSources"}), json!({"t": "extensions"})]);
        page
    }

    fn add_box(&mut self, id: BoxId) {
        let look = super::edit::Look { family: self.family.clone(), px: 13.0, weight: 400, ink: [0, 0, 0], sel: [200, 200, 200], ground: [255, 255, 255] };
        if let Some(e) = Edit::new(self.hwnd, look) {
            self.boxes.insert(id, e);
        }
    }

    pub fn text(&self, id: BoxId) -> String {
        self.boxes.get(&id).map(|e| e.text()).unwrap_or_default()
    }
    fn clear(&self, id: BoxId) {
        if let Some(e) = self.boxes.get(&id) {
            e.set_text("");
        }
    }

    /// The chosen font, for the page's own text.
    pub fn font(&self) -> &str {
        self.p["font"].as_str().unwrap_or("")
    }

    pub fn ready(&self) -> bool {
        !self.p.is_null()
    }

    /// A message from blumi, as settings.js's listener took them. `focus`:
    /// the box with the keyboard, left as it is.
    pub fn receive(&mut self, m: &Value, focus: Option<BoxId>) {
        match m["t"].as_str().unwrap_or("") {
            "prefs" => {
                let mine = &m["prefs"]["shield.myFilters"];
                if self.p.is_null() || self.p["shield.myFilters"] != *mine {
                    if let Some(e) = self.boxes.get(&BoxId::Mine) {
                        e.set_text(mine.as_str().unwrap_or(""));
                    }
                }
                self.upd = m["update"].clone();
                self.sync = m["sync"].clone();
                self.p = m["prefs"].clone();
                self.fonts = m["fonts"].as_array().map(|a| a.iter().filter_map(|f| f.as_str().map(str::to_string)).collect()).unwrap_or_default();
                self.engines = m["engines"].clone();
                self.filters = m["filters"].clone();
                self.spaces = m["spaces"].clone();
                self.profiles = m["profiles"].clone();
                if focus != Some(BoxId::Custom) {
                    if let Some(e) = self.boxes.get(&BoxId::Custom) {
                        e.set_text(self.p["search.custom"].as_str().unwrap_or(""));
                    }
                    self.bad.remove(&BoxId::Custom);
                }
                // A box for each profile's name, its name in it.
                let names: Vec<String> = self.profiles.as_array().map(|a| a.iter().map(|p| p["name"].as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
                self.boxes.retain(|k, _| !matches!(k, BoxId::ProfileName(i) if *i >= names.len()));
                for (i, name) in names.iter().enumerate() {
                    let id = BoxId::ProfileName(i);
                    if !self.boxes.contains_key(&id) {
                        self.add_box(id);
                    }
                    if focus != Some(id) {
                        if let Some(e) = self.boxes.get(&id) {
                            if e.text() != *name {
                                e.set_text(name);
                            }
                        }
                    }
                }
            }
            "passwords" => {
                self.pw_list = m["list"].as_array().cloned().unwrap_or_default();
                self.pw_never = m["never"].as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default();
            }
            "passwordShown" => {
                let k = format!("{}\n{}", m["site"].as_str().unwrap_or(""), m["account"].as_str().unwrap_or(""));
                let (text, code, ms) = if super::on(&m["refused"]) {
                    ("Not shown: Windows Hello did not confirm it was you".to_string(), false, 3000)
                } else if super::on(&m["copied"]) {
                    ("Copied".to_string(), false, 3000)
                } else {
                    // Never for longer than it takes to read it.
                    (m["password"].as_str().unwrap_or("").to_string(), true, 20000)
                };
                self.pw_shown.insert(k, Shown { text, code, until: Instant::now() + std::time::Duration::from_millis(ms) });
            }
            "win" => self.max = super::on(&m["max"]),
            "extensions" => {
                self.ex_list = m["list"].as_array().cloned().unwrap_or_default();
                self.ex_busy = super::on(&m["busy"]);
                self.ex_note = m["note"].as_str().unwrap_or("").to_string();
            }
            "importSources" => {
                self.im_sources = m["sources"].as_array().cloned().unwrap_or_default();
                if self.im_pick.is_none() {
                    self.im_pick = self.im_sources.first().and_then(|s| s["name"].as_str()).map(str::to_string);
                }
            }
            "imported" => {
                self.im_busy = false;
                let n = |k: &str| m[k].as_u64().unwrap_or(0);
                let mut parts = Vec::new();
                if n("bookmarks") > 0 {
                    parts.push(plural(n("bookmarks"), "bookmark", "bookmarks"));
                }
                if n("history") > 0 {
                    parts.push(format!("{} of history", plural(n("history"), "page", "pages")));
                }
                if n("passwords") > 0 {
                    parts.push(plural(n("passwords"), "password", "passwords"));
                }
                let mut note = if parts.is_empty() { "Nothing new to bring in.".to_string() } else { format!("Brought in {}.", parts.join(", ")) };
                let sealed = n("sealed");
                if sealed > 0 {
                    let name = m["name"].as_str().unwrap_or("");
                    note += &format!(" {sealed} password{} locked to {name}: export them from {name} as a .csv file (in its password settings) and choose that file below.", if sealed == 1 { " is" } else { "s are" });
                }
                self.im_note = note;
            }
            _ => {}
        }
    }

    /// Shown passwords whose time is up go; when the next one does.
    pub fn tick(&mut self) -> Option<u32> {
        let now = Instant::now();
        self.pw_shown.retain(|_, s| s.until > now);
        self.pw_shown.values().map(|s| (s.until - now).as_millis() as u32 + 1).min()
    }

    /// When the next shown password goes, in ms.
    pub fn due(&self) -> Option<u32> {
        let now = Instant::now();
        self.pw_shown.values().map(|s| s.until.saturating_duration_since(now).as_millis() as u32 + 1).min()
    }

    // ---- what the page holds, row by row (settings.js's render)

    fn pv(&self, k: &str) -> &Value {
        &self.p[k]
    }
    fn pon(&self, k: &str) -> bool {
        super::on(&self.p[k])
    }
    fn toggle(&self, key: &str, invert: bool) -> W {
        let v = self.pon(key);
        let on = if invert { !v } else { v };
        W::Switch(on, set(key, json!(if invert { on } else { !on })))
    }
    fn choose(&self, key: &str, choices: &[(&str, &str)]) -> W {
        let now = self.pv(key);
        W::Seg(choices.iter().map(|(v, l)| (l.to_string(), now.as_str() == Some(*v), set(key, json!(v)))).collect())
    }
    fn engine_label(&self, key: &str) -> String {
        let now = self.pv(key).as_str().unwrap_or("");
        if now == "none" {
            return "Off".into();
        }
        if now == "custom" {
            return "Custom\u{2026}".into();
        }
        self.engines.as_array().and_then(|a| a.iter().find(|e| e["key"] == now)).and_then(|e| e["name"].as_str()).unwrap_or(now).to_string()
    }

    fn groups(&self) -> Vec<(&'static str, Vec<Row>)> {
        let sidebar = self.pon("sidebar");
        let layout = if sidebar { self.pv("sidebar.position").as_str().unwrap_or("left") } else { "top" };
        let width = self.slider.unwrap_or(super::num(self.pv("sidebar.width"), 232.0));
        let font = self.font();
        let font_label = if font.is_empty() { "Windows default".to_string() } else if self.fonts.iter().any(|f| f == font) { font.to_string() } else { format!("{font} (not installed)") };
        let sleep = self.pv("tabs.sleep.minutes").as_i64().unwrap_or(30);
        let sleep_label = SLEEP.iter().find(|(v, _)| *v == sleep).map(|(_, l)| l.to_string()).unwrap_or_else(|| format!("{sleep} minutes"));
        let uses_custom = self.pv("search.engine") == "custom" || self.pv("search.shift") == "custom";
        let mut appearance = vec![
            row("Appearance", Some("Light, dark, or whatever Windows is doing. Pages follow it too"), vec![self.choose("look", &[("system", "System"), ("light", "Light"), ("dark", "Dark")])]),
            row("Tabs", Some("Across the top of the window, or down a side as a column"), vec![W::Seg(
                [("top", "Top"), ("left", "Left"), ("right", "Right")].iter().map(|(v, l)| (l.to_string(), layout == *v, json!({"layout": v}))).collect(),
            )]),
        ];
        if sidebar {
            appearance.push(row("Column width", Some("Drag the column\u{2019}s edge too; double-click it to reset"), vec![W::Slider(width), W::Muted(format!("{}", width.round()))]).sub());
            appearance.push(row("The page as a card", Some("A little room around the page, with rounded corners"), vec![self.toggle("layout.cards", false)]).sub());
            appearance.push(row("Hide the column until the pointer reaches the edge", Some("The page takes the whole window; Ctrl+S keeps the tabs out"), vec![self.toggle("sidebar.hides", false)]).sub());
            appearance.push(row("Roomier tabs", Some("Taller rows and larger titles in the column"), vec![self.toggle("sidebar.roomy", false)]).sub());
        } else {
            appearance.push(row("Shorter tab bar", Some("Only a few points above and below the tabs, for more of the page"), vec![self.toggle("tabs.compact", false)]).sub());
            appearance.push(row("Back, forward and reload on the left", Some("Before the tabs"), vec![self.toggle("toolbar.left", false)]).sub());
        }
        appearance.extend([
            row("Tabs show", Some("A letter or the site\u{2019}s icon"), vec![self.choose("glyph", &[("icons", "Icons"), ("letters", "Letters")])]),
            row("Show the address on the tab you\u{2019}re on", Some("Its site in place of its title; the title comes back under the pointer"), vec![self.toggle("tabs.address", false)]),
            row("High contrast text", Some("Tab titles in black or white, instead of soft grey"), vec![self.toggle("tabs.highContrast", false)]),
            row("Font", Some("For the tabs, menus and Settings. Any font on this PC"), vec![W::Select(font_label, json!({"menu": "font"}))]),
        ]);
        if !font.is_empty() {
            appearance.push(row("Use it on websites too", Some("Over each site\u{2019}s own font. Icons and code keep theirs"), vec![self.toggle("font.pages", false)]).sub());
        }
        appearance.push(row("Dim sleeping tabs", Some("A resting tab\u{2019}s title and icon fade until you go to it"), vec![self.toggle("tabs.sleep.dim", false)]));

        let mut buttons = vec![
            row("Back", None, vec![self.toggle("helm.back.hidden", true)]),
            row("Forward", None, vec![self.toggle("helm.forward.hidden", true)]),
            row("Reload", Some("Untick any you reach with the keys: the tabs get the room"), vec![self.toggle("helm.reload.hidden", true)]),
        ];
        if sidebar {
            buttons.push(row("New tab under the tabs", None, vec![self.toggle("column.newTab.hidden", true)]));
        }

        let mut address = vec![row("Always show the address bar", Some("The page\u{2019}s full address, always in sight to type in"), vec![self.toggle("address.shown", false)])];
        if self.pon("address.shown") && sidebar && self.pon("layout.cards") {
            address.push(row("Address bar position", Some("With the tabs down a side"), vec![self.choose("address.place", &[("side", "In the column"), ("page", "Above the page")])]).sub());
        }
        if self.pon("address.shown") && !sidebar {
            address.push(row("Address width", Some("Before the tabs across the top"), vec![self.choose("address.width", &[("small", "Small"), ("medium", "Medium")])]).sub());
        }

        let mut search = vec![
            row("Search with", Some("Where words that aren\u{2019}t an address go"), vec![W::Select(self.engine_label("search.engine"), json!({"menu": "engine", "key": "search.engine"}))]),
            row("Shift+Enter searches with", Some("Off: Shift+Enter does what Enter does"), vec![W::Select(self.engine_label("search.shift"), json!({"menu": "engine", "key": "search.shift", "none": true}))]),
        ];
        if uses_custom {
            search.push(row("Custom search address", Some("Put %s where the words go"), vec![]).sub().below(Below::Input(BoxId::Custom, "https://example.com/search?q=%s")));
        }

        let mut tabs = vec![row("New tab position", Some("Where a link or Ctrl+T\u{2019}s new tab goes in the row"), vec![self.choose("tabs.newPlace", &[("next", "After current"), ("top", if sidebar { "Top" } else { "Leftmost" }), ("end", if sidebar { "Bottom" } else { "Rightmost" })])])];
        if self.pv("tabs.newPlace") == "next" {
            tabs.push(row("Ctrl+T opens after current too", Some("Ctrl+T\u{2019}s new tab goes right after the tab you\u{2019}re on, as a Ctrl-clicked link does"), vec![self.toggle("tabs.newAfterCurrent", false)]).sub());
        }
        tabs.extend([
            row("Ctrl+T always opens another tab", Some("Even with an empty new tab open"), vec![self.toggle("tabs.newEveryTime", false)]).sub(),
            row("Closing a tab goes back to the one before", Some("Otherwise you land on the tab beside it"), vec![self.toggle("tabs.closeGoesBack", false)]),
            row("Keep the window when its last tab closes", Some("Ctrl+W on the last, empty tab leaves it; Ctrl+Shift+W closes the window"), vec![self.toggle("tabs.keepWindow", false)]),
            row("Close the window with its last page", Some("Ctrl+W on the only page closes the window instead of leaving an empty tab"), vec![self.toggle("tabs.closeWindowWithPage", false)]).sub(),
            row("Put tabs to sleep after", Some("A tab you haven\u{2019}t gone to in this long gives back its memory, and picks up where it was when you come back. Never one playing sound or holding something typed"), vec![W::Select(sleep_label, json!({"menu": "sleep"}))]),
            row("Open sized pop-ups in small windows", Some("A sign-in or checkout box a site opens at its own size gets a small window, not a tab"), vec![self.toggle("tabs.popupWindows", false)]),
            row("Ctrl+W closes the tab under the address field", Some("Otherwise it puts the field away first"), vec![self.toggle("tabs.closeUnderField", false)]).sub(),
        ]);

        let pages = vec![
            row("Reading mode follows light and dark", Some("Its own light and dark in the corner of an article; off, articles are always light"), vec![self.toggle("reader.follows", false)]),
            row("Preview pins on hover", Some("Rest on a pin for a card with a picture of its page as you last left it"), vec![self.toggle("pins.preview", false)]),
            row("Preview every tab on hover", None, vec![self.toggle("tabs.preview", false)]).sub(),
            row("Peek into folded folders and groups", Some("Rest on a folded heading to see its pages beside the column"), vec![self.toggle("pins.peek", false)]),
            row("Float a playing video when you leave its tab", Some("It keeps playing in a small window above everything. Double-click it to go back"), vec![self.toggle("float.leave", false)]),
            row("Move and resize with Hide Elements", Some("Drag what is outlined to move it, its right or bottom edge to resize it. A click still hides"), vec![self.toggle("hiding.shapes", false)]),
        ];
        let fresh = self.pon("start.fresh");
        let window = self.pon("settings.window");
        let opening = vec![
            row("When blumi opens", Some("Your last tabs come back as they were, or a new tab on its own"), vec![W::Seg(vec![("Last session".into(), !fresh, set("start.fresh", json!(false))), ("New tab".into(), fresh, set("start.fresh", json!(true)))])]),
            row("Settings opens", Some("In a tab like any page, or in its own small window"), vec![W::Seg(vec![("In a tab".into(), !window, set("settings.window", json!(false))), ("In a window".into(), window, set("settings.window", json!(true)))])]),
        ];
        vec![
            ("Appearance", appearance),
            ("Buttons", buttons),
            ("Address", address),
            ("Search", search),
            ("Tabs", tabs),
            ("Blocking", self.blocking()),
            ("Pages", pages),
            ("Passwords", self.passwords()),
            ("Import", self.importing()),
            ("Sync", self.syncing()),
            ("Extensions", self.extensions()),
            ("About blumi", self.about()),
            ("Profiles", self.profile_rows()),
            ("Send Links to a Space", self.routes()),
            ("Opening", opening),
        ]
    }

    fn sure_pill(&self, key: String, first: &str, second: &str, m: Value) -> W {
        let sure = self.sure.contains(&key);
        W::Pill(if sure { second } else { first }.into(), json!({"sure": key, "post": m}), false)
    }

    fn blocking(&self) -> Vec<Row> {
        let mut rows = vec![row("Block ads and trackers", Some("Stops companies that only track you, and YouTube\u{2019}s ads"), vec![self.toggle("shield", false)])];
        if !self.pon("shield") {
            return rows;
        }
        rows.push(row("Sites it\u{2019}s off for", Some("Includes subdomains. Open pages change when reloaded."), vec![]).sub().below(Below::Adder(BoxId::Site, "example.com", local("addSite"))));
        for host in self.pv("shield.paused").as_array().into_iter().flatten().filter_map(|h| h.as_str()) {
            let rest: Vec<&Value> = self.pv("shield.paused").as_array().into_iter().flatten().filter(|p| p.as_str() != Some(host)).collect();
            rows.push(row(host, None, vec![W::Pill("Remove".into(), set("shield.paused", json!(rest)), false)]).sub());
        }
        rows.push(row("Use my own filters", Some("Add rules and filter lists in uBlock Origin or Adblock Plus syntax."), vec![self.toggle("shield.custom", false)]).sub());
        if !self.pon("shield.custom") {
            return rows;
        }
        let saved = self.pv("shield.myFilters").as_str().unwrap_or("");
        let same = self.text(BoxId::Mine).replace('\r', "\n") == saved;
        rows.push(
            row("My filters", None, vec![W::Pill("Save".into(), local("saveMine"), same)])
                .sub()
                .below(Below::Area(BoxId::Mine, "Enter one filter per line. Exceptions apply to custom filters only. Use Sites it\u{2019}s off for to turn off all blocking for a site.".into())),
        );
        rows.push(row("Filter subscriptions", Some("Add an HTTPS filter list URL."), vec![]).sub().below(Below::Adder(BoxId::List, "https://example.com/filters.txt", local("addList"))));
        let f = &self.filters;
        let lists = self.pv("shield.lists").as_array().cloned().unwrap_or_default();
        for list in lists.iter().filter_map(|l| l.as_str()) {
            let info = &f["lists"][list];
            let (date, trouble) = (info[0].as_f64(), info[1].as_str().filter(|s| !s.is_empty()));
            let said = match (trouble, date) {
                (Some(t), Some(d)) => Some(format!("{t}. Last updated {}", when(d, false))),
                (Some(t), None) => Some(t.to_string()),
                (None, Some(d)) => Some(format!("Last updated {}", when(d, false))),
                (None, None) => None,
            };
            let rest: Vec<&Value> = lists.iter().filter(|l| l.as_str() != Some(list)).collect();
            let mut r = row(list, None, vec![W::Pill("Remove".into(), set("shield.lists", json!(rest)), false)]).sub();
            r.detail = said;
            r.url = true;
            rows.push(r);
        }
        let busy = f["trouble"].as_str().map(str::to_string).or_else(|| if super::on(&f["refreshing"]) { Some("Updating subscriptions\u{2026}".into()) } else if super::on(&f["compiling"]) { Some("Preparing filters\u{2026}".into()) } else { None });
        let mut r = row(format!("{} rules, {} skipped", f["rules"].as_u64().unwrap_or(0), f["skipped"].as_u64().unwrap_or(0)), None, vec![W::Pill("Update now".into(), post(json!({"t": "filtersUpdate"})), super::on(&f["refreshing"]))]).sub();
        r.detail = busy;
        rows.push(r);
        rows
    }

    fn profile_rows(&self) -> Vec<Row> {
        let mut rows = vec![row("New profile", Some("A separate set of spaces with its own sign-ins and history. blumi swaps between profiles in its one window"), vec![W::Input(BoxId::Profile, 160.0, "School"), W::Pill("New Profile".into(), local("newProfile"), false)])];
        let list = self.profiles.as_array().cloned().unwrap_or_default();
        if list.len() > 1 {
            for (i, p) in list.iter().enumerate() {
                let mut ctl = vec![W::Input(BoxId::ProfileName(i), 160.0, "")];
                let personal = super::on(&p["personal"]);
                if !personal {
                    ctl.push(self.sure_pill(format!("profile:{}", p["id"]), "Delete\u{2026}", "Delete for good", json!({"t": "profileDelete", "id": p["id"]})));
                }
                let name = p["name"].as_str().unwrap_or("");
                rows.push(row(format!("{name}{}", if super::on(&p["current"]) { " (showing)" } else { "" }), Some(if personal { "Everything from before profiles" } else { "Deleting erases its spaces, tabs, sign-ins and history" }), ctl).sub());
            }
        }
        rows
    }

    fn space_name(&self, id: &str) -> String {
        self.spaces.as_array().and_then(|a| a.iter().find(|s| s["id"] == id)).and_then(|s| s["name"].as_str()).unwrap_or("").to_string()
    }

    fn routes(&self) -> Vec<Row> {
        let mut rows = vec![row("Send links to a space", Some("A link a page opens in a new tab goes to the space its site is set to, with that space's sign-ins"), vec![self.toggle("spaces.links", false)])];
        if !self.pon("spaces.links") {
            return rows;
        }
        let rules = self.pv("spaces.links.rules").as_array().cloned().unwrap_or_default();
        for (i, r) in rules.iter().enumerate() {
            let space = r["space"].as_str().unwrap_or("");
            let gone = !self.spaces.as_array().into_iter().flatten().any(|s| s["id"] == space);
            rows.push(
                row(r["site"].as_str().unwrap_or(""), Some(if gone { "Its space has gone: links open as usual" } else { "And everything under it" }), vec![
                    W::Select(self.space_name(space), json!({"menu": "routeSpace", "i": i})),
                    W::Pill("Remove".into(), json!({"local": "routeRemove", "i": i}), false),
                ])
                .sub(),
            );
        }
        let to = self.route_to.clone().or_else(|| self.spaces[0]["id"].as_str().map(str::to_string)).unwrap_or_default();
        rows.push(row("Add a site", None, vec![W::Input(BoxId::Route, 130.0, "notion.so"), W::Select(self.space_name(&to), json!({"menu": "routeTo"})), W::Pill("Add".into(), local("addRoute"), false)]).sub());
        rows
    }

    fn about(&self) -> Vec<Row> {
        let st = &self.upd["status"];
        let state = st["state"].as_str().unwrap_or("");
        let line = match state {
            "checking" => "Looking for an update\u{2026}".to_string(),
            "current" | "ready" | "failed" | "off" => st["detail"].as_str().unwrap_or("").to_string(),
            _ => String::new(),
        };
        let line = if line.is_empty() { "Updates download quietly and start the next time blumi opens".to_string() } else { line };
        vec![
            row(format!("blumi {}", self.upd["version"].as_str().unwrap_or("")), None, vec![W::Pill(if state == "checking" { "Checking\u{2026}" } else { "Check for Update" }.into(), post(json!({"t": "updateCheck"})), state == "checking" || state == "off")]).detail(line),
            row("Update automatically", Some("Looks once an hour; nothing restarts by itself"), vec![self.toggle("updates.auto", false)]),
            row("Default browser", Some("Windows asks you to choose it yourself: this opens its Default apps page on blumi"), vec![W::Pill("Make blumi the Default\u{2026}".into(), post(json!({"t": "defaultBrowser"})), false)]),
        ]
    }

    fn extensions(&self) -> Vec<Row> {
        let mut rows = vec![
            row("Add an extension", Some("Paste its page\u{2019}s address from the Chrome Web Store, Edge Add-ons or Firefox Add-ons. Firefox add-ons are converted to run here"), vec![
                W::Input(BoxId::ExtLink, 200.0, "Chrome Web Store or Firefox Add-ons link"),
                W::Pill(if self.ex_busy { "Adding\u{2026}" } else { "Add" }.into(), local("extAdd"), self.ex_busy),
            ]),
            row("Or from your PC", Some("A .crx, .zip or .xpi package, or a folder with a manifest.json (for developers: reload it with Update)"), vec![
                W::Pill("Find Extensions\u{2026}".into(), post(json!({"t": "extFind"})), false),
                W::Pill("From a File\u{2026}".into(), post(json!({"t": "extInstall", "how": "file"})), false),
                W::Pill("Unpacked Folder\u{2026}".into(), post(json!({"t": "extInstall", "how": "folder"})), false),
            ])
            .sub(),
        ];
        if !self.ex_note.is_empty() {
            rows.push(row(self.ex_note.clone(), None, vec![]).sub());
        }
        rows.push(row("Extensions in every space", Some("Also in spaces with their own sign-ins and in other profiles. Each of those runs its own copy, which uses more memory"), vec![self.toggle("extensions.everywhere", false)]));
        for x in &self.ex_list {
            let key = x["key"].as_str().unwrap_or("").to_string();
            let enabled = super::on(&x["enabled"]);
            let pinned = super::on(&x["pinned"]);
            let open = self.ex_open.as_deref() == Some(key.as_str());
            let ctl = vec![
                W::Check(enabled, String::new(), post(json!({"t": "extEnable", "key": key, "on": !enabled}))),
                W::Pill(if pinned { "Unpin" } else { "Pin" }.into(), post(json!({"t": "extPin", "key": key, "on": !pinned})), false),
                W::Pill("Options".into(), post(json!({"t": "extOptions", "key": key})), false),
                W::Pill(if x["source"] == "folder" { "Reload" } else { "Update" }.into(), post(json!({"t": "extUpdate", "key": key})), false),
                W::Pill(if open { "Hide Report" } else { "Report" }.into(), json!({"local": "exReport", "key": key}), false),
                self.sure_pill(format!("ext:{key}"), "Remove", "Remove for good", json!({"t": "extRemove", "key": key})),
            ];
            let from = match x["source"].as_str().unwrap_or("") {
                "chrome" => "Chrome Web Store",
                "firefox" => "Firefox Add-ons, converted",
                "file" => "a file",
                "folder" => "a folder",
                _ => "",
            };
            let r = &x["report"];
            let count = |k: &str| r[k].as_array().map(|a| a.len()).unwrap_or(0);
            let sum: Vec<String> = [(count("wont"), "won\u{2019}t work"), (count("limited"), "with limits")].iter().filter(|(n, _)| *n > 0).map(|(n, s)| format!("{n} {s}")).collect();
            let name = format!("{}{}", x["name"].as_str().unwrap_or(""), x["version"].as_str().filter(|v| !v.is_empty()).map(|v| format!(" {v}")).unwrap_or_default());
            let mut rw = row(name, None, ctl).sub().detail(format!("From {from}{}", if sum.is_empty() { String::new() } else { format!(" \u{b7} {}", sum.join(", ")) }));
            if open {
                let list = |k: &str| r[k].as_array().map(|a| a.iter().filter_map(|i| i.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
                let parts: Vec<(&'static str, Vec<String>)> = [("Works", list("works")), ("Works with limits", list("limited")), ("Won\u{2019}t work", list("wont"))].into_iter().filter(|(_, l)| !l.is_empty()).collect();
                rw = rw.below(Below::Report(parts));
            }
            rows.push(rw);
        }
        rows
    }

    fn syncing(&self) -> Vec<Row> {
        let folder = self.pv("sync.folder").as_str().filter(|s| !s.is_empty());
        let mut rows = vec![row("Sync through a folder", None, vec![match folder {
            Some(_) => W::Pill("Turn Off".into(), post(json!({"t": "syncOff"})), false),
            None => W::Pill("Choose Folder\u{2026}".into(), post(json!({"t": "syncOn"})), false),
        }])
        .detail(folder.map(str::to_string).unwrap_or_else(|| "Spaces, pins, bookmarks and a few settings, through a folder your computers share, such as one in OneDrive or Dropbox. Never history, passwords or sign-ins".into()))];
        if folder.is_some() {
            let s = &self.sync;
            let problem = s["problem"].as_str().filter(|p| !p.is_empty());
            let mut detail = problem.map(str::to_string).unwrap_or_else(|| match s["last"].as_f64() {
                Some(t) if t > 0.0 => format!("Last synced {}", when(t, true)),
                _ => "Not synced yet".into(),
            });
            let others: Vec<&str> = s["others"].as_array().into_iter().flatten().filter_map(|o| o.as_str()).collect();
            if problem.is_none() && !others.is_empty() {
                detail += &format!(" \u{b7} with {}", others.join(", "));
            }
            rows.push(row(detail, Some("Turn it on with the same folder in blumi on each computer"), vec![W::Pill("Sync Now".into(), post(json!({"t": "syncNow"})), false), W::Pill("Another Folder\u{2026}".into(), post(json!({"t": "syncOn"})), false)]).sub());
        }
        rows
    }

    fn source(&self) -> Option<&Value> {
        self.im_sources.iter().find(|s| s["name"].as_str() == self.im_pick.as_deref()).or(self.im_sources.first())
    }

    fn importing(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        match self.source() {
            None => rows.push(row("From another browser", Some("No other browser found on this PC. You can still bring in files below"), vec![])),
            Some(src) => {
                let mut ctl = vec![W::Select(src["name"].as_str().unwrap_or("").to_string(), json!({"menu": "imSource"}))];
                let profiles = src["profiles"].as_array().cloned().unwrap_or_default();
                if profiles.len() > 1 {
                    let now = self.im_profile.clone().or_else(|| profiles[0][0].as_str().map(str::to_string)).unwrap_or_default();
                    let name = profiles.iter().find(|p| p[0] == now.as_str()).and_then(|p| p[1].as_str()).unwrap_or("").to_string();
                    ctl.push(W::Select(name, json!({"menu": "imProfile"})));
                }
                rows.push(row("From another browser", Some("Its bookmarks, history and saved passwords, read from its own files. Nothing is changed there"), ctl));
                let mut what: Vec<W> = ["Bookmarks", "History", "Passwords"].iter().enumerate().map(|(i, l)| W::Check(self.im_what[i], l.to_string(), json!({"local": "imWhat", "i": i}))).collect();
                what.push(W::Pill(if self.im_busy { "Bringing in\u{2026}" } else { "Import" }.into(), local("imGo"), self.im_busy));
                rows.push(row("Bring in", None, vec![]).sub().below(Below::Line(what)));
            }
        }
        if !self.im_note.is_empty() {
            rows.push(row(self.im_note.clone(), None, vec![]).sub());
        }
        rows.push(row("From a file", Some("A bookmarks .html any browser exports, or a passwords .csv from Chrome, Edge, Firefox or a password manager"), vec![
            W::Pill("Bookmarks file\u{2026}".into(), post(json!({"t": "importFile", "kind": "bookmarks"})), false),
            W::Pill("Passwords file\u{2026}".into(), post(json!({"t": "importFile", "kind": "passwords"})), false),
        ]));
        rows
    }

    fn passwords(&self) -> Vec<Row> {
        let mut rows = vec![
            row("Offer to save passwords", Some("When you sign in, blumi offers to keep the password, and fills it in next time. They are kept in Windows Credential Manager, under your Windows account"), vec![self.toggle("passwords.offer", false)]),
            row(if self.pw_list.is_empty() { "None saved yet".to_string() } else { format!("{} saved", self.pw_list.len()) }, None, vec![W::Input(BoxId::PwFilter, 180.0, "Search passwords"), W::Pill("Add\u{2026}".into(), local("pwAdding"), false)]),
        ];
        if self.pw_adding {
            rows.push(row("Add a password", None, vec![]).sub().below(Below::Line(vec![
                W::Input(BoxId::PwSite, 130.0, "example.com"),
                W::Input(BoxId::PwUser, 130.0, "Account"),
                W::Input(BoxId::PwPass, 130.0, "Password"),
                W::Pill(if self.pw_eye { "Hide" } else { "Show" }.into(), local("pwEye"), false),
                W::Pill("Save".into(), local("pwSave"), false),
            ])));
        }
        let q = self.text(BoxId::PwFilter).trim().to_lowercase();
        for e in &self.pw_list {
            let (site, account) = (e["site"].as_str().unwrap_or(""), e["account"].as_str().unwrap_or(""));
            if !q.is_empty() && !site.to_lowercase().contains(&q) && !account.to_lowercase().contains(&q) {
                continue;
            }
            let k = format!("{site}\n{account}");
            let mut ctl = Vec::new();
            if let Some(s) = self.pw_shown.get(&k) {
                ctl.push(if s.code { W::Code(s.text.clone()) } else { W::Muted(s.text.clone()) });
            }
            ctl.push(W::Pill("Show".into(), post(json!({"t": "passwordShow", "site": site, "account": account})), false));
            ctl.push(W::Pill("Copy".into(), post(json!({"t": "passwordCopy", "site": site, "account": account})), false));
            ctl.push(self.sure_pill(format!("pw:{k}"), "Delete", "Delete for good", json!({"t": "passwordDelete", "site": site, "account": account})));
            rows.push(row(site.trim_start_matches("https://"), Some(if account.is_empty() { "(no account name)" } else { account }), ctl).sub());
        }
        for site in &self.pw_never {
            rows.push(row(site.trim_start_matches("https://"), Some("Never offered here"), vec![W::Pill("Offer again".into(), post(json!({"t": "neverRemove", "site": site})), false)]).sub());
        }
        rows
    }

    // ---- acting on a press

    /// A press on `a` (a pill, a switch, a menu row).
    pub fn act(&mut self, a: &Do) -> Effect {
        if let Some(key) = a["set"].as_str() {
            self.out.push(json!({"t": "set", "key": key, "value": a["value"]}));
            return Effect::None;
        }
        if let Some(key) = a["sure"].as_str() {
            if self.sure.contains(key) {
                self.out.push(a["post"].clone());
            } else {
                self.sure.insert(key.to_string());
            }
            return Effect::None;
        }
        if !a["post"].is_null() {
            self.out.push(a["post"].clone());
            return Effect::None;
        }
        if let Some(v) = a["layout"].as_str() {
            if v == "top" {
                self.out.push(json!({"t": "set", "key": "sidebar", "value": false}));
            } else {
                self.out.push(json!({"t": "set", "key": "sidebar", "value": true}));
                self.out.push(json!({"t": "set", "key": "sidebar.position", "value": v}));
            }
            return Effect::None;
        }
        if let Some(m) = a["menu"].as_str() {
            return Effect::Menu(self.menu(m, a));
        }
        match a["local"].as_str().unwrap_or("") {
            "addSite" => {
                let v = self.text(BoxId::Site);
                match site_of(&v) {
                    Some(site) => {
                        let mut paused = self.pv("shield.paused").as_array().cloned().unwrap_or_default();
                        paused.push(json!(site));
                        self.out.push(json!({"t": "set", "key": "shield.paused", "value": paused}));
                        self.clear(BoxId::Site);
                    }
                    None => {
                        self.bad.insert(BoxId::Site);
                    }
                }
            }
            "addList" => {
                let v = self.text(BoxId::List).trim().to_string();
                if list_ok(&v) {
                    let mut lists = self.pv("shield.lists").as_array().cloned().unwrap_or_default();
                    lists.push(json!(v));
                    self.out.push(json!({"t": "set", "key": "shield.lists", "value": lists}));
                    self.clear(BoxId::List);
                } else {
                    self.bad.insert(BoxId::List);
                }
            }
            "saveMine" => {
                let v = self.text(BoxId::Mine).replace("\r\n", "\n").replace('\r', "\n");
                self.out.push(json!({"t": "set", "key": "shield.myFilters", "value": v}));
            }
            "newProfile" => {
                let v = self.text(BoxId::Profile).trim().chars().take(60).collect::<String>();
                if !v.is_empty() {
                    self.clear(BoxId::Profile);
                    self.out.push(json!({"t": "profileNew", "name": v}));
                }
            }
            "routeRemove" => {
                let i = a["i"].as_u64().unwrap_or(u64::MAX) as usize;
                let rules: Vec<Value> = self.pv("spaces.links.rules").as_array().cloned().unwrap_or_default().into_iter().enumerate().filter(|(k, _)| *k != i).map(|(_, r)| r).collect();
                self.out.push(json!({"t": "set", "key": "spaces.links.rules", "value": rules}));
            }
            "routeSpace" => {
                let i = a["i"].as_u64().unwrap_or(u64::MAX) as usize;
                let mut rules = self.pv("spaces.links.rules").as_array().cloned().unwrap_or_default();
                if let Some(r) = rules.get_mut(i) {
                    r["space"] = a["space"].clone();
                }
                self.out.push(json!({"t": "set", "key": "spaces.links.rules", "value": rules}));
            }
            "routeTo" => self.route_to = a["space"].as_str().map(str::to_string),
            "addRoute" => {
                let v = self.text(BoxId::Route).trim().to_string();
                let to = self.route_to.clone().or_else(|| self.spaces[0]["id"].as_str().map(str::to_string));
                if let (false, Some(to)) = (v.is_empty(), to) {
                    let mut rules = self.pv("spaces.links.rules").as_array().cloned().unwrap_or_default();
                    rules.push(json!({"site": v, "space": to}));
                    self.clear(BoxId::Route);
                    self.out.push(json!({"t": "set", "key": "spaces.links.rules", "value": rules}));
                }
            }
            "extAdd" => {
                let v = self.text(BoxId::ExtLink).trim().to_string();
                if !v.is_empty() {
                    self.clear(BoxId::ExtLink);
                    self.out.push(json!({"t": "extInstall", "how": "link", "text": v}));
                }
            }
            "exReport" => {
                let key = a["key"].as_str().map(str::to_string);
                self.ex_open = if self.ex_open == key { None } else { key };
            }
            "imSource" => {
                self.im_pick = a["name"].as_str().map(str::to_string);
                self.im_profile = None;
            }
            "imProfile" => self.im_profile = a["dir"].as_str().map(str::to_string),
            "imWhat" => {
                if let Some(w) = self.im_what.get_mut(a["i"].as_u64().unwrap_or(9) as usize) {
                    *w = !*w;
                }
            }
            "imGo" => {
                if !self.im_busy {
                    if let Some(src) = self.source().cloned() {
                        self.im_busy = true;
                        self.im_note.clear();
                        let profile = self.im_profile.clone().map(Value::from).unwrap_or_else(|| src["profiles"][0][0].clone());
                        let [b, h, p] = self.im_what;
                        self.out.push(json!({"t": "import", "source": src["name"], "profile": profile, "bookmarks": b, "history": h, "passwords": p}));
                    }
                }
            }
            "pwAdding" => {
                self.pw_adding = !self.pw_adding;
                if self.pw_adding {
                    for b in [BoxId::PwSite, BoxId::PwUser, BoxId::PwPass] {
                        self.clear(b);
                    }
                    return Effect::Focus(BoxId::PwSite);
                }
            }
            "pwEye" => {
                self.pw_eye = !self.pw_eye;
                if let Some(e) = self.boxes.get(&BoxId::PwPass) {
                    e.set_mode(false, !self.pw_eye);
                }
            }
            "pwSave" => {
                let (site, account, password) = (self.text(BoxId::PwSite), self.text(BoxId::PwUser), self.text(BoxId::PwPass));
                if !site.trim().is_empty() && !password.is_empty() {
                    self.out.push(json!({"t": "passwordAdd", "site": site, "account": account, "password": password}));
                    for b in [BoxId::PwSite, BoxId::PwUser, BoxId::PwPass] {
                        self.clear(b);
                    }
                    self.pw_adding = false;
                }
            }
            _ => {}
        }
        Effect::None
    }

    /// Enter in a box: what its line's button does.
    pub fn enter(&mut self, b: BoxId) -> Effect {
        match b {
            BoxId::Site => self.act(&local("addSite")),
            BoxId::List => self.act(&local("addList")),
            BoxId::Route => self.act(&local("addRoute")),
            BoxId::Profile => self.act(&local("newProfile")),
            BoxId::ExtLink => self.act(&local("extAdd")),
            BoxId::Custom | BoxId::ProfileName(_) => {
                self.left(b);
                Effect::None
            }
            _ => Effect::None,
        }
    }

    /// A box lost the keyboard: its `onchange`.
    pub fn left(&mut self, b: BoxId) {
        match b {
            BoxId::Custom => {
                let v = self.text(BoxId::Custom);
                match custom_ok(&v) {
                    Some(ok) => {
                        self.bad.remove(&b);
                        if self.pv("search.custom").as_str() != Some(ok.as_str()) {
                            self.out.push(json!({"t": "set", "key": "search.custom", "value": ok}));
                        }
                    }
                    None if v.trim().is_empty() => {
                        self.bad.remove(&b);
                    }
                    None => {
                        self.bad.insert(b);
                    }
                }
            }
            BoxId::ProfileName(i) => {
                let v: String = self.text(b).trim().chars().take(60).collect();
                let p = &self.profiles[i];
                if !v.is_empty() && p["name"].as_str() != Some(v.as_str()) {
                    self.out.push(json!({"t": "profileRename", "id": p["id"], "name": v}));
                }
            }
            _ => {}
        }
    }

    /// Typing in a box: its red edge goes (oninput).
    pub fn typed(&mut self, b: BoxId) {
        if b != BoxId::Custom {
            self.bad.remove(&b);
        }
    }

    fn menu(&self, which: &str, a: &Do) -> Items {
        let pick = |label: &str, on: bool, act: Do| Some(Item::new(format!("{}{label}", if on { "\u{2713} " } else { "" }), Act::Pref(act), true));
        match which {
            "font" => {
                let now = self.font();
                let mut items = vec![pick("Windows default", now.is_empty(), set("font", json!("")))];
                for f in &self.fonts {
                    let mut it = pick(f, now == f, set("font", json!(f)));
                    if let Some(i) = &mut it {
                        i.font = Some(super::text::intern(f));
                    }
                    items.push(it);
                }
                if !now.is_empty() && !self.fonts.iter().any(|f| f == now) {
                    items.push(pick(&format!("{now} (not installed)"), true, set("font", json!(now))));
                }
                items
            }
            "engine" => {
                let key = a["key"].as_str().unwrap_or("search.engine");
                let now = self.pv(key).as_str().unwrap_or("");
                let mut items = Vec::new();
                if super::on(&a["none"]) {
                    items.push(pick("Off", now == "none", set(key, json!("none"))));
                }
                for e in self.engines.as_array().into_iter().flatten() {
                    let k = e["key"].as_str().unwrap_or("");
                    items.push(pick(e["name"].as_str().unwrap_or(k), now == k, set(key, json!(k))));
                }
                items.push(pick("Custom\u{2026}", now == "custom", set(key, json!("custom"))));
                items
            }
            "sleep" => {
                let now = self.pv("tabs.sleep.minutes").as_i64().unwrap_or(30);
                SLEEP.iter().map(|(v, l)| pick(l, now == *v, set("tabs.sleep.minutes", json!(v)))).collect()
            }
            "routeSpace" | "routeTo" => {
                let now = if which == "routeTo" {
                    self.route_to.clone().or_else(|| self.spaces[0]["id"].as_str().map(str::to_string)).unwrap_or_default()
                } else {
                    self.pv("spaces.links.rules")[a["i"].as_u64().unwrap_or(0) as usize]["space"].as_str().unwrap_or("").to_string()
                };
                self.spaces
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|s| {
                        let id = s["id"].as_str().unwrap_or("");
                        pick(s["name"].as_str().unwrap_or(""), id == now, json!({"local": which, "i": a["i"], "space": id}))
                    })
                    .collect()
            }
            "imSource" => {
                let now = self.source().and_then(|s| s["name"].as_str()).unwrap_or("").to_string();
                self.im_sources.iter().map(|s| {
                    let n = s["name"].as_str().unwrap_or("");
                    pick(n, n == now, json!({"local": "imSource", "name": n}))
                }).collect()
            }
            "imProfile" => {
                let Some(src) = self.source() else { return Vec::new() };
                let profiles = src["profiles"].as_array().cloned().unwrap_or_default();
                let now = self.im_profile.clone().or_else(|| profiles.first().and_then(|p| p[0].as_str()).map(str::to_string)).unwrap_or_default();
                profiles.iter().map(|p| {
                    let dir = p[0].as_str().unwrap_or("");
                    pick(p[1].as_str().unwrap_or(dir), dir == now, json!({"local": "imProfile", "dir": dir}))
                }).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The width slider moved to `x` (CSS px): the value it shows.
    pub fn slide_to(&mut self, x: f32) {
        let t = self.track.get();
        if t.w <= 0.0 {
            return;
        }
        let k = ((x - t.x) / t.w).clamp(0.0, 1.0);
        self.slider = Some((120.0 + k * 320.0).round());
    }
    /// The column's width, as the slider shows it.
    pub fn width(&self) -> f32 {
        self.slider.unwrap_or(super::num(self.pv("sidebar.width"), 232.0))
    }

    /// The slider moved by a key or UI Automation: set at once, as a range
    /// input's onchange fires with each key.
    pub fn set_width(&mut self, v: f32) {
        let v = v.round().clamp(120.0, 440.0);
        self.slider = None;
        self.out.push(json!({"t": "set", "key": "sidebar.width", "value": v}));
    }

    /// Let go: the width is set (onchange).
    pub fn slide_done(&mut self) {
        if let Some(w) = self.slider.take() {
            self.out.push(json!({"t": "set", "key": "sidebar.width", "value": w}));
        }
    }

    pub fn wheel(&mut self, by: f32) {
        let (room, r) = self.room.get();
        self.scroll = (self.scroll + by).clamp(0.0, (room - r.h).max(0.0));
    }

    // ---- drawing (settings.css)

    /// The page in `r`: its ground, then the groups scrolled by `scroll`.
    pub fn paint(&self, p: &mut Painter<Part>, r: R, t: &Theme, look: &Look) {
        p.fill(r, t.frame);
        p.hit(r, Part::PrefPage);
        if self.p.is_null() {
            return;
        }
        let max = (self.room.get().0 - r.h).max(0.0);
        let scroll = self.scroll.min(max);
        let w = MAX_W.min(r.w);
        let x = r.x + (r.w - w) / 2.0 + 24.0;
        let cw = (w - 48.0).max(0.0);
        let top = if self.tab { 28.0 } else { 4.0 };
        p.push_clip(r);
        let mut y = r.y + top - scroll;
        for (gi, (title, rows)) in self.groups().into_iter().enumerate() {
            y += if gi == 0 { 0.0 } else { 26.0 };
            let hs = Style::ui(12.0).weight(600);
            p.text(title, &hs, R::new(x + 4.0, y, cw - 8.0, 12.0 * LINE), t.muted);
            y += 12.0 * LINE + 8.0;
            // The rows' heights first, for the group's box.
            let heights: Vec<f32> = rows.iter().map(|row| self.row_h(p, row, cw)).collect();
            let gh: f32 = heights.iter().sum::<f32>() + rows.len().saturating_sub(1) as f32;
            let g = R::new(x, y, cw, gh + 2.0);
            if g.bottom() >= r.y && g.y <= r.bottom() {
                p.round(g, 12.0, t.ground);
                p.outline(g, 12.0, t.hairline, 1.0);
                let mut ry = y + 1.0;
                for (i, (row, h)) in rows.iter().zip(&heights).enumerate() {
                    if i > 0 {
                        p.fill(R::new(x + 1.0, ry, cw - 2.0, 1.0), t.hairline);
                        ry += 1.0;
                    }
                    if ry + h >= r.y && ry <= r.bottom() {
                        self.paint_row(p, row, R::new(x + 1.0, ry, cw - 2.0, *h), t, look);
                    }
                    ry += h;
                }
            }
            y += gh + 2.0;
        }
        y += 48.0;
        p.pop_clip();
        self.room.set((y + scroll - r.y, r));
        // A thin bar showing where the page is scrolled to.
        let room = y + scroll - r.y;
        if room > r.h + 1.0 {
            let th = (r.h * r.h / room).max(24.0);
            let ty = r.y + (r.h - th) * (scroll / (room - r.h));
            p.round(R::new(r.right() - 7.0, ty + 2.0, 4.0, th - 4.0), 2.0, t.ink.alpha(0.25));
        }
    }

    fn widths(&self, p: &Painter<Part>, ws: &[W]) -> Vec<f32> {
        ws.iter()
            .map(|w| match w {
                W::Switch(..) => 34.0,
                W::Seg(c) => 4.0 + c.iter().map(|(l, ..)| p.width(l, &Style::ui(12.0)) + 20.0).sum::<f32>() + 2.0 * (c.len().saturating_sub(1)) as f32,
                W::Select(l, _) => (p.width(l, &Style::ui(13.0)) + 16.0 + 22.0).min(260.0),
                W::Pill(l, ..) => p.width(l, &Style::ui(12.0)) + 20.0,
                W::Input(_, w, _) => *w,
                W::Check(_, l, _) => 13.0 + if l.is_empty() { 0.0 } else { 5.0 + p.width(l, &Style::ui(13.0)) },
                W::Slider(_) => 160.0,
                W::Muted(s) => p.width(s, &Style::ui(13.0)).max(44.0).min(240.0),
                W::Code(s) => p.width(s, &MONO).min(240.0),
            })
            .collect()
    }

    fn widget_h(w: &W) -> f32 {
        match w {
            W::Switch(..) => 20.0,
            W::Seg(_) => 12.0 * LINE + 8.0 + 4.0,
            W::Select(..) | W::Input(..) => IN_H,
            W::Pill(..) => PILL_H,
            W::Check(..) | W::Muted(_) | W::Code(_) | W::Slider(_) => 13.0 * LINE,
        }
    }

    /// A line of controls laid out from `x`, `gap` apart, wrapping inside
    /// `w`: each one's box, and the height.
    fn flow(&self, p: &Painter<Part>, ws: &[W], x: f32, y: f32, w: f32, gap: f32) -> (Vec<R>, f32) {
        let widths = self.widths(p, ws);
        let mut boxes = Vec::new();
        let (mut cx, mut line_top, mut line_h) = (x, y, 0f32);
        let mut lines: Vec<(usize, f32)> = Vec::new();
        for (i, (ww, wd)) in ws.iter().zip(&widths).enumerate() {
            let wd = wd.min(w);
            if cx > x && cx + wd > x + w {
                lines.push((i, line_h));
                line_top += line_h + 6.0;
                cx = x;
                line_h = 0.0;
            }
            let h = Self::widget_h(ww);
            boxes.push(R::new(cx, line_top, wd, h));
            line_h = line_h.max(h);
            cx += wd + gap;
        }
        lines.push((ws.len(), line_h));
        // Each centred in its line, as align-items: center.
        let mut start = 0;
        let mut top = y;
        for (end, lh) in lines {
            for b in &mut boxes[start..end] {
                b.y = top + (lh - b.h) / 2.0;
            }
            top += lh + 6.0;
            start = end;
        }
        (boxes, (top - 6.0 - y).max(0.0))
    }

    fn ctl_w(&self, p: &Painter<Part>, row: &Row, inner: f32) -> f32 {
        if row.ctl.is_empty() {
            return 0.0;
        }
        let ws = self.widths(p, &row.ctl);
        let gap = if row.ctl.len() > 1 { 6.0 } else { 0.0 };
        (ws.iter().sum::<f32>() + gap * (ws.len() - 1) as f32).min(inner * 0.62)
    }

    fn text_col(&self, p: &Painter<Part>, row: &Row, w: f32) -> (f32, f32, f32) {
        let ts = if row.url { Style::ui(12.0).wrapped(LINE) } else { Style::ui(13.0).wrapped(LINE) };
        let th = p.height(&row.title, &ts, w).max(ts.size * LINE);
        let dh = row.detail.as_ref().map(|d| 1.0 + p.height(d, &DETAIL, w).max(12.0 * LINE)).unwrap_or(0.0);
        let bh: f32 = row.below.iter().map(|b| self.below_h(p, b, w)).sum();
        (th, dh, bh)
    }

    fn below_h(&self, p: &Painter<Part>, b: &Below, w: f32) -> f32 {
        match b {
            Below::Input(..) | Below::Adder(..) => 8.0 + IN_H,
            Below::Area(_, note) => 8.0 + 140.0 + p.height(note, &DETAIL, w).max(12.0 * LINE),
            Below::Line(ws) => 8.0 + self.flow(p, ws, 0.0, 0.0, w, 8.0).1,
            Below::Report(parts) => {
                let item = Style::ui(13.0).wrapped(LINE);
                parts.iter().map(|(_, l)| 13.0 * LINE + 4.0 + l.iter().map(|i| p.height(i, &item, (w - 40.0).max(20.0)).max(13.0 * LINE)).sum::<f32>() + 6.0).sum::<f32>() + 4.0
            }
        }
    }

    fn row_h(&self, p: &Painter<Part>, row: &Row, cw: f32) -> f32 {
        let inner = cw - 2.0 - 14.0 - if row.sub { 30.0 } else { 14.0 };
        let cwid = self.ctl_w(p, row, inner);
        let tw = (inner - if cwid > 0.0 { cwid + 16.0 } else { 0.0 }).max(40.0);
        let (th, dh, bh) = self.text_col(p, row, tw);
        let ch = if row.ctl.is_empty() { 0.0 } else { self.flow(p, &row.ctl, 0.0, 0.0, cwid, 6.0).1 };
        (th + dh + bh).max(ch) + 2.0 * ROW_PAD
    }

    fn paint_row(&self, p: &mut Painter<Part>, row: &Row, r: R, t: &Theme, look: &Look) {
        let left = if row.sub { 30.0 } else { 14.0 };
        let inner = r.w - left - 14.0;
        let cwid = self.ctl_w(p, row, inner);
        let tw = (inner - if cwid > 0.0 { cwid + 16.0 } else { 0.0 }).max(40.0);
        let (th, dh, bh) = self.text_col(p, row, tw);
        let x = r.x + left;
        let body = r.h - 2.0 * ROW_PAD;
        let mut y = r.y + ROW_PAD + (body - (th + dh + bh)) / 2.0;
        let ts = if row.url { Style::ui(12.0).wrapped(LINE) } else { Style::ui(13.0).wrapped(LINE) };
        p.text(&row.title, &ts, R::new(x, y, tw, th + 1.0), t.ink);
        y += th;
        if let Some(d) = &row.detail {
            p.text(d, &DETAIL, R::new(x, y + 1.0, tw, dh), t.muted);
            y += dh;
        }
        for b in &row.below {
            let h = self.below_h(p, b, tw);
            self.paint_below(p, b, R::new(x, y, tw, h), t, look, &row.title);
            y += h;
        }
        if !row.ctl.is_empty() {
            let (_, ch) = self.flow(p, &row.ctl, 0.0, 0.0, cwid, 6.0);
            let cx = r.right() - 14.0 - cwid;
            let cy = r.y + ROW_PAD + (body - ch) / 2.0;
            // Right-aligned: a line narrower than the space starts later.
            let (boxes, _) = self.flow(p, &row.ctl, cx, cy, cwid, 6.0);
            let used = boxes.iter().map(|b| b.right()).fold(cx, f32::max) - cx;
            let shift = if boxes.iter().all(|b| (b.y - boxes[0].y).abs() < 20.0) { cwid - used } else { 0.0 };
            for (w, b) in row.ctl.iter().zip(boxes) {
                self.widget(p, w, b.moved(shift, 0.0), t, look, &row.title);
            }
        }
    }

    fn paint_below(&self, p: &mut Painter<Part>, b: &Below, r: R, t: &Theme, look: &Look, title: &str) {
        match b {
            Below::Input(id, holder) => self.input(p, *id, R::new(r.x, r.y + 8.0, r.w, IN_H), if holder.is_empty() { title } else { holder }, t, look),
            Below::Adder(id, holder, act) => {
                let pw = p.width("Add", &Style::ui(12.0)) + 20.0;
                self.input(p, *id, R::new(r.x, r.y + 8.0, r.w - pw - 8.0, IN_H), holder, t, look);
                self.widget(p, &W::Pill("Add".into(), act.clone(), false), R::new(r.right() - pw, r.y + 8.0 + (IN_H - PILL_H) / 2.0, pw, PILL_H), t, look, "");
            }
            Below::Area(id, note) => {
                let a = R::new(r.x, r.y + 8.0, r.w, 140.0);
                p.round(a, 7.0, t.ground);
                p.outline(a, 7.0, t.hairline, 1.0);
                if look.focus == Some(*id) {
                    p.outline(a.inset(-2.0), 9.0, t.ink, 2.0);
                }
                if let Some(e) = self.boxes.get(id) {
                    let inner = R::new(a.x + 8.0, a.y + 6.0, a.w - 16.0, a.h - 12.0);
                    p.edit_in(e, inner, 12.0, Some("Consolas"), t.ink, t.sel, t.ground, look.focus == Some(*id) && look.caret);
                }
                p.hit_as(a, Part::Edit(Which::Pref(*id)), super::a11y::Access::new(super::a11y::Role::Edit, title));
                p.text(note, &DETAIL, R::new(r.x, a.bottom(), r.w, r.bottom() - a.bottom()), t.muted);
            }
            Below::Line(ws) => {
                let (boxes, _) = self.flow(p, ws, r.x, r.y + 8.0, r.w, 8.0);
                for (w, b) in ws.iter().zip(boxes) {
                    self.widget(p, w, b, t, look, "");
                }
            }
            Below::Report(parts) => {
                let mut y = r.y + 4.0;
                for (title, items) in parts {
                    p.text(title, &Style::ui(13.0).weight(600), R::new(r.x, y, r.w, 13.0 * LINE), t.ink);
                    y += 13.0 * LINE + 4.0;
                    let item = Style::ui(13.0).wrapped(LINE);
                    for i in items {
                        let w = (r.w - 40.0).max(20.0);
                        let h = p.height(i, &item, w).max(13.0 * LINE);
                        p.text("\u{2022}", &Style::ui(13.0), R::new(r.x + 24.0, y, 12.0, 13.0 * LINE), t.ink);
                        p.text(i, &item, R::new(r.x + 40.0, y, w, h + 1.0), t.ink);
                        y += h;
                    }
                    y += 6.0;
                }
            }
        }
    }

    fn input(&self, p: &mut Painter<Part>, id: BoxId, b: R, holder: &str, t: &Theme, look: &Look) {
        p.round(b, 7.0, t.ground);
        let bad = self.bad.contains(&id);
        p.outline(b, 7.0, if bad { Rgba::hex(0xDD3333) } else { t.hairline }, 1.0);
        if look.focus == Some(id) {
            p.outline(b.inset(-2.0), 9.0, t.ink, 2.0);
        }
        let inner = R::new(b.x + 9.0, b.y + (b.h - 13.0 * 1.2) / 2.0, b.w - 18.0, 13.0 * 1.2);
        if let Some(e) = self.boxes.get(&id) {
            if e.text16().is_empty() && !holder.is_empty() {
                p.text(holder, &Style::ui(13.0), inner, t.ink.alpha(0.3));
            }
            p.edit(e, inner, 13.0, t.ink, t.sel, t.ground, look.focus == Some(id) && look.caret);
        }
        p.hit_as(b, Part::Edit(Which::Pref(id)), super::a11y::Access::new(super::a11y::Role::Edit, holder));
    }

    fn widget(&self, p: &mut Painter<Part>, w: &W, b: R, t: &Theme, look: &Look, name: &str) {
        use super::a11y::{Access, Role};
        let hot = |part: &Part| look.hover == Some(part);
        let down = |part: &Part| look.pressed == Some(part);
        match w {
            W::Switch(on, act) => {
                let part = Part::Pref(act.clone());
                p.round(b, 10.0, if *on { t.ink } else { t.ink.alpha(0.16) });
                let k = R::new(b.x + 2.0 + if *on { 14.0 } else { 0.0 }, b.y + 2.0, 16.0, 16.0);
                p.shadow(k, 8.0, 1.0, 2.0, 0.25);
                p.round(k, 8.0, if *on { t.ground } else { Rgba::hex(0xFFFFFF) });
                p.hit_as(b, part, Access::toggle(*on, name));
            }
            W::Seg(choices) => {
                p.round(b, 8.0, t.wash);
                let mut x = b.x + 2.0;
                for (label, on, act) in choices {
                    let bw = p.width(label, &Style::ui(12.0)) + 20.0;
                    let r = R::new(x, b.y + 2.0, bw, b.h - 4.0);
                    let part = Part::Pref(act.clone());
                    if *on {
                        p.shadow(r, 6.0, 1.0, 2.0, 0.12);
                        p.round(r, 6.0, t.ground);
                    } else if hot(&part) {
                        p.round(r, 6.0, t.hover);
                    }
                    p.text(label, &Style::ui(12.0).align(Align::Center), r, t.ink);
                    p.hit_as(r, part, Access::radio(*on, label.as_str()));
                    x += bw + 2.0;
                }
            }
            W::Select(label, act) => {
                let part = Part::Pref(act.clone());
                p.round(b, 7.0, t.ground);
                p.outline(b, 7.0, t.hairline, 1.0);
                p.text(label, &Style::ui(13.0), R::new(b.x + 8.0, b.y, b.w - 30.0, b.h), t.ink);
                p.text("\u{E70D}", &Style::glyph(9.0), R::new(b.right() - 22.0, b.y, 16.0, b.h), t.ink);
                p.hit_as(b, part, Access::new(Role::Combo, name));
            }
            W::Pill(label, act, off) => {
                let part = Part::Pref(act.clone());
                let bg = if *off { t.wash } else if down(&part) || hot(&part) { t.hover } else { t.wash };
                p.round(b, 6.0, bg);
                p.text(label, &Style::ui(12.0).align(Align::Center), b, t.ink.alpha(if *off { 0.45 } else { 1.0 }));
                if !off {
                    p.hit(b, part);
                }
            }
            W::Input(id, _, holder) => self.input(p, *id, b, if holder.is_empty() { name } else { holder }, t, look),
            W::Check(on, label, act) => {
                let bx = R::new(b.x, b.y + (b.h - 13.0) / 2.0, 13.0, 13.0);
                if *on {
                    p.round(bx, 3.0, t.ink);
                    p.text("\u{E73E}", &Style::glyph(9.0), bx, t.ground);
                } else {
                    p.round(bx, 3.0, t.ground);
                    p.outline(bx, 3.0, t.ink.alpha(0.55), 1.0);
                }
                if !label.is_empty() {
                    p.text(label, &Style::ui(13.0), R::new(bx.right() + 5.0, b.y, b.w - 18.0, b.h), t.ink);
                }
                p.hit_as(b, Part::Pref(act.clone()), Access::toggle(*on, if label.is_empty() { name } else { label.as_str() }));
            }
            W::Slider(v) => {
                let track = R::new(b.x + 8.0, b.y + b.h / 2.0 - 2.0, b.w - 16.0, 4.0);
                self.track.set(track);
                let k = ((v - 120.0) / 320.0).clamp(0.0, 1.0);
                p.round(track, 2.0, t.ink.alpha(0.16));
                p.round(R::new(track.x, track.y, track.w * k, 4.0), 2.0, t.ink);
                let knob = R::new(track.x + track.w * k - 8.0, b.y + b.h / 2.0 - 8.0, 16.0, 16.0);
                p.shadow(knob, 8.0, 1.0, 2.0, 0.25);
                p.round(knob, 8.0, t.ink);
                p.hit(R::new(b.x, b.y - 4.0, b.w, b.h + 8.0), Part::PrefSlider);
            }
            W::Muted(s) => p.text(s, &Style::ui(13.0).align(Align::End), b, t.muted),
            W::Code(s) => p.text(s, &MONO, b, t.ink),
        }
    }
}

const DETAIL: Style = Style::ui(12.0).wrapped(LINE);
const MONO: Style = Style { face: super::text::Face::Named("Consolas"), size: 12.0, weight: 400, align: Align::Start, opsz: 0.0, line: 0.0 };

const SLEEP: [(i64, &str); 8] = [(5, "5 minutes"), (10, "10 minutes"), (15, "15 minutes"), (30, "30 minutes"), (60, "1 hour"), (120, "2 hours"), (240, "4 hours"), (0, "Never")];

/// What the host knows that the drawing needs.
pub struct Look<'a> {
    pub hover: Option<&'a Part>,
    pub pressed: Option<&'a Part>,
    pub focus: Option<BoxId>,
    pub caret: bool,
    /// Find Extensions' search box has the keyboard.
    pub focus_addons: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_of_as_settings_js() {
        assert_eq!(site_of("https://www.Example.com/path?q"), Some("example.com".into()));
        assert_eq!(site_of("*.news.example.org"), Some("news.example.org".into()));
        assert_eq!(site_of("example.com."), Some("example.com".into()));
        assert_eq!(site_of("localhost"), None);
        assert_eq!(site_of("bad site.com"), None);
    }

    #[test]
    fn lists_and_custom_as_settings_js() {
        assert!(list_ok("https://example.com/filters.txt"));
        assert!(list_ok("https://example.com"));
        assert!(!list_ok("http://example.com/f.txt"));
        assert!(!list_ok("https://a b.com/x"));
        assert!(!list_ok("https://u@example.com/x"));
        assert_eq!(custom_ok(" https://x.org/s?q={searchTerms} "), Some("https://x.org/s?q=%s".into()));
        assert_eq!(custom_ok("https://x.org/s"), None);
        assert_eq!(custom_ok("ftp://x.org/%s"), None);
    }
}

// ---- Settings in a tab, as the interface holds it

impl super::Native {
    /// Settings is there while a tab shows blumi://settings: made when the
    /// first one comes (it says it's ready), gone with the last.
    pub(super) fn prefs_sync(&mut self) {
        let shown = self.window_page || self.s["tabs"].as_array().is_some_and(|a| a.iter().any(|t| crate::engine::is_settings_page(t["url"].as_str().unwrap_or(""))));
        if shown && self.prefs.is_none() {
            self.prefs = Some(PrefsPage::new(self.hwnd, self.text.ui_family(), true));
        } else if !shown && self.prefs.is_some() {
            if matches!(self.focus, Some(Which::Pref(_))) {
                self.focus = None;
            }
            self.prefs = None;
        }
        if let Some(p) = self.prefs.as_mut() {
            p.tick();
        }
        self.prefs_flush();
    }

    /// What Settings said, for blumi.
    pub(super) fn prefs_flush(&mut self) {
        let said: Vec<Value> = self.prefs.as_mut().map(|p| std::mem::take(&mut p.out)).unwrap_or_default();
        for m in said {
            self.post(json!({"t": "prefsPage", "m": m}));
        }
    }

    /// Settings is on screen: the active tab shows it.
    pub(super) fn prefs_shown(&self) -> bool {
        self.prefs.is_some() && super::active(&self.s).is_some_and(|t| crate::engine::is_settings_page(t["url"].as_str().unwrap_or("")))
    }

    /// A control pressed, or a menu row chosen.
    pub(super) fn pref_do(&mut self, a: &Value) {
        let Some(p) = self.prefs.as_mut() else { return };
        match p.act(a) {
            Effect::None => {}
            Effect::Menu(items) => {
                if let Some(r) = self.rect_of_part(&Part::Pref(a.clone())) {
                    self.show_menu(r.x, r.bottom() + 4.0, items);
                }
            }
            Effect::Focus(b) => self.focus_edit(Some(Which::Pref(b))),
        }
        self.prefs_flush();
        self.dirty = true;
    }

    /// A key in one of Settings' boxes.
    pub(super) fn pref_key(&mut self, b: BoxId, msg: u32, vk: usize, l: windows::Win32::Foundation::LPARAM) -> bool {
        use windows::Win32::{Foundation::WPARAM, UI::{Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_TAB}, WindowsAndMessaging::WM_KEYDOWN}};
        let key = |k: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| msg == WM_KEYDOWN && vk == k.0 as usize;
        if key(VK_RETURN) && b != BoxId::Mine {
            if let Some(p) = self.prefs.as_mut() {
                if let Effect::Focus(f) = p.enter(b) {
                    self.focus_edit(Some(Which::Pref(f)));
                }
            }
            self.prefs_flush();
        } else if key(VK_ESCAPE) {
            self.focus_edit(None);
            self.prefs_flush();
        } else if !key(VK_TAB) {
            if let Some(e) = self.edit_of(Which::Pref(b)) {
                e.send(msg, WPARAM(vk), l);
            }
        }
        self.dirty = true;
        true
    }

    /// The width slider pressed at `x`.
    pub(super) fn pref_slide(&mut self, x: f32, done: bool) {
        if let Some(p) = self.prefs.as_mut() {
            p.slide_to(x);
            if done {
                p.slide_done();
            }
        }
        self.prefs_flush();
        self.dirty = true;
    }

    pub(super) fn pref_wheel(&mut self, by: f32) {
        if let Some(p) = self.prefs.as_mut() {
            p.wheel(by);
            self.dirty = true;
        }
    }
}
