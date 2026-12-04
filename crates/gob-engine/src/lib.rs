//! Executes a profile: physical input events in, vJoy output out.
//!
//! [`Engine`] is pure logic driven by [`Engine::process`] and [`Engine::tick`]
//! with explicit timestamps, so it can be tested without hardware. [`Runner`]
//! wires it to `gob-input` and `gob-virtual` (virtual joysticks) on a background thread.
//!
//! Semantics follow Joystick Gremlin R14: actions of a root run in order and
//! share one mutable value, modes form a stack with inheritance, vJoy buttons
//! are auto-released when their input is released in another mode. On top of that,
//! modifiers choose layers of an input's configurations (`gob_core::modifier`).

use std::collections::BTreeMap;

pub use gob_virtual::GamepadControl;

mod engine;
mod lighting;
mod media;
mod modes;
mod motion;
mod platform;
mod runner;
mod tap;

pub use engine::{Engine, VOICE_GROUP_OPEN};
pub use gob_script::ScriptError;
pub use gob_voice::VoiceConfig;
pub use lighting::to_led;
pub use media::{Media, NaturalVoices, SpeechQueue, SpeechRequest, set_natural_voices, voices};
pub use runner::{
    Latency, Reloader, Runner, RunnerStatus, Services, VoiceHeard, VoiceStatus, wait_stopped,
};
pub use tap::{OutputTap, Sent, Tapped};

/// Gets the mouse output ready before the first [`nudge_mouse`] (Linux makes its virtual mouse
/// then: the desktop needs a moment to open a new device, and events sent before that are lost).
pub fn prepare_mouse() {
    use platform::Injector;
    platform::injector().prepare();
}

/// How far the mouse moves: games skip tiny movements (a pixel or two is sensor noise to them)
/// when they decide whether the player is idle.
const NUDGE_PIXELS: i32 = 18;
/// How long the mouse stays moved: several frames even at a low frame rate. Games add up the raw
/// mouse movement of each frame, and a move and its way back in the same frame add up to nothing.
const NUDGE_HOLD: std::time::Duration = std::time::Duration::from_millis(300);

/// Moves the mouse [`NUDGE_PIXELS`] and back through the system's input, so the net movement is
/// zero: a program that signs out an idle user sees activity. Blocks for [`NUDGE_HOLD`] between
/// the two.
pub fn nudge_mouse() {
    use platform::Injector;
    let injector = platform::injector();
    injector.mouse_move(NUDGE_PIXELS, 0);
    std::thread::sleep(NUDGE_HOLD);
    injector.mouse_move(-NUDGE_PIXELS, 0);
}

/// Values of the logical device's inputs that actions wrote, by input id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogicalValues {
    pub axes: BTreeMap<u32, f32>,
    pub buttons: BTreeMap<u32, bool>,
    pub hats: BTreeMap<u32, Option<u16>>,
}

/// Value flowing through an action tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Button(bool),
    /// -1.0..=1.0
    Axis(f32),
    /// Hundredths of a degree, `None` when centered.
    Hat(Option<u16>),
}

impl Value {
    /// Python-style truthiness used by Gremlin's activation checks.
    pub fn truthy(self) -> bool {
        match self {
            Value::Button(b) => b,
            Value::Axis(v) => v != 0.0,
            Value::Hat(_) => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputKind {
    Axis,
    Button,
    Hat,
}

/// A physical (or virtual) input: lowercase device GUID, kind and 1-based id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputKey {
    /// Shared: the engine copies keys into every event it handles.
    pub device: std::sync::Arc<str>,
    pub kind: InputKind,
    pub id: u32,
}

impl InputKey {
    pub fn new(device: &str, kind: InputKind, id: u32) -> Self {
        Self {
            device: device.to_ascii_lowercase().into(),
            kind,
            id,
        }
    }
}

/// One LED of a joystick (light-led action).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Light {
    /// Attached device GUID, lowercase (profile aliases applied).
    pub device: String,
    pub led: u8,
    /// 0: the whole LED; 1, 2: one element of it (see `gob_lighting::Led::element`).
    pub element: u8,
    /// 8-bit RGB.
    pub color: [u8; 3],
    pub color2: [u8; 3],
    pub blend: gob_core::LedBlend,
    pub mode: gob_core::LedMode,
}

/// Destination for engine output; implemented by vJoy and by test recorders.
pub trait Output {
    fn axis(&mut self, device: u32, axis: u8, value: f32);
    fn button(&mut self, device: u32, button: u8, pressed: bool);
    fn hat(&mut self, device: u32, hat: u8, direction: Option<u16>);
    /// Presses or releases a button or one d-pad direction of virtual gamepad `gamepad`.
    fn gamepad_button(&mut self, _gamepad: u32, _control: GamepadControl, _pressed: bool) {}
    /// Moves a gamepad stick axis (-1.0..=1.0) or trigger (0.0..=1.0).
    fn gamepad_axis(&mut self, _gamepad: u32, _control: GamepadControl, _value: f32) {}
    /// Points a gamepad's d-pad (hundredths of a degree, `None` released).
    fn gamepad_dpad(&mut self, _gamepad: u32, _direction: Option<u16>) {}
    /// Relative cursor movement in pixels.
    fn mouse_move(&mut self, _dx: i32, _dy: i32) {}
    fn mouse_button(&mut self, _button: gob_core::MouseButton, _pressed: bool) {}
    /// Wheel notches: positive scrolls up.
    fn mouse_wheel(&mut self, _notches: i32) {}
    /// Keyboard key by set 1 scan code; `extended` adds the E0 prefix.
    fn key(&mut self, _scan_code: u16, _extended: bool, _pressed: bool) {}
    /// Starts a program (run-command action).
    fn run_command(&mut self, _executable: &str, _arguments: &[String]) {}
    /// Plays a sound file, `volume` 0..=100 (play-sound action).
    fn play_sound(&mut self, _file: &str, _volume: u8) {}
    /// Sets a joystick LED (light-led action). Must not block: the runner queues it.
    fn light_led(&mut self, _light: &Light) {}
    /// Text-to-speech action.
    fn speak(&mut self, _request: SpeechRequest) {}
    /// Load-profile action: the GUI switches to `file` and activates it.
    fn load_profile(&mut self, _file: &str) {}
    /// Starts (`on`) or stops listening for voice commands on a microphone (its id; empty = the
    /// system's default one): once when the first voice-input action on it is pressed, once
    /// when the last is released. What is heard comes back as [`Engine::voice_command`].
    fn voice_listen(&mut self, _microphone: &str, _on: bool) {}
    /// Sends an OSC message (send-osc action). Must not block: the runner hands it to a
    /// sending thread.
    fn send_osc(&mut self, _host: &str, _port: u16, _message: &gob_osc::Message) {}
    /// Last value sent to a vJoy input, for conditions; `None` if never set.
    fn vjoy_state(&self, _device: u32, _kind: InputKind, _id: u32) -> Option<Value> {
        None
    }
    /// Whether a keyboard key is held right now, for conditions.
    fn key_pressed(&self, _scan_code: u16, _extended: bool) -> bool {
        false
    }
}
