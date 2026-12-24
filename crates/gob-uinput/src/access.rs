//! Device access for the logged-in user through a udev rule: `/dev/uinput` (virtual joysticks,
//! keyboard and mouse output) and the evdev nodes of game controllers. Most systems give both
//! to root only (or the `input` group). The rule tags them `uaccess`, so systemd-logind gives
//! the user at the seat access; it is installed once with administrator rights (`pkexec`), like
//! vJoy's configuration on Windows.
//!
//! Keyboards and mice are not in that rule: reading every keyboard is what keyboard bindings
//! need, but any program of the user could then read what is typed. Users who want keyboard or
//! mouse bindings opt in with a rule of its own ([`KEYBOARD_RULE`], [`install_keyboard`]) or the
//! `input` group.
//! Sticks with more than 80 buttons get read access to their raw HID node one by one
//! ([`install_raw`]). Hidden sticks get their raw HID node closed to the user again
//! ([`set_hidden_sticks`]).

use std::io;
use std::path::Path;
use std::process::Command;

/// Below 73: `uaccess` is applied by systemd's 73-seat-late.rules.
pub const RULE_PATH: &str = "/etc/udev/rules.d/70-joystick-gobloon.rules";

/// The rule file's text.
pub const RULE: &str = "\
# Joystick Gobloon: the user at the seat may use these devices (installed by Joystick Gobloon).
# Virtual joysticks, keyboard and mouse output.
KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"
# Game controllers (also our own virtual ones), for input and hiding.
SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_JOYSTICK}==\"1\", TAG+=\"uaccess\"
# 3D mice: relative X, Y, Z, Rx, Ry, Rz and nothing else; udev does not count them as joysticks.
SUBSYSTEM==\"input\", KERNEL==\"event*\", ATTRS{capabilities/rel}==\"3f\", TAG+=\"uaccess\"
";

/// Opt-in rule for keyboard and mouse bindings, in a file of its own so it can be removed alone.
pub const KEYBOARD_RULE_PATH: &str = "/etc/udev/rules.d/70-joystick-gobloon-keyboard.rules";

/// The keyboard rule's text.
pub const KEYBOARD_RULE: &str = "\
# Joystick Gobloon: the user at the seat may read keyboards and mice, for keyboard and mouse
# bindings (allowed in Joystick Gobloon; any program of the user can then read what is typed).
SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_KEYBOARD}==\"1\", TAG+=\"uaccess\"
SUBSYSTEM==\"input\", KERNEL==\"event*\", ENV{ID_INPUT_MOUSE}==\"1\", TAG+=\"uaccess\"
";

/// Rules giving the user at the seat read access to the raw HID node (hidraw) of single sticks,
/// one line per stick: the kernel passes at most 80 buttons on to evdev, the rest are read
/// from there. Per stick, never every hidraw node: keyboards have one too.
pub const RAW_RULE_PATH: &str = "/etc/udev/rules.d/70-joystick-gobloon-hidraw.rules";

const RAW_RULE_HEADER: &str = "\
# Joystick Gobloon: the user at the seat may read the raw HID device of these sticks, for their
# buttons past 80 (allowed per stick in Joystick Gobloon).
";

/// Rules closing the raw HID node (hidraw) of hidden sticks to the user, one line per stick:
/// hiding through evdev does not keep programs that read hidraw (Steam, SDL's HIDAPI, Wine) away.
/// After the rules giving access (`70-`, also [`RAW_RULE_PATH`]: hiding wins), before systemd
/// applies `uaccess` (73-seat-late.rules).
pub const HIDDEN_RULE_PATH: &str = "/etc/udev/rules.d/72-joystick-gobloon-hidden.rules";

const HIDDEN_RULE_HEADER: &str = "\
# Joystick Gobloon: only root may open the raw HID device of these sticks while they are hidden
# (hidden in Joystick Gobloon).
";

/// Writes the rule (`$1`), then has udev apply it to the devices that exist already.
const INSTALL_SCRIPT: &str = "printf '%s' \"$1\" > \"$2\" \
    && udevadm control --reload-rules \
    && udevadm trigger --action=change --subsystem-match=misc --sysname-match=uinput \
    && udevadm trigger --action=change --subsystem-match=input \
    && udevadm trigger --action=change --subsystem-match=hidraw";

/// Deletes the rule file `$1` and has udev apply the change. Access the user already got stays
/// until the device is connected again (udev does not take `uaccess` back on a change event).
const REMOVE_SCRIPT: &str = "rm -f \"$1\" \
    && udevadm control --reload-rules \
    && udevadm trigger --action=change --subsystem-match=input \
    && udevadm trigger --action=change --subsystem-match=hidraw";

/// The hidraw rule line of the USB stick with these ids.
pub fn raw_rule(vendor: u16, product: u16) -> String {
    format!(
        "SUBSYSTEM==\"hidraw\", ATTRS{{idVendor}}==\"{vendor:04x}\", \
         ATTRS{{idProduct}}==\"{product:04x}\", TAG+=\"uaccess\"\n"
    )
}

/// The hidden-stick rule line of the USB stick with these ids: no `uaccess`, root only (the mode
/// also masks access lists given before).
pub fn hidden_rule(vendor: u16, product: u16) -> String {
    format!(
        "SUBSYSTEM==\"hidraw\", ATTRS{{idVendor}}==\"{vendor:04x}\", \
         ATTRS{{idProduct}}==\"{product:04x}\", TAG-=\"uaccess\", OWNER=\"root\", \
         GROUP=\"root\", MODE=\"0600\"\n"
    )
}

/// The hidden-stick rule file for these sticks; empty for none.
pub fn hidden_rules(sticks: &[(u16, u16)]) -> String {
    if sticks.is_empty() {
        return String::new();
    }
    let mut text = HIDDEN_RULE_HEADER.to_string();
    for &(vendor, product) in sticks {
        text.push_str(&hidden_rule(vendor, product));
    }
    text
}

/// The (vendor, product) ids of the sticks in a rule file's lines.
fn rule_sticks(text: &str) -> Vec<(u16, u16)> {
    let id = |line: &str, attr: &str| {
        let key = format!("ATTRS{{{attr}}}==\"");
        let start = line.find(&key)? + key.len();
        u16::from_str_radix(line.get(start..start + 4)?, 16).ok()
    };
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| Some((id(l, "idVendor")?, id(l, "idProduct")?)))
        .collect()
}

/// The sticks whose raw HID node the hidden-stick rule closes now.
pub fn hidden_sticks() -> Vec<(u16, u16)> {
    rule_sticks(&std::fs::read_to_string(HIDDEN_RULE_PATH).unwrap_or_default())
}

/// Closes the raw HID node of exactly these sticks (the hidden-stick rule; none: removed) with
/// administrator rights like [`install`]; nothing to do when the rule says so already. Returns
/// whether it changed. Sticks shown again get their access back from the other rules at once.
/// Blocking until the user answered: call it off the GUI thread.
pub fn set_hidden_sticks(sticks: &[(u16, u16)]) -> Result<bool, String> {
    let mut sticks = sticks.to_vec();
    sticks.sort_unstable();
    sticks.dedup();
    let mut now = hidden_sticks();
    now.sort_unstable();
    if now == sticks {
        return Ok(false);
    }
    if sticks.is_empty() {
        pkexec(&[REMOVE_SCRIPT, "sh", HIDDEN_RULE_PATH])?;
    } else {
        pkexec(&[
            INSTALL_SCRIPT,
            "sh",
            &hidden_rules(&sticks),
            HIDDEN_RULE_PATH,
        ])?;
    }
    Ok(true)
}

/// The hidraw rule file `current` with the stick's line added (the header first when new).
fn with_raw_rule(current: &str, vendor: u16, product: u16) -> String {
    let line = raw_rule(vendor, product);
    let mut text = if current.trim().is_empty() {
        RAW_RULE_HEADER.to_string()
    } else {
        current.to_string()
    };
    if !text.lines().any(|l| format!("{l}\n") == line) {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
    }
    text
}

/// The rule is installed as this version writes it (one from before 3D mice were in it counts
/// as missing: the user is asked again when a controller cannot be read).
pub fn rule_installed() -> bool {
    std::fs::read_to_string(RULE_PATH).is_ok_and(|text| text == RULE)
}

/// Whether the user lacks access the rule would give: `/dev/uinput` cannot be opened for
/// writing, or a game controller's node cannot be read. False with the rule installed (a
/// session without seat, e.g. over SSH, does not get `uaccess`; nothing to fix then).
pub fn missing() -> bool {
    if rule_installed() {
        return false;
    }
    let uinput = crate::available().is_err();
    uinput || controllers_missing()
}

/// Some game controller's event node exists but cannot be read.
pub fn controllers_missing() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/input") else {
        return false;
    };
    dir.flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("event"))
        })
        .filter(|e| is_joystick(&e.path()))
        .any(|e| {
            let node = Path::new("/dev/input").join(e.file_name());
            std::fs::File::open(node).is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
        })
}

/// udev marked the node as a joystick: `E:ID_INPUT_JOYSTICK=1` in its database entry
/// (`/run/udev/data/c<major>:<minor>`), or it is a 3D mouse (as in [`RULE`]).
fn is_joystick(sys_event: &Path) -> bool {
    udev_flag(sys_event, "E:ID_INPUT_JOYSTICK=1") || is_3d_mouse(sys_event)
}

/// The six relative axes of a 3D mouse and no others.
fn is_3d_mouse(sys_event: &Path) -> bool {
    std::fs::read_to_string(sys_event.join("device/capabilities/rel"))
        .is_ok_and(|rel| rel.trim() == "3f")
}

fn udev_flag(sys_event: &Path, line: &str) -> bool {
    let dev = std::fs::read_to_string(sys_event.join("dev")).unwrap_or_default();
    let entry = std::fs::read_to_string(format!("/run/udev/data/c{}", dev.trim()));
    entry.is_ok_and(|e| e.lines().any(|l| l.trim() == line))
}

/// The keyboard rule is installed as this version writes it (one from before mice were in it
/// counts as missing, so the user is asked again).
pub fn keyboard_rule_installed() -> bool {
    std::fs::read_to_string(KEYBOARD_RULE_PATH).is_ok_and(|text| text == KEYBOARD_RULE)
}

/// Some keyboard of the user (not one of our virtual devices) can be read, and some mouse too
/// when one is connected.
pub fn keyboards_readable() -> bool {
    let (_, keyboards) = readable("E:ID_INPUT_KEYBOARD=1");
    let (mice, mice_readable) = readable("E:ID_INPUT_MOUSE=1");
    keyboards && (!mice || mice_readable)
}

/// Whether the user has an evdev node udev marks with `flag` (not one of our virtual devices),
/// and whether one of them can be read.
fn readable(flag: &str) -> (bool, bool) {
    let Ok(dir) = std::fs::read_dir("/sys/class/input") else {
        return (false, false);
    };
    let mut found = false;
    for e in dir.flatten() {
        let is_event = e
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with("event"));
        if !is_event || !udev_flag(&e.path(), flag) {
            continue;
        }
        // Our own virtual keyboard and mouse are not the user's.
        let phys = std::fs::read_to_string(e.path().join("device/phys")).unwrap_or_default();
        if phys.starts_with(crate::OWN_PHYS) {
            continue;
        }
        found = true;
        if std::fs::File::open(Path::new("/dev/input").join(e.file_name())).is_ok() {
            return (true, true);
        }
    }
    (found, false)
}

/// Installs the rule with administrator rights: the system asks for the password (polkit).
/// Blocking until the user answered: call it off the GUI thread.
pub fn install() -> Result<(), String> {
    pkexec(&[INSTALL_SCRIPT, "sh", RULE, RULE_PATH])
}

/// Installs the keyboard rule like [`install`].
pub fn install_keyboard() -> Result<(), String> {
    pkexec(&[INSTALL_SCRIPT, "sh", KEYBOARD_RULE, KEYBOARD_RULE_PATH])
}

/// Removes the keyboard rule like [`install`]; access already given ends when the keyboard is
/// connected again or the computer restarts.
pub fn remove_keyboard() -> Result<(), String> {
    pkexec(&[REMOVE_SCRIPT, "sh", KEYBOARD_RULE_PATH])
}

/// Lets the user read the raw HID node of the USB stick with these ids, like [`install`]: adds
/// its line to the hidraw rule file (others stay).
pub fn install_raw(vendor: u16, product: u16) -> Result<(), String> {
    let current = std::fs::read_to_string(RAW_RULE_PATH).unwrap_or_default();
    let text = with_raw_rule(&current, vendor, product);
    pkexec(&[INSTALL_SCRIPT, "sh", &text, RAW_RULE_PATH])
}

/// Runs `/bin/sh -c <args>` as root through pkexec.
fn pkexec(args: &[&str]) -> Result<(), String> {
    let output = Command::new("pkexec")
        .args(["/bin/sh", "-c"])
        .args(args)
        .output()
        .map_err(|e| format!("pkexec: {e}"))?;
    match output.status.code() {
        Some(0) => Ok(()),
        code => Err(failure(code, &output.stderr)),
    }
}

/// Why pkexec did not run the command, in its own words where it gave them: 127 covers a wrong
/// password as well as no password dialog at all (no authentication agent in the session).
fn failure(code: Option<i32>, stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim();
    let text = text
        .strip_prefix("Error executing command as another user:")
        .unwrap_or(text)
        .trim();
    match code {
        Some(126) if text.is_empty() => {
            "the password dialog was closed or could not be shown".into()
        }
        Some(127) if text.is_empty() => "not authorized".into(),
        _ if text.is_empty() => format!("pkexec ended with {code:?}"),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests;
