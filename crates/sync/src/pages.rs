//! Reads never race a reallocation. The address table is zero-fill virtual
//! memory, only pages actually written by this process need backing storage.
use core::{
    ffi::c_void,
    ptr,
    sync::atomic::{
        AtomicPtr,
        Ordering::{AcqRel, Acquire},
    },
};

// 28-bit shared indices, 16 bytes per slot and a minimum 4 KiB page.
const COUNT: usize = 1 << 20;
static PAGES: [AtomicPtr<c_void>; COUNT] = [const { AtomicPtr::new(ptr::null_mut()) }; COUNT];

pub fn get(index: u32) -> *mut c_void {
    PAGES
        .get(index as usize)
        .map_or(ptr::null_mut(), |entry| entry.load(Acquire))
}

/// Publish the first mapping and return the winner. The caller owns any
/// unused candidate. Published mappings live until process exit.
pub fn publish(index: u32, candidate: *mut c_void) -> *mut c_void {
    let Some(entry) = PAGES.get(index as usize) else {
        return ptr::null_mut();
    };
    match entry.compare_exchange(ptr::null_mut(), candidate, AcqRel, Acquire) {
        Ok(_) => candidate,
        Err(current) => current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_publication_across_threads() {
        let index = COUNT as u32 - 1;
        std::thread::scope(|scope| {
            for id in 1..=8 {
                scope.spawn(move || {
                    let winner = publish(index, ptr::without_provenance_mut(id));
                    assert!(!winner.is_null());
                    assert_eq!(get(index), winner);
                });
            }
        });
        assert!(get(COUNT as u32).is_null());
        assert!(publish(u32::MAX, ptr::without_provenance_mut(1)).is_null());
    }
}
