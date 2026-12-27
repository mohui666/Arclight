//! Win32 string atoms. The caller uses Wine's NLS tables for the folded key.
//! Preserve the original UTF-16 spelling even when the same name is re-added.
use super::{INVALID_HANDLE, INVALID_PARAMETER, NO_MEMORY, owned, report};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    ptr, slice,
};

const BASE: u16 = 0xc000;
const NOT_FOUND: u32 = 0xc0000034;
const INVALID_NAME: u32 = 0xc0000033;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lookup {
    Add,
    Find,
}
struct Entry {
    original: Vec<u16>,
    key: Vec<u16>,
    refs: i32,
}
#[derive(Default)]
struct Table {
    entries: Vec<Option<Entry>>,
    by_name: HashMap<Vec<u16>, u16>,
    free: BinaryHeap<Reverse<u16>>,
}
fn numeric(s: &[u16]) -> Option<u16> {
    let mut value = 0u32;
    for &c in s.strip_prefix(&[35])? {
        let digit = u32::from(c).checked_sub(48)?;
        if digit > 9 {
            return None;
        }
        value = value * 10 + digit;
        if value >= u32::from(BASE) {
            return None;
        }
    }
    (value > 0).then_some(value as u16)
}
fn duplicate(s: &[u16]) -> Result<Vec<u16>, u32> {
    let mut out = Vec::new();
    out.try_reserve_exact(s.len()).map_err(|_| NO_MEMORY)?;
    out.extend_from_slice(s);
    Ok(out)
}
impl Table {
    fn slot(&mut self, id: u16) -> Result<&mut Option<Entry>, u32> {
        self.entries
            .get_mut(usize::from(id.checked_sub(BASE + 1).ok_or(INVALID_HANDLE)?))
            .ok_or(INVALID_HANDLE)
    }
    fn retain(&mut self, id: u16) -> Result<u16, u32> {
        if id >= BASE {
            let entry = self.slot(id)?.as_mut().ok_or(INVALID_HANDLE)?;
            entry.refs = entry.refs.checked_add(1).ok_or(NO_MEMORY)?;
        }
        Ok(id)
    }
    fn lookup(&mut self, s: &[u16], key: &[u16], mode: Lookup) -> Result<u16, u32> {
        if s.is_empty() {
            return Err(INVALID_NAME);
        }
        if s.len() > 255 || key.len() != s.len() {
            return Err(INVALID_PARAMETER);
        }
        if let Some(id) = numeric(s) {
            return Ok(id);
        }
        if let Some(&id) = self.by_name.get(key) {
            return match mode {
                Lookup::Add => self.retain(id),
                Lookup::Find => Ok(id),
            };
        }
        if mode == Lookup::Find {
            return Err(NOT_FOUND);
        }
        if self.free.is_empty() && self.entries.len() >= 0x3fff {
            return Err(NO_MEMORY);
        }
        self.by_name.try_reserve(1).map_err(|_| NO_MEMORY)?;
        let entry = Entry {
            original: duplicate(s)?,
            key: duplicate(key)?,
            refs: 1,
        };
        let key = duplicate(key)?;
        let id = if let Some(Reverse(id)) = self.free.pop() {
            *self.slot(id)? = Some(entry);
            id
        } else {
            self.entries.try_reserve(1).map_err(|_| NO_MEMORY)?;
            // Deletion must never allocate, even when every entry is released.
            self.free
                .try_reserve(self.entries.len() + 1)
                .map_err(|_| NO_MEMORY)?;
            let id = BASE + 1 + self.entries.len() as u16;
            self.entries.push(Some(entry));
            id
        };
        self.by_name.insert(key, id);
        Ok(id)
    }
    fn release(&mut self, id: u16) -> Result<(), u32> {
        let slot = self.slot(id)?;
        let e = slot.as_mut().ok_or(INVALID_HANDLE)?;
        e.refs -= 1;
        if e.refs == 0
            && let Some(e) = slot.take()
        {
            self.by_name.remove(&e.key);
            self.free.push(Reverse(id));
        }
        Ok(())
    }
}
fn checked(result: Result<u16, u32>) -> u32 {
    result.map(u32::from).unwrap_or_else(|e| {
        report(e);
        0
    })
}
#[unsafe(no_mangle)]
extern "C" fn arc_atom_create() -> *mut Table {
    owned(Table::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_atom_free(p: *mut Table) {
    if !p.is_null() {
        // SAFETY: Wine calls the object destructor once after its last reference.
        drop(unsafe { Box::from_raw(p) });
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn arc_atom_lookup(
    t: &mut Table,
    s: *const u16,
    key: *const u16,
    n: usize,
    add: i32,
) -> u32 {
    if n == 0 {
        return checked(Err(INVALID_NAME));
    }
    if n > 255 || s.is_null() || key.is_null() || !s.is_aligned() || !key.is_aligned() {
        return checked(Err(INVALID_PARAMETER));
    }
    // SAFETY: the C bridge passes n initialized code units and an equally long NLS key.
    let (name, folded) = unsafe { (slice::from_raw_parts(s, n), slice::from_raw_parts(key, n)) };
    checked(t.lookup(
        name,
        folded,
        if add == 0 { Lookup::Find } else { Lookup::Add },
    ))
}
#[unsafe(no_mangle)]
extern "C" fn arc_atom_grab(t: &mut Table, id: u32) -> u32 {
    checked(
        u16::try_from(id)
            .map_err(|_| INVALID_HANDLE)
            .and_then(|i| t.retain(i)),
    )
}
#[unsafe(no_mangle)]
extern "C" fn arc_atom_drop(t: &mut Table, id: u32) {
    if let Err(e) = u16::try_from(id)
        .map_err(|_| INVALID_HANDLE)
        .and_then(|i| t.release(i))
    {
        report(e)
    }
}
#[unsafe(no_mangle)]
extern "C" fn arc_atom_info(t: &mut Table, id: u32, count: &mut i32, len: &mut u32) -> *const u16 {
    if let Ok(i) = u16::try_from(id)
        && let Ok(Some(e)) = t.slot(i)
    {
        *count = e.refs;
        *len = (2 * e.original.len()) as u32;
        e.original.as_ptr()
    } else {
        *count = -1;
        *len = 0;
        ptr::null()
    }
}
#[unsafe(no_mangle)]
extern "C" fn arc_atom_size(t: &Table) -> usize {
    t.entries.len() + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn numeric_boundaries_and_utf16() {
        for (s, n) in [
            ("", None),
            ("#", None),
            ("#0", None),
            ("#0012", Some(12)),
            ("#49151", Some(0xbfff)),
            ("#49152", None),
            ("#2a", None),
            ("#-3", None),
        ] {
            assert_eq!(numeric(&units(s)), n);
        }
        let mut t = Table::default();
        assert_eq!(t.lookup(&[], &[], Lookup::Add), Err(INVALID_NAME));
        assert_eq!(
            t.lookup(&[1; 256], &[1; 256], Lookup::Add),
            Err(INVALID_PARAMETER)
        );
        assert_eq!(
            t.lookup(&[0xd800; 255], &[0xd800; 255], Lookup::Add),
            Ok(0xc001)
        );
        assert_eq!(
            t.lookup(&units("#0"), &units("#0"), Lookup::Add),
            Ok(0xc002)
        );
    }

    #[test]
    fn original_spelling_refcounts_and_duplicates() -> Result<(), u32> {
        let (spelling, key) = (units("弧光 UI"), units("弧光 ui"));
        let mut t = Table::default();
        assert_eq!(t.lookup(&spelling, &key, Lookup::Find), Err(NOT_FOUND));
        let id = t.lookup(&spelling, &key, Lookup::Add)?;
        assert_eq!(t.lookup(&key, &key, Lookup::Add)?, id);
        assert_eq!(t.lookup(&key, &key, Lookup::Find)?, id);
        let entry = t.slot(id)?.as_ref().ok_or(INVALID_HANDLE)?;
        assert_eq!((entry.refs, &entry.original), (2, &spelling));
        t.release(id)?;
        assert_eq!(t.lookup(&key, &key, Lookup::Find), Ok(id));
        t.release(id)?;
        assert_eq!(t.lookup(&key, &key, Lookup::Find), Err(NOT_FOUND));
        assert_eq!(t.release(id), Err(INVALID_HANDLE));
        assert_eq!(t.retain(BASE), Err(INVALID_HANDLE));
        Ok(())
    }

    #[test]
    fn exhaustion_then_lowest_id_reuse() -> Result<(), u32> {
        let mut t = Table::default();
        for id in BASE + 1..=u16::MAX {
            assert_eq!(t.lookup(&[id], &[id], Lookup::Add)?, id);
        }
        assert_eq!(t.lookup(&[5], &[5], Lookup::Add), Err(NO_MEMORY));
        t.release(0xc031)?;
        t.release(0xc013)?;
        assert_eq!(t.lookup(&[5], &[5], Lookup::Add)?, 0xc013);
        assert_eq!(t.lookup(&[6], &[6], Lookup::Add)?, 0xc031);
        Ok(())
    }
}
