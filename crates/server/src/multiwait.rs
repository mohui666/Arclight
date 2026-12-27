//! Protocol 995. Only the server dispatch thread accesses this index.
//! Edges are linked both by object (wake) and by wait slot (cancel).
//! Slot zero is reserved by Wine. Node links are one-based so reallocating
//! the backing vectors cannot invalidate links or handles.
const MAX_INDEX: u32 = 16 * 1024 * 1024 / 16;
const MAX_OBJECTS: usize = 64;

#[derive(Clone, Copy, Default)]
struct Heads {
    by_object: u32,
    by_slot: u32,
}

#[derive(Clone, Copy, Default)]
struct Edge {
    object: u32,
    slot: u32,
    previous: u32,
    next: u32,
    next_in_slot: u32,
}

#[derive(Default)]
struct Index {
    heads: Vec<Heads>,
    edges: Vec<Edge>,
    free_head: u32,
    free_count: usize,
}

impl Index {
    fn register(&mut self, slot: u32, objects: &[u32]) -> Option<()> {
        if !(1..MAX_INDEX).contains(&slot)
            || !(1..=MAX_OBJECTS).contains(&objects.len())
            || self
                .heads
                .get(slot as usize)
                .is_some_and(|h| h.by_slot != 0)
        {
            return None;
        }
        let mut largest = slot;
        for &object in objects {
            if !(1..MAX_INDEX).contains(&object) || object == slot {
                return None;
            }
            largest = largest.max(object);
        }
        // Reserve before touching the links. The caller can undo every C
        // pin on failure without having to identify a partial registration.
        let size = largest as usize + 1;
        if size > self.heads.len() {
            self.heads.try_reserve(size - self.heads.len()).ok()?;
            self.heads.resize(size, Heads::default());
        }
        let needed = objects.len().saturating_sub(self.free_count);
        self.edges.try_reserve(needed).ok()?;
        for &object in objects {
            let next = self.heads[object as usize].by_object;
            let edge = Edge {
                object,
                slot,
                previous: 0,
                next,
                next_in_slot: self.heads[slot as usize].by_slot,
            };
            let link = if self.free_head == 0 {
                self.edges.push(edge);
                // At most 64 edges for each of fewer than 2^20 slots.
                self.edges.len() as u32
            } else {
                let link = self.free_head;
                let cell = &mut self.edges[(link - 1) as usize];
                self.free_head = cell.next;
                self.free_count -= 1;
                *cell = edge;
                link
            };
            if next != 0 {
                self.edges[(next - 1) as usize].previous = link;
            }
            self.heads[slot as usize].by_slot = link;
            self.heads[object as usize].by_object = link;
        }
        Some(())
    }

    fn remove(&mut self, slot: u32, mut unpin: impl FnMut(u32)) {
        let Some(head) = self.heads.get_mut(slot as usize) else {
            return;
        };
        let mut link = std::mem::take(&mut head.by_slot);
        while link != 0 {
            let index = (link - 1) as usize;
            let edge = self.edges[index];
            if edge.previous == 0 {
                self.heads[edge.object as usize].by_object = edge.next;
            } else {
                self.edges[(edge.previous - 1) as usize].next = edge.next;
            }
            if edge.next != 0 {
                self.edges[(edge.next - 1) as usize].previous = edge.previous;
            }
            self.edges[index].next = self.free_head;
            self.free_head = link;
            self.free_count += 1;
            link = edge.next_in_slot;
            unpin(edge.object);
        }
    }

    fn visit(&self, object: u32, mut wake: impl FnMut(u32)) {
        let Some(head) = self.heads.get(object as usize) else {
            return;
        };
        let mut link = head.by_object;
        let mut last = 0;
        while link != 0 {
            let edge = self.edges[(link - 1) as usize];
            // A single registration is indivisible. Repeated handles are
            // adjacent in the object list and must produce only one wake.
            if edge.slot != last {
                wake(edge.slot);
                last = edge.slot;
            }
            link = edge.next;
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_multi_new() -> *mut Index {
    crate::owned(Index::default())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_multi_add(
    index: &mut Index,
    slot: u32,
    ids: *const u32,
    count: u32,
) -> i32 {
    if ids.is_null() || !ids.is_aligned() || !(1..=MAX_OBJECTS as u32).contains(&count) {
        return 0;
    }
    // SAFETY: Wine validates the request buffer size. Its pointer is live
    // only for this dispatch, and no borrowed reference escapes register().
    let ids = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    i32::from(index.register(slot, ids).is_some())
}

#[unsafe(no_mangle)]
extern "C" fn arc_multi_remove(index: &mut Index, slot: u32, unpin: extern "C" fn(u32)) {
    // Only remove_multi_waiter() is passed here. It updates Wine's atomic
    // type field and C slot allocator, never calling back into this index.
    index.remove(slot, |id| unpin(id));
}

#[unsafe(no_mangle)]
extern "C" fn arc_multi_wake(index: &Index, object: u32, wake: extern "C" fn(u32)) {
    index.visit(object, |slot| wake(slot));
}

#[cfg(test)]
mod tests {
    use super::*;
    fn readers(index: &Index, object: u32) -> Vec<u32> {
        let mut out = Vec::new();
        index.visit(object, |slot| out.push(slot));
        out
    }
    #[test]
    fn middle_removal_duplicate_pins_and_reuse() {
        let mut index = Index::default();
        for slot in 1..=3 {
            assert!(index.register(slot, &[11, 12, 11]).is_some());
        }
        assert_eq!(readers(&index, 11), [3, 2, 1]);
        let mut pins = Vec::new();
        index.remove(2, |pin| pins.push(pin));
        assert_eq!(pins, [11, 12, 11]);
        assert_eq!(readers(&index, 11), [3, 1]);
        assert!(index.register(2, &[11, 13, 14]).is_some());
        assert_eq!(readers(&index, 12), [3, 1]);
        assert_eq!(readers(&index, 11), [2, 3, 1]);
        assert_eq!(index.edges.len(), 9);
        for slot in 1..=3 {
            index.remove(slot, |_| {});
        }
        assert_eq!(index.free_count, 9);
        assert!(readers(&index, 11).is_empty());
    }
    #[test]
    fn invalid_input_preserves_existing_registration() {
        let mut index = Index::default();
        assert!(index.register(1, &[6; 64]).is_some());
        for ids in [&[][..], &[3, 0], &[2], &[3, MAX_INDEX], &[3; 65]] {
            assert_eq!(index.register(2, ids), None);
        }
        assert!(index.register(1, &[8]).is_none());
        assert_eq!(readers(&index, 6), [1]);
        assert!(readers(&index, 3).is_empty());
        let mut count = 0;
        index.remove(1, |_| count += 1);
        index.remove(1, |_| count += 1);
        assert_eq!(count, 64);
    }
    #[test]
    fn mixed_waits_match_scan_and_thread_cleanup() {
        let mut seed = 123u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed
        };
        let mut index = Index::default();
        let mut live = Vec::<(u32, Vec<u32>)>::new();
        for _ in 0..20000 {
            let slot = 1 + random() % 127;
            let mut removed = Vec::new();
            index.remove(slot, |object| removed.push(object));
            if let Some(n) = live.iter().position(|(s, _)| *s == slot) {
                removed.reverse();
                assert_eq!(removed, live.remove(n).1);
            } else {
                assert!(removed.is_empty());
            }
            if random() % 4 != 0 {
                let ids = (0..1 + random() % 64)
                    .map(|_| 128 + random() % 79)
                    .collect::<Vec<_>>();
                assert!(index.register(slot, &ids).is_some());
                live.push((slot, ids));
            }
            let object = 128 + random() % 79;
            let expected = live
                .iter()
                .rev()
                .filter(|(_, ids)| ids.contains(&object))
                .map(|(s, _)| *s)
                .collect::<Vec<_>>();
            assert_eq!(readers(&index, object), expected);
        }
        assert!(index.edges.len() <= 127 * 64);
    }
}
