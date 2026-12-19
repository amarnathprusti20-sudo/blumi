//! Typing (Milestone 8, piece 3): the address field in its four places (the
//! blank tab's, floating over a page, inline in the live tab's row, the
//! address line), its suggestions, Ctrl+K's switcher, and renaming a tab:
//! makeField, fieldInput, gotSuggest, fieldKey, openField and startRename
//! of app.js, with RichEdit (edit.rs) for the <input>.

use std::time::Instant;

use serde_json::{Value, json};
use windows::Win32::{
    Foundation::{LPARAM, POINT, WPARAM},
    UI::WindowsAndMessaging::{
        WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    },
};

use super::{Native, Part, active, on};
use super::edit::{Edit, Look};
use crate::engine::{Button, Mouse};

/// Where a field is (kind of makeField).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Blank,
    Float,
    Inline,
    Line,
}

/// Which text box: the blank tab's field, the other field, a rename.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Blank,
    Field,
    Rename,
    /// askText's boxes: the name, and a live folder's feed.
    Ask,
    Ask2,
    /// The space card's name.
    Space,
    /// The bookmarks list's search, and its card's name.
    BmSearch,
    BmName,
    /// One of Settings' boxes.
    Pref(super::prefs_page::BoxId),
    /// Find Extensions' search.
    Addons,
}

pub const PLACEHOLDER_ADDRESS: &str = "Enter a web address";
pub const PLACEHOLDER_FLOAT: &str = "This tab: enter a web address";
pub const PLACEHOLDER_TABS: &str = "Switch to an open tab";

/// A row of the suggestion list (rowsOf).
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Url { url: String, title: String, key: String },
    Search { title: String },
    Tab { id: u64, title: String, key: String, icon: String, letter: String },
    Fallback { title: String, how: String },
}

/// A field and its suggestion list.
pub struct Field {
    pub kind: Kind,
    pub edit: Edit,
    pub placeholder: &'static str,
    /// Ctrl+K's switcher.
    pub tabs: bool,
    /// What was typed (the text before an offered completion), UTF-16.
    pub typed: Vec<u16>,
    pub items: Vec<Value>,
    pub search: bool,
    pub engine: String,
    pub fallback: Value,
    pub pick: i32,
    pub seq: u64,
    pub complete: bool,
    /// Ctrl still down from the Ctrl+K that raised the switcher.
    pub held: bool,
    pub cycling: bool,
    /// The blank tab it belongs to, or the live tab it edits inline.
    pub tab: u64,
    /// The text when last looked at: a change is input.
    last: Vec<u16>,
    pub born: Instant,
    /// When the list under an inline or line field last came up (#pop's pop-in).
    pub pop_born: Instant,
}

impl Field {
    fn new(edit: Edit, kind: Kind, placeholder: &'static str, tab: u64) -> Self {
        Field {
            kind,
            edit,
            placeholder,
            tabs: false,
            typed: Vec::new(),
            items: Vec::new(),
            search: false,
            engine: String::new(),
            fallback: Value::Null,
            pick: -1,
            seq: 0,
            complete: true,
            held: false,
            cycling: false,
            tab,
            last: Vec::new(),
            born: Instant::now(),
            pop_born: Instant::now(),
        }
    }

    pub fn typed(&self) -> String {
        String::from_utf16_lossy(&self.typed)
    }

    /// The list's rows (rowsOf).
    pub fn rows(&self) -> Vec<Row> {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        if self.tabs {
            let mut rows: Vec<Row> = self
                .items
                .iter()
                .map(|it| Row::Tab { id: it["id"].as_u64().unwrap_or(0), title: s(&it["title"]), key: s(&it["pretty"]), icon: s(&it["icon"]), letter: s(&it["letter"]) })
                .collect();
            if self.fallback.is_object() {
                rows.push(Row::Fallback { title: s(&self.fallback["title"]), how: s(&self.fallback["how"]) });
            }
            return rows;
        }
        let mut rows: Vec<Row> = self
            .items
            .iter()
            .map(|it| {
                let title = it["title"].as_str().filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| s(&it["key"]));
                Row::Url { url: s(&it["url"]), title, key: s(&it["key"]) }
            })
            .collect();
        let t = self.typed();
        if self.search && !t.trim().is_empty() {
            rows.push(Row::Search { title: t.trim().to_string() });
        }
        rows
    }

    /// A note under an empty switcher (drawList).
    pub fn note(&self) -> Option<&'static str> {
        if !self.tabs || !self.rows().is_empty() {
            return None;
        }
        Some(if self.typed().trim().is_empty() { "No other tabs open" } else { "No open tab matches" })
    }
}

/// What the drawing needs of the typing.
#[derive(Clone, Copy)]
pub struct Typing<'a> {
    pub blank: Option<&'a Field>,
    pub field: Option<&'a Field>,
    pub rename: Option<&'a Rename>,
    pub ask: Option<&'a super::menu::AskCard>,
    pub space: Option<&'a super::cards::SpaceCard>,
    /// The site card's switch as flipped, till the card goes.
    pub site_flip: Option<(bool, &'a serde_json::Value)>,
    pub focus: Option<Which>,
    pub caret: bool,
}

/// A tab's title being renamed (startRename).
pub struct Rename {
    pub id: u64,
    pub edit: Edit,
    pub placeholder: String,
}

/// Past either end nothing is chosen; from nothing, down is the first, up the last.
fn step_pick(pick: i32, n: i32, by: i32) -> i32 {
    if pick < 0 {
        return if by > 0 { 0 } else { n - 1 };
    }
    let next = pick + by;
    if next < 0 || next >= n { -1 } else { next }
}

const VK_BACK: usize = 0x08;
const VK_TAB: usize = 0x09;
const VK_RETURN: usize = 0x0D;
const VK_CONTROL: usize = 0x11;
const VK_ESCAPE: usize = 0x1B;
const VK_UP: usize = 0x26;
const VK_DOWN: usize = 0x28;
const VK_DELETE: usize = 0x2E;

fn key_down(vk: i32) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) < 0 }
}

impl Native {
    pub(super) fn post(&mut self, v: Value) {
        self.outbox.push(v);
    }

    pub(super) fn new_edit(&self) -> Option<Edit> {
        // Its look comes with the first drawing.
        Edit::new(self.hwnd, Look { family: self.text.ui_family(), px: 13.0, weight: 400, ink: [0, 0, 0], sel: [200, 200, 200], ground: [255, 255, 255] })
    }

    /// ui.field: the field the list and the switcher belong to.
    pub(super) fn current(&self) -> Option<&Field> {
        self.field.as_ref().or(self.blank.as_ref())
    }
    fn current_mut(&mut self) -> Option<&mut Field> {
        if self.field.is_some() { self.field.as_mut() } else { self.blank.as_mut() }
    }
    fn of(&mut self, w: Which) -> Option<&mut Field> {
        match w {
            Which::Blank => self.blank.as_mut(),
            Which::Field => self.field.as_mut(),
            Which::Rename | Which::Ask | Which::Ask2 | Which::Space | Which::BmSearch | Which::BmName | Which::Pref(_) | Which::Addons => None,
        }
    }

    pub(super) fn edit_of(&self, w: Which) -> Option<&Edit> {
        match w {
            Which::Blank => self.blank.as_ref().map(|f| &f.edit),
            Which::Field => self.field.as_ref().map(|f| &f.edit),
            Which::Rename => self.rename.as_ref().map(|r| &r.edit),
            Which::Ask => self.ask.as_ref().map(|a| &a.name),
            Which::Ask2 => self.ask.as_ref().and_then(|a| a.extra.as_ref()),
            Which::Space => self.space_card.as_ref().and_then(|c| c.name.as_ref()),
            Which::BmSearch => self.bm.as_ref().map(|b| &b.search),
            Which::BmName => self.bm.as_ref().and_then(|b| b.name.as_ref().map(|n| &n.1)),
            Which::Pref(b) => self.prefs.as_ref().and_then(|p| p.boxes.get(&b)),
            Which::Addons => self.addons.as_ref().map(|a| &a.search),
        }
    }

    /// Keyboard focus to a text box (or away from all), as the page moved
    /// its focus; RichEdit shows its caret only while the window has it.
    pub(super) fn focus_edit(&mut self, w: Option<Which>) {
        // A Settings box left: its onchange.
        if let Some(Which::Pref(b)) = self.focus {
            if w != self.focus {
                if let Some(p) = self.prefs.as_mut() {
                    p.left(b);
                }
            }
        }
        self.focus = w;
        let prefs: Vec<Which> = self.prefs.as_ref().map(|p| p.boxes.keys().map(|b| Which::Pref(*b)).collect()).unwrap_or_default();
        for x in [Which::Blank, Which::Field, Which::Rename, Which::Ask, Which::Ask2, Which::Space, Which::BmSearch, Which::BmName, Which::Addons].into_iter().chain(prefs) {
            let on = self.win_focus && w == Some(x);
            if let Some(e) = self.edit_of(x) {
                e.focus(on);
            }
        }
        self.caret_epoch = Instant::now();
        self.dirty = true;
    }

    /// The window got or lost the keyboard: the page's blur when it goes.
    pub fn window_focus(&mut self, on: bool) {
        self.win_focus = on;
        if !on {
            self.hide_glance(); // its blur
        }
        // Leaving, the page's blur: the boxes that close on it close. The
        // others keep their place and have the keyboard back on return.
        let closes = match self.focus {
            Some(Which::Rename) => true,
            Some(Which::Field) => matches!(self.field.as_ref().map(|f| f.kind), Some(Kind::Inline | Kind::Line)),
            _ => false,
        };
        if !on && closes {
            self.blur();
        }
        let f = self.focus;
        self.focus_edit(f);
    }

    /// Focus leaves the focused text box (its blur listener).
    pub fn blur(&mut self) {
        match self.focus {
            Some(Which::Rename) => self.rename_done(true),
            Some(Which::Field) if matches!(self.field.as_ref().map(|f| f.kind), Some(Kind::Inline | Kind::Line)) => {
                self.focus_edit(None);
                self.close_field(false, false);
            }
            Some(_) => self.focus_edit(None),
            None => {}
        }
    }

    // ---- the blank tab's field

    /// renderBlank's part: the active blank tab has its field, made afresh
    /// for another tab; gone when the tab isn't blank.
    pub(super) fn sync_blank(&mut self) {
        let a = active(&self.s);
        let blank = a.filter(|a| on(&a["blank"]) && !on(&self.s["fullscreen"])).and_then(|a| a["id"].as_u64());
        match blank {
            None => {
                if self.blank.take().is_some() && self.focus == Some(Which::Blank) {
                    self.focus = None;
                }
            }
            Some(id) if self.blank.as_ref().map(|f| f.tab) != Some(id) => {
                if self.focus == Some(Which::Blank) {
                    self.focus = None;
                }
                self.blank = self.new_edit().map(|e| Field::new(e, Kind::Blank, PLACEHOLDER_ADDRESS, id));
            }
            _ => {}
        }
        if self.blank.is_some() && self.blank.as_ref().map(|f| f.tab) == self.blank_wanted {
            self.blank_wanted = None;
            self.focus_edit(Some(Which::Blank));
            if let Some(f) = &self.blank {
                let end = f.edit.text16().len() as i32;
                f.edit.select(end, end);
            }
        }
    }

    // ---- opening and closing

    /// Rust asked for the field: on a blank tab, the centred one; over a
    /// page, floating; `tabs`, Ctrl+K's switcher (openField).
    pub(super) fn open_field(&mut self, mode: &str, tab: Option<u64>) {
        if self.s.is_null() {
            return;
        }
        if mode == "blank" {
            self.close_field(false, true);
            // It comes with the state that makes the tab blank, if not here yet.
            self.blank_wanted = tab.or(self.s["active"].as_u64());
            self.sync_blank();
            return;
        }
        if mode == "tabs" && self.field.as_ref().is_some_and(|f| f.tabs) {
            self.summon_again();
            return;
        }
        let edit_text = active(&self.s).and_then(|a| a["edit"].as_str()).unwrap_or("").to_string();
        self.close_field(false, true);
        let Some(e) = self.new_edit() else { return };
        let tabs = mode == "tabs";
        let mut f = Field::new(e, Kind::Float, if tabs { PLACEHOLDER_TABS } else { PLACEHOLDER_FLOAT }, 0);
        if tabs {
            // Raised by Ctrl+K, so Ctrl is down: another K steps, letting go lands.
            f.tabs = true;
            f.held = true;
        } else {
            f.edit.set_text(&edit_text);
            let n = f.edit.text16().len() as i32;
            f.edit.select(0, n);
        }
        f.last = f.edit.text16();
        self.field = Some(f);
        self.focus_edit(Some(Which::Field));
        if tabs {
            self.ask_tabs();
        }
        self.dirty = true;
    }

    /// The live tab's row becomes its address, to edit (startTabEdit).
    pub(super) fn start_tab_edit(&mut self, id: u64) {
        let Some(a) = active(&self.s) else { return };
        if self.field.as_ref().is_some_and(|f| f.kind == Kind::Inline) {
            return;
        }
        let text = a["edit"].as_str().unwrap_or("").to_string();
        self.close_field(false, true);
        let Some(e) = self.new_edit() else { return };
        let f = Field::new(e, Kind::Inline, PLACEHOLDER_ADDRESS, id);
        f.edit.set_text(&text);
        let n = f.edit.text16().len() as i32;
        f.edit.select(0, n);
        self.field = Some(Field { last: f.edit.text16(), ..f });
        self.focus_edit(Some(Which::Field));
        self.post(json!({"t": "field", "open": true}));
    }

    /// The address line becomes a field (startLineEdit).
    pub(super) fn start_line_edit(&mut self) {
        let text = active(&self.s).filter(|a| !on(&a["blank"])).and_then(|a| a["edit"].as_str()).unwrap_or("").to_string();
        self.close_field(false, true);
        let Some(e) = self.new_edit() else { return };
        let f = Field::new(e, Kind::Line, PLACEHOLDER_ADDRESS, 0);
        f.edit.set_text(&text);
        let n = f.edit.text16().len() as i32;
        f.edit.select(0, n);
        self.field = Some(Field { last: f.edit.text16(), ..f });
        self.focus_edit(Some(Which::Field));
        self.post(json!({"t": "field", "open": true}));
    }

    /// closeField: the blank tab's field only loses focus; the others go.
    pub(super) fn close_field(&mut self, _refocus_page: bool, quiet: bool) {
        self.dirty = true;
        let Some(f) = self.field.take() else {
            // ui.field is the blank tab's.
            if self.blank.is_some() && !quiet && self.focus == Some(Which::Blank) {
                self.focus_edit(None);
            }
            return;
        };
        drop(f);
        if self.focus == Some(Which::Field) {
            self.focus = None;
        }
        if !quiet {
            self.post(json!({"t": "field", "open": false}));
        }
    }

    // ---- typing

    /// After RichEdit took a message: if the text changed, that was input
    /// (fieldInput). `deleting` as an inputType of delete*.
    fn after_input(&mut self, w: Which, deleting: bool) {
        let active_id = self.s["active"].clone();
        let seq = self.seq + 1;
        let Some(f) = self.of(w) else { return };
        let v = f.edit.text16();
        if v == f.last {
            return;
        }
        f.last = v.clone();
        let (a, b) = f.edit.selection();
        f.typed = if a == b { v.clone() } else { v[..(a.max(0) as usize).min(v.len())].to_vec() };
        f.pick = -1;
        f.complete = !deleting;
        let kind = f.kind;
        let tabs = f.tabs;
        let typed = f.typed();
        if kind == Kind::Blank {
            self.post(json!({"t": "draft", "id": active_id, "has": !v.is_empty()}));
        }
        if tabs {
            self.ask_tabs();
            return;
        }
        let Some(f) = self.of(w) else { return };
        if typed.trim().is_empty() {
            f.items.clear();
            f.search = false;
            self.dirty = true;
            return;
        }
        f.seq = seq;
        self.seq = seq;
        self.post(json!({"t": "suggest", "text": typed, "seq": seq}));
    }

    /// The list for what was typed (gotSuggest).
    pub(super) fn got_suggest(&mut self, m: &Value) {
        let Some(f) = self.current_mut() else { return };
        if m["seq"].as_u64() != Some(f.seq) {
            return;
        }
        if f.tabs {
            f.items = m["tabs"].as_array().cloned().unwrap_or_default();
            f.fallback = if m["fallback"].is_object() { m["fallback"].clone() } else { Value::Null };
            // The most recent page is already chosen: Ctrl+K then Enter is the whole gesture.
            f.pick = if f.rows().is_empty() { -1 } else { 0 };
            self.dirty = true;
            return;
        }
        let was_empty = f.rows().is_empty();
        f.items = m["items"].as_array().cloned().unwrap_or_default();
        f.search = on(&m["search"]);
        if was_empty && !f.rows().is_empty() {
            f.pop_born = Instant::now();
        }
        f.engine = m["engine"].as_str().unwrap_or("").to_string();
        let completion: Vec<u16> = m["completion"].as_str().unwrap_or("").encode_utf16().collect();
        let v = f.edit.text16();
        let (_, end) = f.edit.selection();
        if f.complete && !completion.is_empty() && v == f.typed && end as usize == v.len() {
            let mut full = f.typed.clone();
            full.extend_from_slice(&completion);
            f.edit.set_text(&String::from_utf16_lossy(&full));
            f.edit.select(f.typed.len() as i32, full.len() as i32);
            f.last = f.edit.text16();
        }
        self.dirty = true;
    }

    fn ask_tabs(&mut self) {
        let seq = self.seq + 1;
        self.seq = seq;
        let Some(f) = self.current_mut() else { return };
        f.seq = seq;
        let typed = f.typed();
        self.post(json!({"t": "suggest", "tabs": true, "text": typed, "seq": seq}));
    }

    /// Ctrl+K again: with Ctrl still held from the press that raised the
    /// switcher, a step down its list; pressed afresh, it is put away.
    fn summon_again(&mut self) {
        let Some(f) = self.field.as_mut() else { return };
        let n = f.rows().len() as i32;
        if f.held && n > 0 {
            f.cycling = true;
            f.pick = step_pick(f.pick, n, 1);
            self.dirty = true;
        } else {
            self.close_field(true, false);
        }
    }

    /// Ctrl let go of: a walk with Ctrl+K lands on whatever it stopped at.
    fn let_go_of_ctrl(&mut self, w: Which) {
        let Some(f) = self.of(w) else { return };
        if !f.tabs {
            return;
        }
        f.held = false;
        if !f.cycling {
            return;
        }
        f.cycling = false;
        if f.pick >= 0 {
            self.submit_tabs(w);
        }
    }

    fn submit_tabs(&mut self, w: Which) {
        let Some(f) = self.of(w) else { return };
        let rows = f.rows();
        let typed = f.typed().trim().to_string();
        let mut r = if f.pick >= 0 { rows.get(f.pick as usize).cloned() } else { None };
        // Words no open tab answers to go where the last row says.
        if r.is_none() && !typed.is_empty() && f.fallback.is_object() {
            r = rows.last().cloned();
        }
        match r {
            Some(Row::Tab { id, .. }) => self.post(json!({"t": "switch", "id": id})),
            Some(Row::Fallback { how, .. }) => self.post(json!({"t": "go", "text": typed, "how": how, "shift": false})),
            _ => return,
        }
        self.close_field(false, false);
    }

    /// Enter, or a row clicked (submit).
    fn submit(&mut self, w: Which, ctrl: bool, shift: bool) {
        let active_id = self.s["active"].clone();
        let Some(f) = self.of(w) else { return };
        if f.tabs {
            self.submit_tabs(w);
            return;
        }
        let rows = f.rows();
        let picked = if f.pick >= 0 { rows.get(f.pick as usize).cloned() } else { None };
        let text = match &picked {
            Some(Row::Search { .. }) => f.typed(),
            Some(Row::Url { url, .. }) => url.clone(),
            _ => f.edit.text(),
        };
        if text.trim().is_empty() {
            return;
        }
        let kind = f.kind;
        let how = if ctrl { if shift { "new" } else { "background" } } else { "here" };
        let shift = shift && !ctrl && picked.is_none();
        self.post(json!({"t": "go", "text": text, "how": how, "shift": shift}));
        if kind == Kind::Blank {
            self.post(json!({"t": "draft", "id": active_id, "has": false}));
        }
        self.close_field(false, false);
    }

    /// A key in a field (fieldKey). Whether it was taken.
    fn field_key(&mut self, w: Which, msg: u32, vk: usize, l: LPARAM) -> bool {
        let active_id = self.s["active"].clone();
        let ctrl = key_down(VK_CONTROL as i32);
        let shift = key_down(0x10);
        let Some(f) = self.of(w) else { return false };
        if msg == WM_KEYUP {
            f.edit.send(msg, WPARAM(vk), l);
            if vk == VK_CONTROL {
                self.let_go_of_ctrl(w);
            }
            return true;
        }
        let n = f.rows().len() as i32;
        if f.tabs && vk != VK_CONTROL && !ctrl {
            f.held = false;
        }
        if f.tabs && (vk == VK_DOWN || vk == VK_UP) {
            if n > 0 {
                f.pick = step_pick(f.pick, n, if vk == VK_DOWN { 1 } else { -1 });
                self.dirty = true;
            }
            return true;
        }
        match vk {
            VK_DOWN => {
                if n > 0 {
                    f.pick = (f.pick + 1) % n;
                    self.dirty = true;
                }
            }
            VK_UP => {
                if n > 0 {
                    f.pick = if f.pick <= 0 { n - 1 } else { f.pick - 1 };
                    self.dirty = true;
                }
            }
            VK_RETURN => self.submit(w, ctrl, shift),
            VK_ESCAPE => {
                if f.pick >= 0 {
                    f.pick = -1;
                    self.dirty = true;
                } else if f.kind == Kind::Blank && !f.edit.text16().is_empty() {
                    f.edit.set_text("");
                    f.last.clear();
                    f.typed.clear();
                    f.items.clear();
                    self.dirty = true;
                    self.post(json!({"t": "draft", "id": active_id, "has": false}));
                } else if f.kind == Kind::Blank {
                    self.post(json!({"t": "escapeBlank"}));
                } else {
                    self.close_field(true, false);
                }
            }
            // No tab characters: Tab leaves the field in a page (piece 6).
            VK_TAB => {}
            VK_BACK if {
                let v = f.edit.text16();
                let (a, b) = f.edit.selection();
                a != b && b as usize == v.len() && v.starts_with(&f.typed) && a as usize == f.typed.len()
            } =>
            {
                // Backspace takes the completion away, nothing more.
                let typed = f.typed();
                f.edit.set_text(&typed);
                f.last = f.edit.text16();
                f.complete = false;
                self.dirty = true;
            }
            _ => {
                f.edit.send(msg, WPARAM(vk), l);
                let deleting = vk == VK_BACK || vk == VK_DELETE || (ctrl && vk == 'X' as usize);
                self.after_input(w, deleting);
            }
        }
        true
    }

    /// The rename box's keys: Enter keeps, Esc doesn't.
    /// askText's boxes: Enter is Done, Esc is Cancel.
    fn ask_key(&mut self, which: Which, msg: u32, vk: usize, l: LPARAM) -> bool {
        if msg == WM_KEYDOWN && vk == VK_RETURN {
            if which == Which::Space { self.space_done(true) } else { self.ask_done(true) }
        } else if msg == WM_KEYDOWN && vk == VK_ESCAPE {
            if which == Which::Space { self.space_done(false) } else { self.ask_done(false) }
        } else if !(msg == WM_KEYDOWN && vk == VK_TAB) {
            if let Some(e) = self.edit_of(which) {
                e.send(msg, WPARAM(vk), l);
            }
            self.dirty = true;
        }
        true
    }

    fn rename_key(&mut self, msg: u32, vk: usize, l: LPARAM) -> bool {
        let Some(r) = &self.rename else { return false };
        if msg == WM_KEYDOWN && vk == VK_RETURN {
            self.rename_done(true);
        } else if msg == WM_KEYDOWN && vk == VK_ESCAPE {
            self.rename_done(false);
        } else if !(msg == WM_KEYDOWN && vk == VK_TAB) {
            r.edit.send(msg, WPARAM(vk), l);
            self.dirty = true;
        }
        true
    }

    /// A key, character or IME message for the interface. Whether it was
    /// taken (else Windows' default).
    pub fn key(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<windows::Win32::Foundation::LRESULT> {
        use windows::Win32::Foundation::LRESULT;
        self.caret_epoch = Instant::now();
        // Tab and Shift+Tab: the next control; Enter and Space press the
        // ring's; Esc takes the ring away.
        if msg == WM_KEYDOWN && w.0 == VK_TAB && self.win_focus {
            let shift = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) } < 0;
            self.tab_step(shift);
            return Some(LRESULT(0));
        }
        if let Some(k) = self.kb.clone().filter(|_| self.win_focus && self.focus.is_none()) {
            if msg == WM_KEYDOWN && (w.0 == VK_RETURN || w.0 == 0x20) {
                self.a11y_press(&k, true);
                return Some(LRESULT(0));
            }
            // The width slider, as a range input takes its keys (a page is
            // a tenth of the range).
            if msg == WM_KEYDOWN && k == Part::PrefSlider {
                if let Some(p) = self.prefs.as_mut() {
                    let now = p.width();
                    let to = match w.0 {
                        0x25 | 0x28 => Some(now - 1.0),
                        0x27 | 0x26 => Some(now + 1.0),
                        0x22 => Some(now - 32.0),
                        0x21 => Some(now + 32.0),
                        0x24 => Some(120.0),
                        0x23 => Some(440.0),
                        _ => None,
                    };
                    if let Some(to) = to {
                        p.set_width(to);
                        self.prefs_flush();
                        self.dirty = true;
                        return Some(LRESULT(0));
                    }
                }
            }
            if msg == WM_KEYDOWN && w.0 == VK_ESCAPE {
                self.kb = None;
                self.dirty = true;
                return Some(LRESULT(0));
            }
            if msg == WM_CHAR && matches!(w.0, 0x0D | 0x20 | 0x1B) {
                return Some(LRESULT(0));
            }
        }
        let Some(which) = self.focus.filter(|_| self.win_focus) else {
            // Nothing to type in: Esc puts the spread away.
            if msg == WM_KEYDOWN && w.0 == VK_ESCAPE && on(&self.s["spread"]) {
                self.post(json!({"t": "spread", "on": false}));
                return Some(LRESULT(0));
            }
            return None;
        };
        match msg {
            WM_KEYDOWN | WM_KEYUP => {
                let taken = match which {
                    Which::Rename => self.rename_key(msg, w.0, l),
                    Which::Ask | Which::Ask2 | Which::Space => self.ask_key(which, msg, w.0, l),
                    Which::BmSearch | Which::BmName => self.bm_key(which, msg, w.0, l),
                    Which::Pref(b) => self.pref_key(b, msg, w.0, l),
                    Which::Addons => self.addons_key(msg, w.0, l),
                    _ => self.field_key(which, msg, w.0, l),
                };
                self.dirty = true;
                taken.then_some(LRESULT(0))
            }
            WM_CHAR => {
                // Enter, Esc and Tab were keys, not text (Enter is a new
                // line in My filters).
                let lines = which == Which::Pref(super::prefs_page::BoxId::Mine);
                if matches!(w.0, 0x1B | 0x09) || (matches!(w.0, 0x0D | 0x0A) && !lines) {
                    return Some(LRESULT(0));
                }
                let e = self.edit_of(which)?;
                let r = e.send(msg, w, l);
                if let (Which::Pref(b), Some(p)) = (which, self.prefs.as_mut()) {
                    p.typed(b);
                }
                if matches!(which, Which::Blank | Which::Field) {
                    // Ctrl+Backspace's character deletes too.
                    self.after_input(which, w.0 == 0x7F || w.0 == 0x08);
                }
                self.dirty = true;
                Some(r.unwrap_or(LRESULT(0)))
            }
            _ => {
                // The IME's messages.
                let e = self.edit_of(which)?;
                let r = e.send(msg, w, l);
                if matches!(which, Which::Blank | Which::Field) {
                    self.after_input(which, false);
                }
                self.dirty = true;
                r
            }
        }
    }

    /// One of RichEdit's own timers came round.
    pub fn edit_timer(&mut self, id: usize) {
        use windows::Win32::UI::WindowsAndMessaging::WM_TIMER;
        if let Some(e) = self.focus.and_then(|w| self.edit_of(w)) {
            e.send(WM_TIMER, WPARAM(id), LPARAM(0));
            if e.dirty() {
                self.dirty = true;
            }
        }
    }

    // ---- renaming

    /// A tab's title becomes a box to rename it in (startRename).
    pub(super) fn start_rename(&mut self, id: u64) {
        let Some(t) = self.s["tabs"].as_array().and_then(|a| a.iter().find(|t| t["id"].as_u64() == Some(id))) else { return };
        let title = t["title"].as_str().unwrap_or("").to_string();
        let value = if on(&t["named"]) { title.clone() } else { String::new() };
        if self.rename.is_some() {
            self.rename_done(true);
        }
        let Some(e) = self.new_edit() else { return };
        e.set_text(&value);
        let n = e.text16().len() as i32;
        e.select(0, n);
        self.rename = Some(Rename { id, edit: e, placeholder: title });
        self.focus_edit(Some(Which::Rename));
    }

    fn rename_done(&mut self, save: bool) {
        let Some(r) = self.rename.take() else { return };
        if self.focus == Some(Which::Rename) {
            self.focus = None;
        }
        if save {
            self.post(json!({"t": "rename", "id": r.id, "text": r.edit.text()}));
        }
        self.dirty = true;
    }

    // ---- the pointer

    /// The pointer on or for a text box: RichEdit places the caret and
    /// selects. Whether it took the event.
    pub(super) fn edit_mouse(&mut self, m: Mouse, p: POINT, at: Option<&Part>, keys: u32) -> bool {
        let lp = LPARAM(((p.y as u16 as u32) << 16 | p.x as u16 as u32) as isize);
        let send = |e: &Edit, msg: u32, keys: u32| {
            e.send(msg, WPARAM(keys as usize), lp);
        };
        // A press in a box: it has the pointer till the button comes up.
        if let Some(w) = self.edit_drag {
            match m {
                Mouse::Move => {
                    if let Some(e) = self.edit_of(w) {
                        send(e, WM_MOUSEMOVE, keys);
                    }
                }
                Mouse::Up(Button::Left) => {
                    self.edit_drag = None;
                    if let Some(e) = self.edit_of(w) {
                        send(e, WM_LBUTTONUP, keys);
                    }
                }
                _ => {}
            }
            self.dirty = true;
            return true;
        }
        let down = matches!(m, Mouse::Down(_) | Mouse::Double(_));
        if let (Some(Part::Edit(w)), Mouse::Down(Button::Left) | Mouse::Double(Button::Left)) = (at, m) {
            let w = *w;
            if self.focus != Some(w) {
                // Clicking another box: the focused one blurs first.
                self.blur();
                self.focus_edit(Some(w));
            }
            if let Some(e) = self.edit_of(w) {
                send(e, if matches!(m, Mouse::Double(_)) { WM_LBUTTONDBLCLK } else { WM_LBUTTONDOWN }, keys);
                self.edit_drag = Some(w);
            }
            self.caret_epoch = Instant::now();
            self.dirty = true;
            return true;
        }
        if down {
            match at {
                // Rows of a list keep the focus where it is (preventDefault).
                Some(Part::Sugg(_) | Part::Line | Part::Cover | Part::SiteCard | Part::SiteCopy | Part::SiteBlock) => {}
                Some(Part::Edit(_)) => return true,
                _ => self.blur(),
            }
        }
        false
    }

    /// A row of the list pressed: it goes (the item's mousedown).
    pub(super) fn sugg_down(&mut self, i: usize, keys: u32) {
        let Some(w) = self.focus.filter(|w| *w != Which::Rename).or(if self.field.is_some() { Some(Which::Field) } else { Some(Which::Blank) }) else { return };
        let Some(f) = self.of(w) else { return };
        f.pick = i as i32;
        self.submit(w, keys & super::MK_CONTROL != 0, keys & super::MK_SHIFT != 0);
    }

    /// The caret blinks: on for the first half of each period.
    pub(super) fn caret_on(&self) -> bool {
        let b = super::edit::blink_ms() as u128;
        (self.caret_epoch.elapsed().as_millis() / b) % 2 == 0
    }

    /// When the caret next turns on or off, if a box has it.
    pub fn caret_due(&self) -> Option<u32> {
        // A password Settings shows goes when its time is up.
        let shown = self.prefs.as_ref().and_then(|p| p.due());
        let caret = self.focus.filter(|_| self.win_focus).and_then(|w| self.edit_of(w)).map(|_| {
            let b = super::edit::blink_ms() as u128;
            (b - self.caret_epoch.elapsed().as_millis() % b) as u32 + 1
        });
        match (caret, shown) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_step_as_the_page_did() {
        assert_eq!(step_pick(-1, 3, 1), 0);
        assert_eq!(step_pick(-1, 3, -1), 2);
        assert_eq!(step_pick(2, 3, 1), -1);
        assert_eq!(step_pick(0, 3, -1), -1);
        assert_eq!(step_pick(1, 3, 1), 2);
    }
}
