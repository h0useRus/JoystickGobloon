//! Physical game controller, keyboard and mouse button input: DirectInput 8 on Windows, evdev on
//! Linux.
//!
//! Devices are identified by GUID-formatted ids: on Windows the DirectInput instance GUID, the
//! same id Joystick Gremlin stores in profiles. A background thread reads every attached
//! controller, keeps a shared snapshot for the GUI and emits change events for the engine.

pub mod exclusive;
mod filter;
mod hid_buttons;
mod platform;
mod service;

pub use hid_buttons::{HidButton, HidRule, buttons_for, match_score};
/// Linux: device nodes of the controllers, for SystemGobloon; the keys the keyboards hold.
#[cfg(target_os = "linux")]
pub use platform::{Nodes, Opener, controller_nodes, held_keys, key_held, set_opener};
pub use service::{
    Calibrations, DEFAULT_POLL_INTERVAL, InputHandle, InputService, MAX_DEBOUNCE_MS, MAX_JITTER,
    MAX_POLL_INTERVAL, MIN_POLL_INTERVAL, OscStatus,
};

/// Keeps keyboard keys (set 1 scan code, extended) and mouse buttons (ids as in
/// [`InputEvent::Mouse`]) from other programs while they are reported here as usual; empty
/// lists let everything through again. A key or button already down when it is blocked still
/// reaches them when let go, and one blocked while down stays blocked until let go. Does
/// nothing where [`can_block_inputs`] is false.
pub fn block_inputs(keys: &[(u16, bool)], mouse_buttons: &[u8]) {
    platform::keyboard::block(keys, mouse_buttons);
}

/// Keys (scan code, extended) held now that [`block_inputs`] kept from other programs: the
/// system's own key state does not show them held, so key state readers add these.
pub fn blocked_keys_held() -> Vec<(u16, bool)> {
    platform::keyboard::blocked_held()
}

/// Keyboard keys (scan code, extended) and mouse buttons (ids as in [`InputEvent::Mouse`]) held
/// now, as reported in events: what a profile that starts meanwhile did not see go down.
pub fn held_inputs() -> (Vec<(u16, bool)>, Vec<u8>) {
    service::held_inputs()
}

/// Whether [`block_inputs`] can keep keys and mouse buttons from other programs here (Windows'
/// low-level hooks can; evdev input is read beside other programs).
pub fn can_block_inputs() -> bool {
    platform::keyboard::CAN_BLOCK
}

/// Whether controllers here get the extra buttons of [`HidRule`]s
/// ([`InputService::set_hid_rules`]): the platform reads their raw HID input reports (Linux).
pub fn reads_hid_buttons() -> bool {
    use platform::Backend;
    platform::Platform::HID_BUTTONS
}

/// Number of DirectInput axis slots: X, Y, Z, Rx, Ry, Rz, Slider 0, Slider 1.
pub const AXIS_SLOTS: usize = 8;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeviceInfo {
    /// Instance GUID formatted like Gremlin: lowercase, no braces.
    pub guid: String,
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    /// Present axes as 1-based slot ids (1 = X ... 8 = Slider 1), as used in profiles.
    pub axes: Vec<u8>,
    pub buttons: usize,
    pub hats: usize,
    /// HID interface path (`DIPROP_GUIDANDPATH`), empty when unknown. Links the device to
    /// gob-lighting's LED control (same path there, compare ignoring case).
    pub hid_path: String,
    /// Set by the backend for Joystick Gobloon's own devices that cannot be told by their ids:
    /// on Linux the uinput devices at a `phys` starting with "joystick-gobloon/" (a gamepad has
    /// a real Xbox controller's ids).
    pub own: bool,
    /// Buttons the device has but the system does not pass on without further access (Linux:
    /// the kernel gives evdev at most 80 buttons; the rest need read access to the raw HID
    /// device). 0 when every button is read.
    pub unread_buttons: usize,
}

impl DeviceInfo {
    /// Joystick Gobloon's own virtual output (vJoy devices, our virtual joysticks: vendor
    /// 0x1234, product 0xBE01..=0xBEFF), as opposed to physical controllers.
    pub fn is_own(&self) -> bool {
        self.own || (self.vendor_id == 0x1234 && (0xBE01..=0xBEFF).contains(&self.product_id))
    }
}

/// Per-axis calibration in raw DirectInput units (Gremlin's calibration data).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calibration {
    pub low: i32,
    pub center_low: i32,
    pub center_high: i32,
    pub high: i32,
    /// Centered axis (stick); `false` for sliders and throttles, which use low..high only.
    pub with_center: bool,
    /// Jitter threshold in tenths of a percent of the axis travel: smaller changes are
    /// ignored, for worn potentiometers (0 = off, at most [`MAX_JITTER`]).
    pub jitter: u16,
}

impl Default for Calibration {
    /// DirectInput's full range, centered.
    fn default() -> Self {
        Self {
            low: -32768,
            center_low: 0,
            center_high: 0,
            high: 32767,
            with_center: true,
            jitter: 0,
        }
    }
}

impl Calibration {
    /// [`Self::jitter`] in the -1..1 units of calibrated values.
    pub fn jitter_step(&self) -> f32 {
        f32::from(self.jitter.min(MAX_JITTER)) / 1000.0 * 2.0
    }

    /// Raw value -> -1..1 (Gremlin's with_center_calibration / no_center_calibration).
    pub fn apply(&self, raw: i32) -> f32 {
        let v = f64::from(raw.clamp(self.low.min(self.high), self.high.max(self.low)));
        let (low, cl, ch, high) = (
            f64::from(self.low),
            f64::from(self.center_low),
            f64::from(self.center_high),
            f64::from(self.high),
        );
        let out = if self.with_center {
            if v < cl {
                if cl > low { (v - cl) / (cl - low) } else { 0.0 }
            } else if v <= ch {
                0.0
            } else if high > ch {
                (v - ch) / (high - ch)
            } else {
                0.0
            }
        } else if high > low {
            (v - low) / (high - low) * 2.0 - 1.0
        } else {
            0.0
        };
        out.clamp(-1.0, 1.0) as f32
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceState {
    pub info: DeviceInfo,
    /// Indexed by slot id - 1; values in -1.0..=1.0 (0.0 for missing axes), calibrated.
    pub axes: [f32; AXIS_SLOTS],
    /// Raw DirectInput axis values (-32768..=32767), for calibration.
    pub raw: [i32; AXIS_SLOTS],
    pub buttons: Vec<bool>,
    /// Hat direction in hundredths of a degree (0 = up, clockwise); `None` when centered.
    pub hats: Vec<Option<u16>>,
}

impl DeviceState {
    pub fn new(info: DeviceInfo) -> Self {
        Self {
            axes: [0.0; AXIS_SLOTS],
            raw: [0; AXIS_SLOTS],
            buttons: vec![false; info.buttons],
            hats: vec![None; info.hats],
            info,
        }
    }

    /// Copies the live values (not the info) from `other`, reusing this state's buffers.
    pub(crate) fn copy_readings(&mut self, other: &DeviceState) {
        self.axes = other.axes;
        self.raw = other.raw;
        self.buttons.clone_from(&other.buttons);
        self.hats.clone_from(&other.hats);
    }

    pub fn axis(&self, id: u8) -> Option<f32> {
        self.info
            .axes
            .contains(&id)
            .then(|| self.axes[usize::from(id) - 1])
    }
}

/// A single input change; ids are 1-based, as in Gremlin profiles. The device id is shared:
/// events are made and copied to every subscriber without allocating.
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    Axis {
        device: std::sync::Arc<str>,
        id: u8,
        value: f32,
    },
    Button {
        device: std::sync::Arc<str>,
        id: u16,
        pressed: bool,
    },
    Hat {
        device: std::sync::Arc<str>,
        id: u8,
        direction: Option<u16>,
    },
    /// A keyboard key (first press or release; auto-repeat is not reported).
    Key {
        /// Set 1 scan code.
        scan_code: u16,
        /// E0 prefix (right Ctrl/Alt, arrows, ...).
        extended: bool,
        pressed: bool,
    },
    /// A mouse button went down or up; the wheel sends a press and a release per notch.
    Mouse {
        /// 1 = left, 2 = right, 3 = middle, 4 = forward, 5 = back, 6 = wheel up,
        /// 7 = wheel down (gob-core's `MouseButton::input_id`).
        button: u8,
        pressed: bool,
    },
    /// An OSC message arrived ([`InputService::set_osc`]).
    Osc {
        /// Its address, e.g. `/deck/fire`.
        address: String,
        /// Its first argument as a number; `None` without one (no arguments, an impulse, text
        /// that is no number).
        value: Option<f64>,
    },
    /// Devices were attached or removed.
    DevicesChanged,
}

/// An event with the time its device was read, for measuring latency.
#[derive(Debug, Clone, PartialEq)]
pub struct Timed {
    pub event: InputEvent,
    pub read: std::time::Instant,
}

/// The system's own controller numbers of the connected controllers with this vendor and product
/// id (Windows: WinMM ids, as joy.cpl and many games use them); empty where there are none.
pub fn joystick_ids(vendor_id: u16, product_id: u16) -> Vec<u32> {
    platform::joystick_ids(vendor_id, product_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_like_gremlin() {
        let c = Calibration {
            low: -30000,
            center_low: -1000,
            center_high: 1000,
            high: 30000,
            with_center: true,
            jitter: 0,
        };
        assert_eq!(c.apply(0), 0.0);
        assert_eq!(c.apply(500), 0.0, "inside the center band");
        assert_eq!(c.apply(30000), 1.0);
        assert_eq!(c.apply(-32768), -1.0, "clamped below low");
        assert!((c.apply(15500) - 0.5).abs() < 1e-3);
        let slider = Calibration {
            low: 0,
            high: 20000,
            with_center: false,
            ..c
        };
        assert_eq!(slider.apply(0), -1.0);
        assert_eq!(slider.apply(10000), 0.0);
        assert_eq!(slider.apply(25000), 1.0);
    }
}
