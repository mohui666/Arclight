//! Process and global NT handle spaces. Based on server/handle.c, Copyright
//! (C) 1998 Alexandre Julliard, LGPL-2.1+. Wine owns each object reference.
//! All transfers to C use copies so a callback may resize the table.
use std::ffi::c_void;

const MIN: usize = 32;
const LIMIT: usize = 0x00ff_ffff;
const SHIFT: u32 = 26;
const INHERIT: u32 = 1 << SHIFT;
const PROTECT: u32 = 2 << SHIFT;
const FLAGS: u32 = INHERIT | PROTECT;
const LEVELS: usize = 4; // 64^4 covers the whole NT table.
const INSUFFICIENT_RESOURCES: u32 = 0xc000009a;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Entry {
    object: *mut c_void,
    access: u32,
}

fn index(handle: u32) -> Option<usize> {
    // The two low NT tag bits are ignored by the server.
    Some((handle >> 2).checked_sub(1)? as usize)
}

fn handle(index: usize) -> u32 {
    ((index as u32) + 1) << 2
}

/// Each bit indicates a free slot, or a child word with a free slot.
/// Selection always takes the lowest such bit, even after sparse inheritance.
struct Free {
    words: [Vec<u64>; LEVELS],
}
impl Free {
    fn new(mut count: usize) -> Option<Self> {
        let mut words = std::array::from_fn(|_| Vec::new());
        for level in &mut words {
            let len = count.div_ceil(64);
            level.try_reserve_exact(len).ok()?;
            level.resize(len, u64::MAX);
            if !count.is_multiple_of(64) {
                *level.last_mut()? = (1u64 << (count % 64)) - 1;
            }
            count = len;
        }
        Some(Self { words })
    }
    fn first(&self) -> Option<usize> {
        let mut i = 0;
        for level in self.words.iter().rev() {
            let bits = *level.get(i)?;
            if bits == 0 {
                return None;
            }
            i = i * 64 + bits.trailing_zeros() as usize;
        }
        Some(i)
    }
    fn occupy(&mut self, mut index: usize) {
        for level in &mut self.words {
            let word = &mut level[index / 64];
            *word &= !(1u64 << (index % 64));
            if *word != 0 {
                break;
            }
            index /= 64;
        }
    }
    fn vacant(&mut self, mut index: usize) {
        for level in &mut self.words {
            let word = &mut level[index / 64];
            let old = *word;
            *word |= 1u64 << (index % 64);
            if old != 0 {
                break;
            }
            index /= 64;
        }
    }
    fn next_used(&self, start: usize, end: usize) -> Option<usize> {
        if start >= end {
            return None;
        }
        let mut i = start / 64;
        let mut bits = !self.words[0][i] & (u64::MAX << (start % 64));
        while bits == 0 {
            i += 1;
            if i * 64 >= end {
                return None;
            }
            bits = !self.words[0][i];
        }
        let result = i * 64 + bits.trailing_zeros() as usize;
        (result < end).then_some(result)
    }
}

struct Table {
    entries: Vec<Entry>,
    free: Free,
    // Number of slots up to and including the highest occupied slot.
    end: usize,
    live: usize,
}

impl Table {
    fn new(count: usize) -> Option<Self> {
        if count > LIMIT {
            return None;
        }
        let count = count.max(MIN);
        let mut entries = Vec::new();
        entries.try_reserve_exact(count).ok()?;
        entries.resize(count, Entry::default());
        Some(Self {
            entries,
            free: Free::new(count)?,
            end: 0,
            live: 0,
        })
    }

    fn resize(&mut self, count: usize) -> Option<()> {
        if count < self.end || count == self.entries.len() {
            return None;
        }
        let mut next = Self::new(count)?;
        let mut cursor = 0;
        while let Some(i) = self.free.next_used(cursor, self.end) {
            next.insert(i, self.entries[i]);
            cursor = i + 1;
        }
        *self = next;
        Some(())
    }
    fn trim(&mut self) {
        let count = self.entries.len();
        if count >= MIN * 2 && self.end <= count / 4 {
            // Shrinking under memory pressure is optional. Resize publishes
            // only after it has built an entirely valid replacement.
            if self.resize(count / 2).is_none() {
                debug_assert!(self.end <= count / 4);
            }
        }
    }
    fn insert(&mut self, i: usize, entry: Entry) {
        debug_assert!(self.entries[i].object.is_null());
        debug_assert!(!entry.object.is_null());
        self.entries[i] = entry;
        self.free.occupy(i);
        self.live += 1;
        self.end = self.end.max(i + 1);
    }
    fn allocate(&mut self, entry: Entry) -> Option<u32> {
        if entry.object.is_null() {
            return None;
        }
        if self.live == self.entries.len() {
            self.resize((self.entries.len() * 2).min(LIMIT))?;
        }
        let i = self.free.first()?;
        self.insert(i, entry);
        Some(handle(i))
    }
    fn lookup(&self, h: u32) -> Option<Entry> {
        let entry = *self.entries.get(index(h)?)?;
        (!entry.object.is_null()).then_some(entry)
    }
    fn take(&mut self, h: u32, expected: *mut c_void) -> Option<Entry> {
        let i = index(h)?;
        let entry = self.entries.get_mut(i)?;
        if expected.is_null() || entry.object != expected {
            return None;
        }
        let previous = std::mem::take(entry);
        self.free.vacant(i);
        self.live -= 1;
        if self.end == i + 1 {
            while self.end > 0 && self.entries[self.end - 1].object.is_null() {
                self.end -= 1;
            }
            self.trim();
        }
        Some(previous)
    }
    fn flags(&mut self, h: u32, mask: u32, flags: u32) -> Option<u32> {
        let entry = self.entries.get_mut(index(h)?)?;
        if entry.object.is_null() {
            return None;
        }
        let old = entry.access;
        let mask = (mask << SHIFT) & FLAGS;
        entry.access = (old & !mask) | ((flags << SHIFT) & mask);
        Some((old & FLAGS) >> SHIFT)
    }
    fn inherit(&mut self, parent: &Self, selected: Option<(&[u32], &[u32])>) {
        let mut copy = |i: usize| {
            if let Some(e) = parent.entries.get(i)
                && !e.object.is_null()
                && e.access & INHERIT != 0
                && self.entries.get(i).is_some_and(|s| s.object.is_null())
            {
                self.insert(i, *e);
            }
        };
        if let Some((list, stdio)) = selected {
            for &h in list.iter().chain(stdio) {
                if let Some(i) = index(h) {
                    copy(i);
                }
            }
        } else {
            let mut cursor = 0;
            while let Some(i) = parent.free.next_used(cursor, parent.end) {
                copy(i);
                cursor = i + 1;
            }
        }
        self.trim();
    }
}

#[path = "kernel_abi.rs"]
mod abi;
#[cfg(test)]
#[path = "kernel_tests.rs"]
mod tests;
