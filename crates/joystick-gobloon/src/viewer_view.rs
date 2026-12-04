//! Input viewer (like Gremlin's): per device an axis history graph, the current axis
//! values and the buttons and hats, for physical, vJoy and the profile's logical device alike;
//! a controller with a device plugin also as its picture with its controls lit as they are worked,
//! and mapped onto it ("Edit mapping", [`Mapper`]).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use gob_core::{InputType, Profile};
use gob_engine::LogicalValues;
use gob_i18n::I18n;
use gob_input::{AXIS_SLOTS, DeviceInfo, DeviceState};

use crate::devices_view::hat_glyph;
use crate::mapping::Mapper;
use crate::mapping::download::Offer;
use crate::style::{self, icon};

/// Seconds shown by the history graph.
const HISTORY: f64 = 20.0;
const SAMPLE_EVERY: Duration = Duration::from_millis(30);
const REFRESH: Duration = Duration::from_millis(33);
/// A button press or hat direction stays lit at least this long, so a quick tap shows.
const MIN_LIT: Duration = Duration::from_millis(150);
/// An axis on the picture stays lit this long after it last moved.
const AXIS_LIT: Duration = Duration::from_millis(600);
/// How far an axis has to move to count as moving (noise stays below it).
const AXIS_STEP: f32 = 0.04;

/// One colour per axis slot (X, Y, Z, Rx, Ry, Rz, Slider 1, Slider 2).
const AXIS_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x3b, 0x8e, 0xde),
    Color32::from_rgb(0xe5, 0x48, 0x4d),
    Color32::from_rgb(0x46, 0xa7, 0x58),
    Color32::from_rgb(0xf7, 0x8d, 0x1e),
    Color32::from_rgb(0x8b, 0x8d, 0x98),
    Color32::from_rgb(0xe6, 0xc2, 0x29),
    Color32::from_rgb(0x12, 0xb8, 0xc6),
    Color32::from_rgb(0x8e, 0x4e, 0xc6),
];

/// What is shown for a device.
#[derive(Clone, Copy)]
struct Shown {
    history: bool,
    current: bool,
    buttons: bool,
    /// The device's picture (only for devices with a plugin).
    picture: bool,
}

/// Only the picture is shown until the user switches the rest on.
impl Default for Shown {
    fn default() -> Self {
        Self::all(false)
    }
}

impl Shown {
    fn all(on: bool) -> Self {
        Self {
            history: on,
            current: on,
            buttons: on,
            picture: true,
        }
    }

    /// Debug builds: JOYSTICK_GOBLOON_VIEWER=all (or a part of a device name, e.g. `vjoy`) shows every
    /// view of those devices at start (screenshots).
    fn initial(name: &str) -> Self {
        let on = cfg!(debug_assertions)
            && std::env::var("JOYSTICK_GOBLOON_VIEWER")
                .is_ok_and(|v| v == "all" || name.to_lowercase().contains(&v.to_lowercase()));
        Self::all(on)
    }
}

#[derive(Default)]
pub struct ViewerView {
    shown: HashMap<String, Shown>,
    /// Per device: (seconds since `start`, axis values by slot).
    history: HashMap<String, VecDeque<(f64, [f32; 8])>>,
    start: Option<Instant>,
    last_sample: Option<Instant>,
    /// Per device and button or hat index: how it is shown.
    lit: HashMap<(String, Lit), Shine>,
    /// Device pictures, and mapping a controller onto its picture.
    mapper: Mapper,
    /// Debug builds: JOYSTICK_GOBLOON_TAB=mapping was looked at (maps the first pictured device).
    debug_start: bool,
    /// Per device: where each axis was and when it last moved (for lighting it on the picture).
    moved: HashMap<String, ([f32; 8], [Option<Instant>; 8])>,
}

/// A button or hat as the viewer shows it.
#[derive(Clone, Copy, Debug)]
struct Shine {
    /// A quick tap stays lit until then: [`MIN_LIT`] after it went down.
    until: Instant,
    /// The hat's last direction.
    last: Option<u16>,
    down: bool,
}

/// Whether the button or hat with entry `key` is lit at `now` (and the hat direction shown):
/// while it is down, and after a press shorter than [`MIN_LIT`] until that much from its
/// start. A longer press goes dark when it goes up, so the viewer shows outputs' real times.
fn shine<K: std::hash::Hash + Eq>(
    lit: &mut HashMap<K, Shine>,
    key: K,
    on: Option<u16>,
    down: bool,
    now: Instant,
) -> (bool, Option<u16>) {
    if down {
        let s = lit.entry(key).or_insert(Shine {
            until: now + MIN_LIT,
            last: on,
            down: true,
        });
        if !s.down {
            // A new press after a tap that was still shown.
            s.until = now + MIN_LIT;
        }
        s.down = true;
        s.last = on;
        return (true, on);
    }
    match lit.get_mut(&key) {
        Some(s) if s.until > now => {
            s.down = false;
            (true, s.last)
        }
        Some(_) => {
            lit.remove(&key);
            (false, None)
        }
        None => (false, None),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Lit {
    Button(usize),
    Hat(usize),
}

impl ViewerView {
    /// The page is not shown: its device pictures leave the graphics memory (they are drawn
    /// again when it is shown).
    pub fn release_pictures(&mut self) {
        self.mapper.forget_pictures();
    }

    /// The page's toolbar buttons: the mapping's while a picture is mapped, else none.
    pub fn toolbar(&mut self, ui: &mut egui::Ui, i18n: &I18n) {
        if self.mapper.editing {
            self.mapper.toolbar(ui, i18n);
        }
    }

    /// Ctrl+Z / Ctrl+Y while a picture is mapped: undoes or redoes the mapping. False when
    /// nothing is mapped (the profile's history then takes the keys).
    pub fn history(&mut self, back: bool) -> bool {
        if !self.mapper.editing {
            return false;
        }
        let result = if back {
            self.mapper.store.undo()
        } else {
            self.mapper.store.redo()
        };
        self.mapper.report(result);
        true
    }

    /// `detached`: shown in its own window. Returns true when the user switches between
    /// the page and the separate window.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        devices: &[DeviceState],
        detached: bool,
    ) -> bool {
        self.sample(devices);
        ui.ctx().request_repaint_after(REFRESH);
        let (glyph, key) = if detached {
            (icon::ARROW_SQUARE_IN, "viewer-attach")
        } else {
            (icon::ARROW_SQUARE_OUT, "viewer-detach")
        };
        let mut toggle = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(i18n.tr("nav-viewer")).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                toggle = style::icon_button(ui, true, glyph, &i18n.tr(key)).clicked();
                if !self.mapper.editing
                    && style::icon_button(ui, true, icon::DOWNLOAD_SIMPLE, &i18n.tr("map-import"))
                        .clicked()
                {
                    self.mapper.import_file();
                }
            });
        });
        ui.separator();
        self.mapper.update(devices);
        self.mapper.dialogs(ui.ctx(), i18n);
        if self.mapper.editing {
            // In the main window the mapping's buttons are in the main toolbar, and Ctrl+Z / Ctrl+Y
            // come through the main window's shortcuts; in its own window they are read here.
            if detached && !ui.ctx().egui_wants_keyboard_input() {
                let undo = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z);
                let redo = egui::KeyboardShortcut::new(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                );
                let redo_y = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Y);
                // The longer shortcut first: Ctrl+Shift+Z also matches Ctrl+Z.
                if ui.input_mut(|i| i.consume_shortcut(&redo) || i.consume_shortcut(&redo_y)) {
                    self.history(false);
                } else if ui.input_mut(|i| i.consume_shortcut(&undo)) {
                    self.history(true);
                }
            }
            self.mapper.show(ui, i18n, detached);
            return toggle;
        }
        if devices.is_empty() {
            crate::app::empty_state(ui, icon::JOYSTICK, &i18n.tr("no-devices-attached"));
            return toggle;
        }

        let mapped: HashMap<String, Mapped> = devices
            .iter()
            .filter_map(|d| {
                let p = self.mapper.plugin_for(&d.info)?;
                let mapped = Mapped {
                    id: p.id().to_string(),
                    views: p.manifest.views.iter().map(|v| v.id.clone()).collect(),
                    controls: p.manifest.controls.clone(),
                    inputs: p.inputs.clone(),
                    credit: p.manifest.credit.clone(),
                };
                Some((d.info.guid.clone(), mapped))
            })
            .collect();
        if cfg!(debug_assertions) && !self.debug_start {
            self.debug_start = true;
            if std::env::var("JOYSTICK_GOBLOON_TAB").is_ok_and(|t| t == "mapping")
                && let Some((guid, m)) = devices
                    .iter()
                    .find_map(|d| Some((d.info.guid.clone(), mapped.get(&d.info.guid)?)))
            {
                self.mapper.edit(&guid, &m.id);
            }
        }
        let mut add_picture = None;
        let mut download = None;
        // A failed download of a device's picture, told once.
        if let Some(e) = crate::mapping::download::take_errors().pop() {
            self.mapper.error = Some(format!(
                "{}
{e}",
                i18n.tr("map-download-failed")
            ));
        }
        egui::Panel::left("viewer-devices")
            .resizable(true)
            .default_size(230.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for d in devices {
                        let shown = self
                            .shown
                            .entry(d.info.guid.clone())
                            .or_insert_with(|| Shown::initial(&d.info.name));
                        let glyph = if d.info.guid == gob_core::LOGICAL_DEVICE_GUID {
                            icon::CPU
                        } else if d.info.is_own() {
                            icon::GAME_CONTROLLER
                        } else {
                            icon::JOYSTICK
                        };
                        egui::CollapsingHeader::new(format!("{glyph}  {}", d.info.name.trim()))
                            .id_salt(&d.info.guid)
                            .default_open(true)
                            .show(ui, |ui| {
                                if mapped.contains_key(&d.info.guid) {
                                    ui.add(style::switch(
                                        &mut shown.picture,
                                        i18n.tr("viewer-picture"),
                                    ));
                                } else if !d.info.is_own()
                                    && d.info.guid != gob_core::LOGICAL_DEVICE_GUID
                                {
                                    // A picture made for this device can be downloaded; any
                                    // device can get one drawn by the user.
                                    match crate::mapping::download::offer(ui.ctx(), &d.info) {
                                        Offer::Available { id, name } => {
                                            if ui
                                                .button(format!(
                                                    "{}  {}",
                                                    icon::DOWNLOAD_SIMPLE,
                                                    i18n.tr("map-download")
                                                ))
                                                .on_hover_text(name)
                                                .clicked()
                                            {
                                                download = Some(id);
                                            }
                                        }
                                        Offer::Downloading => {
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                ui.label(i18n.tr("map-downloading"));
                                            });
                                        }
                                        Offer::None => {}
                                    }
                                    if ui
                                        .button(format!("{}  {}", icon::IMAGE, i18n.tr("map-add")))
                                        .clicked()
                                    {
                                        add_picture = Some(d.info.guid.clone());
                                    }
                                }
                                ui.add(style::switch(
                                    &mut shown.history,
                                    i18n.tr("viewer-history"),
                                ));
                                ui.add(style::switch(
                                    &mut shown.current,
                                    i18n.tr("viewer-current"),
                                ));
                                ui.add(style::switch(
                                    &mut shown.buttons,
                                    i18n.tr("viewer-buttons"),
                                ));
                            });
                    }
                });
            });
        if let Some(guid) = add_picture {
            self.mapper.add_picture(&guid);
        }
        // Downloads go to the user's folder (debug builds too, which edit the repository's).
        if let Some((id, dir)) = download.zip(self.mapper.store.dirs.last().cloned()) {
            crate::mapping::download::start(ui.ctx(), &id, dir);
        }

        let now = self.now();
        let mut edit = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                for d in devices {
                    let shown = self.shown.get(&d.info.guid).copied().unwrap_or_default();
                    let name = d.info.name.trim();
                    let names = Names::of(i18n, &d.info);
                    if shown.picture
                        && let Some(mapped) = mapped.get(&d.info.guid)
                    {
                        let title = format!("{name} · {}", i18n.tr("viewer-picture"));
                        let (edit_it, export_it) = section_with(ui, &title, |ui| {
                            // The two icons belong together: next to each other.
                            ui.spacing_mut().item_spacing.x = 0.0;
                            let edit = style::icon_button(
                                ui,
                                true,
                                icon::PENCIL_SIMPLE,
                                &i18n.tr("map-edit"),
                            )
                            .clicked();
                            let export =
                                style::icon_button(ui, true, icon::EXPORT, &i18n.tr("map-export"))
                                    .clicked();
                            (edit, export)
                        });
                        if edit_it {
                            edit = Some((d.info.guid.clone(), mapped.id.clone()));
                        }
                        if export_it {
                            self.mapper.export_file(&mapped.id);
                        }
                        self.picture(ui, d, mapped);
                    }
                    if shown.history && !d.info.axes.is_empty() {
                        section(ui, &format!("{name} · {}", i18n.tr("viewer-history")));
                        let samples = self.history.get(&d.info.guid);
                        history_graph(ui, &names, d, samples, now);
                    }
                    if shown.current && !d.info.axes.is_empty() {
                        section(ui, &format!("{name} · {}", i18n.tr("viewer-current")));
                        current_axes(ui, &names, d);
                    }
                    if shown.buttons && (d.info.buttons > 0 || d.info.hats > 0) {
                        section(ui, &format!("{name} · {}", i18n.tr("viewer-buttons")));
                        let (buttons, hats) = self.lit_state(d);
                        buttons_and_hats(ui, &names, &buttons, &hats);
                    }
                }
            });
        if let Some((guid, id)) = edit {
            self.mapper.edit(&guid, &id);
        }
        toggle
    }

    /// Buttons and hats as shown ([`shine`]).
    fn lit_state(&mut self, d: &DeviceState) -> (Vec<bool>, Vec<Option<u16>>) {
        let now = Instant::now();
        let guid = &d.info.guid;
        let buttons = (d.buttons.iter().enumerate())
            .map(|(i, &p)| shine(&mut self.lit, (guid.clone(), Lit::Button(i)), None, p, now).0)
            .collect();
        let hats = (d.hats.iter().enumerate())
            .map(|(i, &h)| {
                shine(
                    &mut self.lit,
                    (guid.clone(), Lit::Hat(i)),
                    h,
                    h.is_some(),
                    now,
                )
                .1
            })
            .collect();
        (buttons, hats)
    }

    /// The device's pictures with its controls drawn on them, lit as they are worked; the
    /// control under the pointer shows its name.
    fn picture(&mut self, ui: &mut egui::Ui, d: &DeviceState, mapped: &Mapped) {
        let (buttons, hats) = self.lit_state(d);
        let now = Instant::now();
        let (at, moved) = self
            .moved
            .entry(d.info.guid.clone())
            .or_insert((d.axes, [None; 8]));
        for i in 0..8 {
            if (d.axes[i] - at[i]).abs() > AXIS_STEP {
                at[i] = d.axes[i];
                moved[i] = Some(now);
            }
        }
        let moving: [bool; 8] = moved.map(|t| t.is_some_and(|t| now - t < AXIS_LIT));
        // Taps stay lit a moment, as in the button grid.
        let mut shown = d.clone();
        shown.buttons = buttons;
        shown.hats = hats;
        let live = |input: gob_devices::Input| gob_devices::draw::Live {
            lit: match input {
                gob_devices::Input::Axis(slot) => {
                    moving.get(usize::from(slot).wrapping_sub(1)) == Some(&true)
                }
                _ => gob_devices::is_active(&shown, input),
            },
            value: gob_devices::axis_value(&shown, input),
        };
        let pal = gob_devices::draw::Pal::new(ui.visuals(), style::accent(ui));
        for view in &mapped.views {
            let Some((texture, size)) = self.mapper.picture(ui.ctx(), &mapped.id, view) else {
                continue;
            };
            let width = ui.available_width();
            // Controls moved off their spots may lie beside the picture.
            let on_view = || mapped.controls.iter().filter(|c| c.view == *view);
            let extent = gob_devices::draw::extent(on_view(), size, size.x * 0.06);
            let scale = (width / extent.width()).min(crate::mapping::picture_scale(size));
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(width, extent.height() * scale), Sense::hover());
            let shown = Rect::from_center_size(rect.center(), extent.size() * scale);
            let origin = shown.min - extent.min.to_vec2() * scale;
            let picture = Rect::from_min_size(origin, size * scale);
            let painter = ui.painter_at(rect);
            painter.image(
                texture.id(),
                picture,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            let to_screen = |at: [f32; 2]| origin + Vec2::new(at[0], at[1]) * scale;
            let pointer = response.hover_pos();
            let hovered = pointer.and_then(|p| {
                mapped
                    .controls
                    .iter()
                    .filter(|c| c.view == *view)
                    .map(|c| (c, to_screen(c.drawn()).distance(p)))
                    .filter(|(c, d)| *d <= gob_devices::draw::reach(c))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(c, _)| c.id.clone())
            });
            for c in on_view() {
                gob_devices::draw::leader_of(&painter, &pal, c, &mapped.inputs, &to_screen, &live);
            }
            for c in on_view() {
                let strong = hovered.as_deref() == Some(c.id.as_str());
                gob_devices::draw::control(
                    &painter,
                    &pal,
                    c,
                    &mapped.inputs,
                    to_screen(c.drawn()),
                    None,
                    strong,
                    None,
                    &live,
                );
            }
            if let Some(c) = hovered
                .as_deref()
                .and_then(|id| mapped.controls.iter().find(|c| c.id == id))
            {
                let above =
                    to_screen(c.drawn()) - Vec2::new(0.0, gob_devices::draw::reach(c) + 14.0);
                gob_devices::draw::caption(&painter, &pal, above, &c.name);
            }
        }
        if let Some(credit) = &mapped.credit {
            ui.label(RichText::new(credit).weak().small());
        }
    }

    fn now(&mut self) -> f64 {
        self.start
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f64()
    }

    /// Records axis values about every 30 ms and drops what is older than the graph shows.
    fn sample(&mut self, devices: &[DeviceState]) {
        if self.last_sample.is_some_and(|t| t.elapsed() < SAMPLE_EVERY) {
            return;
        }
        self.last_sample = Some(Instant::now());
        let now = self.now();
        for d in devices {
            let h = self.history.entry(d.info.guid.clone()).or_default();
            h.push_back((now, d.axes));
            while h.front().is_some_and(|(t, _)| now - t > HISTORY + 1.0) {
                h.pop_front();
            }
        }
        self.history
            .retain(|guid, _| devices.iter().any(|d| &d.info.guid == guid));
    }
}

/// The profile's logical device as a device: its inputs from the profile, the values a running
/// profile wrote (else at rest). `None` when the profile has no logical inputs. Axes past the
/// eight slots are left out.
pub fn logical_device(
    profile: &Profile,
    values: Option<&LogicalValues>,
    name: String,
) -> Option<DeviceState> {
    let inputs = profile.logical_inputs();
    if inputs.is_empty() {
        return None;
    }
    let ids = |t: InputType| {
        inputs
            .iter()
            .filter(move |i| i.input_type == t)
            .map(|i| i.id)
    };
    let mut d = DeviceState::new(DeviceInfo {
        guid: gob_core::LOGICAL_DEVICE_GUID.into(),
        name,
        axes: ids(InputType::Axis)
            .filter(|&id| (1..=AXIS_SLOTS as u32).contains(&id))
            .map(|id| id as u8)
            .collect(),
        buttons: ids(InputType::Button).max().unwrap_or(0) as usize,
        hats: ids(InputType::Hat).max().unwrap_or(0) as usize,
        ..Default::default()
    });
    d.info.axes.sort_unstable();
    let Some(values) = values else {
        return Some(d);
    };
    for &slot in &d.info.axes {
        d.axes[usize::from(slot) - 1] = values.axes.get(&u32::from(slot)).copied().unwrap_or(0.0);
    }
    for (&id, &pressed) in &values.buttons {
        if let Some(b) = d.buttons.get_mut(id as usize - 1) {
            *b = pressed;
        }
    }
    for (&id, &direction) in &values.hats {
        if let Some(h) = d.hats.get_mut(id as usize - 1) {
            *h = direction;
        }
    }
    Some(d)
}

/// A device plugin's controls, as the viewer draws them.
struct Mapped {
    id: String,
    views: Vec<String>,
    controls: Vec<gob_devices::Control>,
    inputs: gob_devices::Inputs,
    credit: Option<String>,
}

/// A section's title with something after it (a button) and the line.
fn section_with<R>(ui: &mut egui::Ui, title: &str, after: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.add_space(6.0);
    let r = ui
        .horizontal(|ui| {
            ui.label(RichText::new(title).strong());
            let r = after(ui);
            let rect = ui.available_rect_before_wrap();
            let y = rect.center().y;
            ui.painter().line_segment(
                [Pos2::new(rect.left() + 6.0, y), Pos2::new(rect.right(), y)],
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            r
        })
        .inner;
    ui.add_space(4.0);
    r
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).strong());
        let rect = ui.available_rect_before_wrap();
        let y = rect.center().y;
        ui.painter().line_segment(
            [Pos2::new(rect.left() + 6.0, y), Pos2::new(rect.right(), y)],
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
    });
    ui.add_space(4.0);
}

/// Input names of one device: a virtual gamepad's controls, else the axis names of the
/// Devices page and button numbers.
struct Names<'a> {
    i18n: &'a I18n,
    pad: Option<gob_virtual::GamepadInputs>,
}

impl<'a> Names<'a> {
    fn of(i18n: &'a I18n, info: &DeviceInfo) -> Self {
        Self {
            i18n,
            pad: gob_virtual::gamepad_inputs(&info.name),
        }
    }

    fn control(&self, c: gob_virtual::GamepadControl) -> String {
        self.i18n.tr(&format!("pad-{}", c.name()))
    }

    fn axis(&self, slot: u8) -> String {
        let pad = self.pad.as_ref().and_then(|p| {
            let &(_, c) = p.axes.iter().find(|(s, _)| *s == slot)?;
            Some(self.control(c))
        });
        pad.unwrap_or_else(|| crate::devices_view::axis_name(self.i18n, slot.into()))
    }

    /// (caption on the button, full name) of a gamepad button; `None` for numbered buttons.
    fn button(&self, n: u32) -> Option<(String, String)> {
        let &(_, c) = self.pad.as_ref()?.buttons.iter().find(|(b, _)| *b == n)?;
        let key = format!("pad-{}-short", c.name());
        let short = self.i18n.tr(&key);
        let full = self.control(c);
        Some((if short == key { full.clone() } else { short }, full))
    }

    /// Name of hat `n` when it is a gamepad's d-pad.
    fn hat(&self, n: u32) -> Option<String> {
        (self.pad.as_ref()?.dpad == Some(n)).then(|| self.i18n.tr("pad-dpad"))
    }
}

fn history_graph(
    ui: &mut egui::Ui,
    names: &Names,
    d: &DeviceState,
    samples: Option<&VecDeque<(f64, [f32; 8])>>,
    now: f64,
) {
    // Legend.
    ui.horizontal_wrapped(|ui| {
        for &slot in &d.info.axes {
            let color = AXIS_COLORS[usize::from(slot - 1) % 8];
            ui.label(RichText::new("■").color(color));
            ui.label(RichText::new(names.axis(slot)).small());
            ui.add_space(6.0);
        }
    });
    let width = ui.available_width().max(200.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 200.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    let text = visuals.weak_text_color();
    let grid = visuals.widgets.noninteractive.bg_stroke.color;
    let font = FontId::monospace(10.0);
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 40.0, rect.top() + 6.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 18.0),
    );
    let x_of = |t: f64| plot.left() + ((t - (now - HISTORY)) / HISTORY) as f32 * plot.width();
    let y_of = |v: f32| plot.center().y - v.clamp(-1.0, 1.0) * plot.height() / 2.0;
    for v in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
        let y = y_of(v);
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, grid),
        );
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{v:.2}"),
            font.clone(),
            text,
        );
    }
    for s in [0, 5, 10, 15, 20] {
        let x = plot.left() + (1.0 - s as f32 / HISTORY as f32) * plot.width();
        painter.line_segment(
            [Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())],
            Stroke::new(1.0_f32, grid),
        );
        painter.text(
            Pos2::new(x, plot.bottom() + 3.0),
            Align2::CENTER_TOP,
            format!("-{s} s"),
            font.clone(),
            text,
        );
    }
    let Some(samples) = samples else { return };
    for &slot in &d.info.axes {
        let i = usize::from(slot - 1);
        let points: Vec<Pos2> = samples
            .iter()
            .filter(|(t, _)| now - t <= HISTORY)
            .map(|(t, axes)| Pos2::new(x_of(*t), y_of(axes[i])))
            .collect();
        if points.len() > 1 {
            painter.add(egui::Shape::line(
                points,
                Stroke::new(1.8_f32, AXIS_COLORS[i % 8]),
            ));
        }
    }
}

fn current_axes(ui: &mut egui::Ui, names: &Names, d: &DeviceState) {
    ui.horizontal(|ui| {
        for &slot in &d.info.axes {
            let value = d.axes[usize::from(slot - 1)];
            ui.vertical(|ui| {
                ui.set_width(72.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(names.axis(slot)).small());
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(20.0, 100.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 4, ui.visuals().extreme_bg_color);
                    let fill = rect.height() * (value.clamp(-1.0, 1.0) + 1.0) / 2.0;
                    let bar =
                        Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - fill), rect.max);
                    painter.rect_filled(bar, 4, AXIS_COLORS[usize::from(slot - 1) % 8]);
                    ui.label(
                        RichText::new(format!("{:.0} %", value * 100.0))
                            .monospace()
                            .small(),
                    );
                });
            });
        }
    });
}

fn buttons_and_hats(ui: &mut egui::Ui, names: &Names, buttons: &[bool], hats: &[Option<u16>]) {
    let accent = style::accent(ui);
    ui.horizontal_top(|ui| {
        // 16 per row, like Gremlin.
        ui.vertical(|ui| {
            for row in buttons.chunks(16).enumerate() {
                ui.horizontal(|ui| {
                    for (i, &pressed) in row.1.iter().enumerate() {
                        let n = row.0 * 16 + i + 1;
                        let (rect, r) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                        let caption = match names.button(n as u32) {
                            Some((caption, full)) => {
                                r.on_hover_text(full);
                                caption
                            }
                            None => n.to_string(),
                        };
                        let painter = ui.painter();
                        let (fill, color) = if pressed {
                            (accent, ui.visuals().extreme_bg_color)
                        } else {
                            (ui.visuals().faint_bg_color, ui.visuals().text_color())
                        };
                        painter.rect_filled(rect, style::RADIUS, fill);
                        // Names too wide for the button get a smaller font.
                        let room = rect.width() - 4.0;
                        let wide = painter
                            .layout_no_wrap(caption.clone(), FontId::proportional(12.0), color)
                            .size()
                            .x;
                        let size = if wide > room {
                            (12.0 * room / wide).max(7.0)
                        } else {
                            12.0
                        };
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            caption,
                            FontId::proportional(size),
                            color,
                        );
                    }
                });
            }
        });
        ui.add_space(16.0);
        for (n, &direction) in hats.iter().enumerate() {
            let r = hat_rose(ui, n + 1, direction, accent);
            if let Some(name) = names.hat(n as u32 + 1) {
                r.on_hover_text(name);
            }
        }
    });
}

/// Eight direction marks around the hat number; the active one is highlighted.
fn hat_rose(
    ui: &mut egui::Ui,
    n: usize,
    direction: Option<u16>,
    accent: Color32,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(80.0), Sense::hover());
    let painter = ui.painter();
    let idle = ui.visuals().weak_text_color();
    let c = rect.center();
    for i in 0..8u16 {
        let deg = i * 4500;
        let a = f32::from(deg) / 100.0 * std::f32::consts::PI / 180.0;
        let pos = c + Vec2::new(a.sin(), -a.cos()) * 28.0;
        let on = direction == Some(deg);
        painter.text(
            pos,
            Align2::CENTER_CENTER,
            hat_glyph(Some(deg)),
            FontId::proportional(if on { 18.0 } else { 14.0 }),
            if on { accent } else { idle },
        );
    }
    let center_color = if direction.is_none() { idle } else { accent };
    painter.text(
        c,
        Align2::CENTER_CENTER,
        n.to_string(),
        FontId::proportional(14.0),
        center_color,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_long_press_goes_dark_at_once_and_a_tap_shows() {
        let t = Instant::now();
        let mut lit = HashMap::new();
        // Held 500 ms: dark as soon as it is up, so a pulse shows its real length.
        assert!(shine(&mut lit, 1, None, true, t).0);
        assert!(shine(&mut lit, 1, None, true, at(t, 400)).0);
        assert!(!shine(&mut lit, 1, None, false, at(t, 500)).0);
        // A 20 ms tap stays lit MIN_LIT from its start.
        let tap = at(t, 1000);
        assert!(shine(&mut lit, 1, None, true, tap).0);
        assert!(shine(&mut lit, 1, None, false, at(tap, 20)).0);
        assert!(
            shine(
                &mut lit,
                1,
                None,
                false,
                tap + MIN_LIT - Duration::from_millis(10)
            )
            .0
        );
        assert!(
            !shine(
                &mut lit,
                1,
                None,
                false,
                tap + MIN_LIT + Duration::from_millis(10)
            )
            .0
        );
        // A hat keeps its last direction while a tap is shown.
        assert_eq!(shine(&mut lit, 2, Some(9000), true, t), (true, Some(9000)));
        assert_eq!(
            shine(&mut lit, 2, None, false, at(t, 50)),
            (true, Some(9000))
        );
    }
}
