//! Wine's server uses two clocks. A positive due time is an absolute Windows
//! timestamp. A nonpositive one denotes the negative monotonic deadline. Never
//! convert one clock to the other, even after the wall clock jumps.
//!
//! The server retains ownership of each callback, context and allocation.
//! Rust only stores an opaque cookie. A slot tracks the heap index of that
//! cookie, so cancellation does not leave tombstones or require a linear scan.
use super::{NO_MEMORY, owned, report};
use std::cmp::Reverse;

const END: usize = usize::MAX;

#[derive(Clone, Copy, Debug)]
struct Node {
    deadline: u64,
    serial: u64,
    cookie: usize,
    slot: usize,
}
impl Node {
    fn precedes(self, other: Self) -> bool {
        // Wine inserts new entries *before* existing entries with equal times.
        (self.deadline, Reverse(self.serial)) < (other.deadline, Reverse(other.serial))
    }
}
struct Heap {
    nodes: Vec<Node>,
    // Live slots contain a heap index. Vacant slots link to the next free slot.
    slots: Vec<usize>,
    first_free: usize,
    serial: u64,
}
impl Heap {
    const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            slots: Vec::new(),
            first_free: END,
            serial: 0,
        }
    }
    fn exchange(&mut self, i: usize, j: usize) {
        self.nodes.swap(i, j);
        self.slots[self.nodes[i].slot] = i;
        self.slots[self.nodes[j].slot] = j;
    }
    fn ascend(&mut self, mut at: usize) {
        while at > 0 {
            let parent = (at - 1) / 2;
            if !self.nodes[at].precedes(self.nodes[parent]) {
                break;
            }
            self.exchange(parent, at);
            at = parent;
        }
    }
    fn descend(&mut self, mut at: usize) {
        let n = self.nodes.len();
        while at < n / 2 {
            let mut child = at * 2 + 1;
            if child + 1 < n && self.nodes[child + 1].precedes(self.nodes[child]) {
                child += 1;
            }
            if !self.nodes[child].precedes(self.nodes[at]) {
                break;
            }
            self.exchange(at, child);
            at = child;
        }
    }
    fn schedule(&mut self, deadline: u64, cookie: usize) -> Option<usize> {
        self.nodes.try_reserve(1).ok()?;
        let at = self.nodes.len();
        let serial = self.serial.checked_add(1)?;
        let slot = if self.first_free == END {
            self.slots.try_reserve(1).ok()?;
            let index = self.slots.len();
            self.slots.push(at);
            index
        } else {
            let slot = self.first_free;
            self.first_free = self.slots[slot];
            self.slots[slot] = at;
            slot
        };
        self.serial = serial;
        self.nodes.push(Node {
            deadline,
            serial,
            cookie,
            slot,
        });
        self.ascend(at);
        Some(slot)
    }
    fn remove(&mut self, at: usize) -> usize {
        let old = self.nodes.swap_remove(at);
        self.slots[old.slot] = self.first_free;
        self.first_free = old.slot;
        if let Some(moved) = self.nodes.get(at) {
            self.slots[moved.slot] = at;
            if moved.precedes(old) {
                self.ascend(at);
            } else {
                self.descend(at);
            }
        }
        if self.nodes.is_empty() {
            self.serial = 0;
        }
        old.cookie
    }
    fn cancel(&mut self, slot: usize, cookie: usize) -> bool {
        let Some(&index) = self.slots.get(slot) else {
            return false;
        };
        if !self
            .nodes
            .get(index)
            .is_some_and(|n| n.slot == slot && n.cookie == cookie)
        {
            return false;
        }
        self.remove(index);
        true
    }
    fn due(&mut self, now: u64) -> Option<usize> {
        (self.nodes.first()?.deadline <= now).then(|| self.remove(0))
    }
    fn wait(&self, now: u64) -> Option<u64> {
        self.nodes.first().map(|n| n.deadline.saturating_sub(now))
    }
}

struct Timers {
    wall: Heap,
    monotonic: Heap,
}
impl Timers {
    const fn new() -> Self {
        Self {
            wall: Heap::new(),
            monotonic: Heap::new(),
        }
    }
    fn schedule(&mut self, when: i64, cookie: usize) -> Option<usize> {
        if cookie == 0 {
            return None;
        }
        let (heap, clock) = if when > 0 {
            (&mut self.wall, 0)
        } else {
            (&mut self.monotonic, 1)
        };
        let slot = heap.schedule(when.unsigned_abs(), cookie)?;
        // Zero denotes an expired timer already transferred to Wine's local list.
        // Vec<Node> capacity is strictly smaller than usize::MAX / 2.
        Some(((slot + 1) << 1) | clock)
    }
    fn cancel(&mut self, token: usize, cookie: usize) -> bool {
        let Some(slot) = (token >> 1).checked_sub(1) else {
            return false;
        };
        let heap = if token & 1 == 0 {
            &mut self.wall
        } else {
            &mut self.monotonic
        };
        heap.cancel(slot, cookie)
    }
    fn due(&mut self, wall: u64, mono: u64) -> Option<usize> {
        self.wall.due(wall).or_else(|| self.monotonic.due(mono))
    }
    fn wait(&self, wall: u64, mono: u64, cap: i64) -> i64 {
        [
            self.wall.wait(wall),
            self.monotonic.wait(mono),
            u64::try_from(cap).ok(),
        ]
        .into_iter()
        .flatten()
        .min()
        .map_or(-1, |ticks| i64::try_from(ticks).unwrap_or(i64::MAX))
    }
}

// fd.c owns this queue just like its poll table. The server's main event loop
// is the only caller. Every Rust borrow ends *before* dispatching a callback.
#[unsafe(no_mangle)]
extern "C" fn arc_timeout_create() -> *mut Timers {
    owned(Timers::new())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_timeout_destroy(queue: *mut Timers) {
    if !queue.is_null() {
        // SAFETY: the sole owner releases this allocation once at process exit.
        drop(unsafe { Box::from_raw(queue) });
    }
}
#[unsafe(no_mangle)]
extern "C" fn arc_timeout_add(queue: &mut Timers, when: i64, cookie: usize) -> usize {
    let token = queue.schedule(when, cookie);
    token.unwrap_or_else(|| {
        report(NO_MEMORY);
        0
    })
}
#[unsafe(no_mangle)]
extern "C" fn arc_timeout_cancel(queue: &mut Timers, token: usize, cookie: usize) -> i32 {
    i32::from(queue.cancel(token, cookie))
}
#[unsafe(no_mangle)]
extern "C" fn arc_timeout_due(queue: &mut Timers, wall: i64, mono: i64) -> usize {
    queue
        .due(wall.max(0) as u64, mono.max(0) as u64)
        .unwrap_or_default()
}
#[unsafe(no_mangle)]
extern "C" fn arc_timeout_wait(queue: &Timers, wall: i64, mono: i64, cap: i64) -> i64 {
    queue.wait(wall.max(0) as u64, mono.max(0) as u64, cap)
}

#[cfg(test)]
#[path = "timeout_tests.rs"]
mod tests;
