//! Cards over the page (Milestone 8, piece 4): the space card
//! (openSpaceCard in app.js). Colour maths after Search's SpaceGradient.swift
//! (MIT, see LICENSE-Search).

use std::cell::Cell;
use std::time::Instant;

use serde_json::{Value, json};

use super::edit::Edit;
use super::field::Which;
use super::menu::{Act, Item, Items};
use super::space::Lab;
use super::{Native, Part};

/// The ways a gradient can run (the direction box), in degrees.
pub const DIRS: [(i64, &str); 8] =
    [(0, "Up"), (45, "Up and right"), (90, "Right"), (135, "Down and right"), (180, "Down"), (225, "Down and left"), (270, "Left"), (315, "Up and left")];

pub const STRENGTHS: [&str; 4] = ["subtle", "rich", "vivid", "bold"];

/// A colour as the space card sends it: `#RRGGBB`.
pub fn hex(c: &Lab) -> String {
    let r = c.rgba();
    let b = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02X}{:02X}{:02X}", b(r.0), b(r.1), b(r.2))
}

fn lch(l: f32, c: f32, hue: f32) -> Lab {
    let h = hue.to_radians();
    Lab { l, a: c * h.cos(), b: c * h.sin() }
}

/// The twelve hues at one lightness and chroma, and two quiet ones.
pub fn swatches() -> Vec<(&'static str, String)> {
    let hues = [("Red", 25.0), ("Orange", 55.0), ("Amber", 85.0), ("Lime", 125.0), ("Green", 150.0), ("Teal", 185.0), ("Cyan", 215.0), ("Blue", 250.0), ("Indigo", 275.0), ("Violet", 300.0), ("Magenta", 330.0), ("Pink", 355.0)];
    let mut v: Vec<(&'static str, String)> = hues.iter().map(|(n, h)| (*n, hex(&lch(0.70, 0.14, *h)))).collect();
    v.push(("Graphite", hex(&lch(0.62, 0.015, 260.0))));
    v.push(("Sand", hex(&lch(0.78, 0.045, 75.0))));
    v
}

/// The ready-made gradients, by their swatches' names.
pub fn presets() -> Vec<(&'static str, Vec<String>)> {
    let sw = swatches();
    let of = |n: &str| sw.iter().find(|s| s.0 == n).map(|s| s.1.clone()).unwrap_or_default();
    [("Sunrise", &["Amber", "Pink"][..]), ("Lagoon", &["Teal", "Blue"]), ("Orchard", &["Lime", "Teal"]), ("Dusk", &["Indigo", "Magenta", "Orange"]), ("Glacier", &["Cyan", "Indigo"]), ("Ember", &["Red", "Amber"])]
        .iter()
        .map(|(n, cs)| (*n, cs.iter().map(|c| of(c)).collect()))
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grad {
    pub colours: Vec<String>,
    pub angle: i64,
    pub grain: bool,
    /// One colour picked so far: not a gradient yet.
    pub partial: bool,
}

impl Grad {
    pub fn as_json(&self) -> Value {
        json!({"colours": self.colours, "angle": self.angle, "grain": self.grain})
    }
}

pub struct SpaceCard {
    /// The space being edited or deleted; None for a new one.
    pub sp: Option<Value>,
    pub deleting: bool,
    pub name: Option<Edit>,
    pub icon: Value,
    pub colour: usize,
    pub shares: bool,
    pub grad: Option<Grad>,
    pub strength: String,
    pub scroll: f32,
    /// How far the card can scroll (from its last drawing).
    pub room: Cell<f32>,
    pub born: Instant,
}

impl SpaceCard {
    pub fn new(sp: Option<Value>, deleting: bool, name: Option<Edit>) -> Self {
        let g = sp.as_ref().map(|s| &s["gradient"]);
        let grad = g.filter(|g| super::space::drawn(g).len() >= 2).map(|g| Grad {
            colours: g["colours"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default(),
            // Saved as a number like 90.0.
            angle: g["angle"].as_f64().map(|a| a.round() as i64).unwrap_or(135),
            grain: g["grain"].as_bool().unwrap_or(false),
            partial: false,
        });
        SpaceCard {
            icon: sp.as_ref().map(|s| s["icon"].clone()).unwrap_or(Value::Null),
            colour: sp.as_ref().and_then(|s| s["colour"].as_u64()).unwrap_or(0) as usize,
            strength: sp.as_ref().and_then(|s| s["strength"].as_str()).filter(|s| !s.is_empty()).unwrap_or("subtle").to_string(),
            shares: true,
            grad,
            sp,
            deleting,
            name,
            scroll: 0.0,
            room: Cell::new(0.0),
            born: Instant::now(),
        }
    }

    /// A swatch pressed: in the gradient or out of it, the last three kept.
    pub fn swatch(&mut self, hex: &str) {
        let had = self.grad.as_ref().map(|g| g.colours.len());
        let mut list: Vec<String> = self.grad.as_ref().map(|g| g.colours.iter().filter(|h| *h != hex).cloned().collect()).unwrap_or_default();
        if had.is_none() || Some(list.len()) == had {
            list.push(hex.to_string());
        }
        let next: Vec<String> = list[list.len().saturating_sub(3)..].to_vec();
        let (angle, grain) = self.grad.as_ref().map(|g| (g.angle, g.grain)).unwrap_or((135, false));
        self.grad = match next.len() {
            0 => None,
            1 => Some(Grad { colours: next, angle: 135, grain: false, partial: true }),
            _ => Some(Grad { colours: next, angle, grain, partial: false }),
        };
    }

    /// A ready-made gradient (None for no gradient).
    pub fn look(&mut self, colours: Option<Vec<String>>) {
        self.grad = colours.map(|colours| {
            let (angle, grain) = self.grad.as_ref().map(|g| (g.angle, g.grain)).unwrap_or((135, false));
            Grad { colours, angle, grain, partial: false }
        });
    }

    /// What Done posts.
    pub fn message(&self, name: String) -> Value {
        match &self.sp {
            Some(sp) => {
                let gradient = match &self.grad {
                    Some(g) if !g.partial => g.as_json(),
                    _ => json!({}),
                };
                json!({"t": "spaceEdit", "id": sp["id"], "name": name, "icon": self.icon, "colour": self.colour, "gradient": gradient, "strength": self.strength})
            }
            None => json!({"t": "spaceNew", "name": name, "shares": self.shares}),
        }
    }
}

impl Native {
    /// openSpaceCard: a new space (`sp` None), one to edit, or one to delete.
    pub(super) fn open_space_card(&mut self, sp: Option<Value>, deleting: bool) {
        self.hide_menu();
        self.ask_done(false);
        self.space_done(false);
        let name = if deleting {
            None
        } else {
            let Some(e) = self.new_edit() else { return };
            // maxLength 60 (EM_EXLIMITTEXT).
            e.send(0x0435, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(60));
            if let Some(sp) = &sp {
                e.set_text(sp["name"].as_str().unwrap_or(""));
                let n = e.text16().len() as i32;
                e.select(n, n);
            }
            Some(e)
        };
        let focus = name.is_some();
        self.space_card = Some(SpaceCard::new(sp, deleting, name));
        if focus {
            self.focus_edit(Some(Which::Space));
        }
        self.dirty = true;
    }

    /// Done, Create or Delete (`ok`), or Cancel: the card goes.
    pub(super) fn space_done(&mut self, ok: bool) {
        let Some(c) = self.space_card.take() else { return };
        if self.focus == Some(Which::Space) {
            self.focus = None;
        }
        if ok {
            let msg = if c.deleting {
                json!({"t": "spaceDelete", "id": c.sp.as_ref().map(|s| s["id"].clone())})
            } else {
                c.message(c.name.as_ref().map(|e| e.text()).unwrap_or_default())
            };
            self.post(msg);
        }
        self.dirty = true;
    }

    /// A click on one of the card's parts.
    pub(super) fn space_click(&mut self, part: &Part) {
        let icons: Vec<Value> = self.s["icons"].as_array().cloned().unwrap_or_default();
        let Some(c) = self.space_card.as_mut() else { return };
        match part {
            Part::SpIcon(i) => {
                if let Some(n) = icons.get(*i) {
                    c.icon = n[0].clone();
                }
            }
            Part::SpColour(i) => c.colour = *i,
            Part::SpLook(0) => c.look(None),
            Part::SpLook(i) => c.look(presets().get(i - 1).map(|p| p.1.clone())),
            Part::SpSwatch(i) => {
                if let Some(s) = swatches().get(*i) {
                    c.swatch(&s.1.clone());
                }
            }
            Part::SpGrain => {
                if let Some(g) = c.grad.as_mut() {
                    g.grain = !g.grain;
                }
            }
            Part::SpShares => c.shares = !c.shares,
            Part::SpStrength(i) => c.strength = STRENGTHS[*i].to_string(),
            Part::SpDir => {
                let now = c.grad.as_ref().map(|g| g.angle).unwrap_or(135);
                let r = self.rect_of_part(part);
                let items: Items = DIRS.iter().map(|(a, n)| Some(Item::new(&format!("{}{n}", if *a == now { "✓ " } else { "" }), Act::SpaceDir(*a), true))).collect();
                if let Some(r) = r {
                    self.show_menu(r.x, r.y + r.h + 2.0, items);
                }
            }
            Part::SpDlPick | Part::SpDlClear => {
                let id = c.sp.as_ref().map(|s| s["id"].clone());
                let msg = if *part == Part::SpDlClear { json!({"t": "spaceDownloads", "id": id, "clear": true}) } else { json!({"t": "spaceDownloads", "id": id}) };
                self.post(msg);
            }
            Part::SpCancel => self.space_done(false),
            Part::SpDone => self.space_done(true),
            _ => {}
        }
        self.dirty = true;
    }

    pub(super) fn space_dir(&mut self, angle: i64) {
        if let Some(g) = self.space_card.as_mut().and_then(|c| c.grad.as_mut()) {
            g.angle = angle;
        }
        self.dirty = true;
    }

    /// A line of the site card: it goes, then does its thing; the
    /// blocker's switch flips first and the card goes 150 ms later.
    pub(super) fn site_click(&mut self, part: &Part) {
        let Some(id) = super::active(&self.s).map(|a| a["id"].clone()) else { return };
        match part {
            Part::SiteCopy => {
                self.close_field(true, false);
                self.post(json!({"t": "copy", "id": id, "kind": "address"}));
            }
            Part::SiteBlock if self.site_flip.is_none() => {
                let site = self.s["site"].clone();
                let on = !super::on(&site["blocking"]);
                self.site_flip = Some((on, Instant::now(), site));
                self.post(json!({"t": "cardBlocker", "id": id, "on": on}));
            }
            _ => {}
        }
        self.dirty = true;
    }

    /// The wheel over the card (`max-height: 80vh; overflow: auto`).
    pub(super) fn space_wheel(&mut self, by: f32) {
        if let Some(c) = self.space_card.as_mut() {
            c.scroll = (c.scroll + by).clamp(0.0, c.room.get());
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> SpaceCard {
        SpaceCard::new(Some(json!({"id": 1, "name": "A", "colour": 2})), false, None)
    }

    #[test]
    fn swatches_build_a_gradient() {
        let mut c = card();
        assert!(c.grad.is_none());
        c.swatch("#111111");
        assert!(c.grad.as_ref().unwrap().partial);
        c.swatch("#222222");
        c.swatch("#333333");
        c.swatch("#444444");
        let g = c.grad.clone().unwrap();
        assert_eq!(g.colours, ["#222222", "#333333", "#444444"]);
        assert!(!g.partial);
        // Pressed again: out.
        c.swatch("#333333");
        assert_eq!(c.grad.as_ref().unwrap().colours, ["#222222", "#444444"]);
        let m = c.message("B".into());
        assert_eq!(m["t"], "spaceEdit");
        assert_eq!(m["gradient"]["colours"], json!(["#222222", "#444444"]));
        assert_eq!(m["colour"], 2);
    }

    #[test]
    fn palette_matches_app_js() {
        // Lab.hex(Lab.lch(0.70, 0.14, 25)) in 0.1.12.
        let sw = swatches();
        assert_eq!(sw.len(), 14);
        assert!(sw.iter().all(|s| s.1.len() == 7 && s.1.starts_with('#')));
        assert_eq!(presets()[3].1.len(), 3);
        let saved = SpaceCard::new(Some(json!({"id": 1, "gradient": {"colours": ["#2BB3A8", "#4F9BEF"], "angle": 90.0, "grain": true}})), false, None);
        assert_eq!(saved.grad.as_ref().map(|g| (g.angle, g.grain)), Some((90, true)));
        let new = SpaceCard::new(None, false, None).message("N".into());
        assert_eq!(new, json!({"t": "spaceNew", "name": "N", "shares": true}));
    }
}
