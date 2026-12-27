use super::*;
#[test]
fn signed_axis_preserves_every_value() {
    for value in i16::MIN..=i16::MAX {
        assert_eq!(
            arc_pad_axis(u32::from(value as u16), 16, -32768, 32767, -32768, 32767),
            i32::from(value)
        );
    }
    for (value, result) in [(0u32, 0), (0x0800, -32768), (0x07ff, 32767)] {
        let out = arc_pad_axis(value, 12, -2048, 2047, -32768, 32767);
        if value == 0 {
            assert!(out.abs() <= 8);
        } else {
            assert_eq!(out, result);
        }
    }
    for (bits, min, max) in [(0, 0, 255), (33, 0, 32), (16, 100, 100), (16, 4, 2)] {
        assert_eq!(arc_pad_axis(2, bits, min, max, 0, 255), 0);
    }
    assert_eq!(arc_pad_axis(512, 10, 0, 1023, 0, 255), 128);
    assert_eq!(
        arc_pad_axis(0x80000000, 32, i32::MIN, i32::MAX, -32768, 32767),
        -32768
    );
}

#[test]
fn stick_diagonal_changes_release_first() {
    let mut previous = Pad::default();
    let mut now = Pad {
        lx: -20001,
        ly: 32000,
        ..Pad::default()
    };
    assert_eq!(transition(&now, &mut previous), Some((0x5824, DOWN)));
    now.lx = 20111;
    assert_eq!(transition(&now, &mut previous), Some((0x5824, UP)));
    assert_eq!(transition(&now, &mut previous), Some((0x5825, DOWN)));
    now.lx = 20000;
    now.ly = 0;
    assert_eq!(transition(&now, &mut previous), Some((0x5825, UP)));
    assert_eq!(transition(&now, &mut previous), None);
}

#[test]
fn simultaneous_buttons_and_triggers_are_drained_in_order() {
    let mut previous = Pad::default();
    let buttons = arc_pad_buttons(&[1, 6, 7, 0, 0, 0, 0, 0, 0, 0, 0], 3, 1, 2);
    let now = Pad {
        buttons,
        left: 31,
        right: 30,
        rx: 32767,
        ..Pad::default()
    };
    let mut key = Stroke::default();
    for expected in [0x5810, 0x5813, 0x5815, 0x5804, 0x5800, 0x5806, 0x5832] {
        assert_eq!(arc_pad_key(2, &now, &mut previous, Some(&mut key)), 0);
        assert_eq!((key.user, key.flags, key.key), (2, DOWN, expected));
    }
    assert_eq!(arc_pad_key(2, &now, &mut previous, Some(&mut key)), EMPTY);
    assert_eq!(
        arc_pad_key(4, &now, &mut previous, Some(&mut key)),
        BAD_ARGS
    );
    assert_eq!(arc_pad_key(1, &now, &mut previous, None), BAD_ARGS);
}

#[test]
fn packets_change_on_input_and_wrap_around_disconnected_zero() {
    let mut state = State::default();
    let mut input = State::default();
    arc_pad_publish(&mut state, Some(&input));
    assert_eq!(state.packet, 1);
    arc_pad_publish(&mut state, Some(&input));
    assert_eq!(state.packet, 1);
    input.pad.buttons = GUIDE;
    arc_pad_publish(&mut state, Some(&input));
    assert_eq!(state.packet, 2);
    state.packet = u32::MAX;
    arc_pad_publish(&mut state, Some(&State::default()));
    assert_eq!(state.packet, 1);
    arc_pad_publish(&mut state, None);
    assert_eq!(state, State::default());
}

#[test]
fn disabled_rumble_retains_new_request() {
    let mut requested = Motors::default();
    let low = Motors {
        left: 1000,
        right: 200,
    };
    assert_eq!(arc_pad_rumble(&mut requested, &low, 1), 1);
    assert_eq!(arc_pad_rumble(&mut requested, &low, 1), 0);
    let high = Motors {
        left: 3000,
        right: 200,
    };
    assert_eq!(arc_pad_rumble(&mut requested, &high, 0), 0);
    assert_eq!(requested, high);
}
