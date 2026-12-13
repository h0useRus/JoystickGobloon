//! Keyboard and mouse button input through low-level Windows hooks (like Gremlin's KeyboardHook).
//!
//! Keys and clicks still reach other programs, unless blocked ([`block`]: a profile's modifiers).
//! Auto-repeat is filtered (only the first press and the release are reported) and injected
//! keys and clicks are ignored, so what our own map-to-keyboard, map-to-mouse or macro actions
//! send never comes back as input. Mouse motion is passed on at once.

use std::sync::Arc;

/// Reports (scan code, extended, pressed).
pub type KeySink = Arc<dyn Fn(u16, bool, bool) + Send + Sync>;
/// Reports (mouse button id, pressed): ids as in `InputEvent::Mouse`.
pub type MouseSink = Arc<dyn Fn(u8, bool) + Send + Sync>;

/// The hooks can swallow keys and clicks.
pub const CAN_BLOCK: bool = true;

/// Mouse button ids (gob-core's `MouseButton::input_id`).
const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const MIDDLE: u8 = 3;
const FORWARD: u8 = 4;
const BACK: u8 = 5;
const WHEEL_UP: u8 = 6;
const WHEEL_DOWN: u8 = 7;

mod imp {
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::thread::JoinHandle;

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
        LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW,
        TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL, WM_QUIT,
        WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP,
    };

    use super::{KeySink, MouseSink};

    struct State {
        keys: KeySink,
        mouse: MouseSink,
        down: HashSet<(u16, bool)>,
    }

    /// The hook procedures have no context argument: the sinks live here.
    static STATE: OnceLock<Mutex<Option<State>>> = OnceLock::new();

    /// What other programs must not get, and what was kept from them while down (its release
    /// is kept too, whatever the lists say by then).
    #[derive(Default)]
    struct Blocked {
        keys: Vec<(u16, bool)>,
        mouse: Vec<u8>,
        keys_down: Vec<(u16, bool)>,
        mouse_down: Vec<u8>,
    }

    static BLOCKED: Mutex<Blocked> = Mutex::new(Blocked {
        keys: Vec::new(),
        mouse: Vec::new(),
        keys_down: Vec::new(),
        mouse_down: Vec::new(),
    });

    pub fn block(keys: &[(u16, bool)], mouse: &[u8]) {
        let mut b = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
        b.keys = keys.to_vec();
        b.mouse = mouse.to_vec();
    }

    /// Keys held now whose presses were kept from other programs: Windows' own key state
    /// (GetAsyncKeyState) never saw them go down.
    pub fn blocked_held() -> Vec<(u16, bool)> {
        BLOCKED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys_down
            .clone()
    }

    /// Whether a press or release goes no further. A press is kept when its input is blocked
    /// (and remembered, so its release is kept too); a release when its press was kept.
    fn swallow<T: PartialEq + Copy>(
        list: &[T],
        down: &mut Vec<T>,
        input: T,
        pressed: bool,
    ) -> bool {
        let held = down.iter().position(|d| *d == input);
        if pressed {
            if held.is_some() {
                return true; // auto-repeat of a blocked key
            }
            if list.contains(&input) {
                down.push(input);
                return true;
            }
            false
        } else {
            held.map(|i| down.swap_remove(i)).is_some()
        }
    }

    unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: for WH_KEYBOARD_LL with HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
            if !injected {
                let key = (
                    (info.scanCode & 0xFF) as u16,
                    info.flags.0 & LLKHF_EXTENDED.0 != 0,
                );
                let pressed = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if let Some(Ok(mut guard)) = STATE.get().map(|m| m.lock())
                    && let Some(state) = guard.as_mut()
                {
                    // Auto-repeat: a press for a key that is already down.
                    let changed = if pressed {
                        state.down.insert(key)
                    } else {
                        state.down.remove(&key)
                    };
                    if changed {
                        (state.keys)(key.0, key.1, pressed);
                    }
                }
                let mut b = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
                let b = &mut *b;
                if swallow(&b.keys, &mut b.keys_down, key, pressed) {
                    return LRESULT(1);
                }
            }
        }
        // SAFETY: passing the event on is always allowed.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// The button and whether it went down, for a mouse message; `None` for motion and the rest.
    fn mouse_button(message: u32, data: u32) -> Option<(u8, bool)> {
        let high = (data >> 16) as u16;
        Some(match message {
            WM_LBUTTONDOWN => (super::LEFT, true),
            WM_LBUTTONUP => (super::LEFT, false),
            WM_RBUTTONDOWN => (super::RIGHT, true),
            WM_RBUTTONUP => (super::RIGHT, false),
            WM_MBUTTONDOWN => (super::MIDDLE, true),
            WM_MBUTTONUP => (super::MIDDLE, false),
            // XBUTTON1 = back, XBUTTON2 = forward.
            WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let button = match high {
                    1 => super::BACK,
                    2 => super::FORWARD,
                    _ => return None,
                };
                (button, message == WM_XBUTTONDOWN)
            }
            // A notch: reported as a press (its release follows).
            WM_MOUSEWHEEL => match high as i16 {
                0 => return None,
                d if d > 0 => (super::WHEEL_UP, true),
                _ => (super::WHEEL_DOWN, true),
            },
            _ => return None,
        })
    }

    /// Wheel turned less than a notch so far (signed, in WHEEL_DELTA units of 120).
    static WHEEL_REST: AtomicI32 = AtomicI32::new(0);

    /// Whole notches a wheel message adds up to: smooth (high resolution) wheels send parts
    /// of one, kept until they make a notch; turning the other way starts over. At most 10.
    fn wheel_notches(delta: i16) -> u32 {
        let mut rest = WHEEL_REST.load(Ordering::Relaxed);
        if rest != 0 && (rest > 0) != (delta > 0) {
            rest = 0;
        }
        rest += i32::from(delta);
        let notches = rest / 120;
        WHEEL_REST.store(rest - notches * 120, Ordering::Relaxed);
        notches.unsigned_abs().min(10)
    }

    unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: for WH_MOUSE_LL with HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            let injected = info.flags & LLMHF_INJECTED != 0;
            if !injected
                && let Some((button, pressed)) = mouse_button(wparam.0 as u32, info.mouseData)
            {
                let wheel = button == super::WHEEL_UP || button == super::WHEEL_DOWN;
                if let Some(Ok(guard)) = STATE.get().map(|m| m.lock())
                    && let Some(state) = guard.as_ref()
                {
                    if wheel {
                        // A press and its release per notch (WHEEL_DELTA = 120); a fast turn
                        // reports several in one message, smooth wheels less than one.
                        let delta = (info.mouseData >> 16) as u16 as i16;
                        for _ in 0..wheel_notches(delta) {
                            (state.mouse)(button, true);
                            (state.mouse)(button, false);
                        }
                    } else {
                        (state.mouse)(button, pressed);
                    }
                }
                let b = BLOCKED.lock().unwrap_or_else(|e| e.into_inner());
                let blocked = if wheel {
                    b.mouse.contains(&button)
                } else {
                    let mut b = b;
                    let b = &mut *b;
                    swallow(&b.mouse, &mut b.mouse_down, button, pressed)
                };
                if blocked {
                    return LRESULT(1);
                }
            }
        }
        // SAFETY: passing the event on is always allowed.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    pub struct Hook {
        thread: Option<JoinHandle<()>>,
        thread_id: u32,
    }

    pub fn start(keys: KeySink, mouse: MouseSink) -> Option<Hook> {
        *STATE.get_or_init(|| Mutex::new(None)).lock().ok()? = Some(State {
            keys,
            mouse,
            down: HashSet::new(),
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("gob-keyboard".into())
            .spawn(move || {
                // SAFETY: the hooks are installed and removed on this thread, which runs the
                // message loop they need.
                unsafe {
                    let module = GetModuleHandleW(None).ok().map(Into::into);
                    let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), module, 0);
                    let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
                    let _ = tx.send(GetCurrentThreadId());
                    if keyboard.is_err() {
                        log::error!("keyboard hook could not be installed");
                    }
                    if mouse.is_err() {
                        log::error!("mouse hook could not be installed");
                    }
                    if keyboard.is_err() && mouse.is_err() {
                        return;
                    }
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    for hook in [keyboard, mouse].into_iter().flatten() {
                        let _ = UnhookWindowsHookEx(hook);
                    }
                }
            })
            .ok()?;
        let thread_id = rx.recv().ok()?;
        Some(Hook {
            thread: Some(thread),
            thread_id,
        })
    }

    impl Drop for Hook {
        fn drop(&mut self) {
            // SAFETY: posting WM_QUIT ends the hook thread's message loop.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
            if let Some(Ok(mut s)) = STATE.get().map(|m| m.lock()) {
                *s = None;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn blocked_presses_keep_their_release() {
            let mut down = Vec::new();
            let list = [1u8];
            assert!(swallow(&list, &mut down, 1, true));
            assert!(swallow(&list, &mut down, 1, true), "repeat");
            assert!(swallow(&[], &mut down, 1, false), "blocked when pressed");
            assert!(
                !swallow(&list, &mut down, 1, false),
                "pressed before blocking"
            );
            assert!(!swallow(&list, &mut down, 2, true));
        }

        #[test]
        fn mouse_messages() {
            assert_eq!(mouse_button(WM_LBUTTONDOWN, 0), Some((1, true)));
            assert_eq!(mouse_button(WM_RBUTTONUP, 0), Some((2, false)));
            assert_eq!(mouse_button(WM_XBUTTONDOWN, 1 << 16), Some((5, true)));
            assert_eq!(mouse_button(WM_XBUTTONUP, 2 << 16), Some((4, false)));
            assert_eq!(mouse_button(WM_MOUSEWHEEL, 120 << 16), Some((6, true)));
            assert_eq!(
                mouse_button(WM_MOUSEWHEEL, u32::from((-120i16) as u16) << 16),
                Some((7, true))
            );
            assert_eq!(mouse_button(0x0200, 0), None); // WM_MOUSEMOVE
        }

        #[test]
        fn smooth_wheels_add_up_to_notches() {
            WHEEL_REST.store(0, Ordering::Relaxed);
            assert_eq!(wheel_notches(240), 2);
            assert_eq!(wheel_notches(40), 0);
            assert_eq!(wheel_notches(40), 0);
            assert_eq!(wheel_notches(40), 1, "three parts make a notch");
            assert_eq!(wheel_notches(60), 0);
            assert_eq!(wheel_notches(-60), 0, "the other way starts over");
            assert_eq!(wheel_notches(-60), 1);
        }
    }
}

pub use imp::{Hook, block, blocked_held, start};
