use super::*;
use std::ptr;

fn sample(id: usize, access: u32) -> Entry {
    Entry {
        object: ptr::without_provenance_mut(id + 1),
        access,
    }
}

#[test]
fn tags_flags_references_and_reuse() -> Result<(), &'static str> {
    let mut t = Table::new(0).ok_or("table")?;
    assert_eq!(t.entries.len(), MIN);
    for h in [0, 1, 2, 3, u32::MAX, 0x7fff_ffff] {
        assert_eq!(t.lookup(h), None);
        assert_eq!(t.flags(h, 3, 3), None);
    }
    let e = sample(4, 0x10205);
    assert_eq!(t.allocate(e), Some(4));
    assert_eq!(t.allocate(e), Some(8));
    assert_eq!(t.lookup(7), Some(e));
    assert_eq!(t.flags(5, !0, 3), Some(0));
    assert_eq!(t.flags(4, 2, 0), Some(3));
    assert_eq!(t.lookup(4).map(|s| s.access), Some(e.access | INHERIT));
    assert!(t.take(4, sample(10, 0).object).is_none());
    assert!(t.take(6, e.object).is_some());
    assert!(t.take(4, e.object).is_none());
    assert_eq!(t.allocate(sample(99, 0)), Some(4));
    assert_eq!(t.lookup(4), Some(sample(99, 0)));
    assert_eq!(t.live, 2);
    Ok(())
}

#[test]
fn sparse_inheritance_matches_handles_with_no_duplicate_grabs() -> Result<(), &'static str> {
    let mut parent = Table::new(0).ok_or("parent")?;
    for i in 0..4097 {
        let rights = match i {
            33 | 1024 | 4096 => INHERIT | PROTECT,
            _ => 1,
        };
        assert_eq!(parent.allocate(sample(i, rights)), Some(handle(i)));
    }
    let mut child = Table::new(parent.entries.len()).ok_or("child")?;
    child.inherit(
        &parent,
        Some((
            &[handle(4096), handle(4096), 0, u32::MAX, handle(0)],
            &[0, handle(33) | 2, handle(33)],
        )),
    );
    assert_eq!(child.live, 2);
    assert_eq!(child.lookup(handle(1024)), None);
    assert_eq!(child.lookup(handle(4096)), parent.lookup(handle(4096)));
    assert_eq!(child.allocate(sample(0, 0)), Some(4));
    let mut all = Table::new(parent.entries.len()).ok_or("all")?;
    all.inherit(&parent, None);
    assert_eq!(all.live, 3);
    assert_eq!(all.lookup(handle(1024)), parent.lookup(handle(1024)));
    assert_eq!(all.flags(handle(1024), 3, 0), Some(3));
    assert_ne!(all.lookup(handle(1024)), parent.lookup(handle(1024)));
    assert!(Table::new(LIMIT + 1).is_none());
    Ok(())
}

#[test]
fn last_free_bit_at_every_level() -> Result<(), &'static str> {
    for limit in [32, 63, 64, 65, 4095, 4096, 4097, 262145, LIMIT] {
        let mut free = Free::new(limit).ok_or("bitmap")?;
        for i in 0..limit {
            free.occupy(i);
        }
        assert_eq!(free.first(), None);
        free.vacant(limit - 1);
        free.vacant(17);
        assert_eq!(free.first(), Some(17));
        free.occupy(17);
        assert_eq!(free.first(), Some(limit - 1));
        assert_eq!(free.next_used(limit - 1, limit), None);
    }
    Ok(())
}

#[test]
fn churn_matches_lowest_slot_reference() -> Result<(), &'static str> {
    let mut t = Table::new(32).ok_or("table")?;
    let mut live = std::collections::BTreeMap::new();
    let mut vacant = (0..16_384).collect::<std::collections::BTreeSet<_>>();
    let mut seed = 513u32;
    for step in 0..160_000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let i = (seed >> 8) as usize % 16_384;
        if let Some(e) = live.remove(&i) {
            assert_eq!(t.lookup(handle(i)), Some(e));
            assert_eq!(t.take(handle(i), e.object), Some(e));
            vacant.insert(i);
        } else if let Some(i) = vacant.pop_first() {
            let e = sample(step, seed);
            assert_eq!(t.allocate(e), Some(handle(i)));
            live.insert(i, e);
        }
        assert_eq!(t.live, live.len());
        if step % 4096 == 0 {
            let mut cursor = 0;
            for (&i, &e) in &live {
                assert_eq!(t.free.next_used(cursor, t.end), Some(i));
                assert_eq!(t.lookup(handle(i)), Some(e));
                cursor = i + 1;
            }
            assert_eq!(t.free.next_used(cursor, t.end), None);
        }
    }
    for (i, e) in live.into_iter().rev() {
        assert_eq!(t.take(handle(i), e.object), Some(e));
    }
    assert_eq!(t.live, 0);
    assert_eq!(t.entries.len(), MIN);
    Ok(())
}
