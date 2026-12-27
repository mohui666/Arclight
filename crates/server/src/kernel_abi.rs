//! Single-threaded Wine server ABI. The C adapter guarantees a non-null
//! table on every operation except destroy. All methods finish before any
//! object method runs. No borrowed table entry crosses the ABI.
use super::{Entry, INSUFFICIENT_RESOURCES, Table, handle, index};
use crate::{NO_MEMORY, owned, report};
use std::{ffi::c_void, ptr, slice};

#[repr(C)]
struct Stats {
    capacity: u32,
    live: u32,
    last: i32,
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_create(count: u32) -> *mut Table {
    match Table::new(count as usize) {
        Some(table) => owned(table),
        None => {
            report(NO_MEMORY);
            ptr::null_mut()
        }
    }
}

// SAFETY: only the owning handle table's destroy method releases the pointer.
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_nt_destroy(table: *mut Table) {
    if !table.is_null() {
        // SAFETY: arc_nt_create allocated this table with the global allocator.
        let owned = unsafe { Box::from_raw(table) };
        debug_assert_eq!(owned.live, 0);
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_stats(table: &Table) -> Stats {
    Stats {
        capacity: table.entries.len() as u32,
        live: table.live as u32,
        last: table.end as i32 - 1,
    }
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_alloc(table: &mut Table, object: *mut c_void, access: u32) -> u32 {
    table.allocate(Entry { object, access }).unwrap_or_else(|| {
        report(INSUFFICIENT_RESOURCES);
        0
    })
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_lookup(table: &Table, h: u32) -> Entry {
    table.lookup(h).unwrap_or_default()
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_take(table: &mut Table, h: u32, expected: *mut c_void) -> i32 {
    i32::from(table.take(h, expected).is_some())
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_flags(table: &mut Table, h: u32, mask: u32, flags: u32) -> i32 {
    table
        .flags(h, mask, flags)
        .map_or(-1, |previous| previous as i32)
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_reassign(table: &mut Table, h: u32, object: *mut c_void, rights: u32) -> i32 {
    if let Some(i) = index(h)
        && let Some(e) = table.entries.get_mut(i)
        && !object.is_null()
        && e.object == object
        && e.access & super::PROTECT == 0
    {
        e.access = rights;
        return 1;
    }
    0
}

#[unsafe(no_mangle)]
extern "C" fn arc_nt_count(table: &Table, object: *const c_void) -> u32 {
    if object.is_null() {
        return 0;
    }
    table.entries[..table.end]
        .iter()
        .filter(|e| ptr::eq(e.object, object))
        .count() as u32
}

/// cursor is zero initially, then the last handle returned. The enumeration
/// remains well-defined when a callback closes the current handle.
#[unsafe(no_mangle)]
extern "C" fn arc_nt_next(table: &Table, cursor: &mut u32) -> Entry {
    if let Some(i) = table.free.next_used((*cursor >> 2) as usize, table.end) {
        *cursor = handle(i);
        table.entries[i]
    } else {
        Entry::default()
    }
}

// SAFETY: destination is a new, disjoint table. With a non-null list,
// the server passes count complete handles and three standard handles.
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_nt_inherit(
    dst: &mut Table,
    parent: &Table,
    list: *const u32,
    count: u32,
    stdio: *const u32,
) {
    let selected = if list.is_null() {
        None
    } else {
        // SAFETY: Wine's process request has already checked both buffer
        // lengths. These immutable slices expire before the call returns.
        unsafe {
            Some((
                slice::from_raw_parts(list, count as usize),
                slice::from_raw_parts(stdio, 3),
            ))
        }
    };
    dst.inherit(parent, selected);
}
