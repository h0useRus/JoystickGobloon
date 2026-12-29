//! Loaded profile, import warnings for the user and the action tree widgets.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use gob_core::{Action, InputBinding, Profile};
use gob_gremlin::{ImportReport, Warning};
use gob_i18n::I18n;

use crate::action_editor::kind_icon;

pub struct LoadedProfile {
    pub profile: Profile,
    /// `None` for a new profile that was never saved.
    pub path: Option<PathBuf>,
    /// Changed since it was loaded or saved.
    pub dirty: bool,
    /// The file on disk (or a new profile) still opens in Joystick Gremlin.
    pub gremlin_file: bool,
    /// Name given to a new profile (the wizard asks for one): its file name until saved.
    pub name: Option<String>,
    /// Copy of the unsaved changes (`autosave`); a new profile's is named when it is made and
    /// written after the first edit.
    pub autosave: Option<PathBuf>,
    /// Edited since the copy was last written: when.
    pub autosave_after: Option<Instant>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    last_checkpoint: Option<Instant>,
}

/// Edits closer together than this form one undo step (typing, dragging).
const COALESCE: Duration = Duration::from_millis(700);
const UNDO_LIMIT: usize = 100;

/// A profile as it was, for undo and redo. Its actions and bindings, nearly all of a profile, are
/// shared with the step before: an edit changes a few of them, so a step is small.
struct Step {
    actions: Vec<Arc<Action>>,
    inputs: Vec<Arc<InputBinding>>,
    /// The rest; `library` and `inputs` are empty.
    rest: Profile,
}

impl Step {
    /// `profile` as it is now, sharing what `before` holds already.
    fn new(profile: &mut Profile, before: Option<&Self>) -> Self {
        // Taken out for the moment, so the copy of the rest is small.
        let library = std::mem::take(&mut profile.library);
        let bindings = std::mem::take(&mut profile.inputs);
        let step = Self {
            actions: share(&library, before.map_or(&[], |b| &b.actions)),
            inputs: share(&bindings, before.map_or(&[], |b| &b.inputs)),
            rest: profile.clone(),
        };
        profile.library = library;
        profile.inputs = bindings;
        step
    }

    fn restore(self) -> Profile {
        let mut profile = self.rest;
        profile.library = self.actions.into_iter().map(Arc::unwrap_or_clone).collect();
        profile.inputs = self.inputs.into_iter().map(Arc::unwrap_or_clone).collect();
        profile
    }
}

/// `items`, each the one of `before` where that is the same. Both keep their order apart from
/// what was added, removed or moved, so the next one is nearly always the match.
fn share<T: Clone + PartialEq>(items: &[T], before: &[Arc<T>]) -> Vec<Arc<T>> {
    /// How far past the expected place the match is looked for: a few added or removed at once.
    const AHEAD: usize = 16;
    let mut next = 0;
    let mut shared = Vec::with_capacity(items.len());
    for item in items {
        let ahead = before.iter().enumerate().skip(next).take(AHEAD);
        let found = ahead.into_iter().find(|(_, b)| ***b == *item);
        shared.push(match found {
            Some((i, b)) => {
                next = i + 1;
                b.clone()
            }
            None => Arc::new(item.clone()),
        });
    }
    shared
}

impl LoadedProfile {
    pub fn new(profile: Profile, path: Option<PathBuf>) -> Self {
        let gremlin_file = !profile.source.starts_with("Joystick Gobloon") || path.is_none();
        Self {
            profile,
            path,
            dirty: false,
            gremlin_file,
            name: None,
            autosave: None,
            autosave_after: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_checkpoint: None,
        }
    }

    /// Call before editing: remembers the current state for undo.
    pub fn checkpoint(&mut self) {
        if self.last_checkpoint.is_none_or(|t| t.elapsed() > COALESCE) {
            let step = Step::new(&mut self.profile, self.undo.last());
            self.undo.push(step);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_checkpoint = Some(Instant::now());
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let now = Step::new(&mut self.profile, Some(&previous));
        self.redo.push(now);
        self.profile = previous.restore();
        self.last_checkpoint = None;
        self.refresh();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let now = Step::new(&mut self.profile, Some(&next));
        self.undo.push(now);
        self.profile = next.restore();
        self.last_checkpoint = None;
        self.refresh();
        true
    }

    /// Call after editing the profile: marks it unsaved.
    pub fn refresh(&mut self) {
        self.dirty = true;
        self.autosave_after = Some(Instant::now());
    }

    pub fn file_name(&self) -> String {
        match (&self.path, &self.name) {
            (Some(p), _) => p.file_name().map_or_else(
                || "untitled.xml".into(),
                |n| n.to_string_lossy().into_owned(),
            ),
            (None, Some(name)) => format!("{name}.xml"),
            (None, None) => self
                .autosave
                .as_ref()
                .and_then(|a| a.file_name())
                .map_or_else(
                    || "untitled.xml".into(),
                    |n| n.to_string_lossy().into_owned(),
                ),
        }
    }
}

/// Kind icon plus the user's label (or the Gremlin type name when there is none).
pub(crate) fn display_name(action: &Action) -> String {
    let text = action
        .label()
        .filter(|l| !l.is_empty() && *l != "None")
        .unwrap_or(&action.kind);
    format!("{}  {text}", kind_icon(&action.kind))
}

/// Shows an action and its children; root containers are transparent, as in Gremlin.
pub fn action_tree(ui: &mut egui::Ui, index: &HashMap<&str, &Action>, id: &str, depth: usize) {
    let Some(action) = index.get(id) else {
        ui.colored_label(ui.visuals().error_fg_color, format!("? {id}"));
        return;
    };
    let children = action.child_ids();
    if action.kind == "root" {
        children
            .into_iter()
            .for_each(|c| action_tree(ui, index, c, depth));
        return;
    }
    let text = display_name(action);
    if children.is_empty() || depth > 16 {
        ui.label(text);
    } else {
        egui::CollapsingHeader::new(text)
            .id_salt(&action.id)
            .default_open(true)
            .show(ui, |ui| {
                children
                    .into_iter()
                    .for_each(|c| action_tree(ui, index, c, depth + 1));
            });
    }
}

/// Import problems the user should know about: actions that will not work.
/// Everything else from the report only goes to the log.
pub fn important_warnings(i18n: &I18n, r: &ImportReport) -> Vec<String> {
    r.warnings
        .iter()
        .filter_map(|w| match w {
            Warning::NotExecutable { kind, count } => Some(i18n.trf(
                "warn-not-executable",
                &[("kind", kind.clone().into()), ("count", (*count).into())],
            )),
            Warning::HasScripts => Some(i18n.tr("warn-scripts")),
            Warning::DanglingRef { .. } | Warning::UnknownMode(_) => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(lp: &mut LoadedProfile, name: &str) {
        lp.checkpoint();
        lp.profile.add_mode(name, None);
        lp.refresh();
    }

    #[test]
    fn undo_redo_and_coalescing() {
        let mut lp = LoadedProfile::new(Profile::default(), None);
        assert!(!lp.can_undo());
        edit(&mut lp, "A");
        edit(&mut lp, "B"); // within the coalescing window: same step as "A"
        assert_eq!(lp.profile.modes.len(), 3);
        assert!(lp.undo());
        assert_eq!(
            lp.profile.modes.len(),
            1,
            "both quick edits undone together"
        );
        assert!(!lp.can_undo());
        assert!(lp.redo());
        assert_eq!(lp.profile.modes.len(), 3);

        lp.last_checkpoint = None; // as if time passed
        edit(&mut lp, "C");
        assert!(!lp.can_redo(), "a new edit clears redo");
        assert!(lp.undo());
        assert_eq!(lp.profile.modes.len(), 3);
    }

    /// A profile with `n` actions, the way the tests change it.
    fn with_actions(n: usize) -> Profile {
        let mut profile = Profile::default();
        for i in 0..n {
            profile.library.push(Action::new_root());
            profile.library[i].id = format!("action-{i}");
        }
        profile
    }

    #[test]
    fn steps_restore_the_profile_and_share_what_is_the_same() {
        let first = with_actions(100);
        let mut second = first.clone();
        second.library.remove(10);
        second.library.insert(50, Action::new_root());
        second.library[70].kind = "other".into();
        second.add_mode("A", None);

        let before = Step::new(&mut first.clone(), None);
        let mut now = second.clone();
        let after = Step::new(&mut now, Some(&before));
        assert_eq!(now, second, "taking a step leaves the profile alone");
        let shared = |a: &&Arc<Action>| before.actions.iter().any(|b| Arc::ptr_eq(a, b));
        assert_eq!(after.actions.iter().filter(shared).count(), 98);
        assert_eq!(after.restore(), second);
        assert_eq!(before.restore(), first);
    }

    #[test]
    fn undo_and_redo_go_through_every_state() {
        let mut lp = LoadedProfile::new(with_actions(5), None);
        let mut states = vec![lp.profile.clone()];
        for i in 0..4 {
            lp.last_checkpoint = None;
            lp.checkpoint();
            lp.profile.library.remove(i % 2);
            lp.refresh();
            states.push(lp.profile.clone());
        }
        for state in states.iter().rev().skip(1) {
            assert!(lp.undo());
            assert_eq!(&lp.profile, state);
        }
        for state in &states[1..] {
            assert!(lp.redo());
            assert_eq!(&lp.profile, state);
        }
        assert!(!lp.can_redo());
    }
}
