//! Engine behavior on a hand-written profile; output is recorded instead of sent to vJoy.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gob_engine::{Engine, InputKey, InputKind, Output, Value};

const DEV: &str = "aaaaaaaa-0000-0000-0000-000000000001";

#[derive(Debug, Clone, PartialEq)]
enum Out {
    Axis(u8, f32),
    Button(u8, bool),
    Move(i32, i32),
    Mouse(gob_core::MouseButton, bool),
    Wheel(i32),
    Run(String, Vec<String>),
    /// vJoy button on a device other than 1.
    DevButton(u32, u8, bool),
    Key(u16, bool),
    Sound(String, u8),
    Speak(String),
    Load(String),
    Light(String, u8, [u8; 3], gob_core::LedMode),
    /// Gamepad, control name, value (buttons 0/1).
    Pad(u32, &'static str, f32),
    PadDpad(u32, Option<u16>),
    /// Listening on a microphone started or stopped.
    Listen(String, bool),
}

#[derive(Default)]
struct Recorder(Vec<Out>);

impl Output for Recorder {
    fn axis(&mut self, _device: u32, axis: u8, value: f32) {
        self.0
            .push(Out::Axis(axis, (value * 1000.0).round() / 1000.0));
    }
    fn button(&mut self, device: u32, button: u8, pressed: bool) {
        self.0.push(match device {
            1 => Out::Button(button, pressed),
            d => Out::DevButton(d, button, pressed),
        });
    }
    fn hat(&mut self, _device: u32, _hat: u8, _direction: Option<u16>) {}
    fn gamepad_button(&mut self, gamepad: u32, control: gob_engine::GamepadControl, pressed: bool) {
        self.0.push(Out::Pad(
            gamepad,
            control.name(),
            f32::from(u8::from(pressed)),
        ));
    }
    fn gamepad_axis(&mut self, gamepad: u32, control: gob_engine::GamepadControl, value: f32) {
        self.0.push(Out::Pad(
            gamepad,
            control.name(),
            (value * 1000.0).round() / 1000.0,
        ));
    }
    fn gamepad_dpad(&mut self, gamepad: u32, direction: Option<u16>) {
        self.0.push(Out::PadDpad(gamepad, direction));
    }
    fn mouse_move(&mut self, dx: i32, dy: i32) {
        self.0.push(Out::Move(dx, dy));
    }
    fn mouse_button(&mut self, button: gob_core::MouseButton, pressed: bool) {
        self.0.push(Out::Mouse(button, pressed));
    }
    fn mouse_wheel(&mut self, notches: i32) {
        self.0.push(Out::Wheel(notches));
    }
    fn run_command(&mut self, executable: &str, arguments: &[String]) {
        self.0.push(Out::Run(executable.into(), arguments.to_vec()));
    }
    fn key(&mut self, scan_code: u16, _extended: bool, pressed: bool) {
        self.0.push(Out::Key(scan_code, pressed));
    }
    fn play_sound(&mut self, file: &str, volume: u8) {
        self.0.push(Out::Sound(file.into(), volume));
    }
    fn speak(&mut self, request: gob_engine::SpeechRequest) {
        self.0.push(Out::Speak(request.text));
    }
    fn load_profile(&mut self, file: &str) {
        self.0.push(Out::Load(file.into()));
    }
    fn voice_listen(&mut self, microphone: &str, on: bool) {
        self.0.push(Out::Listen(microphone.into(), on));
    }
    fn light_led(&mut self, light: &gob_engine::Light) {
        self.0.push(Out::Light(
            light.device.clone(),
            light.led,
            light.color,
            light.mode,
        ));
    }
}

fn prop(ty: &str, name: &str, value: &str) -> String {
    format!(r#"<property type="{ty}"><name>{name}</name><value>{value}</value></property>"#)
}

fn act(id: &str, kind: &str, body: &str) -> String {
    act_on(id, kind, body, "both")
}

fn act_on(id: &str, kind: &str, body: &str, activation: &str) -> String {
    format!(
        r#"<action id="{id}" type="{kind}">{body}{}</action>"#,
        prop("activation-mode", "activation-mode", activation)
    )
}

fn root(id: &str, children: &[&str]) -> String {
    let refs: String = children
        .iter()
        .map(|c| format!("<action-id>{c}</action-id>"))
        .collect();
    act(id, "root", &format!("<actions>{refs}</actions>"))
}

fn vjoy(id: &str, kind: &str, n: u32) -> String {
    act(
        id,
        "map-to-vjoy",
        &format!(
            "{}{}{}{}",
            prop("int", "vjoy-device-id", "1"),
            prop("int", "vjoy-input-id", &n.to_string()),
            prop("input_type", "vjoy-input-type", kind),
            prop("bool", "button-inverted", "False")
        ),
    )
}

fn change_mode(id: &str, change: &str, targets: &[&str], activation: &str) -> String {
    let t: String = targets
        .iter()
        .map(|m| format!("<target-mode>{}</target-mode>", prop("string", "name", m)))
        .collect();
    act_on(
        id,
        "change-mode",
        &format!("{}{t}", prop("string", "change-type", change)),
        activation,
    )
}

fn macro_act(id: &str, repeat: &str, activation: &str, steps: &[String]) -> String {
    act_on(
        id,
        "macro",
        &format!(
            "{}{}{}{}",
            prop("string", "repeat-mode", repeat),
            prop("int", "repeat-count", "3"),
            prop("float", "repeat-delay", "0.1"),
            steps.concat()
        ),
        activation,
    )
}

fn step_vjoy(device: u32, button: u32, pressed: bool) -> String {
    format!(
        r#"<macro-action type="vjoy">{}{}{}{}</macro-action>"#,
        prop("int", "vjoy-id", &device.to_string()),
        prop("input_type", "input-type", "button"),
        prop("int", "input-id", &button.to_string()),
        prop("bool", "value", if pressed { "True" } else { "False" })
    )
}

fn step_key(scan_code: u16, pressed: bool) -> String {
    format!(
        r#"<macro-action type="key">{}{}{}</macro-action>"#,
        prop("int", "scan-code", &scan_code.to_string()),
        prop("bool", "is-extended", "False"),
        prop("bool", "is-pressed", if pressed { "True" } else { "False" })
    )
}

fn step_pause(seconds: &str) -> String {
    format!(
        r#"<macro-action type="pause">{}</macro-action>"#,
        prop("float", "duration", seconds)
    )
}

fn input(kind: &str, id: u32, mode: &str, root: &str, extra: &str) -> String {
    let behavior = if extra.is_empty() { kind } else { "button" };
    format!(
        "<input><device-id>{DEV}</device-id><input-type>{kind}</input-type><mode>{mode}</mode>\
         <input-id>{id}</input-id><action-configuration><root-action>{root}</root-action>\
         <behavior>{behavior}</behavior>{extra}</action-configuration></input>"
    )
}

fn profile() -> String {
    let curve = act(
        "curve",
        "response-curve",
        &format!(
            "<deadzone>{}{}{}{}</deadzone><control-points>{}{}</control-points>{}",
            prop("float", "low", "-1.0"),
            prop("float", "center-low", "-0.1"),
            prop("float", "center-high", "0.1"),
            prop("float", "high", "1.0"),
            prop("point2d", "point", "-1.0,-1.0"),
            prop("point2d", "point", "1.0,1.0"),
            prop("string", "curve-type", "PiecewiseLinear")
        ),
    );
    let tempo = act(
        "tempo",
        "tempo",
        &format!(
            "<short-actions><action-id>v10</action-id></short-actions>\
             <long-actions><action-id>v11</action-id></long-actions>{}{}",
            prop("float", "threshold", "0.5"),
            prop("string", "activate-on", "release")
        ),
    );
    let vb = "<virtual-button><lower-limit>0.5</lower-limit><upper-limit>1.0</upper-limit>\
              <axis-button-direction>anywhere</axis-button-direction></virtual-button>";
    let library = [
        root("r-b1", &["v1"]),
        root("r-b2", &["temp"]),
        root("r-b1c", &["v5"]),
        root("r-a1", &["curve", "va1"]),
        root("r-b3", &["tempo"]),
        root("r-a2", &["v20"]),
        root("r-b4", &["cycle"]),
        root("r-a3", &["vrel"]),
        root("r-b5", &["mlb"]),
        root("r-b6", &["mwu"]),
        root("r-a4", &["mmove"]),
        root("r-b7", &["toggle"]),
        root("r-b8", &["pause"]),
        root("r-a5", &["split"]),
        root("r-a12", &["zones"]),
        root("r-b9", &["run"]),
        root("r-b10", &["mtempo"]),
        root("r-b11", &["mkeys"]),
        root("r-b12", &["mhold"]),
        root("r-b13", &["mtoggle"]),
        root("r-b14", &["mcount"]),
        root("r-b15", &["keys"]),
        root("r-b16", &["chain"]),
        root("r-b17", &["dtx"]),
        root("r-b18", &["dtc"]),
        root("r-h1", &["hb4"]),
        root("r-a6", &["merge"]),
        root("r-a8", &["delta"]),
        root("r-b19", &["cond"]),
        root("r-b22", &["to-logical"]),
        root("r-l1", &["v52"]),
        act(
            "to-logical",
            "map-to-logical-device",
            &format!(
                "{}{}{}",
                prop("int", "logical-input-id", "1"),
                prop("input_type", "logical-input-type", "button"),
                prop("bool", "button-inverted", "False")
            ),
        ),
        vjoy("v52", "button", 52),
        root("r-b21", &["sound", "say", "load"]),
        act_on(
            "sound",
            "play-sound",
            &format!("{}{}", prop("string", "filename", "beep.wav"), prop("int", "volume", "80")),
            "press",
        ),
        act_on(
            "say",
            "text-to-speech",
            &format!(
                "{}{}",
                prop("string", "text", "Mode ${current_mode}"),
                prop("string", "queue-mode", "interrupt")
            ),
            "press",
        ),
        act_on("load", "load-profile", &prop("string", "load-profile", "other.xml"), "release"),
        root("r-a11", &["cond-axis"]),
        act(
            "cond",
            "condition",
            &format!(
                "{}<condition>{}<comparator>{}{}</comparator>\
                 <input>{}{}{}</input></condition>\
                 <true-actions><action-id>v50</action-id></true-actions>\
                 <false-actions><action-id>v51</action-id></false-actions>",
                prop("string", "logical-operator", "all"),
                prop("string", "condition-type", "joystick"),
                prop("string", "comparator-type", "pressed"),
                prop("bool", "is-pressed", "True"),
                prop("uuid", "device-guid", DEV),
                prop("input_type", "input-type", "button"),
                prop("int", "input-id", "20"),
            ),
        ),
        act(
            "cond-axis",
            "condition",
            &format!(
                "{}<condition>{}<comparator>{}{}{}</comparator></condition>\
                 <condition>{}<comparator>{}{}{}</comparator></condition>\
                 <true-actions><action-id>va5</action-id></true-actions>",
                prop("string", "logical-operator", "any"),
                prop("string", "condition-type", "current_input"),
                prop("string", "comparator-type", "range"),
                prop("float", "lower-limit", "0.5"),
                prop("float", "upper-limit", "1.0"),
                prop("string", "condition-type", "current_input"),
                prop("string", "comparator-type", "range"),
                prop("float", "lower-limit", "-1.0"),
                prop("float", "upper-limit", "-0.5"),
            ),
        ),
        vjoy("v50", "button", 50),
        vjoy("v51", "button", 51),
        vjoy("va5", "axis", 5),
        root("r-a9", &["dual"]),
        act(
            "dual",
            "dual-axis-deadzone",
            &format!(
                "{}{}{}{}{}{}{}<output1-actions><action-id>va3</action-id></output1-actions>\
                 <output2-actions><action-id>va4</action-id></output2-actions>",
                prop("string", "label", "Stick"),
                prop("float", "inner-deadzone", "0.2"),
                prop("float", "outer-deadzone", "0.9"),
                prop("uuid", "axis1-guid", DEV),
                prop("int", "axis1-axis", "9"),
                prop("uuid", "axis2-guid", DEV),
                prop("int", "axis2-axis", "10"),
            ),
        ),
        vjoy("va3", "axis", 3),
        vjoy("va4", "axis", 4),
        act(
            "delta",
            "axis-delta",
            &format!(
                "{}<positive-actions><action-id>v38</action-id></positive-actions>\
                 <negative-actions><action-id>v39</action-id></negative-actions>",
                prop("float", "threshold", "0.25")
            ),
        ),
        vjoy("v38", "button", 38),
        vjoy("v39", "button", 39),
        act(
            "merge",
            "merge-axis",
            &format!(
                "{}{}{}{}{}{}<actions><action-id>va2</action-id></actions>",
                prop("string", "label", "Pedals"),
                prop("uuid", "axis1-guid", &DEV.to_uppercase()),
                prop("int", "axis1-axis", "6"),
                prop("uuid", "axis2-guid", DEV),
                prop("int", "axis2-axis", "7"),
                prop("string", "operation", "bidirectional"),
            ),
        ),
        vjoy("va2", "axis", 2),
        root("r-h2", &["hb8"]),
        act(
            "hb4",
            "hat-buttons",
            &format!(
                "{}<North><action-id>v34</action-id></North><East><action-id>v35</action-id></East>                 <South/><West/><Center><action-id>v36</action-id></Center>",
                prop("int", "button-count", "4")
            ),
        ),
        act(
            "hb8",
            "hat-buttons",
            &format!(
                "{}<North><action-id>v34</action-id></North>                 <North-East><action-id>v37</action-id></North-East>",
                prop("int", "button-count", "8")
            ),
        ),
        vjoy("v34", "button", 34),
        vjoy("v35", "button", 35),
        vjoy("v36", "button", 36),
        vjoy("v37", "button", 37),
        act(
            "chain",
            "chain",
            &format!(
                "<chain-0><action-id>v30</action-id></chain-0>\
                 <chain-1><action-id>v31</action-id></chain-1>{}",
                prop("float", "timeout", "1.0")
            ),
        ),
        vjoy("v30", "button", 30),
        vjoy("v31", "button", 31),
        vjoy("v32", "button", 32),
        vjoy("v33", "button", 33),
        act(
            "dtx",
            "double-tap",
            &format!(
                "<single-actions><action-id>v32</action-id></single-actions>\
                 <double-actions><action-id>v33</action-id></double-actions>{}{}",
                prop("float", "threshold", "0.3"),
                prop("string", "activate-on", "exclusive")
            ),
        ),
        act(
            "dtc",
            "double-tap",
            &format!(
                "<single-actions><action-id>v32</action-id></single-actions>\
                 <double-actions><action-id>v33</action-id></double-actions>{}{}",
                prop("float", "threshold", "0.3"),
                prop("string", "activate-on", "combined")
            ),
        ),
        act(
            "keys",
            "map-to-keyboard",
            &format!(
                "<input>{}{}</input><input>{}{}</input>",
                prop("int", "scan-code", "29"),
                prop("bool", "is-extended", "False"),
                prop("int", "scan-code", "75"),
                prop("bool", "is-extended", "True")
            ),
        ),
        // Tap: vJoy button 26; hold: macro pulsing vJoy 2 button 46 on release.
        act(
            "mtempo",
            "tempo",
            &format!(
                "<short-actions><action-id>v26</action-id></short-actions>\
                 <long-actions><action-id>mnight</action-id></long-actions>{}{}",
                prop("float", "threshold", "0.5"),
                prop("string", "activate-on", "release")
            ),
        ),
        vjoy("v26", "button", 26),
        macro_act(
            "mnight",
            "Single",
            "release",
            &[
                step_vjoy(2, 46, true),
                step_pause("0.1"),
                step_vjoy(2, 46, false),
            ],
        ),
        macro_act(
            "mkeys",
            "Single",
            "press",
            &[step_key(30, true), step_key(30, false)],
        ),
        macro_act(
            "mhold",
            "Hold",
            "press",
            &[step_vjoy(1, 40, true), step_vjoy(1, 40, false)],
        ),
        macro_act(
            "mtoggle",
            "Toggle",
            "press",
            &[step_vjoy(1, 41, true), step_vjoy(1, 41, false)],
        ),
        macro_act(
            "mcount",
            "Count",
            "press",
            &[
                step_vjoy(1, 42, true),
                step_pause("0.02"),
                step_vjoy(1, 42, false),
            ],
        ),
        act(
            "toggle",
            "smart-toggle",
            &format!(
                "<actions><action-id>v1</action-id></actions>{}",
                prop("float", "delay", "0.5")
            ),
        ),
        act_on(
            "pause",
            "pause-resume",
            &prop("string", "operation", "Toggle"),
            "press",
        ),
        act(
            "split",
            "split-axis",
            &format!(
                "{}<lower-actions><action-id>vsplit</action-id></lower-actions>\
                 <upper-actions><action-id>vsplit</action-id></upper-actions>",
                prop("float", "split-value", "0.0")
            ),
        ),
        vjoy("vsplit", "axis", 2),
        act(
            "zones",
            "axis-zones",
            &format!(
                "{}<zone-0>{}<action-id>vzone</action-id></zone-0><zone-1>{}{}<action-id>vzone</action-id></zone-1>",
                prop("string", "points", "0.8"),
                prop("string", "output", "rescale"),
                prop("string", "output", "fixed"),
                prop("float", "value", "1.0")
            ),
        ),
        vjoy("vzone", "axis", 4),
        act_on(
            "run",
            "run-command",
            &format!(
                "{}{}",
                prop("string", "executable", "notepad.exe"),
                prop("string", "arguments", "a \"b c\"")
            ),
            "press",
        ),
        act(
            "mlb",
            "map-to-mouse",
            &format!(
                "{}{}",
                prop("string", "mode", "Button"),
                prop("string", "button", "Left")
            ),
        ),
        act(
            "mwu",
            "map-to-mouse",
            &format!(
                "{}{}",
                prop("string", "mode", "Button"),
                prop("string", "button", "Wheel Up")
            ),
        ),
        act(
            "mmove",
            "map-to-mouse",
            &format!(
                "{}{}{}{}{}",
                prop("string", "mode", "Motion"),
                prop("int", "direction", "90"),
                prop("int", "min-speed", "0"),
                prop("int", "max-speed", "1000"),
                prop("float", "time-to-max-speed", "1.0")
            ),
        ),
        act(
            "vrel",
            "map-to-vjoy",
            &format!(
                "{}{}{}{}{}",
                prop("int", "vjoy-device-id", "1"),
                prop("int", "vjoy-input-id", "3"),
                prop("input_type", "vjoy-input-type", "axis"),
                prop("axis_mode", "axis-mode", "relative"),
                prop("float", "axis-scaling", "1.0")
            ),
        ),
        vjoy("v1", "button", 1),
        vjoy("v5", "button", 5),
        vjoy("v10", "button", 10),
        vjoy("v11", "button", 11),
        vjoy("v20", "button", 20),
        vjoy("va1", "axis", 1),
        change_mode("temp", "Temporary", &["Combat"], "both"),
        change_mode("cycle", "Cycle", &["Combat", "Default"], "press"),
        curve,
        tempo,
    ]
    .concat();
    let inputs = [
        input("button", 1, "Default", "r-b1", ""),
        input("button", 2, "Default", "r-b2", ""),
        input("button", 1, "Combat", "r-b1c", ""),
        input("axis", 1, "Default", "r-a1", ""),
        input("button", 3, "Default", "r-b3", ""),
        input("axis", 2, "Default", "r-a2", vb),
        input("button", 4, "Default", "r-b4", ""),
        input("axis", 3, "Default", "r-a3", ""),
        input("button", 5, "Default", "r-b5", ""),
        input("button", 6, "Default", "r-b6", ""),
        input("axis", 4, "Default", "r-a4", ""),
        input("button", 7, "Default", "r-b7", ""),
        input("button", 8, "Default", "r-b8", ""),
        input("axis", 5, "Default", "r-a5", ""),
        input("button", 9, "Default", "r-b9", ""),
        input("button", 10, "Default", "r-b10", ""),
        input("button", 11, "Default", "r-b11", ""),
        input("button", 12, "Default", "r-b12", ""),
        input("button", 13, "Default", "r-b13", ""),
        input("button", 14, "Default", "r-b14", ""),
        input("button", 15, "Default", "r-b15", ""),
        input("button", 16, "Default", "r-b16", ""),
        input("button", 17, "Default", "r-b17", ""),
        input("button", 18, "Default", "r-b18", ""),
        input("hat", 1, "Default", "r-h1", ""),
        input("axis", 6, "Default", "r-a6", ""),
        input("axis", 7, "Default", "r-a6", ""),
        input("axis", 8, "Default", "r-a8", ""),
        input("button", 19, "Default", "r-b19", ""),
        input("button", 21, "Default", "r-b21", ""),
        input("button", 22, "Default", "r-b22", ""),
        format!(
            "<input><device-id>{}</device-id><input-type>button</input-type><mode>Default</mode>\
             <input-id>1</input-id><action-configuration><root-action>r-l1</root-action>\
             <behavior>button</behavior></action-configuration></input>",
            gob_core::LOGICAL_DEVICE_GUID
        ),
        input("axis", 11, "Default", "r-a11", ""),
        input("axis", 12, "Default", "r-a12", ""),
        input("axis", 9, "Default", "r-a9", ""),
        input("axis", 10, "Default", "r-a9", ""),
        input("hat", 2, "Default", "r-h2", ""),
        input("hat", 2, "Combat", "r-b1c", ""),
    ]
    .concat();
    format!(
        r#"<profile version="14"><inputs>{inputs}</inputs>
        <settings><startup-mode>Default</startup-mode></settings><library>{library}</library>
        <modes><mode>Default</mode><mode parent="Default">Combat</mode></modes></profile>"#
    )
}

struct Rig {
    engine: Engine,
    out: Recorder,
    t0: Instant,
}

impl Rig {
    fn new() -> Self {
        Self::with(&profile())
    }

    fn with(profile: &str) -> Self {
        let p = gob_gremlin::from_str(profile).unwrap();
        Self {
            engine: Engine::new(&p, &HashMap::new()),
            out: Recorder::default(),
            t0: Instant::now(),
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.t0 + Duration::from_millis(ms)
    }

    fn button(&mut self, id: u32, pressed: bool, ms: u64) {
        let now = self.at(ms);
        self.engine.process(
            &InputKey::new(DEV, InputKind::Button, id),
            Value::Button(pressed),
            now,
            &mut self.out,
        );
    }

    fn axis(&mut self, id: u32, value: f32) {
        let now = self.t0;
        self.engine.process(
            &InputKey::new(DEV, InputKind::Axis, id),
            Value::Axis(value),
            now,
            &mut self.out,
        );
    }

    fn axis_at(&mut self, id: u32, value: f32, ms: u64) {
        let now = self.at(ms);
        self.engine.process(
            &InputKey::new(DEV, InputKind::Axis, id),
            Value::Axis(value),
            now,
            &mut self.out,
        );
    }

    fn hat(&mut self, id: u32, direction: Option<u16>) {
        let now = self.t0;
        self.engine.process(
            &InputKey::new(DEV, InputKind::Hat, id),
            Value::Hat(direction),
            now,
            &mut self.out,
        );
    }

    fn tick(&mut self, ms: u64) {
        let now = self.at(ms);
        self.engine.tick(now, &mut self.out);
    }

    fn take(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.out.0)
    }
}

#[test]
fn button_maps_to_vjoy() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    r.button(1, false, 10);
    assert_eq!(r.take(), [Out::Button(1, true), Out::Button(1, false)]);
}

#[test]
fn temporary_mode_with_auto_release() {
    let mut r = Rig::new();
    r.button(2, true, 0);
    assert_eq!(r.engine.current_mode(), "Combat");
    r.button(1, true, 10);
    assert_eq!(
        r.take(),
        [Out::Button(5, true)],
        "Combat overrides button 1"
    );
    r.button(2, false, 20);
    assert_eq!(r.engine.current_mode(), "Default");
    r.take();
    // Released in Default: Default's binding releases vJoy 1, and the vJoy 5
    // press from Combat is auto-released because the mode changed.
    r.button(1, false, 30);
    let out = r.take();
    assert!(out.contains(&Out::Button(1, false)), "{out:?}");
    assert!(out.contains(&Out::Button(5, false)), "{out:?}");
}

#[test]
fn child_mode_inherits_parent_bindings_and_axes_refresh() {
    let mut r = Rig::new();
    r.axis(1, 0.55);
    assert_eq!(
        r.take(),
        [Out::Axis(1, 0.5)],
        "deadzone 0.1 rescales 0.55 to 0.5"
    );
    r.button(2, true, 0);
    assert_eq!(
        r.take(),
        [Out::Axis(1, 0.5)],
        "axis re-sent after mode change, inherited in Combat"
    );
    r.axis(1, 0.05);
    assert_eq!(r.take(), [Out::Axis(1, 0.0)], "inside the center deadzone");
}

#[test]
fn tempo_short_press_is_a_pulse() {
    let mut r = Rig::new();
    r.button(3, true, 0);
    r.button(3, false, 200);
    assert_eq!(r.take(), [Out::Button(10, true)]);
    r.tick(300);
    assert_eq!(r.take(), [Out::Button(10, false)]);
    r.tick(1000);
    assert!(
        r.take().is_empty(),
        "long action must not fire after a short press"
    );
}

#[test]
fn tempo_long_press() {
    let mut r = Rig::new();
    r.button(3, true, 0);
    r.tick(400);
    assert!(r.take().is_empty());
    r.tick(600);
    assert_eq!(r.take(), [Out::Button(11, true)]);
    r.button(3, false, 900);
    assert_eq!(r.take(), [Out::Button(11, false)]);
}

#[test]
fn axis_as_virtual_button() {
    let mut r = Rig::new();
    r.axis(2, 0.0);
    r.axis(2, 0.7);
    r.axis(2, 0.8);
    r.axis(2, 0.2);
    assert_eq!(r.take(), [Out::Button(20, true), Out::Button(20, false)]);
}

#[test]
fn cycle_mode_on_press() {
    let mut r = Rig::new();
    r.button(4, true, 0);
    assert_eq!(r.engine.current_mode(), "Combat");
    r.button(4, false, 10);
    assert_eq!(r.engine.current_mode(), "Combat", "release does not cycle");
    r.button(4, true, 20);
    assert_eq!(r.engine.current_mode(), "Default");
}

#[test]
fn vkb_profile_compiles_and_runs() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/local/vkb_nxt_r15.xml"
    );
    let Ok(p) = gob_gremlin::load(path) else {
        return;
    };
    let mut engine = Engine::new(&p, &HashMap::new());
    assert_eq!(engine.current_mode(), "SCM Mode");
    assert!(engine.vjoy_devices().contains(&1));
    let mut out = Recorder::default();
    let dev = &p.devices[0].id;
    let now = Instant::now();
    for id in 1..=32 {
        engine.process(
            &InputKey::new(dev, InputKind::Button, id),
            Value::Button(true),
            now,
            &mut out,
        );
        engine.process(
            &InputKey::new(dev, InputKind::Button, id),
            Value::Button(false),
            now,
            &mut out,
        );
        engine.tick(now + Duration::from_secs(1), &mut out);
    }
    assert!(
        !out.0.is_empty(),
        "pressing VKB buttons must produce vJoy output"
    );
}

#[test]
fn relative_axis_moves_by_speed() {
    let mut r = Rig::new();
    r.axis_at(3, 0.5, 0);
    assert!(
        r.take().is_empty(),
        "relative mode does not set the position directly"
    );
    assert!(
        r.engine.next_deadline().is_some(),
        "needs ticks while moving"
    );
    r.tick(100);
    // 10 steps of 0.5 * 1.0 * 0.001
    assert_eq!(r.take(), [Out::Axis(3, 0.005)]);
    r.axis_at(3, 0.0, 100);
    r.tick(1200);
    assert_eq!(
        r.take(),
        [Out::Axis(3, 0.005)],
        "holds its value when centered"
    );
    r.tick(1300);
    assert!(
        r.take().is_empty(),
        "stops a second after returning to center"
    );
    assert!(r.engine.next_deadline().is_none());
}

#[test]
fn map_to_mouse_buttons_wheel_and_motion() {
    use gob_core::MouseButton;
    let mut r = Rig::new();
    r.button(5, true, 0);
    r.button(5, false, 10);
    r.button(6, true, 20);
    r.button(6, false, 30);
    assert_eq!(
        r.take(),
        [
            Out::Mouse(MouseButton::Left, true),
            Out::Mouse(MouseButton::Left, false),
            Out::Wheel(1)
        ]
    );
    // Axis at 0.5 with 0..1000 px/s to the right: 500 px/s, 5 px per 10 ms step.
    r.axis_at(4, 0.5, 0);
    r.tick(10);
    r.tick(20);
    assert_eq!(r.take(), [Out::Move(5, 0), Out::Move(5, 0)]);
    r.axis_at(4, 0.0, 20);
    r.tick(30);
    assert!(r.take().is_empty(), "centered axis stops the cursor");
    assert!(r.engine.next_deadline().is_none());
}

#[test]
fn smart_toggle_latches_on_short_press() {
    let mut r = Rig::new();
    r.button(7, true, 0);
    r.button(7, false, 100);
    assert_eq!(r.take(), [Out::Button(1, true)], "short press latches");
    r.tick(600);
    r.button(7, true, 1000);
    assert!(r.take().is_empty());
    r.button(7, false, 1100);
    assert_eq!(r.take(), [Out::Button(1, false)], "next press releases");
    // Held past the delay: momentary.
    r.button(7, true, 2000);
    r.tick(2600);
    r.button(7, false, 3000);
    assert_eq!(r.take(), [Out::Button(1, true), Out::Button(1, false)]);
}

#[test]
fn pause_toggle_stops_other_bindings() {
    let mut r = Rig::new();
    r.button(8, true, 0);
    r.button(8, false, 10);
    assert!(r.engine.is_paused());
    r.button(1, true, 20);
    assert!(r.take().is_empty(), "paused");
    r.button(8, true, 30);
    assert!(
        !r.engine.is_paused(),
        "pause-resume still runs while paused"
    );
    r.button(1, true, 40);
    assert_eq!(r.take(), [Out::Button(1, true)]);
}

#[test]
fn release_runs_while_paused_for_a_press_before_it() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    assert_eq!(r.take(), [Out::Button(1, true)]);
    r.button(8, true, 10);
    r.button(8, false, 20);
    assert!(r.engine.is_paused());
    r.button(1, false, 30);
    assert_eq!(r.take(), [Out::Button(1, false)], "held output goes up");
    r.button(1, true, 40);
    r.button(1, false, 50);
    assert!(r.take().is_empty(), "new presses stay paused");
}

#[test]
fn split_axis_rescales_halves() {
    let mut r = Rig::new();
    r.axis(5, 0.5);
    r.axis(5, -1.0);
    r.axis(5, -0.5);
    // Upper half 0..1 -> -1..1; lower half -1..0 -> 1..-1.
    assert_eq!(
        r.take(),
        [Out::Axis(2, 0.0), Out::Axis(2, 1.0), Out::Axis(2, 0.0)]
    );
}

#[test]
fn axis_zones_stretch_or_fix_their_stretch() {
    let mut r = Rig::new();
    // Below 0.8 the stretch -1..0.8 fills the travel; from the detent on, a fixed 1.0.
    r.axis(12, -1.0);
    r.axis(12, -0.1);
    r.axis(12, 0.9);
    let out = r.take();
    // Leaving the lower zone upwards gives it its top edge first.
    assert_eq!(out.len(), 4, "{out:?}");
    let Out::Axis(4, a) = out[0] else {
        panic!("{out:?}")
    };
    let Out::Axis(4, b) = out[1] else {
        panic!("{out:?}")
    };
    assert_eq!(out[2..], [Out::Axis(4, 1.0), Out::Axis(4, 1.0)]);
    assert!((a + 1.0).abs() < 1e-5 && b.abs() < 1e-5, "{a} {b}");
}

#[test]
fn run_command_on_press() {
    let mut r = Rig::new();
    r.button(9, true, 0);
    r.button(9, false, 10);
    assert_eq!(
        r.take(),
        [Out::Run(
            "notepad.exe".into(),
            vec!["a".into(), "b c".into()]
        )]
    );
}

#[test]
fn tempo_long_press_runs_macro_on_release() {
    let mut r = Rig::new();
    assert!(
        r.engine.vjoy_devices().contains(&2),
        "macro-only vJoy device"
    );
    r.button(10, true, 0);
    r.tick(600);
    assert!(
        r.take().is_empty(),
        "release-activated macro waits for release"
    );
    r.button(10, false, 900);
    assert_eq!(r.take(), [Out::DevButton(2, 46, true)]);
    r.tick(950);
    assert!(r.take().is_empty());
    r.tick(1000);
    assert_eq!(r.take(), [Out::DevButton(2, 46, false)]);

    r.button(10, true, 2000);
    r.button(10, false, 2200);
    assert_eq!(r.take(), [Out::Button(26, true)]);
    r.tick(2300);
    assert_eq!(
        r.take(),
        [Out::Button(26, false)],
        "tap stays a short pulse"
    );
}

#[test]
fn macro_default_delay_and_queueing() {
    let mut r = Rig::new();
    r.button(11, true, 0);
    r.button(11, false, 5);
    assert_eq!(r.take(), [Out::Key(30, true)]);
    r.button(11, true, 10);
    r.button(11, false, 15);
    assert!(
        r.take().is_empty(),
        "second activation waits for the first run"
    );
    r.tick(49);
    assert!(r.take().is_empty());
    r.tick(50);
    assert_eq!(r.take(), [Out::Key(30, false), Out::Key(30, true)]);
    r.tick(100);
    assert_eq!(r.take(), [Out::Key(30, false)]);
    r.tick(1000);
    assert!(r.take().is_empty());
}

#[test]
fn macro_hold_repeats_until_release() {
    let mut r = Rig::new();
    r.button(12, true, 0);
    r.tick(50);
    r.tick(150);
    assert_eq!(
        r.take(),
        [
            Out::Button(40, true),
            Out::Button(40, false),
            Out::Button(40, true)
        ]
    );
    r.button(12, false, 160);
    r.tick(200);
    r.tick(400);
    assert_eq!(
        r.take(),
        [Out::Button(40, false)],
        "current round completes"
    );
}

#[test]
fn macro_toggle_stops_on_second_activation() {
    let mut r = Rig::new();
    r.button(13, true, 0);
    r.button(13, false, 10);
    r.tick(50);
    r.tick(150);
    assert_eq!(
        r.take(),
        [
            Out::Button(41, true),
            Out::Button(41, false),
            Out::Button(41, true)
        ]
    );
    r.button(13, true, 160);
    r.button(13, false, 170);
    r.tick(200);
    r.tick(400);
    assert_eq!(r.take(), [Out::Button(41, false)]);
    r.button(13, true, 500);
    assert_eq!(r.take(), [Out::Button(41, true)], "restarts afterwards");
}

#[test]
fn macro_count_runs_n_times() {
    let mut r = Rig::new();
    r.button(14, true, 0);
    r.button(14, false, 5);
    for ms in (0..1000).step_by(5) {
        r.tick(ms);
    }
    let presses = r
        .take()
        .iter()
        .filter(|o| **o == Out::Button(42, true))
        .count();
    assert_eq!(presses, 3);
}

#[test]
fn map_to_keyboard_presses_in_order_releases_in_reverse() {
    let mut r = Rig::new();
    r.button(15, true, 0);
    assert_eq!(r.take(), [Out::Key(29, true), Out::Key(75, true)]);
    r.button(15, false, 10);
    assert_eq!(r.take(), [Out::Key(75, false), Out::Key(29, false)]);

    // Let go in another mode: keys are released once.
    r.button(15, true, 20);
    r.button(2, true, 30);
    r.take();
    r.button(15, false, 40);
    assert_eq!(r.take(), [Out::Key(75, false), Out::Key(29, false)]);
}

#[test]
fn chain_cycles_and_restarts_after_timeout() {
    let mut r = Rig::new();
    let tap = |r: &mut Rig, ms: u64| {
        r.button(16, true, ms);
        r.button(16, false, ms + 10);
        r.take()
    };
    assert_eq!(
        tap(&mut r, 0),
        [Out::Button(30, true), Out::Button(30, false)]
    );
    assert_eq!(
        tap(&mut r, 100),
        [Out::Button(31, true), Out::Button(31, false)]
    );
    assert_eq!(
        tap(&mut r, 200),
        [Out::Button(30, true), Out::Button(30, false)]
    );
    // Next would be 31, but more than a second passed.
    assert_eq!(
        tap(&mut r, 2000),
        [Out::Button(30, true), Out::Button(30, false)]
    );
}

#[test]
fn double_tap_exclusive() {
    let mut r = Rig::new();
    // Single tap: pulse after the threshold.
    r.button(17, true, 0);
    r.button(17, false, 50);
    r.tick(299);
    assert!(r.take().is_empty());
    r.tick(300);
    assert_eq!(r.take(), [Out::Button(32, true)]);
    r.tick(350);
    assert_eq!(r.take(), [Out::Button(32, false)]);
    // Single hold: press after the threshold, release with the button.
    r.button(17, true, 1000);
    r.tick(1300);
    assert_eq!(r.take(), [Out::Button(32, true)]);
    r.button(17, false, 1500);
    assert_eq!(r.take(), [Out::Button(32, false)]);
    // Double tap: only the double action.
    r.button(17, true, 2000);
    r.button(17, false, 2050);
    r.button(17, true, 2100);
    assert_eq!(r.take(), [Out::Button(33, true)]);
    r.button(17, false, 2400);
    r.tick(3000);
    assert_eq!(r.take(), [Out::Button(33, false)]);
}

#[test]
fn double_tap_combined() {
    let mut r = Rig::new();
    r.button(18, true, 0);
    r.button(18, false, 50);
    r.button(18, true, 100);
    r.button(18, false, 150);
    r.tick(1000);
    assert_eq!(
        r.take(),
        [
            Out::Button(32, true),
            Out::Button(32, false),
            Out::Button(32, true),
            Out::Button(33, true),
            Out::Button(32, false),
            Out::Button(33, false),
        ]
    );
}

#[test]
fn hat_buttons_four_and_eight_directions() {
    let mut r = Rig::new();
    r.hat(1, None);
    assert_eq!(r.take(), [Out::Button(36, true)]);
    r.hat(1, Some(0));
    assert_eq!(r.take(), [Out::Button(34, true), Out::Button(36, false)]);
    // Four buttons: a diagonal is none of them.
    r.hat(1, Some(4500));
    assert_eq!(r.take(), [Out::Button(34, false)]);
    r.hat(1, Some(9000));
    assert_eq!(r.take(), [Out::Button(35, true)]);
    r.hat(1, None);
    assert_eq!(r.take(), [Out::Button(35, false), Out::Button(36, true)]);

    r.hat(2, Some(4500));
    assert_eq!(r.take(), [Out::Button(37, true)]);
    r.hat(2, Some(0));
    assert_eq!(r.take(), [Out::Button(34, true), Out::Button(37, false)]);
}

#[test]
fn hat_buttons_release_when_centered_in_another_mode() {
    let mut r = Rig::new();
    r.hat(2, Some(0));
    assert_eq!(r.take(), [Out::Button(34, true)]);
    // Hat 2 maps to vJoy button 5 in Combat; centering there still releases button 34.
    r.button(2, true, 10);
    r.hat(2, None);
    assert_eq!(r.take(), [Out::Button(5, false), Out::Button(34, false)]);
}

#[test]
fn merge_axis_combines_both_inputs() {
    let mut r = Rig::new();
    r.axis(6, 1.0);
    assert_eq!(r.take(), [Out::Axis(2, -0.5)]);
    r.axis(7, 1.0);
    assert_eq!(r.take(), [Out::Axis(2, 0.0)]);
    r.axis(6, -1.0);
    assert_eq!(r.take(), [Out::Axis(2, 1.0)]);
}

#[test]
fn merge_operations() {
    use gob_core::MergeOp::*;
    assert_eq!(Average.apply(0.2, 0.6), 0.4);
    assert_eq!(Sum.apply(0.8, 0.6), 1.0);
    assert_eq!(MaximumDeflection.apply(-0.9, 0.5), -0.9);
    assert_eq!(ClosestToCenter.apply(0.5, -0.5), -0.5);
    assert_eq!(Multiply.apply(0.5, -0.5), -0.25);
    // Scale: axis 2 all the way down lets nothing through, centered half, up all of it.
    assert_eq!(Scale.apply(0.8, -1.0), 0.0);
    assert_eq!(Scale.apply(0.8, 0.0), 0.4);
    assert_eq!(Scale.apply(-0.8, 1.0), -0.8);
    // Trim: axis 2 is the new center; the ends stay.
    assert_eq!(Trim.apply(0.0, 0.25), 0.25);
    assert_eq!(Trim.apply(1.0, 0.25), 1.0);
    assert_eq!(Trim.apply(-1.0, 0.25), -1.0);
    assert_eq!(Trim.apply(0.5, 0.5), 0.75);
    assert_eq!(Trim.apply(-0.5, 0.5), -0.25);
    assert_eq!(gob_core::MergeOp::parse(" Trim "), Some(Trim));
    assert_eq!(
        gob_core::MergeOp::parse("Maximum-Deflection"),
        Some(MaximumDeflection)
    );
}

#[test]
fn axis_delta_pulses_per_threshold() {
    let mut r = Rig::new();
    r.axis_at(8, 0.1, 0); // first value only sets the reference
    r.axis_at(8, 0.2, 10);
    assert!(r.take().is_empty());
    r.axis_at(8, 0.4, 20); // +0.3 accumulated
    assert_eq!(r.take(), [Out::Button(38, true)]);
    r.tick(70);
    assert_eq!(r.take(), [Out::Button(38, false)]);
    r.axis_at(8, 0.3, 100);
    r.axis_at(8, 0.1, 110); // -0.3
    assert_eq!(r.take(), [Out::Button(39, true)]);
}

#[test]
fn dual_axis_deadzone_outputs_both_axes() {
    let mut r = Rig::new();
    r.axis(9, 0.55);
    assert_eq!(r.take(), [Out::Axis(3, 0.5), Out::Axis(4, 0.0)]);
    r.axis(10, -0.95);
    let out = r.take();
    assert_eq!(out[1], Out::Axis(4, -1.0));
}

#[test]
fn condition_on_another_button_releases_where_it_pressed() {
    let mut r = Rig::new();
    r.button(19, true, 0);
    assert_eq!(
        r.take(),
        [Out::Button(51, true)],
        "button 20 not held: false branch"
    );
    r.button(20, true, 10);
    r.button(19, false, 20);
    assert_eq!(
        r.take(),
        [Out::Button(51, false)],
        "release follows the press"
    );
    r.button(19, true, 30);
    assert_eq!(r.take(), [Out::Button(50, true)]);
    r.button(20, false, 40);
    r.button(19, false, 50);
    assert_eq!(r.take(), [Out::Button(50, false)]);
}

#[test]
fn condition_any_of_two_axis_ranges() {
    let mut r = Rig::new();
    r.axis(11, 0.2);
    assert!(r.take().is_empty(), "no false actions");
    r.axis(11, 0.7);
    assert_eq!(r.take(), [Out::Axis(5, 0.7)]);
    r.axis(11, -0.9);
    assert_eq!(r.take(), [Out::Axis(5, -0.9)]);
}

#[test]
fn sound_speech_and_load_profile() {
    let mut r = Rig::new();
    r.button(21, true, 0);
    assert_eq!(
        r.take(),
        [
            Out::Sound("beep.wav".into(), 80),
            Out::Speak("Mode Default".into())
        ]
    );
    r.button(21, false, 10);
    assert_eq!(r.take(), [Out::Load("other.xml".into())]);
}

#[test]
fn logical_device_button_runs_its_own_binding() {
    let mut r = Rig::new();
    r.button(22, true, 0);
    assert_eq!(r.take(), [Out::Button(52, true)]);
    r.button(22, false, 10);
    assert_eq!(r.take(), [Out::Button(52, false)]);
}

/// Axes 1 and 2 drive logical axes 1 and 2; one merge-axis (sum) of both logical axes -> vJoy axis 3.
#[test]
fn merge_axis_of_logical_axes() {
    let logical = gob_core::LOGICAL_DEVICE_GUID;
    let to_logical = |id: &str| {
        act(
            &format!("to-l{id}"),
            "map-to-logical-device",
            &format!(
                "{}{}",
                prop("int", "logical-input-id", id),
                prop("input_type", "logical-input-type", "axis"),
            ),
        )
    };
    let logical_input = |id: u32| {
        format!(
            "<input><device-id>{logical}</device-id><input-type>axis</input-type><mode>Default</mode>\
             <input-id>{id}</input-id><action-configuration><root-action>r-merge</root-action>\
             <behavior>axis</behavior></action-configuration></input>"
        )
    };
    let xml = format!(
        r#"<profile version="14"><inputs>{}{}{}{}</inputs><settings/><library>{}{}{}{}{}{}{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        input("axis", 1, "Default", "r1", ""),
        input("axis", 2, "Default", "r2", ""),
        logical_input(1),
        logical_input(2),
        root("r1", &["to-l1"]),
        root("r2", &["to-l2"]),
        to_logical("1"),
        to_logical("2"),
        root("r-merge", &["merge"]),
        act(
            "merge",
            "merge-axis",
            &format!(
                "{}{}{}{}{}<actions><action-id>va3</action-id></actions>",
                prop("uuid", "axis1-guid", logical),
                prop("int", "axis1-axis", "1"),
                prop("uuid", "axis2-guid", logical),
                prop("int", "axis2-axis", "2"),
                prop("string", "operation", "sum"),
            ),
        ),
        vjoy("va3", "axis", 3),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut engine = Engine::new(&p, &HashMap::new());
    let mut out = Recorder::default();
    let mut axis = |id: u32, v: f32, out: &mut Recorder| {
        let key = InputKey::new(DEV, InputKind::Axis, id);
        engine.process(&key, Value::Axis(v), Instant::now(), out);
    };
    axis(1, 0.5, &mut out);
    axis(2, 0.25, &mut out);
    assert_eq!(out.0, [Out::Axis(3, 0.5), Out::Axis(3, 0.75)]);
    assert!(engine.take_logical_changed());
    assert!(!engine.take_logical_changed());
    let values = engine.logical_values();
    assert_eq!(
        values.axes.into_iter().collect::<Vec<_>>(),
        [(1, 0.5), (2, 0.25)]
    );
}

/// map-to-gamepad: button 1 -> A, button 2 -> LT, axis 1 -> left Y, axis 2 -> RT, axis 3 ->
/// right X inverted, hat 1 -> d-pad, all on gamepad 1; button 3 -> B on gamepad 2.
#[test]
fn map_to_gamepad() {
    let pad = |id: &str, gamepad: &str, control: &str, inverted: bool| {
        act(
            id,
            "map-to-gamepad",
            &format!(
                "{}{}{}",
                prop("int", "gamepad-id", gamepad),
                prop("string", "control", control),
                prop("bool", "inverted", if inverted { "True" } else { "False" }),
            ),
        )
    };
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{}</inputs><settings/><library>{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        [
            input("button", 1, "Default", "r1", ""),
            input("button", 2, "Default", "r2", ""),
            input("button", 3, "Default", "r3", ""),
            input("axis", 1, "Default", "r4", ""),
            input("axis", 2, "Default", "r5", ""),
            input("axis", 3, "Default", "r6", ""),
            input("hat", 1, "Default", "r7", ""),
        ]
        .concat(),
        [
            root("r1", &["p1"]),
            root("r2", &["p2"]),
            root("r3", &["p3"]),
            root("r4", &["p4"]),
            root("r5", &["p5"]),
            root("r6", &["p6"]),
            root("r7", &["p7"]),
            pad("p1", "1", "a", false),
            pad("p2", "1", "lt", false),
            pad("p3", "2", "b", false),
            pad("p4", "1", "left-y", false),
            pad("p5", "1", "rt", false),
            pad("p6", "1", "right-x", true),
            pad("p7", "1", "dpad", false),
        ]
        .concat(),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut e = Engine::new(&p, &HashMap::new());
    assert_eq!(e.gamepads().into_iter().collect::<Vec<_>>(), [1, 2]);
    let mut out = Recorder::default();
    let mut send = |kind, id, value| {
        e.process(
            &InputKey::new(DEV, kind, id),
            value,
            Instant::now(),
            &mut out,
        );
    };
    send(InputKind::Button, 1, Value::Button(true));
    send(InputKind::Button, 1, Value::Button(false));
    send(InputKind::Button, 2, Value::Button(true));
    send(InputKind::Button, 3, Value::Button(true));
    send(InputKind::Axis, 1, Value::Axis(-0.5));
    send(InputKind::Axis, 2, Value::Axis(-1.0));
    send(InputKind::Axis, 2, Value::Axis(0.0));
    send(InputKind::Axis, 3, Value::Axis(0.25));
    send(InputKind::Hat, 1, Value::Hat(Some(9000)));
    send(InputKind::Hat, 1, Value::Hat(None));
    assert_eq!(
        out.0,
        [
            Out::Pad(1, "a", 1.0),
            Out::Pad(1, "a", 0.0),
            Out::Pad(1, "lt", 1.0),
            Out::Pad(2, "b", 1.0),
            Out::Pad(1, "left-y", -0.5),
            Out::Pad(1, "rt", 0.0),
            Out::Pad(1, "rt", 0.5),
            Out::Pad(1, "right-x", -0.25),
            Out::PadDpad(1, Some(9000)),
            Out::PadDpad(1, None),
        ]
    );
}

/// Macro gamepad steps: a button, a trigger (clamped to 0..1) and the d-pad, 50 ms apart.
#[test]
fn macro_gamepad_steps() {
    let step = |control: &str, ty: &str, value: &str| {
        format!(
            r#"<macro-action type="gamepad">{}{}{}</macro-action>"#,
            prop("int", "gamepad-id", "2"),
            prop("string", "control", control),
            prop(ty, "value", value)
        )
    };
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{}</inputs><settings/><library>{}{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        input("button", 1, "Default", "r", ""),
        root("r", &["m"]),
        macro_act(
            "m",
            "Single",
            "Press",
            &[
                step("b", "bool", "True"),
                step("lt", "float", "-0.5"),
                step("dpad", "hat_direction", "north"),
            ]
        ),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut e = Engine::new(&p, &HashMap::new());
    assert_eq!(e.gamepads().into_iter().collect::<Vec<_>>(), [2]);
    let mut out = Recorder::default();
    let t0 = Instant::now();
    let key = InputKey::new(DEV, InputKind::Button, 1);
    e.process(&key, Value::Button(true), t0, &mut out);
    e.tick(t0 + Duration::from_millis(50), &mut out);
    e.tick(t0 + Duration::from_millis(100), &mut out);
    assert_eq!(
        out.0,
        [
            Out::Pad(2, "b", 1.0),
            Out::Pad(2, "lt", 0.0),
            Out::PadDpad(2, Some(0)),
        ]
    );
}

/// A run-action step presses the named action and releases it a pulse later; steps that would
/// run the macro itself or the binding it sits in do nothing.
#[test]
fn macro_runs_named_action() {
    let step = |id: &str| {
        format!(
            r#"<macro-action type="action">{}</macro-action>"#,
            prop("string", "action-id", id)
        )
    };
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{}{}</inputs><settings/><library>{}{}{}{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        input("button", 1, "Default", "r1", ""),
        input("button", 2, "Default", "r2", ""),
        root("r1", &["v"]),
        vjoy("v", "button", 5),
        root("r2", &["m"]),
        macro_act(
            "m",
            "Single",
            "press",
            &[step("v"), step("m"), step("r2"), step("missing")]
        ),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut e = Engine::new(&p, &HashMap::new());
    let mut out = Recorder::default();
    let t0 = Instant::now();
    let key = InputKey::new(DEV, InputKind::Button, 2);
    e.process(&key, Value::Button(true), t0, &mut out);
    assert_eq!(out.0, [Out::Button(5, true)]);
    e.tick(t0 + Duration::from_millis(49), &mut out);
    assert_eq!(out.0, [Out::Button(5, true)]);
    for ms in (50..1000).step_by(10) {
        e.tick(t0 + Duration::from_millis(ms), &mut out);
    }
    e.process(
        &key,
        Value::Button(false),
        t0 + Duration::from_secs(1),
        &mut out,
    );
    assert_eq!(out.0, [Out::Button(5, true), Out::Button(5, false)]);
}

fn step_run(id: &str) -> String {
    format!(
        r#"<macro-action type="action">{}</macro-action>"#,
        prop("string", "action-id", id)
    )
}

/// Engine for buttons `inputs` (button id, root action id) and library `actions`.
fn run_engine(inputs: &[(u32, &str)], actions: &[String]) -> Engine {
    let inputs: String = inputs
        .iter()
        .map(|&(id, r)| input("button", id, "Default", r, ""))
        .collect();
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{inputs}</inputs><settings/><library>{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        actions.concat()
    );
    Engine::new(&gob_gremlin::from_str(&xml).unwrap(), &HashMap::new())
}

fn ms(t0: Instant, ms: u64) -> Instant {
    t0 + Duration::from_millis(ms)
}

/// The step runs the very node the target's own input runs: a toggle macro it starts stops
/// on a press of that input.
#[test]
fn run_action_shares_state_with_its_input() {
    let mut e = run_engine(
        &[(1, "r1"), (2, "r2")],
        &[
            root("r1", &["t"]),
            macro_act(
                "t",
                "Toggle",
                "press",
                &[step_vjoy(1, 7, true), step_vjoy(1, 7, false)],
            ),
            root("r2", &["m"]),
            macro_act("m", "Single", "press", &[step_run("t")]),
        ],
    );
    let mut out = Recorder::default();
    let t0 = Instant::now();
    let (b1, b2) = (
        InputKey::new(DEV, InputKind::Button, 1),
        InputKey::new(DEV, InputKind::Button, 2),
    );
    e.process(&b2, Value::Button(true), t0, &mut out);
    e.process(&b2, Value::Button(false), ms(t0, 5), &mut out);
    for t in (10..300).step_by(10) {
        e.tick(ms(t0, t), &mut out);
    }
    e.process(&b1, Value::Button(true), ms(t0, 300), &mut out);
    e.process(&b1, Value::Button(false), ms(t0, 305), &mut out);
    for t in (310..600).step_by(10) {
        e.tick(ms(t0, t), &mut out);
    }
    let presses = |out: &Recorder| out.0.iter().filter(|o| **o == Out::Button(7, true)).count();
    let stopped = presses(&out);
    assert!(stopped >= 2, "the toggle macro ran: {:?}", out.0);
    for t in (600..2000).step_by(10) {
        e.tick(ms(t0, t), &mut out);
    }
    assert_eq!(presses(&out), stopped, "its own input stopped it");
    assert_eq!(out.0.last(), Some(&Out::Button(7, false)));
}

/// Running the same action again before its release: the earlier press goes up first.
#[test]
fn run_action_presses_and_releases_alternate() {
    let mut e = run_engine(
        &[(1, "r1"), (2, "r2")],
        &[
            root("r1", &["v"]),
            vjoy("v", "button", 5),
            root("r2", &["m"]),
            macro_act(
                "m",
                "Single",
                "press",
                &[step_run("v"), step_pause("0"), step_run("v")],
            ),
        ],
    );
    let mut out = Recorder::default();
    let t0 = Instant::now();
    e.process(
        &InputKey::new(DEV, InputKind::Button, 2),
        Value::Button(true),
        t0,
        &mut out,
    );
    e.tick(t0, &mut out);
    assert_eq!(
        out.0,
        [
            Out::Button(5, true),
            Out::Button(5, false),
            Out::Button(5, true)
        ]
    );
    for t in (10..300).step_by(10) {
        e.tick(ms(t0, t), &mut out);
    }
    assert_eq!(out.0.len(), 4);
    assert_eq!(out.0[3], Out::Button(5, false));
}

/// Steps that would loop through another macro, and actions a button press means nothing to,
/// do nothing; the other steps still run.
#[test]
fn run_action_skips_loops_and_axis_actions() {
    let mut e = run_engine(
        &[(1, "ra"), (2, "rb"), (3, "rv"), (4, "rc")],
        &[
            root("ra", &["a"]),
            macro_act(
                "a",
                "Single",
                "press",
                &[step_run("b"), step_run("c"), step_run("v")],
            ),
            root("rb", &["b"]),
            macro_act("b", "Single", "press", &[step_run("a")]),
            root("rv", &["v"]),
            vjoy("v", "button", 5),
            root("rc", &["c"]),
            act("c", "response-curve", ""),
        ],
    );
    let mut out = Recorder::default();
    let t0 = Instant::now();
    e.process(
        &InputKey::new(DEV, InputKind::Button, 1),
        Value::Button(true),
        t0,
        &mut out,
    );
    for t in (10..1000).step_by(10) {
        e.tick(ms(t0, t), &mut out);
    }
    assert_eq!(out.0, [Out::Button(5, true), Out::Button(5, false)]);
}

/// Stopping the profile while a run-action step holds its target: released once, no timer left.
#[test]
fn run_action_released_on_stop() {
    let mut e = run_engine(
        &[(1, "r1"), (2, "r2")],
        &[
            root("r1", &["v"]),
            vjoy("v", "button", 5),
            root("r2", &["m"]),
            macro_act("m", "Single", "press", &[step_run("v")]),
        ],
    );
    let mut out = Recorder::default();
    let t0 = Instant::now();
    e.process(
        &InputKey::new(DEV, InputKind::Button, 2),
        Value::Button(true),
        t0,
        &mut out,
    );
    e.release_all(&mut out);
    assert_eq!(out.0.first(), Some(&Out::Button(5, true)));
    assert_eq!(out.0.last(), Some(&Out::Button(5, false)));
    let n = out.0.len();
    for t in (10..300).step_by(10) {
        e.tick(ms(t0, t), &mut out);
    }
    assert_eq!(out.0.len(), n);
}

#[test]
fn unknown_action_types_do_nothing() {
    let xml = format!(
        r#"<profile version="14"><inputs>{}</inputs><settings/><library>{}{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        input("button", 1, "Default", "r", ""),
        root("r", &["inv"]),
        act("inv", "test-invert", &prop("int", "button", "61")),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut engine = Engine::new(&p, &HashMap::new());
    let mut out = Recorder::default();
    let key = InputKey::new(DEV, InputKind::Button, 1);
    engine.process(&key, Value::Button(true), Instant::now(), &mut out);
    engine.process(&key, Value::Button(false), Instant::now(), &mut out);
    assert!(out.0.is_empty(), "kept in the profile, not run");
}

#[test]
fn keyboard_key_bindings_act_like_buttons() {
    // Right Ctrl: scan code 0x1D with the E0 prefix -> input id 0x11D.
    let xml = format!(
        r#"<profile version="14"><inputs><input><device-id>{}</device-id><input-type>key</input-type>
        <mode>Default</mode><input-id>285</input-id><action-configuration><root-action>r</root-action>
        <behavior>button</behavior></action-configuration></input></inputs><settings/><library>{}{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        gob_core::KEYBOARD_GUID,
        root("r", &["v"]),
        vjoy("v", "button", 7),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut engine = Engine::new(&p, &HashMap::new());
    let mut out = Recorder::default();
    let id = gob_core::key_input_id(gob_core::Key {
        scan_code: 0x1D,
        extended: true,
    });
    assert_eq!(id, 285);
    let key = InputKey::new(gob_core::KEYBOARD_GUID, InputKind::Button, id);
    engine.process(&key, Value::Button(true), Instant::now(), &mut out);
    engine.process(&key, Value::Button(false), Instant::now(), &mut out);
    assert_eq!(out.0, [Out::Button(7, true), Out::Button(7, false)]);
}

fn light(
    id: &str,
    led: u32,
    color: &str,
    mode: &str,
    on_activate: bool,
    activation: &str,
) -> String {
    act_on(
        id,
        "light-led",
        &format!(
            "{}{}{}{}{}",
            prop("uuid", "device-guid", DEV),
            prop("int", "led-id", &led.to_string()),
            prop("string", "color", color),
            prop("string", "led-mode", mode),
            prop(
                "bool",
                "on-activate",
                if on_activate { "True" } else { "False" }
            )
        ),
        activation,
    )
}

#[test]
fn light_led_on_press_release_and_activation() {
    use gob_core::LedMode;
    let xml = format!(
        r#"<profile version="14"><inputs>{}{}{}{}</inputs><settings/><library>{}</library>
        <modes><mode>Default</mode><mode>Combat</mode></modes></profile>"#,
        input("button", 1, "Default", "r1", ""),
        input("button", 2, "Default", "r2", ""),
        input("button", 3, "Default", "r3", ""),
        input("button", 3, "Combat", "r3c", ""),
        [
            root("r1", &["green", "red"]),
            light("green", 10, "#00FF00", "on", false, "press"),
            light("red", 10, "#FF0000", "slow-blink", false, "release"),
            root("r2", &["to-combat"]),
            change_mode("to-combat", "Switch", &["Combat"], "press"),
            root("r3", &["white"]),
            light("white", 11, "#FFFFFF", "on", true, "press"),
            root("r3c", &["blue"]),
            light("blue", 11, "#0000ff", "fast-blink", true, "press"),
        ]
        .concat(),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut engine = Engine::new(&p, &HashMap::new());
    let mut out = Recorder::default();
    let lit = |led, color, mode| Out::Light(DEV.into(), led, color, mode);

    engine.activate(&mut out);
    assert_eq!(out.0, [lit(11, [255, 255, 255], LedMode::On)]);
    out.0.clear();

    let b1 = InputKey::new(DEV, InputKind::Button, 1);
    engine.process(&b1, Value::Button(true), Instant::now(), &mut out);
    engine.process(&b1, Value::Button(false), Instant::now(), &mut out);
    assert_eq!(
        out.0,
        [
            lit(10, [0, 255, 0], LedMode::On),
            lit(10, [255, 0, 0], LedMode::SlowBlink)
        ]
    );
    out.0.clear();

    // On-activate actions do nothing on their input...
    let b3 = InputKey::new(DEV, InputKind::Button, 3);
    engine.process(&b3, Value::Button(true), Instant::now(), &mut out);
    assert!(out.0.is_empty());
    // ...and run again when another mode becomes active.
    let b2 = InputKey::new(DEV, InputKind::Button, 2);
    engine.process(&b2, Value::Button(true), Instant::now(), &mut out);
    assert_eq!(engine.current_mode(), "Combat");
    assert_eq!(out.0, [lit(11, [0, 0, 255], LedMode::FastBlink)]);
}

#[test]
fn light_led_follows_device_aliases() {
    let xml = format!(
        r#"<profile version="14"><inputs>{}</inputs><settings/><library>{}{}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        input("button", 1, "Default", "r", ""),
        root("r", &["l"]),
        light("l", 10, "#00FF00", "on", true, "press"),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let here = "bbbbbbbb-0000-0000-0000-000000000002";
    let aliases = HashMap::from([(DEV.to_string(), here.to_string())]);
    let mut engine = Engine::new(&p, &aliases);
    let mut out = Recorder::default();
    engine.activate(&mut out);
    assert_eq!(
        out.0,
        [Out::Light(
            here.into(),
            10,
            [0, 255, 0],
            gob_core::LedMode::On
        )]
    );
}

/// One input with one configuration per (layer, additive, root).
fn layered_input(kind: &str, id: u32, configs: &[(&str, bool, &str)]) -> String {
    let configs: String = configs
        .iter()
        .map(|(layer, additive, root)| {
            let layer = if layer.is_empty() {
                String::new()
            } else {
                format!(r#" layer="{layer}""#)
            };
            let additive = if *additive { r#" additive="true""# } else { "" };
            format!(
                "<action-configuration{layer}{additive}><root-action>{root}</root-action>\
                 <behavior>{kind}</behavior></action-configuration>"
            )
        })
        .collect();
    format!(
        "<input><device-id>{DEV}</device-id><input-type>{kind}</input-type><mode>Default</mode>\
         <input-id>{id}</input-id>{configs}</input>"
    )
}

/// M1 = button 30, M2 = button 31.
/// Button 4: base -> vJoy 1, M2 -> 2, M1 -> 3, M1+M2 undefined. Button 5: base only -> 5.
/// Button 30 (M1) also has a binding, which must not run.
/// Axis 2: base -> axis 1, M1 additive -> axis 2.
/// Axis 3: base -> axis 3, M1 -> axis 3 and axis 4.
/// Axis 6: base -> axis 1, M1 additive -> 2, M2 additive -> 3, M1+M2 additive -> 4.
/// Axis 7: base -> axis 1, M1 -> axis 4, both keep their value.
fn modifier_rig() -> (Engine, Recorder) {
    modifier_rig_with("")
}

/// [`modifier_rig`] with `attributes` added to M1.
fn modifier_rig_with(attributes: &str) -> (Engine, Recorder) {
    let inputs = [
        layered_input(
            "button",
            4,
            &[("", false, "r1"), ("M2", false, "r2"), ("M1", false, "r3")],
        ),
        layered_input("button", 5, &[("", false, "r5")]),
        layered_input("button", 30, &[("", false, "r9")]),
        layered_input("axis", 2, &[("", false, "ra1"), ("M1", true, "ra2")]),
        layered_input("axis", 3, &[("", false, "ra3"), ("M1", false, "ra34")]),
        layered_input(
            "axis",
            6,
            &[
                ("", false, "ra1"),
                ("M1", true, "ra2"),
                ("M2", true, "ra3"),
                ("M1+M2", true, "ra4"),
            ],
        ),
        layered_input("axis", 7, &[("", false, "ra1"), ("M1", false, "ra4")]).replace(
            "<action-configuration",
            r#"<action-configuration keep-value="true""#,
        ),
    ]
    .concat();
    let library = [
        root("r1", &["b1"]),
        root("r2", &["b2"]),
        root("r3", &["b3"]),
        root("r5", &["b5"]),
        root("r9", &["b9"]),
        root("ra1", &["x1"]),
        root("ra2", &["x2"]),
        root("ra3", &["x3"]),
        root("ra34", &["x3", "x4"]),
        root("ra4", &["x4"]),
        vjoy("b1", "button", 1),
        vjoy("b2", "button", 2),
        vjoy("b3", "button", 3),
        vjoy("b5", "button", 5),
        vjoy("b9", "button", 9),
        vjoy("x1", "axis", 1),
        vjoy("x2", "axis", 2),
        vjoy("x3", "axis", 3),
        vjoy("x4", "axis", 4),
    ]
    .concat();
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{inputs}</inputs><settings/><library>{library}</library>
        <modes><mode>Default</mode></modes><modifiers>
        <modifier name="M1" device-id="{DEV}" input-type="button" input-id="30" {attributes}/>
        <modifier name="M2" device-id="{DEV}" input-type="button" input-id="31"/>
        </modifiers></profile>"#
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    (Engine::new(&p, &HashMap::new()), Recorder::default())
}

fn send(engine: &mut Engine, out: &mut Recorder, kind: InputKind, id: u32, value: Value) {
    engine.process(&InputKey::new(DEV, kind, id), value, Instant::now(), out);
}

fn button(engine: &mut Engine, out: &mut Recorder, id: u32, pressed: bool) {
    send(engine, out, InputKind::Button, id, Value::Button(pressed));
}

#[test]
fn modifiers_choose_the_layer_of_a_button() {
    let (mut e, mut out) = modifier_rig();
    let tap = |e: &mut Engine, out: &mut Recorder| {
        button(e, out, 4, true);
        button(e, out, 4, false);
        std::mem::take(&mut out.0)
    };
    assert_eq!(
        tap(&mut e, &mut out),
        [Out::Button(1, true), Out::Button(1, false)]
    );
    button(&mut e, &mut out, 31, true);
    assert_eq!(
        tap(&mut e, &mut out),
        [Out::Button(2, true), Out::Button(2, false)]
    );
    button(&mut e, &mut out, 30, true);
    assert!(tap(&mut e, &mut out).is_empty(), "M1+M2 is undefined");
    button(&mut e, &mut out, 31, false);
    assert_eq!(
        tap(&mut e, &mut out),
        [Out::Button(3, true), Out::Button(3, false)]
    );
    // Inputs without layers ignore the modifiers; the modifier's own binding never runs.
    button(&mut e, &mut out, 5, true);
    button(&mut e, &mut out, 30, false);
    assert_eq!(out.0, [Out::Button(5, true)]);
}

#[test]
fn a_passed_through_modifier_runs_its_bindings_in_the_other_layers() {
    let (mut e, mut out) = modifier_rig_with(r#"pass-through="true""#);
    // M1's own base binding runs, and it still chooses M1's layer for the others.
    button(&mut e, &mut out, 30, true);
    button(&mut e, &mut out, 4, true);
    button(&mut e, &mut out, 4, false);
    button(&mut e, &mut out, 30, false);
    assert_eq!(
        std::mem::take(&mut out.0),
        [
            Out::Button(9, true),
            Out::Button(3, true),
            Out::Button(3, false),
            Out::Button(9, false)
        ]
    );
    // Its base runs with M2 held as well (it has no layers of its own), and M1 still switches
    // the others to M1+M2, which button 4 does not have.
    button(&mut e, &mut out, 31, true);
    button(&mut e, &mut out, 30, true);
    button(&mut e, &mut out, 4, true);
    button(&mut e, &mut out, 4, false);
    button(&mut e, &mut out, 30, false);
    assert_eq!(out.0, [Out::Button(9, true), Out::Button(9, false)]);
}

#[test]
fn modifiers_that_block_keep_keys_and_mouse_buttons_from_other_programs() {
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs/><settings/><library/>
        <modes><mode>Default</mode></modes><modifiers>
        <modifier name="M1" device-id="{}" input-type="key" input-id="285"/>
        <modifier name="M2" device-id="{}" input-type="button" input-id="5"/>
        <modifier name="M3" device-id="{}" input-type="button" input-id="1" pass-through="true"/>
        <modifier name="M4" device-id="{DEV}" input-type="button" input-id="3"/>
        </modifiers></profile>"#,
        gob_core::KEYBOARD_GUID,
        gob_core::MOUSE_GUID,
        gob_core::MOUSE_GUID
    );
    let e = Engine::new(&gob_gremlin::from_str(&xml).unwrap(), &HashMap::new());
    // 285 = E0 1D, right Ctrl.
    assert_eq!(e.blocked_inputs(), (vec![(0x1D, true)], vec![5]));
}

#[test]
fn a_release_goes_to_the_layer_of_its_press() {
    let (mut e, mut out) = modifier_rig();
    button(&mut e, &mut out, 30, true);
    button(&mut e, &mut out, 4, true);
    button(&mut e, &mut out, 30, false);
    button(&mut e, &mut out, 4, false);
    assert_eq!(out.0, [Out::Button(3, true), Out::Button(3, false)]);
}

#[test]
fn additive_axis_layer_and_neutral_on_leave() {
    let (mut e, mut out) = modifier_rig();
    send(&mut e, &mut out, InputKind::Axis, 2, Value::Axis(-0.5));
    assert_eq!(std::mem::take(&mut out.0), [Out::Axis(1, -0.5)]);
    button(&mut e, &mut out, 30, true);
    assert_eq!(
        std::mem::take(&mut out.0),
        [Out::Axis(2, -0.5)],
        "the additive layer joins, the base output is untouched"
    );
    send(&mut e, &mut out, InputKind::Axis, 2, Value::Axis(-0.8));
    assert_eq!(
        std::mem::take(&mut out.0),
        [Out::Axis(1, -0.8), Out::Axis(2, -0.8)]
    );
    button(&mut e, &mut out, 30, false);
    assert_eq!(
        out.0,
        [Out::Axis(2, 0.0)],
        "the additive output goes back to rest"
    );
}

#[test]
fn layers_that_keep_their_value() {
    let (mut e, mut out) = modifier_rig();
    send(&mut e, &mut out, InputKind::Axis, 7, Value::Axis(1.0));
    assert_eq!(std::mem::take(&mut out.0), [Out::Axis(1, 1.0)]);
    button(&mut e, &mut out, 30, true);
    assert_eq!(
        std::mem::take(&mut out.0),
        [Out::Axis(4, 1.0)],
        "the base output keeps its value while M1 drives its own"
    );
    send(&mut e, &mut out, InputKind::Axis, 7, Value::Axis(0.3));
    assert_eq!(std::mem::take(&mut out.0), [Out::Axis(4, 0.3)]);
    send(&mut e, &mut out, InputKind::Axis, 7, Value::Axis(0.6));
    out.0.clear();
    button(&mut e, &mut out, 30, false);
    assert_eq!(
        out.0,
        [Out::Axis(1, 0.6)],
        "the M1 output keeps 0.6, the base follows the stick again"
    );
}

#[test]
fn only_the_held_layer_adds_to_the_base() {
    let (mut e, mut out) = modifier_rig();
    let moved = |e: &mut Engine, out: &mut Recorder| {
        send(e, out, InputKind::Axis, 6, Value::Axis(0.5));
        send(e, out, InputKind::Axis, 6, Value::Axis(0.7));
        let all = std::mem::take(&mut out.0);
        all.into_iter()
            .filter(|o| matches!(o, Out::Axis(_, v) if *v == 0.7))
            .collect::<Vec<_>>()
    };
    button(&mut e, &mut out, 30, true);
    out.0.clear();
    assert_eq!(
        moved(&mut e, &mut out),
        [Out::Axis(1, 0.7), Out::Axis(2, 0.7)]
    );
    button(&mut e, &mut out, 31, true);
    assert_eq!(
        std::mem::take(&mut out.0),
        [Out::Axis(4, 0.7), Out::Axis(2, 0.0)],
        "M1 leaves, M1+M2 joins, the base stays"
    );
    assert_eq!(
        moved(&mut e, &mut out),
        [Out::Axis(1, 0.7), Out::Axis(4, 0.7)],
        "issue #45: M1 and M2 do not run with M1+M2"
    );
}

#[test]
fn an_axis_both_layers_drive_does_not_jump() {
    let (mut e, mut out) = modifier_rig();
    send(&mut e, &mut out, InputKind::Axis, 3, Value::Axis(0.6));
    assert_eq!(std::mem::take(&mut out.0), [Out::Axis(3, 0.6)]);
    button(&mut e, &mut out, 30, true);
    assert_eq!(
        std::mem::take(&mut out.0),
        [Out::Axis(3, 0.6), Out::Axis(4, 0.6)],
        "no neutral 0 on axis 3 in between"
    );
    button(&mut e, &mut out, 30, false);
    assert_eq!(out.0, [Out::Axis(3, 0.6), Out::Axis(4, 0.0)]);
}

/// Bindings of voice commands (the voice device, input type `voice`).
fn voice_input(id: u32, mode: &str, root: &str) -> String {
    format!(
        "<input><device-id>{}</device-id><input-type>voice</input-type><mode>{mode}</mode>\
         <input-id>{id}</input-id><action-configuration><root-action>{root}</root-action>\
         <behavior>button</behavior></action-configuration></input>",
        gob_core::VOICE_GUID
    )
}

fn listen(id: &str, microphone: &str) -> String {
    act(id, "voice-input", &prop("string", "microphone", microphone))
}

/// Buttons 1 and 3 listen on microphone `m1`, 2 on the default one; 4 switches to mode
/// Other (a child of Default), 5 toggles pause. Voice command 1 (held 0.2 s) presses vJoy button 3, command 2
/// (only in mode Other) button 4.
fn voice_profile() -> Engine {
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{}{}{}{}{}{}{}</inputs><settings/>
        <library>{}{}{}{}{}{}{}{}{}{}{}{}{}</library>
        <modes><mode>Default</mode><mode parent="Default">Other</mode></modes>
        <voice-commands><command id="1" hold="0.2"><phrase>lights on</phrase></command>
        <command id="2"><phrase>gear</phrase></command></voice-commands></profile>"#,
        input("button", 1, "Default", "r1", ""),
        input("button", 2, "Default", "r2", ""),
        input("button", 3, "Default", "r3", ""),
        input("button", 4, "Default", "r4", ""),
        input("button", 5, "Default", "r5", ""),
        voice_input(1, "Default", "rv1"),
        voice_input(2, "Other", "rv2"),
        root("r1", &["l1"]),
        listen("l1", "m1"),
        root("r2", &["l2"]),
        listen("l2", ""),
        root("r3", &["l3"]),
        listen("l3", "m1"),
        root("r4", &["mode"]),
        change_mode("mode", "Switch", &["Other"], "press"),
        root("r5", &["pause"]),
        act_on(
            "pause",
            "pause-resume",
            &prop("string", "operation", "Toggle"),
            "press"
        ),
        root("rv1", &["v3"]),
        vjoy("v3", "button", 3),
        root("rv2", &["v4"]) + &vjoy("v4", "button", 4),
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    Engine::new(&p, &HashMap::new())
}

#[test]
fn voice_input_listens_while_held() {
    let mut e = voice_profile();
    assert!(e.uses_voice());
    let (mut out, t0) = (Recorder::default(), Instant::now());
    let button = |n| InputKey::new(DEV, InputKind::Button, n);
    e.process(&button(1), Value::Button(true), t0, &mut out);
    e.process(&button(3), Value::Button(true), t0, &mut out);
    e.process(&button(1), Value::Button(false), t0, &mut out);
    assert_eq!(
        out.0,
        [Out::Listen("m1".into(), true)],
        "one start per microphone, held open by button 3"
    );
    e.process(&button(2), Value::Button(true), t0, &mut out);
    e.process(&button(3), Value::Button(false), t0, &mut out);
    e.process(&button(2), Value::Button(false), t0, &mut out);
    assert_eq!(
        out.0[1..],
        [
            Out::Listen("".into(), true),
            Out::Listen("m1".into(), false),
            Out::Listen("".into(), false),
        ]
    );
}

#[test]
fn listening_stops_in_another_mode_and_while_paused() {
    let mut e = voice_profile();
    let (mut out, t0) = (Recorder::default(), Instant::now());
    let button = |n| InputKey::new(DEV, InputKind::Button, n);
    e.process(&button(1), Value::Button(true), t0, &mut out);
    e.process(&button(5), Value::Button(true), t0, &mut out);
    assert!(e.is_paused());
    e.process(&button(1), Value::Button(false), t0, &mut out);
    assert_eq!(
        out.0,
        [
            Out::Listen("m1".into(), true),
            Out::Listen("m1".into(), false)
        ],
        "paused"
    );
    e.process(&button(1), Value::Button(true), t0, &mut out);
    assert_eq!(out.0.len(), 2, "no listening while paused");
    e.process(&button(5), Value::Button(true), t0, &mut out);
    e.process(&button(1), Value::Button(true), t0, &mut out);
    e.process(&button(4), Value::Button(true), t0, &mut out);
    assert_eq!(e.current_mode(), "Other");
    e.process(&button(1), Value::Button(false), t0, &mut out);
    assert_eq!(
        out.0[2..],
        [
            Out::Listen("m1".into(), true),
            Out::Listen("m1".into(), false)
        ],
        "released in another mode"
    );
}

#[test]
fn voice_commands_press_for_their_hold_time() {
    let mut e = voice_profile();
    let (mut out, t0) = (Recorder::default(), Instant::now());
    let ms = |n| t0 + Duration::from_millis(n);
    e.voice_command(1, t0, &mut out);
    assert_eq!(out.0, [Out::Button(3, true)]);
    assert_eq!(e.next_deadline(), Some(ms(200)));
    e.tick(ms(100), &mut out);
    e.voice_command(1, ms(150), &mut out);
    assert_eq!(out.0.len(), 1, "heard again while down: no second press");
    e.tick(ms(250), &mut out);
    assert_eq!(out.0.len(), 1, "the hold starts again");
    e.tick(ms(350), &mut out);
    assert_eq!(out.0, [Out::Button(3, true), Out::Button(3, false)]);
    assert_eq!(e.next_deadline(), None);
    e.voice_command(9, ms(400), &mut out);
    assert_eq!(out.0.len(), 2, "unknown commands are ignored");
}

#[test]
fn voice_commands_follow_modes_and_pause() {
    let mut e = voice_profile();
    let (mut out, t0) = (Recorder::default(), Instant::now());
    let ms = |n| t0 + Duration::from_millis(n);
    e.voice_command(2, t0, &mut out);
    e.tick(ms(200), &mut out);
    assert!(out.0.is_empty(), "command 2 is bound in mode Other only");
    let button = |n| InputKey::new(DEV, InputKind::Button, n);
    e.process(&button(4), Value::Button(true), ms(200), &mut out);
    e.voice_command(2, ms(300), &mut out);
    assert_eq!(out.0, [Out::Button(4, true)]);
    e.tick(ms(400), &mut out);
    assert_eq!(out.0[1], Out::Button(4, false), "default hold 0.1 s");
    e.process(&button(5), Value::Button(true), ms(500), &mut out);
    e.voice_command(2, ms(600), &mut out);
    e.tick(ms(800), &mut out);
    assert_eq!(out.0.len(), 2, "paused");
}

#[test]
fn a_replaced_engine_stops_listening() {
    let mut e = voice_profile();
    assert_eq!(
        e.voice_phrases(),
        [(1, "lights on".to_string()), (2, "gear".to_string())]
    );
    assert_eq!(e.voice_microphones(), ["m1", ""]);
    let (mut out, t0) = (Recorder::default(), Instant::now());
    let button = |n| InputKey::new(DEV, InputKind::Button, n);
    e.process(&button(1), Value::Button(true), t0, &mut out);
    e.process(&button(2), Value::Button(true), t0, &mut out);
    e.stop_voice(t0, &mut out);
    out.0
        .sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    assert_eq!(
        out.0,
        [
            Out::Listen("".into(), false),
            Out::Listen("".into(), true),
            Out::Listen("m1".into(), false),
            Out::Listen("m1".into(), true),
        ]
    );
    e.process(&button(1), Value::Button(false), t0, &mut out);
    assert_eq!(out.0.len(), 4, "nothing left to stop");
}

#[test]
fn a_replaced_engine_releases_its_voice_commands() {
    let mut e = voice_profile();
    let (mut out, t0) = (Recorder::default(), Instant::now());
    e.voice_command(1, t0, &mut out);
    assert_eq!(out.0, [Out::Button(3, true)]);
    e.stop_voice(t0 + Duration::from_millis(50), &mut out);
    assert_eq!(out.0, [Out::Button(3, true), Out::Button(3, false)]);
    assert_eq!(e.next_deadline(), None, "no release timer left");
    e.tick(t0 + Duration::from_millis(300), &mut out);
    assert_eq!(out.0.len(), 2, "released once");
}

#[test]
fn axis_condition_stops_relative_motion_of_the_branch_it_leaves() {
    let library = [
        root("r", &["cond"]),
        act(
            "cond",
            "condition",
            &format!(
                "{}<condition>{}<comparator>{}{}{}</comparator></condition>                 <true-actions><action-id>rel</action-id></true-actions>",
                prop("string", "logical-operator", "all"),
                prop("string", "condition-type", "current_input"),
                prop("string", "comparator-type", "range"),
                prop("float", "lower-limit", "0.5"),
                prop("float", "upper-limit", "1.0"),
            ),
        ),
        act(
            "rel",
            "map-to-vjoy",
            &format!(
                "{}{}{}{}{}",
                prop("int", "vjoy-device-id", "1"),
                prop("int", "vjoy-input-id", "3"),
                prop("input_type", "vjoy-input-type", "axis"),
                prop("axis_mode", "axis-mode", "relative"),
                prop("float", "axis-scaling", "1.0")
            ),
        ),
    ]
    .concat();
    let p = format!(
        r#"<profile version="14"><inputs>{}</inputs>
        <settings><startup-mode>Default</startup-mode></settings><library>{library}</library>
        <modes><mode>Default</mode></modes></profile>"#,
        input("axis", 1, "Default", "r", "")
    );
    let mut r = Rig::with(&p);
    r.axis_at(1, 0.8, 0);
    r.tick(100);
    assert!(
        r.take().iter().any(|o| matches!(o, Out::Axis(3, _))),
        "moves in range"
    );
    // Out of the range: the true branch is left and its axis stops.
    r.axis_at(1, 0.2, 110);
    r.tick(120);
    r.take();
    r.tick(400);
    assert!(r.take().is_empty(), "keeps moving after leaving the branch");
}

/// Saying a voice group opens it: only what is in it is listened for until a command in it is
/// heard or the group closes by itself.
#[test]
fn a_voice_group_opens_and_closes() {
    let xml = r#"<profile app="Gobloon" version="1"><inputs/><settings/><library/>
        <modes><mode>Default</mode></modes>
        <voice-commands><command id="1"><phrase>lights on</phrase></command>
        <group id="2"><phrase>radio</phrase>
            <command id="3"><phrase>attack</phrase></command></group>
        </voice-commands></profile>"#;
    let p = gob_gremlin::from_str(xml).unwrap();
    let mut e = Engine::new(&p, &HashMap::new());
    let (mut out, t0) = (Recorder::default(), Instant::now());
    let top = e.voice_phrases().to_vec();
    assert!(top.contains(&(3, "radio attack".to_string())));
    assert!(!e.take_voice_phrases_changed());
    e.voice_command(2, t0, &mut out);
    assert_eq!(e.voice_group(), Some(2));
    assert!(e.take_voice_phrases_changed());
    assert_eq!(e.voice_phrases(), [(3, "attack".to_string())]);
    // A command in it closes the group.
    e.voice_command(3, ms(t0, 500), &mut out);
    assert_eq!(e.voice_group(), None);
    assert!(e.take_voice_phrases_changed());
    assert_eq!(e.voice_phrases(), top);
    // Left open, it closes by itself.
    e.voice_command(2, ms(t0, 1000), &mut out);
    assert!(e.take_voice_phrases_changed());
    e.tick(ms(t0, 1000) + gob_engine::VOICE_GROUP_OPEN, &mut out);
    assert_eq!(e.voice_group(), None);
    assert!(e.take_voice_phrases_changed());
}

/// A pressed input shows its binding's description until another one with a description is
/// pressed; releases, axes and bindings without one leave it. The held modifiers name the layer.
#[test]
fn last_action_and_layer_for_the_overlay() {
    let labelled = |id: &str, child: &str, label: &str| {
        act(
            id,
            "root",
            &format!(
                "<actions><action-id>{child}</action-id></actions>{}",
                prop("string", "action-label", label)
            ),
        )
    };
    let inputs = [
        layered_input("button", 4, &[("", false, "r1"), ("M1", false, "r3")]),
        layered_input("button", 5, &[("", false, "r5")]),
        layered_input("button", 6, &[("", false, "r6")]),
        layered_input("axis", 2, &[("", false, "ra1")]),
    ]
    .concat();
    let library = [
        labelled("r1", "b1", "Landing gear"),
        labelled("r3", "b3", "Flaps"),
        root("r5", &["b5"]),
        labelled("r6", "b5", "None"),
        labelled("ra1", "x1", "Throttle"),
        vjoy("b1", "button", 1),
        vjoy("b3", "button", 3),
        vjoy("b5", "button", 5),
        vjoy("x1", "axis", 1),
    ]
    .concat();
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>{inputs}</inputs><settings/><library>{library}</library>
        <modes><mode>Default</mode></modes><modifiers>
        <modifier name="M1" device-id="{DEV}" input-type="button" input-id="30"/>
        </modifiers></profile>"#
    );
    let p = gob_gremlin::from_str(&xml).unwrap();
    let mut e = Engine::new(&p, &HashMap::new());
    let mut out = Recorder::default();
    assert_eq!(e.last_action(), None);
    assert!(e.current_layer().is_base());
    button(&mut e, &mut out, 4, true);
    assert_eq!(e.last_action(), Some("Landing gear"));
    button(&mut e, &mut out, 4, false);
    assert_eq!(e.last_action(), Some("Landing gear"), "a release keeps it");
    // No description, or Gremlin's "None": the last one stays.
    button(&mut e, &mut out, 5, true);
    button(&mut e, &mut out, 6, true);
    assert_eq!(e.last_action(), Some("Landing gear"));
    // Axis motion is no press.
    send(&mut e, &mut out, InputKind::Axis, 2, Value::Axis(0.5));
    assert_eq!(e.last_action(), Some("Landing gear"));
    button(&mut e, &mut out, 30, true);
    assert_eq!(e.current_layer().to_string(), "M1");
    button(&mut e, &mut out, 4, true);
    assert_eq!(e.last_action(), Some("Flaps"), "the layer's binding");
    button(&mut e, &mut out, 4, false);
    button(&mut e, &mut out, 30, false);
    assert!(e.current_layer().is_base());
}
