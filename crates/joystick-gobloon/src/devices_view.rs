//! Devices page: live state of attached controllers merged with the profile's bindings.

use std::collections::{BTreeMap, HashMap, HashSet};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Margin, Rect, RichText, Sense, Stroke, Vec2,
};
use gob_core::{
    Action, ActionConfig, InputBinding, InputType, Layer, Profile, VirtualButton, same_device_name,
};
use gob_i18n::I18n;
use gob_input::{DeviceState, InputEvent};

use crate::action_editor::{Editor, Op};
use crate::profile_view::{LoadedProfile, action_tree};
use crate::style::{self, icon};
use gob_core::lanes::Shape;

const LIVE_WIDTH: f32 = 110.0;
/// Axis change (of -1..1) that counts as using the axis, like pressing a button.
const AXIS_MOVE: f32 = 0.25;
/// Width of the input name in the list.
const NAME_WIDTH: f32 = 104.0;

/// The order inputs are listed in: axes, hats, then buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Kind {
    Axis,
    Hat,
    Button,
    /// Keyboard key; the id is Gremlin's `extended << 8 | scan code`.
    Key,
    /// Key combination; the id is the combination's.
    Combo,
    /// Voice command; the id is the command's.
    Voice,
    /// Profile event; the id is [`gob_core::ProfileEvent::id`].
    Event,
    Other,
}

/// Input kind and its 1-based id, as in Gremlin profiles.
type Key = (Kind, u32);

/// The Voice tab's list: commands and groups in tree order with their depth, without what is in a
/// folded group, then the `bound` ones that are no command any more (their bindings are left).
fn voice_order(
    profile: &Profile,
    folded: &std::collections::HashSet<u32>,
    bound: impl Iterator<Item = Key>,
) -> Vec<(Key, usize)> {
    let mut hidden_below: Option<usize> = None;
    let mut order = Vec::new();
    for (depth, c) in profile.voice_tree() {
        if hidden_below.is_some_and(|d| depth > d) {
            continue;
        }
        hidden_below = (c.group && folded.contains(&c.id)).then_some(depth);
        order.push(((Kind::Voice, c.id), depth));
    }
    let gone = bound.filter(|k| k.0 != Kind::Voice || profile.voice_command(k.1).is_none());
    order.extend(gone.map(|k| (k, 0)));
    order
}

/// Unfolds the groups command or group `id` is in, so the list shows it.
fn reveal_voice(profile: &Profile, folded: &mut std::collections::HashSet<u32>, id: u32) {
    for group in profile.voice_groups_of(id) {
        folded.remove(&group.id);
    }
}

/// How far each level of voice groups is indented on the Voice tab.
const VOICE_INDENT: f32 = 18.0;

#[derive(Default)]
pub struct DevicesView {
    selected: Option<String>,
    /// Voice groups folded away on the Voice tab.
    voice_folded: std::collections::HashSet<u32>,
    /// The profile's voice groups, for this frame's cards.
    voice_groups: std::collections::HashSet<u32>,
    /// Voice commands and groups picked together (Ctrl or Shift click): "+ Group" puts them in a
    /// new group.
    voice_picked: Vec<u32>,
    /// Where a Shift click's range starts.
    voice_anchor: Option<u32>,
    /// Voice commands and groups taken with Ctrl+C or Ctrl+X, for Ctrl+V.
    voice_clip: Option<VoiceClip>,
    /// The virtual devices' names, for the chips of their mappings.
    vjoy_names: HashMap<u32, String>,
    /// The user picked the tab; otherwise a connected device is preferred.
    user_selected: bool,
    /// The tab left because its device went away (e.g. while SystemGobloon restarts) and the
    /// one shown instead: back to it when the device returns, unless another tab was picked.
    left: Option<(String, String)>,
    mode: Option<String>,
    scroll_to: Option<(String, Key)>,
    /// Axis value when it last counted as moved (per device and axis).
    axis_ref: HashMap<(std::sync::Arc<str>, u8), f32>,
    /// Device whose info window is open.
    info: Option<String>,
    /// JOYSTICK_GOBLOON_INFO was handled (debug builds).
    info_shown: bool,
    /// Selected input per device tab (the one the right panel edits).
    selected_input: HashMap<String, Key>,
    /// The mode icon was clicked: the app opens the modes window.
    pub open_modes: bool,
    /// HidHide state of connected devices (GUID -> hidden), filled by the app; devices
    /// without an entry have no eye icon.
    pub hidden: HashMap<String, bool>,
    /// Hidden devices other programs can still read another way, filled by the app.
    pub exposed: std::collections::HashSet<String>,
    /// Device hiding is on as a whole; while off the eyes are gray.
    pub hiding_on: bool,
    /// The eye icon was clicked: (device GUID, hide). The app applies it.
    pub hide_request: Option<(String, bool)>,
    /// GUIDs of connected devices with LED control (light-led), filled by the app.
    pub leds: std::collections::HashSet<String>,
    /// Experimental features (light-led) are on, filled by the app.
    pub experimental: bool,
    /// Voice commands are on (Settings), filled by the app: off, the Voice tab is gone.
    pub voice_on: bool,
    /// Panels (OSC) are on (Settings), filled by the app: off, the OSC tab is gone.
    pub osc_on: bool,
    /// Layer shown per (device tab, input).
    layer_sel: HashMap<(String, Key), Layer>,
    /// The modifiers button was clicked: the app opens the modifiers window.
    pub open_modifiers: bool,
    /// Curve edits keep curves monotonic (setting), filled by the app.
    pub monotonic_curves: bool,
    /// A right click on empty space of a curve chart inverts it (setting), filled by the app.
    pub curve_right_click_invert: bool,
    /// The user's saved curve presets (from the settings).
    pub curve_presets: Vec<crate::settings::SavedCurve>,
    /// The profile's logical device with its live values, filled by the app for each frame.
    pub logical: Option<DeviceState>,
    /// Voice commands of the running profile, filled by the app for each frame.
    pub voice: Option<gob_engine::VoiceStatus>,
    /// Configured virtual gamepads and how many the system can have, filled by the app.
    pub gamepads: Vec<gob_virtual::GamepadInfo>,
    pub max_gamepads: u32,
    /// Reading the keyboards for the Keyboard tab (allowed by the user on Linux).
    keyboard_access: crate::device_access::KeyboardAccess,
    /// A keyboard access request finished: (allowed or taken back, result). The app reports it.
    pub keyboard_result: Option<(bool, Result<(), String>)>,
    /// Reading every button of sticks the system passes on only some of.
    all_buttons: crate::device_access::AllButtons,
    /// An all buttons request finished. The app reports it.
    pub all_buttons_result: Option<Result<(), String>>,
    /// The system part is offered above (it reads every button too): no banner of our own, so
    /// the first start asks for the password once. Set by the app.
    pub system_part_offered: bool,
    /// A message for the status bar. The app shows it.
    pub status: Option<String>,
    /// The OSC tab.
    pub osc: crate::osc_view::OscTab,
    /// The lane editor is chosen (Settings), filled by the app.
    pub lane_editor: bool,
    /// The lane editor's state: made when it is switched on, dropped when off.
    lanes: Option<Box<crate::lanes_view::LanesState>>,
}

struct Tab<'a> {
    guid: &'a str,
    name: &'a str,
    live: Option<&'a DeviceState>,
    /// Profile device (different GUID, same name) whose bindings are shown on this live device.
    alias: Option<&'a str>,
    /// The profile's logical device: inputs come from the profile and can be edited.
    logical: bool,
}

impl Tab<'_> {
    /// The profile's bindings of `device` show on this tab: its GUID, or the profile device it
    /// is linked to by name.
    fn owns(&self, device: &str) -> bool {
        device.eq_ignore_ascii_case(self.guid)
            || self.alias.is_some_and(|a| device.eq_ignore_ascii_case(a))
    }
}

impl DevicesView {
    /// Pressing a button, moving a hat or clearly moving an axis selects its device tab and
    /// scrolls the list to the input, which the editor then shows (`focus` off: events are
    /// only drained). Inputs that are one of `modifiers` are skipped, so holding one keeps
    /// the page in place. Keys follow only on an open keyboard tab and with `keys` on.
    /// The follow is not a tab the user picked: a ghost tab still gives way to a live one.
    pub fn handle_events(
        &mut self,
        events: impl Iterator<Item = InputEvent>,
        devices: &[DeviceState],
        focus: bool,
        keys: bool,
        modifiers: &[gob_core::Modifier],
    ) {
        for event in events {
            // OSC messages also while not following: a listening OSC tab adds them.
            if let InputEvent::Osc { address, value } = event {
                self.osc.heard(address, value, focus);
                continue;
            }
            if !focus {
                continue;
            }
            let (device, key) = match event {
                InputEvent::Button {
                    device,
                    id,
                    pressed: true,
                } => (device, (Kind::Button, u32::from(id))),
                InputEvent::Hat {
                    device,
                    id,
                    direction: Some(_),
                } => (device, (Kind::Hat, u32::from(id))),
                // An axis counts once it really moved, not on jitter.
                InputEvent::Axis { device, id, value } => {
                    let reference = self.axis_ref.entry((device.clone(), id)).or_insert(value);
                    if (value - *reference).abs() < AXIS_MOVE {
                        continue;
                    }
                    *reference = value;
                    (device, (Kind::Axis, u32::from(id)))
                }
                // Typing must not switch tabs: keys only scroll an open keyboard tab.
                InputEvent::Key {
                    scan_code,
                    extended,
                    pressed: true,
                } => {
                    let id = gob_core::key_input_id(gob_core::Key {
                        scan_code,
                        extended,
                    });
                    let modifier = modifiers
                        .iter()
                        .any(|m| m.is_input(gob_core::KEYBOARD_GUID, "key", &id.to_string()));
                    if !modifier
                        && keys
                        && self.selected.as_deref() == Some(gob_core::KEYBOARD_GUID)
                    {
                        self.scroll_to = Some((gob_core::KEYBOARD_GUID.into(), (Kind::Key, id)));
                    }
                    continue;
                }
                _ => continue,
            };
            let (kind, id) = key;
            if devices
                .iter()
                .any(|d| *d.info.guid == *device && d.info.is_own())
                || (kind == Kind::Button
                    && modifiers
                        .iter()
                        .any(|m| m.is_input(&device, "button", &id.to_string())))
            {
                continue;
            }
            self.selected = Some(device.to_string());
            self.scroll_to = Some((device.to_string(), key));
        }
    }

    /// When a two-axis action's axis moves away from the shown input (which then loses the
    /// action), the page shows the input it moved to.
    fn follow_moved_axis(&mut self, profile: &Profile, ops: &[Op], device: &str, key: Key) {
        if key.0 != Kind::Axis {
            return;
        }
        let shown = (device.to_string(), key.1);
        let same = |a: &gob_core::AxisInput, b: &gob_core::AxisInput| {
            a.0.eq_ignore_ascii_case(&b.0) && a.1 == b.1
        };
        for op in ops {
            let Op::TwoAxisInput {
                action,
                slot,
                device,
                axis,
                ..
            } = op
            else {
                continue;
            };
            let Some(axes) = profile.two_axis_inputs(action) else {
                continue;
            };
            let i = usize::from(slot.clamp(&1, &2) - 1);
            let new = (device.clone(), *axis);
            if same(&axes[i], &shown) && !same(&axes[1 - i], &shown) && !same(&new, &shown) {
                let key = (Kind::Axis, *axis);
                log::debug!(
                    "two-axis action {action}: the editor follows it to {device} axis {axis}"
                );
                self.show_input(device, key);
            }
        }
    }

    /// Copies every action of an input's action sequence; the status bar says what.
    fn copy_input(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        profile: &Profile,
        cfg: &ActionConfig,
        behavior: InputType,
    ) {
        let tops: Vec<String> = profile
            .action(&cfg.root_action)
            .map(|r| r.child_ids().into_iter().map(String::from).collect())
            .unwrap_or_default();
        let names = crate::action_editor::copy_actions(ctx, i18n, profile, tops, behavior);
        if !names.is_empty() {
            self.status = Some(i18n.trf("status-copied", &[("actions", names.into())]));
        }
    }

    /// Selects tab `guid` (as picked by the user) and its input `key`, and scrolls the list
    /// to it.
    fn show_input(&mut self, guid: &str, key: Key) {
        self.selected = Some(guid.to_string());
        self.user_selected = true;
        self.selected_input.insert(guid.to_string(), key);
        self.scroll_to = Some((guid.to_string(), key));
    }

    /// The mode the page shows; before it was shown, the profile's startup or first mode.
    pub fn mode(&self, profile: &Profile) -> String {
        self.mode
            .clone()
            .filter(|m| profile.modes.iter().any(|x| &x.name == m))
            .or_else(|| profile.startup_mode())
            .or_else(|| profile.modes.first().map(|m| m.name.clone()))
            .unwrap_or_default()
    }

    /// Forget the selected mode (and copied voice commands), e.g. after loading another
    /// profile.
    pub fn reset_mode(&mut self) {
        self.mode = None;
        self.voice_clip = None;
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        profile: Option<&LoadedProfile>,
        devices: &[DeviceState],
        ops: &mut Vec<Op>,
        vjoy: &[gob_virtual::DeviceInfo],
    ) {
        if self.lane_editor != self.lanes.is_some() {
            self.lanes = self.lane_editor.then(Box::default);
        }
        self.show_page(ui, i18n, profile, devices, ops, vjoy);
        // An action card made a voice command or asked for its own: open it on the Voice tab.
        let mut open = None;
        ops.retain(|op| match op {
            Op::GoToVoice(id) => {
                open = Some(*id);
                false
            }
            Op::VoiceFromAction { id, .. } => {
                open = Some(*id);
                true
            }
            _ => true,
        });
        if let Some(id) = open {
            self.show_input(gob_core::VOICE_GUID, (Kind::Voice, id));
        }
    }

    fn show_page(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        profile: Option<&LoadedProfile>,
        devices: &[DeviceState],
        ops: &mut Vec<Op>,
        vjoy: &[gob_virtual::DeviceInfo],
    ) {
        self.vjoy_names = vjoy
            .iter()
            .map(|v| (v.id, crate::vjoy_view::device_name(i18n, v)))
            .collect();
        let logical = self.logical.take();
        let mut tabs: Vec<Tab> = devices
            .iter()
            .filter(|d| !d.info.is_own())
            .map(|d| Tab {
                guid: &d.info.guid,
                name: &d.info.name,
                live: Some(d),
                alias: None,
                logical: false,
            })
            .collect();
        let logical_name = i18n.tr("logical-device");
        let keyboard_name = i18n.tr("keyboard-device");
        let mouse_name = i18n.tr("mouse-device");
        let voice_name = i18n.tr("voice-device");
        let events_name = i18n.tr("events-device");
        let osc_name = i18n.tr("osc-device");
        if let Some(p) = profile {
            let known = |guid: &str| {
                p.profile
                    .devices
                    .iter()
                    .any(|d| d.id.eq_ignore_ascii_case(guid))
            };
            for d in &p.profile.devices {
                if gob_core::is_builtin_device(&d.id)
                    || tabs.iter().any(|t| t.guid.eq_ignore_ascii_case(&d.id))
                {
                    continue;
                }
                // Same stick on this PC under another GUID: show its bindings on the live tab.
                let mut same: Vec<usize> = (0..tabs.len())
                    .filter(|&i| {
                        let t = &tabs[i];
                        t.live.is_some()
                            && t.alias.is_none()
                            && !known(t.guid)
                            && same_device_name(t.name, &d.name)
                    })
                    .collect();
                if same.len() == 1 {
                    tabs[same.pop().unwrap()].alias = Some(&d.id);
                } else {
                    tabs.push(Tab {
                        guid: &d.id,
                        name: d.name.trim(),
                        live: None,
                        alias: None,
                        logical: false,
                    });
                }
            }
            // The keyboard (where keys can be inputs), the mouse, voice commands, then the
            // virtual (logical) device always last.
            if crate::platform::keyboard_bindings() {
                tabs.push(Tab {
                    guid: gob_core::KEYBOARD_GUID,
                    name: &keyboard_name,
                    live: None,
                    alias: None,
                    logical: false,
                });
                tabs.push(Tab {
                    guid: gob_core::MOUSE_GUID,
                    name: &mouse_name,
                    live: None,
                    alias: None,
                    logical: false,
                });
            }
            // Voice commands and panels only while switched on (their inputs stay in the
            // profile and do nothing).
            if self.voice_on {
                tabs.push(Tab {
                    guid: gob_core::VOICE_GUID,
                    name: &voice_name,
                    live: None,
                    alias: None,
                    logical: false,
                });
            }
            if self.osc_on {
                tabs.push(Tab {
                    guid: gob_core::OSC_GUID,
                    name: &osc_name,
                    live: None,
                    alias: None,
                    logical: false,
                });
            }
            tabs.push(Tab {
                guid: gob_core::EVENTS_GUID,
                name: &events_name,
                live: None,
                alias: None,
                logical: false,
            });
            tabs.push(Tab {
                guid: gob_core::LOGICAL_DEVICE_GUID,
                name: &logical_name,
                live: logical.as_ref(),
                alias: None,
                logical: true,
            });
        }
        // Debug builds: JOYSTICK_GOBLOON_TAB=keyboard | mouse | voice | events | logical opens that tab
        // at start (screenshots).
        if cfg!(debug_assertions) && self.selected.is_none() {
            let guid = match std::env::var("JOYSTICK_GOBLOON_TAB").as_deref() {
                Ok("keyboard") => Some(gob_core::KEYBOARD_GUID),
                Ok("mouse") => Some(gob_core::MOUSE_GUID),
                Ok("voice") => Some(gob_core::VOICE_GUID),
                Ok("events") => Some(gob_core::EVENTS_GUID),
                Ok("osc") => Some(gob_core::OSC_GUID),
                Ok("logical") => Some(gob_core::LOGICAL_DEVICE_GUID),
                _ => None,
            };
            if let Some(g) = guid.filter(|g| tabs.iter().any(|t| t.guid == *g)) {
                self.selected = Some(g.to_string());
                self.user_selected = true;
            }
        }
        // A message from a known OSC address shows its input, like a pressed button (a
        // button's release does not).
        if let (Some((address, value)), Some(p)) = (self.osc.used.take(), profile)
            && let Some(input) = p.profile.osc_input_at(&address)
            && !(input.kind == gob_core::OscKind::Button
                && value.is_some_and(|v| !gob_core::osc_pressed(v)))
        {
            let key = (osc_kind(input.kind), input.id);
            self.selected = Some(gob_core::OSC_GUID.to_string());
            self.scroll_to = Some((gob_core::OSC_GUID.to_string(), key));
        }
        let valid = self
            .selected
            .as_ref()
            .is_some_and(|s| tabs.iter().any(|t| t.guid == s));
        let on_ghost = tabs.iter().any(|t| {
            self.selected.as_deref() == Some(t.guid) && t.live.is_none() && !is_builtin(t)
        });
        if let Some((was, instead)) = &self.left
            && self.selected.as_ref() == Some(instead)
        {
            if tabs.iter().any(|t| t.guid == was && t.live.is_some()) {
                self.selected = self.left.take().map(|(was, _)| was);
            }
        } else {
            self.left = None;
        }
        if !valid || (!self.user_selected && on_ghost) {
            let first = tabs.iter().find(|t| t.live.is_some()).or(tabs.first());
            let instead = first.map(|t| t.guid.to_string());
            if let (Some(was), Some(instead)) = (self.selected.take(), instead.clone()) {
                self.left = Some((was, instead));
            }
            self.selected = instead;
        }
        if let Some(p) = profile {
            let modes = &p.profile.modes;
            if !self
                .mode
                .as_ref()
                .is_some_and(|m| modes.iter().any(|x| &x.name == m))
            {
                self.mode = p
                    .profile
                    .startup_mode()
                    .or_else(|| modes.first().map(|m| m.name.clone()));
            }
        }

        // Device tabs on the left (wrapping), the mode selector pinned to the right.
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let (Some(p), Some(mode)) = (profile, self.mode.as_mut()) {
                    // Modes with a colour of their own show in it.
                    let text = |m: &gob_core::Mode| match m.color {
                        Some([r, g, b]) => {
                            RichText::new(&m.name).color(egui::Color32::from_rgb(r, g, b))
                        }
                        None => RichText::new(&m.name),
                    };
                    let shown = p.profile.modes.iter().find(|m| &m.name == mode);
                    egui::ComboBox::from_id_salt("mode")
                        .selected_text(shown.map_or_else(|| RichText::new(mode.as_str()), text))
                        .show_ui(ui, |ui| {
                            for m in &p.profile.modes {
                                ui.selectable_value(mode, m.name.clone(), text(m));
                            }
                        });
                    if style::icon_button(ui, true, icon::STACK, &i18n.tr("modes-edit")).clicked() {
                        self.open_modes = true;
                    }
                    ui.separator();
                    // The modifiers, lit while their button is held (right to left: last first),
                    // after the button that edits them.
                    for m in p.profile.modifiers.iter().rev() {
                        modifier_chip(ui, i18n, m, &tabs);
                    }
                    let tip = i18n.tr("modifiers-edit");
                    if style::icon_button(ui, true, icon::ARROW_FAT_LINE_UP, &tip).clicked() {
                        self.open_modifiers = true;
                    }
                    ui.separator();
                }
                let tabs_layout = Layout::left_to_right(Align::Center).with_main_wrap(true);
                ui.with_layout(tabs_layout, |ui| {
                    for t in &tabs {
                        let selected = self.selected.as_deref() == Some(t.guid);
                        let (glyph, hint) = match (t.live, t.alias) {
                            _ if t.logical => (icon::CPU, Some("logical-device-tip")),
                            _ if is_keyboard(t) => (icon::KEYBOARD, Some("keyboard-tip")),
                            _ if is_mouse(t) => (icon::MOUSE, Some("mouse-tip")),
                            _ if is_voice(t) => (icon::MICROPHONE, Some("voice-tip")),
                            _ if is_events(t) => (icon::LIGHTNING, Some("events-tip")),
                            _ if is_osc(t) => (icon::BROADCAST, Some("osc-tip")),
                            (Some(_), Some(_)) => (icon::LINK, Some("device-linked")),
                            (Some(_), None) => (icon::JOYSTICK, None),
                            (None, _) => (icon::PLUGS, Some("device-disconnected")),
                        };
                        // Real devices (connected or from the profile) have an info icon
                        // inside their tab; connected ones known to HidHide also an eye.
                        let mut r = if !is_builtin(t) {
                            let info_tip = i18n.tr("device-info");
                            let hidden = self.hidden.get(t.guid).copied();
                            let eye_tip = crate::hidhide_view::eye_tip(
                                i18n,
                                hidden == Some(true),
                                self.hiding_on,
                            );
                            let led_tip = i18n.tr("device-leds");
                            let exposed_tip = i18n.tr("hidhide-exposed");
                            let mut icons = Vec::new();
                            if let Some(hidden) = hidden {
                                let (glyph, color) = style::eye(ui, hidden, self.hiding_on);
                                icons.push(style::TabIcon {
                                    glyph,
                                    color: Some(color),
                                    tip: &eye_tip,
                                });
                            }
                            if self.hiding_on && self.exposed.contains(t.guid) {
                                icons.push(style::TabIcon {
                                    glyph: icon::WARNING,
                                    color: Some(ui.visuals().warn_fg_color),
                                    tip: &exposed_tip,
                                });
                            }
                            // Shows only that light-led can drive it; clicking does nothing.
                            let leds = t.live.is_some() && self.leds.contains(t.guid);
                            if leds {
                                icons.push(style::TabIcon {
                                    glyph: icon::LIGHTBULB,
                                    color: None,
                                    tip: &led_tip,
                                });
                            }
                            let info_index = icons.len();
                            icons.push(style::TabIcon {
                                glyph: icon::INFO,
                                // The info icon is always in the accent green.
                                color: Some(style::accent(ui)),
                                tip: &info_tip,
                            });
                            let (r, clicked) =
                                style::tab_with_icons(ui, selected, glyph, t.name, &icons);
                            match (clicked, hidden) {
                                (Some(0), Some(hidden)) => {
                                    self.hide_request = Some((t.guid.to_string(), !hidden));
                                }
                                (Some(i), _) if i == info_index => {
                                    self.info = Some(t.guid.to_string());
                                }
                                _ => {}
                            }
                            r
                        } else {
                            style::tab(ui, selected, glyph, t.name)
                        };
                        if let Some(key) = hint {
                            r = r.on_hover_text(i18n.tr(key));
                        }
                        if r.clicked() {
                            self.selected = Some(t.guid.to_string());
                            self.user_selected = true;
                        }
                    }
                });
            });
            // Debug builds: JOYSTICK_GOBLOON_INFO=1 opens the first device's info at start (screenshots).
            if cfg!(debug_assertions)
                && !self.info_shown
                && std::env::var("JOYSTICK_GOBLOON_INFO").is_ok()
            {
                self.info_shown = true;
                self.info = tabs
                    .iter()
                    .find(|t| t.live.is_some())
                    .map(|t| t.guid.to_string());
            }
            self.info_window(ui.ctx(), i18n, &tabs);
        });
        ui.separator();

        let Some(tab) = tabs
            .iter()
            .find(|t| self.selected.as_deref() == Some(t.guid))
        else {
            crate::app::empty_state(ui, icon::JOYSTICK, &i18n.tr("no-devices-attached"));
            return;
        };

        let mut rows: BTreeMap<Key, Bound> = BTreeMap::new();
        // The logical device's rows come from the profile below; its live state only shows values.
        if let Some(d) = tab.live.filter(|_| !tab.logical) {
            rows.extend(
                d.info
                    .axes
                    .iter()
                    .map(|&a| ((Kind::Axis, u32::from(a)), Bound::None)),
            );
            rows.extend((1..=d.buttons.len() as u32).map(|b| ((Kind::Button, b), Bound::None)));
            rows.extend((1..=d.hats.len() as u32).map(|h| ((Kind::Hat, h), Bound::None)));
        }
        // The current mode and its parents, nearest first: the nearest binding wins.
        let chain = match (profile, &self.mode) {
            (Some(p), Some(mode)) => mode_chain(&p.profile, mode),
            _ => Vec::new(),
        };
        if let Some(p) = profile {
            for (depth, m) in chain.iter().enumerate() {
                for b in p
                    .profile
                    .inputs
                    .iter()
                    .filter(|b| tab.owns(&b.device_id) && &b.mode == m)
                {
                    let key = (binding_kind(b), b.input_id.parse().unwrap_or(0));
                    let slot = rows.entry(key).or_insert(Bound::None);
                    if matches!(slot, Bound::None) {
                        *slot = if depth == 0 {
                            Bound::Own(b)
                        } else {
                            Bound::Inherited(b)
                        };
                    }
                }
            }
        }

        // Logical inputs come from the profile; they are listed even when unbound.
        let mut labels: HashMap<Key, String> = HashMap::new();
        if let (true, Some(p)) = (tab.logical, profile) {
            for i in p.profile.logical_inputs() {
                let kind = logical_kind(i.input_type);
                rows.entry((kind, i.id)).or_insert(Bound::None);
                labels.insert((kind, i.id), i.label);
            }
        }
        // Voice commands too, named by their first phrase.
        if let (true, Some(p)) = (is_voice(tab), profile) {
            for c in &p.profile.voice_commands {
                rows.entry((Kind::Voice, c.id)).or_insert(Bound::None);
                if let Some(first) = c.phrases.first() {
                    labels.insert((Kind::Voice, c.id), first.clone());
                }
            }
        }
        // Key combinations, named by their keys.
        if let (true, Some(p)) = (is_keyboard(tab), profile) {
            for c in &p.profile.key_combos {
                rows.entry((Kind::Combo, c.id)).or_insert(Bound::None);
                labels.insert((Kind::Combo, c.id), combo_name(i18n, &c.keys));
            }
        }
        // OSC inputs, named by their address.
        if let (true, Some(p)) = (is_osc(tab), profile) {
            for i in &p.profile.osc_inputs {
                let key = (osc_kind(i.kind), i.id);
                rows.entry(key).or_insert(Bound::None);
                labels.insert(key, i.address.clone());
            }
        }
        // Mouse buttons, always all of them.
        if is_mouse(tab) {
            for b in gob_core::MouseButton::ALL {
                rows.entry((Kind::Button, b.input_id()))
                    .or_insert(Bound::None);
                labels.insert(
                    (Kind::Button, b.input_id()),
                    i18n.tr(crate::macro_editor::mouse_key(b)),
                );
            }
        }
        // Profile events, always all of them.
        if is_events(tab) {
            for e in gob_core::ProfileEvent::ALL {
                rows.entry((Kind::Event, e.id())).or_insert(Bound::None);
            }
        }
        let index = profile
            .map(|p| p.profile.action_index())
            .unwrap_or_default();
        let downs = profile
            .map(|p| down_owners(i18n, &p.profile, &chain, tab, &index))
            .unwrap_or_default();
        // A key that is only a down input has no binding of its own to list it. A connected
        // device lists its real inputs only.
        if tab.live.is_none() {
            for &key in downs.keys() {
                rows.entry(key).or_insert(Bound::None);
            }
        }

        // The selected input of this tab: kept per device, else the first row.
        let selected = self
            .selected_input
            .get(tab.guid)
            .copied()
            .filter(|k| rows.contains_key(k))
            .or_else(|| rows.keys().copied().find(|&k| debug_expanded(k)))
            .or_else(|| rows.keys().next().copied());

        // An input to show instead: the owner of a down input (its card's chip or the editor).
        let mut jump: Option<(String, Key)> = None;
        // Left: the inputs as cards. Right: the selected input's actions.
        egui::Panel::left(egui::Id::unique(("inputs", tab.guid)))
            .resizable(true)
            .default_size(420.0)
            .min_size(280.0)
            .show(ui, |ui| {
                self.list_tools(ui, i18n, profile, ops, tab, rows.is_empty());
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let order: Vec<(Key, usize)> = match (is_voice(tab), profile) {
                            (true, Some(p)) => {
                                if let Some((_, (Kind::Voice, id))) = &self.scroll_to {
                                    reveal_voice(&p.profile, &mut self.voice_folded, *id);
                                }
                                voice_order(&p.profile, &self.voice_folded, rows.keys().copied())
                            }
                            _ => rows.keys().map(|k| (*k, 0)).collect(),
                        };
                        self.voice_groups = profile
                            .map(|p| {
                                p.profile
                                    .voice_commands
                                    .iter()
                                    .filter(|c| c.group)
                                    .map(|c| c.id)
                                    .collect()
                            })
                            .unwrap_or_default();
                        // Picked ones that are gone or folded away are no longer picked.
                        if is_voice(tab) {
                            self.voice_picked
                                .retain(|id| order.iter().any(|(k, _)| *k == (Kind::Voice, *id)));
                        }
                        let visible: Vec<Key> = order.iter().map(|(k, _)| *k).collect();
                        for (key, depth) in order {
                            let Some(&bound) = rows.get(&key) else {
                                continue;
                            };
                            let label = labels.get(&key).map(String::as_str);
                            let is_sel = selected == Some(key)
                                || (key.0 == Kind::Voice
                                    && is_voice(tab)
                                    && self.voice_picked.contains(&key.1));
                            let marker = profile
                                .and_then(|p| card_marker(i18n, &p.profile, tab, key, bound));
                            let down = downs.get(&key).map_or(&[][..], Vec::as_slice);
                            let indent = Margin {
                                left: (depth as f32 * VOICE_INDENT) as i8,
                                ..Margin::ZERO
                            };
                            let clicked = egui::Frame::new()
                                .inner_margin(indent)
                                .show(ui, |ui| {
                                    self.card(
                                        ui, i18n, tab, key, bound, &index, label, is_sel, marker,
                                        down,
                                    )
                                })
                                .inner;
                            match clicked {
                                Some(CardClick::Select) => {
                                    if key.0 == Kind::Voice && is_voice(tab) {
                                        let held = ui.input(|i| i.modifiers);
                                        self.pick_voice(key.1, held, &visible, selected);
                                    }
                                    self.selected_input.insert(tab.guid.to_string(), key);
                                }
                                Some(CardClick::Owner(device, key)) => jump = Some((device, key)),
                                None => {}
                            }
                        }
                    });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(Margin::symmetric(10, 4)))
            .show(ui, |ui| {
                let Some(key) = selected else {
                    return;
                };
                let bound = rows.get(&key).copied().unwrap_or(Bound::None);
                let label = labels.get(&key).map(String::as_str);
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let down = downs.get(&key).map_or(&[][..], Vec::as_slice);
                        self.detail(
                            ui, i18n, profile, ops, vjoy, devices, tab, key, bound, &index, label,
                            down, &mut jump,
                        );
                    });
            });
        if let Some((device, input_type, id)) = crate::button_axis_editor::take_jump(ui.ctx()) {
            jump = Some((device, (type_kind(&input_type), id)));
        }
        if let Some((device, key)) = jump {
            match tabs.iter().find(|t| t.owns(&device)) {
                Some(t) => self.show_input(t.guid, key),
                None => {
                    log::debug!("input {device} {key:?} is on no tab of the Devices page");
                    self.status = Some(i18n.tr("input-not-shown"));
                }
            }
        }
    }

    /// Name, inputs, VID/PID, Windows joystick id and GUID of a device (copyable GUID).
    fn info_window(&mut self, ctx: &egui::Context, i18n: &I18n, tabs: &[Tab]) {
        let Some(guid) = self.info.clone() else {
            return;
        };
        let Some(tab) = tabs.iter().find(|t| t.guid == guid) else {
            self.info = None;
            return;
        };
        let mut open = true;
        let title = format!("{}  {}", icon::INFO, tab.name);
        let window = egui::Window::new(&title)
            .id(egui::Id::unique("device-info"))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center());
        style::dialog_window(ctx, window, &title, &mut open, |ui| {
            let none = || "—".to_string();
            let live = tab.live.map(|d| &d.info);
            let ids = live
                .map(|d| gob_input::joystick_ids(d.vendor_id, d.product_id))
                .unwrap_or_default();
            let rows: [(&str, String); 7] = [
                ("device-info-name", tab.name.to_string()),
                (
                    "device-info-axes",
                    live.map_or_else(none, |d| d.axes.len().to_string()),
                ),
                (
                    "device-info-buttons",
                    live.map_or_else(none, |d| d.buttons.to_string()),
                ),
                (
                    "device-info-hats",
                    live.map_or_else(none, |d| d.hats.to_string()),
                ),
                (
                    "device-info-vid",
                    live.map_or_else(none, |d| format!("{:04X}", d.vendor_id)),
                ),
                (
                    "device-info-pid",
                    live.map_or_else(none, |d| format!("{:04X}", d.product_id)),
                ),
                (
                    "device-info-joystick-id",
                    if ids.is_empty() {
                        none()
                    } else {
                        ids.iter()
                            .map(u32::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                ),
            ];
            egui::Grid::new("device-info-grid")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    for (key, value) in rows {
                        ui.label(RichText::new(i18n.tr(key)).weak());
                        ui.label(RichText::new(value).monospace());
                        ui.end_row();
                    }
                    ui.label(RichText::new(i18n.tr("device-info-guid")).weak());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tab.guid).monospace());
                        let tip = i18n.tr("device-info-copy");
                        if style::icon_button(ui, true, icon::COPY, &tip).clicked() {
                            ui.ctx().copy_text(tab.guid.to_string());
                        }
                    });
                    ui.end_row();
                });
            if tab.live.is_none() {
                ui.add_space(4.0);
                ui.label(RichText::new(i18n.tr("device-disconnected")).weak());
            }
        });
        if !open {
            self.info = None;
        }
    }

    /// Above the list: record a key (Keyboard tab) or add logical inputs (Logical device).
    /// The Voice tab's head: the inputs that listen (a click goes to one; a banner while none
    /// does) and the button adding a command.
    fn voice_tools(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        profile: &Profile,
        ops: &mut Vec<Op>,
    ) {
        let listening = profile.voice_inputs();
        if listening.is_empty() {
            crate::voice_view::no_button_banner(ui, i18n);
        }
        if let Some(status) = &self.voice {
            crate::voice_view::status(ui, i18n, profile, status);
        }
        for v in &listening {
            let b = &profile.inputs[v.binding];
            let key = (binding_kind(b), b.input_id.trim().parse().unwrap_or(0));
            let text = i18n.trf(
                "voice-button",
                &[
                    ("device", device_name(i18n, profile, &b.device_id).into()),
                    ("input", input_name(i18n, key, None).into()),
                ],
            );
            let link = ui.link(format!("{}  {text}", icon::MICROPHONE));
            if link.on_hover_text(i18n.tr("voice-button-go")).clicked() {
                let device = b.device_id.to_ascii_lowercase();
                self.selected_input.insert(device.clone(), key);
                self.selected = Some(device);
                self.user_selected = true;
                self.mode = Some(b.mode.clone());
            }
        }
        // New ones go into the selected group, or next to the selected command.
        let parent = self
            .selected_input
            .get(gob_core::VOICE_GUID)
            .filter(|k| k.0 == Kind::Voice)
            .and_then(|k| profile.voice_command(k.1))
            .and_then(|c| if c.group { Some(c.id) } else { c.parent });
        self.voice_clipboard(ui, i18n, profile, parent, ops);
        // What is made next gets the lowest free id: select it once it is there.
        let made = (Kind::Voice, profile.next_voice_command_id());
        let picked = self.voice_picked.len() >= 2;
        // Ctrl+G: a new group holding the selected ones, else what Ctrl+C or Ctrl+X took (copied
        // or moved into it), else an empty one.
        let ctrl_g = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::G);
        if !ui.ctx().text_edit_focused() && ui.input_mut(|i| i.consume_shortcut(&ctrl_g)) {
            if picked {
                ops.push(Op::GroupVoiceNodes(self.voice_picked.clone()));
            } else {
                ops.push(Op::AddVoiceNode {
                    parent,
                    group: true,
                });
                if let Some(clip) = &self.voice_clip {
                    let (ids, parent) = (clip.ids.clone(), Some(made.1));
                    if clip.cut {
                        ops.push(Op::MoveVoiceNodes { ids, parent });
                        self.voice_clip = None;
                    } else {
                        ops.push(Op::CopyVoiceNodes { ids, parent });
                    }
                }
            }
            self.select_voice(made);
        }
        ui.horizontal(|ui| {
            let add = format!("{} {}", icon::PLUS, i18n.tr("voice-add"));
            if ui.button(add).clicked() {
                ops.push(Op::AddVoiceNode {
                    parent,
                    group: false,
                });
                self.select_voice(made);
            }
            let add = format!("{} {}", icon::PLUS, i18n.tr("voice-add-group"));
            let tip = if picked {
                i18n.trf(
                    "voice-add-group-picked",
                    &[("n", self.voice_picked.len().into())],
                )
            } else {
                i18n.tr("voice-add-group-tip")
            };
            let tip = format!("{tip} (Ctrl+G)");
            if ui.button(add).on_hover_text(tip).clicked() {
                if picked {
                    ops.push(Op::GroupVoiceNodes(self.voice_picked.clone()));
                } else {
                    ops.push(Op::AddVoiceNode {
                        parent,
                        group: true,
                    });
                }
                self.select_voice(made);
            }
        });
        if profile.voice_commands.is_empty() {
            ui.label(RichText::new(i18n.tr("voice-empty")).weak());
        }
        ui.separator();
    }

    /// Ctrl+C or Ctrl+X (pointer over the list, or several selected) takes the selected voice
    /// commands and groups, Ctrl+V puts them into
    /// group `parent` (the selected one): copies without actions, or the cut ones moved with
    /// theirs. Not while a text field takes these keys; Ctrl+V of copied actions still pastes
    /// those.
    fn voice_clipboard(
        &mut self,
        ui: &egui::Ui,
        i18n: &I18n,
        profile: &Profile,
        parent: Option<u32>,
        ops: &mut Vec<Op>,
    ) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let marker = self
            .voice_clip
            .as_ref()
            .map(|c| c.marker.trim().to_string());
        // Ctrl+C and Ctrl+X take the commands with the pointer over their list, or several of
        // them selected; else they stay the input editor's (copying its actions). Taken from
        // the frame's events, so the editor does not act on them too.
        let over_list = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| ui.clip_rect().contains(p));
        let takes = over_list || self.voice_picked.len() >= 2;
        let (take, paste) = ui.input_mut(|i| {
            let mut take = None;
            let mut paste = false;
            i.events.retain(|e| match e {
                egui::Event::Copy if takes => {
                    take = Some(false);
                    false
                }
                egui::Event::Cut if takes => {
                    take = Some(true);
                    false
                }
                egui::Event::Paste(text) if marker.as_deref() == Some(text.trim()) => {
                    paste = true;
                    false
                }
                _ => true,
            });
            (take, paste)
        });
        if let Some(cut) = take {
            let shown = self
                .selected_input
                .get(gob_core::VOICE_GUID)
                .filter(|k| k.0 == Kind::Voice)
                .map(|k| k.1);
            let ids: Vec<u32> = if self.voice_picked.is_empty() {
                shown.into_iter().collect()
            } else {
                self.voice_picked.clone()
            };
            let ids: Vec<u32> = profile
                .voice_tree()
                .into_iter()
                .map(|(_, c)| c.id)
                .filter(|id| ids.contains(id))
                .collect();
            if !ids.is_empty() {
                let names: Vec<String> = ids
                    .iter()
                    .filter_map(|id| profile.voice_command(*id))
                    .map(|c| {
                        c.phrases
                            .first()
                            .cloned()
                            .unwrap_or_else(|| format!("#{}", c.id))
                    })
                    .collect();
                let marker = i18n.trf("voice-clip-text", &[("commands", names.join(", ").into())]);
                ui.ctx().copy_text(marker.clone());
                log::debug!(
                    "{} voice commands: {}",
                    if cut { "cut" } else { "copied" },
                    names.join(", ")
                );
                self.voice_clip = Some(VoiceClip { ids, cut, marker });
            }
        }
        if paste && let Some(clip) = &self.voice_clip {
            let ids = clip.ids.clone();
            if clip.cut {
                ops.push(Op::MoveVoiceNodes { ids, parent });
                // Moved once; a second Ctrl+V has nothing left to move.
                self.voice_clip = None;
            } else {
                ops.push(Op::CopyVoiceNodes { ids, parent });
            }
            if let Some(g) = parent {
                self.voice_folded.remove(&g);
            }
        }
    }

    /// Selects voice command or group `key` alone (the next frame finds it in the list, and
    /// unfolds the groups it is in).
    fn select_voice(&mut self, key: Key) {
        self.scroll_to = Some((gob_core::VOICE_GUID.to_string(), key));
        self.selected_input
            .insert(gob_core::VOICE_GUID.to_string(), key);
        self.voice_picked = vec![key.1];
        self.voice_anchor = Some(key.1);
    }

    /// A click on voice command or group `id`: alone, Ctrl toggles it among the picked, Shift
    /// picks the range from the last plain or Ctrl click (in the list as shown).
    fn pick_voice(
        &mut self,
        id: u32,
        held: egui::Modifiers,
        visible: &[Key],
        selected: Option<Key>,
    ) {
        let ids: Vec<u32> = visible
            .iter()
            .filter(|k| k.0 == Kind::Voice)
            .map(|k| k.1)
            .collect();
        // The one shown on the right counts as picked when Ctrl or Shift starts a selection.
        if self.voice_picked.is_empty()
            && let Some((Kind::Voice, shown)) = selected
        {
            self.voice_picked.push(shown);
            self.voice_anchor.get_or_insert(shown);
        }
        if held.shift {
            let anchor = self.voice_anchor.unwrap_or(id);
            let (a, b) = (
                ids.iter().position(|i| *i == anchor),
                ids.iter().position(|i| *i == id),
            );
            if let (Some(a), Some(b)) = (a, b) {
                self.voice_picked = ids[a.min(b)..=a.max(b)].to_vec();
            }
        } else if held.command {
            if let Some(pos) = self.voice_picked.iter().position(|i| *i == id) {
                self.voice_picked.remove(pos);
            } else {
                self.voice_picked.push(id);
            }
            self.voice_anchor = Some(id);
        } else {
            self.voice_picked = vec![id];
            self.voice_anchor = Some(id);
        }
    }

    fn list_tools(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        profile: Option<&LoadedProfile>,
        ops: &mut Vec<Op>,
        tab: &Tab,
        empty: bool,
    ) {
        if let Some(d) = tab.live
            && !self.system_part_offered
            && let Some(done) = self.all_buttons.banner(ui, i18n, &d.info)
        {
            self.all_buttons_result = Some(done);
        }
        let Some(p) = profile else { return };
        if is_voice(tab) {
            self.voice_tools(ui, i18n, &p.profile, ops);
        }
        if is_osc(tab)
            && let Some((kind, id)) = self.osc.tools(ui, i18n, &p.profile, ops)
        {
            self.show_input(gob_core::OSC_GUID, (osc_kind(kind), id));
        }
        if is_events(tab) {
            ui.label(RichText::new(i18n.tr("events-head")).weak());
            ui.separator();
        }
        if is_keyboard(tab) {
            if let Some(done) = self.keyboard_access.banner(ui, i18n) {
                self.keyboard_result = Some(done);
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(i18n.tr("keyboard-add")).weak());
                let field = egui::Id::unique("keyboard-add-key");
                if let Some(keys) = crate::key_capture::keys_field(ui, field, &[], i18n) {
                    let mode = self.mode.clone().unwrap_or_default();
                    // Keys recorded together are a combination; one key binds itself.
                    if keys.len() > 1 {
                        if keys.len() > gob_core::MAX_COMBO_KEYS {
                            self.status = Some(i18n.tr("combo-too-many"));
                        }
                        ops.push(Op::AddCombo { keys, mode });
                    } else {
                        for k in keys {
                            ops.push(Op::Bind {
                                device: gob_core::KEYBOARD_GUID.into(),
                                name: i18n.tr("keyboard-device"),
                                input_type: "key".into(),
                                input_id: gob_core::key_input_id(k).to_string(),
                                mode: mode.clone(),
                                layer: Layer::base(),
                                add: None,
                            });
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.keyboard_access.remove_button(ui, i18n);
                });
            });
            if empty {
                ui.label(RichText::new(i18n.tr("keyboard-empty")).weak());
            }
            ui.separator();
        }
        // The mouse is read with the keyboards: the same permission.
        if is_mouse(tab) {
            if let Some(done) = self.keyboard_access.banner(ui, i18n) {
                self.keyboard_result = Some(done);
            }
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.keyboard_access.remove_button(ui, i18n);
                });
            });
        }
        if tab.logical {
            ui.horizontal_wrapped(|ui| {
                for (ty, glyph, key, name) in [
                    (
                        InputType::Axis,
                        icon::ARROWS_OUT_LINE_HORIZONTAL,
                        "logical-add-axis",
                        "input-axis-kind",
                    ),
                    (
                        InputType::Button,
                        icon::CIRCLE,
                        "logical-add-button",
                        "input-button-kind",
                    ),
                    (
                        InputType::Hat,
                        icon::CROSSHAIR,
                        "logical-add-hat",
                        "input-hat-kind",
                    ),
                ] {
                    let text = format!("{} {} {glyph}", icon::PLUS, i18n.tr(name));
                    if ui.button(text).on_hover_text(i18n.tr(key)).clicked() {
                        ops.push(Op::AddLogicalInput(ty));
                    }
                }
            });
            if p.profile.logical_inputs().is_empty() {
                ui.label(RichText::new(i18n.tr("logical-empty")).weak());
            }
            ui.separator();
        }
    }

    /// One input in the list: name, live state and description on the first line, the
    /// actions on the second, then the Axis from buttons it moves down. Returns what was clicked.
    #[allow(clippy::too_many_arguments)]
    fn card(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        tab: &Tab,
        key: Key,
        bound: Bound,
        index: &HashMap<&str, &Action>,
        label: Option<&str>,
        selected: bool,
        // Lock and name of a modifier or the layers icon, with its tooltip.
        marker: Option<Marker>,
        downs: &[DownOwner],
    ) -> Option<CardClick> {
        let visuals = ui.visuals();
        let fill = if selected {
            // A light accent tint: the live bar's track uses faint_bg_color and must show.
            style::accent(ui).gamma_multiply(0.08)
        } else {
            Color32::TRANSPARENT
        };
        let stroke = if selected {
            Stroke::new(1.5_f32, style::accent(ui))
        } else {
            visuals.widgets.noninteractive.bg_stroke
        };
        let binding = match bound {
            Bound::Own(b) | Bound::Inherited(b) => Some(b),
            Bound::None => None,
        };
        let root = binding
            .and_then(|b| {
                b.configs
                    .iter()
                    .find(|c| c.layer.is_base())
                    .or(b.configs.first())
            })
            .and_then(|c| index.get(c.root_action.as_str()).copied());
        let inherited = matches!(bound, Bound::Inherited(_));
        // Where each down chip is: a click there shows the input the action belongs to.
        let mut down_chips: Vec<(Rect, usize)> = Vec::new();
        // Where a group's fold arrow is: found the same way, the card covers it.
        let mut fold_arrow: Option<Rect> = None;
        let mut fold_tip: Option<String> = None;
        let response = egui::Frame::new()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if key.0 == Kind::Voice && self.voice_groups.contains(&key.1) {
                        let folded = self.voice_folded.contains(&key.1);
                        let (caret, tip) = if folded {
                            (icon::CARET_RIGHT, "voice-group-unfold")
                        } else {
                            (icon::CARET_DOWN, "voice-group-fold")
                        };
                        let arrow = ui.label(RichText::new(caret).size(15.0));
                        fold_arrow = Some(arrow.rect.expand(2.0));
                        fold_tip = Some(i18n.tr(tip));
                        ui.label(RichText::new(icon::FOLDER_SIMPLE).size(15.0));
                    } else {
                        ui.label(RichText::new(key_glyph(key)).size(15.0));
                    }
                    // Fixed-width name column so the live bars line up.
                    let name = input_name(i18n, key, label);
                    let used = ui.label(RichText::new(name).strong()).rect.width();
                    ui.add_space((NAME_WIDTH - used).max(0.0));
                    if tab.live.is_some() {
                        live_widget(ui, tab.live, key);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match &marker {
                            Some(Marker::Modifier { tip, .. }) => {
                                ui.label(RichText::new(icon::LOCK_SIMPLE).weak())
                                    .on_hover_text(tip);
                            }
                            Some(Marker::Layers(tip)) => {
                                ui.label(RichText::new(icon::STACK_SIMPLE).weak())
                                    .on_hover_text(tip);
                            }
                            None => {}
                        }
                        if inherited {
                            let mode = binding.map(|b| b.mode.clone()).unwrap_or_default();
                            ui.label(RichText::new(icon::ARROW_BEND_UP_LEFT).weak())
                                .on_hover_text(
                                    i18n.trf("edit-inherited", &[("mode", mode.into())]),
                                );
                        }
                        if let Some(text) = root.and_then(description) {
                            ui.add(egui::Label::new(RichText::new(text).weak()).truncate());
                        }
                    });
                });
                // A modifier's name where an input's actions are shown.
                if let Some(Marker::Modifier { name, tip }) = &marker {
                    name_chip(ui, name, false).on_hover_text(tip);
                }
                let children: Vec<&Action> = root
                    .map(|root| {
                        root.child_ids()
                            .into_iter()
                            .filter_map(|id| index.get(id).copied())
                            .collect()
                    })
                    .unwrap_or_default();
                if !children.is_empty() || !downs.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        for a in children {
                            let glyph = crate::action_editor::kind_icon(&a.kind);
                            chip(ui, glyph, &chip_text(i18n, a, &self.vjoy_names), inherited);
                        }
                        let glyph = format!(
                            "{} {}",
                            crate::action_editor::kind_icon(gob_core::BUTTON_AXIS),
                            icon::ARROW_FAT_DOWN
                        );
                        for (i, d) in downs.iter().enumerate() {
                            let tip = format!(
                                "{}
{}",
                                i18n.trf("down-for", &[("input", d.name.clone().into())]),
                                i18n.tr("bax-decrease-show")
                            );
                            let r = chip(ui, &glyph, &tip, true);
                            if r.response.hovered() || r.inner.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            // The whole chip, border and padding too.
                            down_chips.push((r.response.rect, i));
                        }
                    });
                }
            })
            .response;
        let response = ui.interact(
            response.rect,
            ui.scope_id().with(("card", tab.guid, key)),
            Sense::click(),
        );
        if self
            .scroll_to
            .as_ref()
            .is_some_and(|(g, k)| g == tab.guid && *k == key)
        {
            // Only an input with a row is selected: the one being edited stays otherwise.
            response.scroll_to_me(Some(Align::Center));
            self.scroll_to = None;
            self.selected_input.insert(tab.guid.to_string(), key);
            ui.ctx().request_repaint();
        }
        ui.add_space(2.0);
        let at = ui.ctx().input(|i| i.pointer.interact_pos());
        let on_arrow = fold_arrow.is_some_and(|r| at.is_some_and(|p| r.contains(p)));
        let response = match fold_tip {
            Some(tip) if on_arrow => response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip),
            _ => response,
        };
        if !response.clicked() {
            return None;
        }
        if on_arrow {
            if !self.voice_folded.remove(&key.1) {
                self.voice_folded.insert(key.1);
            }
            return None;
        }
        let owner = down_chips
            .iter()
            .find(|(rect, _)| at.is_some_and(|p| rect.contains(p)))
            .map(|&(_, i)| &downs[i]);
        Some(match owner {
            Some(d) => CardClick::Owner(d.device.clone(), d.key),
            None => CardClick::Select,
        })
    }

    /// The selected input's editor (what used to open under its row).
    #[allow(clippy::too_many_arguments)]
    fn detail(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        profile: Option<&LoadedProfile>,
        ops: &mut Vec<Op>,
        vjoy: &[gob_virtual::DeviceInfo],
        inputs: &[DeviceState],
        tab: &Tab,
        key: Key,
        bound: Bound,
        index: &HashMap<&str, &Action>,
        // Logical device input label: editable, with a delete button.
        label: Option<&str>,
        // Axis from buttons actions this input moves down; a click on one sets `jump`.
        downs: &[DownOwner],
        jump: &mut Option<(String, Key)>,
    ) {
        // Bindings are written for the profile's device id (the alias when linked by name).
        let device = tab.alias.unwrap_or(tab.guid).to_string();
        let input_type = input_type_name(key.0);
        // Keys, voice commands and profile events act like buttons.
        let behavior = match key.0 {
            Kind::Key | Kind::Combo | Kind::Voice | Kind::Event => InputType::Button,
            _ => InputType::parse(input_type),
        };
        let mode = self.mode.clone().unwrap_or_default();
        let bind = |add, layer: &Layer| Op::Bind {
            device: device.clone(),
            name: tab.name.to_string(),
            input_type: input_type.into(),
            input_id: key.1.to_string(),
            mode: mode.clone(),
            layer: layer.clone(),
            add,
        };
        // Axes and hats can also run actions as a button.
        let as_button = matches!(behavior, InputType::Axis | InputType::Hat);
        // The lane editor's shape of the input: buttons, inputs that only fire, and axes
        // (sliders too) and hats with their ranges run as buttons.
        let lane_shape = match key.0 {
            Kind::Voice | Kind::Event => Some(Shape::Once),
            _ if behavior == InputType::Button => Some(Shape::Button),
            Kind::Axis | Kind::Hat => Some(Shape::Value),
            _ => None,
        };
        let hat = behavior == InputType::Hat;
        let lane_input = format!("{device}/{input_type}/{}/{mode}", key.1);
        let button_sequence = |layer: &Layer| {
            VirtualButton::default_for(behavior).map(|button| Op::AddButtonSequence {
                device: device.clone(),
                name: tab.name.to_string(),
                input_type: input_type.into(),
                input_id: key.1.to_string(),
                mode: mode.clone(),
                layer: layer.clone(),
                button: Some(button),
            })
        };
        // The sequence of an axis or hat that follows it, for one bound only for its ranges.
        let value_sequence = |layer: &Layer| Op::AddButtonSequence {
            device: device.clone(),
            name: tab.name.to_string(),
            input_type: input_type.into(),
            input_id: key.1.to_string(),
            mode: mode.clone(),
            layer: layer.clone(),
            button: None,
        };
        // An axis' or hat's ranges run as buttons, for its When bar.
        let ranges = |configs: &[ActionConfig], layer: &Layer| {
            let ranges: Vec<&ActionConfig> = configs
                .iter()
                .filter(|c| c.behavior() == InputType::Button)
                .collect();
            Some(crate::lanes_view::Ranges {
                count: ranges.len(),
                actions: ranges
                    .iter()
                    .filter_map(|c| p_action_count(profile, &c.root_action))
                    .sum(),
                add: button_sequence(layer)?,
                remove: ranges
                    .iter()
                    .map(|c| Op::RemoveSequence(c.root_action.clone()))
                    .collect(),
                hat,
            })
        };

        // Title: input name (a logical input's label is editable here); a voice command's
        // phrases and hold time instead.
        if let (Kind::Voice, Some(p)) = (key.0, profile)
            && let Some(command) = p.profile.voice_command(key.1)
        {
            crate::voice_view::command_editor(ui, i18n, &p.profile, command, ops);
        } else if let (true, Some(p)) = (is_osc(tab), profile)
            && let Some(input) = p
                .profile
                .osc_input(key.1)
                .filter(|i| osc_kind(i.kind) == key.0)
        {
            if let Some(text) = self.osc.input_editor(ui, i18n, &p.profile, input, ops) {
                self.status = Some(text);
            }
        } else if let (Kind::Combo, Some(p)) = (key.0, profile)
            && let Some(combo) = p.profile.key_combo(key.1)
        {
            // A combination's keys: record them again, or remove the combination.
            ui.horizontal(|ui| {
                ui.label(RichText::new(key_glyph(key)).size(18.0))
                    .on_hover_text(i18n.tr("combo-tip"));
                let field = egui::Id::unique(("combo-keys", combo.id));
                if let Some(keys) = crate::key_capture::keys_field(ui, field, &combo.keys, i18n) {
                    let taken = p.profile.key_combo_with(&keys).filter(|c| c.id != combo.id);
                    if keys.len() < 2 {
                        self.status = Some(i18n.tr("combo-too-few"));
                    } else if let Some(other) = taken {
                        let name = combo_name(i18n, &other.keys);
                        self.status = Some(i18n.trf("combo-taken", &[("keys", name.into())]));
                    } else {
                        if keys.len() > gob_core::MAX_COMBO_KEYS {
                            self.status = Some(i18n.tr("combo-too-many"));
                        }
                        ops.push(Op::SetComboKeys { id: combo.id, keys });
                    }
                }
                if style::icon_button(ui, true, icon::TRASH, &i18n.tr("combo-remove")).clicked() {
                    ops.push(Op::RemoveCombo(combo.id));
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(RichText::new(key_glyph(key)).size(18.0));
                match label {
                    Some(text) => {
                        let ty = InputType::parse(input_type);
                        // Edited text lives in egui memory; it is applied on Enter / focus loss.
                        let buf_id = egui::Id::unique(("logical-label", key));
                        let mut edited: String = ui
                            .data(|d| d.get_temp(buf_id))
                            .unwrap_or_else(|| text.to_string());
                        let r = ui.add_sized([200.0, 28.0], style::text_field(&mut edited));
                        if r.lost_focus() {
                            ui.data_mut(|d| d.remove::<String>(buf_id));
                            if edited.trim() != text {
                                ops.push(Op::RenameLogicalInput {
                                    input_type: ty,
                                    id: key.1,
                                    label: edited,
                                });
                            }
                        } else if r.has_focus() {
                            ui.data_mut(|d| d.insert_temp(buf_id, edited));
                        }
                        if style::icon_button(ui, true, icon::TRASH, &i18n.tr("logical-remove"))
                            .clicked()
                        {
                            ops.push(Op::RemoveLogicalInput {
                                input_type: ty,
                                id: key.1,
                            });
                        }
                    }
                    None => {
                        ui.heading(input_name(i18n, key, None));
                    }
                }
                if tab.live.is_some() {
                    live_widget(ui, tab.live, key);
                }
                if self.lanes.is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        crate::lanes_view::fold_all_buttons(ui, i18n);
                    });
                }
            });
        }
        ui.add_space(4.0);
        // Links to the inputs whose Axis from buttons this one moves down.
        for d in downs {
            let text = i18n.trf("down-for", &[("input", d.name.clone().into())]);
            let text = RichText::new(format!("{}  {text}", icon::ARROW_FAT_DOWN)).underline();
            let r = ui
                .add(egui::Label::new(text).sense(Sense::click()))
                .on_hover_text(i18n.tr("bax-decrease-show"))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() {
                *jump = Some((d.device.clone(), d.key));
            }
        }

        let Some(p) = profile else { return };
        // A modifier that blocks only switches layers: nothing to bind. One passed through
        // keeps its own actions.
        if let Some(m) = p
            .profile
            .modifier_at(&device, input_type, &key.1.to_string())
        {
            let text = i18n.trf(modifier_text(m), &[("name", m.name.clone().into())]);
            ui.label(RichText::new(format!("{}  {text}", icon::LOCK_SIMPLE)).weak());
            if !m.pass_through {
                return;
            }
        }
        let layer = self.layer_chips(ui, i18n, &p.profile, tab, key, bound);
        let in_layer = |b: &'_ InputBinding| -> Vec<ActionConfig> {
            b.configs
                .iter()
                .filter(|c| c.layer == layer)
                .cloned()
                .collect()
        };
        // Ctrl+C copies the shown input's actions, Ctrl+V pastes copied ones onto it (not
        // while a text field takes them).
        let own = match bound {
            Bound::Own(b) => in_layer(b).into_iter().next(),
            _ => None,
        };
        let (copy, paste) = if ui.ctx().text_edit_focused() {
            (false, None)
        } else {
            ui.input(|i| {
                let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
                let paste = i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(text) => Some(text.clone()),
                    _ => None,
                });
                (copy, paste)
            })
        };
        if copy && let Some(cfg) = &own {
            self.copy_input(ui.ctx(), i18n, &p.profile, cfg, behavior);
        }
        if let Some(text) = paste
            && let Some(clip) = crate::action_editor::clip(ui.ctx())
            && clip.marker.trim() == text.trim()
            && clip.behavior == behavior
        {
            let kind = crate::action_editor::AddKind::Paste(clip);
            ops.push(match &own {
                Some(cfg) => Op::Add {
                    parent: cfg.root_action.clone(),
                    group: "actions".into(),
                    action: kind,
                },
                None => bind(Some(kind), &layer),
            });
        }
        match bound {
            Bound::Own(b) if !in_layer(b).is_empty() => {
                let configs = in_layer(b);
                let root = configs.first().map(|c| c.root_action.clone());
                // Unbind on the right; the binding's description fills the rest of the row.
                let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y + 4.0);
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.allocate_ui_with_layout(row, layout, |ui| {
                    if style::icon_button(ui, true, icon::TRASH, &i18n.tr("edit-unbind")).clicked()
                    {
                        ops.push(Op::Unbind {
                            device: b.device_id.clone(),
                            input_type: b.input_type.clone(),
                            input_id: b.input_id.clone(),
                            mode: b.mode.clone(),
                            layer: layer.clone(),
                        });
                    }
                    if let Some(cfg) = configs.first()
                        && style::icon_button(ui, true, icon::COPY, &i18n.tr("edit-copy-input"))
                            .clicked()
                    {
                        self.copy_input(ui.ctx(), i18n, &p.profile, cfg, behavior);
                    }
                    // The binding's description: the root action's label, like Gremlin.
                    if let Some(root_id) = &root
                        && let Some(a) = p.profile.action(root_id)
                    {
                        let mut text = a
                            .label()
                            .filter(|l| *l != "None")
                            .unwrap_or_default()
                            .to_string();
                        let edit = style::EditableText::new(&mut text, ("binding-label", root_id))
                            .hint(i18n.tr("edit-binding-description"))
                            .panel();
                        if ui.add(edit).on_hover_text(i18n.tr("edit-rename")).changed() {
                            ops.push(Op::Set {
                                action: root_id.clone(),
                                name: "action-label".into(),
                                ty: "string".into(),
                                value: text,
                            });
                        }
                    }
                });
                if !layer.is_base() {
                    let mut additive = configs.iter().any(|c| c.additive);
                    if ui
                        .add(style::switch(&mut additive, i18n.tr("layer-additive")))
                        .on_hover_text(i18n.tr("layer-additive-tip"))
                        .changed()
                    {
                        ops.push(Op::SetLayerAdditive {
                            device: b.device_id.clone(),
                            input_type: b.input_type.clone(),
                            input_id: b.input_id.clone(),
                            mode: b.mode.clone(),
                            layer: layer.clone(),
                            additive,
                        });
                    }
                }
                // A stick button can run its press when it is held as the profile starts.
                if key.0 == Kind::Button && !tab.logical {
                    let mut send = configs.iter().any(|c| c.send_state);
                    if ui
                        .add(style::switch(&mut send, i18n.tr("send-state")))
                        .on_hover_text(i18n.tr("send-state-tip"))
                        .changed()
                    {
                        ops.push(Op::SetLayerSendState {
                            device: b.device_id.clone(),
                            input_type: b.input_type.clone(),
                            input_id: b.input_id.clone(),
                            mode: b.mode.clone(),
                            layer: layer.clone(),
                            send,
                        });
                    }
                }
                let axis_sequence = configs.iter().any(|c| c.behavior() == InputType::Axis);
                if !p.profile.modifiers.is_empty() && axis_sequence {
                    let mut keep = configs.iter().any(|c| c.keep_value);
                    if ui
                        .add(style::switch(&mut keep, i18n.tr("layer-keep-value")))
                        .on_hover_text(i18n.tr("layer-keep-value-tip"))
                        .changed()
                    {
                        ops.push(Op::SetLayerKeepValue {
                            device: b.device_id.clone(),
                            input_type: b.input_type.clone(),
                            input_id: b.input_id.clone(),
                            mode: b.mode.clone(),
                            layer: layer.clone(),
                            keep,
                        });
                    }
                }
                ui.add_space(4.0);
                let mut editor = Editor {
                    profile: &p.profile,
                    i18n,
                    ops,
                    behavior,
                    vjoy,
                    gamepads: &self.gamepads,
                    max_gamepads: self.max_gamepads,
                    inputs,
                    input: Some((&b.device_id, key.1)),
                    place: Some((&b.mode, &layer)),
                    roots: configs.iter().map(|c| c.root_action.as_str()).collect(),
                    leds: &self.leds,
                    experimental: self.experimental,
                    voice_on: self.voice_on,
                    osc_on: self.osc_on,
                    monotonic_curves: self.monotonic_curves,
                    curve_right_click_invert: self.curve_right_click_invert,
                    curve_presets: &self.curve_presets,
                    voice_links: Default::default(),
                    use_counts: Default::default(),
                    lane: None,
                };
                let first_op = editor.ops.len();
                let unbind = Op::Unbind {
                    device: b.device_id.clone(),
                    input_type: b.input_type.clone(),
                    input_id: b.input_id.clone(),
                    mode: b.mode.clone(),
                    layer: layer.clone(),
                };
                let values: Vec<&ActionConfig> = configs
                    .iter()
                    .filter(|c| c.behavior() != InputType::Button)
                    .collect();
                if lane_shape == Some(Shape::Value)
                    && values.len() <= 1
                    && let Some(lanes) = self.lanes.as_deref_mut()
                {
                    // An axis or hat: a When bar with its value lane and its ranges, each range
                    // with a When bar of its own.
                    let value = values.first().map(|c| c.root_action.as_str());
                    let mut shown = lanes_shown(
                        &p.profile,
                        &mode,
                        Shape::Value,
                        &lane_input,
                        &self.vjoy_names,
                        ui,
                    );
                    shown.ranges = ranges(&configs, &layer);
                    let place = crate::lanes_view::Place::Own {
                        root: value,
                        parent: mode_parent(&p.profile, &b.mode),
                        unbind: unbind.clone(),
                        add: Some(value_sequence(&layer)),
                    };
                    editor.behavior = behavior;
                    if !lanes.show(ui, &mut editor, &shown, place)
                        && let Some(value) = value
                    {
                        editor.container(ui, value, "actions", 0);
                    }
                    let mut count = 0;
                    for (n, cfg) in configs.iter().enumerate() {
                        if cfg.behavior() != InputType::Button {
                            continue;
                        }
                        count += 1;
                        ui.separator();
                        crate::lanes_view::range_header(ui, &mut editor, cfg, &b.input_type);
                        editor.behavior = InputType::Button;
                        let shown = lanes_shown(
                            &p.profile,
                            &mode,
                            Shape::Button,
                            &format!("{lane_input}/{n}"),
                            &self.vjoy_names,
                            ui,
                        );
                        let place = crate::lanes_view::Place::Own {
                            root: Some(&cfg.root_action),
                            parent: None,
                            unbind: unbind.clone(),
                            add: None,
                        };
                        if !lanes.show(ui, &mut editor, &shown, place) {
                            editor.container(ui, &cfg.root_action, "actions", 0);
                        }
                    }
                    if count > 0 && crate::lanes_view::add_range_clicked(ui, i18n, hat) {
                        editor.ops.extend(button_sequence(&layer));
                    }
                } else {
                    for (n, cfg) in configs.iter().enumerate() {
                        if n > 0 {
                            ui.separator();
                        }
                        if as_button {
                            editor.sequence_header(ui, cfg, &b.input_type, true, configs.len() > 1);
                        }
                        // Keys and voice commands act like buttons, also in profiles that
                        // stored their own input type as the behavior.
                        editor.behavior = match key.0 {
                            Kind::Key | Kind::Combo | Kind::Voice | Kind::Event => {
                                InputType::Button
                            }
                            _ => cfg.behavior(),
                        };
                        let place = crate::lanes_view::Place::Own {
                            root: Some(&cfg.root_action),
                            parent: mode_parent(&p.profile, &b.mode),
                            unbind: unbind.clone(),
                            add: None,
                        };
                        let shape = lane_shape.filter(|s| *s != Shape::Value);
                        let in_lanes = configs.len() == 1
                            && match (self.lanes.as_deref_mut(), shape) {
                                (Some(lanes), Some(shape)) => {
                                    let shown = lanes_shown(
                                        &p.profile,
                                        &mode,
                                        shape,
                                        &lane_input,
                                        &self.vjoy_names,
                                        ui,
                                    );
                                    lanes.show(ui, &mut editor, &shown, place)
                                }
                                _ => false,
                            };
                        if !in_lanes {
                            editor.container(ui, &cfg.root_action, "actions", 0);
                        }
                    }
                    if as_button {
                        ui.add_space(4.0);
                        if add_sequence_clicked(ui, i18n) {
                            editor.ops.extend(button_sequence(&layer));
                        }
                    }
                }
                self.follow_moved_axis(&p.profile, &ops[first_op..], &b.device_id, key);
            }
            Bound::Inherited(b) if !in_layer(b).is_empty() => {
                ui.label(
                    RichText::new(format!(
                        "{}  {}",
                        icon::ARROW_BEND_UP_LEFT,
                        i18n.trf("edit-inherited", &[("mode", b.mode.clone().into())])
                    ))
                    .weak(),
                );
                let configs = in_layer(b);
                // An axis or hat inherited with ranges keeps the list.
                let in_lanes = configs.len() == 1
                    && (lane_shape != Some(Shape::Value)
                        || configs[0].behavior() != InputType::Button)
                    && match (self.lanes.as_deref_mut(), lane_shape) {
                        (Some(lanes), Some(shape)) => {
                            let root = &configs[0].root_action;
                            let mut shown = lanes_shown(
                                &p.profile,
                                &mode,
                                shape,
                                &lane_input,
                                &self.vjoy_names,
                                ui,
                            );
                            if shape == Shape::Value {
                                shown.ranges = ranges(&configs, &layer);
                            }
                            let place = crate::lanes_view::Place::Inherited {
                                root,
                                from: &b.mode,
                                color: mode_color(&p.profile, &b.mode, ui),
                                take: bind(Some(take_over(&p.profile, root, behavior)), &layer),
                            };
                            let mut editor = Editor {
                                profile: &p.profile,
                                i18n,
                                ops,
                                behavior,
                                vjoy,
                                gamepads: &self.gamepads,
                                max_gamepads: self.max_gamepads,
                                inputs,
                                input: Some((&device, key.1)),
                                place: Some((&mode, &layer)),
                                roots: vec![root.as_str()],
                                leds: &self.leds,
                                experimental: self.experimental,
                                voice_on: self.voice_on,
                                osc_on: self.osc_on,
                                monotonic_curves: self.monotonic_curves,
                                curve_right_click_invert: self.curve_right_click_invert,
                                curve_presets: &self.curve_presets,
                                voice_links: Default::default(),
                                use_counts: Default::default(),
                                lane: None,
                            };
                            lanes.show(ui, &mut editor, &shown, place)
                        }
                        _ => false,
                    };
                if !in_lanes {
                    for cfg in &configs {
                        action_tree(ui, index, &cfg.root_action, 0);
                    }
                    ui.add_space(6.0);
                    let text = format!("{}  {}", icon::PENCIL_SIMPLE, i18n.tr("edit-override"));
                    if ui.button(text).clicked() {
                        ops.push(bind(None, &layer));
                    }
                }
            }
            _ => {
                ui.label(RichText::new(i18n.tr("edit-unbound")).weak());
                let mut editor = Editor {
                    profile: &p.profile,
                    i18n,
                    ops,
                    behavior,
                    vjoy,
                    gamepads: &self.gamepads,
                    max_gamepads: self.max_gamepads,
                    inputs,
                    input: Some((&device, key.1)),
                    place: Some((&mode, &layer)),
                    roots: Vec::new(),
                    leds: &self.leds,
                    experimental: self.experimental,
                    voice_on: self.voice_on,
                    osc_on: self.osc_on,
                    monotonic_curves: self.monotonic_curves,
                    curve_right_click_invert: self.curve_right_click_invert,
                    curve_presets: &self.curve_presets,
                    voice_links: Default::default(),
                    use_counts: Default::default(),
                    lane: None,
                };
                let in_lanes = match (self.lanes.as_deref_mut(), lane_shape) {
                    (Some(lanes), Some(shape)) => {
                        let mut shown = lanes_shown(
                            &p.profile,
                            &mode,
                            shape,
                            &lane_input,
                            &self.vjoy_names,
                            ui,
                        );
                        if shape == Shape::Value {
                            shown.ranges = ranges(&[], &layer);
                        }
                        let place = crate::lanes_view::Place::Unbound {
                            bind: bind(None, &layer),
                        };
                        lanes.show(ui, &mut editor, &shown, place)
                    }
                    _ => false,
                };
                if !in_lanes {
                    ui.horizontal(|ui| {
                        editor.add_menu(ui, None, |kind| bind(Some(kind), &layer));
                        if as_button && add_sequence_clicked(ui, i18n) {
                            editor.ops.extend(button_sequence(&layer));
                        }
                    });
                }
            }
        }
    }

    /// Layer chips above an input's actions when the profile has modifiers: the base, then every
    /// combination of modifiers. Returns the layer to show (the base without modifiers).
    fn layer_chips(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        profile: &Profile,
        tab: &Tab,
        key: Key,
        bound: Bound,
    ) -> Layer {
        if profile.modifiers.is_empty() {
            return Layer::base();
        }
        let names: Vec<&str> = profile.modifiers.iter().map(|m| m.name.as_str()).collect();
        let layers = all_layers(&names);
        let sel_key = (tab.guid.to_string(), key);
        let selected = self
            .layer_sel
            .get(&sel_key)
            .filter(|l| layers.contains(l))
            .cloned()
            .unwrap_or_default();
        let binding = match bound {
            Bound::Own(b) | Bound::Inherited(b) => Some(b),
            Bound::None => None,
        };
        ui.horizontal_wrapped(|ui| {
            for layer in &layers {
                let used = binding.is_some_and(|b| b.configs.iter().any(|c| c.layer == *layer));
                let (glyph, name) = if layer.is_base() {
                    (icon::SQUARE, i18n.tr("layer-base"))
                } else {
                    (icon::ARROW_FAT_LINE_UP, layer.to_string())
                };
                let caption = if used { format!("{name} •") } else { name };
                let tip = i18n.tr(if used { "layer-set" } else { "layer-empty" });
                if style::tab(ui, *layer == selected, glyph, &caption)
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.layer_sel.insert(sel_key.clone(), layer.clone());
                }
            }
        });
        ui.add_space(4.0);
        self.layer_sel
            .get(&sel_key)
            .filter(|l| layers.contains(l))
            .cloned()
            .unwrap_or(selected)
    }
}

/// "Add actions that run as a button" under an axis's or hat's actions, looking like the add
/// action button.
fn add_sequence_clicked(ui: &mut egui::Ui, i18n: &I18n) -> bool {
    ui.button(RichText::new(icon::RADIO_BUTTON).size(style::ICON_SIZE))
        .on_hover_text(i18n.tr("vb-add"))
        .clicked()
}

/// A modifier's name, filled with the accent while its button is held on the controller.
fn modifier_chip(ui: &mut egui::Ui, i18n: &I18n, m: &gob_core::Modifier, tabs: &[Tab]) {
    let button: u32 = m.input_id.trim().parse().unwrap_or(0);
    // The attached device, also when it stands in for the profile's device under another GUID.
    let tab = tabs.iter().find(|t| {
        t.guid.eq_ignore_ascii_case(&m.device_id)
            || t.alias
                .is_some_and(|a| a.eq_ignore_ascii_case(&m.device_id))
    });
    let held = tab
        .and_then(|t| t.live)
        .zip((button as usize).checked_sub(1))
        .and_then(|(d, i)| d.buttons.get(i).copied())
        .unwrap_or(false);
    let device = tab.map_or(m.device_id.as_str(), |t| t.name);
    let tip = format!(
        "{}: {}",
        device.trim(),
        i18n.trf("vjoy-button-n", &[("n", button.into())])
    );
    name_chip(ui, &m.name, held).on_hover_text(tip);
}

/// A modifier's name in a rounded frame, filled with the accent when `lit`.
fn name_chip(ui: &mut egui::Ui, name: &str, lit: bool) -> egui::Response {
    let accent = style::accent(ui);
    let (fill, stroke, text) = if lit {
        let text = RichText::new(name)
            .strong()
            .color(ui.visuals().extreme_bg_color);
        (accent, accent, text)
    } else {
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke.color;
        (Color32::TRANSPARENT, stroke, RichText::new(name).weak())
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(style::RADIUS)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| ui.label(text))
        .inner
}

/// The base layer, then every combination of `names`: singles first, then pairs, ...
fn all_layers(names: &[&str]) -> Vec<Layer> {
    let n = names.len().min(8);
    let mut masks: Vec<u32> = (0..1u32 << n).collect();
    masks.sort_by_key(|m| (m.count_ones(), *m));
    masks
        .into_iter()
        .map(|m| Layer::new((0..n).filter(|i| m & (1 << i) != 0).map(|i| names[i])))
        .collect()
}

/// Profile input type of a row kind.
fn input_type_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Axis => "axis",
        Kind::Hat => "hat",
        Kind::Key => "key",
        Kind::Voice => gob_core::VOICE_INPUT_TYPE,
        Kind::Event => gob_core::EVENT_INPUT_TYPE,
        Kind::Combo => gob_core::COMBO_INPUT_TYPE,
        Kind::Button | Kind::Other => "button",
    }
}

/// Right side of an input card.
enum Marker {
    /// The input is this modifier: a lock, and its name where actions are shown.
    Modifier { name: String, tip: String },
    /// The input has layers (the tooltip lists them).
    Layers(String),
}

/// What a modifier's card says about it: whether its own actions run.
fn modifier_text(m: &gob_core::Modifier) -> &'static str {
    if m.pass_through {
        "modifier-input-pass"
    } else {
        "modifier-input"
    }
}

/// The modifier marker on a modifier's card, the layers icon on an input with layers.
fn card_marker(
    i18n: &I18n,
    profile: &Profile,
    tab: &Tab,
    key: Key,
    bound: Bound,
) -> Option<Marker> {
    let device = tab.alias.unwrap_or(tab.guid);
    if let Some(m) = profile.modifier_at(device, input_type_name(key.0), &key.1.to_string()) {
        let tip = i18n.trf(modifier_text(m), &[("name", m.name.clone().into())]);
        return Some(Marker::Modifier {
            name: m.name.clone(),
            tip,
        });
    }
    let b = match bound {
        Bound::Own(b) | Bound::Inherited(b) => b,
        Bound::None => return None,
    };
    let mut layers: Vec<String> = b
        .configs
        .iter()
        .filter(|c| !c.layer.is_base())
        .map(|c| c.layer.to_string())
        .collect();
    layers.dedup();
    (!layers.is_empty())
        .then(|| Marker::Layers(i18n.trf("layers-tip", &[("layers", layers.join(", ").into())])))
}

/// Name like Gremlin shows it: X Axis ... Slider, Dial; Button 3; Hat 1; key name.
fn input_name(i18n: &I18n, (kind, id): Key, label: Option<&str>) -> String {
    if let Some(l) = label {
        return l.to_string();
    }
    match kind {
        Kind::Axis => axis_name(i18n, id),
        Kind::Button => i18n.trf("vjoy-button-n", &[("n", id.into())]),
        Kind::Hat => i18n.trf("vjoy-hat-n", &[("n", id.into())]),
        Kind::Key => crate::key_capture::name(gob_core::key_from_input_id(id), i18n),
        Kind::Voice => i18n.trf("voice-command-n", &[("n", id.into())]),
        Kind::Combo => i18n.trf("combo-n", &[("n", id.into())]),
        Kind::Event => event_name(i18n, id),
        Kind::Other => id.to_string(),
    }
}

/// Axis name by slot, the same on every page: X Axis ... Z Rotation, Slider, Dial; Axis 9 ...
pub fn axis_name(i18n: &I18n, slot: u32) -> String {
    if (1..=8).contains(&slot) {
        i18n.tr(&format!("vjoy-axis-{slot}"))
    } else {
        i18n.trf("viewer-axis", &[("n", slot.into())])
    }
}

/// The binding's description: the root action's label (Gremlin shows it there too).
fn description(root: &Action) -> Option<String> {
    root.label()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "None")
        .map(String::from)
}

/// Every description of a binding, once each: its configurations' root labels, then the texts
/// of the Description actions in their action trees.
pub(crate) fn binding_descriptions(
    index: &HashMap<&str, &Action>,
    binding: &gob_core::InputBinding,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |text: String| {
        if !out.contains(&text) {
            out.push(text);
        }
    };
    for cfg in &binding.configs {
        if let Some(text) = index
            .get(cfg.root_action.as_str())
            .and_then(|r| description(r))
        {
            add(text);
        }
    }
    for cfg in &binding.configs {
        let mut stack = vec![cfg.root_action.as_str()];
        let mut visited = HashSet::new();
        while let Some(id) = stack.pop() {
            let Some(action) = index.get(id).filter(|_| visited.insert(id)) else {
                continue;
            };
            // Children in order: the stack pops the last pushed first.
            stack.extend(action.child_ids().into_iter().rev());
            if let gob_core::ActionKind::Description { text } = action.kind() {
                let text = text.trim();
                if !text.is_empty() {
                    add(text.to_string());
                }
            }
        }
    }
    out
}

/// The chip's tooltip: the action's name, plus the target of a vJoy mapping
/// (e.g. "Map to virtual stick: JoyGob 1 A2") or the text of a description.
/// The parent of mode `mode`, if it has one.
fn mode_parent<'a>(profile: &'a Profile, mode: &str) -> Option<&'a str> {
    profile
        .modes
        .iter()
        .find(|m| m.name == mode)
        .and_then(|m| m.parent.as_deref())
}

/// A mode's colour, the accent when it has none.
fn mode_color(profile: &Profile, mode: &str, ui: &egui::Ui) -> egui::Color32 {
    profile
        .modes
        .iter()
        .find(|m| m.name == mode)
        .and_then(|m| m.color)
        .map_or_else(
            || style::accent(ui),
            |[r, g, b]| egui::Color32::from_rgb(r, g, b),
        )
}

/// What the lane editor draws for the shown input.
fn lanes_shown<'a>(
    profile: &Profile,
    mode: &'a str,
    shape: gob_core::lanes::Shape,
    input: &str,
    vjoy_names: &'a HashMap<u32, String>,
    ui: &egui::Ui,
) -> crate::lanes_view::Shown<'a> {
    crate::lanes_view::Shown {
        input: input.to_string(),
        shape,
        mode,
        color: mode_color(profile, mode, ui),
        vjoy_names,
        ranges: None,
    }
}

/// How many actions a sequence's root holds directly.
fn p_action_count(profile: Option<&LoadedProfile>, root: &str) -> Option<usize> {
    Some(profile?.profile.action(root)?.children("actions").len())
}

/// Copies of an inherited binding's actions, to make them the shown mode's own.
fn take_over(profile: &Profile, root: &str, behavior: InputType) -> crate::action_editor::AddKind {
    let tops = profile
        .action(root)
        .map(|a| a.children("actions"))
        .unwrap_or_default();
    let actions = profile.subtree(&tops);
    crate::action_editor::AddKind::Paste(std::sync::Arc::new(crate::action_editor::Clip {
        tops,
        actions,
        behavior,
        names: String::new(),
        marker: String::new(),
    }))
}

pub(crate) fn chip_text(i18n: &I18n, a: &Action, vjoy_names: &HashMap<u32, String>) -> String {
    let key = format!("kind-{}", a.kind);
    let name = i18n.tr(&key);
    let name = if name == key { a.kind.clone() } else { name };
    if let gob_core::ActionKind::MapToVjoy {
        device,
        input_type,
        input_id,
        ..
    } = a.kind()
    {
        let t = match input_type {
            InputType::Axis => "A",
            InputType::Hat => "H",
            _ => "B",
        };
        let device = vjoy_names
            .get(&device)
            .cloned()
            .unwrap_or_else(|| i18n.trf("vjoy-device-n", &[("n", device.into())]));
        return format!("{name}: {device} {t}{input_id}");
    }
    if let gob_core::ActionKind::MapToGamepad {
        gamepad, control, ..
    } = a.kind()
    {
        let pad = i18n.trf("gamepad-n", &[("n", gamepad.into())]);
        return format!("{name}: {pad} {}", i18n.tr(&format!("pad-{control}")));
    }
    if let gob_core::ActionKind::Description { text } = a.kind() {
        let text = text.trim();
        if !text.is_empty() {
            return format!("{name}: {text}");
        }
    }
    name
}

/// What a click on an input's card asks for.
enum CardClick {
    Select,
    /// Show this input (profile device id): the one a down chip's action belongs to.
    Owner(String, Key),
}

/// An action of a binding: its icon in a small frame, the name as tooltip.
fn chip(
    ui: &mut egui::Ui,
    glyph: &str,
    tooltip: &str,
    weak: bool,
) -> egui::InnerResponse<egui::Response> {
    let visuals = ui.visuals();
    let text = RichText::new(glyph).size(style::ICON_SIZE - 2.0);
    let text = if weak { text.weak() } else { text };
    egui::Frame::new()
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(3)
        .inner_margin(Margin::symmetric(4, 1))
        // The label takes the hover, so the tooltip goes on it.
        .show(ui, |ui| ui.label(text).on_hover_text(tooltip))
}

#[derive(Clone, Copy)]
enum Bound<'a> {
    None,
    Own(&'a InputBinding),
    /// Bound in an ancestor mode and used through inheritance.
    Inherited(&'a InputBinding),
}

/// A row's icon: its kind's, each profile event its own.
fn key_glyph((kind, id): Key) -> &'static str {
    use gob_core::ProfileEvent;
    match (kind, ProfileEvent::from_id(id)) {
        (Kind::Event, Some(ProfileEvent::Start)) => icon::PLAY,
        (Kind::Event, Some(ProfileEvent::Stop)) => icon::STOP,
        (Kind::Event, Some(ProfileEvent::Enter)) => icon::SIGN_IN,
        (Kind::Event, Some(ProfileEvent::Leave)) => icon::SIGN_OUT,
        _ => kind_glyph(kind),
    }
}

fn kind_glyph(kind: Kind) -> &'static str {
    match kind {
        Kind::Axis => icon::ARROWS_OUT_LINE_HORIZONTAL,
        Kind::Button => icon::RADIO_BUTTON,
        Kind::Hat => icon::ARROWS_OUT_CARDINAL,
        Kind::Key => icon::KEYBOARD,
        Kind::Voice => icon::MICROPHONE,
        Kind::Combo => icon::COMMAND,
        Kind::Event => icon::LIGHTNING,
        Kind::Other => icon::QUESTION,
    }
}

/// Fixed-width live indicator so the binding summaries line up.
fn live_widget(ui: &mut egui::Ui, live: Option<&DeviceState>, (kind, id): Key) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(LIVE_WIDTH, 16.0), Sense::hover());
    let Some(d) = live else { return };
    let i = id.saturating_sub(1) as usize;
    let accent = style::accent(ui);
    let faint = ui.visuals().faint_bg_color;
    let weak = ui.visuals().weak_text_color();
    let painter = ui.painter();
    let anchor = rect.left_center() + Vec2::new(8.0, 0.0);
    match kind {
        Kind::Axis => {
            let value = d.axis(id as u8).unwrap_or(0.0);
            let bar = Rect::from_min_size(
                rect.left_center() - Vec2::new(0.0, 4.0),
                Vec2::new(LIVE_WIDTH - 10.0, 8.0),
            );
            painter.rect_filled(bar, 4.0, faint);
            let center = bar.center().x;
            let end = center + value * bar.width() / 2.0;
            let fill = Rect::from_x_y_ranges(center.min(end)..=center.max(end), bar.y_range());
            painter.rect_filled(fill, 2.0, accent);
            painter.line_segment(
                [bar.center_top(), bar.center_bottom()],
                Stroke::new(1.0_f32, weak),
            );
        }
        Kind::Button => {
            let pressed = d.buttons.get(i).copied().unwrap_or(false);
            let fill = if pressed {
                accent
            } else {
                Color32::TRANSPARENT
            };
            painter.circle(
                anchor,
                6.0,
                fill,
                Stroke::new(1.5_f32, if pressed { accent } else { weak }),
            );
        }
        Kind::Hat => {
            let direction = d.hats.get(i).copied().flatten();
            let color = if direction.is_some() { accent } else { weak };
            painter.text(
                anchor,
                Align2::CENTER_CENTER,
                hat_glyph(direction),
                FontId::proportional(16.0),
                color,
            );
        }
        // Keys have no live state shown here; their row lights up when pressed.
        Kind::Key | Kind::Combo | Kind::Voice | Kind::Event | Kind::Other => {}
    }
}

pub(crate) fn hat_glyph(direction: Option<u16>) -> &'static str {
    const ARROWS: [&str; 8] = [
        icon::ARROW_UP,
        icon::ARROW_UP_RIGHT,
        icon::ARROW_RIGHT,
        icon::ARROW_DOWN_RIGHT,
        icon::ARROW_DOWN,
        icon::ARROW_DOWN_LEFT,
        icon::ARROW_LEFT,
        icon::ARROW_UP_LEFT,
    ];
    match direction {
        Some(d) => ARROWS[((usize::from(d) + 2250) / 4500) % 8],
        None => icon::CIRCLE,
    }
}

/// Debug builds: `JOYSTICK_GOBLOON_EXPAND=axis1` (or button3, hat1) opens that row at start, for
/// screenshot checks of editors without clicking.
fn debug_expanded((kind, id): Key) -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    let name = match kind {
        Kind::Axis => "axis",
        Kind::Button => "button",
        Kind::Hat => "hat",
        Kind::Key => "key",
        Kind::Voice => "voice",
        Kind::Combo => "combo",
        Kind::Event => "event",
        Kind::Other => "other",
    };
    std::env::var("JOYSTICK_GOBLOON_EXPAND").is_ok_and(|v| v == format!("{name}{id}"))
}

fn is_keyboard(tab: &Tab) -> bool {
    tab.guid == gob_core::KEYBOARD_GUID
}

/// Voice commands and groups taken by Ctrl+C or Ctrl+X ([`DevicesView::voice_clipboard`]).
struct VoiceClip {
    /// In tree order.
    ids: Vec<u32>,
    /// Ctrl+X: Ctrl+V moves them with their actions; else it copies them without.
    cut: bool,
    /// Put on the system clipboard; Ctrl+V pastes them while it is still there.
    marker: String,
}

fn is_voice(tab: &Tab) -> bool {
    tab.guid == gob_core::VOICE_GUID
}

fn is_mouse(tab: &Tab) -> bool {
    tab.guid == gob_core::MOUSE_GUID
}

fn is_events(tab: &Tab) -> bool {
    tab.guid == gob_core::EVENTS_GUID
}

fn is_osc(tab: &Tab) -> bool {
    tab.guid == gob_core::OSC_GUID
}

/// The kind of input an OSC input is listed as.
fn osc_kind(kind: gob_core::OscKind) -> Kind {
    match kind {
        gob_core::OscKind::Axis => Kind::Axis,
        gob_core::OscKind::Button => Kind::Button,
    }
}

/// The tab of one of the program's own devices, not a controller.
fn is_builtin(tab: &Tab) -> bool {
    tab.logical || gob_core::is_builtin_device(tab.guid)
}

/// The kind of input a binding is for.
fn binding_kind(b: &InputBinding) -> Kind {
    type_kind(&b.input_type)
}

/// A logical input's kind: an axis, a hat, else a button.
fn logical_kind(input_type: InputType) -> Kind {
    match input_type {
        InputType::Axis => Kind::Axis,
        InputType::Hat => Kind::Hat,
        _ => Kind::Button,
    }
}

fn type_kind(input_type: &str) -> Kind {
    match InputType::parse(input_type) {
        InputType::Axis => Kind::Axis,
        InputType::Button => Kind::Button,
        InputType::Hat => Kind::Hat,
        InputType::Other if input_type.trim() == "key" => Kind::Key,
        InputType::Other if input_type.trim() == gob_core::VOICE_INPUT_TYPE => Kind::Voice,
        InputType::Other if input_type.trim() == gob_core::COMBO_INPUT_TYPE => Kind::Combo,
        InputType::Other if input_type.trim() == gob_core::EVENT_INPUT_TYPE => Kind::Event,
        InputType::Other => Kind::Other,
    }
}

/// `mode`, then its parent, the parent's parent ...: where the bindings of `mode` come from,
/// nearest first.
fn mode_chain(profile: &Profile, mode: &str) -> Vec<String> {
    let mut chain = vec![mode.to_string()];
    while let Some(parent) = profile
        .modes
        .iter()
        .find(|m| Some(&m.name) == chain.last())
        .and_then(|m| m.parent.clone())
        .filter(|par| !chain.contains(par))
    {
        chain.push(parent);
    }
    chain
}

/// An Axis from buttons whose down input is on the shown device.
struct DownOwner {
    /// Profile device id and input of the binding the action belongs to.
    device: String,
    key: Key,
    /// "Button 3 (Throttle)", with the device and the layer when they are not this card's.
    name: String,
}

/// A profile event's name by its input id.
pub(crate) fn event_name(i18n: &I18n, id: u32) -> String {
    match gob_core::ProfileEvent::from_id(id) {
        Some(gob_core::ProfileEvent::Start) => i18n.tr("event-start"),
        Some(gob_core::ProfileEvent::Stop) => i18n.tr("event-stop"),
        Some(gob_core::ProfileEvent::Enter) => i18n.tr("event-enter"),
        Some(gob_core::ProfileEvent::Leave) => i18n.tr("event-leave"),
        None => id.to_string(),
    }
}

/// A key combination as the Keyboard tab names it: "Left Ctrl + F1".
pub(crate) fn combo_name(i18n: &I18n, keys: &[gob_core::Key]) -> String {
    keys.iter()
        .map(|k| crate::key_capture::name(*k, i18n))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// The label a card shows instead of the input's name: a logical input's, a voice command's
/// first phrase.
fn input_label(profile: &Profile, device: &str, (kind, id): Key) -> Option<String> {
    if device.eq_ignore_ascii_case(gob_core::LOGICAL_DEVICE_GUID) {
        return profile
            .logical_inputs()
            .into_iter()
            .find(|i| logical_kind(i.input_type) == kind && i.id == id)
            .map(|i| i.label);
    }
    if kind == Kind::Voice {
        return profile
            .voice_commands
            .iter()
            .find(|c| c.id == id)
            .and_then(|c| c.phrases.first().cloned());
    }
    None
}

/// The down inputs of Axis from buttons actions that are on `tab`, each with the inputs whose
/// action it is: the bindings that apply in the modes of `chain` (nearest first), every layer.
fn down_owners(
    i18n: &I18n,
    profile: &Profile,
    chain: &[String],
    tab: &Tab,
    index: &HashMap<&str, &Action>,
) -> HashMap<Key, Vec<DownOwner>> {
    let mut owners: HashMap<Key, Vec<DownOwner>> = HashMap::new();
    // Most profiles have none: no need to walk the bindings then.
    let any = profile.library.iter().any(|a| {
        gob_core::ButtonAxis::of(a)
            .and_then(|a| a.decrease)
            .is_some_and(|d| tab.owns(&d.device))
    });
    if !any {
        return owners;
    }
    let mut seen: HashSet<(String, Key)> = HashSet::new();
    for mode in chain {
        for b in profile.inputs.iter().filter(|b| &b.mode == mode) {
            let key = (binding_kind(b), b.input_id.parse().unwrap_or(0));
            // A nearer mode's binding of the same input hides this one; this tab's GUID and
            // its linked profile device count as one device, as for the cards.
            let device = if tab.owns(&b.device_id) {
                String::new()
            } else {
                b.device_id.to_ascii_lowercase()
            };
            if !seen.insert((device, key)) {
                continue;
            }
            for cfg in &b.configs {
                let mut stack = vec![cfg.root_action.as_str()];
                let mut visited = HashSet::new();
                while let Some(id) = stack.pop() {
                    let Some(action) = index.get(id).filter(|_| visited.insert(id)) else {
                        continue;
                    };
                    stack.extend(action.child_ids());
                    let Some(down) = gob_core::ButtonAxis::of(action).and_then(|a| a.decrease)
                    else {
                        continue;
                    };
                    if !tab.owns(&down.device) {
                        continue;
                    }
                    let label = input_label(profile, &b.device_id, key);
                    let mut name = input_name(i18n, key, label.as_deref());
                    if !tab.owns(&b.device_id) {
                        name = format!("{}: {name}", device_name(i18n, profile, &b.device_id));
                    }
                    let label = index
                        .get(cfg.root_action.as_str())
                        .and_then(|r| description(r));
                    if let Some(label) = label {
                        name = format!("{name} ({label})");
                    }
                    if !cfg.layer.is_base() {
                        name = format!("{name}, {}", cfg.layer);
                    }
                    owners
                        .entry((type_kind(&down.input_type), down.id))
                        .or_default()
                        .push(DownOwner {
                            device: b.device_id.clone(),
                            key,
                            name,
                        });
                }
            }
        }
    }
    owners
}

/// A profile device's name as the tabs show it.
pub(crate) fn device_name(i18n: &I18n, profile: &Profile, guid: &str) -> String {
    if guid.eq_ignore_ascii_case(gob_core::KEYBOARD_GUID) {
        return i18n.tr("keyboard-device");
    }
    if guid.eq_ignore_ascii_case(gob_core::MOUSE_GUID) {
        return i18n.tr("mouse-device");
    }
    if guid.eq_ignore_ascii_case(gob_core::LOGICAL_DEVICE_GUID) {
        return i18n.tr("logical-device");
    }
    if guid.eq_ignore_ascii_case(gob_core::VOICE_GUID) {
        return i18n.tr("voice-device");
    }
    if guid.eq_ignore_ascii_case(gob_core::EVENTS_GUID) {
        return i18n.tr("events-device");
    }
    if guid.eq_ignore_ascii_case(gob_core::OSC_GUID) {
        return i18n.tr("osc-device");
    }
    profile
        .devices
        .iter()
        .find(|d| d.id.eq_ignore_ascii_case(guid))
        .map_or_else(|| guid.to_string(), |d| d.name.trim().to_string())
}

#[cfg(test)]
mod tests;
