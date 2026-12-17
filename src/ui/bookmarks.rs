//! The bookmarks list over the page (renderBookmarks in app.js), after
//! Search's Bookmarks.swift (MIT, see LICENSE-Search): its folders opened in
//! place, and a card at its top for the page just kept, to name and file it.

use std::cell::Cell;
use std::collections::HashSet;

use serde_json::{Value, json};

use super::edit::Edit;
use super::field::Which;
use super::glance::hostname;
use super::menu::{Act, Ask, Done, Item, Items};
use super::{Native, Part, on};

/// The list's state (`bm` in app.js), and its two boxes.
pub struct Bm {
    pub search: Edit,
    /// The card's name box, and the bookmark it names.
    pub name: Option<(String, Edit)>,
    pub open: HashSet<String>,
    seen_only: bool,
    pub filter: String,
    pub scroll: f32,
    pub room: Cell<f32>,
    pub drag: Option<BmDrag>,
}

/// A row carried to go before another, or into a folder.
pub struct BmDrag {
    pub id: String,
    pub row: usize,
    pub from: (f32, f32),
    pub at: (f32, f32),
    pub grab: (f32, f32),
    pub moved: bool,
}

/// A line of the list.
pub enum Row {
    Node { node: Value, depth: usize, parent: Option<Value>, index: usize },
    /// An open folder with nothing in it.
    Empty(usize),
    /// What the list says when there's nothing to show.
    Note(&'static str),
}

/// bmFolders: every folder, depth first, with its depth.
pub fn folders(nodes: &Value, depth: usize, out: &mut Vec<(String, String, usize)>) {
    for n in nodes.as_array().into_iter().flatten() {
        if n["url"].is_null() {
            out.push((s(&n["id"]), s(&n["title"]), depth));
            folders(&n["children"], depth + 1, out);
        }
    }
}

/// bmFind: a node, the folder it is in, and where.
pub fn find(nodes: &Value, id: &str) -> Option<(Value, Option<Value>, usize)> {
    fn walk(nodes: &Value, id: &str, parent: Option<&Value>) -> Option<(Value, Option<Value>, usize)> {
        for (i, n) in nodes.as_array().into_iter().flatten().enumerate() {
            if n["id"].as_str() == Some(id) {
                return Some((n.clone(), parent.cloned(), i));
            }
            if !n["children"].is_null() {
                if let Some(f) = walk(&n["children"], id, Some(n)) {
                    return Some(f);
                }
            }
        }
        None
    }
    walk(nodes, id, None)
}

/// bmSites: every site, folders opened.
pub fn sites(nodes: &Value, out: &mut Vec<Value>) {
    for n in nodes.as_array().into_iter().flatten() {
        if n["url"].is_null() {
            sites(&n["children"], out);
        } else {
            out.push(n.clone());
        }
    }
}

/// bmPretty: host and path, no www, no trailing slash.
pub fn pretty(url: &str) -> String {
    let Some((_, rest)) = url.split_once("://") else { return url.to_string() };
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let hp = &rest[..end];
    let hp = hp.rsplit_once('@').map(|a| a.1).unwrap_or(hp);
    let (host, path) = match hp.find('/') {
        Some(i) => (&hp[..i], &hp[i..]),
        None => (hp, "/"),
    };
    let joined = format!("{}{}", host.to_lowercase(), path);
    let joined = joined.strip_prefix("www.").unwrap_or(&joined);
    joined.strip_suffix('/').unwrap_or(joined).to_string()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// The list's lines, as renderBookmarks lays them.
pub fn rows(all: &Value, open: &HashSet<String>, filter: &str) -> Vec<Row> {
    let q = filter.trim().to_lowercase();
    if !q.is_empty() {
        let mut hits = Vec::new();
        sites(all, &mut hits);
        let hits: Vec<Value> = hits
            .into_iter()
            .filter(|n| s(&n["title"]).to_lowercase().contains(&q) || s(&n["url"]).to_lowercase().contains(&q))
            .collect();
        if hits.is_empty() {
            return vec![Row::Note("No bookmarks match")];
        }
        return hits.into_iter().enumerate().map(|(i, node)| Row::Node { node, depth: 0, parent: None, index: i }).collect();
    }
    if all.as_array().is_none_or(|a| a.is_empty()) {
        return vec![Row::Note("No bookmarks yet. Ctrl+Shift+B keeps the page in front; you can also bring yours in from another browser in Settings.")];
    }
    fn tree(nodes: &Value, depth: usize, parent: Option<&Value>, open: &HashSet<String>, out: &mut Vec<Row>) {
        for (i, n) in nodes.as_array().into_iter().flatten().enumerate() {
            out.push(Row::Node { node: n.clone(), depth, parent: parent.cloned(), index: i });
            if n["url"].is_null() && open.contains(&s(&n["id"])) {
                if n["children"].as_array().is_none_or(|c| c.is_empty()) {
                    out.push(Row::Empty(depth + 1));
                }
                tree(&n["children"], depth + 1, Some(n), open, out);
            }
        }
    }
    let mut out = Vec::new();
    tree(all, 0, None, open, &mut out);
    out
}

impl Native {
    /// renderBookmarks' part: the list while S.bookmarks is, its search box
    /// with the keyboard when it opens, and the card's name box while
    /// S.bookmarkCard names a bookmark.
    pub(super) fn bm_sync(&mut self) {
        let want = !self.s["bookmarks"].is_null() && !on(&self.s["fullscreen"]);
        if !want {
            if self.bm.take().is_some() {
                if matches!(self.focus, Some(Which::BmSearch | Which::BmName)) {
                    self.focus = None;
                }
                self.dirty = true;
            }
            return;
        }
        let card = self.s["bookmarkCard"].as_str().map(str::to_string).filter(|id| find(&self.s["bookmarks"], id).is_some());
        if self.bm.is_none() {
            let Some(search) = self.new_edit() else { return };
            self.bm = Some(Bm { search, name: None, open: HashSet::new(), seen_only: false, filter: String::new(), scroll: 0.0, room: Cell::new(0.0), drag: None });
            if card.is_none() {
                self.focus_edit(Some(Which::BmSearch));
            }
        }
        // The card: its name box, everything in it chosen.
        let had = self.bm.as_ref().and_then(|b| b.name.as_ref().map(|n| n.0.clone()));
        if card != had {
            let edit = match &card {
                Some(id) => {
                    let title = find(&self.s["bookmarks"], id).map(|f| s(&f.0["title"])).unwrap_or_default();
                    self.new_edit().map(|e| {
                        e.set_text(&title);
                        let n = e.text16().len() as i32;
                        e.select(0, n);
                        (id.clone(), e)
                    })
                }
                None => None,
            };
            let focus = edit.is_some();
            if let Some(b) = self.bm.as_mut() {
                b.name = edit;
            }
            if focus {
                self.focus_edit(Some(Which::BmName));
            } else if self.focus == Some(Which::BmName) {
                self.focus = None;
            }
        }
        let all = self.s["bookmarks"].clone();
        if let Some(b) = self.bm.as_mut() {
            b.filter = b.search.text();
            // A top level that is one folder and nothing else opens with the list.
            if b.filter.trim().is_empty() && !b.seen_only {
                if let Some([only]) = all.as_array().map(Vec::as_slice) {
                    if only["url"].is_null() {
                        b.open.insert(s(&only["id"]));
                        b.seen_only = true;
                    }
                }
            }
        }
    }

    fn bm_rows(&self) -> Vec<Row> {
        match &self.bm {
            Some(b) => rows(&self.s["bookmarks"], &b.open, &b.filter),
            None => Vec::new(),
        }
    }

    fn bm_node(&self, i: usize) -> Option<(Value, Option<Value>, usize)> {
        match self.bm_rows().into_iter().nth(i)? {
            Row::Node { node, parent, index, .. } => Some((node, parent, index)),
            _ => None,
        }
    }

    pub(super) fn bm_close(&mut self) {
        self.post(json!({"t": "bookmarks", "on": false}));
    }

    /// Done (or Enter in the name): a changed name is kept; the list goes.
    pub(super) fn bm_finish(&mut self) {
        let Some((id, name)) = self.bm.as_ref().and_then(|b| b.name.as_ref()).map(|(id, e)| (id.clone(), e.text())) else { return };
        let title = find(&self.s["bookmarks"], &id).map(|f| s(&f.0["title"])).unwrap_or_default();
        if name.trim() != title {
            self.post(json!({"t": "bmEdit", "id": id, "title": name}));
        }
        self.bm_close();
    }

    /// A click on the list's parts (and a row's: `keys` for Ctrl).
    pub(super) fn bm_click(&mut self, part: &Part, keys: u32) {
        match part {
            Part::BmBox | Part::BmX => self.bm_close(),
            Part::BmNewFolder => self.ask_text(Ask { title: "New Folder".into(), placeholder: "Name".into(), value: String::new(), second: None, done: Done::BmFolder(None) }),
            Part::BmRemove => {
                if let Some(id) = self.bm.as_ref().and_then(|b| b.name.as_ref()).map(|n| n.0.clone()) {
                    self.post(json!({"t": "bmDelete", "id": id}));
                    self.bm_close();
                }
            }
            Part::BmDone => self.bm_finish(),
            Part::BmFolderPick => {
                let Some(id) = self.bm.as_ref().and_then(|b| b.name.as_ref()).map(|n| n.0.clone()) else { return };
                let here = find(&self.s["bookmarks"], &id).and_then(|f| f.1).map(|p| s(&p["id"])).unwrap_or_default();
                let mut list = vec![(String::new(), "Top Level".to_string(), 0)];
                folders(&self.s["bookmarks"], 0, &mut list);
                let mut items: Items = list
                    .into_iter()
                    .map(|(fid, label, _)| {
                        let into = if fid.is_empty() { Value::Null } else { json!(fid) };
                        let tick = if fid == here { "\u{2713} " } else { "" };
                        Some(Item::post(format!("{tick}{label}"), json!({"t": "bmEdit", "id": id, "into": into}), true))
                    })
                    .collect();
                items.push(Some(Item::new("New Folder\u{2026}", Act::Ask(Ask { title: "New Folder".into(), placeholder: "Name".into(), value: String::new(), second: None, done: Done::BmFolderCard(id.clone()) }), true)));
                if let Some(r) = self.rect_of_part(part) {
                    self.show_menu(r.x, r.bottom() + 2.0, items);
                }
            }
            Part::BmRow(i) => {
                let Some((node, _, _)) = self.bm_node(*i) else { return };
                let id = s(&node["id"]);
                if node["url"].is_null() {
                    if let Some(b) = self.bm.as_mut() {
                        if !b.open.remove(&id) {
                            b.open.insert(id);
                        }
                    }
                } else {
                    let how = if keys & super::MK_CONTROL != 0 { "background" } else { "here" };
                    self.post(json!({"t": "bmOpen", "id": id, "how": how}));
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// A row's middle click: its site behind.
    pub(super) fn bm_middle(&mut self, i: usize) {
        if let Some((node, _, _)) = self.bm_node(i).filter(|n| !n.0["url"].is_null()) {
            self.post(json!({"t": "bmOpen", "id": node["id"], "how": "background"}));
        }
    }

    /// folderMenuItems for "Move to Folder…": everywhere but itself.
    fn move_items(&self, id: &str) -> Items {
        let mut list = vec![(String::new(), "Top Level".to_string(), 0)];
        folders(&self.s["bookmarks"], 0, &mut list);
        list.into_iter()
            .filter(|f| f.0 != id)
            .map(|(fid, label, _)| {
                let into = if fid.is_empty() { Value::Null } else { json!(fid) };
                Some(Item::post(label, json!({"t": "bmMove", "id": id, "into": into}), true))
            })
            .collect()
    }

    /// bmMenu.
    pub(super) fn bm_menu(&mut self, i: usize, x: f32, y: f32) {
        let Some((n, _, _)) = self.bm_node(i) else { return };
        let id = s(&n["id"]);
        let title = s(&n["title"]);
        let ask = |t: &str, ph: &str, v: &str, done: Done| Act::Ask(Ask { title: t.into(), placeholder: ph.into(), value: v.into(), second: None, done });
        let items: Items = if !n["url"].is_null() {
            let url = s(&n["url"]);
            vec![
                Some(Item::post("Open", json!({"t": "bmOpen", "id": id, "how": "here"}), true)),
                Some(Item::post("Open in New Tab", json!({"t": "bmOpen", "id": id, "how": "new"}), true)),
                None,
                Some(Item::new("Rename\u{2026}", ask("Rename Bookmark", "Name", &title, Done::BmTitle(id.clone())), true)),
                Some(Item::new("Edit Address\u{2026}", ask("Edit Address", "Address", &url, Done::BmUrl(id.clone())), true)),
                Some(Item::new("Move to Folder\u{2026}", Act::Menu(self.move_items(&id)), true)),
                None,
                Some(Item::new("Copy Address", Act::Copy(url), true)),
                Some(Item::post("Delete", json!({"t": "bmDelete", "id": id}), true)),
            ]
        } else {
            let mut inside = Vec::new();
            sites(&n["children"], &mut inside);
            vec![
                Some(Item::post("Open All in Tabs", json!({"t": "bmOpenAll", "id": id}), !inside.is_empty())),
                None,
                Some(Item::new("Rename\u{2026}", ask("Rename Folder", "Name", &title, Done::BmTitle(id.clone())), true)),
                Some(Item::new("New Folder Inside\u{2026}", ask("New Folder", "Name", "", Done::BmFolder(Some(id.clone()))), true)),
                Some(Item::new("Move to Folder\u{2026}", Act::Menu(self.move_items(&id)), true)),
                None,
                Some(Item::post("Delete Folder and All in It", json!({"t": "bmDelete", "id": id}), true)),
            ]
        };
        self.show_menu(x, y, items);
    }

    /// A row pressed: it may be carried.
    pub(super) fn bm_down(&mut self, i: usize, x: f32, y: f32) {
        let Some((node, _, _)) = self.bm_node(i) else { return };
        let grab = self.rect_of_part(&Part::BmRow(i)).map(|r| (x - r.x, y - r.y)).unwrap_or((10.0, 16.0));
        if let Some(b) = self.bm.as_mut() {
            b.drag = Some(BmDrag { id: s(&node["id"]), row: i, from: (x, y), at: (x, y), grab, moved: false });
        }
    }

    pub(super) fn bm_move(&mut self, x: f32, y: f32) -> bool {
        let Some(d) = self.bm.as_mut().and_then(|b| b.drag.as_mut()) else { return false };
        d.at = (x, y);
        if !d.moved && ((x - d.from.0).abs() >= 4.0 || (y - d.from.1).abs() >= 4.0) {
            d.moved = true;
        }
        self.dirty = true;
        true
    }

    /// Let go: dropped on a row, the carried one moves into it (a folder,
    /// 6 px in from its edges) or before it; not moved, a click.
    pub(super) fn bm_up(&mut self, at: Option<&Part>, y: f32, keys: u32) -> bool {
        let Some(d) = self.bm.as_mut().and_then(|b| b.drag.take()) else { return false };
        self.pressed = None;
        self.dirty = true;
        if !d.moved {
            if at == Some(&Part::BmRow(d.row)) {
                self.bm_click(&Part::BmRow(d.row), keys);
            }
            return true;
        }
        let Some(Part::BmRow(i)) = at else { return true };
        let Some(r) = self.rect_of_part(&Part::BmRow(*i)) else { return true };
        let Some((node, parent, index)) = self.bm_node(*i) else { return true };
        if s(&node["id"]) == d.id {
            return true;
        }
        if drop_into(node["url"].is_null(), y - r.y, r.h) {
            self.post(json!({"t": "bmMove", "id": d.id, "into": node["id"]}));
        } else {
            // Before this row, in its folder; counted as the list reads before the move.
            let mut at = index;
            if let Some((_, from_parent, from_index)) = find(&self.s["bookmarks"], &d.id) {
                let same = from_parent.as_ref().map(|p| s(&p["id"])) == parent.as_ref().map(|p| s(&p["id"]));
                if same && from_index < index {
                    at -= 1;
                }
            }
            let into = parent.map(|p| p["id"].clone()).unwrap_or(Value::Null);
            self.post(json!({"t": "bmMove", "id": d.id, "into": into, "index": at}));
        }
        true
    }

    pub(super) fn bm_wheel(&mut self, by: f32) {
        if let Some(b) = self.bm.as_mut() {
            b.scroll = (b.scroll + by).clamp(0.0, b.room.get());
            self.dirty = true;
        }
    }

    /// A key in one of its boxes: Esc closes the list, Enter in the name
    /// finishes the card.
    pub(super) fn bm_key(&mut self, which: Which, msg: u32, vk: usize, l: windows::Win32::Foundation::LPARAM) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
        const VK_RETURN: usize = 0x0D;
        const VK_ESCAPE: usize = 0x1B;
        const VK_TAB: usize = 0x09;
        if msg == WM_KEYDOWN && vk == VK_ESCAPE {
            self.bm_close();
        } else if msg == WM_KEYDOWN && vk == VK_RETURN {
            if which == Which::BmName {
                self.bm_finish();
            }
        } else if !(msg == WM_KEYDOWN && vk == VK_TAB) {
            if let Some(e) = self.edit_of(which) {
                e.send(msg, windows::Win32::Foundation::WPARAM(vk), l);
            }
            self.dirty = true;
        }
        true
    }
}

/// A carried row over another `off` px down a row `h` tall: into it (a
/// folder, away from its edges), else before it.
pub fn drop_into(folder: bool, off: f32, h: f32) -> bool {
    folder && off > 6.0 && off < h - 6.0
}

/// A site's icon address, as bmIcon asks blumi's Favicons folder.
pub fn icon_url(url: &str) -> Option<String> {
    let host = hostname(url);
    (!host.is_empty()).then(|| format!("https://blumi-icons.example/{host}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_as_app_js() {
        assert_eq!(pretty("https://www.Example.com/a/b/?q=1"), "example.com/a/b");
        assert_eq!(pretty("https://example.com"), "example.com");
        assert_eq!(pretty("https://example.com:8080/x"), "example.com:8080/x");
        assert_eq!(pretty("not a url"), "not a url");
    }

    #[test]
    fn rows_open_folders_in_place() {
        let all = json!([
            {"id": "f", "title": "F", "children": [{"id": "a", "title": "A", "url": "https://a.com/"}]},
            {"id": "e", "title": "E", "children": []},
            {"id": "b", "title": "B", "url": "https://b.com/"}
        ]);
        let mut open = HashSet::new();
        assert_eq!(rows(&all, &open, "").len(), 3);
        open.insert("f".to_string());
        open.insert("e".to_string());
        let r = rows(&all, &open, "");
        assert_eq!(r.len(), 5);
        assert!(matches!(&r[1], Row::Node { depth: 1, index: 0, .. }));
        assert!(matches!(&r[3], Row::Empty(1)));
        let hits = rows(&all, &open, " A.C ");
        assert_eq!(hits.len(), 1);
        assert!(matches!(rows(&all, &open, "zzz")[0], Row::Note("No bookmarks match")));
        assert!(matches!(rows(&json!([]), &open, "")[0], Row::Note(_)));
    }
}
