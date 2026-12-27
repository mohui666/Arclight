//! Select one macOS display mode per Wine-visible mode, in caller-owned storage.
//! The tie breaker is directional. Process each group in CoreGraphics order.
#![cfg_attr(
    all(
        target_os = "macos",
        target_arch = "x86_64",
        panic = "abort",
        not(test)
    ),
    no_std
)]
use core::cmp::Reverse;

#[cfg(all(
    target_os = "macos",
    target_arch = "x86_64",
    panic = "abort",
    not(test)
))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    unsafe extern "C" {
        fn abort() -> !;
    }
    // SAFETY: the driver must never unwind into CoreGraphics.
    unsafe { abort() }
}

const ORIGINAL: u32 = 1;
const SUPPORTED: u32 = 2;
const DESKTOP: u32 = 4;

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
struct Mode {
    width: u32,
    height: u32,
    pixels_w: u32,
    pixels_h: u32,
    encoding: u32,
    flags: u32,
    bpp: u32,
    traits: u32,
    refresh: f64,
    ordinal: u32,
    reserved: u32,
}
const _: () = assert!(size_of::<Mode>() == 48 && core::mem::offset_of!(Mode, refresh) == 32);

#[derive(Clone, Copy)]
struct Policy {
    retina: bool,
    include_unsupported: bool,
}

impl Mode {
    fn has(&self, flag: u32) -> bool {
        self.traits & flag != 0
    }

    fn group(&self, policy: Policy) -> (u64, u64, u32, u32, u64) {
        let scale = if policy.retina && self.has(ORIGINAL) {
            2
        } else {
            1
        };
        let hz = if self.refresh == 0.0 {
            0
        } else {
            self.refresh.to_bits()
        };
        (
            u64::from(self.width) * scale,
            u64::from(self.height) * scale,
            self.encoding,
            self.flags,
            hz,
        )
    }

    fn unscaled(&self) -> bool {
        self.width == self.pixels_w && self.height == self.pixels_h
    }

    fn replaces(&self, old: Option<&Self>, policy: Policy) -> bool {
        if self.has(ORIGINAL) {
            return true;
        }
        if self.bpp == 30 || (!policy.include_unsupported && !self.has(SUPPORTED)) {
            return false;
        }
        let Some(old) = old else { return true };
        if old.has(ORIGINAL) || (!self.has(SUPPORTED) && old.has(SUPPORTED)) {
            return false;
        }
        if self.has(DESKTOP) && !old.has(DESKTOP) {
            return true;
        }
        if self.unscaled() != old.unscaled() {
            return self.unscaled();
        }
        self.pixels_w < old.pixels_w && self.pixels_h < old.pixels_h
    }
}

fn select(rows: &mut [Mode], policy: Policy) -> usize {
    rows.sort_unstable_by_key(|mode| (mode.group(policy), mode.ordinal));
    let (mut read, mut written) = (0, 0);
    while read < rows.len() {
        let key = rows[read].group(policy);
        let mut best = None;
        while read < rows.len() && rows[read].group(policy) == key {
            let mode = rows[read];
            if mode.replaces(best.as_ref(), policy) {
                best = Some(mode);
            }
            read += 1;
        }
        if let Some(mode) = best {
            rows[written] = mode;
            written += 1;
        }
    }

    // Original point sizes (not Retina-scaled logical sizes) determine list order.
    rows[..written].sort_unstable_by(|a, b| {
        (Reverse(a.bpp), a.width, a.height)
            .cmp(&(Reverse(b.bpp), b.width, b.height))
            .then_with(|| b.refresh.total_cmp(&a.refresh))
            .then_with(|| a.ordinal.cmp(&b.ordinal))
    });
    written
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_mac_select(rows: *mut Mode, len: usize, allow: i32, retina: i32) -> usize {
    if rows.is_null() || len == 0 || len > isize::MAX as usize / size_of::<Mode>() {
        return 0;
    }
    // SAFETY: the driver passes an exclusively owned, initialized calloc array.
    let values = unsafe { core::slice::from_raw_parts_mut(rows, len) };
    select(
        values,
        Policy {
            include_unsupported: allow != 0,
            retina: retina != 0,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(ordinal: u32) -> Mode {
        Mode {
            width: 1440,
            height: 900,
            pixels_w: 2880,
            pixels_h: 1800,
            encoding: 1,
            bpp: 32,
            traits: SUPPORTED,
            refresh: 60.,
            ordinal,
            ..Mode::default()
        }
    }

    fn ids(mut modes: Vec<Mode>, allow: bool, retina: bool) -> Vec<u32> {
        let count = select(
            &mut modes,
            Policy {
                include_unsupported: allow,
                retina,
            },
        );
        modes[..count].iter().map(|m| m.ordinal).collect()
    }

    #[test]
    fn original_wins_only_its_visible_group() {
        let original = Mode {
            traits: ORIGINAL,
            ..base(5)
        };
        let same_pixels = Mode {
            width: 2880,
            height: 1800,
            ..base(8)
        };
        let modes = vec![original, same_pixels, base(1), base(6)];
        assert_eq!(ids(modes.clone(), false, true), [1, 5]);
        assert_eq!(ids(modes, false, false), [5, 8]);
    }

    #[test]
    fn allow_preserves_thirty_bit_exception() {
        let modes = vec![
            Mode {
                traits: 0,
                ..base(2)
            },
            Mode {
                bpp: 30,
                encoding: 2,
                ..base(3)
            },
            Mode {
                bpp: 30,
                encoding: 2,
                traits: ORIGINAL,
                ..base(4)
            },
        ];
        assert_eq!(ids(modes.clone(), false, false), [4]);
        assert_eq!(ids(modes[..2].to_vec(), true, true), [2]);
        assert_eq!(ids(vec![], true, true), []);
    }

    #[test]
    fn compare_both_axes_and_keep_driver_order_for_directional_ties() {
        let desktop = Mode {
            traits: DESKTOP | SUPPORTED,
            ..base(2)
        };
        let unscaled = Mode {
            pixels_w: 1440,
            pixels_h: 900,
            ..base(1)
        };
        assert_eq!(ids(vec![desktop, unscaled], false, false), [2]);
        assert_eq!(
            ids(
                vec![
                    desktop,
                    Mode {
                        ordinal: 3,
                        ..unscaled
                    }
                ],
                false,
                false
            ),
            [3]
        );
        assert_eq!(
            ids(
                vec![
                    base(1),
                    Mode {
                        pixels_w: 2800,
                        ..base(2)
                    }
                ],
                true,
                false
            ),
            [1]
        );
        assert_eq!(
            ids(
                vec![
                    base(1),
                    Mode {
                        pixels_w: 2800,
                        pixels_h: 1600,
                        ..base(2)
                    }
                ],
                true,
                false
            ),
            [2]
        );
        assert_eq!(
            ids(
                vec![
                    base(1),
                    Mode {
                        traits: DESKTOP,
                        ordinal: 2,
                        ..unscaled
                    }
                ],
                true,
                false
            ),
            [1]
        );
    }

    #[test]
    fn equal_depth_encodings_flags_and_fractional_hz_stay_distinct() {
        let modes = vec![
            Mode {
                refresh: 59.94,
                ..base(0)
            },
            base(1),
            Mode {
                flags: 1,
                ..base(2)
            },
            Mode {
                bpp: 64,
                encoding: 4,
                ..base(3)
            },
            Mode {
                bpp: 64,
                encoding: 5,
                ..base(4)
            },
            Mode {
                refresh: 0.,
                ..base(5)
            },
            Mode {
                refresh: -0.,
                ..base(6)
            },
            Mode {
                refresh: 120.,
                width: 2000,
                ..base(7)
            },
        ];
        assert_eq!(ids(modes, true, false), [3, 4, 1, 2, 0, 5, 7]);
    }
}
