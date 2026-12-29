//! Modifiers window: name the buttons that, while held, switch the inputs to another layer of
//! actions (see `gob_core::modifier`). A button is assigned by pressing it: a controller's
//! button, a keyboard key or a mouse button. Each modifier blocks its input (its own actions do
//! not run, keys and clicks do not reach other programs) unless switched to pass it through.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Receiver;

use eframe::egui::{self, RichText};
use gob_core::{Modifier, Profile};
use gob_i18n::I18n;
use gob_input::{DeviceState, InputEvent};

use crate::style::{self, icon};

/// A pressed input that can be a modifier.
#[derive(Clone, PartialEq, Debug)]
pub struct Pressed {
    pub device: String,
    /// Lists a controller in the profile; empty for the keyboard and the mouse.
    pub device_name: String,
    /// `button` or `key`.
    pub input_type: String,
    pub input_id: String,
}

pub enum ModifierOp {
    /// Adds a modifier on an input.
    Add {
        name: String,
        input: Pressed,
    },
    Rename {
        old: String,
        new: String,
    },
    SetInput {
        name: String,
        input: Pressed,
    },
    PassThrough {
        name: String,
        on: bool,
    },
    Remove(String),
}

pub fn apply(p: &mut Profile, op: ModifierOp) {
    let list_device = |p: &mut Profile, device: &str, name: String| {
        if !gob_core::is_builtin_device(device)
            && !p.devices.iter().any(|d| d.id.eq_ignore_ascii_case(device))
        {
            p.devices.push(gob_core::Device {
                id: device.into(),
                name,
            });
        }
    };
    match op {
        ModifierOp::Add { name, input } => {
            list_device(p, &input.device, input.device_name);
            p.add_modifier(Modifier {
                name,
                device_id: input.device,
                input_type: input.input_type,
                input_id: input.input_id,
                pass_through: false,
            });
        }
        ModifierOp::Rename { old, new } => {
            p.rename_modifier(&old, new.trim());
        }
        ModifierOp::SetInput { name, input } => {
            list_device(p, &input.device, input.device_name);
            p.set_modifier_input(&name, &input.device, &input.input_type, &input.input_id);
        }
        ModifierOp::PassThrough { name, on } => {
            p.set_modifier_pass_through(&name, on);
        }
        ModifierOp::Remove(name) => {
            p.remove_modifier(&name);
        }
    }
}

/// What a pressed button will be used for.
#[derive(Clone, PartialEq)]
enum Capture {
    New,
    Reassign(String),
}

/// Text being edited per modifier (renames apply on Enter / focus loss) and the button capture.
#[derive(Default)]
pub struct ModifiersWindow {
    names: HashMap<String, String>,
    capture: Option<Capture>,
    /// Buttons already down when the capture started: only a new press counts.
    held: HashSet<(String, usize)>,
    /// Keys and mouse buttons while capturing (from the press after the click that started it).
    events: Option<Receiver<InputEvent>>,
    /// The window's layer: a left click on it (cancelling the capture, say) is no modifier.
    layer: Option<egui::LayerId>,
}

impl ModifiersWindow {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18n,
        profile: &Profile,
        input: &gob_input::InputService,
        open: &mut bool,
    ) -> Vec<ModifierOp> {
        let mut ops = Vec::new();
        let devices = input.devices();
        if let Some(capture) = self.capture.clone() {
            ctx.request_repaint();
            let over_window = ctx
                .input(|i| i.pointer.hover_pos())
                .and_then(|pos| ctx.layer_id_at(pos))
                .is_some_and(|l| Some(l) == self.layer);
            if let Some(pressed) = self.pressed(&devices, over_window) {
                let taken = profile
                    .modifier_at(&pressed.device, &pressed.input_type, &pressed.input_id)
                    .is_some();
                if !taken {
                    ops.push(match capture {
                        Capture::New => ModifierOp::Add {
                            name: next_name(profile),
                            input: pressed,
                        },
                        Capture::Reassign(modifier) => ModifierOp::SetInput {
                            name: modifier,
                            input: pressed,
                        },
                    });
                }
                self.start(input, None);
            }
        }
        let block_tip = |m: &Modifier| {
            let system = gob_core::is_builtin_device(&m.device_id);
            i18n.tr(if system && !gob_input::can_block_inputs() {
                "modifiers-block-actions"
            } else {
                "modifiers-block"
            })
        };
        let title = i18n.tr("modifiers-edit");
        let window = egui::Window::new(&title)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center());
        style::dialog_window(ctx, window, &title, open, |ui| {
            self.layer = Some(ui.layer_id());
            if profile.modifiers.is_empty() {
                ui.label(RichText::new(i18n.tr("modifiers-none")).weak());
                ui.add_space(6.0);
            }
            egui::Grid::new("modifiers")
                .num_columns(4)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    for m in &profile.modifiers {
                        let text = self
                            .names
                            .entry(m.name.clone())
                            .or_insert_with(|| m.name.clone());
                        let r = ui.add(style::text_field(text).desired_width(80.0));
                        if r.lost_focus() && *text != m.name {
                            ops.push(ModifierOp::Rename {
                                old: m.name.clone(),
                                new: text.clone(),
                            });
                            self.names.clear();
                        }
                        let waiting = self.capture == Some(Capture::Reassign(m.name.clone()));
                        let caption = if waiting {
                            i18n.tr("modifiers-press")
                        } else {
                            input_name(i18n, profile, &devices, m)
                        };
                        let button =
                            egui::Button::new(format!("{}  {caption}", icon::RADIO_BUTTON))
                                .selected(waiting);
                        if ui
                            .add(button)
                            .on_hover_text(i18n.tr("modifiers-assign"))
                            .clicked()
                        {
                            self.start(
                                input,
                                (!waiting).then(|| Capture::Reassign(m.name.clone())),
                            );
                        }
                        let mut block = !m.pass_through;
                        if ui
                            .add(style::switch(&mut block, ""))
                            .on_hover_text(block_tip(m))
                            .changed()
                        {
                            ops.push(ModifierOp::PassThrough {
                                name: m.name.clone(),
                                on: !block,
                            });
                        }
                        if style::icon_button(ui, true, icon::TRASH, &i18n.tr("modifiers-remove"))
                            .clicked()
                        {
                            ops.push(ModifierOp::Remove(m.name.clone()));
                            self.names.clear();
                        }
                        ui.end_row();
                    }
                });
            ui.add_space(4.0);
            let waiting = self.capture == Some(Capture::New);
            let text = if waiting {
                format!("{}  {}", icon::X, i18n.tr("modifiers-press"))
            } else {
                format!("{}  {}", icon::PLUS, i18n.tr("modifiers-add"))
            };
            if ui.add(egui::Button::new(text).selected(waiting)).clicked() {
                self.start(input, (!waiting).then_some(Capture::New));
            }
            if self.capture.is_some() {
                ui.add_space(4.0);
                ui.label(RichText::new(i18n.tr("modifiers-press-left")).weak());
            }
        });
        if !*open {
            self.start(input, None);
        }
        ops
    }

    /// The next press becomes a modifier.
    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Starts (or with `None` cancels) waiting for a press.
    fn start(&mut self, input: &gob_input::InputService, capture: Option<Capture>) {
        self.held = down(&input.devices()).collect();
        self.events = capture.is_some().then(|| input.subscribe());
        self.capture = capture;
    }

    /// The first button, key or mouse button pressed since the capture started; a left click
    /// `over_window` does not count.
    fn pressed(&mut self, devices: &[DeviceState], over_window: bool) -> Option<Pressed> {
        if let Some(events) = &self.events
            && let Some(pressed) = events
                .try_iter()
                .filter(|e| !(over_window && is_left_click(e)))
                .find_map(|e| pressed_input(&e))
        {
            return Some(pressed);
        }
        let now: HashSet<(String, usize)> = down(devices).collect();
        // A button let go and pressed again counts as a new press.
        self.held.retain(|b| now.contains(b));
        let (guid, i) = now.into_iter().find(|b| !self.held.contains(b))?;
        let name = devices
            .iter()
            .find(|d| d.info.guid == guid)
            .map(|d| d.info.name.clone())
            .unwrap_or_default();
        Some(Pressed {
            device: guid,
            device_name: name,
            input_type: "button".into(),
            input_id: (i + 1).to_string(),
        })
    }
}

fn is_left_click(event: &InputEvent) -> bool {
    let left = gob_core::MouseButton::Left.input_id();
    matches!(*event, InputEvent::Mouse { button, .. } if u32::from(button) == left)
}

/// The keyboard key or mouse button an event presses (controller buttons come from the device
/// states).
fn pressed_input(event: &InputEvent) -> Option<Pressed> {
    let (device, input_type, id) = match *event {
        InputEvent::Key {
            scan_code,
            extended,
            pressed: true,
        } => {
            let key = gob_core::Key {
                scan_code,
                extended,
            };
            (gob_core::KEYBOARD_GUID, "key", gob_core::key_input_id(key))
        }
        // A wheel notch is never held: it cannot choose a layer (and scrolling the window while
        // waiting must not make one).
        InputEvent::Mouse {
            button,
            pressed: true,
        } if !matches!(
            gob_core::MouseButton::from_input_id(u32::from(button)),
            Some(gob_core::MouseButton::WheelUp | gob_core::MouseButton::WheelDown)
        ) =>
        {
            (gob_core::MOUSE_GUID, "button", u32::from(button))
        }
        _ => return None,
    };
    Some(Pressed {
        device: device.into(),
        device_name: String::new(),
        input_type: input_type.into(),
        input_id: id.to_string(),
    })
}

/// Pressed buttons of the physical controllers: (device id, 0-based button).
fn down(devices: &[DeviceState]) -> impl Iterator<Item = (String, usize)> + '_ {
    devices.iter().filter(|d| !d.info.is_own()).flat_map(|d| {
        d.buttons
            .iter()
            .enumerate()
            .filter(|(_, on)| **on)
            .map(move |(i, _)| (d.info.guid.clone(), i))
    })
}

/// `M1`, `M2`, ...: the first free one.
fn next_name(profile: &Profile) -> String {
    (1..)
        .map(|n| format!("M{n}"))
        .find(|n| profile.modifier(n).is_none())
        .unwrap_or_default()
}

/// "Device name: Button 2" for a modifier; "Keyboard: Left Ctrl", "Mouse: Back button".
fn input_name(i18n: &I18n, profile: &Profile, devices: &[DeviceState], m: &Modifier) -> String {
    let n: u32 = m.input_id.trim().parse().unwrap_or(0);
    if m.device_id.eq_ignore_ascii_case(gob_core::KEYBOARD_GUID) {
        let key = crate::key_capture::name(gob_core::key_from_input_id(n), i18n);
        return format!("{}: {key}", i18n.tr("keyboard-device"));
    }
    if m.device_id.eq_ignore_ascii_case(gob_core::MOUSE_GUID) {
        let button = gob_core::MouseButton::from_input_id(n)
            .map(|b| i18n.tr(crate::macro_editor::mouse_key(b)))
            .unwrap_or_else(|| n.to_string());
        return format!("{}: {button}", i18n.tr("mouse-device"));
    }
    let device = devices
        .iter()
        .find(|d| d.info.guid.eq_ignore_ascii_case(&m.device_id))
        .map(|d| d.info.name.trim().to_string())
        .or_else(|| profile.device_name(&m.device_id).map(String::from))
        .unwrap_or_else(|| m.device_id.clone());
    let button = i18n.trf("vjoy-button-n", &[("n", n.into())]);
    format!("{device}: {button}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_mouse_buttons_become_modifier_inputs() {
        let key = InputEvent::Key {
            scan_code: 0x1D,
            extended: true,
            pressed: true,
        };
        let input = pressed_input(&key).unwrap();
        assert_eq!(
            (
                input.device.as_str(),
                input.input_type.as_str(),
                input.input_id.as_str()
            ),
            (gob_core::KEYBOARD_GUID, "key", "285")
        );
        let back = InputEvent::Mouse {
            button: 5,
            pressed: true,
        };
        let input = pressed_input(&back).unwrap();
        assert_eq!(
            (
                input.device.as_str(),
                input.input_type.as_str(),
                input.input_id.as_str()
            ),
            (gob_core::MOUSE_GUID, "button", "5")
        );
        let release = InputEvent::Mouse {
            button: 5,
            pressed: false,
        };
        assert!(pressed_input(&release).is_none());
        let wheel = InputEvent::Mouse {
            button: 6,
            pressed: true,
        };
        assert!(
            pressed_input(&wheel).is_none(),
            "a wheel notch is no modifier"
        );
    }

    #[test]
    fn the_keyboard_and_the_mouse_are_not_listed_as_devices() {
        let mut p = Profile::default();
        let input = pressed_input(&InputEvent::Mouse {
            button: 1,
            pressed: true,
        })
        .unwrap();
        apply(
            &mut p,
            ModifierOp::Add {
                name: "M1".into(),
                input,
            },
        );
        assert!(p.devices.is_empty());
        assert!(!p.modifiers[0].pass_through);
        apply(
            &mut p,
            ModifierOp::PassThrough {
                name: "M1".into(),
                on: true,
            },
        );
        assert!(p.modifiers[0].pass_through);
    }
}
