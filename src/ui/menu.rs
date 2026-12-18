//! Menus (Milestone 8, piece 4): showMenu and hideMenu of `ui/app.js`, and
//! every menu built on them (tabMenu, pinMenu, folderPicker, folderMenu,
//! groupPicker, groupMenu, the column's, spaceMenu, the space door's, the
//! profile badge's, the reload, More and extension doors', gotRewind), with
//! askText's card. The rows post the messages the page posted.

use std::time::Instant;

use serde_json::{Value, json};

use super::{Native, Part, active, field::Which, on};
use super::edit::Edit;
use super::paint::R;
use super::text::Style;

/// `#menu`'s measures (app.css): min-width 220 (border-box), padding 5,
/// border 1; `.mi` 6/10 padding, 13 px text (27.6 tall), max-width 380;
/// `.sep` 1 px with 4/6 margins.
pub const MIN_WIDTH: f32 = 220.0;
pub const PAD: f32 = 5.0;
pub const ROW: f32 = 27.6;
pub const SEP: f32 = 9.0;
const MAX_ROW: f32 = 380.0;

/// What a row does once clicked (the menu has gone by then).
#[derive(Clone, Debug)]
pub enum Act {
    Post(Value),
    /// Posted with `how` from Ctrl and Shift at the click (rewindGo).
    PostHow(Value),
    Rename(u64),
    /// Another menu at the same point (`setTimeout(() => showMenu(x, y, …))`).
    Menu(Vec<Option<Item>>),
    /// askText's card.
    Ask(Ask),
    /// The space card's direction box: this angle.
    SpaceDir(i64),
    /// The space card for a space (None: a new one), or its question
    /// before deleting.
    SpaceCard(Option<Value>, bool),
    /// The line at the bottom (an extension with no button page).
    Notice(String),
    /// Text to the clipboard (a bookmark's address).
    Copy(String),
    /// A choice in Settings (its <select>s).
    Pref(Value),
}

/// A row's icon (`.mi-icon`): an image, or the globe when there's none.
#[derive(Clone, Debug)]
pub enum Icon {
    Globe,
    Image(String),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub act: Act,
    pub on: bool,
    pub icon: Option<Icon>,
    pub keys: String,
    /// Drawn in this font (Settings' Font list shows each in itself).
    pub font: Option<&'static str>,
}

impl Item {
    pub fn new(label: impl Into<String>, act: Act, on: bool) -> Self {
        Item { label: label.into(), act, on, icon: None, keys: String::new(), font: None }
    }
    pub fn post(label: impl Into<String>, v: Value, on: bool) -> Self {
        Item::new(label, Act::Post(v), on)
    }
    pub fn keys(self, keys: &str) -> Self {
        Item { keys: keys.into(), ..self }
    }
    pub fn icon(self, icon: Icon) -> Self {
        Item { icon: Some(icon), ..self }
    }
}

pub type Items = Vec<Option<Item>>;

pub struct Menu {
    /// Where showMenu was asked to put it; a second menu goes here too.
    pub anchor: (f32, f32),
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub items: Items,
    pub born: Instant,
    /// Taller than the window allows: how far it is scrolled, and the most
    /// it shows (a long list, like Settings' fonts).
    pub scroll: f32,
    pub max_h: f32,
}

impl Menu {
    pub fn height(items: &[Option<Item>]) -> f32 {
        2.0 * PAD + 2.0 + items.iter().map(|i| if i.is_some() { ROW } else { SEP }).sum::<f32>()
    }

    pub fn rect(&self) -> R {
        R::new(self.x, self.y, self.w, Self::height(&self.items).min(self.max_h))
    }

    /// Scrolled by `by`, inside what it holds.
    pub fn wheel(&mut self, by: f32) {
        let most = (Self::height(&self.items) - self.rect().h).max(0.0);
        self.scroll = (self.scroll + by).clamp(0.0, most);
    }

    /// The row `i`'s box inside the menu.
    pub fn row(&self, i: usize) -> R {
        let r = self.rect();
        let y = r.y + 1.0 + PAD - self.scroll + self.items[..i].iter().map(|i| if i.is_some() { ROW } else { SEP }).sum::<f32>();
        R::new(r.x + 1.0 + PAD, y, r.w - 2.0 - 2.0 * PAD, if self.items[i].is_some() { ROW } else { SEP })
    }

    pub fn animating(&self) -> bool {
        super::anim::motion_on() && self.born.elapsed().as_millis() < 120
    }
}

/// What askText's Done posts, with the text typed (and the feed's address).
#[derive(Clone, Debug)]
pub enum Done {
    GroupNew(u64),
    FolderNew(Option<Value>),
    LiveFolder,
    FolderRename(Value),
    GroupRename(Value),
    /// Bookmarks: a name, an address, a new folder (inside one), and a new
    /// folder for the card's bookmark to go in.
    BmTitle(String),
    BmUrl(String),
    BmFolder(Option<String>),
    BmFolderCard(String),
}

impl Done {
    fn message(&self, name: String, feed: Option<String>) -> Value {
        match self {
            Done::GroupNew(id) => json!({"t": "groupNew", "id": id, "name": name}),
            Done::FolderNew(None) => json!({"t": "folderNew", "name": name}),
            Done::FolderNew(Some(parent)) => json!({"t": "folderNew", "name": name, "parent": parent}),
            Done::LiveFolder => json!({"t": "folderNew", "name": name, "feed": feed.unwrap_or_default()}),
            Done::FolderRename(id) => json!({"t": "folderEdit", "id": id, "name": name}),
            Done::GroupRename(id) => json!({"t": "groupEdit", "group": id, "name": name}),
            Done::BmTitle(id) => json!({"t": "bmEdit", "id": id, "title": name}),
            Done::BmUrl(id) => json!({"t": "bmEdit", "id": id, "url": name}),
            Done::BmFolder(None) => json!({"t": "bmFolder", "name": name}),
            Done::BmFolder(Some(into)) => json!({"t": "bmFolder", "name": name, "into": into}),
            Done::BmFolderCard(id) => json!({"t": "bmFolder", "name": name, "card": id}),
        }
    }
}

/// askText's question: the card's title, the box's placeholder and first
/// text, the second box's placeholder (a live folder's feed).
#[derive(Clone, Debug)]
pub struct Ask {
    pub title: String,
    pub placeholder: String,
    pub value: String,
    pub second: Option<String>,
    pub done: Done,
}

fn ask(title: &str, value: &str, done: Done) -> Act {
    Act::Ask(Ask { title: title.into(), placeholder: "Name".into(), value: value.into(), second: None, done })
}

/// askText's card, open.
pub struct AskCard {
    pub ask: Ask,
    pub name: Edit,
    pub extra: Option<Edit>,
    pub born: Instant,
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

impl Native {
    pub(super) fn tab_of(&self, id: u64) -> Option<&Value> {
        self.s["tabs"].as_array()?.iter().find(|t| t["id"].as_u64() == Some(id))
    }

    fn list(&self, k: &str) -> &[Value] {
        self.s[k].as_array().map_or(&[][..], Vec::as_slice)
    }

    /// The box `part` was drawn in, if it was.
    pub(super) fn rect_of_part(&self, part: &Part) -> Option<R> {
        self.hits.iter().rev().find(|h| &h.key == part).map(|h| h.r)
    }

    /// showMenu: the menu at `x`, `y`, as wide as its widest row allows,
    /// kept inside the window.
    pub(super) fn show_menu(&mut self, x: f32, y: f32, items: Items) {
        let row = items
            .iter()
            .flatten()
            .map(|it| {
                let icon = if it.icon.is_some() { 16.0 + 8.0 } else { 0.0 };
                let keys = if it.keys.is_empty() { 0.0 } else { 8.0 + 24.0 + self.text.width(&it.keys, &Style::ui(12.0)) };
                let style = match it.font {
                    Some(f) => Style { face: super::text::Face::Named(f), ..Style::ui(13.0) },
                    None => Style::ui(13.0),
                };
                20.0 + icon + self.text.width(&it.label, &style) + keys
            })
            .fold(0.0f32, f32::max)
            .min(MAX_ROW);
        let w = (row + 2.0 * PAD + 2.0).max(MIN_WIDTH);
        let (vw, vh) = self.size;
        let max_h = (vh - 12.0).max(ROW * 3.0);
        let h = Menu::height(&items).min(max_h);
        self.menu = Some(Menu { anchor: (x, y), x: x.min(vw - w - 6.0), y: y.min(vh - h - 6.0), w, items, born: Instant::now(), scroll: 0.0, max_h });
        self.hover = None;
        self.dirty = true;
    }

    /// hideMenu.
    pub(super) fn hide_menu(&mut self) {
        if self.menu.take().is_some() {
            self.dirty = true;
        }
    }

    /// A row clicked: the menu goes, then the row acts.
    pub(super) fn menu_act(&mut self, i: usize, keys: u32) {
        let Some(m) = self.menu.take() else { return };
        self.dirty = true;
        let Some(it) = m.items.into_iter().nth(i).flatten().filter(|it| it.on) else { return };
        match it.act {
            Act::Post(v) => self.post(v),
            Act::PostHow(mut v) => {
                let how = if keys & super::MK_CONTROL != 0 { if keys & super::MK_SHIFT != 0 { "new" } else { "background" } } else { "here" };
                v["how"] = json!(how);
                self.post(v);
            }
            Act::Rename(id) => self.start_rename(id),
            Act::Menu(items) => self.show_menu(m.anchor.0, m.anchor.1, items),
            Act::Ask(a) => self.ask_text(a),
            Act::SpaceCard(sp, deleting) => self.open_space_card(sp, deleting),
            Act::Notice(text) => self.show_notice(&text),
            Act::SpaceDir(a) => self.space_dir(a),
            Act::Copy(text) => {
                crate::clip::set_text(self.hwnd, &text);
            }
            Act::Pref(v) => self.pref_do(&v),
        }
    }

    // ---- what a right-click (contextmenu) or a door opens

    /// The menu for a right-click on `part` at `x`, `y`; whether there was one.
    pub(super) fn context_menu(&mut self, part: &Part, x: f32, y: f32) -> bool {
        let sidebar = self.sidebar();
        match part {
            Part::Tab(id) | Part::TabX(id) | Part::PinRow(id) | Part::Square(id) => self.tab_menu(*id, x, y),
            Part::Folder(id) => self.folder_menu(id.clone(), x, y),
            Part::Head(id) => self.group_menu(id.clone(), x, y),
            Part::Space(id) => self.space_menu(id.clone(), x, y),
            Part::BmRow(i) => self.bm_menu(*i, x, y),
            // splitMenu.
            Part::Seam(_) => {
                let sp = &self.s["split"];
                let room = !on(&sp["full"]);
                let turn = if sp["axis"] == "horizontal" { "Stack Pages" } else { "Pages Side by Side" };
                let id = self.s["active"].clone();
                self.show_menu(x, y, vec![
                    Some(Item::post("Add Page Beside", json!({"t": "splitAdd"}), room)),
                    Some(Item::post("Add Page Below", json!({"t": "splitAdd", "stacked": true}), room)),
                    None,
                    Some(Item::post(turn, json!({"t": "splitTurn"}), true)),
                    Some(Item::post("Even Out", json!({"t": "splitEven"}), true)),
                    None,
                    Some(Item::post("Remove This Page", json!({"t": "splitLeave", "id": id}), true)),
                    Some(Item::post("Close Split View", json!({"t": "splitEnd"}), true)),
                ]);
            }
            Part::Reload => {
                let a = active(&self.s);
                if a.is_none_or(|a| on(&a["loading"]) || on(&a["blank"])) {
                    return false;
                }
                let Some(r) = self.rect_of_part(part) else { return false };
                self.show_menu(r.x, r.bottom() + 4.0, vec![
                    Some(Item::post("Reload Page", json!({"t": "reload"}), true)),
                    Some(Item::post("Reload Page Without Cache", json!({"t": "reloadHard"}), true)),
                ]);
            }
            Part::Back | Part::Forward => {
                self.hold = None;
                self.rewind(matches!(part, Part::Back));
            }
            Part::Ext(key) => {
                let Some(r) = self.rect_of_part(part) else { return false };
                self.show_menu(r.x, r.bottom() + 4.0, vec![
                    Some(Item::post("Unpin", json!({"t": "extPinUi", "key": key, "on": false}), true)),
                    Some(Item::post("Manage Extensions…", json!({"t": "extManage"}), true)),
                ]);
            }
            // The column's own menu, on its empty part (and what isn't a
            // tab, square, folder, post, space, door or box).
            Part::Column | Part::Band | Part::List | Part::NewTab | Part::Line | Part::Grip if sidebar => {
                self.show_menu(x, y, vec![
                    Some(Item::post("New Tab", json!({"t": "newTab"}), true)),
                    Some(Item::post("New Private Tab", json!({"t": "newPrivateTab"}), true)),
                    None,
                    Some(Item::new("New Folder…", ask("New Folder", "", Done::FolderNew(None)), true)),
                    Some(Item::new(
                        "New Live Folder…",
                        Act::Ask(Ask { title: "New Live Folder".into(), placeholder: "Name".into(), value: String::new(), second: Some("Feed address (https://…)".into()), done: Done::LiveFolder }),
                        true,
                    )),
                ]);
            }
            _ => return false,
        }
        true
    }

    /// A left click on a door that opens a menu; whether it was one.
    pub(super) fn door_menu(&mut self, part: &Part) -> bool {
        let Some(r) = self.rect_of_part(part) else { return false };
        match part {
            Part::More => self.more_menu(r.x, r.bottom() + 4.0),
            Part::SpaceDoor => {
                let mut items = Vec::new();
                if !self.s["profiles"].is_null() {
                    items.extend(self.profile_items());
                    items.push(None);
                }
                for (i, sp) in self.list("spaces").iter().enumerate() {
                    let label = if i < 9 { format!("{}   Alt+{}", s(&sp["name"]), i + 1) } else { s(&sp["name"]).to_string() };
                    items.push(Some(Item::post(label, json!({"t": "spaceGo", "id": sp["id"]}), sp["id"] != self.s["space"])));
                }
                let here = self.list("spaces").iter().find(|sp| sp["id"] == self.s["space"]).cloned();
                items.push(None);
                items.push(Some(Item::new("New Space…", Act::SpaceCard(None, false), true)));
                items.push(Some(Item::new("Edit This Space…", Act::SpaceCard(here, false), true)));
                self.show_menu(r.x, r.bottom() + 4.0, items);
            }
            Part::Profile => {
                let n = self.list("profiles").len() as f32;
                let items = self.profile_items();
                self.show_menu(r.x, r.y - 8.0 - 30.0 * n, items);
            }
            _ => return false,
        }
        true
    }

    fn profile_items(&self) -> Items {
        let here = s(&self.s["profile"]).to_uppercase();
        self.list("profiles")
            .iter()
            .map(|p| {
                let me = s(&p["id"]).to_uppercase() == here;
                Some(Item::post(format!("{}{}", if me { "✓  " } else { "    " }, s(&p["name"])), json!({"t": "profileGo", "id": p["id"]}), !me))
            })
            .collect()
    }

    /// tabMenu (pinMenu for a pinned tab).
    fn tab_menu(&mut self, id: u64, x: f32, y: f32) {
        let Some(t) = self.tab_of(id).cloned() else { return };
        if t["pin"].is_object() {
            return self.pin_menu(&t, x, y);
        }
        let tabs = self.list("tabs");
        let i = tabs.iter().position(|x| x["id"].as_u64() == Some(id)).unwrap_or(0);
        let n = tabs.len();
        let sideways = !self.sidebar();
        let page = !on(&t["blank"]);
        let private = on(&t["private"]);
        let live = self.s["active"].as_u64() == Some(id);
        let split = &self.s["split"];
        let in_split = split["pages"].as_array().is_some_and(|ps| ps.iter().any(|p| p["id"].as_u64() == Some(id)));
        let others: Items = self
            .list("groups")
            .iter()
            .filter(|g| g["id"] != t["group"])
            .map(|g| Some(Item::post(s(&g["name"]), json!({"t": "groupJoin", "id": id, "group": g["id"]}), true)))
            .collect();
        let spaces: Items = self
            .list("spaces")
            .iter()
            .filter(|sp| sp["id"] != self.s["space"])
            .map(|sp| Some(Item::post(s(&sp["name"]), json!({"t": "toSpace", "id": id, "space": sp["id"]}), true)))
            .collect();
        let items = vec![
            Some(Item::new("Rename…", Act::Rename(id), true)),
            Some(Item::post("Duplicate", json!({"t": "duplicate", "id": id}), page)),
            Some(Item::post("Pin Tab", json!({"t": "pin", "id": id}), page && !private)),
            None,
            Some(Item::new("Add to New Group…", ask("New Group", "", Done::GroupNew(id)), true)),
            Some(Item::new("Add to Group…", Act::Menu(others.clone()), !others.is_empty())),
            Some(Item::post("Remove from Group", json!({"t": "groupLeave", "id": id}), !t["group"].is_null())),
            None,
            if in_split {
                Some(Item::post("Remove from Split View", json!({"t": "splitLeave", "id": id}), true))
            } else {
                Some(Item::post("Open in Split View", json!({"t": "splitAdd", "id": id}), !live && !on(&split["full"])))
            },
            Some(Item::post(if on(&self.s["bookmarked"]) && live { "Edit Bookmark…" } else { "Bookmark Page…" }, json!({"t": "bmTab", "tab": id}), page && !private)),
            Some(Item::new("Move to Space…", Act::Menu(spaces), self.list("spaces").len() > 1 && page && !private)),
            None,
            Some(Item::post("Copy Address", json!({"t": "copy", "id": id, "kind": "address"}), page)),
            Some(Item::post("Copy as Markdown Link", json!({"t": "copy", "id": id, "kind": "markdown"}), page)),
            Some(Item::post("Copy Clean Link", json!({"t": "copy", "id": id, "kind": "clean"}), page)),
            None,
            Some(Item::post(if on(&t["muted"]) { "Unmute Tab" } else { "Mute Tab" }, json!({"t": "mute", "id": id}), page)),
            None,
            Some(Item::post("Close Tab", json!({"t": "close", "id": id}), true)),
            Some(Item::post("Close Other Tabs", json!({"t": "closeOthers", "id": id}), n > 1)),
            Some(Item::post(if sideways { "Close Tabs to the Left" } else { "Close Tabs Above" }, json!({"t": "closeAbove", "id": id}), i > 0)),
            Some(Item::post(if sideways { "Close Tabs to the Right" } else { "Close Tabs Below" }, json!({"t": "closeBelow", "id": id}), i + 1 < n)),
            None,
            Some(Item::post("Reopen Closed Tab", json!({"t": "reopen"}), on(&self.s["canReopen"]))),
        ];
        self.show_menu(x, y, items);
    }

    /// pinMenu.
    fn pin_menu(&mut self, t: &Value, x: f32, y: f32) {
        let id = t["id"].clone();
        let p = &t["pin"];
        let tabs = self.list("tabs");
        let i = tabs.iter().position(|x| x["id"] == id).unwrap_or(0) as isize;
        let same = |d: isize| {
            let j = i + d;
            j >= 0 && tabs.get(j as usize).is_some_and(|o| o["pin"].is_object() && on(&o["pin"]["row"]) == on(&p["row"]))
        };
        let (up, down) = (same(-1), same(1));
        let sidebar = self.sidebar();
        let row = on(&p["row"]);
        let has_folders = !self.list("folders").is_empty();
        let picker = self.folder_picker(t);
        let items = vec![
            Some(Item::post("Go to Pinned Page", json!({"t": "pinHome", "id": id}), on(&p["away"]))),
            Some(Item::post("Pin This Page Instead", json!({"t": "pinEdit", "id": id, "here": true}), on(&p["away"]) && !on(&t["blank"]))),
            None,
            Some(Item::post(if row { "Show as Square" } else { "Show as Row" }, json!({"t": "pinEdit", "id": id, "row": !row}), true)),
            Some(Item::new("Move to Folder…", Act::Menu(picker), row || has_folders)),
            Some(Item::post(if sidebar { "Move Up" } else { "Move Left" }, json!({"t": "pinEdit", "id": id, "by": -1}), up)),
            Some(Item::post(if sidebar { "Move Down" } else { "Move Right" }, json!({"t": "pinEdit", "id": id, "by": 1}), down)),
            None,
            Some(Item::post("Copy Address", json!({"t": "copy", "id": id, "kind": "address"}), !on(&t["blank"]))),
            Some(Item::new("Rename…", Act::Rename(id.as_u64().unwrap_or(0)), sidebar && row)),
            None,
            Some(Item::post("Unpin Tab", json!({"t": "unpin", "id": id}), true)),
            Some(Item::post("Close Page", json!({"t": "close", "id": id}), !on(&t["asleep"]))),
        ];
        self.show_menu(x, y, items);
    }

    /// folderPicker.
    fn folder_picker(&self, t: &Value) -> Items {
        let id = &t["id"];
        let here = &t["pin"]["folder"];
        let mut items = vec![Some(Item::post("Not in a Folder", json!({"t": "pinEdit", "id": id, "folder": null}), !here.is_null())), None];
        for f in self.list("folders").iter().filter(|f| f["feed"].is_null() || f["feed"] == json!(false) || f["feed"] == json!("")) {
            items.push(Some(Item::post(s(&f["name"]), json!({"t": "pinEdit", "id": id, "folder": f["id"]}), *here != f["id"])));
        }
        items.push(None);
        items.push(Some(Item::new("New Folder…", ask("New Folder", "", Done::FolderNew(None)), true)));
        items
    }

    /// folderMenu.
    fn folder_menu(&mut self, fid: Value, x: f32, y: f32) {
        let Some(f) = self.list("folders").iter().find(|f| f["id"] == fid).cloned() else { return };
        let feed = !(f["feed"].is_null() || f["feed"] == json!(false) || f["feed"] == json!(""));
        let shut = on(&f["collapsed"]);
        let mut items = vec![
            Some(Item::post(if shut { "Open" } else { "Fold" }, json!({"t": "folderEdit", "id": fid, "collapsed": !shut}), true)),
            Some(Item::new("Rename…", Act::Ask(Ask { title: "Rename Folder".into(), placeholder: "Name".into(), value: s(&f["name"]).into(), second: None, done: Done::FolderRename(fid.clone()) }), true)),
            Some(Item::new("New Folder Inside…", ask("New Folder", "", Done::FolderNew(Some(fid.clone()))), !feed)),
            Some(Item::post("Move to Top", json!({"t": "folderEdit", "id": fid, "parent": null}), !f["parent"].is_null())),
        ];
        let others = self.list("folders").iter().filter(|o| o["id"] != fid && (o["feed"].is_null() || o["feed"] == json!(false) || o["feed"] == json!(""))).take(8);
        for o in others {
            items.push(Some(Item::post(format!("Move into {}", s(&o["name"])), json!({"t": "folderEdit", "id": fid, "parent": o["id"]}), f["parent"] != o["id"])));
        }
        if feed {
            items.push(Some(Item::post("Refresh Feed", json!({"t": "feedsRefresh"}), true)));
        }
        items.push(None);
        items.push(Some(Item::post("Delete Folder", json!({"t": "folderDelete", "id": fid}), true)));
        self.show_menu(x, y, items);
    }

    /// groupMenu.
    fn group_menu(&mut self, gid: Value, x: f32, y: f32) {
        let Some(g) = self.list("groups").iter().find(|g| g["id"] == gid).cloned() else { return };
        let shut = on(&g["collapsed"]);
        let colour = g["colour"].as_u64().unwrap_or(0);
        let mut items = vec![
            Some(Item::post(if shut { "Open Group" } else { "Fold Group" }, json!({"t": "groupEdit", "group": gid, "collapsed": !shut}), true)),
            Some(Item::new("Rename Group…", Act::Ask(Ask { title: "Rename Group".into(), placeholder: "Name".into(), value: s(&g["name"]).into(), second: None, done: Done::GroupRename(gid.clone()) }), true)),
            None,
        ];
        for (k, label) in self.list("colours").iter().enumerate() {
            let label = s(label);
            let text = if colour == k as u64 { format!("✓ {label}") } else { label.to_string() };
            let value = if k == 0 { Value::Null } else { json!(k) };
            items.push(Some(Item::post(text, json!({"t": "groupEdit", "group": gid, "colour": value}), true)));
        }
        items.push(None);
        items.push(Some(Item::post("Ungroup", json!({"t": "groupUngroup", "group": gid}), true)));
        items.push(Some(Item::post("Close Group", json!({"t": "groupClose", "group": gid}), true)));
        self.show_menu(x, y, items);
    }

    /// spaceMenu.
    fn space_menu(&mut self, sid: Value, x: f32, y: f32) {
        let list = self.list("spaces");
        let Some(i) = list.iter().position(|sp| sp["id"] == sid) else { return };
        let sp = list[i].clone();
        let n = list.len();
        self.show_menu(x, y, vec![
            Some(Item::new("Edit Space…", Act::SpaceCard(Some(sp.clone()), false), true)),
            None,
            Some(Item::post("Move Left", json!({"t": "spaceEdit", "id": sid, "to": i as i64 - 1}), i > 0)),
            Some(Item::post("Move Right", json!({"t": "spaceEdit", "id": sid, "to": i + 1}), i + 1 < n)),
            None,
            Some(Item::new("Delete Space…", Act::SpaceCard(Some(sp), true), n > 1)),
        ]);
    }

    /// moreDoor's menu: blumi's commands with their keys (Windows has no
    /// menu bar for them), the extensions, Settings.
    fn more_menu(&mut self, x: f32, y: f32) {
        let run = |label: &str, what: &str, keys: &str| Some(Item::post(label, json!({"t": "do", "what": what}), true).keys(keys));
        let mut items = vec![
            run("New Tab", "newTab", "Ctrl+T"),
            run("New Private Tab", "newPrivateTab", "Ctrl+Shift+N"),
            run("Split View", "splitView", "Ctrl+Alt+N"),
            run("Reopen Closed Tab", "reopen", "Ctrl+Shift+T"),
            None,
            run("Bookmarks", "bookmarks", "Ctrl+Shift+O"),
            run("Bookmark This Page", "bookmark", "Ctrl+Shift+B"),
            run("Switch to a Tab…", "searchTabs", "Ctrl+K"),
            run("Reading Mode", "reader", "Ctrl+Shift+R"),
        ];
        let list = self.list("extensions").to_vec();
        if !list.is_empty() {
            items.push(None);
            for x in &list {
                let ready = on(&x["ready"]);
                let label = format!("{}{}", s(&x["name"]), if ready { "" } else { " (loading)" });
                let icon = if s(&x["icon"]).is_empty() { Icon::Globe } else { Icon::Image(s(&x["icon"]).into()) };
                items.push(Some(Item::new(label, ext_press(x), ready).icon(icon)));
            }
            for x in &list {
                let pinned = on(&x["pinned"]);
                items.push(Some(Item::post(format!("{}{}", if pinned { "Unpin " } else { "Pin " }, s(&x["name"])), json!({"t": "extPinUi", "key": x["key"], "on": !pinned}), true)));
            }
        }
        items.push(None);
        items.push(Some(Item::post("Find Extensions…", json!({"t": "extFind"}), true)));
        if !list.is_empty() {
            items.push(Some(Item::post("Manage Extensions…", json!({"t": "extManage"}), true)));
        }
        items.push(None);
        items.push(run("Settings", "settings", "Ctrl+,"));
        self.show_menu(x, y, items);
    }

    // ---- Back and Forward: held or right-clicked, every page that way

    /// Ask blumi for the pages behind or ahead (rewindable's ask).
    pub(super) fn rewind(&mut self, back: bool) {
        self.held = true;
        let part = if back { Part::Back } else { Part::Forward };
        let Some(r) = self.rect_of_part(&part) else { return };
        self.post(json!({"t": "rewind", "back": back, "x": r.x, "y": r.bottom() + 4.0}));
    }

    /// gotRewind: blumi's list, nearest first.
    pub(super) fn got_rewind(&mut self, m: &Value) {
        let back = m["back"].clone();
        let items = m["items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|it| {
                        let icon = if s(&it["icon"]).is_empty() { Icon::Globe } else { Icon::Image(s(&it["icon"]).into()) };
                        let v = json!({"t": "rewindGo", "entry": it["entry"], "steps": it["steps"], "back": back, "url": it["url"]});
                        Some(Item::new(s(&it["title"]), Act::PostHow(v), true).icon(icon))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (x, y) = (m["x"].as_f64().unwrap_or(0.0) as f32, m["y"].as_f64().unwrap_or(0.0) as f32);
        self.show_menu(x, y, items);
    }

    // ---- askText

    /// A small card that asks for one line of text (two for a live folder).
    pub(super) fn ask_text(&mut self, a: Ask) {
        let Some(name) = self.new_edit() else { return };
        name.set_text(&a.value);
        let n = name.text16().len() as i32;
        name.select(n, n);
        let extra = if a.second.is_some() { self.new_edit() } else { None };
        self.ask = Some(AskCard { ask: a, name, extra, born: Instant::now() });
        self.focus_edit(Some(Which::Ask));
        self.dirty = true;
    }

    /// Done (or Enter): it posts what's in the boxes, then goes.
    pub(super) fn ask_done(&mut self, ok: bool) {
        let Some(c) = self.ask.take() else { return };
        if matches!(self.focus, Some(Which::Ask | Which::Ask2)) {
            self.focus = None;
        }
        if ok {
            let msg = c.ask.done.message(c.name.text(), c.extra.as_ref().map(|e| e.text()));
            self.post(msg);
        }
        self.dirty = true;
    }

    /// notice: the line at the bottom, said again from the start.
    pub(super) fn show_notice(&mut self, text: &str) {
        self.notice = Some((text.to_string(), Instant::now()));
        self.dirty = true;
    }

    /// Whether the folded sidebar is held out by a menu or card.
    pub(super) fn menus_hold(&self) -> bool {
        self.menu.is_some() || self.ask.is_some() || self.space_card.is_some() || self.spread.is_some() || self.bm.is_some()
    }

    pub(super) fn ext_button_press(&mut self, key: &str) {
        let x = self.list("extensions").iter().find(|x| s(&x["key"]) == key).cloned();
        if let Some(x) = x {
            match ext_press(&x) {
                Act::Post(v) => self.post(v),
                Act::Notice(t) => self.show_notice(&t),
                _ => {}
            }
        }
    }
}

/// extPress: an extension's button page, or a note that it has none.
fn ext_press(x: &Value) -> Act {
    if on(&x["popup"]) {
        Act::Post(json!({"t": "extPress", "key": x["key"]}))
    } else {
        Act::Notice(format!("{} has no button page", s(&x["name"])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_height_matches_css() {
        // Tab menu in 0.1.12: 18 rows, 6 separators → 562.69 tall.
        let mut items: Items = (0..18).map(|_| Some(Item::post("x", json!({}), true))).collect();
        items.extend((0..6).map(|_| None));
        assert!((Menu::height(&items) - 562.69).abs() < 0.2);
    }

    #[test]
    fn ask_messages() {
        assert_eq!(Done::GroupNew(3).message("A".into(), None), json!({"t": "groupNew", "id": 3, "name": "A"}));
        assert_eq!(Done::LiveFolder.message("F".into(), Some("https://x".into())), json!({"t": "folderNew", "name": "F", "feed": "https://x"}));
        assert_eq!(Done::GroupRename(json!("g")).message("B".into(), None), json!({"t": "groupEdit", "group": "g", "name": "B"}));
    }
}
