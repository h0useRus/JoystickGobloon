//! The lane editor ("When / What"), switched on in Settings > Appearance: a button's actions
//! sorted into lanes by when they run (press, release, while held, short, long, single,
//! double), a When bar to switch moments on and off, and one lane for inputs that only fire
//! (voice commands, events). It draws the same cards as the classic editor (with the lane in
//! place of the activation and a How to send row) and edits through the same [`Op`]s, so the
//! two can be swapped at any time. Trees that do not fit lanes keep the classic list.
//!
//! Nothing is cached: each frame reads only the shown input's root and its children
//! ([`classify`]), and the state is dropped when the setting goes off.

use std::collections::HashSet;

use eframe::egui::{self, RichText};
use gob_core::lanes::{Lane, LaneItems, LaneView, Shape, Timed, classify};

use crate::action_editor::{AddKind, Editor, LaneCard, Op, lane_icon};
use crate::style::{self, icon};

#[derive(Default)]
pub struct LanesState {
    /// Moments switched on while their lane is still empty: (root action, lane).
    opened: HashSet<(String, Lane)>,
    /// A moment whose lane has actions is being switched off: (root, lane, how many), asked
    /// first.
    confirm: Option<(String, Lane, usize)>,
}

impl LanesState {
    /// Draws `root`'s actions as lanes, marked in the mode's `color` (none = the accent).
    /// False when they do not fit lanes: the caller draws the classic list instead (a note says
    /// why).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        root: &str,
        shape: Shape,
        color: Option<egui::Color32>,
    ) -> bool {
        let profile = editor.profile;
        let i18n = editor.i18n;
        let view = classify(profile, root, shape);
        let LaneView::Lanes { timed, lanes, .. } = &view else {
            ui.label(RichText::new(format!("{}  {}", icon::INFO, i18n.tr("lane-custom"))).weak())
                .on_hover_text(i18n.tr("lane-custom-tip"));
            return false;
        };
        let pattern = matches!(timed, Some((_, Timed::Pattern)));
        if shape == Shape::Button {
            self.when_bar(ui, editor, root, lanes, pattern);
            ui.add_space(4.0);
        }
        let first_op = editor.ops.len();
        let shown: Vec<&LaneItems> = lanes
            .iter()
            .filter(|l| {
                shape != Shape::Button
                    || !l.items.is_empty()
                    || self.opened.contains(&(root.to_string(), l.lane))
            })
            .collect();
        if shown.is_empty() {
            ui.label(RichText::new(i18n.tr("lane-none")).weak());
        }
        for items in shown {
            lane(ui, editor, root, items, shape == Shape::Button, color);
            ui.add_space(4.0);
        }
        // An action removed from a timed lane: the timer may turn back or go.
        let timer = timed.as_ref().map(|t| t.0.as_str());
        let removed = editor.ops[first_op..]
            .iter()
            .any(|op| matches!(op, Op::Remove { parent, .. } if Some(parent.as_str()) == timer));
        if removed {
            editor.ops.push(Op::TidyLanes(root.to_string()));
        }
        self.confirm_dialog(ui.ctx(), editor);
        true
    }

    /// One icon per moment: on = its lane is shown.
    fn when_bar(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut Editor,
        root: &str,
        lanes: &[LaneItems],
        pattern: bool,
    ) {
        let i18n = editor.i18n;
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon::CLOCK).size(style::ICON_SIZE))
                .on_hover_text(i18n.tr("lane-when-tip"));
            for lane in Lane::BUTTON {
                let name = i18n.tr(&format!("lane-{}", lane.name()));
                let tip = format!("{name}\n{}", i18n.tr(&format!("lane-{}-tip", lane.name())));
                // With all of short, long, single and double, single also takes short presses.
                if pattern && lane == Lane::Short {
                    ui.add_enabled_ui(false, |ui| {
                        style::icon_toggle(ui, true, lane_icon(lane), &tip)
                            .on_disabled_hover_text(i18n.tr("lane-short-in-single"));
                    });
                    continue;
                }
                let count = lanes
                    .iter()
                    .find(|l| l.lane == lane)
                    .map_or(0, |l| l.items.len());
                let key = (root.to_string(), lane);
                let on = count > 0 || self.opened.contains(&key);
                if style::icon_toggle(ui, on, lane_icon(lane), &tip).clicked() {
                    if !on {
                        self.opened.insert(key);
                    } else if count > 0 {
                        self.confirm = Some((root.to_string(), lane, count));
                    } else {
                        self.opened.remove(&key);
                    }
                }
            }
        });
    }

    /// Switching off a moment with actions removes them: asked first.
    fn confirm_dialog(&mut self, ctx: &egui::Context, editor: &mut Editor) {
        let Some((root, lane, count)) = self.confirm.clone() else {
            return;
        };
        let i18n = editor.i18n;
        let name = i18n.tr(&format!("lane-{}", lane.name()));
        let mut answer = None;
        let modal = style::modal(ctx, "lane-clear").show(ctx, |ui| {
            style::dialog_title(ui, Some((icon::TRASH, None)), &i18n.tr("lane-clear-title"));
            ui.label(i18n.trf(
                "lane-clear-text",
                &[("lane", name.into()), ("count", count.into())],
            ));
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
                self.opened.remove(&(root.clone(), lane));
                editor.ops.push(Op::ClearLane { root, lane });
                self.confirm = None;
            }
            Some(_) => self.confirm = None,
            None => {}
        }
    }
}

/// A lane: its header with the Add menu, then its actions' cards.
fn lane(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    root: &str,
    items: &LaneItems,
    movable: bool,
    color: Option<egui::Color32>,
) {
    let i18n = editor.i18n;
    let accent = color.unwrap_or_else(|| style::accent(ui));
    let name = i18n.tr(&format!("lane-{}", items.lane.name()));
    let frame = egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, accent.gamma_multiply(0.5)))
        .corner_radius(style::RADIUS)
        .inner_margin(8);
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(lane_icon(items.lane))
                    .size(style::ICON_SIZE)
                    .color(accent),
            );
            ui.label(RichText::new(&name).strong())
                .on_hover_text(i18n.tr(&format!("lane-{}-tip", items.lane.name())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                editor.lane = Some(LaneCard {
                    lane: items.lane,
                    pos: 0,
                    prev: None,
                    next: None,
                    movable: false,
                });
                let (root, lane) = (root.to_string(), items.lane);
                editor.add_menu(ui, Some(&root.clone()), move |action: AddKind| {
                    Op::AddToLane {
                        root: root.clone(),
                        lane,
                        action,
                    }
                });
            });
        });
        // A lane without a timer yet has no group: its actions come with the first add.
        let count = editor
            .profile
            .action(&items.parent)
            .map_or(0, |a| a.children(items.group).len());
        for (pos, (index, id)) in items.items.iter().enumerate() {
            editor.lane = Some(LaneCard {
                lane: items.lane,
                pos,
                prev: pos.checked_sub(1).map(|p| items.items[p].0),
                next: items.items.get(pos + 1).map(|n| n.0),
                movable,
            });
            editor.card(ui, &items.parent, items.group, *index, count, id, 0);
        }
        editor.lane = None;
    });
}
