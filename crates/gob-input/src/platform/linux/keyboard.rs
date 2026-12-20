//! Keyboard and mouse button input from every evdev keyboard and mouse (works under X11 and
//! Wayland alike).
//!
//! Keys and clicks still reach other programs (the devices are not grabbed, so nothing can be
//! blocked). Auto-repeat is filtered, and our own virtual devices are skipped, so keys and clicks
//! sent by map-to-keyboard, map-to-mouse or macro actions never come back as input. Key codes
//! become set 1 scan codes, as the Windows hook reports them.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gob_uinput::keys::scan_code;

use super::evdev::{EV_KEY, EV_REL, EV_REP, Node, NodeCache};

/// Reports (scan code, extended, pressed).
pub type KeySink = Arc<dyn Fn(u16, bool, bool) + Send + Sync>;
/// Reports (mouse button id, pressed): ids as in `InputEvent::Mouse`.
pub type MouseSink = Arc<dyn Fn(u8, bool) + Send + Sync>;

/// evdev input is read beside other programs: keys and clicks cannot be kept from them.
pub const CAN_BLOCK: bool = false;

pub fn block(_keys: &[(u16, bool)], _mouse: &[u8]) {}

pub fn blocked_held() -> Vec<(u16, bool)> {
    Vec::new()
}

/// The virtual devices Joystick Gobloon creates (gob-virtual's joysticks and gamepads,
/// gob-engine's keyboard and mouse; their `phys` starts with gob-uinput's `OWN_PHYS`): their
/// keys are not input, and they are our output, not controllers (`DeviceInfo::own`).
pub(crate) fn is_own(node: &Node) -> bool {
    node.phys().starts_with(gob_uinput::OWN_PHYS)
}
/// Look for new keyboards this often.
const RESCAN: Duration = Duration::from_secs(2);
/// Longest wait for keys, so stopping is noticed.
const WAIT_MS: i32 = 200;
const KEY_ESC: usize = 1;
const KEY_A: usize = 30;
const KEY_Z: usize = 44;
const KEY_SPACE: usize = 57;
const REL_WHEEL: u16 = 0x08;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_SIDE: u16 = 0x113;
const BTN_EXTRA: u16 = 0x114;
const BTN_FORWARD: u16 = 0x115;
const BTN_BACK: u16 = 0x116;

pub struct Hook {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub fn start(keys: KeySink, mouse: MouseSink) -> Option<Hook> {
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let stop = stop.clone();
        std::thread::Builder::new()
            .name("gob-keyboard".into())
            .spawn(move || run(&keys, &mouse, &stop))
            .ok()?
    };
    Some(Hook {
        stop,
        thread: Some(thread),
    })
}

impl Drop for Hook {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The mouse button id of an evdev button code (ids as in `InputEvent::Mouse`): side = back,
/// extra = forward, like the X buttons on Windows.
fn mouse_button(code: u16) -> Option<u8> {
    Some(match code {
        BTN_LEFT => 1,
        BTN_RIGHT => 2,
        BTN_MIDDLE => 3,
        BTN_EXTRA | BTN_FORWARD => 4,
        BTN_SIDE | BTN_BACK => 5,
        _ => return None,
    })
}

fn run(sink: &KeySink, mouse: &MouseSink, stop: &AtomicBool) {
    let mut keyboards: Vec<Node> = Vec::new();
    // Nodes looked at already; keyboards among them stay open in `keyboards`.
    let mut seen = NodeCache::<()>::default();
    let mut down: HashSet<(u16, bool)> = HashSet::new();
    // Mouse buttons held, by node: another mouse's release must not let go of this one's.
    let mut buttons: HashSet<(std::path::PathBuf, u8)> = HashSet::new();
    let mut next_scan = Instant::now();
    // SAFETY: `input_event` is plain data; all zeroes is a valid value.
    let mut buf: [super::evdev::Event; 64] = unsafe { std::mem::zeroed() };
    let mut fds = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        if Instant::now() >= next_scan {
            next_scan = Instant::now() + RESCAN;
            seen.scan(super::evdev::event_nodes(), |path| {
                // Keyboards are never hidden: no need to ask SystemGobloon for a node.
                let node = Node::open_direct(path)?;
                if (is_keyboard(&node) || is_mouse(&node))
                    && !keyboards.iter().any(|k| k.path == path)
                {
                    keyboards.push(node);
                }
                Ok(())
            });
        }
        fds.clear();
        fds.extend(keyboards.iter().map(|k| libc::pollfd {
            fd: k.fd(),
            events: libc::POLLIN,
            revents: 0,
        }));
        if fds.is_empty() {
            std::thread::sleep(Duration::from_millis(WAIT_MS as u64));
            continue;
        }
        super::evdev::wait_readable(&mut fds, WAIT_MS);
        keyboards.retain(|k| {
            loop {
                let Ok(count) = k.read(&mut buf) else {
                    seen.forget(&k.path);
                    // Unplugged: the buttons it held are let go, unless another mouse holds them.
                    let held: Vec<u8> = buttons
                        .iter()
                        .filter(|(p, _)| *p == k.path)
                        .map(|&(_, b)| b)
                        .collect();
                    buttons.retain(|(p, _)| *p != k.path);
                    for b in held {
                        if !buttons.iter().any(|&(_, h)| h == b) {
                            mouse(b, false);
                        }
                    }
                    return false;
                };
                for e in &buf[..count] {
                    if e.type_ == EV_REL && e.code == REL_WHEEL && e.value != 0 {
                        // A press and its release per notch (a fast turn reports several).
                        let button = if e.value > 0 { 6 } else { 7 };
                        for _ in 0..e.value.unsigned_abs().clamp(1, 10) {
                            mouse(button, true);
                            mouse(button, false);
                        }
                        continue;
                    }
                    // 2 = auto-repeat.
                    if e.type_ != EV_KEY || e.value == 2 {
                        continue;
                    }
                    if let Some(button) = mouse_button(e.code) {
                        let pressed = e.value == 1;
                        let others = |b: &HashSet<(std::path::PathBuf, u8)>| {
                            b.iter().any(|(p, h)| *h == button && *p != k.path)
                        };
                        let changed = if pressed {
                            let first = !others(&buttons);
                            buttons.insert((k.path.clone(), button)) && first
                        } else {
                            buttons.remove(&(k.path.clone(), button)) && !others(&buttons)
                        };
                        if changed {
                            mouse(button, pressed);
                        }
                        continue;
                    }
                    let Some(key) = scan_code(e.code) else {
                        continue;
                    };
                    let pressed = e.value == 1;
                    let changed = if pressed {
                        down.insert(key)
                    } else {
                        down.remove(&key)
                    };
                    if changed {
                        sink(key.0, key.1, pressed);
                    }
                }
                if count < buf.len() {
                    return true;
                }
            }
        });
    }
}

/// A keyboard: letter keys, space and Esc, and key repeat; not one of our virtual devices.
fn is_keyboard(node: &Node) -> bool {
    let caps = node.caps();
    caps.events.has(EV_REP.into())
        && [KEY_ESC, KEY_A, KEY_Z, KEY_SPACE]
            .iter()
            .all(|&k| caps.keys.has(k))
        && !is_own(node)
}

/// A mouse: a left button and relative motion; not one of our virtual devices nor a
/// multi-axis controller (3D mouse) whose many buttons reach `BTN_LEFT`.
fn is_mouse(node: &Node) -> bool {
    let caps = node.caps();
    caps.events.has(EV_REL.into())
        && caps.keys.has(BTN_LEFT.into())
        && !super::is_multi_axis_with_buttons(&caps)
        && !is_own(node)
}

/// The keyboards [`held_keys`] reads, kept open between calls: opening and closing every event
/// node on each call is slow (closing waits for the kernel, see `NodeCache`).
struct Readable {
    keyboards: Vec<Node>,
    seen: NodeCache<()>,
    next_scan: Instant,
}

static READABLE: std::sync::Mutex<Option<Readable>> = std::sync::Mutex::new(None);

/// Runs `f` on the keyboards that can be read now (rescanned every [`RESCAN`]).
fn with_keyboards<R>(f: impl FnOnce(&[Node]) -> R) -> R {
    let mut state = READABLE.lock().unwrap_or_else(|e| e.into_inner());
    let state = state.get_or_insert_with(|| Readable {
        keyboards: Vec::new(),
        seen: NodeCache::default(),
        next_scan: Instant::now(),
    });
    if Instant::now() >= state.next_scan {
        state.next_scan = Instant::now() + RESCAN;
        let paths = super::evdev::event_nodes();
        state.keyboards.retain(|k| paths.contains(&k.path));
        let keyboards = &mut state.keyboards;
        state.seen.scan(paths, |path| {
            let node = Node::open_direct(path)?;
            // Looked at again: another device at this path (unplugged and plugged back between
            // two scans), or new permissions. A node kept from before may be dead: replace it.
            keyboards.retain(|k| k.path != path);
            let keys = node.caps().keys;
            if [KEY_ESC, KEY_A, KEY_Z, KEY_SPACE]
                .iter()
                .all(|&k| keys.has(k))
            {
                keyboards.push(node);
            }
            Ok(())
        });
    }
    f(&state.keyboards)
}

/// Keys held on any keyboard right now as (set 1 scan code, extended), our own virtual keyboard
/// included (like Windows' GetAsyncKeyState, which sees injected keys too); `None` when no
/// keyboard can be read (no access to /dev/input).
pub fn held_keys() -> Option<Vec<(u16, bool)>> {
    with_keyboards(|keyboards| {
        if keyboards.is_empty() {
            return None;
        }
        let mut held = Vec::new();
        for keyboard in keyboards {
            let down = keyboard.pressed();
            for code in (0..down.0.len() * 8).filter(|&c| down.has(c)) {
                if let Some(key) = u16::try_from(code).ok().and_then(scan_code)
                    && !held.contains(&key)
                {
                    held.push(key);
                }
            }
        }
        Some(held)
    })
}

/// Whether any keyboard holds the key (set 1 scan code, extended), like [`held_keys`] but for
/// one key: the key's evdev code is checked, so aliases (Right Shift sent with E0) count too.
/// False when no keyboard can be read.
pub fn key_held(scan_code: u16, extended: bool) -> bool {
    let Some(code) = gob_uinput::keys::key_code(scan_code, extended) else {
        return false;
    };
    with_keyboards(|keyboards| keyboards.iter().any(|k| k.pressed().has(usize::from(code))))
}
