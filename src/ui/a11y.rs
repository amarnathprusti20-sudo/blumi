//! UI Automation for what blumi draws, so Narrator, Voice Access and the
//! keyboard work as they did on the web page. Every control drawn is a hit;
//! each one with a role becomes an element, named as the page named it
//! (its `title`, or the text it shows). Its tree is flat under the window.
//! Tab and Shift+Tab move a focus ring over them; Enter and Space press.

#![allow(non_upper_case_globals)] // Windows' UIA constants, matched on

use std::{cell::RefCell, rc::Rc};

use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        System::{
            Com::SAFEARRAY,
            Ole::{SafeArrayCreateVector, SafeArrayPutElement},
            Variant::{VARENUM, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_BOOL, VT_BSTR, VT_I4},
        },
        UI::{Accessibility::*, WindowsAndMessaging::GetClientRect},
    },
    core::{BOOL, BSTR, Error, IUnknown, IUnknownImpl, Interface, PCWSTR, Result, implement},
};

use super::{Part, field::Which, paint::R};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Button,
    /// A switch or a check box: its state is `on`.
    Toggle,
    /// One of a segmented control's choices: picked is `on`.
    Radio,
    /// A tab's row: the tab on screen is `on`.
    Tab,
    Edit,
    MenuItem,
    ListItem,
    Link,
    Slider,
    /// A `<select>`: its value is what it shows.
    Combo,
}

/// What a hit is, when its drawing says more than its part does.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Access {
    pub role: Option<Role>,
    pub name: Option<String>,
    pub on: Option<bool>,
    /// Not for the pointer (a dimmed button): UI Automation only.
    pub dead: bool,
}

impl Access {
    pub fn new(role: Role, name: impl Into<String>) -> Option<Self> {
        let name: String = name.into();
        Some(Access { role: Some(role), name: (!name.is_empty()).then_some(name), on: None, dead: false })
    }
    pub fn toggle(on: bool, name: impl Into<String>) -> Option<Self> {
        Self::new(Role::Toggle, name).map(|a| Access { on: Some(on), ..a })
    }
    pub fn radio(on: bool, name: impl Into<String>) -> Option<Self> {
        Self::new(Role::Radio, name).map(|a| Access { on: Some(on), ..a })
    }
}

/// One element: a control on screen.
#[derive(Clone, Debug)]
pub struct Item {
    pub part: Part,
    /// In CSS pixels from the window's corner.
    pub r: R,
    pub name: String,
    pub role: Role,
    pub on: Option<bool>,
    pub value: Option<String>,
    pub keys: String,
}

/// The ring around the part the keyboard is on (the page's default
/// `:focus-visible` outline), drawn over the rest.
pub fn ring(p: &mut super::paint::Painter<Part>, hits: &[super::paint::Hit<Part>], kb: Option<&Part>, dark: bool) {
    let Some(k) = kb else { return };
    let Some(h) = hits.iter().rev().find(|h| h.key == *k) else { return };
    let c = if dark { super::theme::Rgba::hex(0xFFFFFF) } else { super::theme::Rgba::hex(0x101010) };
    let (dx, dy) = (p.dx, p.dy);
    p.dx = 0.0;
    p.dy = 0.0;
    p.outline(h.r.inset(-2.0), 6.0, c, 2.0);
    p.dx = dx;
    p.dy = dy;
}

/// A control on Settings' or Find Extensions' page (they scroll).
fn in_page(p: &Part) -> bool {
    matches!(p, Part::Pref(_) | Part::PrefSlider | Part::Edit(Which::Pref(_)) | Part::Addons(_) | Part::Edit(Which::Addons))
}

/// What a press on the ring's part does: a click at its middle.
fn middle(r: R, scale: f32) -> POINT {
    POINT { x: ((r.x + r.w / 2.0) * scale).round() as i32, y: ((r.y + r.h / 2.0) * scale).round() as i32 }
}

impl super::Native {
    /// The role and name a part has without its drawing saying (the
    /// page's `title`s), or None for what isn't a control.
    fn describe(&self, part: &Part) -> Option<(Role, Option<String>)> {
        use Role::*;
        let s = &self.s;
        let named = |r: Role, n: &str| Some((r, Some(n.to_string())));
        let tab_title = |id: u64| -> Option<String> {
            s["tabs"].as_array()?.iter().find(|t| t["id"].as_u64() == Some(id)).map(|t| {
                let title = t["title"].as_str().unwrap_or("");
                if title.is_empty() { t["url"].as_str().unwrap_or("").to_string() } else { title.to_string() }
            })
        };
        let find = |list: &str, id: &serde_json::Value, key: &str| -> Option<String> {
            s[list].as_array()?.iter().find(|x| x["id"] == *id).and_then(|x| x[key].as_str()).map(str::to_string)
        };
        match part {
            Part::Back => named(Button, "Back"),
            Part::Forward => named(Button, "Forward"),
            Part::Reload => {
                let loading = super::active(s).is_some_and(|t| super::on(&t["loading"]));
                named(Button, if loading { "Stop" } else { "Reload" })
            }
            Part::More => named(Button, "More"),
            Part::Ext(k) => {
                let name = s["extensions"].as_array().and_then(|a| a.iter().find(|x| x["key"].as_str() == Some(k))).and_then(|x| x["name"].as_str()).unwrap_or("");
                Some((Button, Some(name.to_string())))
            }
            Part::Min => named(Button, "Minimise"),
            Part::Max => named(Button, if super::on(&s["maximized"]) { "Restore" } else { "Maximise" }),
            Part::Close => named(Button, "Close"),
            Part::Tab(id) | Part::PinRow(id) | Part::Square(id) => Some((Tab, tab_title(*id))),
            Part::SpreadRow(id, _) => Some((ListItem, tab_title(*id))),
            Part::TabX(_) => named(Button, "Close Tab"),
            Part::NewTab | Part::Add => named(Button, "New tab"),
            Part::Folder(id) => Some((Button, find("folders", id, "name"))),
            Part::Post(link) => Some((Link, Some(link.clone()))),
            Part::Head(id) => Some((Button, find("groups", id, "name"))),
            Part::Space(id) => {
                let list = s["spaces"].as_array();
                let i = list.and_then(|a| a.iter().position(|x| x["id"] == *id)).unwrap_or(99);
                let name = find("spaces", id, "name").unwrap_or_default();
                Some((Button, Some(if i < 9 { format!("{name}  (Alt+{})", i + 1) } else { name })))
            }
            Part::SpaceNew => named(Button, "New Space"),
            Part::Spread => named(Button, "Every space side by side"),
            Part::Profile => {
                let here = s["profiles"].as_array().and_then(|a| a.iter().find(|p| p["id"].as_str().map(str::to_uppercase) == s["profile"].as_str().map(str::to_uppercase)));
                Some((Button, Some(format!("{} \u{2014} switch profile", here.and_then(|p| p["name"].as_str()).unwrap_or("")))))
            }
            Part::SpaceDoor | Part::Line | Part::Sugg(_) => Some((if matches!(part, Part::Sugg(_)) { ListItem } else { Button }, None)),
            Part::Edit(w) => Some((Edit, match w {
                Which::Field | Which::Blank => Some("Address".into()),
                Which::Space | Which::BmName => Some("Name".into()),
                Which::BmSearch => Some("Search bookmarks".into()),
                _ => None,
            })),
            Part::Menu(i) => Some((MenuItem, self.menu.as_ref().and_then(|m| m.items.get(*i)).and_then(|o| o.as_ref()).map(|it| it.label.trim().to_string()))),
            Part::Pref(_) | Part::Addons(_) => Some((Button, None)),
            Part::PrefSlider => named(Slider, "Column width"),
            Part::AskCancel => named(Button, "Cancel"),
            Part::AskDone | Part::SpDone | Part::SpCancel | Part::SpDlPick | Part::SpDlClear | Part::SpShares | Part::SpGrain => Some((Button, None)),
            Part::SiteCopy => named(Button, "Copy Address"),
            Part::SiteBlock => Some((Toggle, None)),
            Part::ChipOpen => named(Button, "Open"),
            Part::ChipX => named(Button, "Dismiss"),
            Part::Look(i) => Some((Radio, ["Light", "Dark", "As the window is"].get(*i).map(|n| n.to_string()))),
            Part::SpIcon(i) => Some((Radio, s["icons"][*i][1].as_str().map(str::to_string))),
            Part::SpColour(k) => Some((Radio, s["colours"][*k].as_str().map(str::to_string))),
            Part::SpLook(0) => named(Radio, "None"),
            Part::SpLook(i) => Some((Radio, super::cards::presets().get(i - 1).map(|p| p.0.to_string()))),
            Part::SpSwatch(i) => Some((Button, super::cards::swatches().get(*i).map(|p| p.0.to_string()))),
            Part::SpDir | Part::BmFolderPick => Some((Combo, None)),
            Part::SpStrength(_) => Some((Radio, None)),
            Part::VeilX | Part::BmX => named(Button, "Close"),
            Part::VeilRestore(_) | Part::VeilPick | Part::VeilAll | Part::BmNewFolder | Part::BmRemove | Part::BmDone => Some((Button, None)),
            Part::VeilRow(_) | Part::BmRow(_) | Part::PeekRow(_) => Some((ListItem, None)),
            Part::SpreadHead(_) => Some((Button, None)),
            Part::PwKeep | Part::PwDrop | Part::PwNever | Part::PwAcct(_) => Some((Button, None)),
            Part::PwX => named(Button, "Not now"),
            _ => None,
        }
    }

    /// The elements on screen, in the order they were drawn.
    pub fn a11y_items(&self) -> Rc<Vec<Item>> {
        if let Some(v) = self.a11y.borrow().as_ref() {
            return v.clone();
        }
        let mut items: Vec<Item> = Vec::new();
        for h in &self.hits {
            if items.iter().any(|i| i.part == h.key) {
                continue;
            }
            let base = self.describe(&h.key);
            let role = match (h.a.as_ref().and_then(|a| a.role), &base) {
                (Some(r), _) => r,
                (None, Some((r, _))) => *r,
                (None, None) => continue,
            };
            let shown = || {
                let mut out: Vec<&str> = Vec::new();
                for (r, t) in &self.texts {
                    let (cx, cy) = (r.x + r.w.min(h.r.w) / 2.0, r.y + r.h / 2.0);
                    if h.r.contains(cx.min(h.r.right() - 0.5).max(h.r.x + 0.5), cy) && r.x >= h.r.x - 1.0 && r.x < h.r.right() && !out.contains(&t.as_str()) {
                        out.push(t.trim());
                    }
                }
                out.join(" ")
            };
            let name = h.a.as_ref().and_then(|a| a.name.clone()).or_else(|| base.as_ref().and_then(|b| b.1.clone()).filter(|n| !n.is_empty())).unwrap_or_else(shown);
            let mut on = h.a.as_ref().and_then(|a| a.on);
            if on.is_none() && role == Role::Tab {
                on = match h.key {
                    Part::Tab(id) | Part::PinRow(id) | Part::Square(id) => Some(self.s["active"].as_u64() == Some(id)),
                    _ => None,
                };
            }
            let value = match &h.key {
                Part::Edit(w) => self.edit_of(*w).map(|e| e.text()),
                Part::Line => super::active(&self.s).and_then(|t| t["url"].as_str()).map(str::to_string),
                _ if role == Role::Combo => Some(shown()),
                _ => None,
            };
            let keys = match &h.key {
                Part::Menu(i) => self.menu.as_ref().and_then(|m| m.items.get(*i)).and_then(|o| o.as_ref()).map(|it| it.keys.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            if name.is_empty() && role != Role::Edit {
                continue;
            }
            items.push(Item { part: h.key.clone(), r: h.r, name, role, on, value, keys });
        }
        let v = Rc::new(items);
        *self.a11y.borrow_mut() = Some(v.clone());
        v
    }

    /// The part the keyboard is on: the ring's, or a text box's.
    pub fn a11y_focus(&self) -> Option<Part> {
        self.kb.clone().or_else(|| self.focus.filter(|_| self.win_focus).map(Part::Edit))
    }

    /// A press on `part`, as a click at its middle; what the interface says
    /// goes to the outbox.
    pub fn a11y_press(&mut self, part: &Part, keep_ring: bool) -> bool {
        let Some(item) = self.a11y_items().iter().find(|i| i.part == *part).cloned() else { return false };
        let at = middle(item.r, self.scale);
        let kb = if keep_ring { self.kb.clone() } else { None };
        use crate::engine::{Button, Mouse};
        for m in [Mouse::Move, Mouse::Down(Button::Left), Mouse::Up(Button::Left)] {
            for v in self.mouse(m, at, self.scale, 0) {
                self.post(v);
            }
        }
        // A press from the keyboard keeps its ring (a click would drop it).
        if kb.is_some() && !matches!(part, Part::Edit(_)) {
            self.kb = kb;
        }
        self.dirty = true;
        true
    }

    /// Tab or Shift+Tab: the ring to the next control (a text box takes
    /// the keyboard as it gets there). At a page's edge the page scrolls
    /// first, as the web page brought the next control into view.
    pub fn tab_step(&mut self, back: bool) {
        let items = self.a11y_items();
        if items.is_empty() {
            return;
        }
        let here = self.a11y_focus().and_then(|f| items.iter().position(|i| i.part == f));
        let n = items.len();
        let next = match (here, back) {
            (None, false) => 0,
            (None, true) => n - 1,
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
        };
        if let Some(i) = here.filter(|i| in_page(&items[*i].part)) {
            let leaves = !in_page(&items[next].part) || (next > i) == back;
            if leaves {
                if let Some(by) = self.page_scroll(&items[i].part, back) {
                    self.tab_after = Some((back, items[i].part.clone(), items[i].r.y - by));
                    self.dirty = true;
                    return;
                }
            }
        }
        let part = items[next].part.clone();
        self.ring_to(part);
    }

    fn ring_to(&mut self, part: Part) {
        if self.focus.is_some() {
            self.focus_edit(None);
        }
        if let Part::Edit(_) = part {
            self.kb = None;
            self.a11y_press(&part, false);
        } else {
            self.kb = Some(part);
        }
        self.a11y_moved = true;
        self.dirty = true;
    }

    /// The page `part` is on, scrolled about a screen that way: how far it
    /// went, or None at its end.
    fn page_scroll(&mut self, part: &Part, back: bool) -> Option<f32> {
        let step = |scroll: &mut f32, room: f32, h: f32| {
            let before = *scroll;
            let by = (h - 80.0).max(40.0) * if back { -1.0 } else { 1.0 };
            *scroll = (*scroll + by).clamp(0.0, (room - h).max(0.0));
            (*scroll - before).abs() > 0.5
        };
        let (before, after) = match part {
            Part::Addons(_) | Part::Edit(Which::Addons) => {
                let a = self.addons.as_mut()?;
                let (room, r) = a.room.get();
                let b = a.scroll;
                step(&mut a.scroll, room, r.h).then_some((b, a.scroll))?
            }
            _ => {
                let pp = self.prefs.as_mut()?;
                let (room, r) = pp.room.get();
                let b = pp.scroll;
                step(&mut pp.scroll, room, r.h).then_some((b, pp.scroll))?
            }
        };
        Some(after - before)
    }

    /// After a page scrolled for Tab: the ring to the control after the
    /// one it was on (by where that one is now).
    pub(super) fn tab_scrolled(&mut self) {
        let Some((back, _, y)) = self.tab_after.take() else { return };
        let items = self.a11y_items();
        let pick = if back {
            items.iter().filter(|i| in_page(&i.part) && i.r.y < y - 0.5).last()
        } else {
            items.iter().find(|i| in_page(&i.part) && i.r.y > y + 0.5)
        };
        if let Some(p) = pick.map(|i| i.part.clone()) {
            self.ring_to(p);
        }
    }

    /// After drawing: tell UI Automation when the keyboard moved.
    pub fn a11y_after(&mut self) {
        if std::mem::take(&mut self.a11y_moved) && unsafe { UiaClientsAreListening() }.as_bool() {
            if let Some(f) = self.a11y_focus() {
                let el: IRawElementProviderSimple = Element { hwnd: self.hwnd.0 as isize, part: f }.into();
                let _ = unsafe { UiaRaiseAutomationEvent(&el, UIA_AutomationFocusChangedEventId) };
            }
        }
    }
}

// ---- the COM side

/// What the window's elements need from blumi, on its own thread.
fn with_ui<T>(hwnd: isize, f: impl FnOnce(&mut super::Native) -> T) -> Result<T> {
    crate::window::with_ui(hwnd, f).ok_or_else(gone)
}

fn gone() -> Error {
    Error::from_hresult(windows::core::HRESULT(0x80040201u32 as i32)) // UIA_E_ELEMENTNOTAVAILABLE
}

/// No element that way (a null out-pointer, S_OK).
fn none() -> Error {
    Error::empty()
}

fn var_str(s: &str) -> VARIANT {
    var(VT_BSTR, VARIANT_0_0_0 { bstrVal: std::mem::ManuallyDrop::new(BSTR::from(s)) })
}
fn var_i4(v: i32) -> VARIANT {
    var(VT_I4, VARIANT_0_0_0 { lVal: v })
}
fn var_bool(v: bool) -> VARIANT {
    var(VT_BOOL, VARIANT_0_0_0 { boolVal: windows::Win32::Foundation::VARIANT_BOOL(if v { -1 } else { 0 }) })
}
fn var(vt: VARENUM, a: VARIANT_0_0_0) -> VARIANT {
    VARIANT { Anonymous: VARIANT_0 { Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 { vt, wReserved1: 0, wReserved2: 0, wReserved3: 0, Anonymous: a }) } }
}

fn screen(hwnd: isize, r: R, scale: f32) -> UiaRect {
    let mut o = POINT::default();
    unsafe {
        let _ = ClientToScreen(HWND(hwnd as *mut _), &mut o);
    }
    UiaRect { left: o.x as f64 + (r.x * scale) as f64, top: o.y as f64 + (r.y * scale) as f64, width: (r.w * scale) as f64, height: (r.h * scale) as f64 }
}

fn part_id(p: &Part) -> i32 {
    // FNV-1a of how the part prints: the same control keeps its id.
    let mut h: u32 = 0x811C9DC5;
    for b in format!("{p:?}").bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    (h & 0x7FFF_FFFF) as i32
}

/// The window's own element: the root of blumi's controls.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot, Agile = false)]
pub struct Root {
    pub hwnd: isize,
}

/// One control.
#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IValueProvider, ISelectionItemProvider, IRangeValueProvider, Agile = false)]
pub struct Element {
    pub hwnd: isize,
    pub part: Part,
}

fn element(hwnd: isize, part: Part) -> IRawElementProviderFragment {
    Element { hwnd, part }.into()
}

fn root(hwnd: isize) -> IRawElementProviderFragmentRoot {
    Root { hwnd }.into()
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(none())
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_ControlTypePropertyId => var_i4(UIA_PaneControlTypeId.0),
            UIA_FrameworkIdPropertyId => var_str("blumi"),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(HWND(self.hwnd as *mut _)) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let items = with_ui(self.hwnd, |n| n.a11y_items())?;
        let pick = match d {
            NavigateDirection_FirstChild => items.first(),
            NavigateDirection_LastChild => items.last(),
            _ => None,
        };
        pick.map(|i| element(self.hwnd, i.part.clone())).ok_or_else(none)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(root(self.hwnd))
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut o = POINT::default();
        unsafe {
            let _ = ClientToScreen(HWND(self.hwnd as *mut _), &mut o);
        }
        let hit = with_ui(self.hwnd, |n| {
            let (cx, cy) = ((x as f32 - o.x as f32) / n.scale, (y as f32 - o.y as f32) / n.scale);
            let items = n.a11y_items();
            n.hits.iter().rev().find(|h| h.r.contains(cx, cy) && items.iter().any(|i| i.part == h.key)).map(|h| h.key.clone())
        })?;
        Ok(match hit {
            Some(p) => element(self.hwnd, p),
            None => self.to_interface(),
        })
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let f = with_ui(self.hwnd, |n| {
            let items = n.a11y_items();
            n.a11y_focus().filter(|f| items.iter().any(|i| i.part == *f))
        })?;
        f.map(|p| element(self.hwnd, p)).ok_or_else(none)
    }
}

impl Element_Impl {
    fn item(&self) -> Result<Item> {
        let part = &self.part;
        with_ui(self.hwnd, |n| n.a11y_items().iter().find(|i| i.part == *part).cloned())?.ok_or_else(gone)
    }
    fn press(&self) -> Result<()> {
        let (hwnd, part) = (self.hwnd, self.part.clone());
        crate::window::a11y_press(hwnd, &part).then_some(()).ok_or_else(gone)
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let it = self.item()?;
        let fits = match id {
            UIA_InvokePatternId => !matches!(it.role, Role::Toggle | Role::Edit | Role::Slider | Role::Radio | Role::Tab),
            UIA_TogglePatternId => it.role == Role::Toggle,
            UIA_ValuePatternId => matches!(it.role, Role::Edit | Role::Combo) || it.part == Part::Line,
            UIA_SelectionItemPatternId => matches!(it.role, Role::Radio | Role::Tab),
            UIA_RangeValuePatternId => it.part == Part::PrefSlider,
            _ => false,
        };
        if fits { Ok(self.to_interface()) } else { Err(none()) }
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let it = self.item()?;
        let focused = with_ui(self.hwnd, |n| n.a11y_focus() == Some(self.part.clone()))?;
        Ok(match id {
            UIA_NamePropertyId => var_str(&it.name),
            UIA_ControlTypePropertyId => var_i4(
                match it.role {
                    Role::Button => UIA_ButtonControlTypeId,
                    Role::Toggle => UIA_CheckBoxControlTypeId,
                    Role::Radio => UIA_RadioButtonControlTypeId,
                    Role::Tab => UIA_TabItemControlTypeId,
                    Role::Edit => UIA_EditControlTypeId,
                    Role::MenuItem => UIA_MenuItemControlTypeId,
                    Role::ListItem => UIA_ListItemControlTypeId,
                    Role::Link => UIA_HyperlinkControlTypeId,
                    Role::Slider => UIA_SliderControlTypeId,
                    Role::Combo => UIA_ComboBoxControlTypeId,
                }
                .0,
            ),
            UIA_AutomationIdPropertyId => var_str(&format!("{:x}", part_id(&self.part))),
            UIA_FrameworkIdPropertyId => var_str("blumi"),
            UIA_IsKeyboardFocusablePropertyId => var_bool(true),
            UIA_HasKeyboardFocusPropertyId => var_bool(focused),
            UIA_IsEnabledPropertyId => var_bool(true),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => var_bool(true),
            UIA_AcceleratorKeyPropertyId if !it.keys.is_empty() => var_str(&it.keys),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(none())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if d == NavigateDirection_Parent {
            return Ok(root(self.hwnd).cast()?);
        }
        let items = with_ui(self.hwnd, |n| n.a11y_items())?;
        let Some(i) = items.iter().position(|x| x.part == self.part) else { return Err(gone()) };
        let pick = match d {
            NavigateDirection_NextSibling => items.get(i + 1),
            NavigateDirection_PreviousSibling => i.checked_sub(1).and_then(|j| items.get(j)),
            _ => None,
        };
        pick.map(|x| element(self.hwnd, x.part.clone())).ok_or_else(none)
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let a = SafeArrayCreateVector(VT_I4, 0, 2);
            if a.is_null() {
                return Err(Error::from_hresult(windows::Win32::Foundation::E_OUTOFMEMORY));
            }
            for (k, v) in [(0i32, UiaAppendRuntimeId as i32), (1, part_id(&self.part))] {
                SafeArrayPutElement(a, &k, &v as *const i32 as *const _)?;
            }
            Ok(a)
        }
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let it = self.item()?;
        let scale = with_ui(self.hwnd, |n| n.scale)?;
        // Clipped to the window, as what's off it isn't on screen.
        let mut c = RECT::default();
        unsafe {
            let _ = GetClientRect(HWND(self.hwnd as *mut _), &mut c);
        }
        let win = R::new(0.0, 0.0, c.right as f32 / scale, c.bottom as f32 / scale);
        Ok(screen(self.hwnd, it.r.clip(&win), scale))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        let part = self.part.clone();
        let edit = matches!(part, Part::Edit(_));
        if edit {
            return self.press();
        }
        with_ui(self.hwnd, |n| {
            n.kb = Some(part);
            n.a11y_moved = true;
            n.dirty = true;
        })?;
        crate::window::a11y_settle(self.hwnd);
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(root(self.hwnd))
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.item()?.on == Some(true) { ToggleState_On } else { ToggleState_Off })
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, val: &PCWSTR) -> Result<()> {
        let Part::Edit(w) = self.part else { return Err(Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED)) };
        let text = unsafe { val.to_string() }.unwrap_or_default();
        self.press()?;
        crate::window::a11y_type(self.hwnd, w, &text);
        Ok(())
    }
    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(self.item()?.value.unwrap_or_default()))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(BOOL::from(!matches!(self.part, Part::Edit(_))))
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.press()
    }
    fn AddToSelection(&self) -> Result<()> {
        self.press()
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Err(Error::from_hresult(windows::Win32::Foundation::E_NOTIMPL))
    }
    fn IsSelected(&self) -> Result<BOOL> {
        Ok(BOOL::from(self.item()?.on == Some(true)))
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Ok(root(self.hwnd).cast()?)
    }
}

/// The column width slider (Settings' range input: 120 to 440).
impl IRangeValueProvider_Impl for Element_Impl {
    fn SetValue(&self, val: f64) -> Result<()> {
        if !(120.0..=440.0).contains(&val) {
            return Err(Error::from_hresult(windows::Win32::Foundation::E_INVALIDARG));
        }
        with_ui(self.hwnd, |n| {
            if let Some(p) = n.prefs.as_mut() {
                p.set_width(val as f32);
            }
            n.prefs_flush();
            n.dirty = true;
        })?;
        crate::window::a11y_settle(self.hwnd);
        Ok(())
    }
    fn Value(&self) -> Result<f64> {
        with_ui(self.hwnd, |n| n.prefs.as_ref().map(|p| p.width() as f64))?.ok_or_else(gone)
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(BOOL::from(false))
    }
    fn Maximum(&self) -> Result<f64> {
        Ok(440.0)
    }
    fn Minimum(&self) -> Result<f64> {
        Ok(120.0)
    }
    fn LargeChange(&self) -> Result<f64> {
        Ok(32.0)
    }
    fn SmallChange(&self) -> Result<f64> {
        Ok(1.0)
    }
}

/// WM_GETOBJECT for the window: its root element.
pub fn answer(hwnd: HWND, w: windows::Win32::Foundation::WPARAM, l: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    let el: IRawElementProviderSimple = Root { hwnd: hwnd.0 as isize }.into();
    unsafe { UiaReturnRawElementProvider(hwnd, w, l, &el) }
}

/// A cache of the elements, emptied by each drawing.
pub type Cache = RefCell<Option<Rc<Vec<Item>>>>;

impl super::Native {
    /// UI Automation set a text box's value: typed in, as if by the keys.
    pub fn a11y_type(&mut self, w: Which, text: &str) {
        use windows::Win32::{Foundation::{LPARAM, WPARAM}, UI::WindowsAndMessaging::WM_CHAR};
        let Some(e) = self.edit_of(w) else { return };
        e.set_text("");
        if self.focus == Some(w) && self.win_focus {
            for u in text.encode_utf16() {
                let _ = self.key(WM_CHAR, WPARAM(u as usize), LPARAM(1));
            }
        } else {
            e.set_text(text);
        }
        self.dirty = true;
    }
}
