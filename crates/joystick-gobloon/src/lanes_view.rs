//! The lane editor ("When / What"), switched on in Settings > Appearance, laid out like the
//! prototype of issue #164: a When bar of moments (press, release, while held, short, long,
//! single, double) whose lanes hold the actions, each lane with its "Add to" menu; inputs that
//! only fire (voice commands, events) get one lane. Axes (sliders) and hats have a When bar
//! too: "While moving" (their value lane) and ranges or directions run as buttons, each drawn
//! by the caller below with a button When bar of its own. Cards are compact (kind tag, title,
//! summary), outputs pick their type with chips and their How to send with chips that say why
//! a mode does not fit. Inherited inputs show their parent mode's lanes read-only with
//! "Override"; own ones in a child mode offer "Use <parent>'s again". Edits are the same
//! [`Op`]s as the classic editor's, so the two can be swapped at any time.
//!
//! Nothing is cached: each frame reads only the shown input's root and its children
//! ([`classify`]), and the state is dropped when the setting goes off.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Color32, RichText, Sense};
use gob_core::lanes::{Lane, LaneItems, LaneView, Shape, Timed, classify, fitted_view};
use gob_core::{Action, ActionKind, InputType, NewAction};

use crate::action_editor::{AddKind, Editor, LaneCard, Op, kind_name};
use crate::style::{self, icon};

/// Where the shown input's actions come from.
#[derive(Clone)]
pub enum Place<'a> {
    /// Its own actions in the shown mode; `parent` = the mode's parent, which "Use <parent>'s
    /// again" (`unbind`) goes back to. An axis or hat bound only for its ranges has no `root`
    /// for its own value yet: `add` makes one with the first action.
    Own {
        root: Option<&'a str>,
        parent: Option<&'a str>,
        unbind: Op,
        add: Option<Op>,
    },
    /// Inherited from mode `from` (its `color`); `take` makes them the mode's own.
    Inherited {
        root: &'a str,
        from: &'a str,
        color: Color32,
        take: Op,
    },
    /// No actions yet: the first one added binds the input (`bind`, without an action).
    Unbound { bind: Op },
}

#[derive(Default)]
pub struct LanesState {
    /// Moments switched on while their lane is still empty: (input, lane).
    opened: HashSet<(String, Lane)>,
    /// A moment with actions is being switched off: asked first.
    confirm: Option<Confirm>,
    /// The frame the question was last drawn in: an axis draws its lanes and each range's,
    /// but the question shows once.
    asked_in: Option<u64>,
}

#[derive(Clone)]
enum Confirm {
    /// A lane with `count` actions: cleared.
    Lane {
        root: String,
        input: String,
        lane: Lane,
        count: usize,
    },
    /// An axis' ranges (a hat's directions) with `count` actions: removed by `remove`.
    Ranges {
        name: String,
        remove: Vec<Op>,
        count: usize,
    },
}

/// The ranges of an axis (directions of a hat) that run as buttons, for its When bar.
pub struct Ranges {
    /// How many there are, and how many actions they hold.
    pub count: usize,
    pub actions: usize,
    /// Adds one (binding the input if needed); removes them all.
    pub add: Op,
    pub remove: Vec<Op>,
    /// A hat's directions instead of an axis' ranges.
    pub hat: bool,
}

/// What the lanes are drawn for.
pub struct Shown<'a> {
    /// Identifies the input (device, input, mode, layer) for the moments switched on.
    pub input: String,
    pub shape: Shape,
    /// The shown mode and its colour (the accent when it has none).
    pub mode: &'a str,
    pub color: Color32,
    /// Names of the virtual joysticks, for the cards' summaries.
    pub vjoy_names: &'a HashMap<u32, String>,
    /// An axis' or hat's ranges run as buttons (drawn by the caller below the lanes).
    pub ranges: Option<Ranges>,
}

impl LanesState {
    /// Draws the input's actions as lanes. False when they do not fit lanes: the caller draws
    /// the classic list instead (a note says why).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        shown: &Shown,
        place: Place,
    ) -> bool {
        let i18n = editor.i18n;
        let root = match &place {
            Place::Own { root, .. } => *root,
            Place::Inherited { root, .. } => Some(*root),
            Place::Unbound { .. } => None,
        };
        // Some lists are lanes once rewritten, doing the same (a short / long press on press):
        // shown as those lanes, and rewritten with the first edit (`fit` below).
        let start = editor.ops.len();
        let mut fit = None;
        let view = match root {
            Some(root) => match classify(editor.profile, root, shown.shape) {
                LaneView::Custom => match fitted_view(editor.profile, root, shown.shape) {
                    Some(view) => {
                        // Inherited lanes are read-only: taking them copies the list, the
                        // parent mode's own is left as it is.
                        if !matches!(place, Place::Inherited { .. }) {
                            fit = Some(root);
                        }
                        view
                    }
                    None => LaneView::Custom,
                },
                view => view,
            },
            None => empty_view(shown.shape),
        };
        let LaneView::Lanes { timed, lanes, .. } = &view else {
            ui.label(RichText::new(format!("{}  {}", icon::INFO, i18n.tr("lane-custom"))).weak())
                .on_hover_text(i18n.tr("lane-custom-tip"));
            return false;
        };
        let (locked, color) = match &place {
            Place::Inherited { color, .. } => (true, *color),
            _ => (false, shown.color),
        };
        match &place {
            Place::Inherited {
                from, color, take, ..
            } => {
                banner(ui, editor, shown.mode, from, *color, take.clone());
            }
            Place::Own {
                parent: Some(parent),
                unbind,
                ..
            } => own_row(ui, editor, shown.mode, parent, shown.color, unbind.clone()),
            _ => {}
        }
        match shown.shape {
            Shape::Button => {
                self.when_bar(ui, editor, root, &shown.input, lanes, timed, locked, color);
            }
            Shape::Once => note(ui, &i18n.tr("lane-once-note")),
            Shape::Value => self.value_bar(ui, editor, root, shown, lanes, locked, color),
        }
        let first_op = editor.ops.len();
        let open: Vec<&LaneItems> = lanes
            .iter()
            .filter(|l| {
                shown.shape == Shape::Once
                    || !l.items.is_empty()
                    || self.opened.contains(&(shown.input.clone(), l.lane))
            })
            .collect();
        let ranges = shown.ranges.as_ref().map_or(0, |r| r.count);
        if open.is_empty() && ranges == 0 {
            note(ui, &i18n.tr("lane-none"));
        }
        for items in open {
            let make: Box<dyn Fn(AddKind) -> Op> = match (&place, root) {
                (Place::Unbound { bind }, _)
                | (
                    Place::Own {
                        add: Some(bind), ..
                    },
                    None,
                ) => {
                    let (bind, lane) = (bind.clone(), items.lane);
                    Box::new(move |action| Op::BindToLane {
                        bind: Box::new(bind.clone()),
                        lane,
                        action,
                    })
                }
                (_, Some(root)) => {
                    let (root, lane) = (root.to_string(), items.lane);
                    Box::new(move |action| Op::AddToLane {
                        root: root.clone(),
                        lane,
                        action,
                    })
                }
                _ => continue,
            };
            let timer = timed.as_ref().map(|(id, t)| (id.as_str(), *t));
            ui.add_enabled_ui(!locked, |ui| {
                lane(ui, editor, root, items, timer, shown, color, locked, make);
            });
        }
        // An action removed from a timed lane: the timer may turn back or go.
        if let (Some(root), Some((timer, _))) = (root, timed) {
            let removed = editor.ops[first_op..]
                .iter()
                .any(|op| matches!(op, Op::Remove { parent, .. } if parent == timer));
            if removed {
                editor.ops.push(Op::TidyLanes(root.to_string()));
            }
        }
        self.confirm_dialog(ui.ctx(), editor);
        // Edits of rewritten lanes apply to the rewrite, done first (one undo step with them).
        if let Some(root) = fit
            && editor.ops.len() > start
        {
            editor.ops.insert(start, Op::FitLanes(root.to_string()));
        }
        true
    }

    /// The When bar: one chip per moment; on = its lane is shown.
    #[allow(clippy::too_many_arguments)]
    fn when_bar(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        root: Option<&str>,
        input: &str,
        lanes: &[LaneItems],
        timed: &Option<(String, Timed)>,
        locked: bool,
        color: Color32,
    ) {
        let i18n = editor.i18n;
        let pattern = matches!(timed, Some((_, Timed::Pattern)));
        section(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::CLOCK).size(style::ICON_SIZE).weak());
                ui.label(RichText::new(i18n.tr("lane-when")).strong());
                ui.label(RichText::new(i18n.tr("lane-when-tip")).small().weak());
            });
            ui.horizontal_wrapped(|ui| {
                for lane in Lane::BUTTON {
                    let name = i18n.tr(&format!("lane-{}", lane.name()));
                    let count = lanes
                        .iter()
                        .find(|l| l.lane == lane)
                        .map_or(0, |l| l.items.len());
                    let key = (input.to_string(), lane);
                    // With short, long, single and double together, single takes short presses.
                    if pattern && lane == Lane::Short {
                        chip(ui, true, false, &name, color)
                            .on_hover_text(i18n.tr("lane-short-in-single"));
                        continue;
                    }
                    let on = count > 0 || self.opened.contains(&key);
                    let r = chip(ui, on, !locked, &name, color);
                    let r = if locked {
                        r.on_hover_text(i18n.tr("lane-locked"))
                    } else {
                        r.on_hover_text(i18n.tr(&format!("lane-{}-tip", lane.name())))
                    };
                    if r.clicked() {
                        match (on, count, root) {
                            (false, ..) => {
                                self.opened.insert(key);
                            }
                            (true, 0, _) => {
                                self.opened.remove(&key);
                            }
                            (true, count, Some(root)) => {
                                self.confirm = Some(Confirm::Lane {
                                    root: root.into(),
                                    input: input.into(),
                                    lane,
                                    count,
                                });
                            }
                            (true, _, None) => {}
                        }
                    }
                }
            });
        });
        ui.add_space(4.0);
    }

    /// An axis' or hat's When bar: following it all the time (its value lane), and ranges
    /// (directions) that run as buttons, each drawn below with a When bar of its own.
    #[allow(clippy::too_many_arguments)]
    fn value_bar(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        root: Option<&str>,
        shown: &Shown,
        lanes: &[LaneItems],
        locked: bool,
        color: Color32,
    ) {
        let i18n = editor.i18n;
        let hat = shown.ranges.as_ref().is_some_and(|r| r.hat);
        let tip = if hat {
            "lane-when-tip-hat"
        } else {
            "lane-when-tip-axis"
        };
        section(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::CLOCK).size(style::ICON_SIZE).weak());
                ui.label(RichText::new(i18n.tr("lane-when")).strong());
                ui.label(RichText::new(i18n.tr(tip)).small().weak());
            });
            ui.horizontal_wrapped(|ui| {
                let count = lanes.first().map_or(0, |l| l.items.len());
                let key = (shown.input.clone(), Lane::Value);
                let on = count > 0 || self.opened.contains(&key);
                let r = chip(ui, on, !locked, &i18n.tr("lane-value"), color);
                let r = if locked {
                    r.on_hover_text(i18n.tr("lane-locked"))
                } else {
                    r.on_hover_text(i18n.tr("lane-value-tip"))
                };
                if r.clicked() {
                    match (on, count, root) {
                        (false, ..) => {
                            self.opened.insert(key);
                        }
                        (true, 0, _) => {
                            self.opened.remove(&key);
                        }
                        (true, count, Some(root)) => {
                            self.confirm = Some(Confirm::Lane {
                                root: root.into(),
                                input: shown.input.clone(),
                                lane: Lane::Value,
                                count,
                            });
                        }
                        (true, _, None) => {}
                    }
                }
                let Some(ranges) = &shown.ranges else {
                    return;
                };
                let (name, tip) = if hat {
                    ("lane-range-hat", "lane-range-hat-tip")
                } else {
                    ("lane-range", "lane-range-tip")
                };
                let on = ranges.count > 0;
                let r = chip(ui, on, !locked, &i18n.tr(name), color);
                let r = if locked {
                    r.on_hover_text(i18n.tr("lane-locked"))
                } else {
                    r.on_hover_text(i18n.tr(tip))
                };
                if r.clicked() {
                    if !on {
                        editor.ops.push(ranges.add.clone());
                    } else if ranges.actions == 0 {
                        editor.ops.extend(ranges.remove.iter().cloned());
                    } else {
                        self.confirm = Some(Confirm::Ranges {
                            name: i18n.tr(name),
                            remove: ranges.remove.clone(),
                            count: ranges.actions,
                        });
                    }
                }
            });
        });
        ui.add_space(4.0);
    }

    /// Switching off a moment with actions removes them: asked first.
    fn confirm_dialog(&mut self, ctx: &egui::Context, editor: &mut Editor) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let frame = ctx.cumulative_frame_nr();
        if self.asked_in == Some(frame) {
            return;
        }
        self.asked_in = Some(frame);
        let i18n = editor.i18n;
        let (name, count) = match &confirm {
            Confirm::Lane { lane, count, .. } => {
                (i18n.tr(&format!("lane-{}", lane.name())), *count)
            }
            Confirm::Ranges { name, count, .. } => (name.clone(), *count),
        };
        let mut answer = None;
        let modal = style::modal(ctx, "lane-clear").show(ctx, |ui| {
            let title = i18n.trf("lane-clear-title", &[("lane", name.into())]);
            style::dialog_title(ui, Some((icon::TRASH, None)), &title);
            ui.label(i18n.trf("lane-clear-text", &[("count", count.into())]));
            answer = style::dialog_buttons(
                ui,
                &[
                    style::DialogButton::primary(i18n.tr("lane-clear-ok")),
                    style::DialogButton::secondary(i18n.tr("cancel")),
                ],
            );
        });
        if answer.is_none() && modal.should_close() {
            answer = Some(1);
        }
        match answer {
            Some(0) => {
                match confirm {
                    Confirm::Lane {
                        root, input, lane, ..
                    } => {
                        self.opened.remove(&(input, lane));
                        // The dialog may be drawn by another input's lanes: a list shown
                        // rewritten is rewritten here too, so the lane cleared is the one seen.
                        if matches!(
                            classify(editor.profile, &root, Shape::Button),
                            LaneView::Custom
                        ) && fitted_view(editor.profile, &root, Shape::Button).is_some()
                        {
                            editor.ops.push(Op::FitLanes(root.clone()));
                        }
                        editor.ops.push(Op::ClearLane { root, lane });
                    }
                    Confirm::Ranges { remove, .. } => editor.ops.extend(remove),
                }
                self.confirm = None;
            }
            Some(_) => self.confirm = None,
            None => {}
        }
    }
}

/// The lanes of an input with no actions yet: all of a button's, or its one lane.
fn empty_view(shape: Shape) -> LaneView {
    let lanes = match shape {
        Shape::Button => Lane::BUTTON.to_vec(),
        Shape::Once => vec![Lane::Once],
        Shape::Value => vec![Lane::Value],
    };
    LaneView::Lanes {
        root: String::new(),
        timed: None,
        lanes: lanes
            .into_iter()
            .map(|lane| LaneItems {
                lane,
                parent: String::new(),
                group: "",
                items: Vec::new(),
            })
            .collect(),
    }
}

/// A rounded chip with a caption: filled with `color` while on, struck through while off.
pub fn chip(
    ui: &mut egui::Ui,
    on: bool,
    enabled: bool,
    text: &str,
    color: Color32,
) -> egui::Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let height = ui.spacing().interact_size.y + 6.0;
    let size = egui::vec2(galley.size().x + 20.0, height.max(galley.size().y + 8.0));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, text));
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let hovered = enabled && response.hovered();
        let (fill, stroke, fg) = if !enabled && !on {
            (
                Color32::TRANSPARENT,
                v.widgets.noninteractive.bg_stroke.color,
                v.weak_text_color(),
            )
        } else if on {
            let fill = if enabled {
                color
            } else {
                color.gamma_multiply(0.45)
            };
            (fill, fill, on_color(fill))
        } else {
            let stroke = if hovered {
                color
            } else {
                v.widgets.inactive.bg_stroke.color
            };
            (v.extreme_bg_color, stroke, v.text_color())
        };
        let painter = ui.painter();
        painter.rect(
            rect,
            style::RADIUS,
            fill,
            egui::Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        let at = rect.center() - galley.size() / 2.0;
        if !enabled && !on {
            let y = rect.center().y;
            let line = [egui::pos2(at.x, y), egui::pos2(at.x + galley.size().x, y)];
            painter.line_segment(line, egui::Stroke::new(1.0, fg));
        }
        painter.galley(at, galley, fg);
    }
    response
}

/// Dark text on light fills, light on dark.
fn on_color(fill: Color32) -> Color32 {
    let l = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if l > 140.0 {
        Color32::from_rgb(16, 19, 12)
    } else {
        Color32::WHITE
    }
}

/// A panel inside the editor: the When bar, a lane.
/// The head of one range of an axis (direction set of a hat) run as a button: its limits or
/// directions and its remove button; its lanes follow.
pub fn range_header(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    cfg: &gob_core::ActionConfig,
    input_type: &str,
) {
    let hat = InputType::parse(input_type) == InputType::Hat;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(icon::RADIO_BUTTON)
                .size(style::ICON_SIZE)
                .weak(),
        );
        let name = if hat { "lane-range-hat" } else { "lane-range" };
        ui.label(RichText::new(editor.i18n.tr(name)).strong());
        editor.sequence_header(ui, cfg, input_type, false, true);
    });
}

/// "Add a range" ("Add directions") below an axis' (hat's) ranges.
pub fn add_range_clicked(ui: &mut egui::Ui, i18n: &gob_i18n::I18n, hat: bool) -> bool {
    let key = if hat {
        "lane-add-range-hat"
    } else {
        "lane-add-range"
    };
    ui.add_space(4.0);
    ui.button(format!("{}  {}", icon::PLUS, i18n.tr(key)))
        .clicked()
}

fn section<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(style::RADIUS)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A quiet line of explanation in a box of its own.
fn note(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(style::RADIUS)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).weak());
        });
    ui.add_space(4.0);
}

/// "Inherited from mode X": what it means, and the button that takes the actions over.
fn banner(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    mode: &str,
    from: &str,
    color: Color32,
    take: Op,
) {
    let i18n = editor.i18n;
    egui::Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.5)))
        .corner_radius(style::RADIUS)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icon::LINK)
                        .size(style::ICON_SIZE)
                        .color(color),
                );
                ui.vertical(|ui| {
                    let title = i18n.trf("lane-inherited", &[("mode", from.to_string().into())]);
                    ui.label(RichText::new(title).strong().color(color));
                    let text = i18n.trf(
                        "lane-inherited-text",
                        &[
                            ("mode", mode.to_string().into()),
                            ("from", from.to_string().into()),
                        ],
                    );
                    ui.label(RichText::new(text).small().weak());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = i18n.trf("lane-override", &[("mode", mode.to_string().into())]);
                    let button =
                        egui::Button::new(RichText::new(text).color(on_color(color))).fill(color);
                    if ui.add(button).clicked() {
                        editor.ops.push(take);
                    }
                });
            });
        });
    ui.add_space(4.0);
}

/// "Own in <mode>": these actions replace the parent's; a button goes back to them.
fn own_row(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    mode: &str,
    parent: &str,
    color: Color32,
    unbind: Op,
) {
    let i18n = editor.i18n;
    section(ui, |ui| {
        ui.horizontal(|ui| {
            let badge = i18n.trf("lane-own", &[("mode", mode.to_string().into())]);
            egui::Frame::new()
                .fill(color.gamma_multiply(0.2))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(7, 3))
                .show(ui, |ui| {
                    ui.label(RichText::new(badge).small().strong().color(color))
                });
            let text = i18n.trf(
                "lane-own-text",
                &[
                    ("mode", mode.to_string().into()),
                    ("parent", parent.to_string().into()),
                ],
            );
            ui.label(RichText::new(text).small().weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = i18n.trf("lane-use-parent", &[("parent", parent.to_string().into())]);
                if ui.button(text).clicked() {
                    editor.ops.push(unbind);
                }
            });
        });
    });
    ui.add_space(4.0);
}

/// A lane: its name, what it means and its timing, its actions, then "Add to <lane>".
#[allow(clippy::too_many_arguments)]
fn lane(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    root: Option<&str>,
    items: &LaneItems,
    timer: Option<(&str, Timed)>,
    shown: &Shown,
    color: Color32,
    locked: bool,
    make: Box<dyn Fn(AddKind) -> Op>,
) {
    let i18n = editor.i18n;
    let name = i18n.tr(&format!("lane-{}", items.lane.name()));
    section(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).strong().color(color));
            let explain = i18n.tr(&format!("lane-{}-tip", items.lane.name()));
            ui.label(RichText::new(explain).small().weak());
            // Only a lane the timer holds shares its time (an empty lane it lacks has none yet).
            if let Some((id, t)) =
                timer.filter(|(id, _)| items.lane.is_timed() && items.parent == *id)
            {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    timing(ui, editor, id, t, items.lane);
                });
            }
        });
        ui.add_space(2.0);
        for (pos, (index, id)) in items.items.iter().enumerate() {
            editor.lane = Some(LaneCard {
                lane: items.lane,
                pos,
                prev: pos.checked_sub(1).map(|p| items.items[p].0),
                next: items.items.get(pos + 1).map(|n| n.0),
                movable: shown.shape == Shape::Button,
            });
            card(ui, editor, root, items, *index, id, shown, color);
            ui.add_space(4.0);
        }
        if !locked {
            editor.lane = Some(LaneCard {
                lane: items.lane,
                pos: 0,
                prev: None,
                next: None,
                movable: false,
            });
            editor.lane_add_menu(ui, items.lane, color, root, make);
        }
        editor.lane = None;
    });
    ui.add_space(4.0);
}

/// The time a timed lane shares with its pair (short/long, single/double).
fn timing(ui: &mut egui::Ui, editor: &mut Editor, timer: &str, t: Timed, lane: Lane) {
    let (name, default) = match (t, lane) {
        (Timed::Tempo | Timed::DoubleTap, _) => ("threshold", 0.5),
        (Timed::Pattern, Lane::Long) => ("long-threshold", 0.5),
        (Timed::Pattern, _) => ("double-window", 0.3),
    };
    let Some(action) = editor.profile.action(timer) else {
        return;
    };
    let mut value: f64 = action
        .str(name)
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default);
    let key = match lane {
        Lane::Short | Lane::Long => "lane-timing-long",
        _ => "lane-timing-double",
    };
    let tip = editor.i18n.tr("lane-timing-tip");
    let spin = style::Spin::new(&mut value)
        .range(0.05..=10.0)
        .step(0.01)
        .suffix(" s");
    if ui.add(spin).on_hover_text(&tip).changed() {
        editor.ops.push(Op::Set {
            action: timer.into(),
            name: name.into(),
            ty: "float".into(),
            value: crate::action_editor::py_float(value as f32),
        });
    }
    ui.label(RichText::new(editor.i18n.tr(key)).small())
        .on_hover_text(tip);
    ui.label(RichText::new(icon::LINK).color(style::accent(ui)));
}

/// The output types an output card can switch between.
const OUTPUTS: [(&str, &str); 5] = [
    ("map-to-vjoy", "lane-type-vjoy"),
    ("map-to-gamepad", "lane-type-gamepad"),
    ("map-to-logical-device", "lane-type-logical"),
    ("map-to-keyboard", "lane-type-keyboard"),
    ("map-to-mouse", "lane-type-mouse"),
];

/// A compact action card: kind tag, title and summary with its buttons; an output's type
/// chips; then the action's own editors.
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    root: Option<&str>,
    items: &LaneItems,
    index: usize,
    id: &str,
    shown: &Shown,
    color: Color32,
) {
    let i18n = editor.i18n;
    let Some(action) = editor.profile.action(id) else {
        return;
    };
    egui::Frame::new()
        .fill(ui.visuals().window_fill)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(style::RADIUS)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Folded cards show only their head; kept per action across restarts.
            let fold_id = egui::Id::unique(("lane-card-folded", id));
            let all = folds(ui.ctx());
            let mut folded = ui
                .data_mut(|d| d.get_persisted::<(u32, bool)>(fold_id))
                .filter(|(epoch, _)| *epoch == all.0)
                .map_or(all.1, |(_, f)| f);
            let summary = crate::devices_view::chip_text(i18n, action, shown.vjoy_names);
            let detail = summary.split_once(": ").map(|(_, d)| d.to_string());
            let title = action
                .label()
                .filter(|l| !l.is_empty() && *l != "None")
                .map_or_else(|| kind_name(i18n, &action.kind), String::from);
            // The buttons first, so the title and summary get only the width left and are cut
            // short instead of running under them; everything centred on one line.
            let height =
                ui.spacing()
                    .interact_size
                    .y
                    .max(if detail.is_some() { 34.0 } else { 0.0 });
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), height),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    card_buttons(ui, editor, root, items, index, action);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let (glyph, tip) = if folded {
                            (icon::CARET_RIGHT, "lane-card-unfold")
                        } else {
                            (icon::CARET_DOWN, "lane-card-fold")
                        };
                        if style::icon_button(ui, true, glyph, &i18n.tr(tip)).clicked() {
                            folded = !folded;
                            ui.data_mut(|d| d.insert_persisted(fold_id, (all.0, folded)));
                        }
                        tag(ui, i18n, action);
                        let title = egui::Label::new(RichText::new(title).strong()).truncate();
                        match &detail {
                            None => {
                                ui.add(title);
                            }
                            Some(detail) => {
                                ui.vertical(|ui| {
                                    // Both lines together centred on the row.
                                    let block = ui.text_style_height(&egui::TextStyle::Body)
                                        + 2.0
                                        + ui.text_style_height(&egui::TextStyle::Small);
                                    ui.add_space(((ui.available_height() - block) / 2.0).max(0.0));
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(title);
                                    ui.add(
                                        egui::Label::new(RichText::new(detail).small().weak())
                                            .truncate(),
                                    );
                                });
                            }
                        }
                    });
                },
            );
            if folded {
                return;
            }
            if is_button_output(action) {
                ui.horizontal_wrapped(|ui| {
                    for (kind, key) in OUTPUTS {
                        if kind == "map-to-gamepad" && editor.max_gamepads == 0 {
                            continue;
                        }
                        let on = action.kind == kind;
                        if chip(ui, on, true, &i18n.tr(key), color).clicked() && !on {
                            let mut new = new_output(kind);
                            editor.fill_new(ui.ctx(), &mut new);
                            editor.ops.push(Op::ReplaceOutput {
                                parent: items.parent.clone(),
                                group: items.group.to_string(),
                                index,
                                kind: new,
                                lane: items.lane,
                            });
                        }
                    }
                });
            }
            editor.card_body(ui, action, 0);
        });
}

/// Where "Fold all" / "Unfold all" keep their last choice: (epoch, folded). A card's own
/// choice counts only when made in the current epoch.
fn folds(ctx: &egui::Context) -> (u32, bool) {
    ctx.data_mut(|d| *d.get_persisted_mut_or(egui::Id::unique("lane-cards-folded"), (0, false)))
}

/// "Fold all" and "Unfold all": every card of the lane editor, also of other inputs.
pub fn fold_all_buttons(ui: &mut egui::Ui, i18n: &gob_i18n::I18n) {
    let (epoch, _) = folds(ui.ctx());
    for (glyph, key, fold) in [
        (icon::ARROWS_OUT_LINE_VERTICAL, "lane-unfold-all", false),
        (icon::ARROWS_IN_LINE_VERTICAL, "lane-fold-all", true),
    ] {
        if style::icon_button(ui, true, glyph, &i18n.tr(key)).clicked() {
            ui.data_mut(|d| {
                d.insert_persisted(egui::Id::unique("lane-cards-folded"), (epoch + 1, fold))
            });
        }
    }
}

/// Move up and down within the lane, to another lane, and remove.
fn card_buttons(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    root: Option<&str>,
    items: &LaneItems,
    index: usize,
    action: &Action,
) {
    let i18n = editor.i18n;
    let Some(card) = editor.lane else {
        return;
    };
    let (p, g) = (items.parent.clone(), items.group.to_string());
    if style::icon_button(ui, true, icon::X, &i18n.tr("edit-remove")).clicked() {
        editor.ops.push(Op::Remove {
            parent: p.clone(),
            group: g.clone(),
            index,
        });
    }
    let down = style::icon_button(
        ui,
        card.next.is_some(),
        icon::CARET_DOWN,
        &i18n.tr("edit-down"),
    );
    if down.clicked()
        && let Some(to) = card.next
    {
        editor.ops.push(Op::Move {
            parent: p.clone(),
            group: g.clone(),
            from: index,
            to,
        });
    }
    let up = style::icon_button(ui, card.prev.is_some(), icon::CARET_UP, &i18n.tr("edit-up"));
    if up.clicked()
        && let Some(to) = card.prev
    {
        editor.ops.push(Op::Move {
            parent: p,
            group: g,
            from: index,
            to,
        });
    }
    editor.lane_menu(ui, root, action);
}

/// The kind tag of a card: output, mode, program, group or timing, in its colour.
fn tag(ui: &mut egui::Ui, i18n: &gob_i18n::I18n, action: &Action) {
    let (key, fill, fg) = match action.kind.as_str() {
        "change-mode" => ("lane-tag-mode", (31, 58, 92), (140, 196, 255)),
        k => match crate::action_editor::add_group(k) {
            0 => ("lane-tag-output", (44, 58, 26), (185, 224, 112)),
            2 => ("lane-tag-group", (58, 42, 74), (208, 168, 240)),
            3 => ("lane-tag-timing", (58, 47, 26), (240, 192, 112)),
            4 => ("lane-tag-shape", (58, 47, 26), (240, 192, 112)),
            5 => ("lane-tag-split", (58, 42, 74), (208, 168, 240)),
            _ => ("lane-tag-program", (51, 54, 61), (214, 217, 222)),
        },
    };
    egui::Frame::new()
        .fill(Color32::from_rgb(fill.0, fill.1, fill.2))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(i18n.tr(key))
                    .small()
                    .strong()
                    .color(Color32::from_rgb(fg.0, fg.1, fg.2)),
            );
        });
}

/// Only button outputs switch type with chips (an axis output keeps its own kind).
fn is_button_output(action: &Action) -> bool {
    match action.kind() {
        ActionKind::MapToLogicalDevice { input_type, .. } => input_type == InputType::Button,
        _ => gob_core::lanes::has_send_mode(action),
    }
}

/// A new button output of type `kind` (its target filled in by [`Editor::fill_new`]).
fn new_output(kind: &str) -> NewAction {
    match kind {
        "map-to-gamepad" => NewAction::MapToGamepad {
            input_type: InputType::Button,
            gamepad: 1,
            control: String::new(),
        },
        "map-to-logical-device" => NewAction::MapToLogicalDevice {
            input_type: InputType::Button,
            id: 0,
        },
        "map-to-keyboard" => NewAction::MapToKeyboard,
        "map-to-mouse" => NewAction::MapToMouse {
            input_type: InputType::Button,
        },
        _ => NewAction::MapToVjoy {
            input_type: InputType::Button,
            device: 1,
            input_id: 1,
        },
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use eframe::egui;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use gob_core::lanes::{Lane, Shape};
    use gob_core::{Action, InputType, Layer, NewAction, Profile};

    use super::{LanesState, Place, Shown};
    use crate::action_editor::{Editor, Op};

    const DEV: &str = "11111111-0000-0000-0000-000000000001";

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Own,
        Inherited,
        Unbound,
    }

    struct State {
        profile: Profile,
        root: String,
        kind: Kind,
        lanes: LanesState,
        ops: Vec<Op>,
        fits: Option<bool>,
        shape: Shape,
        /// How many times the lanes are drawn per frame (an axis draws them per range too).
        draws: usize,
    }

    fn vjoy(button: u32) -> Action {
        Action::new(&NewAction::MapToVjoy {
            input_type: InputType::Button,
            device: 1,
            input_id: button,
        })
    }

    fn bind_op() -> Op {
        Op::Bind {
            device: DEV.into(),
            name: "Stick".into(),
            input_type: "button".into(),
            input_id: "1".into(),
            mode: "Default".into(),
            layer: Layer::base(),
            add: None,
        }
    }

    fn harness(profile: Profile, root: String, kind: Kind) -> Harness<'static, State> {
        harness_shaped(profile, root, kind, Shape::Button)
    }

    fn harness_shaped(
        profile: Profile,
        root: String,
        kind: Kind,
        shape: Shape,
    ) -> Harness<'static, State> {
        let i18n = gob_i18n::I18n::new(crate::LANGUAGES, None);
        let state = State {
            profile,
            root,
            kind,
            lanes: LanesState::default(),
            ops: Vec::new(),
            fits: None,
            shape,
            draws: 1,
        };
        let leds = HashSet::new();
        let names = HashMap::new();
        let mut h = Harness::builder()
            .with_size(egui::vec2(900.0, 900.0))
            // The classic cards' device and output lists have no names of their own.
            .with_accessibility_check(false)
            .with_context_setup(|ctx| crate::style::install_fonts(ctx, false))
            .build_ui_state(
                move |ui, s: &mut State| {
                    let mut editor = Editor {
                        profile: &s.profile,
                        i18n: &i18n,
                        ops: &mut s.ops,
                        behavior: if s.shape == Shape::Value {
                            InputType::Axis
                        } else {
                            InputType::Button
                        },
                        vjoy: &[],
                        gamepads: &[],
                        max_gamepads: 0,
                        inputs: &[],
                        input: Some((DEV, 1)),
                        place: None,
                        roots: vec![s.root.as_str()],
                        leds: &leds,
                        experimental: false,
                        voice_on: false,
                        osc_on: false,
                        monotonic_curves: true,
                        curve_right_click_invert: false,
                        curve_presets: &[],
                        voice_links: Default::default(),
                        use_counts: Default::default(),
                        lane: None,
                    };
                    let shown = Shown {
                        input: "stick/1".into(),
                        shape: s.shape,
                        mode: "Combat",
                        color: egui::Color32::from_rgb(0x8c, 0xc8, 0x2c),
                        vjoy_names: &names,
                        ranges: (s.shape == Shape::Value).then(|| super::Ranges {
                            count: 0,
                            actions: 0,
                            add: bind_op(),
                            remove: Vec::new(),
                            hat: false,
                        }),
                    };
                    let place = match s.kind {
                        Kind::Own => Place::Own {
                            root: Some(&s.root),
                            parent: Some("Default"),
                            unbind: bind_op(),
                            add: None,
                        },
                        Kind::Inherited => Place::Inherited {
                            root: &s.root,
                            from: "Default",
                            color: egui::Color32::from_rgb(0x5a, 0xa9, 0xff),
                            take: bind_op(),
                        },
                        Kind::Unbound => Place::Unbound { bind: bind_op() },
                    };
                    ui.horizontal(|ui| super::fold_all_buttons(ui, &i18n));
                    for n in 1..s.draws {
                        ui.push_id(n, |ui| {
                            s.lanes.show(ui, &mut editor, &shown, place.clone());
                        });
                    }
                    s.fits = Some(s.lanes.show(ui, &mut editor, &shown, place));
                },
                state,
            );
        h.run_steps(3);
        h
    }

    fn button_with(lanes: &[(Lane, u32)]) -> (Profile, String) {
        let mut p = Profile::default();
        let root = p.bind(DEV, "button", "1", "Default");
        for &(lane, button) in lanes {
            p.add_to_lane(&root, lane, vjoy(button));
        }
        (p, root)
    }

    #[test]
    fn lanes_with_actions_show_and_drawing_changes_nothing() {
        let (p, root) = button_with(&[(Lane::Held, 1), (Lane::Long, 2)]);
        let h = harness(p, root, Kind::Own);
        assert_eq!(h.state().fits, Some(true));
        h.get_by_label("When");
        h.get_by_label_contains("Add to While held");
        h.get_by_label_contains("Add to Long press");
        assert!(
            h.query_by_label_contains("Add to Release").is_none(),
            "empty lanes stay hidden"
        );
        h.get_by_label("Own in Combat");
        h.get_by_label("Use Default’s again");
        assert!(h.state().ops.is_empty(), "drawing asks for no edits");
    }

    #[test]
    fn a_moment_switched_on_shows_its_empty_lane() {
        let (p, root) = button_with(&[]);
        let mut h = harness(p, root, Kind::Own);
        h.get_by_label("Nothing happens yet. Switch on a When moment above.");
        h.get_by_label("Release").click();
        h.run_steps(2);
        h.get_by_label_contains("Add to Release");
    }

    #[test]
    fn an_unbound_input_has_the_when_bar_too() {
        let (p, _) = button_with(&[]);
        let mut h = harness(p, String::new(), Kind::Unbound);
        h.get_by_label("Press").click();
        h.run_steps(2);
        h.get_by_label_contains("Add to Press");
    }

    #[test]
    fn an_inherited_input_is_read_only_with_override() {
        let (p, root) = button_with(&[(Lane::Held, 1)]);
        let h = harness(p, root, Kind::Inherited);
        h.get_by_label("Inherited from mode “Default”");
        h.get_by_label("Override in Combat");
        assert!(
            h.query_by_label_contains("Add to While held").is_none(),
            "nothing to add to"
        );
    }

    #[test]
    fn an_axis_has_a_when_bar_with_moving_and_ranges() {
        let mut p = Profile::default();
        let root = p.bind(DEV, "axis", "1", "Default");
        p.add_child(&root, "actions", Action::new(&NewAction::ResponseCurve));
        let mut h = harness_shaped(p, root, Kind::Own, Shape::Value);
        assert_eq!(h.state().fits, Some(true));
        h.get_by_label("When");
        assert_eq!(
            h.query_all_by_label("While moving").count(),
            2,
            "the moment and its lane"
        );
        h.get_by_label("In a range").click();
        h.run_steps(2);
        assert!(
            matches!(h.state().ops.as_slice(), [Op::Bind { .. }]),
            "switching ranges on adds the first one"
        );
        h.state_mut().ops.clear();
        h.get_by_label_contains("Add to While moving").click();
        h.run_steps(2);
        h.get_by_label("SHAPE");
        h.get_by_label("SPLIT");
        h.get_by_label_contains("Split axis");
        assert!(
            h.state().ops.is_empty(),
            "opening the menu asks for no edits"
        );
    }

    #[test]
    fn a_long_summary_stops_before_the_card_buttons() {
        let text = "A long description that is much wider than the card it sits in, \
                    so its summary line must be cut short before the buttons. "
            .repeat(3);
        let mut p = Profile::default();
        let root = p.bind(DEV, "button", "1", "Default");
        let mut note = Action::new(&NewAction::Description);
        note.set("description", "string", &text);
        p.add_to_lane(&root, Lane::Held, note);
        let h = harness(p, root, Kind::Own);
        let up = h.get_by_label(crate::style::icon::CARET_UP).rect();
        let summary = h.get_by_label_contains("A long description").rect();
        let buttons_left = up.left();
        assert!(
            summary.right() <= buttons_left,
            "summary {summary:?} runs under the buttons from {buttons_left}"
        );
    }

    #[test]
    fn switching_off_a_lane_asks_once_even_when_drawn_twice() {
        let mut p = Profile::default();
        let root = p.bind(DEV, "axis", "1", "Default");
        p.add_child(&root, "actions", Action::new(&NewAction::ResponseCurve));
        p.add_child(&root, "actions", Action::new(&NewAction::Description));
        let mut h = harness_shaped(p, root, Kind::Own, Shape::Value);
        h.state_mut().draws = 2;
        h.run_steps(2);
        h.get_all_by_label("While moving").next().unwrap().click();
        h.run_steps(3);
        assert_eq!(
            h.query_all_by_label("Switch off “While moving”?").count(),
            1
        );
        h.get_by_label("Its 2 actions will be removed.");
        h.get_by_label("Switch off").click();
        h.run_steps(2);
        assert!(
            matches!(
                h.state().ops.as_slice(),
                [Op::ClearLane {
                    lane: Lane::Value,
                    ..
                }]
            ),
            "one clear"
        );
    }

    #[test]
    fn a_card_head_is_on_one_line_and_folds() {
        let mut p = Profile::default();
        let root = p.bind(DEV, "axis", "1", "Default");
        p.add_child(&root, "actions", Action::new(&NewAction::ResponseCurve));
        let mut h = harness_shaped(p, root, Kind::Own, Shape::Value);
        let tag = h.get_by_label("Shape").rect();
        let title = h.get_by_label("Response curve").rect();
        // The fold button is the caret on the left; the one on the right moves the card down.
        let fold = h
            .get_all_by_label(crate::style::icon::CARET_DOWN)
            .map(|n| n.rect())
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .unwrap();
        for (name, r) in [("title", title), ("fold", fold)] {
            assert!(
                (r.center().y - tag.center().y).abs() <= 1.5,
                "{name} {r:?} not centred on the tag {tag:?}"
            );
        }
        h.get_by_label("Symmetric");
        h.get_all_by_label(crate::style::icon::CARET_DOWN)
            .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
            .unwrap()
            .click();
        h.run_steps(2);
        assert!(h.query_by_label("Symmetric").is_none(), "folded: no body");
        h.get_by_label("Response curve");
        h.get_by_label(crate::style::icon::CARET_RIGHT).click();
        h.run_steps(2);
        h.get_by_label("Symmetric");
    }

    #[test]
    fn a_two_line_head_is_centred_on_the_tag() {
        let (p, root) = button_with(&[(Lane::Held, 3)]);
        let h = harness(p, root, Kind::Own);
        let tag = h.get_by_label("Output").rect();
        let title = h.get_by_label("Map to virtual stick").rect();
        let below = h.get_by_label("vJoy #1 B3").rect();
        let middle = (title.top() + below.bottom()) / 2.0;
        assert!(
            (middle - tag.center().y).abs() <= 2.0,
            "lines {title:?} {below:?} not centred on the tag {tag:?}"
        );
    }

    #[test]
    fn fold_all_and_unfold_all_reach_every_card() {
        let mut p = Profile::default();
        let root = p.bind(DEV, "axis", "1", "Default");
        p.add_child(&root, "actions", Action::new(&NewAction::ResponseCurve));
        let mut h = harness_shaped(p, root, Kind::Own, Shape::Value);
        h.get_by_label("Symmetric");
        h.get_by_label(crate::style::icon::ARROWS_IN_LINE_VERTICAL)
            .click();
        h.run_steps(2);
        assert!(h.query_by_label("Symmetric").is_none(), "all folded");
        h.get_by_label(crate::style::icon::CARET_RIGHT).click();
        h.run_steps(2);
        h.get_by_label("Symmetric");
        h.get_by_label(crate::style::icon::ARROWS_IN_LINE_VERTICAL)
            .click();
        h.run_steps(2);
        assert!(h.query_by_label("Symmetric").is_none(), "folded again");
        h.get_by_label(crate::style::icon::ARROWS_OUT_LINE_VERTICAL)
            .click();
        h.run_steps(2);
        h.get_by_label("Symmetric");
    }

    #[test]
    fn a_tempo_on_press_shows_as_lanes_until_edited() {
        let (mut p, root) = button_with(&[]);
        let tempo = p
            .add_child(&root, "actions", Action::new(&NewAction::Tempo))
            .unwrap();
        p.action_mut(&tempo)
            .unwrap()
            .set("activate-on", "string", "press");
        p.add_child(&tempo, "short-actions", vjoy(1));
        let mut h = harness(p, root.clone(), Kind::Own);
        assert_eq!(h.state().fits, Some(true), "shown as lanes");
        h.get_by_label_contains("Add to While held");
        assert!(h.state().ops.is_empty(), "drawing rewrites nothing");
        h.get_by_label("Release").click();
        h.run_steps(2);
        h.get_by_label_contains("Add to Release");
        assert!(
            h.state().ops.is_empty(),
            "opening a moment rewrites nothing"
        );
        // Removing the card: the rewrite first, then the edit.
        h.get_by_label(crate::style::icon::X).click();
        h.run_steps(2);
        assert!(
            matches!(
                h.state().ops.as_slice(),
                [Op::FitLanes(r), Op::Remove { .. }] if *r == root
            ),
            "rewritten with the first edit"
        );
    }

    #[test]
    fn trees_that_do_not_fit_fall_back_to_the_list() {
        let (mut p, root) = button_with(&[]);
        p.add_child(&root, "actions", Action::new(&NewAction::Tempo));
        p.add_child(&root, "actions", Action::new(&NewAction::Tempo));
        let h = harness(p, root, Kind::Own);
        assert_eq!(h.state().fits, Some(false));
    }
}
