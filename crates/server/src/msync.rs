//! Mach message pump wait registrations. Each object has a stack of
//! waiters, indexed into a recyclable arena owned by the pump thread.
//! No preallocated half-million-node pool, malloc on wakeup, or linked C
//! pointers into a moving table.
use arc_sync::Slot;
use std::{collections::HashMap, ffi::c_void};

#[derive(Default)]
struct Registry {
    heads: HashMap<u32, u32>,
    nodes: Vec<Node>,
    free: u32,
}

#[derive(Clone, Copy, Default)]
struct Node {
    tid: u32,
    next: u32,
}

impl Registry {
    fn add(&mut self, object: u32, tid: u32) -> Option<()> {
        if object >= 1 << 28 || tid == 0 || tid >= 1 << 24 {
            return None;
        }
        self.heads.try_reserve(1).ok()?;
        let next = self.heads.get(&object).copied().unwrap_or_default();
        let id = if self.free == 0 {
            let id = u32::try_from(self.nodes.len() + 1).ok()?;
            self.nodes.try_reserve(1).ok()?;
            self.nodes.push(Node { tid, next });
            id
        } else {
            let id = self.free;
            let node = self.nodes.get_mut((id - 1) as usize)?;
            self.free = node.next;
            *node = Node { tid, next };
            id
        };
        self.heads.insert(object, id);
        Some(())
    }
    fn remove(&mut self, object: u32, target: Option<u32>) -> Option<u32> {
        let mut id = *self.heads.get(&object)?;
        let mut parent = None;
        while id != 0 {
            let index = (id - 1) as usize;
            let node = *self.nodes.get(index)?;
            if target.is_none_or(|value| value == node.tid) {
                if let Some(previous) = parent {
                    let link: &mut Node = self.nodes.get_mut(previous)?;
                    link.next = node.next;
                } else if node.next == 0 {
                    self.heads.remove(&object);
                } else {
                    self.heads.insert(object, node.next);
                }
                self.nodes[index] = Node {
                    tid: 0,
                    next: self.free,
                };
                self.free = id;
                return Some(node.tid);
            }
            parent = Some(index);
            id = node.next;
        }
        None
    }
}

// The pump is a process-lifetime thread. Its registry is created before the
// pthread starts; thereafter only the owner thread accesses it.
#[unsafe(no_mangle)]
extern "C" fn arc_waiters_create() -> *mut Registry {
    crate::owned(Registry::default())
}

#[unsafe(no_mangle)]
extern "C" fn arc_waiter_park(registry: &mut Registry, object: u32, tid: u32, slot: &Slot) -> i32 {
    // Recheck the shared value inside the serialized pump. If it changed,
    // or registration would fail, resume the client so it can retry.
    i32::from(!slot.ready(tid) && registry.add(object, tid).is_some())
}

#[unsafe(no_mangle)]
extern "C" fn arc_waiter_cancel(registry: &mut Registry, object: u32, tid: u32) {
    registry.remove(object, Some(tid));
}

#[unsafe(no_mangle)]
extern "C" fn arc_waiter_wake(registry: &mut Registry, object: u32) -> u32 {
    registry.remove(object, None).unwrap_or_default()
}

#[unsafe(no_mangle)]
extern "C" fn arc_server_event(slot: &Slot, signal: i32) -> u32 {
    match signal {
        0 => slot.reset_event(),
        _ => slot.set_event(),
    }
}
#[unsafe(no_mangle)]
extern "C" fn arc_server_abandon(slot: &Slot, tid: u32) -> i32 {
    i32::from(slot.abandon(tid))
}

#[unsafe(no_mangle)]
extern "C" fn arc_get_page(index: u32) -> *mut c_void {
    arc_sync::pages::get(index)
}

#[unsafe(no_mangle)]
extern "C" fn arc_publish_page(index: u32, candidate: *mut c_void) -> *mut c_void {
    arc_sync::pages::publish(index, candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_preserves_order_while_reusing_storage() {
        let mut reg = Registry::default();
        for _ in 0..1000 {
            for tid in [1, 3, 5, 7, 3] {
                assert!(reg.add(4, tid).is_some());
            }
            assert_eq!(reg.remove(4, Some(5)), Some(5));
            assert_eq!(reg.remove(4, Some(8)), None);
            assert_eq!(reg.remove(4, Some(3)), Some(3));
            for tid in [7, 3, 1] {
                assert_eq!(reg.remove(4, None), Some(tid));
            }
            assert_eq!(reg.remove(4, None), None);
        }
        assert_eq!(reg.nodes.len(), 5);
        assert!(reg.heads.is_empty());
        assert!(reg.add(1 << 28, 2).is_none());
        assert!(reg.add(0, 0).is_none());
    }
    #[test]
    fn already_ready_objects_do_not_park() {
        let mut reg = Registry::default();
        let slot = Slot::new(arc_sync::MUTEX, 5, 2);
        assert_eq!(arc_waiter_park(&mut reg, 7, 5, &slot), 0);
        assert_eq!(arc_waiter_park(&mut reg, 7, 6, &slot), 1);
        assert!(slot.abandon(5));
        assert_eq!(arc_waiter_park(&mut reg, 7, 9, &slot), 0);
        assert_eq!(arc_waiter_wake(&mut reg, 7), 6);
        assert_eq!(arc_waiter_wake(&mut reg, 7), 0);
    }
}
