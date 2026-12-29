//! Desktop integration per platform behind one interface, so the pages and the app logic stay the
//! same everywhere. `windows/`: Win32; `linux/`: XDG, GTK
//! tray, udev rule, AppImage updates; `none.rs`: what other platforms get (and Linux in part).

use std::path::{Path, PathBuf};
use std::time::Duration;

use gob_core::Key;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(windows))]
mod none;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux::Desktop as Current;
#[cfg(not(any(windows, target_os = "linux")))]
use none::Desktop as Current;
#[cfg(windows)]
use windows::Desktop as Current;

/// One platform's desktop integration.
pub(crate) trait Desktop {
    /// Wakes a running copy (see [`claim_instance`]).
    type InstanceEvent: Send + 'static;
    /// The main window, as the tray and the app's hiding logic address it.
    type Window: Copy + Send + Sync + 'static;

    /// Folder for settings, the app list and the log when the program has no portable one.
    fn default_data_dir() -> Option<PathBuf>;
    /// The user's documents folder, where the profile file dialogs start the first time.
    fn documents_dir() -> Option<PathBuf>;
    /// The user's local application data folder (%LOCALAPPDATA%), where some games keep their
    /// settings; `None` where there is no such folder.
    fn local_app_data_dir() -> Option<PathBuf>;
    /// Font files with Chinese and Korean glyphs: (egui font name, file).
    fn cjk_fonts() -> Vec<(&'static str, PathBuf)>;
    /// Opens a text file (the log) in the system's editor.
    fn open_text_file(path: &Path);
    /// File extensions of programs, for the file picker; empty: any file.
    fn program_extensions() -> &'static [&'static str];
    /// Local date and time for log lines.
    fn local_time() -> String;
    /// `Some` for the first running copy; `None` when another copy runs (it was woken).
    fn claim_instance() -> Option<Self::InstanceEvent>;
    /// Calls `show` whenever a later start wakes this copy.
    fn listen_instance(event: Self::InstanceEvent, show: Box<dyn Fn() + Send>);
    /// Keyboard keys can be bound as inputs (the Keyboard tab); reading them may need
    /// [`Desktop::keyboard_access`].
    fn keyboard_bindings() -> bool;
    /// Whether the program may read the keyboards, for keyboard bindings.
    fn keyboard_access() -> KeyboardAccess;
    /// Allows reading the keyboards or takes it back, with administrator rights (the system
    /// asks). Blocking: call it off the GUI thread.
    fn set_keyboard_access(allow: bool) -> Result<(), String>;
    /// Keyboard keys held right now; `None` when the program cannot see the keyboard's state
    /// (key recording then uses the window's own key events).
    fn held_keys() -> Option<Vec<Key>>;
    /// Whether one key is held; `None` as with [`Desktop::held_keys`]. Cheaper than reading
    /// every key where the system can ask for one.
    fn key_held(key: Key) -> Option<bool> {
        Self::held_keys().map(|held| held.contains(&key))
    }
    /// A key's name in the current keyboard layout, e.g. "Right Ctrl".
    fn key_name(key: Key) -> String;
    /// The system's light/dark setting: `Some(true)` dark, `Some(false)` light, `None` when it
    /// cannot be read. Used where the window library cannot tell it.
    fn dark_mode() -> Option<bool>;
    /// Calls `changed` with the new setting whenever the system's light/dark setting changes and
    /// the window library does not report it itself; may call it from another thread.
    fn watch_dark_mode(changed: Box<dyn Fn(Option<bool>) + Send>);

    /// The main window; `None` where the platform cannot address it (the app then hides and
    /// shows it through eframe only).
    fn main_window(cc: &eframe::CreationContext<'_>) -> Option<Self::Window>;
    /// Puts the window into the tray. It must keep getting frames there (the app's logic runs
    /// in them) without being drawn on screen or in the task switcher. May be called from inside
    /// the window's event handling.
    fn hide_to_tray(window: Self::Window);
    /// Shows the window again, from the tray or minimized.
    fn show_window(window: Self::Window);
    /// Runs `f` on the thread the tray icon lives on (where its menu callbacks run too): the
    /// calling thread, or the platform's own tray thread.
    fn on_tray_thread(f: Box<dyn FnOnce() + Send>);
    /// Whether a tray icon can be shown; `Err` says why not (e.g. a missing system library).
    fn tray_supported() -> Result<(), String>;
    fn minimize_window(window: Self::Window);
    fn in_tray(window: Self::Window) -> bool;
    /// On screen: visible, not minimized, not in the tray.
    fn window_shown(window: Self::Window) -> bool;
    /// Gives memory the program holds but does not use back to the system (called a while
    /// after the window went to the tray or behind another program); what is touched again comes
    /// back by itself.
    fn trim_memory();
    /// The user's double-click time (a tray click waits for it).
    fn double_click_time() -> Duration;
    /// Size of a tray icon in pixels at the current display scaling.
    fn tray_icon_size() -> u32;
    /// Starts the running program with `arg` when the user logs on, or stops doing so.
    fn set_autostart(enabled: bool, arg: &str) -> Result<(), String>;
    /// The user lacks access to devices the program needs (controllers, virtual devices) that
    /// [`Desktop::grant_device_access`] can give.
    fn device_access_missing() -> bool;
    /// Gives the user that access once and for good, with administrator rights (the system
    /// asks). Blocking: call it off the GUI thread.
    fn grant_device_access() -> Result<(), String>;
    /// Lets the program read every button of the controller with these ids where the system
    /// passes on only some ([`gob_input::DeviceInfo::unread_buttons`]), with administrator
    /// rights. Blocking: call it off the GUI thread.
    fn grant_all_buttons(vendor_id: u16, product_id: u16) -> Result<(), String>;
    /// The system part (SystemGobloon: hiding from every program, virtual devices that stay)
    /// as it is here, compared with this program's `version`.
    fn system_part(version: &str) -> SystemPart;
    /// Installs, updates or starts it with administrator rights (the system asks) and waits
    /// until it answers. Blocking: call it off the GUI thread.
    fn install_system_part() -> Result<(), String>;
    /// Removes it like [`Desktop::install_system_part`].
    fn remove_system_part() -> Result<(), String>;

    /// The copy in `exe_dir` is managed by the system's installer (it updates through a new one).
    fn installed_copy(exe_dir: &Path) -> bool;
    /// End of the release asset name this copy updates from; `None`: no updates here yet.
    fn update_asset(installed: bool) -> Option<&'static str>;
    /// File name of the program in a release.
    fn exe_name() -> &'static str;
    /// Runs a downloaded installer; it closes this copy and starts the new one.
    fn run_installer(setup: &Path) -> Result<(), String>;
    /// Waits until process `pid` exits, at most `timeout`.
    fn wait_for_process(pid: u32, timeout: Duration);
    /// Whether process `pid` still runs.
    fn process_running(pid: u32) -> bool;
    /// When process `pid` started, in any unit that tells two processes with the same id
    /// apart; `None` when it does not run or the system does not tell.
    fn process_started(_pid: u32) -> Option<u64> {
        None
    }

    /// The program in the foreground (its window has the focus); `None` when there is none or
    /// the system does not tell.
    fn foreground_program() -> Option<Program>;
    /// Running programs with a window the user can switch to.
    fn running_programs() -> Vec<Program>;
    /// Programs that may have the window in front when [`Desktop::foreground_program`] sees
    /// none (a window the system does not show to it), newest first; empty where it always
    /// sees the window in front.
    fn hidden_programs() -> Vec<Program> {
        Vec::new()
    }
    /// Whether this platform can bring another program's window to the front
    /// ([`Desktop::bring_to_front`]).
    fn window_switching() -> bool {
        false
    }
    /// The window in front as an opaque number; `None` when there is none or the system does
    /// not tell.
    fn front_window() -> Option<u64> {
        None
    }
    /// Whether `window` (from [`Desktop::front_window`]) is one of this program's own.
    fn own_window(_window: u64) -> bool {
        false
    }
    /// Brings `window` to the front; false when it is gone or the system refused.
    fn bring_to_front(_window: u64) -> bool {
        false
    }
    /// Folders game export plugins search for games: the drives on Windows; the home folder and
    /// the Wine and Proton prefixes' drive_c on Linux.
    fn game_roots() -> Vec<String>;
    /// What the program uses now: memory (its working set: RAM, not swapped out) and the CPU
    /// time of all its threads so far; `None` where the system does not tell. Cheap system
    /// calls, no sampling thread.
    fn usage() -> Option<Usage>;
}

/// A running program, for switching profiles by program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    pub pid: u32,
    /// The program's file name as the user knows it (a Windows game under Wine: its .exe).
    pub name: String,
    /// Its program file (under Wine: the .exe's path as Wine names it).
    pub path: PathBuf,
}

impl Program {
    pub fn new(pid: u32, path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy())
            .into_owned();
        Self { pid, name, path }
    }
}

/// Whether the program may read the keyboards ([`keyboard_access`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyboardAccess {
    /// It may without anything from the program (Windows, the `input` group on Linux).
    Open,
    /// It may because the user allowed it in the program; [`set_keyboard_access`] takes it back.
    Allowed,
    /// It may not; [`set_keyboard_access`] can allow it.
    Missing,
}

/// The system part ([`system_part`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) enum SystemPart {
    /// Not on this system, or not shipped with this copy.
    Unavailable,
    NotInstalled,
    /// Installed but not answering.
    Stopped,
    /// Another version than the program's runs.
    Outdated {
        version: String,
    },
    Current {
        version: String,
    },
}

/// What a later start signals to wake this copy.
pub(crate) type InstanceEvent = <Current as Desktop>::InstanceEvent;
/// The main window (an opaque handle).
pub(crate) type Window = <Current as Desktop>::Window;

pub(crate) fn default_data_dir() -> Option<PathBuf> {
    Current::default_data_dir()
}

pub(crate) fn documents_dir() -> Option<PathBuf> {
    Current::documents_dir()
}

pub(crate) fn local_app_data_dir() -> Option<PathBuf> {
    Current::local_app_data_dir()
}

pub(crate) fn game_roots() -> Vec<String> {
    Current::game_roots()
}

pub(crate) fn usage() -> Option<Usage> {
    Current::usage()
}

/// See [`Desktop::usage`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Usage {
    /// Bytes.
    pub memory: u64,
    pub cpu_time: Duration,
}

pub(crate) fn cjk_fonts() -> Vec<(&'static str, PathBuf)> {
    Current::cjk_fonts()
}

pub(crate) fn open_text_file(path: &Path) {
    Current::open_text_file(path);
}

pub(crate) fn program_extensions() -> &'static [&'static str] {
    Current::program_extensions()
}

pub(crate) fn local_time() -> String {
    Current::local_time()
}

pub(crate) fn claim_instance() -> Option<InstanceEvent> {
    Current::claim_instance()
}

pub(crate) fn listen_instance(event: InstanceEvent, show: impl Fn() + Send + 'static) {
    Current::listen_instance(event, Box::new(show));
}

pub(crate) fn keyboard_bindings() -> bool {
    Current::keyboard_bindings()
}

pub(crate) fn keyboard_access() -> KeyboardAccess {
    Current::keyboard_access()
}

pub(crate) fn set_keyboard_access(allow: bool) -> Result<(), String> {
    Current::set_keyboard_access(allow)
}

pub(crate) fn held_keys() -> Option<Vec<Key>> {
    Current::held_keys()
}

pub(crate) fn key_held(key: Key) -> Option<bool> {
    Current::key_held(key)
}

pub(crate) fn key_name(key: Key) -> String {
    Current::key_name(key)
}

pub(crate) fn dark_mode() -> Option<bool> {
    Current::dark_mode()
}

pub(crate) fn watch_dark_mode(changed: impl Fn(Option<bool>) + Send + 'static) {
    Current::watch_dark_mode(Box::new(changed));
}

pub(crate) fn main_window(cc: &eframe::CreationContext<'_>) -> Option<Window> {
    Current::main_window(cc)
}

pub(crate) fn hide_to_tray(window: Window) {
    Current::hide_to_tray(window);
}

pub(crate) fn show_window(window: Window) {
    Current::show_window(window);
}

pub(crate) fn on_tray_thread(f: Box<dyn FnOnce() + Send>) {
    Current::on_tray_thread(f);
}

pub(crate) fn tray_supported() -> Result<(), String> {
    Current::tray_supported()
}

pub(crate) fn minimize_window(window: Window) {
    Current::minimize_window(window);
}

pub(crate) fn in_tray(window: Window) -> bool {
    Current::in_tray(window)
}

pub(crate) fn window_shown(window: Window) -> bool {
    Current::window_shown(window)
}

pub(crate) fn trim_memory() {
    Current::trim_memory();
}

pub(crate) fn double_click_time() -> Duration {
    Current::double_click_time()
}

pub(crate) fn tray_icon_size() -> u32 {
    Current::tray_icon_size()
}

pub(crate) fn set_autostart(enabled: bool, arg: &str) -> Result<(), String> {
    Current::set_autostart(enabled, arg)
}

pub(crate) fn device_access_missing() -> bool {
    Current::device_access_missing()
}

pub(crate) fn grant_device_access() -> Result<(), String> {
    Current::grant_device_access()
}

pub(crate) fn grant_all_buttons(vendor_id: u16, product_id: u16) -> Result<(), String> {
    Current::grant_all_buttons(vendor_id, product_id)
}

pub(crate) fn system_part(version: &str) -> SystemPart {
    Current::system_part(version)
}

pub(crate) fn install_system_part() -> Result<(), String> {
    Current::install_system_part()
}

pub(crate) fn remove_system_part() -> Result<(), String> {
    Current::remove_system_part()
}

pub(crate) fn installed_copy(exe_dir: &Path) -> bool {
    Current::installed_copy(exe_dir)
}

pub(crate) fn update_asset(installed: bool) -> Option<&'static str> {
    Current::update_asset(installed)
}

pub(crate) fn exe_name() -> &'static str {
    Current::exe_name()
}

pub(crate) fn run_installer(setup: &Path) -> Result<(), String> {
    Current::run_installer(setup)
}

pub(crate) fn process_running(pid: u32) -> bool {
    Current::process_running(pid)
}

/// A process, told apart from a later one the system gives the same id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Process {
    pub pid: u32,
    /// When it started ([`Desktop::process_started`]); `None` when that could not be read.
    started: Option<u64>,
}

impl Process {
    /// Process `pid` as it runs now.
    pub fn of(pid: u32) -> Self {
        Self {
            pid,
            started: Current::process_started(pid),
        }
    }

    /// Whether `pid` names this process (not a later one with its id).
    pub fn is(&self, pid: u32) -> bool {
        self.pid == pid && Self::of(pid).same_start(self)
    }

    /// Whether this process still runs (its id not taken by another one meanwhile).
    pub fn running(&self) -> bool {
        Current::process_running(self.pid) && Self::of(self.pid).same_start(self)
    }

    /// Start times differ only when both are known.
    fn same_start(&self, other: &Self) -> bool {
        match (self.started, other.started) {
            (Some(a), Some(b)) => a == b,
            _ => true,
        }
    }
}

pub(crate) fn wait_for_process(pid: u32, timeout: Duration) {
    Current::wait_for_process(pid, timeout);
}

pub(crate) fn foreground_program() -> Option<Program> {
    Current::foreground_program()
}

pub(crate) fn running_programs() -> Vec<Program> {
    Current::running_programs()
}

pub(crate) fn hidden_programs() -> Vec<Program> {
    Current::hidden_programs()
}

pub(crate) fn window_switching() -> bool {
    Current::window_switching()
}

pub(crate) fn front_window() -> Option<u64> {
    Current::front_window()
}

pub(crate) fn own_window(window: u64) -> bool {
    Current::own_window(window)
}

pub(crate) fn bring_to_front(window: u64) -> bool {
    Current::bring_to_front(window)
}

/// A key as its code, when the system has no name for it: `0x1d`, `E0 0x1d`.
fn key_code(key: Key) -> String {
    format!(
        "{}{:#04x}",
        if key.extended { "E0 " } else { "" },
        key.scan_code
    )
}
