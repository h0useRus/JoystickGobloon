//! An input's actions as lanes ("When / What"): each moment of a button (press, release, while
//! held, short, long, single, double) has its own list of actions. Lanes are only a view of
//! the action tree, which stays as it is:
//! - press / release / while held = the root's children with activation press / release /
//!   both (or disallowed);
//! - short + long = one `tempo` child, single + double = one `double-tap` child, and both
//!   pairs together one `press-pattern` child (whose single lane also takes short presses).
//!
//! Inputs that fire once (voice, OSC, events) have one lane, axes and hats one value lane.
//! Trees that do not fit this shape are [`LaneView::Custom`] and keep the classic editor.

use crate::edit::NewAction;
use crate::{Action, ActivationMode, Item, PRESS_PATTERN, Profile, SendMode};

/// One lane of an input's actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lane {
    Press,
    Release,
    Held,
    Short,
    Long,
    Single,
    Double,
    /// Every time an input that only fires (voice command, OSC message, event) fires.
    Once,
    /// An axis' or hat's value.
    Value,
}

impl Lane {
    /// A button's lanes, in the order they are shown.
    pub const BUTTON: [Lane; 7] = [
        Lane::Press,
        Lane::Release,
        Lane::Held,
        Lane::Short,
        Lane::Long,
        Lane::Single,
        Lane::Double,
    ];

    /// Stable name, also the end of its i18n keys.
    pub fn name(self) -> &'static str {
        match self {
            Lane::Press => "press",
            Lane::Release => "release",
            Lane::Held => "held",
            Lane::Short => "short",
            Lane::Long => "long",
            Lane::Single => "single",
            Lane::Double => "double",
            Lane::Once => "once",
            Lane::Value => "value",
        }
    }

    /// Lanes run by a timer (inside tempo, double-tap or press-pattern).
    pub fn is_timed(self) -> bool {
        matches!(self, Lane::Short | Lane::Long | Lane::Single | Lane::Double)
    }

    /// Lanes whose actions see the input held down (an output can follow it or repeat).
    pub fn is_held(self) -> bool {
        matches!(self, Lane::Held | Lane::Long | Lane::Double | Lane::Value)
    }
}

/// What kind of input the lanes are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Button,
    /// Fires and is done: voice commands, OSC messages, profile events.
    Once,
    /// Axes and hats.
    Value,
}

/// The timer a button's timed lanes live in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Timed {
    /// Short + long.
    Tempo,
    /// Single + double.
    DoubleTap,
    /// Single (also short), double and long.
    Pattern,
}

impl Timed {
    fn of(kind: &str) -> Option<Self> {
        match kind {
            "tempo" => Some(Timed::Tempo),
            "double-tap" => Some(Timed::DoubleTap),
            PRESS_PATTERN => Some(Timed::Pattern),
            _ => None,
        }
    }

    /// The child group holding `lane`, if this timer has it.
    pub fn group(self, lane: Lane) -> Option<&'static str> {
        match (self, lane) {
            (Timed::Tempo, Lane::Short) => Some("short-actions"),
            (Timed::Tempo | Timed::Pattern, Lane::Long) => Some("long-actions"),
            (Timed::DoubleTap | Timed::Pattern, Lane::Single) => Some("single-actions"),
            (Timed::DoubleTap | Timed::Pattern, Lane::Double) => Some("double-actions"),
            _ => None,
        }
    }

    /// The lanes this timer has, in order.
    pub fn lanes(self) -> &'static [Lane] {
        match self {
            Timed::Tempo => &[Lane::Short, Lane::Long],
            Timed::DoubleTap => &[Lane::Single, Lane::Double],
            Timed::Pattern => &[Lane::Long, Lane::Single, Lane::Double],
        }
    }
}

/// The actions of one lane.
#[derive(Debug, Clone, PartialEq)]
pub struct LaneItems {
    pub lane: Lane,
    /// Where they live: the root or the timer action, and its child group.
    pub parent: String,
    pub group: &'static str,
    /// `(index among the group's children, action id)`, in order.
    pub items: Vec<(usize, String)>,
}

/// An input's actions seen as lanes.
#[derive(Debug, Clone, PartialEq)]
pub enum LaneView {
    Lanes {
        root: String,
        /// The timer action of the timed lanes, if there is one.
        timed: Option<(String, Timed)>,
        /// Every lane the input can have now, in order, also the empty ones (a button with a
        /// press pattern has no separate short lane).
        lanes: Vec<LaneItems>,
    },
    /// The tree does not fit lanes: shown in the classic editor.
    Custom,
}

impl LaneView {
    pub fn lane(&self, lane: Lane) -> Option<&LaneItems> {
        match self {
            LaneView::Lanes { lanes, .. } => lanes.iter().find(|l| l.lane == lane),
            LaneView::Custom => None,
        }
    }
}

/// Reads `root`'s actions as lanes. A timer action used in other places too is not split into
/// lanes (changing it here would change them there).
pub fn classify(profile: &Profile, root: &str, shape: Shape) -> LaneView {
    let Some(root_action) = profile.action(root) else {
        return LaneView::Custom;
    };
    let children = root_action.children("actions");
    let all = |lane| LaneItems {
        lane,
        parent: root.to_string(),
        group: "actions",
        items: children.iter().cloned().enumerate().collect(),
    };
    let timed_child = children
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let a = profile.action(c)?;
            Timed::of(&a.kind).map(|t| (i, a, t))
        })
        .collect::<Vec<_>>();
    match shape {
        Shape::Once | Shape::Value if !timed_child.is_empty() => return LaneView::Custom,
        Shape::Once => {
            return LaneView::Lanes {
                root: root.into(),
                timed: None,
                lanes: vec![all(Lane::Once)],
            };
        }
        Shape::Value => {
            return LaneView::Lanes {
                root: root.into(),
                timed: None,
                lanes: vec![all(Lane::Value)],
            };
        }
        Shape::Button => {}
    }
    if timed_child.len() > 1 {
        return LaneView::Custom;
    }
    let timed = match timed_child.first() {
        Some(&(_, a, t)) => {
            let plain = match t {
                Timed::Tempo => a.str("activate-on").unwrap_or("release") == "release",
                Timed::DoubleTap => a.str("activate-on").unwrap_or("exclusive") == "exclusive",
                Timed::Pattern => true,
            };
            let act = matches!(
                a.activation_mode(),
                ActivationMode::Both | ActivationMode::Disallowed
            );
            if !plain || !act || references(profile, &a.id) > 1 {
                return LaneView::Custom;
            }
            Some((a.id.clone(), t))
        }
        None => None,
    };
    let mut lanes = Vec::with_capacity(7);
    for lane in [Lane::Press, Lane::Release, Lane::Held] {
        let items = children
            .iter()
            .enumerate()
            .filter(|(i, _)| !timed_child.iter().any(|t| t.0 == *i))
            .filter(|(_, c)| {
                let act = profile
                    .action(c)
                    .map(Action::activation_mode)
                    .unwrap_or(ActivationMode::Both);
                lane == basic_lane(act)
            })
            .map(|(i, c)| (i, c.clone()))
            .collect();
        lanes.push(LaneItems {
            lane,
            parent: root.into(),
            group: "actions",
            items,
        });
    }
    for lane in [Lane::Short, Lane::Long, Lane::Single, Lane::Double] {
        match &timed {
            Some((id, t)) => {
                let Some(group) = t.group(lane) else {
                    // Single takes short presses in a press pattern; any other lane the timer
                    // lacks is there, empty: adding to it turns the timer into a press pattern.
                    if !(*t == Timed::Pattern && lane == Lane::Short) {
                        lanes.push(LaneItems {
                            lane,
                            parent: String::new(),
                            group: "",
                            items: Vec::new(),
                        });
                    }
                    continue;
                };
                let a = profile.action(id).expect("timer found above");
                lanes.push(LaneItems {
                    lane,
                    parent: id.clone(),
                    group,
                    items: a.children(group).into_iter().enumerate().collect(),
                });
            }
            // No timer yet: the lane is there, empty; adding to it makes one.
            None => lanes.push(LaneItems {
                lane,
                parent: String::new(),
                group: "",
                items: Vec::new(),
            }),
        }
    }
    LaneView::Lanes {
        root: root.into(),
        timed,
        lanes,
    }
}

/// How many times `id` is referenced: by other actions and as an input's root. Walks the
/// items without allocating, as the editor asks every frame.
fn references(profile: &Profile, id: &str) -> usize {
    fn count(items: &[Item], id: &str) -> usize {
        items
            .iter()
            .map(|i| match i {
                Item::ActionRef(c) => usize::from(c == id),
                Item::Group { items, .. } => count(items, id),
                _ => 0,
            })
            .sum()
    }
    let roots = profile
        .inputs
        .iter()
        .flat_map(|b| &b.configs)
        .filter(|c| c.root_action == id)
        .count();
    roots
        + profile
            .library
            .iter()
            .map(|a| count(&a.items, id))
            .sum::<usize>()
}

/// The one timer of `root` that keeps a button's actions out of lanes only by how it is set
/// up, and can be rewritten to fit them doing the same: a tempo on press (Gremlin's "activate
/// on press") runs its short actions at once and holds them until release, which is what While
/// held does. Returns its id.
fn press_tempo(profile: &Profile, root: &str) -> Option<String> {
    let mut timers = profile
        .action(root)?
        .children("actions")
        .into_iter()
        .filter_map(|c| profile.action(&c))
        .filter(|a| Timed::of(&a.kind).is_some());
    let tempo = timers.next()?;
    let plain_items = |g: &str| {
        tempo
            .group(g)
            .is_none_or(|items| items.iter().all(|i| matches!(i, Item::ActionRef(_))))
    };
    let fits = timers.next().is_none()
        && Timed::of(&tempo.kind) == Some(Timed::Tempo)
        && tempo.str("activate-on") == Some("press")
        && matches!(
            tempo.activation_mode(),
            ActivationMode::Both | ActivationMode::Disallowed
        )
        && references(profile, &tempo.id) == 1
        && plain_items("short-actions")
        // A timer among the short actions would be a second one on the input: no lanes.
        && tempo
            .children("short-actions")
            .iter()
            .filter_map(|c| profile.action(c))
            .all(|a| Timed::of(&a.kind).is_none());
    fits.then(|| tempo.id.clone())
}

/// Whether [`Profile::fit_lanes`] would turn `root`'s list into lanes.
pub fn can_fit(profile: &Profile, root: &str) -> bool {
    press_tempo(profile, root).is_some()
}

/// The lanes `root` will have once [`Profile::fit_lanes`] rewrote it, without changing the
/// profile: worked out on a copy of only `root`'s binding and actions. The lanes' parents,
/// groups and indices are the ones the rewrite gives, so edits made on them apply after it.
/// `None` when nothing fits.
pub fn fitted_view(profile: &Profile, root: &str, shape: Shape) -> Option<LaneView> {
    if shape != Shape::Button || !can_fit(profile, root) {
        return None;
    }
    let mut binding = profile
        .inputs
        .iter()
        .find(|b| b.configs.iter().any(|c| c.root_action == root))?
        .clone();
    binding.configs.retain(|c| c.root_action == root);
    let mut copy = Profile {
        inputs: vec![binding],
        library: profile.subtree(&[root.to_string()]),
        ..Profile::default()
    };
    copy.fit_lanes(root);
    match classify(&copy, root, shape) {
        LaneView::Custom => None,
        view => Some(view),
    }
}

fn basic_lane(act: ActivationMode) -> Lane {
    match act {
        ActivationMode::Press => Lane::Press,
        ActivationMode::Release => Lane::Release,
        ActivationMode::Both | ActivationMode::Disallowed => Lane::Held,
    }
}

/// The activation mode an action in `lane` has.
fn lane_activation(lane: Lane) -> &'static str {
    match lane {
        Lane::Press => "press",
        Lane::Release => "release",
        _ => "both",
    }
}

/// Whether an action works in `lane` as it is: its activation and send mode fit.
fn fits_lane(a: &Action, lane: Lane) -> bool {
    let activation = a
        .str("activation-mode")
        .is_none_or(|m| m == "disallowed" || m == lane_activation(lane));
    activation && (!has_send_mode(a) || allowed_send(lane, a.button_send().mode).is_ok())
}

/// Why something does not fit a lane (the end of its i18n key `lane-why-*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Needs the input held down: belongs in while held, long or double.
    NeedsHeld,
    /// For axes and hats only.
    ValueOnly,
    /// For buttons only.
    ButtonOnly,
    /// A timer of its own: switch on its lanes instead.
    UseLanes,
}

impl Why {
    pub fn name(self) -> &'static str {
        match self {
            Why::NeedsHeld => "needs-held",
            Why::ValueOnly => "value-only",
            Why::ButtonOnly => "button-only",
            Why::UseLanes => "use-lanes",
        }
    }
}

/// Whether a button output in `lane` may be sent the `mode` way.
pub fn allowed_send(lane: Lane, mode: SendMode) -> Result<(), Why> {
    match mode {
        // Press and release lanes see one edge: following it would never come up again.
        SendMode::Hold if matches!(lane, Lane::Press | Lane::Release) => Err(Why::NeedsHeld),
        // A pulse train lasts as long as the input is held.
        SendMode::Repeat if !lane.is_held() => Err(Why::NeedsHeld),
        _ => Ok(()),
    }
}

/// Whether an action of type `kind` may be added to `lane`.
pub fn allowed_kind(lane: Lane, kind: &str) -> Result<(), Why> {
    const VALUE_ONLY: &[&str] = &[
        "response-curve",
        "merge-axis",
        "dual-axis-deadzone",
        "split-axis",
        crate::AXIS_ZONES,
        "axis-delta",
        "hat-buttons",
    ];
    const TIMERS: &[&str] = &["tempo", "double-tap", PRESS_PATTERN];
    const HELD_ONLY: &[&str] = &["smart-toggle", "delay", "voice-input"];
    const BUTTON_ONLY: &[&str] = &[
        "smart-toggle",
        "delay",
        "voice-input",
        "chain",
        "macro",
        crate::BUTTON_AXIS,
    ];
    if TIMERS.contains(&kind) {
        return Err(Why::UseLanes);
    }
    if lane == Lane::Value {
        return if BUTTON_ONLY.contains(&kind) {
            Err(Why::ButtonOnly)
        } else {
            Ok(())
        };
    }
    if VALUE_ONLY.contains(&kind) {
        return Err(Why::ValueOnly);
    }
    if HELD_ONLY.contains(&kind) && !lane.is_held() {
        return Err(Why::NeedsHeld);
    }
    // A chain has no activation of its own (it needs each press and release): in Press or
    // Release it would land in While held.
    if kind == "chain" && matches!(lane, Lane::Press | Lane::Release) {
        return Err(Why::NeedsHeld);
    }
    Ok(())
}

/// Whether the action is a button output with a "How to send" (`send-mode`).
pub fn has_send_mode(action: &Action) -> bool {
    use crate::{ActionKind, InputType, MouseAction};
    match action.kind() {
        ActionKind::MapToVjoy { input_type, .. } => input_type == InputType::Button,
        ActionKind::MapToGamepad { control, .. } => !matches!(
            control,
            "left-x" | "left-y" | "right-x" | "right-y" | "lt" | "rt" | "dpad"
        ),
        ActionKind::MapToKeyboard { .. } => true,
        ActionKind::MapToMouse(m) => matches!(m, MouseAction::Button(_)),
        _ => false,
    }
}

/// How a button output added to `lane` is sent at first.
pub fn default_send(lane: Lane) -> SendMode {
    match lane {
        // Seen once: the output must still come up again.
        Lane::Press | Lane::Release => SendMode::Pulse,
        // Timed lanes get a press and its release from their timer, fired inputs from firing.
        _ => SendMode::Hold,
    }
}

impl Profile {
    /// Sets how a button output is sent; Hold is the plain action (no `send-*` properties) and
    /// the only mode that keeps "inverted".
    pub fn set_send_mode(&mut self, id: &str, mode: SendMode) {
        let Some(a) = self.action_mut(id) else {
            return;
        };
        if mode == SendMode::Hold {
            for name in [
                "send-mode",
                "send-pulse-ms",
                "send-delay-ms",
                "send-period-ms",
            ] {
                a.unset(name);
            }
            return;
        }
        a.set("send-mode", "string", mode.name());
        match a.kind.as_str() {
            "map-to-vjoy" => a.unset("button-inverted"),
            "map-to-gamepad" => a.unset("inverted"),
            _ => {}
        }
    }

    /// Adds `action` at the end of `lane` of the button bound to `root`, making or changing
    /// the timer the lane needs, and fits it to the lane ([`Profile::fit_to_lane`]). Returns
    /// its id.
    pub fn add_to_lane(&mut self, root: &str, lane: Lane, action: Action) -> Option<String> {
        let (parent, group) = self.lane_slot(root, lane)?;
        let id = self.add_child(&parent, group, action)?;
        self.fit_to_lane(&id, lane, true);
        Some(id)
    }

    /// Gives an action the activation `lane` needs (unless it has none) and, for a button
    /// output, a send mode that fits there: the lane's default when `reset_send`, else only
    /// when the one it has does not fit.
    pub fn fit_to_lane(&mut self, id: &str, lane: Lane, reset_send: bool) {
        let act = lane_activation(lane);
        let Some(a) = self.action_mut(id) else {
            return;
        };
        if a.str("activation-mode").is_some_and(|a| a != "disallowed") {
            a.set("activation-mode", "activation-mode", act);
        }
        if has_send_mode(a) && (reset_send || allowed_send(lane, a.button_send().mode).is_err()) {
            self.set_send_mode(id, default_send(lane));
        }
    }

    /// Fits the `index`-th action of `parent`'s `group` to `lane` ([`Profile::fit_to_lane`]). One
    /// used in other places too is left as it is there: a copy takes its place here when it has
    /// to change.
    pub fn fit_child_to_lane(
        &mut self,
        parent: &str,
        group: &str,
        index: usize,
        lane: Lane,
        reset_send: bool,
    ) {
        let child = |p: &Self| p.action(parent)?.children(group).get(index).cloned();
        let Some(mut id) = child(self) else {
            return;
        };
        let fits = self.action(&id).is_none_or(|a| fits_lane(a, lane));
        if !fits
            && references(self, &id) > 1
            && let Some(copy) = self.duplicate(&id)
        {
            if let Some(a) = self.action_mut(parent)
                && let Some(Item::ActionRef(r)) = a
                    .group_mut(group)
                    .iter_mut()
                    .filter(|i| matches!(i, Item::ActionRef(_)))
                    .nth(index)
            {
                r.clone_from(&copy);
            }
            id = copy;
        }
        self.fit_to_lane(&id, lane, reset_send);
    }

    /// Moves the lane action `id` (the `index`-th child of its group) to `lane`: activation and
    /// parent change, and its send mode if it does not fit there any more.
    pub fn move_to_lane(&mut self, root: &str, from: &LaneItems, index: usize, lane: Lane) -> bool {
        let Some((_, id)) = from.items.get(index).cloned() else {
            return false;
        };
        let Some((parent, group)) = self.lane_slot(root, lane) else {
            return false;
        };
        // The slot may have just turned a tempo or double-tap into a press pattern: take the
        // action from where it is now.
        let (old_parent, old_group) = self
            .lane_slot_existing(root, from.lane)
            .unwrap_or((from.parent.clone(), from.group));
        let Some(refs) = self.action_mut(&old_parent).map(|a| a.group_mut(old_group)) else {
            return false;
        };
        let Some(pos) = refs
            .iter()
            .position(|i| matches!(i, Item::ActionRef(c) if *c == id))
        else {
            return false;
        };
        refs.remove(pos);
        if let Some(a) = self.action_mut(&parent) {
            a.group_mut(group).push(Item::ActionRef(id));
        }
        let last = self
            .action(&parent)
            .map_or(0, |a| a.children(group).len().saturating_sub(1));
        self.fit_child_to_lane(&parent, group, last, lane, false);
        self.tidy_lanes(root);
        true
    }

    /// Removes every action of `lane`, then the timer if it has nothing left.
    pub fn clear_lane(&mut self, root: &str, lane: Lane) {
        let Some((parent, group)) = self.lane_slot_existing(root, lane) else {
            return;
        };
        if lane.is_timed() {
            if let Some(a) = self.action_mut(&parent) {
                a.group_mut(group)
                    .retain(|i| !matches!(i, Item::ActionRef(_)));
            }
        } else if let Some(a) = self.action(root) {
            let ids: Vec<String> = a.children("actions");
            // An axis' or hat's lane, and the lane of an input that only fires, hold them all.
            let all = matches!(lane, Lane::Value | Lane::Once);
            let keep: Vec<bool> = ids
                .iter()
                .map(|c| {
                    !all && self.action(c).is_none_or(|a| {
                        Timed::of(&a.kind).is_some() || basic_lane(a.activation_mode()) != lane
                    })
                })
                .collect();
            if let Some(a) = self.action_mut(root) {
                let mut n = 0;
                a.group_mut("actions").retain(|i| match i {
                    Item::ActionRef(_) => {
                        n += 1;
                        keep[n - 1]
                    }
                    _ => true,
                });
            }
        }
        self.tidy_lanes(root);
    }

    /// Rewrites `root`'s actions to fit lanes, doing the same: a tempo on press gives its short
    /// actions to the input itself (While held, or their own Press / Release) and becomes a
    /// tempo on release with only its long actions, or goes when it has none. False when
    /// nothing fits ([`can_fit`]).
    pub fn fit_lanes(&mut self, root: &str) -> bool {
        let Some(id) = press_tempo(self, root) else {
            return false;
        };
        let Some(tempo) = self.action_mut(&id) else {
            return false;
        };
        let short = std::mem::take(tempo.group_mut("short-actions"));
        tempo.set("activate-on", "string", "release");
        if let Some(r) = self.action_mut(root) {
            let items = r.group_mut("actions");
            let at = items
                .iter()
                .position(|i| matches!(i, Item::ActionRef(c) if *c == id))
                .unwrap_or(items.len());
            items.splice(at..at, short);
        }
        self.tidy_lanes(root);
        true
    }

    /// After lane actions were removed: a press pattern without long actions becomes a
    /// double-tap, one without double actions a tempo (only while the other lane of the pair
    /// has actions), and a timer with no actions goes.
    pub fn tidy_lanes(&mut self, root: &str) {
        let Some(timer) = self.timer_of(root) else {
            self.collect_garbage();
            return;
        };
        let (id, t) = timer;
        let a = self.action(&id).expect("timer found");
        let empty = |g: &str| a.children(g).is_empty();
        let all_empty = t.lanes().iter().filter_map(|&l| t.group(l)).all(&empty);
        if all_empty {
            if let Some(r) = self.action_mut(root) {
                r.group_mut("actions")
                    .retain(|i| !matches!(i, Item::ActionRef(c) if *c == id));
            }
        } else if t == Timed::Pattern && empty("long-actions") && !empty("double-actions") {
            self.replace_timer(root, &id, Timed::DoubleTap);
        } else if t == Timed::Pattern && empty("double-actions") && !empty("long-actions") {
            self.replace_timer(root, &id, Timed::Tempo);
        }
        // A pattern with only single actions stays one: a double-tap would hold them back for
        // its window and a tempo would drop them on a long press, where the pattern does not
        // wait for empty lanes.
        self.collect_garbage();
    }

    /// Where `lane`'s actions go now, without making a timer.
    fn lane_slot_existing(&self, root: &str, lane: Lane) -> Option<(String, &'static str)> {
        if !lane.is_timed() {
            return Some((root.into(), "actions"));
        }
        let (id, t) = self.timer_of(root)?;
        Some((
            id,
            t.group(lane).or(match (t, lane) {
                (Timed::Pattern, Lane::Short) => Some("single-actions"),
                _ => None,
            })?,
        ))
    }

    /// Where `lane`'s actions go (parent and child group), making the timer it needs or turning a tempo or double-tap
    /// into a press pattern when the other pair is wanted too.
    pub fn lane_slot(&mut self, root: &str, lane: Lane) -> Option<(String, &'static str)> {
        if !lane.is_timed() {
            return self.action(root).map(|_| (root.into(), "actions"));
        }
        let want = match lane {
            Lane::Short | Lane::Long => Timed::Tempo,
            _ => Timed::DoubleTap,
        };
        let id = match self.timer_of(root) {
            None => {
                let new = Action::new(match want {
                    Timed::Tempo => &NewAction::Tempo,
                    _ => &NewAction::DoubleTap,
                });
                self.add_child(root, "actions", new)?
            }
            Some((id, t)) if t == want || t == Timed::Pattern => id,
            // Long with a double-tap stays long; short joins single in the pattern.
            Some((id, _)) => self.replace_timer(root, &id, Timed::Pattern)?,
        };
        self.lane_slot_existing(root, lane).filter(|s| s.0 == id)
    }

    /// The root's timer child (tempo, double-tap or press pattern).
    fn timer_of(&self, root: &str) -> Option<(String, Timed)> {
        self.action(root)?
            .children("actions")
            .into_iter()
            .find_map(|c| Timed::of(&self.action(&c)?.kind).map(|t| (c, t)))
    }

    /// Replaces the timer `old` under `root` by a new one of kind `to`, in the same place,
    /// keeping its lanes (short goes into single) and timing. Returns the new id.
    fn replace_timer(&mut self, root: &str, old: &str, to: Timed) -> Option<String> {
        let a = self.action(old)?;
        let from = Timed::of(&a.kind)?;
        let lane = |l: Lane| from.group(l).map(|g| a.children(g)).unwrap_or_default();
        let (short, long, single, double) = (
            lane(Lane::Short),
            lane(Lane::Long),
            lane(Lane::Single),
            lane(Lane::Double),
        );
        // Tempo's threshold = the long press, double-tap's = the window for a second press.
        let long_time = match from {
            Timed::Tempo => a.str("threshold"),
            Timed::Pattern => a.str("long-threshold"),
            Timed::DoubleTap => None,
        }
        .map(String::from);
        let window = match from {
            Timed::DoubleTap => a.str("threshold"),
            Timed::Pattern => a.str("double-window"),
            Timed::Tempo => None,
        }
        .map(String::from);
        let mut new = Action::new(match to {
            Timed::Tempo => &NewAction::Tempo,
            Timed::DoubleTap => &NewAction::DoubleTap,
            Timed::Pattern => &NewAction::PressPattern,
        });
        let refs = |ids: Vec<String>| ids.into_iter().map(Item::ActionRef);
        match to {
            Timed::Tempo => {
                new.group_mut("short-actions")
                    .extend(refs(single.into_iter().chain(short).collect()));
                new.group_mut("long-actions").extend(refs(long));
                if let Some(t) = long_time {
                    new.set("threshold", "float", t);
                }
            }
            Timed::DoubleTap => {
                new.group_mut("single-actions")
                    .extend(refs(single.into_iter().chain(short).collect()));
                new.group_mut("double-actions").extend(refs(double));
                if let Some(t) = window {
                    new.set("threshold", "float", t);
                }
            }
            Timed::Pattern => {
                new.group_mut("single-actions")
                    .extend(refs(single.into_iter().chain(short).collect()));
                new.group_mut("double-actions").extend(refs(double));
                new.group_mut("long-actions").extend(refs(long));
                if let Some(t) = long_time {
                    new.set("long-threshold", "float", t);
                }
                if let Some(t) = window {
                    new.set("double-window", "float", t);
                }
            }
        }
        let new_id = new.id.clone();
        self.library.push(new);
        for item in self.action_mut(root)?.group_mut("actions") {
            if matches!(item, Item::ActionRef(c) if c == old) {
                *item = Item::ActionRef(new_id.clone());
            }
        }
        self.collect_garbage();
        Some(new_id)
    }
}

#[cfg(test)]
mod tests;
