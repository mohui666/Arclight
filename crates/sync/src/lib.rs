//! MSync shared-memory operations for WineCX. Both the server and ntdll use
//! the same 16-byte slot ABI. Mach ports and blocking syscalls stay in Darwin.
//! Based on msync.c by Zebediah Figura and Marc-Aurel Zent, LGPL-2.1+.
#![no_std]
#![forbid(unsafe_code)]
pub mod pages;

use core::sync::atomic::{
    AtomicI16, AtomicU16, AtomicU32,
    Ordering::{Acquire, Relaxed, SeqCst},
};

pub const SEMAPHORE: u16 = 1;
pub const AUTO_EVENT: u16 = 2;
pub const MANUAL_EVENT: u16 = 3;
pub const MUTEX: u16 = 4;
pub const AUTO_SERVER: u16 = 5;
pub const MANUAL_SERVER: u16 = 6;
pub const MAX_WAIT: usize = 64;
pub const USER_APC: u32 = 0xc0;
pub const ABANDONED: u32 = 0x80;
pub const PENDING: u32 = 0x103;
pub const INVALID_PARAMETER: u32 = 0xc000_000d;
const MUTANT_NOT_OWNED: u32 = 0xc000_0046;
const MUTANT_LIMIT: u32 = 0xc000_0191;
const SEMAPHORE_LIMIT: u32 = 0xc000_0047;
const OWNER_DIED: u32 = u32::MAX;

#[repr(C)]
pub struct Slot {
    low: AtomicU32,
    high: AtomicU32,
    kind: AtomicU16,
    refs: AtomicU16,
    multiple: AtomicI16,
    single: AtomicI16,
}
const _: () = assert!(size_of::<Slot>() == 16 && align_of::<Slot>() == 4);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Any,
    All,
}

/// A pending WaitAll parks on the currently unavailable slot. Before
/// parking, notify sleepers on the objects restored after a lost race.
#[must_use]
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub struct Attempt {
    pub status: u32,
    pub park: u32,
    pub wake: u64,
}
impl Attempt {
    const fn done(status: u32) -> Self {
        Self {
            status,
            park: 0,
            wake: 0,
        }
    }
    const fn pending(index: usize, wake: u64) -> Self {
        Self {
            status: PENDING,
            park: index as u32,
            wake,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Grant {
    Shared,
    Event,
    Semaphore,
    Recursive,
    Owner,
    Abandoned,
}

impl Slot {
    pub const fn new(kind: u16, low: u32, high: u32) -> Self {
        Self {
            low: AtomicU32::new(low),
            high: AtomicU32::new(high),
            kind: AtomicU16::new(kind),
            refs: AtomicU16::new(1),
            multiple: AtomicI16::new(0),
            single: AtomicI16::new(0),
        }
    }
    pub fn kind(&self) -> u16 {
        self.kind.load(Acquire)
    }
    pub fn low(&self) -> u32 {
        self.low.load(SeqCst)
    }
    pub fn high(&self) -> u32 {
        self.high.load(SeqCst)
    }
    pub fn ready(&self, tid: u32) -> bool {
        let value = self.low();
        match self.kind() {
            MUTEX => value == tid || value == 0 || value == OWNER_DIED,
            _ => value != 0,
        }
    }
    pub fn set_event(&self) -> u32 {
        // Already-set events are common on hot render and input loops.
        if self.low.load(Acquire) != 0 {
            return 1;
        }
        self.low.swap(1, SeqCst)
    }
    pub fn reset_event(&self) -> u32 {
        self.low.swap(0, SeqCst)
    }

    /// Return the previous count, leaving the slot untouched on overflow.
    pub fn release_semaphore(&self, count: u32) -> Result<u32, u32> {
        let limit = self.high();
        self.low
            .try_update(SeqCst, SeqCst, |n| {
                n.checked_add(count).filter(|next| *next <= limit)
            })
            .map_err(|_| SEMAPHORE_LIMIT)
    }

    pub fn release_mutex(&self, tid: u32) -> Result<u32, u32> {
        if tid == 0 || tid == OWNER_DIED || self.low() != tid {
            return Err(MUTANT_NOT_OWNED);
        }
        let depth = self.high();
        if depth == 0 {
            return Err(MUTANT_NOT_OWNED);
        }
        // Only the owner touches depth until the SeqCst handoff on low.
        self.high.store(depth - 1, Relaxed);
        if depth == 1 {
            self.low.store(0, SeqCst);
        }
        Ok(depth)
    }

    /// The server calls this after the owner's thread has stopped. Clear
    /// depth first, then publish the marker to the next acquiring thread.
    pub fn abandon(&self, tid: u32) -> bool {
        if tid == 0 || tid == OWNER_DIED || self.low() != tid {
            return false;
        }
        self.high.store(0, Relaxed);
        self.low.store(OWNER_DIED, SeqCst);
        true
    }

    fn acquire(&self, tid: u32) -> Result<Grant, u32> {
        match self.kind() {
            SEMAPHORE => self
                .low
                .try_update(SeqCst, SeqCst, |count| count.checked_sub(1))
                .map(|_| Grant::Semaphore)
                .map_err(|_| PENDING),
            AUTO_EVENT | AUTO_SERVER => self
                .low
                .compare_exchange(1, 0, SeqCst, SeqCst)
                .map(|_| Grant::Event)
                .map_err(|_| PENDING),
            MANUAL_EVENT | MANUAL_SERVER => {
                if self.low() != 0 {
                    Ok(Grant::Shared)
                } else {
                    Err(PENDING)
                }
            }
            MUTEX => {
                let owner = self.low();
                if owner == tid {
                    let previous = self.high();
                    if previous >= i32::MAX as u32 {
                        return Err(MUTANT_LIMIT);
                    }
                    self.high.store(previous + 1, Relaxed);
                    return Ok(Grant::Recursive);
                }
                if owner != 0 && owner != OWNER_DIED {
                    return Err(PENDING);
                }
                self.low
                    .compare_exchange(owner, tid, SeqCst, SeqCst)
                    .map_err(|_| PENDING)?;
                self.high.store(1, Relaxed);
                Ok(if owner == OWNER_DIED {
                    Grant::Abandoned
                } else {
                    Grant::Owner
                })
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    fn restore(&self, grant: Grant) -> bool {
        match grant {
            Grant::Shared => false,
            Grant::Recursive => {
                // This was owned before the attempt. Never drop ownership.
                self.high.fetch_sub(1, SeqCst);
                false
            }
            Grant::Owner | Grant::Abandoned => {
                self.high.store(0, Relaxed);
                self.low.store(
                    if grant == Grant::Abandoned {
                        OWNER_DIED
                    } else {
                        0
                    },
                    SeqCst,
                );
                true
            }
            Grant::Semaphore => {
                // Other threads may have released while the set was acquired.
                // Never publish a count greater than the declared maximum.
                self.release_semaphore(1).is_ok()
            }
            Grant::Event => self.set_event() == 0,
        }
    }
}

fn collect_all(objects: &[&Slot], tid: u32, start: usize) -> Attempt {
    let mut grants = [Grant::Shared; MAX_WAIT];
    let mut result = 0;
    // Check the contended mutex before consuming permits. This avoids
    // restoring semaphore counts (and waking sleepers) on every lost race.
    let order = (start..objects.len()).chain(0..start);
    for i in order {
        match objects[i].acquire(tid) {
            Ok(g) => {
                grants[i] = g;
                if g == Grant::Abandoned {
                    result = ABANDONED;
                }
            }
            Err(status) => {
                let mut wake = 0;
                let previous = if i >= start {
                    (0..0).chain(start..i)
                } else {
                    (start..objects.len()).chain(0..i)
                };
                for j in previous.rev() {
                    if objects[j].restore(grants[j]) {
                        wake |= 1u64 << j;
                    }
                }
                return Attempt {
                    status,
                    park: i as u32,
                    wake,
                };
            }
        }
    }
    Attempt::done(result)
}

/// Perform the nonblocking part of NtWaitForMultipleObjects. No allocation,
/// OS calls, exception unwinding, or thread-local initialization here.
pub fn attempt(objects: &[&Slot], mode: Wait, alert: Option<&Slot>, tid: u32) -> Attempt {
    if objects.len() > MAX_WAIT || tid == 0 || tid == OWNER_DIED {
        return Attempt::done(INVALID_PARAMETER);
    }
    if alert.is_some_and(|a| a.low() != 0) {
        return Attempt::done(USER_APC);
    }
    if mode == Wait::All && objects.len() > 1 {
        let mut start = 0;
        for (i, slot) in objects.iter().enumerate() {
            if !slot.ready(tid) {
                return Attempt::pending(i, 0);
            }
            if slot.kind() == MUTEX && slot.low() != tid {
                start = i;
            }
        }
        return collect_all(objects, tid, start);
    }
    for (i, obj) in objects.iter().enumerate() {
        let offset = i as u32;
        match obj.acquire(tid) {
            Ok(Grant::Abandoned) => return Attempt::done(ABANDONED + offset),
            Ok(_) => return Attempt::done(offset),
            Err(PENDING) => (),
            Err(status) => return Attempt::done(status),
        }
    }
    Attempt::pending(0, 0)
}

#[cfg(test)]
extern crate std;
#[cfg(test)]
mod tests;
