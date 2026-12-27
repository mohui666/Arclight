//! WineCX dlls/ntdll/unix/loadorder.c. Keep names as UTF-16 code units:
//! unpaired surrogates must survive. Rules belong to the process, including
//! late add_load_order_override calls. Hot path lookups borrow the original
//! NT path, and common wildcard candidates fit on the stack.
use alloc::{boxed::Box, vec::Vec};
use core::{ffi::c_void, slice};

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Order {
    Disabled = 1,
    Native,
    Builtin,
    NativeBuiltin,
    BuiltinNative,
    Default,
}

fn component(c: &u16) -> bool {
    matches!(c, 9 | 32 | 44)
}
fn parse(value: &[u16]) -> Order {
    let mut order = Order::Disabled;
    for token in value.split(component) {
        match (token.first(), order) {
            (Some(78 | 110), Order::Disabled) => order = Order::Native,
            (Some(66 | 98), Order::Disabled) => order = Order::Builtin,
            (Some(78 | 110), Order::Builtin) => return Order::BuiltinNative,
            (Some(66 | 98), Order::Native) => return Order::NativeBuiltin,
            _ => (),
        }
    }
    order
}
fn module(name: &[u16]) -> &[u16] {
    match name {
        [stem @ .., 46, 68 | 100, 76 | 108, 76 | 108] => stem,
        _ => name,
    }
}
fn basename(mut name: &[u16]) -> &[u16] {
    if name.get(1) == Some(&58) {
        name = &name[2..];
    }
    name.rsplit(|c| matches!(c, 47 | 92))
        .next()
        .unwrap_or_default()
}

type Compare = unsafe extern "C" fn(*const u16, *const u16, usize) -> i32;
type Registry = unsafe extern "C" fn(*mut c_void, *const u16, usize, *mut u16, usize) -> usize;

struct Rule {
    name: Vec<u16>,
    order: Order,
}
struct Rules {
    entries: Vec<Rule>,
    compare: Compare,
}
impl Rules {
    fn locate(&self, needle: &[u16]) -> Result<usize, usize> {
        self.entries.binary_search_by(|rule| {
            let count = needle.len().min(rule.name.len());
            if count == 0 {
                return rule.name.len().cmp(&needle.len());
            }
            // SAFETY: wine compares at most count code units from each buffer.
            let cmp = unsafe { (self.compare)(rule.name.as_ptr(), needle.as_ptr(), count) };
            cmp.cmp(&0).then_with(|| rule.name.len().cmp(&needle.len()))
        })
    }
    fn get(&self, name: &[u16]) -> Option<Order> {
        self.locate(name).ok().map(|i| self.entries[i].order)
    }
    fn feed(&mut self, input: &[u16]) {
        for set in input.split(|c| *c == 59) {
            let Some(split) = set.iter().position(|c| *c == 61) else {
                continue;
            };
            let order = parse(&set[split + 1..]);
            for word in set[..split].split(component).filter(|s| !s.is_empty()) {
                let key = module(word);
                match self.locate(key) {
                    Ok(i) => self.entries[i].order = order,
                    Err(i) => {
                        let mut name = Vec::new();
                        if name.try_reserve_exact(key.len()).is_err()
                            || self.entries.try_reserve(1).is_err()
                        {
                            return;
                        }
                        name.extend_from_slice(key);
                        self.entries.insert(i, Rule { name, order });
                    }
                }
            }
        }
    }
}

fn resolve(
    path: &[u16],
    system: bool,
    main_loaded: bool,
    mut lookup: impl FnMut(&[u16]) -> Option<Order>,
    resource: impl FnOnce() -> Option<Order>,
) -> Order {
    let path = path.split(|c| *c == 0).next().unwrap_or_default();
    let path = if path.len() > 4 {
        path.strip_prefix(&[92, 63, 63, 92]).unwrap_or(path)
    } else {
        path
    };
    let full = module(path);
    let file = basename(full);
    if let Some(v) = lookup(if system { file } else { full }) {
        return v;
    }
    let mut stack = [0u16; 320];
    let mut long = Vec::new();
    let wildcard = if file.len() < stack.len() {
        stack[0] = 42;
        stack[1..=file.len()].copy_from_slice(file);
        Some(&stack[..=file.len()])
    } else if long.try_reserve_exact(file.len() + 1).is_ok() {
        long.push(42);
        long.extend_from_slice(file);
        Some(long.as_slice())
    } else {
        None
    };
    if let Some(v) = wildcard.and_then(&mut lookup) {
        return v;
    }
    if system {
        return Order::Default;
    }
    if file.len() != full.len()
        && let Some(v) = lookup(file)
    {
        return v;
    }
    if !main_loaded {
        return Order::NativeBuiltin;
    }
    resource().unwrap_or(Order::Default)
}

#[repr(C)]
struct Query {
    rules: *const Rules,
    standard: *mut c_void,
    application: *mut c_void,
    read: Registry,
    path: *const u16,
    length: usize,
    version: *const u8,
    bytes: usize,
    system: u32,
    main_loaded: u32,
    native: u32,
}

#[unsafe(no_mangle)]
extern "C" fn arc_order_new(compare: Compare) -> *mut Rules {
    Box::into_raw(Box::new(Rules {
        entries: Vec::new(),
        compare,
    }))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_order_feed(rules: *mut Rules, input: *const u16, len: usize) {
    if rules.is_null() || input.is_null() || len == 0 || len > u32::MAX as usize {
        return;
    }
    // SAFETY: the adapter serializes writers and supplies an immutable
    // WCHAR buffer of exactly len units. All stored names are copied.
    unsafe { (&mut *rules).feed(slice::from_raw_parts(input, len)) };
}

#[unsafe(no_mangle)]
unsafe extern "C" fn arc_order_resolve(q: &Query) -> Order {
    if q.path.is_null() || q.length > u16::MAX as usize / 2 {
        return Order::Default;
    }
    // SAFETY: C owns the UNICODE_STRING and holds the shared lock on the
    // table throughout this synchronous call. Neither can be changed here.
    let (path, rules) = unsafe { (slice::from_raw_parts(q.path, q.length), q.rules.as_ref()) };
    let lookup = |name: &[u16]| {
        if let Some(v) = rules.and_then(|r| r.get(name)) {
            return Some(v);
        }
        for key in [q.application, q.standard] {
            if key.is_null() || name.len() > u16::MAX as usize / 2 {
                continue;
            }
            let mut buffer = [0u16; 34];
            // SAFETY: registry callback writes at most buffer.len() units.
            // It reads a counted name, no NUL terminator is required.
            let len = unsafe {
                (q.read)(
                    key,
                    name.as_ptr(),
                    name.len(),
                    buffer.as_mut_ptr(),
                    buffer.len(),
                )
            };
            if let Some(value) = buffer.get(..len) {
                let value = value.split(|ch| *ch == 0).next().unwrap_or_default();
                return Some(parse(value));
            }
        }
        None
    };
    let resource = || {
        if q.native == 0 {
            return None;
        }
        if q.bytes == 0 {
            return Some(Order::NativeBuiltin);
        }
        if q.version.is_null() || q.bytes > u32::MAX as usize {
            return None;
        }
        // SAFETY: Wine's PE mapping remains pinned until the loader returns.
        // This is the length of the entire version resource, before parsing.
        super::version::vendor(unsafe { slice::from_raw_parts(q.version, q.bytes) })
    };
    resolve(path, q.system != 0, q.main_loaded != 0, lookup, resource)
}
