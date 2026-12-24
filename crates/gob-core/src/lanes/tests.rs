use super::*;
use crate::InputType;

const DEV: &str = "11111111-0000-0000-0000-000000000001";

fn vjoy(button: u32) -> Action {
    Action::new(&NewAction::MapToVjoy {
        input_type: InputType::Button,
        device: 1,
        input_id: button,
    })
}

fn button() -> (Profile, String) {
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    (p, root)
}

fn view(p: &Profile, root: &str) -> LaneView {
    classify(p, root, Shape::Button)
}

/// Lane -> the vJoy buttons its actions press.
fn buttons(p: &Profile, root: &str, lane: Lane) -> Vec<u32> {
    let v = view(p, root);
    let Some(l) = v.lane(lane) else {
        return Vec::new();
    };
    l.items
        .iter()
        .map(|(_, id)| match p.action(id).unwrap().kind() {
            crate::ActionKind::MapToVjoy { input_id, .. } => input_id,
            k => panic!("{k:?}"),
        })
        .collect()
}

fn timed(p: &Profile, root: &str) -> Option<Timed> {
    match view(p, root) {
        LaneView::Lanes { timed, .. } => timed.map(|t| t.1),
        LaneView::Custom => panic!("custom"),
    }
}

#[test]
fn press_release_and_held_lanes_follow_activation() {
    let (mut p, root) = button();
    let press = p.add_to_lane(&root, Lane::Press, vjoy(1)).unwrap();
    p.add_to_lane(&root, Lane::Release, vjoy(2)).unwrap();
    let held = p.add_to_lane(&root, Lane::Held, vjoy(3)).unwrap();
    assert_eq!(buttons(&p, &root, Lane::Press), [1]);
    assert_eq!(buttons(&p, &root, Lane::Release), [2]);
    assert_eq!(buttons(&p, &root, Lane::Held), [3]);
    assert_eq!(
        p.action(&press).unwrap().button_send().mode,
        SendMode::Pulse
    );
    assert_eq!(p.action(&held).unwrap().button_send().mode, SendMode::Hold);
    assert_eq!(timed(&p, &root), None, "no timer for plain lanes");
    let v = view(&p, &root);
    let LaneView::Lanes { lanes, .. } = &v else {
        panic!()
    };
    assert_eq!(
        lanes.iter().map(|l| l.lane).collect::<Vec<_>>(),
        Lane::BUTTON,
        "every lane, in order"
    );

    p.clear_lane(&root, Lane::Press);
    assert!(buttons(&p, &root, Lane::Press).is_empty());
    assert_eq!(buttons(&p, &root, Lane::Held), [3]);
    assert!(p.action(&press).is_none(), "removed from the library");
}

#[test]
fn timed_lanes_make_tempo_double_tap_and_pattern() {
    let (mut p, root) = button();
    p.add_to_lane(&root, Lane::Short, vjoy(1)).unwrap();
    assert_eq!(timed(&p, &root), Some(Timed::Tempo));
    p.add_to_lane(&root, Lane::Long, vjoy(2)).unwrap();
    assert_eq!(timed(&p, &root), Some(Timed::Tempo));
    assert!(
        view(&p, &root).lane(Lane::Double).is_some(),
        "a tempo still shows the double lane, empty"
    );
    p.add_to_lane(&root, Lane::Double, vjoy(3)).unwrap();
    assert_eq!(timed(&p, &root), Some(Timed::Pattern));
    assert!(
        view(&p, &root).lane(Lane::Short).is_none(),
        "single takes short"
    );
    assert_eq!(buttons(&p, &root, Lane::Single), [1]);
    assert_eq!(buttons(&p, &root, Lane::Long), [2]);
    assert_eq!(buttons(&p, &root, Lane::Double), [3]);
    p.add_to_lane(&root, Lane::Short, vjoy(4)).unwrap();
    assert_eq!(buttons(&p, &root, Lane::Single), [1, 4]);
    assert_eq!(
        p.library
            .iter()
            .filter(|a| Timed::of(&a.kind).is_some())
            .count(),
        1,
        "the old tempo is gone"
    );

    p.clear_lane(&root, Lane::Double);
    assert_eq!(timed(&p, &root), Some(Timed::Tempo));
    assert_eq!(buttons(&p, &root, Lane::Short), [1, 4]);
    assert_eq!(buttons(&p, &root, Lane::Long), [2]);
    p.clear_lane(&root, Lane::Short);
    p.clear_lane(&root, Lane::Long);
    assert_eq!(timed(&p, &root), None, "an empty timer goes");
    assert_eq!(p.library.len(), 1, "only the root is left");
}

#[test]
fn timings_carry_over_to_the_pattern() {
    let (mut p, root) = button();
    p.add_to_lane(&root, Lane::Single, vjoy(1)).unwrap();
    let (tap, _) = p.timer_of(&root).unwrap();
    p.action_mut(&tap)
        .unwrap()
        .set("threshold", "float", "0.25");
    p.add_to_lane(&root, Lane::Long, vjoy(2)).unwrap();
    let (pattern, t) = p.timer_of(&root).unwrap();
    assert_eq!(t, Timed::Pattern);
    let a = p.action(&pattern).unwrap();
    assert_eq!(a.str("double-window"), Some("0.25"));
    assert_eq!(a.str("long-threshold"), Some("0.5"));
}

#[test]
fn moving_between_lanes_fixes_activation_and_send() {
    let (mut p, root) = button();
    let id = p.add_to_lane(&root, Lane::Held, vjoy(1)).unwrap();
    let held = view(&p, &root).lane(Lane::Held).unwrap().clone();
    assert!(p.move_to_lane(&root, &held, 0, Lane::Press));
    let a = p.action(&id).unwrap();
    assert_eq!(a.activation_mode(), ActivationMode::Press);
    assert_eq!(
        a.button_send().mode,
        SendMode::Pulse,
        "follow needs a held lane"
    );
    assert_eq!(buttons(&p, &root, Lane::Press), [1]);

    let press = view(&p, &root).lane(Lane::Press).unwrap().clone();
    assert!(p.move_to_lane(&root, &press, 0, Lane::Long));
    assert_eq!(buttons(&p, &root, Lane::Long), [1]);
    assert!(buttons(&p, &root, Lane::Press).is_empty());
    assert_eq!(
        p.action(&id).unwrap().button_send().mode,
        SendMode::Pulse,
        "pulse is fine in long and stays"
    );
}

#[test]
fn trees_that_do_not_fit_are_custom() {
    let (mut p, root) = button();
    p.add_child(&root, "actions", Action::new(&NewAction::Tempo));
    p.add_child(&root, "actions", Action::new(&NewAction::Tempo));
    assert_eq!(view(&p, &root), LaneView::Custom, "two timers");

    let (mut p, root) = button();
    let t = p
        .add_child(&root, "actions", Action::new(&NewAction::Tempo))
        .unwrap();
    p.action_mut(&t)
        .unwrap()
        .set("activate-on", "string", "press");
    assert_eq!(view(&p, &root), LaneView::Custom, "tempo on press");

    let (mut p, root) = button();
    let t = p
        .add_child(&root, "actions", Action::new(&NewAction::DoubleTap))
        .unwrap();
    let other = p.bind(DEV, "button", "2", "Default");
    p.add_ref(&other, "actions", &t);
    assert_eq!(
        view(&p, &root),
        LaneView::Custom,
        "a timer shared with another input"
    );
}

#[test]
fn once_and_value_inputs_have_one_lane() {
    let mut p = Profile::default();
    let root = p.bind(DEV, "axis", "1", "Default");
    p.add_child(&root, "actions", Action::new(&NewAction::ResponseCurve));
    let v = classify(&p, &root, Shape::Value);
    let LaneView::Lanes { lanes, .. } = &v else {
        panic!()
    };
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0].lane, Lane::Value);
    assert_eq!(lanes[0].items.len(), 1);
    let v = classify(&p, &root, Shape::Once);
    assert_eq!(v.lane(Lane::Once).unwrap().items.len(), 1);
}

#[test]
fn allowed_table() {
    assert_eq!(
        allowed_send(Lane::Press, SendMode::Hold),
        Err(Why::NeedsHeld)
    );
    assert_eq!(
        allowed_send(Lane::Single, SendMode::Repeat),
        Err(Why::NeedsHeld)
    );
    assert_eq!(allowed_send(Lane::Single, SendMode::Hold), Ok(()));
    assert_eq!(allowed_send(Lane::Held, SendMode::Repeat), Ok(()));
    assert_eq!(allowed_send(Lane::Long, SendMode::Hold), Ok(()));
    assert_eq!(allowed_send(Lane::Release, SendMode::Toggle), Ok(()));
    assert_eq!(
        allowed_kind(Lane::Press, "response-curve"),
        Err(Why::ValueOnly)
    );
    assert_eq!(allowed_kind(Lane::Value, "macro"), Err(Why::ButtonOnly));
    assert_eq!(
        allowed_kind(Lane::Press, "smart-toggle"),
        Err(Why::NeedsHeld)
    );
    assert_eq!(allowed_kind(Lane::Held, "smart-toggle"), Ok(()));
    assert_eq!(allowed_kind(Lane::Press, "chain"), Err(Why::NeedsHeld));
    assert_eq!(allowed_kind(Lane::Single, "chain"), Ok(()));
    assert_eq!(allowed_kind(Lane::Held, "tempo"), Err(Why::UseLanes));
    assert_eq!(allowed_kind(Lane::Short, "map-to-keyboard"), Ok(()));
    // Every lane's default send mode is allowed in it.
    for lane in Lane::BUTTON.into_iter().chain([Lane::Once, Lane::Value]) {
        assert_eq!(allowed_send(lane, default_send(lane)), Ok(()), "{lane:?}");
    }
}

#[test]
fn clearing_an_axis_lane_removes_all_its_actions() {
    let mut p = Profile::default();
    let root = p.bind(DEV, "axis", "1", "Default");
    p.add_child(&root, "actions", Action::new(&NewAction::ResponseCurve));
    p.add_child(&root, "actions", Action::new(&NewAction::Description));
    p.clear_lane(&root, Lane::Value);
    assert!(p.action(&root).unwrap().children("actions").is_empty());
}

#[test]
fn a_tempo_on_press_fits_lanes() {
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    let note = p
        .add_child(&root, "actions", Action::new(&NewAction::Description))
        .unwrap();
    let tempo = p
        .add_child(&root, "actions", Action::new(&NewAction::Tempo))
        .unwrap();
    p.action_mut(&tempo)
        .unwrap()
        .set("activate-on", "string", "press");
    let short = p.add_child(&tempo, "short-actions", vjoy(1)).unwrap();
    let long = p.add_child(&tempo, "long-actions", vjoy(2)).unwrap();
    assert!(matches!(
        classify(&p, &root, Shape::Button),
        LaneView::Custom
    ));
    assert!(can_fit(&p, &root));
    assert!(p.fit_lanes(&root));
    let view = classify(&p, &root, Shape::Button);
    let ids = |lane| -> Vec<String> {
        view.lane(lane)
            .unwrap()
            .items
            .iter()
            .map(|(_, id)| id.clone())
            .collect()
    };
    // The description (no activation of its own) sits in While held too, before them.
    assert_eq!(ids(Lane::Held), [note.clone(), short]);
    assert_eq!(ids(Lane::Long), [long]);
    assert!(ids(Lane::Short).is_empty());
    let order = p.action(&root).unwrap().children("actions");
    assert_eq!(order[0], note, "the rest keeps its place");
    assert!(!can_fit(&p, &root), "nothing left to fit");
}

#[test]
fn a_tempo_on_press_without_long_actions_goes() {
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    let tempo = p
        .add_child(&root, "actions", Action::new(&NewAction::Tempo))
        .unwrap();
    p.action_mut(&tempo)
        .unwrap()
        .set("activate-on", "string", "press");
    p.add_child(&tempo, "short-actions", vjoy(1));
    assert!(p.fit_lanes(&root));
    assert!(p.action(&tempo).is_none(), "the empty tempo is gone");
    assert_eq!(p.action(&root).unwrap().children("actions").len(), 1);
}

#[test]
fn the_fitted_view_matches_the_rewrite_and_changes_nothing() {
    let mut p = Profile::default();
    let root = p.bind(DEV, "button", "1", "Default");
    p.add_child(&root, "actions", Action::new(&NewAction::Description));
    let tempo = p
        .add_child(&root, "actions", Action::new(&NewAction::Tempo))
        .unwrap();
    p.action_mut(&tempo)
        .unwrap()
        .set("activate-on", "string", "press");
    p.add_child(&tempo, "short-actions", vjoy(1));
    p.add_child(&tempo, "long-actions", vjoy(2));
    let before = p.clone();
    let view = fitted_view(&p, &root, Shape::Button).expect("fits");
    assert_eq!(p, before, "the profile is left alone");
    p.fit_lanes(&root);
    assert_eq!(view, classify(&p, &root, Shape::Button));
}

#[test]
fn a_shared_action_is_copied_when_its_lane_would_change_it() {
    let (mut p, root) = button();
    let shared = p.add_to_lane(&root, Lane::Held, vjoy(1)).unwrap();
    let other = p.bind(DEV, "button", "2", "Default");
    assert!(p.add_ref(&other, "actions", &shared));
    let before = p.action(&shared).unwrap().clone();
    // It fits While held as it is: still shared.
    p.fit_child_to_lane(&other, "actions", 0, Lane::Held, false);
    assert_eq!(p.action(&other).unwrap().children("actions")[0], shared);
    let held = view(&p, &other).lane(Lane::Held).unwrap().clone();
    assert!(p.move_to_lane(&other, &held, 0, Lane::Press));
    assert_eq!(buttons(&p, &other, Lane::Press), [1]);
    assert_eq!(
        buttons(&p, &root, Lane::Held),
        [1],
        "the first input keeps it"
    );
    assert_eq!(*p.action(&shared).unwrap(), before);
}
