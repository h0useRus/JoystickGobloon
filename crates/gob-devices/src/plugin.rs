//! One device plugin: a folder with `device.gob` (identity, views, controls), `inputs.gob`
//! (the default numbering) and the views' pictures (photos as PNG, or SVG drawings).
//!
//! ```toml
//! id = "vkb-gladiator-nxt-evo-r"
//! name = "Gladiator NXT EVO (right)"
//! brand = "VKB"
//! credit = "Product images (c) VKB-Sim, used with permission"
//!
//! [[match]]
//! vid = 0x231D
//! name = "Gladiator EVO R"
//!
//! [[view]]
//! id = "main"
//! name = "Stick"
//! image = "views/main.png"
//!
//! [[control]]
//! id = "trigger"
//! name = "Trigger"
//! kind = "trigger"
//! at = [512, 330]
//! side = "left"
//!
//! [[hid-button]]            # a bit of the raw reports no driver passes on (Linux)
//! report = 1
//! byte = 63
//! mask = 0x02
//! button = 33
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::input::Input;
use crate::inputs::Inputs;
use crate::picture::Picture;

/// The device plugin format this host reads; a plugin asking for a newer one is not loaded.
pub const API: u32 = 1;
pub const MANIFEST: &str = "device.gob";
pub const INPUTS: &str = "inputs.gob";
/// The view a control is on when it names none.
pub const MAIN_VIEW: &str = "main";

/// Every part name a control may have; "" = a control with one part.
pub const PARTS: [&str; 16] = [
    "", "up", "right", "down", "left", "push", "cw", "ccw", "first", "second", "fwd", "back", "x",
    "y", "twist", "press",
];

/// What kind of control it is: sets its default parts and how its callout reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Button,
    /// Two-stage trigger: first, second.
    Trigger,
    /// Four-way hat: up, right, down, left (add `push` in `parts` when it clicks).
    Hat,
    /// Rotary encoder: cw, ccw.
    Encoder,
    /// Two-way toggle switch: up, down.
    Switch,
    /// Lever pushed forward or back: fwd, back.
    Lever,
    /// One axis (wheel, slider, throttle).
    Axis,
    /// Stick axes: x, y (add `twist` in `parts`).
    Stick,
}

impl Kind {
    pub fn default_parts(self) -> &'static [&'static str] {
        match self {
            Self::Button | Self::Axis => &[""],
            Self::Trigger => &["first", "second"],
            Self::Hat => &["up", "right", "down", "left"],
            Self::Encoder => &["cw", "ccw"],
            Self::Switch => &["up", "down"],
            Self::Lever => &["fwd", "back"],
            Self::Stick => &["x", "y"],
        }
    }

    /// Whether `part` is an axis (else a button or hat direction).
    pub fn is_axis_part(self, part: &str) -> bool {
        match self {
            Self::Axis => part.is_empty(),
            Self::Stick => matches!(part, "x" | "y" | "twist"),
            _ => false,
        }
    }
}

/// Which column a control's callout goes to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Left,
    Right,
}

/// A connected device this plugin is for. VKB and Virpil users can change the product id in
/// their configurators, so a vendor id with a name part is enough.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct Match {
    pub vid: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u16>,
    /// A part of the product name, ignoring case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Match {
    /// How well a device fits: `None` = not at all; more = closer.
    pub fn score(&self, vid: u16, pid: u16, name: &str) -> Option<u8> {
        gob_input::match_score(self.vid, self.pid, self.name.as_deref(), (vid, pid, name))
    }
}

/// A button the controller sends only in its raw HID input reports (`[[hid-button]]`): a bit
/// field its report descriptor marks constant, such as a grip's mode switch, which no driver
/// passes on. Read where the platform reads raw reports (Linux), as button `button`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct HidButton {
    /// Report id; 0 (or left out) when the device uses none.
    #[serde(default)]
    pub report: u8,
    /// Byte in the report as a dump of the raw device shows it: the report id first.
    pub byte: u16,
    pub mask: u8,
    /// Pressed while `byte & mask == value`; left out: while any bit of `mask` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u8>,
    /// Button number: above the device's own buttons.
    pub button: u16,
}

/// How well a device fits a list of matches: the best [`Match::score`], then the longest product
/// name part of a fitting match, so between plugins that fit as well the one naming more of the
/// device wins (`Space Gunfighter L` over `Space Gunfighter`). `None` = no match fits.
pub fn fit(matches: &[Match], vid: u16, pid: u16, name: &str) -> Option<(u8, usize)> {
    matches
        .iter()
        .filter_map(|m| {
            let score = m.score(vid, pid, name)?;
            let named = m.name.as_ref().map_or(0, |n| n.trim().len());
            Some((score, named))
        })
        .max()
}

/// One picture of the device (a stick of a pair, the base, ...).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct View {
    pub id: String,
    pub name: String,
    /// Path of the picture (.png photo or .svg drawing), relative to the plugin folder.
    pub image: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Control {
    pub id: String,
    /// The product's own wording (not translated, like product names).
    pub name: String,
    pub kind: Kind,
    /// The parts when not the kind's default ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<String>>,
    #[serde(default = "main_view")]
    pub view: String,
    /// Hotspot, in the view's picture units (pixels of a photo, the viewBox of a drawing).
    pub at: [f32; 2],
    /// Where the control is drawn when moved off its spot (a line joins them), in the same
    /// units; it may lie beside the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyph: Option<[f32; 2]>,
    #[serde(default)]
    pub side: Side,
    /// Callout heading when several controls share one (e.g. "Base buttons").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// How the picture draws the control when not by its kind: `stick` for a hat that is a
    /// mini stick (a ring whose dot follows the hat's direction).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
}

/// A control's drawing other than its kind's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    Stick,
}

fn main_view() -> String {
    MAIN_VIEW.to_string()
}

impl Control {
    /// Where the control is drawn: off its spot when moved out, else on it.
    pub fn drawn(&self) -> [f32; 2] {
        self.glyph.unwrap_or(self.at)
    }

    pub fn parts(&self) -> Vec<&str> {
        match &self.parts {
            Some(parts) => parts.iter().map(String::as_str).collect(),
            None => self.kind.default_parts().to_vec(),
        }
    }
}

/// `device.gob`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub brand: String,
    #[serde(default)]
    pub version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    /// Where the pictures come from, shown with them wherever they appear (app and site):
    /// vendor images are used only with the vendor's permission and the credit it was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
    #[serde(default = "first_api")]
    pub api: u32,
    #[serde(default, rename = "match")]
    pub matches: Vec<Match>,
    #[serde(default, rename = "view")]
    pub views: Vec<View>,
    #[serde(default, rename = "control")]
    pub controls: Vec<Control>,
    #[serde(default, rename = "hid-button", skip_serializing_if = "Vec::is_empty")]
    pub hid_buttons: Vec<HidButton>,
}

impl Manifest {
    /// Reads `device.gob` in plugin folder `dir`.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let text =
            std::fs::read_to_string(dir.join(MANIFEST)).map_err(|e| format!("{MANIFEST}: {e}"))?;
        let manifest: Self =
            toml::from_str(&text).map_err(|e| format!("{MANIFEST}: {}", e.message()))?;
        if manifest.api > API {
            return Err(format!(
                "needs device plugin API {}, this version of the program has {API}",
                manifest.api
            ));
        }
        Ok(manifest)
    }

    /// The controllers the plugin fits, each with its extra buttons (none included: the plugin
    /// fitting a device best decides).
    pub fn hid_rules(&self) -> Vec<gob_input::HidRule> {
        let buttons: Vec<gob_input::HidButton> = self
            .hid_buttons
            .iter()
            .map(|b| gob_input::HidButton {
                report: b.report,
                byte: b.byte,
                mask: b.mask,
                value: b.value,
                button: b.button,
            })
            .collect();
        self.matches
            .iter()
            .map(|m| gob_input::HidRule {
                vid: m.vid,
                pid: m.pid,
                name: m.name.clone(),
                buttons: buttons.clone(),
            })
            .collect()
    }
}

fn first_api() -> u32 {
    1
}

#[derive(Debug, Clone)]
pub struct DevicePlugin {
    pub dir: PathBuf,
    pub manifest: Manifest,
    /// The plugin's default numbering (`inputs.gob`).
    pub defaults: Inputs,
    /// The numbering in use: the defaults with the user's taught controls over them.
    pub inputs: Inputs,
    /// View id -> its picture.
    pub pictures: BTreeMap<String, Picture>,
}

impl DevicePlugin {
    /// Loads the plugin in `dir`.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let manifest = Manifest::load(dir)?;
        let defaults = Inputs::load(&dir.join(INPUTS)).map_err(|e| format!("{INPUTS}: {e}"))?;
        let mut pictures = BTreeMap::new();
        for view in &manifest.views {
            // Pictures come from the plugin's own folder (a shared plugin names no other file).
            let enclosed = !view.image.is_empty()
                && Path::new(&view.image)
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_)));
            if !enclosed {
                return Err(format!(
                    "view {}: picture `{}` is not inside the plugin folder",
                    view.id, view.image
                ));
            }
            pictures.insert(view.id.clone(), Picture::load(&dir.join(&view.image))?);
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            manifest,
            inputs: defaults.clone(),
            defaults,
            pictures,
        })
    }

    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    pub fn control(&self, id: &str) -> Option<&Control> {
        self.manifest.controls.iter().find(|c| c.id == id)
    }

    /// Puts the user's taught numbering over the defaults (empty = the defaults again).
    pub fn set_taught(&mut self, taught: &Inputs) {
        self.inputs = self.defaults.clone();
        self.inputs.overlay(taught);
    }

    /// The input `part` of `control` sends.
    pub fn input_of(&self, control: &str, part: &str) -> Option<Input> {
        self.inputs.get(control, part)
    }

    /// The control and part sending `input`. A whole hat's reading is looked up by direction
    /// ([`Input::HatDirection`]).
    pub fn control_of(&self, input: Input) -> Option<(&Control, &str)> {
        self.manifest.controls.iter().find_map(|control| {
            control
                .parts()
                .into_iter()
                .find(|part| self.inputs.get(&control.id, part) == Some(input))
                .map(|part| (control, part))
        })
    }

    /// How well the device fits this plugin (see [`fit`]).
    pub fn fit(&self, vid: u16, pid: u16, name: &str) -> Option<(u8, usize)> {
        fit(&self.manifest.matches, vid, pid, name)
    }

    /// How well the device fits this plugin (see [`Match::score`]).
    pub fn score(&self, vid: u16, pid: u16, name: &str) -> Option<u8> {
        self.fit(vid, pid, name).map(|(s, _)| s)
    }
}

/// `device.gob`'s text with new hotspots (`at`, by control id), everything else (comments,
/// order, spacing) kept. Positions are rounded to whole units.
pub fn with_hotspots(manifest: &str, at: &[(&str, [f32; 2])]) -> String {
    let mut out = String::with_capacity(manifest.len());
    let mut control: Option<String> = None;
    for line in manifest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            control = None;
        } else if let Some(id) = trimmed
            .strip_prefix("id")
            .map(str::trim_start)
            .and_then(|r| r.strip_prefix('='))
            .map(|r| r.trim().trim_matches('"').to_string())
        {
            control = Some(id);
        } else if (trimmed.starts_with("at ") || trimmed.starts_with("at="))
            && let Some((_, [x, y])) = control
                .as_deref()
                .and_then(|c| at.iter().find(|(id, _)| *id == c))
        {
            let indent = &line[..line.len() - line.trim_start().len()];
            let end = &line[line.trim_end().len()..];
            out.push_str(&format!("{indent}at = [{}, {}]{end}", x.round(), y.round()));
            continue;
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_hotspots_only() {
        let text = [
            "# keep me",
            "id = \"dev\"",
            "name = \"Dev\"",
            "brand = \"Test\"",
            "",
            "[[control]]",
            "id = \"a\"",
            "name = \"A\"",
            "kind = \"button\"",
            "at = [1, 2]",
            "side = \"left\"",
            "",
            "[[control]]",
            "id = \"b\"",
            "name = \"B\"",
            "kind = \"button\"",
            "  at = [3, 4]\r",
            "",
        ]
        .join("\n");
        let out = with_hotspots(&text, &[("b", [10.4, 20.6])]);
        assert_eq!(out, text.replace("  at = [3, 4]", "  at = [10, 21]"));
        let manifest: Manifest = toml::from_str(&out).unwrap();
        assert_eq!(manifest.controls[1].at, [10.0, 21.0]);
    }

    #[test]
    fn hid_buttons_go_to_every_match() {
        let text = [
            "id = \"dev\"",
            "name = \"Dev\"",
            "brand = \"Test\"",
            "[[match]]",
            "vid = 0x044F",
            "pid = 0x0440",
            "[[match]]",
            "vid = 0x044F",
            "name = \"Dev L\"",
            "[[hid-button]]",
            "report = 1",
            "byte = 63",
            "mask = 0x02",
            "button = 33",
        ]
        .join("\n");
        let manifest: Manifest = toml::from_str(&text).unwrap();
        let rules = manifest.hid_rules();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[1].name.as_deref(), Some("Dev L"));
        let b = &rules[0].buttons[0];
        assert_eq!(
            (b.report, b.byte, b.mask, b.value, b.button),
            (1, 63, 2, None, 33)
        );
        let saved = toml::to_string(&manifest).unwrap();
        assert!(saved.contains("[[hid-button]]"), "{saved}");
    }

    #[test]
    fn matching() {
        let by_name = Match {
            vid: 0x231D,
            pid: None,
            name: Some("Gladiator EVO R".into()),
        };
        assert_eq!(
            by_name.score(0x231D, 0x0200, " VKBsim Gladiator EVO R "),
            Some(1)
        );
        assert_eq!(
            by_name.score(0x231D, 0x3201, "VKBsim Gladiator EVO OT L"),
            None
        );
        assert_eq!(by_name.score(0x044F, 0x0200, "Gladiator EVO R"), None);
        let exact = Match {
            vid: 0x231D,
            pid: Some(0x0200),
            name: Some("gladiator".into()),
        };
        assert_eq!(
            exact.score(0x231D, 0x0200, "VKBsim Gladiator EVO R"),
            Some(3)
        );
        assert_eq!(exact.score(0x231D, 0x0201, "VKBsim Gladiator EVO R"), None);
        let vid_only = Match {
            vid: 0x231D,
            pid: None,
            name: None,
        };
        assert_eq!(vid_only.score(0x231D, 1, "x"), None);
    }
}
