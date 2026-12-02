//! Switching profiles by program: which program's profile should run, from the program in
//! front. Only a program with a profile in front switches; anything else in front (another
//! program, the desktop, Joystick Gobloon itself) keeps the running profile.
//! When the system sees no window in front but tells programs that may hold it unseen (a Wine
//! game with a native Wayland window), the newest of them with a profile counts as in front,
//! unless a window of Joystick Gobloon itself has the focus.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;

use crate::platform::Program;
use crate::settings::{AppEntry, program_key};

/// How often the program in front is looked up.
const INTERVAL: Duration = Duration::from_secs(1);

/// Looks up the program in front on its own thread while switching is on and wakes the app
/// when it changes (also with the window in the tray).
pub struct Watcher {
    on: Arc<AtomicBool>,
    /// A window of Joystick Gobloon has the focus (the system may not tell it, e.g. on Wayland).
    own_focused: Arc<AtomicBool>,
    /// Send the next reading even if it did not change.
    resend: Arc<AtomicBool>,
    /// [`AppEntry::key`] of the programs with a profile, for [`hidden_front`].
    programs: Arc<Mutex<Vec<String>>>,
    changed: Receiver<Option<Program>>,
}

impl Watcher {
    pub fn start(ctx: egui::Context) -> Self {
        let on = Arc::new(AtomicBool::new(false));
        let (tx, changed) = channel();
        let watching = on.clone();
        let programs = Arc::new(Mutex::new(Vec::new()));
        let keys = programs.clone();
        let own_focused = Arc::new(AtomicBool::new(false));
        let focused = own_focused.clone();
        let resend = Arc::new(AtomicBool::new(false));
        let again = resend.clone();
        let own = own_program();
        std::thread::Builder::new()
            .name("program-watcher".into())
            .spawn(move || {
                // Process of the window in front as last sent; `None`: send the next one.
                let mut last: Option<Option<u32>> = None;
                loop {
                    std::thread::sleep(INTERVAL);
                    if !watching.load(Ordering::Relaxed) {
                        last = None;
                        continue;
                    }
                    if again.swap(false, Ordering::Relaxed) {
                        last = None;
                    }
                    // A copy: the lookup below may take a while and the GUI sets the keys.
                    let keys = keys.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    let own_front = own.as_ref().filter(|_| focused.load(Ordering::Relaxed));
                    let (front, unseen) = front_program(&keys, own_front);
                    let pid = front.as_ref().map(|p| p.pid);
                    if last != Some(pid) {
                        last = Some(pid);
                        // What switching saw, for reports of a game that did not switch.
                        match &front {
                            Some(p) => log::debug!(
                                "program in front: {} (pid {}, {}){}",
                                p.name,
                                p.pid,
                                p.path.display(),
                                if unseen {
                                    ", running with no window in front this system shows"
                                } else {
                                    ""
                                }
                            ),
                            None => log::debug!(
                                "program in front: none readable (desktop, or a window this \
                                 system does not name)"
                            ),
                        }
                        if tx.send(front).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            })
            .expect("program watcher thread");
        Self {
            on,
            own_focused,
            resend,
            programs,
            changed,
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    /// Whether a window of Joystick Gobloon has the focus: then it is the program in front
    /// where the system does not name it, and no unseen game counts as in front.
    pub fn set_own_focused(&self, focused: bool) {
        self.own_focused.store(focused, Ordering::Relaxed);
    }

    /// Sends the program in front at the next look, changed or not (switching starts).
    pub fn refresh(&self) {
        self.resend.store(true, Ordering::Relaxed);
    }

    /// The programs of the Applications page, for a program in front the system does not see.
    pub fn set_programs(&self, apps: &[AppEntry]) {
        let keys = profile_keys(apps);
        let mut programs = self.programs.lock().unwrap_or_else(|e| e.into_inner());
        if *programs != keys {
            *programs = keys;
        }
    }

    /// The program in front, when it changed since the last call.
    pub fn changed(&self) -> Option<Option<Program>> {
        self.changed.try_iter().last()
    }
}

/// [`AppEntry::key`] of the programs with a profile of their own.
fn profile_keys(apps: &[AppEntry]) -> Vec<String> {
    apps.iter()
        .filter(|a| !a.is_other() && a.profile.is_some())
        .map(AppEntry::key)
        .collect()
}

/// Joystick Gobloon itself as a program, for a window of its own in front.
fn own_program() -> Option<Program> {
    let exe = std::env::current_exe().ok()?;
    Some(Program::new(std::process::id(), exe))
}

/// The program in front: the one the system sees, else the newest program it may not see
/// (a Wine game with a native Wayland window) with a profile (`keys`: [`profile_keys`]).
/// `own`: Joystick Gobloon itself when one of its windows has the focus, in front where the
/// system names no window (it then keeps the running profile). The flag: found unseen.
fn front_program(keys: &[String], own: Option<&Program>) -> (Option<Program>, bool) {
    if let Some(front) = crate::platform::foreground_program() {
        return (Some(front), false);
    }
    if let Some(own) = own {
        return (Some(own.clone()), false);
    }
    let front = hidden_front(crate::platform::hidden_programs(), keys);
    let unseen = front.is_some();
    (front, unseen)
}

/// The program in front when the system sees none: the first (newest) of `hidden` with a
/// profile; `keys` = [`AppEntry::key`] of the programs with one.
fn hidden_front(hidden: Vec<Program>, keys: &[String]) -> Option<Program> {
    hidden
        .into_iter()
        .find(|p| keys.contains(&program_key(&p.name)))
}

/// The program of the Applications page whose profile the program in front asks for; for any
/// other program (or the desktop) the "any other program" entry when it has a profile.
/// `own`: Joystick Gobloon's file name, which never gets a profile and keeps the running one.
pub fn choose<'a>(
    front: Option<&Program>,
    apps: &'a [AppEntry],
    own: &str,
) -> Option<&'a AppEntry> {
    let other = || apps.iter().find(|a| a.is_other() && a.profile.is_some());
    let Some(front) = front else {
        return other();
    };
    let key = program_key(&front.name);
    if key == program_key(own) {
        return None;
    }
    let mut named = apps
        .iter()
        .filter(|a| !a.is_other() && a.profile.is_some() && a.key() == key);
    // Copies of one program (a live and a test build) may have profiles of their own: the
    // entry of the copy running wins, else the first of its name.
    let first = named.clone().next();
    named
        .find(|a| gob_hide::same_path(&a.path, &front.path))
        .or(first)
        .or_else(other)
}

/// The program of the Applications page whose profile the program in front starts while no
/// profile runs; the "any other program" entry never starts one.
pub fn starter<'a>(front: &Program, apps: &'a [AppEntry], own: &str) -> Option<&'a AppEntry> {
    choose(Some(front), apps, own).filter(|app| !app.is_other())
}

/// Remembers which program chose the running profile, so it is applied once: coming back to
/// that program (alt-tab) keeps the profile as it runs, mode changes included.
#[derive(Default)]
pub struct Switcher {
    /// Path of the Applications entry whose profile was applied last (by path: copies of one
    /// program may have profiles of their own).
    applied: Option<PathBuf>,
    /// The entry whose profile could not be applied; tried again when its program comes to
    /// the front again.
    failed: Option<PathBuf>,
}

impl Switcher {
    /// Forgets the last program: the next check applies the program in front (Activate).
    pub fn reset(&mut self) {
        self.applied = None;
        self.failed = None;
    }

    /// Another program came to the front: a failed one may be tried again.
    pub fn front_changed(&mut self) {
        self.failed = None;
    }

    /// `app`'s profile runs now.
    pub fn applied(&mut self, app: &AppEntry) {
        self.applied = Some(app.path.clone());
        self.failed = None;
    }

    /// `app`'s profile could not be applied.
    pub fn failed(&mut self, app: &AppEntry) {
        self.failed = Some(app.path.clone());
    }

    /// The program whose profile [`Self::check`] would apply now, without applying it.
    pub fn due<'a>(
        &self,
        front: Option<&Program>,
        apps: &'a [AppEntry],
        own: &str,
    ) -> Option<&'a AppEntry> {
        let is = |p: &Option<PathBuf>, app: &AppEntry| {
            p.as_ref()
                .is_some_and(|p| gob_hide::same_path(p, &app.path))
        };
        choose(front, apps, own).filter(|app| !is(&self.applied, app) && !is(&self.failed, app))
    }
}

/// A controller of the profile and the attached device standing in for it (itself, or one of
/// the same name for a profile from another PC); `None`: not attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    pub id: String,
    pub name: String,
    pub by: Option<String>,
}

/// Which attached device serves each controller of the profile.
pub fn served(profile: &gob_core::Profile, devices: &[gob_input::DeviceState]) -> Vec<Served> {
    let aliases = crate::substitute_view::auto_aliases(profile, devices);
    profile
        .devices
        .iter()
        .filter(|d| !gob_core::is_builtin_device(&d.id))
        .map(|d| {
            let own = devices
                .iter()
                .find(|s| s.info.guid.eq_ignore_ascii_case(&d.id))
                .map(|s| s.info.guid.clone());
            Served {
                id: d.id.clone(),
                name: d.name.trim().to_string(),
                by: own.or_else(|| aliases.get(&d.id.to_ascii_lowercase()).cloned()),
            }
        })
        .collect()
}

/// How a controller of the running profile changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceChange {
    Disconnected(String),
    Connected(String),
    /// Attached again as another device (a new id).
    Replaced(String),
}

/// The changes from `before` to `after`; controllers only in one of them (the profile was
/// edited) do not count.
pub fn device_changes(before: &[Served], after: &[Served]) -> Vec<DeviceChange> {
    after
        .iter()
        .filter_map(|a| {
            let b = before.iter().find(|b| b.id == a.id)?;
            let name = a.name.clone();
            match (&b.by, &a.by) {
                (Some(_), None) => Some(DeviceChange::Disconnected(name)),
                (None, Some(_)) => Some(DeviceChange::Connected(name)),
                (Some(x), Some(y)) if !x.eq_ignore_ascii_case(y) => {
                    Some(DeviceChange::Replaced(name))
                }
                _ => None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
