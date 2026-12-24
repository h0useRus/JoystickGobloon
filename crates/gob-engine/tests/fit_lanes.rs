//! A profile rewritten to fit the lane editor ([`gob_core::Profile::fit_lanes`]) does what it
//! did before: a tempo on press (short actions at once, held until release) against While held
//! plus a tempo on release with only the long actions.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gob_engine::{Engine, InputKey, InputKind, Output, Value};

const DEV: &str = "aaaaaaaa-0000-0000-0000-000000000001";

#[derive(Default)]
struct Recorder(Vec<(u8, bool)>);

impl Output for Recorder {
    fn axis(&mut self, _device: u32, _axis: u8, _value: f32) {}
    fn button(&mut self, _device: u32, button: u8, pressed: bool) {
        self.0.push((button, pressed));
    }
    fn hat(&mut self, _device: u32, _hat: u8, _direction: Option<u16>) {}
}

fn prop(ty: &str, name: &str, value: &str) -> String {
    format!(r#"<property type="{ty}"><name>{name}</name><value>{value}</value></property>"#)
}

fn vjoy(id: &str, button: u32) -> String {
    format!(
        r#"<action id="{id}" type="map-to-vjoy">{}{}{}{}{}</action>"#,
        prop("int", "vjoy-device-id", "1"),
        prop("int", "vjoy-input-id", &button.to_string()),
        prop("input_type", "vjoy-input-type", "button"),
        prop("bool", "button-inverted", "False"),
        prop("activation-mode", "activation-mode", "both"),
    )
}

/// Button 1: a tempo on press, short = vJoy button 1, long = vJoy button 3 (with `long`).
fn profile(long: bool) -> gob_core::Profile {
    let long = if long {
        "<long-actions><action-id>l</action-id></long-actions>"
    } else {
        "<long-actions/>"
    };
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs><input><device-id>{DEV}</device-id>
        <input-type>button</input-type><mode>Default</mode><input-id>1</input-id>
        <action-configuration><root-action>r</root-action><behavior>button</behavior>
        </action-configuration></input></inputs>
        <settings><startup-mode>Default</startup-mode></settings><library>{}{}
        <action id="t" type="tempo"><short-actions><action-id>s</action-id></short-actions>{long}{}{}{}</action>
        <action id="r" type="root"><actions><action-id>t</action-id></actions></action>
        </library><modes><mode>Default</mode></modes></profile>"#,
        vjoy("s", 1),
        vjoy("l", 3),
        prop("float", "threshold", "0.5"),
        prop("string", "activate-on", "press"),
        prop("activation-mode", "activation-mode", "disallowed"),
    );
    gob_gremlin::from_str(&xml).unwrap()
}

/// What `profile` sends at each step of presses (true/false at ms) and ticks (None at ms),
/// each step's buttons sorted.
fn run(profile: &gob_core::Profile, steps: &[(Option<bool>, u64)]) -> Vec<Vec<(u8, bool)>> {
    let mut engine = Engine::new(profile, &HashMap::new());
    let mut out = Recorder::default();
    let t0 = Instant::now();
    let key = InputKey::new(DEV, InputKind::Button, 1);
    steps
        .iter()
        .map(|&(press, ms)| {
            let now = t0 + Duration::from_millis(ms);
            match press {
                Some(p) => engine.process(&key, Value::Button(p), now, &mut out),
                None => engine.tick(now, &mut out),
            }
            let mut step = std::mem::take(&mut out.0);
            step.sort_unstable();
            step
        })
        .collect()
}

const STEPS: &[(Option<bool>, u64)] = &[
    // A short tap.
    (Some(true), 0),
    (Some(false), 100),
    (None, 1000),
    // A long press.
    (Some(true), 2000),
    (None, 2499),
    (None, 2500),
    (Some(false), 3000),
    (None, 4000),
];

#[test]
fn a_tempo_on_press_fits_lanes_and_does_the_same() {
    for long in [true, false] {
        let before = profile(long);
        let mut after = before.clone();
        assert!(after.fit_lanes("r"));
        assert_eq!(
            run(&after, STEPS),
            run(&before, STEPS),
            "long actions: {long}"
        );
    }
    assert_eq!(
        run(&profile(true), STEPS)[0],
        [(1, true)],
        "short actions start at once"
    );
}
