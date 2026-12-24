//! Profile shortcut (Settings > General): a key combination (Ctrl+Alt+P unless changed) starts
//! and stops the current profile, also while a game has the focus or the window is in the tray.
//!
//! Watched on a thread of its own, like the overlay's and keep alive's shortcuts: the game has
//! the focus, so the window gets no key events, and eframe does not run the app while it is in
//! the tray. The thread starts and stops through the shared [`Activation`], as the tray menu
//! does. While the option is off the thread only sleeps.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui;
use gob_core::Key;

use crate::activation::{Activation, Job};

/// How often the shortcut is looked at while the option is on.
const POLL: Duration = Duration::from_millis(50);
/// How often the thread looks whether the option was switched on.
const IDLE: Duration = Duration::from_millis(250);
/// Ctrl+Alt+P as settings store keys (left Ctrl, left Alt, P).
pub const DEFAULT_KEYS: [u16; 3] = [0x1d, 0x38, 0x19];

#[derive(Default)]
struct Shared {
    /// The option is on.
    enabled: AtomicBool,
    /// No shortcut is being recorded in the settings.
    listening: AtomicBool,
    keys: Mutex<Vec<Key>>,
    /// The window's output tester holds a virtual device: the window lets go of it first and
    /// starts the profile itself.
    tester: AtomicBool,
    /// The shortcut asked the window to start the profile (see `tester`).
    start: AtomicBool,
    /// The profile was stopped by the shortcut since the window last looked.
    stopped: AtomicBool,
}

pub struct ProfileShortcut {
    shared: Arc<Shared>,
    /// The shortcut as the settings last gave it.
    codes: Vec<u16>,
}

fn run(shared: &Shared, activation: &Activation, ctx: &egui::Context) {
    let mut was_down = false;
    loop {
        if !shared.enabled.load(Ordering::Relaxed) {
            was_down = false;
            std::thread::sleep(IDLE);
            continue;
        }
        std::thread::sleep(POLL);
        let down = shared.listening.load(Ordering::Relaxed) && {
            let keys = shared
                .keys
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            crate::overlay::combo_down(&keys)
        };
        if down && !was_down {
            if activation.stop() {
                log::info!("profile stopped by its shortcut");
                shared.stopped.store(true, Ordering::Relaxed);
            } else if activation.profile_name().is_some() {
                log::info!("profile started by its shortcut");
                if shared.tester.load(Ordering::Relaxed) {
                    shared.start.store(true, Ordering::Relaxed);
                } else {
                    activation.start(Job::Shortcut);
                }
            }
            ctx.request_repaint();
        }
        was_down = down;
    }
}

impl ProfileShortcut {
    /// Starts the thread; `None` when it did not start (logged).
    pub fn start(activation: Activation, ctx: egui::Context) -> Option<Self> {
        let shared = Arc::new(Shared::default());
        let thread_shared = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("profile-shortcut".into())
            .spawn(move || run(&thread_shared, &activation, &ctx));
        if let Err(e) = spawned {
            log::error!("profile shortcut: its thread did not start ({e})");
            return None;
        }
        Some(Self {
            shared,
            codes: Vec::new(),
        })
    }

    /// The window's output tester holds a virtual device now (it does only while its page is
    /// shown, so the window is there to start the profile).
    pub fn set_tester(&self, holds: bool) {
        self.shared.tester.store(holds, Ordering::Relaxed);
    }

    /// The shortcut asks the window to start the profile, once.
    pub fn take_start(&self) -> bool {
        self.shared.start.swap(false, Ordering::Relaxed)
    }

    /// The settings as they are now; `listening` is false while a shortcut is being recorded.
    pub fn configure(&mut self, enabled: bool, listening: bool, keys: &[u16]) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
        self.shared.listening.store(listening, Ordering::Relaxed);
        if self.codes != keys {
            self.codes = keys.to_vec();
            *self.shared.keys.lock().unwrap_or_else(|e| e.into_inner()) = keys
                .iter()
                .map(|&c| crate::overlay::key_from_code(c))
                .collect();
        }
    }

    /// The shortcut stopped the profile since the last call (for the status bar).
    pub fn take_stopped(&self) -> bool {
        self.shared.stopped.swap(false, Ordering::Relaxed)
    }
}
