//! Applications page: programs known to Joystick Gobloon (`apps.gob`) and their options: access
//! to hidden devices (the device hiding's application list, e.g. HidHide's, where the system has
//! one) and the profile (and mode) that runs while the program is in front. Switching access off
//! keeps the program on the page.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{self, Align, Layout, RichText, Vec2};
use gob_hide::{Backend, same_path};
use gob_i18n::I18n;

use crate::settings::{AppEntry, AppList, Settings};
use crate::style::{self, icon};

const NAME_WIDTH: f32 = 220.0;
const PROFILE_WIDTH: f32 = 190.0;
const MODE_WIDTH: f32 = 150.0;
/// Row index of the "any other program" entry in [`Edit`]s.
const OTHER_ROW: usize = usize::MAX;

pub struct AppsView {
    hh: Result<Arc<dyn Backend>, String>,
    list: AppList,
    loaded: bool,
    /// The application list: programs that see hidden devices, or in inverse mode the ones
    /// that do not.
    listed: Vec<PathBuf>,
    inverse: bool,
    error: Option<String>,
    /// Program whose file is gone: asking whether to remove it.
    confirm_remove: Option<PathBuf>,
    /// Modes of the profiles chosen here, read once per file (empty: unreadable).
    modes: HashMap<PathBuf, Vec<String>>,
    /// "Add a running program" while its menu is open: read once when it opens.
    running: Option<Vec<crate::platform::Program>>,
}

/// A change to one program's row.
enum Edit {
    Hiding(PathBuf, bool),
    Remove(PathBuf),
    Profile(usize, Option<PathBuf>),
    ChooseProfile(usize),
    Mode(usize, Option<String>),
}

impl AppsView {
    pub fn new() -> Self {
        Self {
            hh: gob_hide::load().map_err(|e| e.to_string()),
            list: AppList::load(),
            loaded: false,
            listed: Vec::new(),
            inverse: false,
            error: None,
            confirm_remove: None,
            modes: HashMap::new(),
            running: None,
        }
    }

    /// The system lets programs see hidden devices one by one (Linux without its system part
    /// hides from every program alike).
    fn hiding(&self) -> bool {
        self.hh.as_ref().is_ok_and(|hh| hh.capabilities().app_list)
    }

    /// Adds a program to the page; it sees hidden devices (whitelisted, or not blocked when
    /// inverse).
    fn add(&mut self, path: PathBuf) {
        if !self.list.apps.iter().any(|a| same_path(&a.path, &path)) {
            self.list.apps.push(AppEntry::new(path.clone()));
            self.list.save();
        }
        if self.hiding() && !self.inverse && !self.is_listed(&path) {
            self.apply(|hh| hh.set_app(&path, true));
        }
    }

    /// Mode names of a profile file, read once.
    fn modes_of(&mut self, profile: &Path) -> &[String] {
        self.modes.entry(profile.to_path_buf()).or_insert_with(|| {
            gob_gremlin::load(profile)
                .map(|p| p.modes.into_iter().map(|m| m.name).collect())
                .unwrap_or_else(|e| {
                    log::warn!("{}: {e}", profile.display());
                    Vec::new()
                })
        })
    }

    /// The programs of the page.
    pub fn apps(&self) -> &[AppEntry] {
        &self.list.apps
    }

    /// Lets Joystick Gobloon itself see hidden devices: adds it to the whitelist (not in inverse mode,
    /// where the list blocks programs instead).
    pub fn whitelist_self(&self) -> Option<Result<bool, String>> {
        let hh = self
            .hh
            .as_ref()
            .ok()
            .filter(|hh| hh.capabilities().app_list)?;
        let exe = std::env::current_exe().ok()?;
        let result = hh.apps_inverted().and_then(|inverse| {
            if inverse {
                Ok(false)
            } else {
                hh.ensure_app(&exe)
            }
        });
        Some(result.map_err(|e| e.to_string()))
    }

    /// Reads the application list; programs in it that are not on the page are added.
    fn refresh(&mut self) {
        self.loaded = true;
        if !self.hiding() {
            return;
        }
        let Ok(hh) = &self.hh else { return };
        let result = (|| {
            self.inverse = hh.apps_inverted()?;
            self.listed = hh.apps()?;
            Ok::<_, gob_hide::Error>(())
        })();
        if let Err(e) = &result {
            log::error!("reading the device hiding application list: {e}");
        }
        self.error = result.err().map(|e| e.to_string());
        let mut added = false;
        for path in &self.listed {
            if !self.list.apps.iter().any(|a| same_path(&a.path, path)) {
                self.list.apps.push(AppEntry::new(path.clone()));
                added = true;
            }
        }
        if added {
            self.list.save();
        }
    }

    /// Runs a change, then reloads the application list.
    fn apply(&mut self, change: impl FnOnce(&dyn Backend) -> Result<(), gob_hide::Error>) {
        if let Ok(hh) = &self.hh
            && let Err(e) = change(hh.as_ref())
        {
            log::error!("changing the device hiding application list: {e}");
            self.error = Some(e.to_string());
            return;
        }
        self.refresh();
    }

    fn is_listed(&self, exe: &Path) -> bool {
        self.listed.iter().any(|a| same_path(a, exe))
    }

    /// Takes a program out of the application list (its file may be gone already).
    fn unlist(&mut self, path: &Path) {
        if self.is_listed(path) {
            self.apply(|hh| hh.set_app(path, false));
        }
    }

    fn remove(&mut self, path: &Path) {
        self.unlist(path);
        self.list.apps.retain(|a| !same_path(&a.path, path));
        self.list.save();
    }

    /// Switches inverse mode, keeping Joystick Gobloon itself able to see hidden devices.
    fn set_inverse(&mut self, on: bool, settings: &Settings) {
        let own = std::env::current_exe().ok();
        self.apply(|hh| {
            if let Some(own) = &own
                && on
            {
                hh.set_app(own, false)?;
            }
            hh.set_apps_inverted(on)?;
            match &own {
                Some(own) if !on && settings.hidhide_whitelist_self => hh.ensure_app(own).map(drop),
                _ => Ok(()),
            }
        });
    }

    /// `running`: path of the Applications entry whose profile runs now (highlighted);
    /// `current`: the profile open in the window, offered in the profile lists.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        i18n: &I18n,
        settings: &Settings,
        running: Option<&Path>,
        current: Option<&Path>,
    ) {
        if !self.loaded {
            self.refresh();
        }
        let hiding = self.hiding();
        // Hiding that cannot let single programs through (Linux): a muted eye says so.
        let hides_from_all = !hiding && self.hh.is_ok();
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        ui.add_space(6.0);

        // Profiles to offer: the open one and the ones other programs use.
        let mut known: Vec<PathBuf> = current.map(Path::to_path_buf).into_iter().collect();
        for p in self.list.apps.iter().filter_map(|a| a.profile.clone()) {
            if !known.iter().any(|k| same_path(k, &p)) {
                known.push(p);
            }
        }
        let own = std::env::current_exe().ok();
        let mut edit = None;
        for i in 0..self.list.apps.len() {
            if let Some(profile) = self.list.apps[i].profile.clone() {
                self.modes_of(&profile);
            }
        }
        // "Any other program" first: the profile for whatever the list does not name.
        let other_index = self.list.apps.iter().position(AppEntry::is_other);
        let other = other_index.map_or_else(AppEntry::other, |i| self.list.apps[i].clone());
        if let Some(profile) = other.profile.clone() {
            self.modes_of(&profile);
        }
        let other_modes = other
            .profile
            .as_ref()
            .and_then(|p| self.modes.get(p))
            .map_or(&[][..], Vec::as_slice);
        let frame = egui::Frame::new()
            .fill(if running.is_some_and(|r| same_path(r, &other.path)) {
                ui.visuals().selection.bg_fill.gamma_multiply(0.35)
            } else {
                egui::Color32::TRANSPARENT
            })
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(6, 2));
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                if hiding || hides_from_all {
                    // Where the eye of the other rows is.
                    ui.add_space(ui.spacing().interact_size.y + ui.spacing().item_spacing.x);
                }
                row(
                    ui,
                    OTHER_ROW,
                    &other,
                    false,
                    &known,
                    other_modes,
                    i18n,
                    &mut edit,
                );
            });
        });
        ui.separator();
        if !self.list.apps.iter().any(|a| !a.is_other()) {
            crate::app::empty_state(ui, icon::APP_WINDOW, &i18n.tr("apps-empty"));
        }
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                for (i, app) in self.list.apps.iter().enumerate() {
                    if app.is_other() {
                        continue;
                    }
                    let is_running = running.is_some_and(|r| same_path(r, &app.path));
                    let fill = if is_running {
                        ui.visuals().selection.bg_fill.gamma_multiply(0.35)
                    } else if i % 2 == 1 {
                        ui.visuals().faint_bg_color
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let is_own = own.as_deref().is_some_and(|o| same_path(o, &app.path));
                    let modes = app
                        .profile
                        .as_ref()
                        .and_then(|p| self.modes.get(p))
                        .map_or(&[][..], Vec::as_slice);
                    let frame = egui::Frame::new()
                        .fill(fill)
                        .corner_radius(4)
                        .inner_margin(egui::Margin::symmetric(6, 2));
                    let shown = frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if hiding {
                                let listed = self.is_listed(&app.path);
                                let sees = listed != self.inverse;
                                let (glyph, tip) = if sees {
                                    (icon::EYE, i18n.tr("apps-sees"))
                                } else {
                                    (icon::EYE_CLOSED, i18n.tr("apps-blind"))
                                };
                                if style::icon_button(ui, true, glyph, &tip).clicked() {
                                    edit = Some(Edit::Hiding(app.path.clone(), !listed));
                                }
                            } else if hides_from_all {
                                // The size of the eye button it stands for.
                                let size = Vec2::splat(ui.spacing().interact_size.y);
                                ui.add_sized(
                                    size,
                                    egui::Label::new(
                                        RichText::new(icon::EYE_CLOSED)
                                            .size(style::ICON_SIZE)
                                            .weak(),
                                    ),
                                )
                                .on_hover_text(i18n.tr("apps-blind-all"));
                            }
                            row(ui, i, app, is_own, &known, modes, i18n, &mut edit);
                        });
                    });
                    if is_running {
                        shown.response.on_hover_text(i18n.tr("apps-running-tip"));
                    }
                }
            });
        match edit {
            Some(Edit::Hiding(path, listed)) => {
                if !path.exists() {
                    self.confirm_remove = Some(path);
                } else if listed {
                    self.apply(|hh| hh.set_app(&path, true));
                } else {
                    self.unlist(&path);
                }
            }
            Some(Edit::Remove(path)) => self.remove(&path),
            Some(Edit::Profile(i, profile)) => {
                let i = self.row_index(i);
                self.set_profile(i, profile);
            }
            Some(Edit::ChooseProfile(i)) => {
                let i = self.row_index(i);
                let mut dialog =
                    rfd::FileDialog::new().add_filter(i18n.tr("file-filter-gremlin"), &["xml"]);
                if let Some(dir) = settings.profile_dir.as_ref().filter(|d| d.is_dir()) {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.pick_file() {
                    self.set_profile(i, Some(path));
                }
            }
            Some(Edit::Mode(i, mode)) => {
                let i = self.row_index(i);
                self.list.apps[i].mode = mode;
                self.list.save();
            }
            None => {}
        }
        self.remove_dialog(ui.ctx(), i18n);
    }

    /// Index into the list of an [`Edit`]'s row; the "any other program" entry is added when
    /// first changed.
    fn row_index(&mut self, i: usize) -> usize {
        if i != OTHER_ROW {
            return i;
        }
        if let Some(i) = self.list.apps.iter().position(AppEntry::is_other) {
            return i;
        }
        self.list.apps.push(AppEntry::other());
        self.list.apps.len() - 1
    }

    fn set_profile(&mut self, i: usize, profile: Option<PathBuf>) {
        let app = &mut self.list.apps[i];
        if app.profile != profile {
            app.profile = profile;
            app.mode = None;
            self.list.save();
        }
    }

    /// "Add a running program": the programs with a window that are not on the page yet.
    /// The page's toolbar buttons: add a program (picked from a file or from the running
    /// ones), read the list again, and, where hiding can let single programs through, swap
    /// which programs see the hidden devices.
    pub fn toolbar(&mut self, ui: &mut egui::Ui, i18n: &I18n, settings: &Settings) {
        let mut picked = None;
        let mut browse = false;
        let (label, tip) = (i18n.tr("tb-add"), i18n.tr("apps-add"));
        let menu = style::toolbar_menu(
            ui,
            style::ToolbarItem::new(icon::APP_WINDOW, &label, &tip).badge(icon::PLUS),
            |ui| {
                if ui
                    .button(format!(
                        "{}  {}",
                        icon::FOLDER_OPEN,
                        i18n.tr("apps-add-file")
                    ))
                    .clicked()
                {
                    browse = true;
                }
                ui.separator();
                ui.label(RichText::new(i18n.tr("apps-add-running")).weak());
                self.running_list(ui, i18n, &mut picked);
            },
        );
        if menu.is_none() || picked.is_some() {
            self.running = None;
        }
        if let Some(path) = picked {
            self.add(path);
        }
        if browse && let Some(path) = program_dialog().pick_file() {
            self.add(path);
        }
        let (label, tip) = (i18n.tr("tb-refresh"), i18n.tr("action-refresh"));
        if style::ToolbarItem::new(icon::ARROWS_CLOCKWISE, &label, &tip)
            .show(ui)
            .clicked()
        {
            self.list = AppList::load();
            self.modes.clear();
            self.refresh();
        }
        if self.hiding() {
            let inverse = self.inverse;
            let tip = format!(
                "{}\n{}",
                i18n.tr("apps-inverse"),
                i18n.tr("apps-inverse-tip")
            );
            let label = i18n.tr("tb-inverse");
            if style::ToolbarItem::new(icon::SWAP, &label, &tip)
                .selected(inverse)
                .show(ui)
                .clicked()
            {
                self.set_inverse(!inverse, settings);
            }
        }
    }

    /// The running programs not on the page yet, as menu entries; the clicked one goes to
    /// `picked`.
    fn running_list(&mut self, ui: &mut egui::Ui, i18n: &I18n, picked: &mut Option<PathBuf>) {
        let list = &self.list;
        let programs = self.running.get_or_insert_with(|| {
            let own = std::env::current_exe().ok();
            let mut programs = crate::platform::running_programs();
            programs.retain(|p| {
                !own.as_deref().is_some_and(|o| same_path(o, &p.path))
                    && !list.apps.iter().any(|a| same_path(&a.path, &p.path))
            });
            programs.sort_by_key(|p| p.name.to_lowercase());
            programs.dedup_by(|a, b| same_path(&a.path, &b.path));
            programs
        });
        if programs.is_empty() {
            ui.label(RichText::new(i18n.tr("apps-add-running-none")).weak());
        }
        egui::ScrollArea::vertical()
            .max_height(400.0)
            .show(ui, |ui| {
                for p in programs.iter() {
                    let r = ui
                        .button(&p.name)
                        .on_hover_text(p.path.display().to_string());
                    if r.clicked() {
                        *picked = Some(p.path.clone());
                        ui.close();
                    }
                }
            });
    }

    /// The program's file is gone: offer to remove it from the page.
    fn remove_dialog(&mut self, ctx: &egui::Context, i18n: &I18n) {
        let Some(path) = self.confirm_remove.clone() else {
            return;
        };
        let mut choice = None;
        style::modal(ctx, "apps-remove").show(ctx, |ui| {
            ui.set_width(420.0);
            style::dialog_title(ui, Some((icon::TRASH, None)), &i18n.tr("apps-missing"));
            ui.label(path.display().to_string());
            ui.add_space(style::SPACE_XS);
            ui.label(i18n.tr("apps-missing-text"));
            let remove = format!("{}  {}", icon::TRASH, i18n.tr("apps-remove"));
            let buttons = [
                style::DialogButton::primary(remove),
                style::DialogButton::secondary(i18n.tr("cancel")),
            ];
            if let Some(i) = style::dialog_buttons(ui, &buttons) {
                choice = Some(i == 0);
            }
        });
        if let Some(remove) = choice {
            self.confirm_remove = None;
            if remove {
                self.remove(&path);
            }
        }
    }
}

/// Name, path (shortened, full in the tooltip), profile, mode and the remove button of one
/// program.
#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut egui::Ui,
    i: usize,
    app: &AppEntry,
    own: bool,
    known: &[PathBuf],
    modes: &[String],
    i18n: &I18n,
    edit: &mut Option<Edit>,
) {
    let path = &app.path;
    let h = ui.spacing().interact_size.y;
    let other = app.is_other();
    let exists = other || path.exists();
    let full = if other {
        i18n.tr("apps-other-tip")
    } else {
        path.display().to_string()
    };
    let mut name = path
        .file_name()
        .map_or_else(|| full.clone(), |n| n.to_string_lossy().into_owned());
    if own {
        name = format!("{}  {name}", icon::STAR);
    }
    if other {
        name = format!("{}  {}", icon::ASTERISK, i18n.tr("apps-other"));
    }
    let name = if exists {
        RichText::new(name)
    } else {
        RichText::new(name).weak()
    };
    ui.allocate_ui_with_layout(
        Vec2::new(NAME_WIDTH, h),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(NAME_WIDTH);
            ui.add(egui::Label::new(name).truncate())
                .on_hover_text(&full);
            if !exists {
                ui.label(RichText::new(icon::FILE_X).weak())
                    .on_hover_text(i18n.tr("apps-missing"));
            }
        },
    );
    let file_name = |p: &Path| {
        p.file_name().map_or_else(
            || p.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    };
    let none = i18n.tr("apps-profile-none");
    let selected = app
        .profile
        .as_deref()
        .map_or_else(|| none.clone(), file_name);
    let start = i18n.tr("apps-mode-start");
    let mode = app.mode.clone().unwrap_or_else(|| start.clone());
    // From the right: remove, mode, profile; the path gets what is left.
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if other {
            // Where the remove button of the other rows is.
            ui.add_space(h + ui.spacing().item_spacing.x);
        } else if style::icon_button(ui, true, icon::TRASH, &i18n.tr("apps-remove")).clicked() {
            *edit = Some(Edit::Remove(path.to_path_buf()));
        }
        ui.add_enabled_ui(app.profile.is_some() && !modes.is_empty(), |ui| {
            let combo = egui::ComboBox::from_id_salt(("app-mode", i))
                .width(MODE_WIDTH)
                .truncate()
                .selected_text(format!("{}  {mode}", icon::STACK))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(app.mode.is_none(), &start).clicked() {
                        *edit = Some(Edit::Mode(i, None));
                    }
                    for m in modes {
                        if ui
                            .selectable_label(app.mode.as_ref() == Some(m), m)
                            .clicked()
                        {
                            *edit = Some(Edit::Mode(i, Some(m.clone())));
                        }
                    }
                });
            combo.response.on_hover_text(i18n.tr("apps-mode-tip"));
        });
        ui.add_enabled_ui(!own, |ui| {
            let combo = egui::ComboBox::from_id_salt(("app-profile", i))
                .width(PROFILE_WIDTH)
                .truncate()
                .selected_text(format!("{}  {selected}", icon::FILE_TEXT))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(app.profile.is_none(), &none).clicked() {
                        *edit = Some(Edit::Profile(i, None));
                    }
                    for p in known {
                        let chosen = app.profile.as_deref().is_some_and(|a| same_path(a, p));
                        let r = ui
                            .selectable_label(chosen, file_name(p))
                            .on_hover_text(p.display().to_string());
                        if r.clicked() {
                            *edit = Some(Edit::Profile(i, Some(p.clone())));
                        }
                    }
                    let choose =
                        format!("{}  {}", icon::FOLDER_OPEN, i18n.tr("apps-profile-choose"));
                    if ui.selectable_label(false, choose).clicked() {
                        *edit = Some(Edit::ChooseProfile(i));
                    }
                });
            let tip = i18n.tr(if own {
                "apps-own-no-profile"
            } else if other {
                "apps-other-tip"
            } else {
                "apps-profile-tip"
            });
            combo
                .response
                .on_hover_text(&tip)
                .on_disabled_hover_text(&tip);
        });
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            Vec2::new(width, h),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(width);
                ui.add(egui::Label::new(RichText::new(&full).weak()).truncate())
                    .on_hover_text(&full);
            },
        );
    });
}

/// File picker for programs, filtered to the platform's program files (Windows: `.exe`).
fn program_dialog() -> rfd::FileDialog {
    let extensions = crate::platform::program_extensions();
    let dialog = rfd::FileDialog::new();
    if extensions.is_empty() {
        dialog
    } else {
        dialog.add_filter(extensions.join(", "), extensions)
    }
}
