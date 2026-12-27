//! Coordinate transforms for windows, input, and damage. Monitor arrays belong
//! to the current Wine window station and are borrowed for a single query.
use super::{INVALID_PARAMETER, report};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ratio {
    pub num: u16,
    pub den: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Monitor {
    raw: Rect,
    virt: Rect,
    flags: u32,
    // WineCX stores two ratios here. Wine 12 stores a DPI and one ratio.
    // Only the rectangles and flags participate in monitor selection.
    _dpi_fields: [u32; if cfg!(feature = "wine12") { 3 } else { 2 }],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    x: i32,
    y: i32,
}

impl Rect {
    pub(crate) fn valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }
    fn union(self, b: Self) -> Self {
        Self {
            left: self.left.min(b.left),
            top: self.top.min(b.top),
            right: self.right.max(b.right),
            bottom: self.bottom.max(b.bottom),
        }
    }
    // Compare squared gaps without square roots. Two full-range signed axes
    // can exhaust a 64-bit sum. A shared edge is a zero gap, not an overlap.
    fn rank(self, b: Self) -> i128 {
        let dx = i128::from(self.right.min(b.right)) - i128::from(self.left.max(b.left));
        let dy = i128::from(self.bottom.min(b.bottom)) - i128::from(self.top.max(b.top));
        if dx > 0 && dy > 0 {
            dx * dy
        } else {
            -dx.min(0).pow(2) - dy.min(0).pow(2)
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Scale {
    num: i64,
    den: i64,
}

impl Scale {
    pub(crate) fn dpi(from: u32, to: u32) -> Option<Self> {
        (from != 0 && to != 0).then_some(Self {
            num: i64::from(to),
            den: i64::from(from),
        })
    }
    pub(crate) fn new(from: Ratio, to: Ratio) -> Option<Self> {
        let num = i64::from(to.num) * i64::from(from.den);
        let den = i64::from(from.num) * i64::from(to.den);
        (num != 0 && den != 0).then_some(Self { num, den })
    }
    fn coord(self, value: i32) -> i32 {
        // i32 × u32 plus the signed half-denominator fits i64, including MIN.
        // Keep the entire calculation signed, including half-way rounding.
        let adjusted = i64::from(value) * self.num + i64::from(value.signum()) * (self.den / 2);
        (adjusted / self.den).clamp(i32::MIN.into(), i32::MAX.into()) as i32
    }
    pub(crate) fn rect(self, r: Rect) -> Rect {
        Rect {
            left: self.coord(r.left),
            top: self.coord(r.top),
            right: self.coord(r.right),
            bottom: self.coord(r.bottom),
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_scale_point(p: Point, from: Ratio, to: Ratio) -> Point {
    if let Some(s) = Scale::new(from, to) {
        Point {
            x: s.coord(p.x),
            y: s.coord(p.y),
        }
    } else {
        report(INVALID_PARAMETER);
        p
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_scale_rect(r: Rect, from: Ratio, to: Ratio) -> Rect {
    if let Some(s) = Scale::new(from, to) {
        s.rect(r)
    } else {
        report(INVALID_PARAMETER);
        r
    }
}

// Protocol 995 uses full-width unsigned DPI values. Truncating these to
// WineCX's 16-bit numerator would corrupt coordinates for large scale factors.
#[unsafe(no_mangle)]
extern "C" fn arc_dpi_rect(r: Rect, from: u32, to: u32) -> Rect {
    if let Some(s) = Scale::dpi(from, to) {
        s.rect(r)
    } else {
        report(INVALID_PARAMETER);
        r
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_dpi_point(p: Point, from: u32, to: u32) -> Point {
    if let Some(s) = Scale::dpi(from, to) {
        Point {
            x: s.coord(p.x),
            y: s.coord(p.y),
        }
    } else {
        report(INVALID_PARAMETER);
        p
    }
}

// Keep the display origin in the numerator until the last division. This
// preserves identity on the negative side of zero and avoids double rounding.
fn map_axis(value: i32, src0: i32, src1: i32, dst0: i32, dst1: i32) -> i32 {
    if src0 == dst0 && src1 == dst1 {
        return value;
    }
    let src = i128::from(src1) - i128::from(src0);
    let dst = i128::from(dst1) - i128::from(dst0);
    if src <= 0 || dst <= 0 {
        return value;
    }
    let num = (i128::from(value) - i128::from(src0)) * dst + i128::from(dst0) * src;
    ((num + num.signum() * (src / 2)) / src).clamp(i32::MIN.into(), i32::MAX.into()) as i32
}

#[unsafe(no_mangle)]
extern "C" fn arc_raw_to_virtual(p: Point, raw: Rect, virt: Rect) -> Point {
    Point {
        x: map_axis(p.x, raw.left, raw.right, virt.left, virt.right),
        y: map_axis(p.y, raw.top, raw.bottom, virt.top, virt.bottom),
    }
}

#[derive(Clone, Copy)]
enum Coordinates {
    Raw,
    Virtual,
}

impl Coordinates {
    fn from_raw_flag(flag: i32) -> Self {
        if flag != 0 { Self::Raw } else { Self::Virtual }
    }
}

fn visible(monitors: &[Monitor], space: Coordinates) -> impl Iterator<Item = (usize, Rect)> {
    const HIDDEN: u32 = 0x02 | 0x04; // cloned or inactive
    monitors.iter().enumerate().filter_map(move |(index, m)| {
        let r = match space {
            Coordinates::Raw => m.raw,
            Coordinates::Virtual => m.virt,
        };
        (m.flags & HIDDEN == 0 && r.valid()).then_some((index, r))
    })
}

fn choose(monitors: &[Monitor], query: Rect, space: Coordinates) -> u32 {
    // Wine resolves ties in enumeration order.
    let (mut best, mut index) = (i128::MIN, u32::MAX);
    for (i, r) in visible(monitors, space) {
        let score = query.rank(r);
        if score > best {
            (best, index) = (score, i as u32);
        }
    }
    index
}

// SAFETY: caller provides count aligned, initialized monitor_info entries in
// one allocation, immutable until f returns. A null pointer means no monitors.
unsafe fn with_monitors<T>(data: *const Monitor, count: u32, f: impl FnOnce(&[Monitor]) -> T) -> T {
    if data.is_null() || count == 0 {
        return f(&[]);
    }
    // SAFETY: Wine owns the contiguous array for this call. On this 64-bit
    // server u32::MAX * sizeof(Monitor) is below isize::MAX.
    f(unsafe { std::slice::from_raw_parts(data, count as usize) })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_monitor_for_rect(
    data: *const Monitor,
    count: u32,
    query: Rect,
    raw: i32,
) -> u32 {
    // SAFETY: window.c passes the station's pointer and its corresponding count.
    unsafe {
        with_monitors(data, count, |ms| {
            choose(ms, query, Coordinates::from_raw_flag(raw))
        })
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_monitor_bounds(data: *const Monitor, count: u32, raw: i32) -> Rect {
    // SAFETY: the station cannot replace the array during this server request.
    unsafe {
        with_monitors(data, count, |ms| {
            visible(ms, Coordinates::from_raw_flag(raw))
                .map(|(_, r)| r)
                .reduce(Rect::union)
                .unwrap_or_default()
        })
    }
}

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
