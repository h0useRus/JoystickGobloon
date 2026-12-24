//! Press pattern: single, double and long presses of one button timed together.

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

/// Button `input` runs a press pattern whose lanes press vJoy buttons: single = 1, double = 2,
/// long = 3; a lane left out of `lanes` stays empty. Long threshold 0.5 s, double window 0.3 s.
fn binding(input: u32, lanes: &[&str]) -> (String, String) {
    let lane = |tag: &str, id: &str| {
        if lanes.contains(&tag) {
            format!("<{tag}-actions><action-id>{id}-{input}</action-id></{tag}-actions>")
        } else {
            format!("<{tag}-actions/>")
        }
    };
    let library = format!(
        r#"{}{}{}<action id="p{input}" type="press-pattern">{}{}{}{}{}{}</action>
        <action id="r{input}" type="root"><actions><action-id>p{input}</action-id></actions></action>"#,
        vjoy(&format!("s-{input}"), 1),
        vjoy(&format!("d-{input}"), 2),
        vjoy(&format!("l-{input}"), 3),
        lane("single", "s"),
        lane("double", "d"),
        lane("long", "l"),
        prop("float", "long-threshold", "0.5"),
        prop("float", "double-window", "0.3"),
        prop("activation-mode", "activation-mode", "disallowed"),
    );
    let input = format!(
        r#"<input><device-id>{DEV}</device-id><input-type>button</input-type><mode>Default</mode>
        <input-id>{input}</input-id><action-configuration><root-action>r{input}</root-action>
        <behavior>button</behavior></action-configuration></input>"#
    );
    (input, library)
}

struct Rig {
    engine: Engine,
    out: Recorder,
    t0: Instant,
}

impl Rig {
    /// Button 1: all three lanes; 2: single + long; 3: single + double; 4: single only.
    fn new() -> Self {
        let bindings = [
            binding(1, &["single", "double", "long"]),
            binding(2, &["single", "long"]),
            binding(3, &["single", "double"]),
            binding(4, &["single"]),
        ];
        let inputs: String = bindings.iter().map(|b| b.0.as_str()).collect();
        let library: String = bindings.iter().map(|b| b.1.as_str()).collect();
        let xml = format!(
            r#"<profile app="Gobloon" version="1"><inputs>{inputs}</inputs>
            <settings><startup-mode>Default</startup-mode></settings><library>{library}</library>
            <modes><mode>Default</mode></modes></profile>"#
        );
        Self {
            engine: Engine::new(&gob_gremlin::from_str(&xml).unwrap(), &HashMap::new()),
            out: Recorder::default(),
            t0: Instant::now(),
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.t0 + Duration::from_millis(ms)
    }

    fn button(&mut self, id: u32, pressed: bool, ms: u64) {
        let now = self.at(ms);
        let key = InputKey::new(DEV, InputKind::Button, id);
        self.engine
            .process(&key, Value::Button(pressed), now, &mut self.out);
    }

    fn tick(&mut self, ms: u64) {
        let now = self.at(ms);
        self.engine.tick(now, &mut self.out);
    }

    fn take(&mut self) -> Vec<(u8, bool)> {
        std::mem::take(&mut self.out.0)
    }
}

#[test]
fn single_tap_pulses_after_the_double_window() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    r.button(1, false, 100);
    r.tick(399);
    assert!(r.take().is_empty(), "still waiting for a second press");
    r.tick(400);
    assert_eq!(r.take(), [(1, true)]);
    r.tick(1000);
    assert_eq!(r.take(), [(1, false)], "a pulse");
    assert_eq!(r.engine.next_deadline(), None, "nothing left waiting");
}

#[test]
fn double_tap_holds_the_double_lane() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    r.button(1, false, 100);
    r.button(1, true, 250);
    assert_eq!(r.take(), [(2, true)]);
    r.tick(2000);
    assert!(r.take().is_empty(), "held while the button is");
    r.button(1, false, 2100);
    assert_eq!(r.take(), [(2, false)]);
    r.tick(5000);
    assert!(r.take().is_empty(), "no single or long afterwards");
}

#[test]
fn long_press_holds_the_long_lane() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    r.tick(499);
    assert!(r.take().is_empty());
    r.tick(500);
    assert_eq!(r.take(), [(3, true)]);
    r.button(1, false, 900);
    assert_eq!(r.take(), [(3, false)]);
    r.tick(5000);
    assert!(r.take().is_empty(), "no single after a long press");
}

#[test]
fn second_press_after_the_window_is_a_new_pattern() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    r.button(1, false, 100);
    r.tick(400);
    r.button(1, true, 500);
    r.tick(500);
    assert_eq!(r.take(), [(1, true), (1, false)]);
    r.tick(1000);
    assert_eq!(r.take(), [(3, true)], "the new press is held long");
    r.button(1, false, 1100);
    assert_eq!(r.take(), [(3, false)]);
}

#[test]
fn without_a_double_lane_single_fires_on_release() {
    let mut r = Rig::new();
    r.button(2, true, 0);
    r.button(2, false, 100);
    assert_eq!(r.take(), [(1, true)], "no window to wait for");
    r.tick(200);
    assert_eq!(r.take(), [(1, false)]);
    r.button(2, true, 1000);
    r.tick(1500);
    assert_eq!(r.take(), [(3, true)]);
    r.button(2, false, 1600);
    assert_eq!(r.take(), [(3, false)]);
}

#[test]
fn without_a_long_lane_holding_waits_for_the_release() {
    let mut r = Rig::new();
    r.button(3, true, 0);
    assert_eq!(r.engine.next_deadline(), None, "no long timer");
    r.tick(3000);
    assert!(r.take().is_empty());
    r.button(3, false, 3000);
    r.tick(3300);
    assert_eq!(r.take(), [(1, true)]);
    r.tick(3900);
    assert_eq!(r.take(), [(1, false)]);
    r.button(3, true, 4000);
    r.button(3, false, 4100);
    r.button(3, true, 4200);
    r.tick(4400);
    assert_eq!(r.take(), [(2, true)]);
    r.button(3, false, 4500);
    assert_eq!(r.take(), [(2, false)]);
}

#[test]
fn single_lane_alone_pulses_on_release() {
    let mut r = Rig::new();
    r.button(4, true, 0);
    r.tick(2000);
    assert!(r.take().is_empty());
    r.button(4, false, 2000);
    assert_eq!(r.take(), [(1, true)]);
    r.tick(2100);
    assert_eq!(r.take(), [(1, false)]);
}

#[test]
fn release_all_lets_go_of_a_held_lane() {
    let mut r = Rig::new();
    r.button(1, true, 0);
    r.tick(600);
    assert_eq!(r.take(), [(3, true)]);
    r.engine.release_all(&mut r.out);
    assert!(r.take().contains(&(3, false)));
}
