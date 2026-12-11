use gob_core::{ActionKind, InputType, NewAction, Profile};

const SAMPLE: &str = include_str!("../../../tests/fixtures/sample_r14.xml");
const DEV: &str = "11111111-0000-0000-0000-000000000001";

fn sample() -> Profile {
    gob_gremlin::from_str(SAMPLE).unwrap()
}

fn reload(p: &Profile) -> Profile {
    gob_gremlin::from_str(&gob_gremlin::to_string(p)).unwrap()
}

#[test]
fn uuids_are_unique_v4() {
    let a = gob_core::new_uuid();
    let b = gob_core::new_uuid();
    assert_ne!(a, b);
    assert_eq!(a.len(), 36);
    assert_eq!(&a[14..15], "4");
}

#[test]
fn bind_and_add_actions_survive_save() {
    let mut p = sample();
    let root = p.bind(DEV, "button", "7", "Default");
    assert_eq!(
        p.bind(DEV, "button", "7", "Default"),
        root,
        "binding twice reuses the root"
    );
    let vjoy = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::MapToVjoy {
                input_type: InputType::Button,
                device: 1,
                input_id: 1,
            }),
        )
        .unwrap();
    p.action_mut(&vjoy)
        .unwrap()
        .set("vjoy-input-id", "int", "12");
    let tempo = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Tempo))
        .unwrap();
    p.add_child(
        &tempo,
        "long-actions",
        gob_core::Action::new(&NewAction::Description),
    )
    .unwrap();

    let p = reload(&p);
    let v = p.action(&vjoy).unwrap();
    assert_eq!(
        v.kind(),
        ActionKind::MapToVjoy {
            device: 1,
            input_type: InputType::Button,
            input_id: 12,
            inverted: false
        }
    );
    let names: Vec<&str> = v
        .items
        .iter()
        .filter_map(|i| match i {
            gob_core::Item::Property(p) => Some(p.name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            "vjoy-device-id",
            "vjoy-input-id",
            "vjoy-input-type",
            "button-inverted",
            "action-label",
            "activation-mode"
        ],
        "Gremlin's property order"
    );
    assert!(
        matches!(p.action(&tempo).unwrap().kind(), ActionKind::Tempo { long, .. } if long.len() == 1)
    );
    assert!(
        gob_gremlin::report(&p)
            .warnings
            .iter()
            .all(|w| !matches!(w, gob_gremlin::Warning::DanglingRef { .. }))
    );
}

#[test]
fn removing_children_collects_garbage() {
    let mut p = sample();
    let before = p.library.len();
    let root = p.bind(DEV, "button", "7", "Default");
    let tempo = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Tempo))
        .unwrap();
    p.add_child(
        &tempo,
        "short-actions",
        gob_core::Action::new(&NewAction::Description),
    )
    .unwrap();
    assert_eq!(p.library.len(), before + 3);
    p.remove_child(&root, "actions", 0);
    assert_eq!(
        p.library.len(),
        before + 1,
        "tempo and its child are gone, the root stays"
    );
    p.unbind(DEV, "button", "7", "Default");
    assert_eq!(p.library.len(), before);
}

#[test]
fn move_child_reorders() {
    let mut p = sample();
    let root = p.bind(DEV, "button", "7", "Default");
    let a = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::Description),
        )
        .unwrap();
    let b = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::ResponseCurve),
        )
        .unwrap();
    p.move_child(&root, "actions", 1, 0);
    assert_eq!(p.action(&root).unwrap().children("actions"), [b, a]);
}

#[test]
fn rename_mode_updates_every_reference() {
    let mut p = sample();
    assert!(p.rename_mode("Default", "Main"));
    assert!(!p.rename_mode("Combat", "Main"), "names stay unique");
    let p = reload(&p);
    assert_eq!(p.startup_mode().as_deref(), Some("Main"));
    assert_eq!(p.modes[1].parent.as_deref(), Some("Main"));
    assert!(p.inputs.iter().any(|b| b.mode == "Main"));
    assert!(!gob_gremlin::to_string(&p).contains(">Default<"));
}

#[test]
fn mode_parents_and_removal() {
    let mut p = sample();
    assert!(p.add_mode("Landing", Some("Combat")));
    assert!(
        !p.set_mode_parent("Default", Some("Landing")),
        "would create a cycle"
    );
    assert!(p.remove_mode("Combat"));
    assert_eq!(
        p.modes
            .iter()
            .find(|m| m.name == "Landing")
            .unwrap()
            .parent
            .as_deref(),
        Some("Default")
    );
    assert!(p.inputs.iter().all(|b| b.mode != "Combat"));
    assert!(!p.remove_mode("Unknown"));
}

#[test]
fn used_vjoy_outputs_follow_mode_inheritance() {
    let mut p = Profile::default();
    assert!(p.add_mode("A", Some("Default")));
    assert!(p.add_mode("B", Some("Default")));
    let map = |p: &mut Profile, input: &str, mode: &str, input_type, input_id| {
        let root = p.bind(DEV, "button", input, mode);
        // Nested, so the whole action tree is searched.
        let tempo = p
            .add_child(&root, "actions", gob_core::Action::new(&NewAction::Tempo))
            .unwrap();
        p.add_child(
            &tempo,
            "short-actions",
            gob_core::Action::new(&NewAction::MapToVjoy {
                input_type,
                device: 2,
                input_id,
            }),
        )
        .unwrap();
    };
    map(&mut p, "1", "A", InputType::Button, 5);
    map(&mut p, "2", "B", InputType::Axis, 3);

    let a = p.used_vjoy_outputs("A");
    assert!(a.contains(&(2, InputType::Button, 5)));
    assert!(
        !a.contains(&(2, InputType::Axis, 3)),
        "sibling modes never run together"
    );
    let all = p.used_vjoy_outputs("Default");
    assert_eq!(all.len(), 2, "child modes run on top of their parent");
}

#[test]
fn output_usage_counts_bindings_and_conflicts() {
    let mut p = Profile::default();
    assert!(p.add_mode("A", Some("Default")));
    assert!(p.add_mode("B", Some("Default")));
    let map = |p: &mut Profile, input: &str, mode: &str| {
        let root = p.bind(DEV, "button", input, mode);
        p.add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::MapToVjoy {
                input_type: InputType::Button,
                device: 1,
                input_id: 7,
            }),
        )
        .unwrap();
    };
    let out = gob_core::VirtualOutput::Vjoy {
        device: 1,
        input_type: InputType::Button,
        id: 7,
    };
    // The same input in two sibling modes: never at the same time.
    map(&mut p, "1", "A");
    map(&mut p, "1", "B");
    let all = p.output_usage(None);
    assert_eq!(all[&out].len(), 2);
    assert!(!p.uses_conflict(&all[&out]));
    assert_eq!(p.output_usage(Some("A"))[&out].len(), 1);

    // Another input in the parent mode runs together with both.
    map(&mut p, "2", "Default");
    let all = p.output_usage(None);
    assert_eq!(all[&out].len(), 3);
    assert!(p.uses_conflict(&all[&out]));
}

#[test]
fn output_usage_has_gamepad_and_logical_outputs() {
    let mut p = Profile::default();
    let id = p.add_logical_input(InputType::Button);
    let root = p.bind(DEV, "button", "1", "Default");
    for kind in [
        NewAction::MapToGamepad {
            input_type: InputType::Button,
            gamepad: 2,
            control: "rb".into(),
        },
        NewAction::MapToLogicalDevice {
            input_type: InputType::Button,
            id,
        },
    ] {
        p.add_child(&root, "actions", gob_core::Action::new(&kind))
            .unwrap();
    }
    let usage = p.output_usage(Some("Default"));
    assert!(usage.contains_key(&gob_core::VirtualOutput::Gamepad {
        gamepad: 2,
        control: "rb".into(),
    }));
    assert!(usage.contains_key(&gob_core::VirtualOutput::Logical {
        input_type: InputType::Button,
        id,
    }));
    assert!(p.used_vjoy_outputs("Default").is_empty());
}

#[test]
fn macro_steps_count_as_outputs() {
    use gob_core::{MacroStep, VirtualOutput};
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    let m = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Macro))
        .unwrap();
    assert!(!p.needs_own_format());
    let steps = [
        MacroStep::VjoyButton {
            device: 1,
            id: 4,
            pressed: true,
        },
        MacroStep::VjoyButton {
            device: 1,
            id: 4,
            pressed: false,
        },
        MacroStep::GamepadDpad {
            gamepad: 2,
            direction: None,
        },
    ];
    for (i, s) in steps.iter().enumerate() {
        p.set_macro_step(&m, i, s);
    }
    let outputs = gob_core::virtual_outputs(p.action(&m).unwrap());
    assert_eq!(
        outputs,
        [
            VirtualOutput::Vjoy {
                device: 1,
                input_type: InputType::Button,
                id: 4,
            },
            VirtualOutput::Gamepad {
                gamepad: 2,
                control: "dpad".into(),
            },
        ],
        "each output once"
    );
    assert!(
        p.used_vjoy_outputs("Default")
            .contains(&(1, InputType::Button, 4))
    );
    assert!(p.needs_own_format(), "Gremlin has no gamepad steps");
}

#[test]
fn duplicated_vjoy_output_moves_off_its_input() {
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    let map = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::MapToVjoy {
                input_type: InputType::Button,
                device: 1,
                input_id: 1,
            }),
        )
        .unwrap();
    // Button 2 is taken by another input in the same mode.
    let other = p.bind(DEV, "button", "2", "Default");
    p.add_child(
        &other,
        "actions",
        gob_core::Action::new(&NewAction::MapToVjoy {
            input_type: InputType::Button,
            device: 1,
            input_id: 2,
        }),
    )
    .unwrap();

    let copy = p.duplicate(&map).unwrap();
    p.add_ref(&root, "actions", &copy);
    p.separate_outputs(&copy);
    let out = gob_core::virtual_output(p.action(&copy).unwrap());
    assert_eq!(
        out,
        Some(gob_core::VirtualOutput::Vjoy {
            device: 1,
            input_type: InputType::Button,
            id: 3,
        })
    );
    // The original keeps its output.
    let orig = gob_core::virtual_output(p.action(&map).unwrap());
    assert!(matches!(
        orig,
        Some(gob_core::VirtualOutput::Vjoy { id: 1, .. })
    ));
}

#[test]
fn hat_button_count_keeps_shared_directions() {
    let mut p = sample();
    let root = p.bind(DEV, "hat", "1", "Default");
    let hb = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::HatButtons),
        )
        .unwrap();
    let north = p
        .add_child(&hb, "North", gob_core::Action::new(&NewAction::Description))
        .unwrap();
    p.set_hat_button_count(&hb, 8);
    let ne = p
        .add_child(
            &hb,
            "North-East",
            gob_core::Action::new(&NewAction::Description),
        )
        .unwrap();
    let p8 = reload(&p);
    let ActionKind::HatButtons { directions } = p8.action(&hb).unwrap().kind() else {
        panic!("not hat-buttons");
    };
    assert_eq!(directions.len(), 9);
    assert_eq!(directions[0].2, [north.as_str()]);
    assert_eq!(directions[1], ("North-East", Some(4500), vec![ne.as_str()]));

    p.set_hat_button_count(&hb, 4);
    let p4 = reload(&p);
    let ActionKind::HatButtons { directions } = p4.action(&hb).unwrap().kind() else {
        panic!("not hat-buttons");
    };
    let tags: Vec<&str> = directions.iter().map(|d| d.0).collect();
    assert_eq!(tags, ["North", "East", "South", "West", "Center"]);
    assert_eq!(directions[0].2, [north.as_str()]);
    assert!(
        p4.action(&ne).is_none(),
        "dropped diagonal actions are collected"
    );
}

#[test]
fn merge_axis_is_shared_by_both_axes() {
    let mut p = sample();
    let r1 = p.bind(DEV, "axis", "6", "Default");
    let r2 = p.bind(DEV, "axis", "7", "Default");
    let merge = p
        .add_child(
            &r1,
            "actions",
            gob_core::Action::new(&NewAction::MergeAxis {
                device: DEV.into(),
                axis: 6,
            }),
        )
        .unwrap();
    assert!(p.add_ref(&r2, "actions", &merge));
    p.action_mut(&merge).unwrap().set("axis2-axis", "int", "7");
    p.remove_child(&r1, "actions", 0);

    let p = reload(&p);
    assert_eq!(
        p.action(&merge).unwrap().kind(),
        ActionKind::MergeAxis {
            axis1: (DEV, 6),
            axis2: (DEV, 7),
            operation: gob_core::MergeOp::Average,
            children: Vec::new(),
        },
        "still reachable through the second axis"
    );
}

#[test]
fn link_refuses_loops_and_duplicate_copies_the_subtree() {
    let mut p = sample();
    let root = p.bind(DEV, "button", "7", "Default");
    let tempo = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Tempo))
        .unwrap();
    let desc = p
        .add_child(
            &tempo,
            "short-actions",
            gob_core::Action::new(&NewAction::Description),
        )
        .unwrap();
    assert!(
        !p.add_ref(&desc, "actions", &tempo),
        "tempo contains desc: loop"
    );
    assert!(!p.add_ref(&tempo, "long-actions", &tempo), "self");
    assert!(
        p.add_ref(&tempo, "long-actions", &desc),
        "shared inside is fine"
    );

    let before = p.library.len();
    let copy = p.duplicate(&tempo).unwrap();
    assert_ne!(copy, tempo);
    assert_eq!(
        p.library.len(),
        before + 2,
        "tempo and its one (shared) child"
    );
    let other = p.bind(DEV, "button", "8", "Default");
    assert!(p.add_ref(&other, "actions", &copy));
    let p = reload(&p);
    let copied = p.action(&copy).unwrap();
    let child = copied.child_ids()[0].to_string();
    assert_ne!(child, desc, "children are copies too");
    assert_eq!(
        copied.child_ids(),
        [child.as_str(), child.as_str()],
        "sharing kept"
    );
}

#[test]
fn conditions_are_edited_in_place() {
    use gob_core::{Comparator, Condition, ConditionSource};
    let mut p = sample();
    let root = p.bind(DEV, "hat", "1", "Default");
    let cond = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::Condition),
        )
        .unwrap();
    let hat = Condition {
        source: ConditionSource::CurrentInput,
        comparator: Comparator::Direction(vec![Some(0), None]),
    };
    let vjoy = Condition {
        source: ConditionSource::Vjoy {
            device: 2,
            input_type: InputType::Button,
            id: 7,
        },
        comparator: Comparator::Pressed(false),
    };
    p.set_condition(&cond, 0, &hat);
    p.set_condition(&cond, 1, &vjoy);
    let p2 = reload(&p);
    let ActionKind::Condition {
        all, conditions, ..
    } = p2.action(&cond).unwrap().kind()
    else {
        panic!("not a condition");
    };
    assert!(all);
    assert_eq!(conditions, [hat.clone(), vjoy.clone()]);

    p.remove_condition(&cond, 0);
    let ActionKind::Condition { conditions, .. } = reload(&p).action(&cond).unwrap().kind() else {
        panic!("not a condition");
    };
    assert_eq!(conditions, [vjoy]);
}

#[test]
fn map_to_keyboard_keys_are_replaced() {
    use gob_core::Key;
    let mut p = sample();
    let root = p.bind(DEV, "button", "9", "Default");
    let keys = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::MapToKeyboard),
        )
        .unwrap();
    let ctrl_r = Key {
        scan_code: 0x1D,
        extended: true,
    };
    let a = Key {
        scan_code: 0x1E,
        extended: false,
    };
    p.set_keys(&keys, &[ctrl_r, a]);
    p.set_keys(&keys, &[a, ctrl_r]);
    let p = reload(&p);
    assert_eq!(
        p.action(&keys).unwrap().kind(),
        ActionKind::MapToKeyboard {
            keys: vec![a, ctrl_r]
        }
    );
}

#[test]
fn chain_steps_are_added_and_removed() {
    let mut p = sample();
    let root = p.bind(DEV, "button", "10", "Default");
    let chain = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Chain))
        .unwrap();
    p.add_chain_step(&chain);
    p.add_chain_step(&chain);
    let first = p
        .add_child(
            &chain,
            "chain-0",
            gob_core::Action::new(&NewAction::Description),
        )
        .unwrap();
    let third = p
        .add_child(
            &chain,
            "chain-2",
            gob_core::Action::new(&NewAction::Description),
        )
        .unwrap();
    p.remove_chain_step(&chain, 0);
    assert!(
        p.action(&first).is_none(),
        "the removed step's actions are collected"
    );
    let p = reload(&p);
    let ActionKind::Chain { chains, .. } = p.action(&chain).unwrap().kind() else {
        panic!("not a chain");
    };
    assert_eq!(chains, [vec![], vec![third.as_str()]], "renumbered from 0");
}

#[test]
fn macro_steps_round_trip_and_keep_unknown_ones() {
    use gob_core::{MacroStep, MouseButton};
    let mut p = sample();
    let root = p.bind(DEV, "button", "11", "Default");
    let m = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Macro))
        .unwrap();
    let steps = [
        MacroStep::Key {
            scan_code: 0x1D,
            extended: true,
            pressed: true,
        },
        MacroStep::Pause(0.25),
        MacroStep::MouseButton {
            button: MouseButton::WheelUp,
            pressed: true,
        },
        MacroStep::MouseMotion { dx: -5, dy: 7 },
        MacroStep::VjoyButton {
            device: 2,
            id: 9,
            pressed: false,
        },
        MacroStep::VjoyAxis {
            device: 1,
            id: 3,
            value: -0.5,
            relative: true,
        },
        MacroStep::VjoyHat {
            device: 1,
            id: 1,
            direction: Some(13500),
        },
        MacroStep::GamepadButton {
            gamepad: 2,
            control: "lb".into(),
            pressed: true,
        },
        MacroStep::GamepadAxis {
            gamepad: 1,
            control: "rt".into(),
            value: 0.75,
        },
        MacroStep::GamepadDpad {
            gamepad: 1,
            direction: Some(27000),
        },
        MacroStep::RunAction {
            action: root.clone(),
        },
    ];
    for (i, s) in steps.iter().enumerate() {
        p.set_macro_step(&m, i, s);
    }
    // A step Joystick Gobloon cannot represent, as Gremlin would write it.
    p.action_mut(&m).unwrap().items.push(gob_core::Item::Group {
        tag: "macro-action".into(),
        attrs: vec![("type".into(), "joystick".into())],
        items: Vec::new(),
    });
    p.swap_macro_steps(&m, 0);
    p.remove_macro_step(&m, 2);
    let p = reload(&p);
    let ActionKind::Macro { steps: got, .. } = p.action(&m).unwrap().kind() else {
        panic!("not a macro");
    };
    let mut want = steps.to_vec();
    want.swap(0, 1);
    want.remove(2);
    want.push(MacroStep::Other);
    assert_eq!(got, want);
}

#[test]
fn logical_device_inputs_round_trip() {
    use gob_core::{LOGICAL_DEVICE_GUID, LogicalInput};
    let mut p = sample();
    assert_eq!(p.add_logical_input(InputType::Axis), 1);
    assert_eq!(p.add_logical_input(InputType::Button), 1);
    assert_eq!(p.add_logical_input(InputType::Button), 2);
    assert!(p.rename_logical_input(InputType::Button, 2, "Fire"));
    assert!(
        !p.rename_logical_input(InputType::Axis, 1, "Fire"),
        "labels are unique"
    );
    let root = p.bind(LOGICAL_DEVICE_GUID, "button", "1", "Default");
    p.add_child(
        &root,
        "actions",
        gob_core::Action::new(&NewAction::Description),
    );
    p.remove_logical_input(InputType::Button, 1);
    let p = reload(&p);
    assert_eq!(
        p.logical_inputs(),
        [
            LogicalInput {
                input_type: InputType::Axis,
                id: 1,
                label: "Axis 1".into()
            },
            LogicalInput {
                input_type: InputType::Button,
                id: 2,
                label: "Fire".into()
            },
        ]
    );
    assert!(
        !p.inputs.iter().any(|b| b.device_id == LOGICAL_DEVICE_GUID),
        "bindings of a removed input go too"
    );
}

#[test]
fn light_led_round_trips() {
    let mut p = sample();
    let root = p.bind(DEV, "button", "3", "Default");
    let led = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::LightLed {
                device: DEV.into(),
                led: 10,
            }),
        )
        .unwrap();
    let a = p.action_mut(&led).unwrap();
    a.set("color", "string", "#FF8000");
    a.set("led-mode", "string", "slow-blink");
    a.set("color2", "string", "#0000FF");
    a.set("led-element", "int", "2");
    a.set("color-mode", "string", "alternate");
    a.set("on-activate", "bool", "True");

    let xml = gob_gremlin::to_string(&p);
    assert!(xml.contains(r#"type="light-led""#));
    let p = reload(&p);
    let a = p.action(&led).unwrap();
    assert_eq!(
        a.kind(),
        ActionKind::LightLed {
            device: DEV,
            led: 10,
            element: 2,
            color: [0xFF, 0x80, 0x00],
            color2: [0, 0, 0xFF],
            blend: gob_core::LedBlend::Alternate,
            mode: gob_core::LedMode::SlowBlink,
            on_activate: true,
        }
    );
    assert_eq!(a.activation_mode(), gob_core::ActivationMode::Press);
    assert_eq!(gob_gremlin::to_string(&p), xml, "saved again unchanged");
    assert!(
        gob_gremlin::report(&p)
            .warnings
            .iter()
            .all(|w| !w.to_string().contains("light-led"))
    );
}

#[test]
fn map_to_gamepad_round_trips() {
    let mut p = sample();
    assert!(!p.needs_own_format());
    for (input_type, id, control) in [
        (InputType::Button, "3", "a"),
        (InputType::Axis, "1", "left-x"),
        (InputType::Hat, "1", "dpad"),
    ] {
        let kind = match input_type {
            InputType::Axis => "axis",
            InputType::Hat => "hat",
            _ => "button",
        };
        let root = p.bind(DEV, kind, id, "Default");
        let action = p
            .add_child(
                &root,
                "actions",
                gob_core::Action::new(&NewAction::MapToGamepad {
                    input_type,
                    gamepad: 1,
                    control: String::new(),
                }),
            )
            .unwrap();
        assert_eq!(
            p.action(&action).unwrap().kind(),
            ActionKind::MapToGamepad {
                gamepad: 1,
                control,
                inverted: false,
            }
        );
    }
    assert!(p.needs_own_format(), "Gremlin has no gamepads");
    let action = p
        .library
        .iter()
        .find(|a| a.kind == "map-to-gamepad")
        .unwrap()
        .id
        .clone();
    let a = p.action_mut(&action).unwrap();
    a.set("gamepad-id", "int", "2");
    a.set("control", "string", "lt");
    a.set("inverted", "bool", "True");

    let xml = gob_gremlin::to_string(&p);
    assert!(xml.contains(r#"type="map-to-gamepad""#));
    let p = reload(&p);
    assert_eq!(
        p.action(&action).unwrap().kind(),
        ActionKind::MapToGamepad {
            gamepad: 2,
            control: "lt",
            inverted: true,
        }
    );
    assert_eq!(gob_gremlin::to_string(&p), xml, "saved again unchanged");
}

#[test]
fn led_colors_and_modes_parse() {
    assert_eq!(gob_core::parse_color("#00ff7F"), Some([0, 0xFF, 0x7F]));
    assert_eq!(gob_core::parse_color("12"), None);
    assert_eq!(gob_core::format_color([0, 0xFF, 0x7F]), "#00FF7F");
    for m in gob_core::LedMode::ALL {
        assert_eq!(gob_core::LedMode::parse(m.name()), Some(m));
    }
    for b in gob_core::LedBlend::ALL {
        assert_eq!(gob_core::LedBlend::parse(b.name()), Some(b));
    }
}

#[test]
fn needed_virtual_devices_follow_the_outputs() {
    use gob_core::{VirtualDevices, VirtualJoystick};
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    for kind in [
        NewAction::MapToVjoy {
            input_type: InputType::Button,
            device: 2,
            input_id: 40,
        },
        NewAction::MapToVjoy {
            input_type: InputType::Axis,
            device: 2,
            input_id: 7,
        },
        NewAction::MapToVjoy {
            input_type: InputType::Hat,
            device: 1,
            input_id: 3,
        },
        NewAction::MapToGamepad {
            input_type: InputType::Button,
            gamepad: 3,
            control: "a".into(),
        },
    ] {
        p.add_child(&root, "actions", gob_core::Action::new(&kind))
            .unwrap();
    }
    let joystick = |id, axes: &[u8], buttons, hats| VirtualJoystick {
        id,
        axes: axes.to_vec(),
        buttons,
        hats,
        discrete_hats: false,
        name: None,
        product: None,
    };
    let needed = p.needed_virtual_devices();
    assert_eq!(
        needed,
        VirtualDevices {
            joysticks: vec![joystick(1, &[], 0, 3), joystick(2, &[7], 40, 0)],
            gamepads: vec![3],
        }
    );

    // Stored devices grow to what is needed and keep their own setup.
    let stored = VirtualDevices {
        joysticks: vec![VirtualJoystick {
            name: Some("Stick".into()),
            ..joystick(2, &[1, 2], 32, 1)
        }],
        gamepads: vec![1],
    };
    let merged = stored.merged(&needed);
    assert_eq!(
        merged.joysticks,
        [
            joystick(1, &[], 0, 3),
            VirtualJoystick {
                name: Some("Stick".into()),
                ..joystick(2, &[1, 2, 7], 40, 1)
            },
        ]
    );
    assert_eq!(merged.gamepads, [1, 3]);
}

/// A run-action step's target counts as used: removing it from its own input keeps it, loop
/// checks see it, and copies follow a target copied with them.
#[test]
fn run_action_targets_are_references() {
    use gob_core::{Action, MacroStep};
    let button = || {
        Action::new(&NewAction::MapToVjoy {
            input_type: InputType::Button,
            device: 1,
            input_id: 1,
        })
    };
    let mut p = sample();
    let r1 = p.bind(DEV, "button", "21", "Default");
    let x = p.add_child(&r1, "actions", button()).unwrap();
    let r2 = p.bind(DEV, "button", "22", "Default");
    let m = p
        .add_child(&r2, "actions", Action::new(&NewAction::Macro))
        .unwrap();
    p.set_macro_step(&m, 0, &MacroStep::RunAction { action: x.clone() });
    assert_eq!(p.action(&m).unwrap().run_targets(), [x.as_str()]);
    assert!(p.reaches(&r2, &x));
    let users = p.reaching(&x);
    assert!(users.contains(m.as_str()) && users.contains(r2.as_str()));

    p.remove_child(&r1, "actions", 0);
    assert!(p.action(&x).is_some(), "the macro still runs it");

    // A copy of the macro alone runs the same action; a copy of both runs the copied one.
    let lone = p.duplicate(&m).unwrap();
    assert_eq!(p.action(&lone).unwrap().run_targets(), [x.as_str()]);
    let r3 = p.bind(DEV, "button", "23", "Default");
    let y = p.add_child(&r3, "actions", button()).unwrap();
    let m3 = p
        .add_child(&r3, "actions", Action::new(&NewAction::Macro))
        .unwrap();
    p.set_macro_step(&m3, 0, &MacroStep::RunAction { action: y.clone() });
    let copy = p.duplicate(&r3).unwrap();
    let kids: Vec<String> = p
        .action(&copy)
        .unwrap()
        .child_ids()
        .into_iter()
        .map(String::from)
        .collect();
    let (y2, m2) = (&kids[0], &kids[1]);
    assert_ne!(*y2, y);
    assert_eq!(p.action(m2).unwrap().run_targets(), [y2.as_str()]);
}

/// Copied actions paste into another profile as new copies: the trees with their sharing,
/// in order, each paste with ids of its own.
#[test]
fn copied_actions_paste_into_another_profile() {
    let mut src = Profile::default();
    let root = src.bind(DEV, "button", "1", "Default");
    let chain = src
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Chain))
        .unwrap();
    let desc = src
        .add_child(
            &chain,
            "actions",
            gob_core::Action::new(&NewAction::Description),
        )
        .unwrap();
    assert!(src.add_ref(&chain, "actions", &desc), "shared inside");
    let speak = src
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::TextToSpeech),
        )
        .unwrap();
    let tops = vec![chain.clone(), speak.clone()];
    let clip = src.subtree(&tops);
    assert_eq!(clip.len(), 3, "chain, its one shared child, speech");
    assert_eq!(clip[0].id, chain, "tops first, in order");

    let mut dst = Profile::default();
    let target = dst.bind(DEV, "button", "2", "Default");
    for _ in 0..2 {
        for id in dst.paste(&clip, &tops) {
            assert!(dst.add_ref(&target, "actions", &id));
        }
    }
    let dst = reload(&dst);
    let pasted = dst.action(&target).unwrap().child_ids();
    assert_eq!(pasted.len(), 4);
    assert!(
        pasted.iter().all(|id| *id != chain && *id != speak),
        "new ids"
    );
    assert_ne!(pasted[0], pasted[2], "each paste its own copy");
    let copied = dst.action(pasted[0]).unwrap();
    let kids = copied.child_ids();
    assert_eq!(kids.len(), 2);
    assert_eq!(kids[0], kids[1], "sharing kept");
    assert_ne!(kids[0], desc);
    assert_eq!(dst.action(pasted[1]).unwrap().kind, "text-to-speech");
}

/// A copied macro that runs another action by a run-action step brings that action into a
/// profile that lacks it; pasted where the action exists, it runs the very same one.
#[test]
fn pasted_run_action_targets_come_along_where_missing() {
    let prop = |ty: &str, name: &str, value: &str| {
        format!(r#"<property type="{ty}"><name>{name}</name><value>{value}</value></property>"#)
    };
    let xml = format!(
        r#"<profile app="Gobloon" version="1"><inputs>
        <input><device-id>{DEV}</device-id><input-type>button</input-type><mode>Default</mode>
        <input-id>1</input-id><action-configuration><root-action>r1</root-action>
        <behavior>button</behavior></action-configuration></input>
        <input><device-id>{DEV}</device-id><input-type>button</input-type><mode>Default</mode>
        <input-id>2</input-id><action-configuration><root-action>r2</root-action>
        <behavior>button</behavior></action-configuration></input></inputs>
        <settings/><library>
        <action id="target" type="description">{}</action>
        <action id="r1" type="root"><actions><action-id>target</action-id></actions></action>
        <action id="mac" type="macro">{}<macro-action type="action">{}</macro-action></action>
        <action id="r2" type="root"><actions><action-id>mac</action-id></actions></action>
        </library><modes><mode>Default</mode></modes></profile>"#,
        prop("string", "description", "the target"),
        prop("string", "repeat-mode", "single"),
        prop("string", "action-id", "target"),
    );
    let src = gob_gremlin::from_str(&xml).unwrap();
    let tops = vec!["mac".to_string()];
    let clip = src.subtree(&tops);
    assert_eq!(clip.len(), 2, "the macro and the action it runs");

    // Another profile: the target comes along under a new id, and the macro runs it.
    let mut dst = Profile::default();
    let root = dst.bind(DEV, "button", "5", "Default");
    let pasted = dst.paste(&clip, &tops);
    assert!(dst.add_ref(&root, "actions", &pasted[0]));
    let dst = reload(&dst);
    let mac = dst.action(&pasted[0]).unwrap();
    let runs: Vec<&str> = mac.run_targets();
    assert_eq!(runs.len(), 1);
    assert_ne!(runs[0], "target");
    assert_eq!(
        dst.action(runs[0]).unwrap().kind,
        "description",
        "kept: run by the macro"
    );

    // The same profile: the macro is copied, the target is not.
    let mut same = src.clone();
    let before = same.library.len();
    let copy = same.paste(&clip, &tops);
    assert_eq!(same.library.len(), before + 1);
    let runs: Vec<&str> = same.action(&copy[0]).unwrap().run_targets();
    assert_eq!(runs, ["target"]);
}

#[test]
fn logical_device_macro_steps_round_trip() {
    use gob_core::{ActionKind, MacroStep, VirtualOutput};
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    let m = p
        .add_child(&root, "actions", gob_core::Action::new(&NewAction::Macro))
        .unwrap();
    let steps = [
        MacroStep::LogicalButton {
            id: 2,
            pressed: true,
        },
        MacroStep::LogicalAxis {
            id: 3,
            value: 0.25,
            relative: true,
        },
        MacroStep::LogicalHat {
            id: 1,
            direction: Some(9000),
        },
    ];
    for (i, s) in steps.iter().enumerate() {
        p.set_macro_step(&m, i, s);
    }
    let xml = gob_gremlin::to_string(&p);
    assert!(xml.contains(r#"<macro-action type="logical-device">"#));
    let back = gob_gremlin::from_str(&xml).unwrap();
    let ActionKind::Macro { steps: read, .. } = back.action(&m).unwrap().kind() else {
        panic!("not a macro");
    };
    assert_eq!(read, steps);
    assert!(
        gob_core::virtual_outputs(back.action(&m).unwrap()).contains(&VirtualOutput::Logical {
            input_type: InputType::Axis,
            id: 3,
        })
    );
}

#[test]
fn press_pattern_round_trips() {
    let mut p = sample();
    assert!(!p.needs_own_format());
    let root = p.bind(DEV, "button", "4", "Default");
    let pattern = p
        .add_child(
            &root,
            "actions",
            gob_core::Action::new(&NewAction::PressPattern),
        )
        .unwrap();
    let mut lanes = Vec::new();
    for group in ["single-actions", "double-actions", "long-actions"] {
        lanes.push(
            p.add_child(
                &pattern,
                group,
                gob_core::Action::new(&NewAction::Description),
            )
            .unwrap(),
        );
    }
    p.action_mut(&pattern)
        .unwrap()
        .set("double-window", "float", "0.25");
    assert!(p.needs_own_format(), "Gremlin has no press patterns");

    let xml = gob_gremlin::to_string(&p);
    assert!(xml.contains(r#"type="press-pattern""#), "{xml}");
    let back = reload(&p);
    assert_eq!(
        back.action(&pattern).unwrap().kind(),
        ActionKind::PressPattern {
            single: vec![lanes[0].as_str()],
            double: vec![lanes[1].as_str()],
            long: vec![lanes[2].as_str()],
            long_threshold: 0.5,
            double_window: 0.25,
        }
    );
    assert_eq!(gob_gremlin::to_string(&back), xml, "saved again unchanged");
}

#[test]
fn mode_colors_round_trip() {
    let mut p = sample();
    assert!(!p.needs_own_format());
    assert!(p.set_mode_color("Combat", Some([0x5A, 0xA9, 0xFF])));
    assert!(!p.set_mode_color("Nowhere", Some([0, 0, 0])));
    assert!(p.needs_own_format(), "Gremlin has no mode colours");

    let xml = gob_gremlin::to_string(&p);
    assert!(xml.contains(r##"color="#5AA9FF""##), "{xml}");
    let back = reload(&p);
    let combat = back.modes.iter().find(|m| m.name == "Combat").unwrap();
    assert_eq!(combat.color, Some([0x5A, 0xA9, 0xFF]));
    assert_eq!(combat.parent.as_deref(), Some("Default"));
    assert_eq!(gob_gremlin::to_string(&back), xml, "saved again unchanged");

    let mut p = back;
    assert!(p.set_mode_color("Combat", None));
    assert!(!gob_gremlin::to_string(&p).contains("color="));
}
