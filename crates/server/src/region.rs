//! Window damage and clipping. A linear sweep visits changes in active bands,
//! then merges their ordered X edges. No per-pixel storage or coordinate grid.
use super::{
    INVALID_PARAMETER, NO_MEMORY,
    display::{Ratio, Rect, Scale},
    owned, report,
};
use std::{mem::size_of, ptr};

#[derive(Default, Debug, Eq, PartialEq)]
pub(crate) struct Region {
    rects: Vec<Rect>,
    bounds: Rect,
}

#[derive(Clone, Copy)]
enum Op {
    And,
    Or,
    Diff,
    Xor,
}
#[derive(Default)]
struct Coverage {
    in_a: bool,
    in_b: bool,
}
impl Coverage {
    fn selected(&self, op: Op) -> bool {
        match op {
            Op::And => self.in_a && self.in_b,
            Op::Or => self.in_a || self.in_b,
            Op::Diff => self.in_a && !self.in_b,
            Op::Xor => self.in_a ^ self.in_b,
        }
    }
}
impl Rect {
    fn overlaps(self, b: Self) -> bool {
        self.right > b.left && self.left < b.right && self.top < b.bottom && self.bottom > b.top
    }
    fn offset(&mut self, x: i32, y: i32) {
        self.left = self.left.wrapping_add(x);
        self.right = self.right.wrapping_add(x);
        self.top = self.top.wrapping_add(y);
        self.bottom = self.bottom.wrapping_add(y);
    }
    fn mirror(&mut self, width: i32) {
        (self.left, self.right) = (
            width.wrapping_sub(self.right),
            width.wrapping_sub(self.left),
        );
    }
}

struct Bands<'a> {
    rest: &'a [Rect],
    band: &'a [Rect],
}
impl<'a> Bands<'a> {
    fn new(rest: &'a [Rect]) -> Self {
        Self { rest, band: &[] }
    }
    fn at(&mut self, y: i32) -> Option<i32> {
        if let Some(r) = self.band.first()
            && r.bottom > y
        {
            return Some(r.bottom);
        }
        self.band = &[];
        while let Some(r) = self.rest.first() {
            if r.top > y {
                return Some(r.top);
            }
            let n = self.rest.iter().take_while(|q| q.top == r.top).count();
            (self.band, self.rest) = self.rest.split_at(n);
            if r.bottom > y {
                return Some(r.bottom);
            }
            self.band = &[];
        }
        None
    }
}

fn scanline(
    out: &mut Vec<Rect>,
    a: &[Rect],
    b: &[Rect],
    top: i32,
    bottom: i32,
    op: Op,
) -> Result<(), u32> {
    let edges = |r: &Rect| [r.left, r.right];
    let mut x = a.iter().flat_map(edges).peekable();
    let mut y = b.iter().flat_map(edges).peekable();
    let mut inside = Coverage::default();
    let mut left = 0;
    while let Some(p) = x.peek().into_iter().chain(y.peek()).min().copied() {
        let before = inside.selected(op);
        while x.next_if_eq(&p).is_some() {
            inside.in_a = !inside.in_a;
        }
        while y.next_if_eq(&p).is_some() {
            inside.in_b = !inside.in_b;
        }
        match (before, inside.selected(op)) {
            (false, true) => left = p,
            (true, false) if left < p => {
                out.try_reserve(1).map_err(|_| NO_MEMORY)?;
                out.push(Rect {
                    left,
                    top,
                    right: p,
                    bottom,
                });
            }
            _ => {}
        }
    }
    Ok(())
}
impl Region {
    fn from_slice(rects: &[Rect]) -> Result<Self, u32> {
        let mut out = Vec::new();
        out.try_reserve(rects.len().max(1)).map_err(|_| NO_MEMORY)?;
        out.extend_from_slice(rects);
        Ok(Self::finish(out))
    }
    fn decode(data: &[Rect]) -> Result<Self, u32> {
        if data == [Rect::default()] {
            return Self::from_slice(&[]);
        }
        if data.iter().any(|r| !r.valid())
            || data.windows(2).any(|p| {
                let (a, b) = (p[0], p[1]);
                if a.top == b.top {
                    a.bottom != b.bottom || a.right >= b.left
                } else {
                    a.bottom > b.top
                }
            })
        {
            return Err(INVALID_PARAMETER);
        }
        Self::from_slice(data)
    }
    fn finish(rects: Vec<Rect>) -> Self {
        let mut bounds = rects.first().copied().unwrap_or_default();
        for r in &rects {
            bounds.left = bounds.left.min(r.left);
            bounds.right = bounds.right.max(r.right);
            bounds.bottom = r.bottom;
        }
        Self { rects, bounds }
    }
    fn combine(&self, other: &Self, op: Op) -> Result<Self, u32> {
        let (a, b) = (&self.rects, &other.rects);
        if a.is_empty() || b.is_empty() || !self.bounds.overlaps(other.bounds) {
            match op {
                Op::And => return Self::from_slice(&[]),
                Op::Diff => return Self::from_slice(a),
                _ if a.is_empty() => return Self::from_slice(b),
                _ if b.is_empty() => return Self::from_slice(a),
                _ => {}
            }
        }
        let mut out = Vec::<Rect>::new();
        out.try_reserve(a.len().max(b.len()).max(1))
            .map_err(|_| NO_MEMORY)?;
        let (mut a, mut b) = (Bands::new(a), Bands::new(b));
        let mut top = self.bounds.top.min(other.bounds.top);
        let mut prev = 0;
        while let Some(bottom) = a.at(top).into_iter().chain(b.at(top)).min() {
            let start = out.len();
            scanline(&mut out, a.band, b.band, top, bottom, op)?;
            let (old, new) = out.split_at_mut(start);
            let last = &mut old[prev..];
            if !new.is_empty() {
                if last.len() == new.len()
                    && last
                        .iter()
                        .zip(new)
                        .all(|(l, r)| l.bottom == top && l.left == r.left && l.right == r.right)
                {
                    for r in last {
                        r.bottom = bottom;
                    }
                    out.truncate(start);
                } else {
                    prev = start;
                }
            }
            top = bottom;
        }
        Ok(Self::finish(out))
    }
    fn mirror(&mut self, width: i32) {
        for band in self.rects.chunk_by_mut(|a, b| a.top == b.top) {
            band.reverse();
            for r in band {
                r.mirror(width);
            }
        }
        if !self.rects.is_empty() {
            self.bounds.mirror(width);
        }
    }
}
fn result(r: Result<Region, u32>) -> *mut Region {
    match r {
        Ok(v) => owned(v),
        Err(e) => {
            report(e);
            ptr::null_mut()
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn create_empty_region() -> *mut Region {
    result(Region::from_slice(&[]))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn create_region_from_req_data(p: *const Rect, bytes: u32) -> *mut Region {
    let n = bytes as usize / size_of::<Rect>();
    if n == 0 {
        return create_empty_region();
    }
    if p.is_null() || !p.is_aligned() {
        return result(Err(INVALID_PARAMETER));
    }
    // SAFETY: the server provides a request buffer of bytes bytes, all fields are i32.
    result(Region::decode(unsafe { std::slice::from_raw_parts(p, n) }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn free_region(p: *mut Region) {
    if !p.is_null() {
        // SAFETY: a region is uniquely transferred back by its Wine owner.
        drop(unsafe { Box::from_raw(p) });
    }
}
#[unsafe(no_mangle)]
extern "C" fn set_region_rect(r: &mut Region, q: &Rect) {
    r.rects.clear();
    r.bounds = if q.valid() {
        r.rects.push(*q);
        *q
    } else {
        Rect::default()
    };
}
#[unsafe(no_mangle)]
extern "C" fn is_region_empty(r: &Region) -> i32 {
    i32::from(r.rects.is_empty())
}
#[unsafe(no_mangle)]
extern "C" fn is_region_equal(a: &Region, b: &Region) -> i32 {
    i32::from(a == b)
}
#[unsafe(no_mangle)]
extern "C" fn get_region_extents(r: &Region, out: &mut Rect) {
    *out = r.bounds;
}
#[unsafe(no_mangle)]
extern "C" fn offset_region(r: &mut Region, x: i32, y: i32) {
    if r.rects.is_empty() {
        return;
    }
    for q in r.rects.iter_mut().chain([&mut r.bounds]) {
        q.offset(x, y);
    }
}
#[unsafe(no_mangle)]
extern "C" fn mirror_region(client: &Rect, r: &mut Region) {
    r.mirror(client.right.wrapping_sub(client.left));
}
#[unsafe(export_name = "arc_scale_region_ratio")]
extern "C" fn scale_region(r: &mut Region, from: Ratio, to: Ratio) {
    apply_scale(r, Scale::new(from, to));
}
#[unsafe(no_mangle)]
extern "C" fn arc_scale_region_dpi(r: &mut Region, from: u32, to: u32) {
    apply_scale(r, Scale::dpi(from, to));
}
fn apply_scale(r: &mut Region, scale: Option<Scale>) {
    let Some(scale) = scale else {
        report(INVALID_PARAMETER);
        return;
    };
    for q in r.rects.iter_mut().chain([&mut r.bounds]) {
        *q = scale.rect(*q);
    }
    // Rounding can collapse thin spans or close gaps. Compact in place.
    r.rects.retain(|q| q.valid());
    r.rects.dedup_by(|b, a| {
        if a.top == b.top && a.bottom == b.bottom && a.right >= b.left {
            a.right = b.right;
            true
        } else {
            false
        }
    });
    if r.rects.is_empty() {
        r.bounds = Rect::default();
    } else {
        *r = Region::finish(std::mem::take(&mut r.rects));
    }
}
#[unsafe(no_mangle)]
extern "C" fn point_in_region(r: &Region, x: i32, y: i32) -> i32 {
    let start = r.rects.partition_point(|q| q.bottom <= y);
    i32::from(
        r.rects[start..]
            .iter()
            .take_while(|q| q.top <= y && q.left <= x)
            .any(|q| x < q.right),
    )
}
#[unsafe(no_mangle)]
extern "C" fn rect_in_region(r: &Region, b: &Rect) -> i32 {
    let start = r.rects.partition_point(|q| q.bottom <= b.top);
    i32::from(
        r.rects[start..]
            .iter()
            .take_while(|q| q.top < b.bottom)
            .any(|q| q.overlaps(*b)),
    )
}
#[unsafe(no_mangle)]
extern "C" fn arc_region_data(r: &Region, len: &mut usize) -> *const Rect {
    *len = r.rects.len();
    r.rects.as_ptr()
}
fn commit(dst: *mut Region, value: Result<Region, u32>) -> *mut Region {
    match value {
        Ok(v) if !dst.is_null() => {
            // SAFETY: the input borrows ended before commit, including in-place ops.
            unsafe { *dst = v };
            dst
        }
        Ok(_) => result(Err(INVALID_PARAMETER)),
        Err(e) => result(Err(e)),
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn copy_region(dst: *mut Region, src: *const Region) -> *mut Region {
    if ptr::eq(dst, src) {
        return dst;
    }
    // SAFETY: the caller guarantees live, opaque region pointers until return.
    commit(dst, Region::from_slice(&unsafe { &*src }.rects))
}
macro_rules! binary {
    ($name:ident,$op:expr) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(
            dst: *mut Region,
            a: *const Region,
            b: *const Region,
        ) -> *mut Region {
            // SAFETY: shared reads only, all three region pointers can alias.
            let v = unsafe { (&*a).combine(&*b, $op) };
            commit(dst, v)
        }
    };
}
binary!(union_region, Op::Or);
binary!(intersect_region, Op::And);
binary!(subtract_region, Op::Diff);
binary!(xor_region, Op::Xor);

#[cfg(test)]
#[path = "region_tests.rs"]
mod tests;
