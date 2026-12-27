//! USER handles carry a 16-bit generation and an even client address.
//! The server owns recycling metadata. Shared client memory only mirrors it.
use std::sync::Mutex;
const FIRST: u16 = 0x20;
const CAP: usize = (0xffef_usize - 0x20).div_ceil(2);
#[derive(Default)]
struct Slot {
    generation: u16,
    kind: u16,
    next: Option<u16>,
}
struct Pool {
    slots: Vec<Slot>,
    free: Option<u16>,
}
impl Pool {
    const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: None,
        }
    }
    fn alloc(&mut self, kind: u16) -> Option<u32> {
        if kind == 0 {
            return None;
        }
        let index = match self.free {
            Some(i) => {
                self.free = self.slots.get(usize::from(i))?.next;
                i
            }
            None => {
                if self.slots.len() >= CAP {
                    return None;
                }
                self.slots.try_reserve(1).ok()?;
                let i = self.slots.len() as u16;
                self.slots.push(Slot::default());
                i
            }
        };
        let slot = self.slots.get_mut(usize::from(index))?;
        slot.generation = match slot.generation {
            0xfffe | 0xffff => 1,
            g => g + 1,
        };
        slot.kind = kind;
        slot.next = None;
        Some((u32::from(slot.generation) << 16) | u32::from(index * 2 + FIRST))
    }
    fn resolve(&self, h: u32) -> Option<u16> {
        let i = (h as u16).checked_sub(FIRST)? / 2;
        let s = self.slots.get(usize::from(i))?;
        let g = (h >> 16) as u16;
        (s.kind != 0 && (g == 0 || g == 0xffff || g == s.generation)).then_some(i)
    }
    fn free(&mut self, i: u16) -> bool {
        let Some(s) = self.slots.get_mut(usize::from(i)) else {
            return false;
        };
        if s.kind == 0 {
            return false;
        }
        s.kind = 0;
        s.next = self.free;
        self.free = Some(i);
        true
    }
}
static POOL: Mutex<Pool> = Mutex::new(Pool::new());
#[unsafe(no_mangle)]
extern "C" fn arc_user_alloc(kind: u16) -> u32 {
    POOL.lock()
        .ok()
        .and_then(|mut p| p.alloc(kind))
        .unwrap_or(0)
}
#[unsafe(no_mangle)]
extern "C" fn arc_user_index(handle: u32) -> i32 {
    POOL.lock()
        .ok()
        .and_then(|p| p.resolve(handle))
        .map_or(-1, i32::from)
}
#[unsafe(no_mangle)]
extern "C" fn arc_user_release(i: u16) -> i32 {
    i32::from(POOL.lock().is_ok_and(|mut p| p.free(i)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_generation_and_truncated_handles() {
        let mut pool = Pool::new();
        assert_eq!(pool.alloc(0), None);
        assert_eq!(pool.alloc(1), Some(0x10020));
        assert_eq!(pool.alloc(2), Some(0x10022));
        assert!(pool.free(0));
        assert!(!pool.free(0));
        assert_eq!(pool.resolve(0x10020), None);
        assert_eq!(pool.alloc(1), Some(0x20020));
        for h in [0x20, 0x21, 0xffff0020, 0x20020] {
            assert_eq!(pool.resolve(h), Some(0));
        }
        for h in [0, 0x1f, 0x10020, 0xffffffff] {
            assert_eq!(pool.resolve(h), None);
        }
        assert_eq!(pool.resolve(0x10022), Some(1));
    }

    #[test]
    fn reserved_generations_are_never_published() {
        let mut pool = Pool::new();
        for generation in 1..=0xfffe {
            assert_eq!(pool.alloc(3), Some((generation << 16) | 0x20));
            assert!(pool.free(0));
        }
        assert_eq!(pool.alloc(9), Some(0x10020));
    }

    #[test]
    fn exhaustion_and_recycling_match_the_shared_array() {
        let mut pool = Pool::new();
        assert_eq!(CAP, (0xffef - 0x20 + 1) >> 1);
        for i in 0..CAP {
            assert_eq!(pool.alloc(2), Some(0x10020 + i as u32 * 2));
        }
        assert_eq!(pool.alloc(2), None);
        assert!(!pool.free(CAP as u16));
        assert!(pool.free(1));
        assert!(pool.free(12));
        assert_eq!(pool.alloc(1), Some(0x20038));
        assert_eq!(pool.alloc(1), Some(0x20022));
        assert_eq!(pool.alloc(1), None);
    }
}
