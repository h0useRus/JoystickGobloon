//! Linux desktop integration: XDG folders, a socket for the single instance, XDG autostart,
//! CJK fonts through fontconfig, light/dark from the desktop portal, the window and the tray
//! (GTK thread), device access (the udev
//! rule, gob-uinput's `access`), updates of the AppImage. The rest is shared with `none.rs`.

mod autostart;
mod fonts;
mod instance;
mod keys;
mod menu;
mod programs;
mod theme;
mod update;
mod window;

use std::path::{Path, PathBuf};
use std::time::Duration;

use gob_core::Key;

use super::none::Desktop as Fallback;

pub(crate) struct Desktop;

/// `$XDG_CONFIG_HOME`, by default `~/.config`.
fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// `key` in `user-dirs.dirs` (`XDG_DOCUMENTS_DIR="$HOME/Documents"`), `$HOME` replaced.
fn user_dir(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text
        .lines()
        .filter_map(|l| l.trim().split_once('='))
        .find(|(k, _)| k.trim() == key)?
        .1
        .trim()
        .trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None if value.starts_with('/') => Some(PathBuf::from(value)),
        None => None,
    }
}

/// `key` in `[section]` of an INI-style file like `kdeglobals`.
fn ini_value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name == section;
        } else if inside
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim());
        }
    }
    None
}

impl super::Desktop for Desktop {
    type InstanceEvent = instance::Event;
    type Window = window::Window;

    /// `$XDG_CONFIG_HOME/JoystickGobloon`, where gob-virtual and gob-hide look without one too.
    fn default_data_dir() -> Option<PathBuf> {
        Some(config_home()?.join("JoystickGobloon"))
    }

    /// `XDG_DOCUMENTS_DIR` from `user-dirs.dirs` when it exists, else the home folder.
    fn documents_dir() -> Option<PathBuf> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let text =
            std::fs::read_to_string(config_home()?.join("user-dirs.dirs")).unwrap_or_default();
        let documents = user_dir(&text, "XDG_DOCUMENTS_DIR", &home).filter(|d| d.is_dir());
        Some(documents.unwrap_or(home))
    }

    /// Games keep their settings in the Wine prefixes, which the export plugins search.
    fn local_app_data_dir() -> Option<PathBuf> {
        None
    }

    fn cjk_fonts() -> Vec<(&'static str, PathBuf)> {
        fonts::cjk()
    }

    /// In the user's editor for text files.
    fn open_text_file(path: &Path) {
        if let Err(e) = std::process::Command::new("xdg-open").arg(path).spawn() {
            log::warn!("xdg-open {}: {e}", path.display());
        }
    }

    /// Programs have no extension here: any file.
    fn program_extensions() -> &'static [&'static str] {
        &[]
    }

    fn local_time() -> String {
        // SAFETY: plain libc calls into locally owned structs.
        unsafe {
            let mut now: libc::timespec = std::mem::zeroed();
            libc::clock_gettime(libc::CLOCK_REALTIME, &mut now);
            let mut t: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now.tv_sec, &mut t);
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
                t.tm_year + 1900,
                t.tm_mon + 1,
                t.tm_mday,
                t.tm_hour,
                t.tm_min,
                t.tm_sec,
                now.tv_nsec / 1_000_000
            )
        }
    }

    fn claim_instance() -> Option<Self::InstanceEvent> {
        instance::claim()
    }

    fn listen_instance(event: Self::InstanceEvent, show: Box<dyn Fn() + Send>) {
        instance::listen(event, show);
    }

    /// Keyboards are read through evdev, which needs access the main udev rule leaves out (any
    /// program of the user could read what is typed): the user allows it on the Keyboard tab.
    fn keyboard_bindings() -> bool {
        true
    }

    fn keyboard_access() -> super::KeyboardAccess {
        use gob_uinput::access;
        if access::keyboard_rule_installed() {
            super::KeyboardAccess::Allowed
        } else if access::keyboards_readable() {
            super::KeyboardAccess::Open
        } else {
            super::KeyboardAccess::Missing
        }
    }

    fn set_keyboard_access(allow: bool) -> Result<(), String> {
        if allow {
            gob_uinput::access::install_keyboard()
        } else {
            gob_uinput::access::remove_keyboard()
        }
    }

    fn held_keys() -> Option<Vec<Key>> {
        keys::held()
    }

    fn key_held(key: Key) -> Option<bool> {
        if gob_input::key_held(key.scan_code, key.extended) {
            return Some(true);
        }
        // Not held: `held_keys` tells whether the keyboards can be read at all.
        gob_input::held_keys().map(|_| false)
    }

    fn key_name(key: Key) -> String {
        keys::name(key).unwrap_or_else(|| super::key_code(key))
    }

    fn dark_mode() -> Option<bool> {
        theme::dark_mode()
    }

    /// winit reports no theme changes on X11: the portal's do.
    fn watch_dark_mode(changed: Box<dyn Fn(Option<bool>) + Send>) {
        theme::watch(changed);
    }

    /// Also puts the program in the application menu (its icon in the dock).
    fn main_window(cc: &eframe::CreationContext<'_>) -> Option<Self::Window> {
        menu::integrate();
        window::main_window(cc)
    }

    fn hide_to_tray(w: Self::Window) {
        window::hide_to_tray(w);
    }

    fn show_window(w: Self::Window) {
        window::show(w);
    }

    fn on_tray_thread(f: Box<dyn FnOnce() + Send>) {
        window::on_tray_thread(f);
    }

    fn tray_supported() -> Result<(), String> {
        window::tray_supported()
    }

    fn minimize_window(w: Self::Window) {
        window::minimize(w);
    }

    fn in_tray(w: Self::Window) -> bool {
        window::in_tray(w)
    }

    fn window_shown(w: Self::Window) -> bool {
        window::shown(w)
    }

    /// Freed heap goes back to the system (glibc keeps it for later otherwise).
    fn trim_memory() {
        #[cfg(target_env = "gnu")]
        // SAFETY: takes no pointers; glibc locks its arenas itself.
        unsafe {
            libc::malloc_trim(0);
        }
    }

    /// The desktop's setting: KDE's `kdeglobals`, else GNOME's (GTK's) through gsettings,
    /// else 400 ms, the default of both.
    fn double_click_time() -> Duration {
        let kde = || {
            let text = std::fs::read_to_string(config_home()?.join("kdeglobals")).ok()?;
            ini_value(&text, "KDE", "DoubleClickInterval")?.parse().ok()
        };
        let gnome = || {
            let out = std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.peripherals.mouse", "double-click"])
                .output()
                .ok()?;
            // "400" or "uint32 400".
            let text = String::from_utf8(out.stdout).ok()?;
            text.split_whitespace().last()?.parse().ok()
        };
        let ms: u64 = kde().or_else(gnome).filter(|&ms| ms > 0).unwrap_or(400);
        Duration::from_millis(ms)
    }

    fn tray_icon_size() -> u32 {
        Fallback::tray_icon_size()
    }

    fn set_autostart(enabled: bool, arg: &str) -> Result<(), String> {
        autostart::set(enabled, arg)
    }

    /// With SystemGobloon running only controllers need access (it gives it too); virtual
    /// devices come from the service.
    fn device_access_missing() -> bool {
        // SystemGobloon gives the seat's user the controllers itself (its runtime rule), and the
        // nodes of hidden sticks are closed on purpose: nothing to grant while it runs.
        if gob_system::Client::connect().is_ok() {
            false
        } else {
            gob_uinput::access::missing()
        }
    }

    fn grant_device_access() -> Result<(), String> {
        gob_uinput::access::install()
    }

    /// The stick's hidraw node: buttons past 80 come from there.
    fn grant_all_buttons(vendor_id: u16, product_id: u16) -> Result<(), String> {
        gob_uinput::access::install_raw(vendor_id, product_id)
    }

    /// SystemGobloon, the systemd service shipped next to the program (in the AppImage too).
    fn system_part(version: &str) -> super::SystemPart {
        use super::SystemPart;
        use gob_system::install::{self, Status};
        let bundled = install::bundled_binary().is_some();
        match install::status(version) {
            Status::Unsupported => SystemPart::Unavailable,
            Status::NotInstalled if bundled => SystemPart::NotInstalled,
            Status::NotInstalled => SystemPart::Unavailable,
            Status::Stopped => SystemPart::Stopped,
            Status::Running { version: v } if v != version && bundled => {
                SystemPart::Outdated { version: v }
            }
            Status::Running { version } => SystemPart::Current { version },
        }
    }

    fn install_system_part() -> Result<(), String> {
        let binary = gob_system::install::bundled_binary()
            .ok_or("System Gobloon is not next to the program")?;
        // The service closes hidden sticks' raw HID nodes itself: the program's own rule for
        // that would keep them closed after the service shows them again.
        gob_system::install::install(&binary, &[gob_uinput::access::HIDDEN_RULE_PATH])
    }

    /// The rules the program's own hiding and devices need without the service are written in
    /// the same step: one password. No hidden stick: the hidden-stick rule is deleted (one left
    /// from before the service would keep a shown stick closed).
    fn remove_system_part() -> Result<(), String> {
        use gob_uinput::access;
        let hidden = access::hidden_rules(&gob_hide::closed_sticks());
        let mut files = Vec::new();
        if !std::path::Path::new(access::RULE_PATH).exists() {
            files.push((access::RULE_PATH, access::RULE));
        }
        if !hidden.is_empty() || std::path::Path::new(access::HIDDEN_RULE_PATH).exists() {
            files.push((access::HIDDEN_RULE_PATH, hidden.as_str()));
        }
        gob_system::install::remove(&files)
    }

    /// Started from an AppImage (it updates as one file).
    fn installed_copy(_exe_dir: &Path) -> bool {
        update::installed_copy()
    }

    /// Only AppImage copies update; a build or a package does not.
    fn update_asset(installed: bool) -> Option<&'static str> {
        installed.then_some("-x86_64.AppImage")
    }

    fn exe_name() -> &'static str {
        "JoystickGobloon"
    }

    /// The new AppImage replaces the running one and starts.
    fn run_installer(setup: &Path) -> Result<(), String> {
        update::replace_appimage(setup)
    }

    fn wait_for_process(pid: u32, timeout: Duration) {
        update::wait_for_process(pid, timeout);
    }

    fn process_running(pid: u32) -> bool {
        programs::process_running(pid)
    }

    fn process_started(pid: u32) -> Option<u64> {
        programs::process_started(pid)
    }

    fn foreground_program() -> Option<super::Program> {
        programs::foreground_program()
    }

    fn running_programs() -> Vec<super::Program> {
        programs::running_programs()
    }

    fn hidden_programs() -> Vec<super::Program> {
        programs::hidden_programs()
    }

    /// VmRSS of /proc/self/status (kB) and utime + stime of /proc/self/stat (clock ticks,
    /// 100 per second on every Linux the program runs on).
    fn usage() -> Option<super::Usage> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb: u64 = status
            .lines()
            .find_map(|l| l.strip_prefix("VmRSS:"))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        // After the command name in parentheses (which may hold spaces) come the state (field
        // 3), ..., utime (14) and stime (15).
        let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let ticks = |n: usize| fields.get(n)?.parse::<u64>().ok();
        let cpu = ticks(11)? + ticks(12)?;
        Some(super::Usage {
            memory: kb * 1024,
            cpu_time: Duration::from_millis(cpu * 10),
        })
    }

    /// The home folder, ~/Games and the drive_c of Wine, Proton (Steam) and Lutris prefixes.
    fn game_roots() -> Vec<String> {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Vec::new();
        };
        let mut roots = vec![home.clone(), home.join("Games"), home.join(".wine/drive_c")];
        let prefixes = |dir: PathBuf, tail: &str| -> Vec<PathBuf> {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path().join(tail))
                .collect()
        };
        for steam in [
            ".local/share/Steam",
            ".steam/steam",
            ".var/app/com.valvesoftware.Steam/data/Steam",
        ] {
            roots.extend(prefixes(
                home.join(steam).join("steamapps/compatdata"),
                "pfx/drive_c",
            ));
        }
        roots.extend(prefixes(home.join("Games"), "drive_c"));
        roots
            .into_iter()
            .filter(|r| r.is_dir())
            .map(|r| r.to_string_lossy().into_owned())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{ini_value, user_dir};

    #[test]
    fn kdeglobals_double_click() {
        let text = "[General]\nDoubleClickInterval=1\n\n[KDE]\nSingleClick=false\nDoubleClickInterval = 550\n";
        assert_eq!(ini_value(text, "KDE", "DoubleClickInterval"), Some("550"));
        assert_eq!(ini_value(text, "KDE", "Missing"), None);
        assert_eq!(ini_value("", "KDE", "DoubleClickInterval"), None);
    }

    #[test]
    fn user_dirs_documents() {
        let home = Path::new("/home/h0use");
        let text =
            "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\n";
        let key = "XDG_DOCUMENTS_DIR";
        assert_eq!(user_dir(text, key, home), Some(home.join("Dokumente")));
        let absolute = "XDG_DOCUMENTS_DIR=\"/data/docs\"";
        assert_eq!(
            user_dir(absolute, key, home),
            Some(PathBuf::from("/data/docs"))
        );
        assert_eq!(user_dir("", key, home), None);
    }
}
