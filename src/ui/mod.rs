//! blumi's own interface, drawn in Rust with Direct2D (Milestone 8). It reads
//! the same state the web page in `ui/` was sent and answers with the same
//! messages, so everything behind it behaves as before; only the drawing and
//! the pointer and keys are new. Each part follows the function of the same
//! name in `ui/app.js`.

// Parts still waiting for the pieces of Milestone 8 that use them.
#![allow(dead_code)]

pub mod anim;
pub mod bookmarks;
pub mod frame;
pub mod edit;
pub mod field;
pub mod gfx;
pub mod glance;
pub mod images;
pub mod cards;
pub mod menu;
pub mod a11y;
pub mod addons_page;
pub mod paint;
pub mod prefs_page;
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
    /// A text box: a field or the rename box.
    Edit(field::Which),
    /// A row of a suggestion list.
    Sugg(usize),
    /// The dimmed page under the floating field.
    Cover,
    /// A field's box or list, outside the text and the rows.
    FieldBox,
    /// The blank tab's page.
    BlankPage,
    /// Settings: its page, a control (what it does), the width slider.
    PrefPage,
    Pref(Value),
    PrefSlider,
    /// Find Extensions: its page, and what a press there does.
    AddonsPage,
    Addons(Value),
    /// A row in the native context menu.
    Menu(usize),
    /// The menu's padding, separators and disabled rows.
    MenuBox,
    /// askText's card, and its buttons.
    AskCard,
    AskCancel,
    AskDone,
    /// The space card and its parts: icons, colours, ready-made
    /// gradients (0 is None), swatches, the direction box, Grain,
    /// strengths, the downloads buttons, "Signed in with your other
    /// spaces", Cancel and Done (Create, Delete).
    SpCard,
    /// The site card under the address (#pop .card): its box, Copy
    /// Address, and Block Ads and Trackers.
    SiteCard,
    SiteCopy,
    SiteBlock,
    /// #chip ("Pop-up blocked"): its box, Open, and its door.
    Chip,
    ChipOpen,
    ChipX,
    /// #look: its box and its three looks.
    LookBox,
    Look(usize),
    SpIcon(usize),
    SpColour(usize),
    SpLook(usize),
    SpSwatch(usize),
    SpDir,
    SpGrain,
    SpStrength(usize),
    SpDlPick,
    SpDlClear,
    SpShares,
    SpCancel,
    SpDone,
    /// #veils: the panel, its head (drags it), its close door, a line and
    /// its Restore, the lines' box, Hide something…, Restore all.
    VeilBox,
    VeilHead,
    VeilX,
    VeilRow(usize),
    VeilRestore(usize),
    VeilRows,
    VeilPick,
    VeilAll,
    /// #spread: its ground (a click puts it away), a space's panel, its
    /// name, its list, and a tab's row (tab id, panel).
    SpreadBox,
    SpreadPanel(usize),
    SpreadHead(usize),
    SpreadList(usize),
    SpreadRow(u64, usize),
    /// A Split View seam's grip (its place in S.split.seams).
    Seam(usize),
    /// #peek: its box, and a page in it.
    PeekBox,
    PeekRow(usize),
    /// #bookmarks: its ground (a click closes it), the plate, its close
    /// door, New Folder, a line of the list, the list's box, and the card's
    /// folder box, Remove and Done.
    BmBox,
    BmPlate,
    BmX,
    BmNewFolder,
    BmRow(usize),
    BmList,
    BmFolderPick,
    BmRemove,
    BmDone,
    /// #pwcard: the card, Save or Update, Not now, Never here, its door,
    /// and an account to fill.
    PwCard,
    PwKeep,
    PwDrop,
    PwNever,
    PwX,
    PwAcct(usize),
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
    /// The window, for RichEdit.
    hwnd: windows::Win32::Foundation::HWND,
    /// The blank tab's field, the other field (ui.field), a rename.
    blank: Option<field::Field>,
    field: Option<field::Field>,
    rename: Option<field::Rename>,
    /// The text box with the keyboard, and whether the window has it.
    focus: Option<field::Which>,
    win_focus: bool,
    /// The blank tab whose field wants the keyboard once it is there.
    blank_wanted: Option<u64>,
    /// ui.seq: numbers the suggestion questions.
    seq: u64,
    /// A box that has the pointer while its button is down.
    edit_drag: Option<field::Which>,
    /// The caret's blinking starts again from here.
    caret_epoch: Instant,
    /// What the interface said, for blumi to act on (the page's posts).
    pub outbox: Vec<Value>,
    /// The text drawn last and where, for UI Automation's names.
    texts: Vec<(R, String)>,
    /// The control Tab put the ring on.
    kb: Option<Part>,
    /// The ring moved: UI Automation hears of it after drawing.
    a11y_moved: bool,
    /// Tab scrolled a page: which way, from what, and where that is now.
    tab_after: Option<(bool, Part, f32)>,
    /// UI Automation's elements, till the next drawing.
    a11y: a11y::Cache,
    /// Physical pixels per CSS pixel, as last drawn.
    scale: f32,
    /// The menu open (#menu), and askText's card.
    menu: Option<menu::Menu>,
    ask: Option<menu::AskCard>,
    /// The space card (#spacecard as openSpaceCard fills it).
    space_card: Option<cards::SpaceCard>,
    /// The site card's switch, flipped, when (it goes 150 ms later), and
    /// the site as the card showed it (the page reloads meanwhile).
    site_flip: Option<(bool, Instant, Value)>,
    /// #veils while S.hidden is.
    veils: Option<cards::Veils>,
    /// #spread while S.spread is.
    spread: Option<cards::Spread>,
    /// A Split View seam held: which.
    seam: Option<usize>,
    /// The glance at a tab, and the peek into a shut folder or group.
    glance: glance::Glance,
    peek: glance::Peek,
    /// #bookmarks while S.bookmarks is.
    bm: Option<bookmarks::Bm>,
    /// Back or Forward pressed (back?) and when: held 450 ms, its list.
    hold: Option<(bool, Instant)>,
    /// That list came: the click that ends the press does nothing.
    held: bool,
    /// The line at the bottom (#notice): its text and when it came.
    notice: Option<(String, Instant)>,
    /// Settings, while a tab shows it (always, in Settings' own window).
    prefs: Option<prefs_page::PrefsPage>,
    /// This draws Settings' own window, not the main one.
    window_page: bool,
    /// Find Extensions, while a tab shows it.
    addons: Option<addons_page::AddonsPage>,
    /// A pop-up window's band: what it shows (popup.js's `page` message).
    band: Option<Value>,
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
    pub fn new(comp: &Compositor, layer: &Layer, hwnd: windows::Win32::Foundation::HWND) -> windows::core::Result<Self> {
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
            texts: Vec::new(),
            kb: None,
            a11y_moved: false,
            tab_after: None,
            a11y: Default::default(),
            scale: 1.0,
            hwnd,
            blank: None,
            field: None,
            rename: None,
            focus: None,
            win_focus: unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() } == hwnd,
            blank_wanted: None,
            seq: 0,
            edit_drag: None,
            caret_epoch: Instant::now(),
            outbox: Vec::new(),
            menu: None,
            ask: None,
            space_card: None,
            site_flip: None,
            veils: None,
            spread: None,
            seam: None,
            glance: glance::Glance::default(),
            peek: glance::Peek::default(),
            bm: None,
            hold: None,
            held: false,
            notice: None,
            prefs: None,
            window_page: false,
            addons: None,
            band: None,
        })
    }

    /// The interface of Settings' own window: its title band and the page.
    pub fn new_window(comp: &Compositor, layer: &Layer, hwnd: windows::Win32::Foundation::HWND) -> windows::core::Result<Self> {
        let mut n = Self::new(comp, layer, hwnd)?;
        n.window_page = true;
        n.prefs = Some(prefs_page::PrefsPage::new(hwnd, n.text.ui_family(), false));
        Ok(n)
    }

    /// A pop-up window's band, drawn by blumi in place of popup.html.
    pub fn new_band(comp: &Compositor, layer: &Layer, hwnd: windows::Win32::Foundation::HWND) -> windows::core::Result<Self> {
        let mut n = Self::new(comp, layer, hwnd)?;
        n.s = json!({});
        n.band = Some(json!({}));
        Ok(n)
    }

    /// What a pop-up's band shows: its site, title, padlock and whether the
    /// window is maximised.
    pub fn set_band(&mut self, v: Value) {
        if self.band.as_ref() != Some(&v) {
            self.band = Some(v);
            self.dirty = true;
        }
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
                self.sync_blank();
                // The tab being renamed is gone.
                if self.rename.as_ref().is_some_and(|r| !now.contains(&r.id)) {
                    self.rename = None;
                    if self.focus == Some(field::Which::Rename) {
                        self.focus = None;
                    }
                }
                self.dirty = true;
            }
            "field" => {
                self.open_field(m["mode"].as_str().unwrap_or(""), m["tab"].as_u64());
                self.dirty = true;
            }
            "suggest" => self.got_suggest(m),
            "closeField" => self.close_field(true, false),
            "rewind" => self.got_rewind(m),
            "notice" => self.show_notice(m["text"].as_str().unwrap_or("")),
            "preview" => self.got_preview(m),
            // For Find Extensions in a tab (what addons.html was sent).
            "addons" | "extHave" => {
                if let Some(a) = self.addons.as_mut() {
                    a.receive(m);
                    self.dirty = true;
                }
            }
            // For Settings in a tab (what settings.js was sent).
            "settings" => {
                let focus = match self.focus {
                    Some(field::Which::Pref(b)) => Some(b),
                    _ => None,
                };
                if let Some(p) = self.prefs.as_mut() {
                    p.receive(&m["m"], focus);
                    self.dirty = true;
                }
            }
            // Debug builds: Rename… from the tab's menu (piece 4) for tests.
            "debugRename" if cfg!(debug_assertions) => {
                if let Some(id) = m["id"].as_u64() {
                    self.start_rename(id);
                }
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
        self.fx.borrow().busy.get() || self.slide_tw.is_some() || !self.ghosts.is_empty() || !self.moves.is_empty() || self.out.spinning || self.menu.as_ref().is_some_and(menu::Menu::animating) || self.hold.is_some() || self.notice.is_some() || self.site_flip.is_some() || self.glance_waiting() || !self.outbox.is_empty() || self.prefs.as_ref().is_some_and(|p| p.slider.is_some())
    }

    /// The pointer's shape over the interface, if not the arrow.
    pub fn cursor(&self) -> Option<windows::core::PCWSTR> {
        use windows::Win32::UI::WindowsAndMessaging::{IDC_IBEAM, IDC_SIZENS, IDC_SIZEWE};
        if self.edit_drag.is_some() || matches!(self.hover, Some(Part::Edit(_))) {
            return Some(IDC_IBEAM);
        }
        // A seam: col-resize between pages side by side, row-resize else.
        if let Some(k) = self.seam.or(match self.hover {
            Some(Part::Seam(k)) => Some(k),
            _ => None,
        }) {
            return Some(if on(&self.s["split"]["seams"][k]["upright"]) { IDC_SIZEWE } else { IDC_SIZENS });
        }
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
        // Back or Forward held long enough: its list.
        if let Some((back, at)) = self.hold {
            if at.elapsed().as_millis() >= 450 {
                self.hold = None;
                self.rewind(back);
                self.dirty = true;
            }
        }
        if self.site_flip.as_ref().is_some_and(|f| f.1.elapsed().as_millis() >= 150) {
            self.site_flip = None;
            self.close_field(true, false);
        }
        if self.notice.as_ref().is_some_and(|n| n.1.elapsed().as_millis() > 1700 + 220) {
            self.notice = None;
        }
        self.glance_tick();
        self.veils_sync();
        self.spread_sync();
        self.bm_sync();
        self.prefs_sync();
        if !self.window_page && self.band.is_none() {
            self.addons_sync();
        }
        self.fx.borrow().busy.set(false);
        let theme = self.theme();
        let (vw, vh) = (w as f32 / scale, h as f32 / scale);
        self.size = (vw, vh);
        let view = self.view();
        let mut hits = Vec::new();
        let mut texts = Vec::new();
        let kb = self.kb.clone();
        let mut out = Out::default();
        let s = &self.s;
        let text = &self.text;
        let (hover, pressed) = (self.hover.clone(), self.pressed.clone());
        let (fx, images) = (&self.fx, &self.images);
        let caret = self.caret_on();
        let typing = field::Typing { blank: self.blank.as_ref(), field: self.field.as_ref(), rename: self.rename.as_ref(), ask: self.ask.as_ref(), space: self.space_card.as_ref(), site_flip: self.site_flip.as_ref().map(|f| (f.0, &f.2)), focus: self.focus.filter(|_| self.win_focus), caret };
        let _ = self.gfx.draw(comp, w as u32, h as u32, |ctx: &ID2D1DeviceContext| {
            images.borrow_mut().use_device(ctx);
            let mut p = Painter::new(ctx, text, scale, theme.dark);
            let prefs = self.prefs.as_ref();
            let f = Frame { band: self.band.as_ref(), addons: self.addons.as_ref(), window_page: self.window_page, prefs, s, t: &theme, hover: hover.as_ref(), pressed: pressed.as_ref(), fx, images, view: &view, typing, menu: self.menu.as_ref(), notice: self.notice.as_ref(), veils: self.veils.as_ref(), spread: self.spread.as_ref(), glance: self.glance.card.as_ref(), peek: self.peek.shown.as_ref(), bm: self.bm.as_ref(), w: vw, h: vh };
            f.paint(&mut p, &mut out);
            hits = std::mem::take(&mut p.hits);
            texts = p.texts.take();
            a11y::ring(&mut p, &hits, kb.as_ref(), theme.dark);
        });
        self.hits = hits;
        self.texts = texts;
        self.scale = scale;
        *self.a11y.borrow_mut() = None;
        self.tab_scrolled();
        // The ring's control gone: so is the ring.
        if self.kb.as_ref().is_some_and(|k| !self.hits.iter().any(|h| h.key == *k)) {
            self.kb = None;
        }
        self.a11y_after();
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
        if let Some(p) = &o.pop {
            capture.push(css(p));
        }
        // What stands over the page and takes the pointer there (#chip,
        // #look, #spacecard…, as sendRegions lists them).
        capture.extend(o.capture.iter().map(css));
        if self.slide {
            if let Some(p) = &o.panel {
                capture.push(css(p));
            }
        }
        // A field over the page or in a row, or a rename: the interface has
        // the whole window till it goes.
        let typing = self.field.is_some() || self.rename.is_some() || self.menus_hold();
        let hold = self.field.as_ref().is_some_and(|f| f.kind != field::Kind::Float) || self.rename.is_some() || self.menus_hold();
        let mut v = json!({
            "t": "regions",
            "drag": list(&o.drag),
            "nodrag": list(&o.nodrag),
            "capture": capture,
            "min": o.min.as_ref().map(css),
            "max": o.max.as_ref().map(css),
            "close": o.close.as_ref().map(css),
            "full": typing,
        });
        if on(&self.s["folded"]) && !on(&self.s["fullscreen"]) {
            let side = if self.sidebar() { if pref(&self.s, "sidebar.position").as_str() == Some("right") { "right" } else { "left" } } else { "top" };
            let w = if self.sidebar() && on(pref(&self.s, "layout.cards")) { 8 } else { 6 };
            let panel = if self.slide { o.panel.as_ref().map(css) } else { None };
            v["edge"] = json!({"side": side, "w": w, "panel": panel, "hold": hold});
        }
        if on(&self.s["fullscreen"]) {
            return json!({"t": "regions", "drag": [], "nodrag": [], "capture": [], "min": null, "max": null, "close": null, "full": false});
        }
        v
    }

    fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        self.hits.iter().rev().find(|h| h.r.contains(x, y) && !h.a.as_ref().is_some_and(|a| a.dead)).map(|h| h.key.clone())
    }

    /// The pointer at `p` (physical pixels) with `keys` (MK_*): what it
    /// hovers changes, and it gives the messages to act on, as the web
    /// page posted them.
    pub fn mouse(&mut self, m: Mouse, p: POINT, scale: f32, keys: u32) -> Vec<Value> {
        let (x, y) = (p.x as f32 / scale, p.y as f32 / scale);
        // #veils: dragged by its head, wherever the pointer goes meanwhile.
        if self.veils.as_ref().is_some_and(|v| v.drag.is_some()) {
            match m {
                Mouse::Move => {
                    self.veil_drag(x, y);
                    return Vec::new();
                }
                Mouse::Up(Button::Left) => {
                    self.veil_drop();
                    self.pressed = None;
                    self.dirty = true;
                    return Vec::new();
                }
                _ => {}
            }
        }
        let at = if matches!(m, Mouse::Leave) { None } else { self.part_at(x, y) };
        // Any press puts the glance away (its capture-phase pointerdown);
        // the pointer onto something else, the glance's and the peek's
        // mouseover.
        if matches!(m, Mouse::Down(_) | Mouse::Double(_)) {
            self.hide_glance();
            // The pointer pressing: no ring (:focus-visible).
            self.kb = None;
        }
        if at != self.hover && !matches!(m, Mouse::Wheel(_) | Mouse::HWheel(_)) {
            self.glance_hover(at.as_ref());
            self.peek_hover(at.as_ref());
        }
        // A Split View seam held: it follows the pointer (splitSeam).
        if let Some(k) = self.seam {
            match m {
                Mouse::Move => {
                    let seam = &self.s["split"]["seams"][k];
                    let card = rect_of(&self.s["card"]);
                    let at = if on(&seam["upright"]) { x - card.x } else { y - card.y };
                    let mut v = json!({"t": "splitSeam", "lane": seam["lane"], "at": at});
                    if !seam["index"].is_null() {
                        v["index"] = seam["index"].clone();
                    }
                    return vec![v];
                }
                Mouse::Up(Button::Left) | Mouse::Leave => {
                    self.seam = None;
                    self.pressed = None;
                    self.dirty = true;
                    return Vec::new();
                }
                _ => {}
            }
        }
        if let (Mouse::Down(Button::Left) | Mouse::Double(Button::Left), Some(Part::Seam(k))) = (m, &at) {
            if self.menu.is_some() {
                self.hide_menu();
            }
            self.seam = Some(*k);
            self.dirty = true;
            return if matches!(m, Mouse::Double(_)) { vec![json!({"t": "splitEven"})] } else { Vec::new() };
        }
        // #bookmarks: a row held, clicked or carried before another or
        // into a folder.
        if self.bm.as_ref().is_some_and(|b| b.drag.is_some()) {
            match m {
                Mouse::Move => {
                    self.bm_move(x, y);
                    if at != self.hover {
                        self.hover = at;
                    }
                    return Vec::new();
                }
                Mouse::Up(Button::Left) => {
                    self.bm_up(at.as_ref(), y, keys);
                    self.hover = at;
                    return std::mem::take(&mut self.outbox);
                }
                _ => {}
            }
        }
        if let (Mouse::Down(Button::Left), Some(Part::BmRow(i))) = (m, &at) {
            if self.menu.is_none() {
                let i = *i;
                self.bm_down(i, x, y);
            }
        }
        // #spread: a tab row held, clicked or carried to another space.
        if self.spread.as_ref().is_some_and(|s| s.carry.is_some()) {
            match m {
                Mouse::Move => {
                    self.spread_move(x, y);
                    if at != self.hover {
                        self.hover = at;
                    }
                    return Vec::new();
                }
                Mouse::Up(Button::Left) => {
                    self.spread_up(at.as_ref());
                    self.hover = at;
                    return std::mem::take(&mut self.outbox);
                }
                _ => {}
            }
        }
        if matches!(m, Mouse::Down(Button::Left)) && self.menu.is_none() {
            self.spread_down(at.as_ref(), x, y);
        }
        let mut peek = self.veil_hover(at.as_ref());
        if matches!(m, Mouse::Down(Button::Left) | Mouse::Double(Button::Left)) && at == Some(Part::VeilHead) && self.menu.is_none() {
            self.veil_grab(x, y);
        }
        peek.extend(self.mouse_at(m, x, y, p, keys));
        peek
    }

    fn mouse_at(&mut self, m: Mouse, x: f32, y: f32, p: POINT, keys: u32) -> Vec<Value> {
        let at = if matches!(m, Mouse::Leave) { None } else { self.part_at(x, y) };
        if matches!(m, Mouse::Leave) {
            self.hold = None;
        }
        let vertical = self.sidebar();
        let mut out = Vec::new();
        // A menu open: a press anywhere else hides it and goes no further
        // (the page's capture-phase pointerdown); a right-click's
        // contextmenu still comes after, for what was under it.
        if self.menu.is_some() && !matches!(m, Mouse::Wheel(_) | Mouse::HWheel(_)) {
            let inside = matches!(at, Some(Part::Menu(_) | Part::MenuBox));
            match m {
                Mouse::Down(_) | Mouse::Double(_) if !inside => {
                    self.hide_menu();
                    self.pressed = None;
                    if matches!(m, Mouse::Down(Button::Right)) {
                        self.hover = at;
                    }
                    return out;
                }
                Mouse::Down(_) | Mouse::Double(_) => {
                    self.pressed = at.clone();
                    self.dirty = true;
                    return out;
                }
                Mouse::Up(Button::Left) => {
                    if let (Some(Part::Menu(i)), Some(Part::Menu(j))) = (self.pressed.take(), at.clone()) {
                        if i == j {
                            self.menu_act(i, keys);
                        }
                    }
                    self.dirty = true;
                    return std::mem::take(&mut self.outbox);
                }
                Mouse::Move | Mouse::Leave => {
                    if at != self.hover {
                        self.hover = at;
                        self.dirty = true;
                    }
                    return out;
                }
                _ => return out,
            }
        }
        // The text boxes first: they take presses in them, and lose the
        // keyboard to presses elsewhere.
        if self.edit_mouse(m, p, at.as_ref(), keys) {
            if at != self.hover {
                self.hover = at;
            }
            self.dirty = true;
            return std::mem::take(&mut self.outbox);
        }
        // Settings' width slider, held wherever the pointer goes.
        if self.prefs.as_ref().is_some_and(|p| p.slider.is_some()) {
            match m {
                Mouse::Move => {
                    self.pref_slide(x, false);
                    return std::mem::take(&mut self.outbox);
                }
                Mouse::Up(Button::Left) | Mouse::Leave => {
                    self.pref_slide(x, true);
                    return std::mem::take(&mut self.outbox);
                }
                _ => {}
            }
        }
        if let (Mouse::Down(Button::Left) | Mouse::Double(Button::Left), Some(Part::PrefSlider)) = (m, &at) {
            self.pref_slide(x, false);
            return std::mem::take(&mut self.outbox);
        }
        if let (Mouse::Down(Button::Left) | Mouse::Double(Button::Left), Some(part)) = (m, &at) {
            match part {
                Part::Sugg(i) => {
                    self.sugg_down(*i, keys);
                    self.dirty = true;
                    return std::mem::take(&mut self.outbox);
                }
                Part::Cover => {
                    self.close_field(true, false);
                    return std::mem::take(&mut self.outbox);
                }
                Part::Line if !self.field.as_ref().is_some_and(|f| f.kind == field::Kind::Line) => {
                    self.start_line_edit();
                    self.dirty = true;
                    return std::mem::take(&mut self.outbox);
                }
                _ => {}
            }
        }
        match m {
            Mouse::Move => {
                // Off the door: no list (pointerleave).
                if self.hold.is_some() && at.as_ref() != self.pressed.as_ref() {
                    self.hold = None;
                }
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
                // A row holding a box doesn't press (tabDown).
                let boxed = |id: u64| self.rename.as_ref().is_some_and(|r| r.id == id) || self.field.as_ref().is_some_and(|f| f.kind == field::Kind::Inline && f.tab == id);
                match &at {
                    Some(Part::Tab(id)) if boxed(*id) => {}
                    Some(Part::Tab(id)) => {
                        let was_live = self.s["active"].as_u64() == Some(*id);
                        self.press = Some(Press { id: *id, start: if vertical { y } else { x }, was_live, moved: false, d: 0.0 });
                        if !was_live {
                            out.push(json!({"t": "activate", "id": id})); // selected on mouse-down
                        }
                    }
                    Some(Part::PinRow(id)) | Some(Part::Square(id)) => out.push(json!({"t": "activate", "id": id})),
                    Some(Part::Grip) => self.grip = Some(num(pref(&self.s, "sidebar.width"), 232.0)),
                    // Back or Forward held 450 ms: its list (rewindable).
                    Some(Part::Back | Part::Forward) => {
                        self.hold = Some((at == Some(Part::Back), Instant::now()));
                        self.held = false;
                    }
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
                self.hold = None;
                if let Some(w) = self.grip.take() {
                    out.push(json!({"t": "sidebarWidth", "w": w, "done": true}));
                }
                let pressed = self.pressed.take();
                if let Some(press) = self.press.take() {
                    if press.moved {
                        out.extend(self.drop(press.id, if vertical { y } else { x }));
                    } else if press.was_live {
                        // The live tab: edit its address.
                        self.start_tab_edit(press.id);
                    }
                } else if let Some(pressed) = pressed {
                    let held = std::mem::take(&mut self.held) && matches!(pressed, Part::Back | Part::Forward);
                    if at.as_ref() == Some(&pressed) && !held {
                        match &pressed {
                            Part::More | Part::SpaceDoor | Part::Profile => {
                                self.door_menu(&pressed);
                            }
                            Part::Ext(key) => self.ext_button_press(key),
                            Part::SpaceNew => self.open_space_card(None, false),
                            Part::AskCancel => self.ask_done(false),
                            Part::AskDone => self.ask_done(true),
                            Part::ChipOpen | Part::ChipX => {
                                if let Some(id) = active(&self.s).map(|a| a["id"].clone()) {
                                    let t = if pressed == Part::ChipOpen { "openBlocked" } else { "dismissBlocked" };
                                    self.post(json!({"t": t, "id": id}));
                                }
                            }
                            Part::Look(i) => {
                                let look = ["light", "dark", "system"][*i];
                                self.post(json!({"t": "readerLook", "look": look}));
                            }
                            Part::SiteCopy | Part::SiteBlock => {
                                let part = pressed.clone();
                                self.site_click(&part)
                            }
                            Part::BmBox | Part::BmX | Part::BmNewFolder | Part::BmFolderPick | Part::BmRemove | Part::BmDone => {
                                let part = pressed.clone();
                                self.bm_click(&part, keys)
                            }
                            Part::PwKeep => self.post(json!({"t": "pwKeep"})),
                            Part::PwDrop => self.post(json!({"t": "pwDrop"})),
                            Part::PwNever => self.post(json!({"t": "pwNever"})),
                            Part::PwX => self.post(json!({"t": "pwFillAway"})),
                            Part::PwAcct(i) => {
                                let a = self.s["pwFill"]["accounts"][*i].clone();
                                self.post(json!({"t": "pwFillGo", "account": a}));
                            }
                            Part::Pref(v) => {
                                let v = v.clone();
                                self.pref_do(&v)
                            }
                            Part::Addons(v) => {
                                let v = v.clone();
                                self.addons_do(&v)
                            }
                            // Settings' window's doors (settings.js's `win`).
                            Part::Min | Part::Max | Part::Close if self.window_page || self.band.is_some() => {
                                let a = match pressed {
                                    Part::Min => "min",
                                    Part::Max => "max",
                                    _ => "close",
                                };
                                if self.band.is_some() {
                                    // A pop-up's band (popup.js's `win`).
                                    self.post(json!({"t": "win", "a": a}));
                                } else {
                                    self.post(json!({"t": "prefsPage", "m": {"t": "win", "a": a}}));
                                }
                            }
                            Part::PeekRow(i) => {
                                let i = *i;
                                self.peek_click(i)
                            }
                            Part::SpreadHead(_) | Part::SpreadBox => {
                                let part = pressed.clone();
                                self.spread_click(&part)
                            }
                            Part::VeilX | Part::VeilRestore(_) | Part::VeilPick | Part::VeilAll => {
                                let part = pressed.clone();
                                self.veil_click(&part)
                            }
                            Part::SpIcon(_) | Part::SpColour(_) | Part::SpLook(_) | Part::SpSwatch(_) | Part::SpDir | Part::SpGrain | Part::SpStrength(_) | Part::SpDlPick | Part::SpDlClear | Part::SpShares | Part::SpCancel | Part::SpDone => {
                                let part = pressed.clone();
                                self.space_click(&part)
                            }
                            _ => out.extend(self.click(&pressed, keys)),
                        }
                    }
                }
            }
            Mouse::Down(Button::Middle) | Mouse::Double(Button::Middle) => self.middle = at.clone(),
            Mouse::Up(Button::Middle) => {
                let tab = |p: &Option<Part>| match p {
                    Some(Part::Tab(id) | Part::TabX(id) | Part::PinRow(id)) => Some(*id),
                    _ => None,
                };
                if let (Some(Part::BmRow(a)), Some(Part::BmRow(b))) = (&self.middle, &at) {
                    if a == b {
                        let a = *a;
                        self.middle = None;
                        self.bm_middle(a);
                    }
                }
                if let (Some(a), Some(b)) = (tab(&self.middle.take()), tab(&at)) {
                    if a == b {
                        out.push(json!({"t": "close", "id": a}));
                    }
                }
            }
            Mouse::Up(Button::Right) => {
                if let Some(part) = at.as_ref() {
                    self.context_menu(part, x, y);
                }
                self.dirty = true;
                out.append(&mut self.outbox);
                return out;
            }
            Mouse::Wheel(d) | Mouse::HWheel(d) => {
                let by = -(d as f32) / 120.0 * 100.0;
                // A long menu (Settings' fonts) scrolls under the pointer.
                let over_menu = matches!(self.part_at(x, y), Some(Part::Menu(_) | Part::MenuBox));
                if let Some(menu) = self.menu.as_mut() {
                    if over_menu {
                        if matches!(m, Mouse::Wheel(_)) {
                            menu.wheel(by);
                            self.hover = None;
                            self.dirty = true;
                        }
                        return out;
                    }
                }
                if matches!(self.part_at(x, y), Some(Part::AddonsPage | Part::Addons(_) | Part::Edit(field::Which::Addons))) {
                    if matches!(m, Mouse::Wheel(_)) {
                        if let Some(a) = self.addons.as_mut() {
                            a.wheel(by);
                            self.dirty = true;
                        }
                    }
                    return out;
                }
                if matches!(self.part_at(x, y), Some(Part::PrefPage | Part::Pref(_) | Part::PrefSlider | Part::Edit(field::Which::Pref(_)))) {
                    if matches!(m, Mouse::Wheel(_)) {
                        self.pref_wheel(by);
                    }
                    return out;
                }
                let over_card = self.space_card.is_some() && self.part_at(x, y).is_some_and(|p| matches!(p, Part::SpCard | Part::SpIcon(_) | Part::SpColour(_) | Part::SpLook(_) | Part::SpSwatch(_) | Part::SpDir | Part::SpGrain | Part::SpStrength(_) | Part::SpDlPick | Part::SpDlClear | Part::SpShares | Part::SpCancel | Part::SpDone | Part::Edit(field::Which::Space)));
                let here = self.part_at(x, y);
                if matches!(here, Some(Part::BmList | Part::BmRow(_))) {
                    if matches!(m, Mouse::Wheel(_)) {
                        self.bm_wheel(by);
                    }
                    out.append(&mut self.outbox);
                    return out;
                }
                if here.as_ref().is_some_and(cards::is_spread) {
                    self.spread_wheel(here.as_ref(), by, matches!(m, Mouse::HWheel(_)));
                    self.dirty = true;
                    out.append(&mut self.outbox);
                    return out;
                }
                let over_veils = self.part_at(x, y).is_some_and(|p| matches!(p, Part::VeilRows | Part::VeilRow(_) | Part::VeilRestore(_)));
                if over_card {
                    if matches!(m, Mouse::Wheel(_)) {
                        self.space_wheel(by);
                    }
                } else if over_veils {
                    if matches!(m, Mouse::Wheel(_)) {
                        self.veil_wheel(by);
                    }
                } else if let Some((r, _)) = self.out.list.filter(|(r, _)| r.contains(x, y)) {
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
        out.append(&mut self.outbox);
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
