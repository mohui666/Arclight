//! Rust input translation shared by Wine's XInput 1.1–1.4 and UAP DLLs.
//! Based on dlls/xinput1_3/main.c (Andrew Fenn, Aric Stewart and Rémi
//! Bernon for CodeWeavers). See engine/NOTICE. No allocator or Rust CRT.
#![no_std]
use core::cmp::Ordering;

const GUIDE: u16 = 0x0400;
const DOWN: u16 = 1;
const UP: u16 = 2;
const BAD_ARGS: u32 = 160;
const EMPTY: u32 = 4306;
const KEY_BUTTONS: [(u16, u16); 14] = [
    (0x0001, 0x5810),
    (0x0002, 0x5811),
    (0x0004, 0x5812),
    (0x0008, 0x5813),
    (0x0010, 0x5814),
    (0x0020, 0x5815),
    (0x0040, 0x5816),
    (0x0080, 0x5817),
    (0x0100, 0x5805),
    (0x0200, 0x5804),
    (0x1000, 0x5800),
    (0x2000, 0x5801),
    (0x4000, 0x5802),
    (0x8000, 0x5803),
];

#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Pad {
    buttons: u16,
    left: u8,
    right: u8,
    lx: i16,
    ly: i16,
    rx: i16,
    ry: i16,
}
#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    packet: u32,
    pad: Pad,
}
#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Stroke {
    key: u16,
    unicode: u16,
    flags: u16,
    user: u8,
    hid: u8,
}
#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Motors {
    left: u16,
    right: u16,
}

const _: () = assert!(
    size_of::<Pad>() == 12
        && size_of::<State>() == 16
        && size_of::<Stroke>() == 8
        && size_of::<Motors>() == 4
);

/// Normalize a logical HID axis, including signed 8/12/16/32-bit reports.
/// Widen the subtraction before scaling. Broken or inverted ranges are neutral.
#[unsafe(no_mangle)]
extern "C" fn arc_pad_axis(raw: u32, bits: u32, min: i32, max: i32, low: i32, high: i32) -> i32 {
    if !(1..=32).contains(&bits) || min >= max || low >= high || low < -32768 || high > 32767 {
        return 0;
    }
    let shift = 32 - bits;
    let value = if min < 0 {
        i64::from(((raw << shift) as i32) >> shift)
    } else {
        i64::from(raw)
    };
    let base = i64::from(min);
    let span = i64::from(max) - base;
    if value < base || value > i64::from(max) {
        return 0;
    }
    let numerator = (value - base) * i64::from(high - low) + span / 2;
    let scaled = numerator.checked_div(span).unwrap_or_default();
    low + scaled as i32
}

#[unsafe(no_mangle)]
extern "C" fn arc_pad_buttons(buttons: &[u16; 11], count: u32, guide: u32, hat: u32) -> u16 {
    let mut mask = if guide != 0 { GUIDE } else { 0 };
    for &b in buttons.iter().take(count as usize) {
        mask |= match b {
            1..=4 => 0x1000 << (b - 1),
            5 => 0x100,
            6 => 0x200,
            7 => 0x20,
            8 => 0x10,
            9 => 0x40,
            10 => 0x80,
            _ => 0,
        };
    }
    mask | match hat {
        1 => 1,
        2 => 9,
        3 => 8,
        4 => 10,
        5 => 2,
        6 => 6,
        7 => 4,
        8 => 5,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_pad_publish(state: &mut State, incoming: Option<&State>) {
    match incoming {
        None => *state = State::default(),
        Some(next) if state.packet == 0 || next.pad != state.pad => {
            state.pad = next.pad;
            state.packet = state.packet.wrapping_add(1).max(1);
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_pad_rumble(requested: &mut Motors, next: &Motors, enabled: i32) -> i32 {
    let changed = *requested != *next;
    *requested = *next;
    i32::from(changed && enabled != 0)
}

fn direction(x: i16, y: i16, base: u16) -> Option<u16> {
    use Ordering::*;
    let axis = |v: i16| v.cmp(&v.clamp(-20000, 20000));
    let offset = match (axis(x), axis(y)) {
        (Equal, Equal) => return None,
        (Equal, Greater) => 0,
        (Equal, Less) => 1,
        (Greater, Equal) => 2,
        (Less, Equal) => 3,
        (Less, Greater) => 4,
        (Greater, Greater) => 5,
        (Greater, Less) => 6,
        (Less, Less) => 7,
    };
    Some(base + offset)
}

fn stick(x: i16, y: i16, prev_x: &mut i16, prev_y: &mut i16, base: u16) -> Option<(u16, u16)> {
    let before = direction(*prev_x, *prev_y, base);
    let after = direction(x, y, base);
    if before != after
        && let Some(key) = before
    {
        // Release the previous direction first. A second read reports the
        // new direction, even if the HID sample itself hasn't changed.
        *prev_x = 0;
        *prev_y = 0;
        return Some((key, UP));
    }
    *prev_x = x;
    *prev_y = y;
    if before == after {
        None
    } else {
        after.map(|key| (key, DOWN))
    }
}

fn transition(now: &Pad, last: &mut Pad) -> Option<(u16, u16)> {
    let changes = now.buttons ^ last.buttons;
    for (mask, key) in KEY_BUTTONS {
        if changes & mask != 0 {
            last.buttons ^= mask;
            return Some((key, if now.buttons & mask != 0 { DOWN } else { UP }));
        }
    }
    for (value, prior, key) in [
        (now.left, &mut last.left, 0x5806),
        (now.right, &mut last.right, 0x5807),
    ] {
        if (value > 30) != (*prior > 30) {
            *prior = value;
            return Some((key, if value > 30 { DOWN } else { UP }));
        }
    }
    stick(now.lx, now.ly, &mut last.lx, &mut last.ly, 0x5820)
        .or_else(|| stick(now.rx, now.ry, &mut last.rx, &mut last.ry, 0x5830))
}

#[unsafe(no_mangle)]
extern "C" fn arc_pad_key(user: u32, now: &Pad, last: &mut Pad, out: Option<&mut Stroke>) -> u32 {
    let Some(out) = out else {
        return BAD_ARGS;
    };
    if user >= 4 {
        return BAD_ARGS;
    }
    if let Some((key, flags)) = transition(now, last) {
        *out = Stroke {
            key,
            unicode: 0,
            flags,
            user: user as u8,
            hid: 0,
        };
        return 0;
    }
    EMPTY
}

#[cfg(test)]
mod tests;
