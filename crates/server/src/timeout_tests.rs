use super::*;
use std::collections::BTreeMap;

#[test]
fn separate_clocks_and_equal_deadlines() -> Result<(), &'static str> {
    let mut q = Timers::new();
    assert_eq!(q.wait(100, 100, -1), -1);
    assert_eq!(q.wait(100, 100, 160000), 160000);
    q.schedule(-50, 1).ok_or("insert")?;
    q.schedule(500, 2).ok_or("insert")?;
    q.schedule(500, 3).ok_or("insert")?;
    assert_eq!(q.wait(450, 40, 7), 7);
    assert_eq!(q.wait(450, 40, -1), 10);
    assert_eq!(q.wait(495, 40, -1), 5);
    assert_eq!(q.wait(400, 49, -1), 1);
    assert_eq!(q.wait(600, 51, -1), 0);
    assert_eq!(q.due(600, 51), Some(3));
    assert_eq!(q.due(600, 51), Some(2));
    assert_eq!(q.due(600, 51), Some(1));
    assert!(q.due(600, 51).is_none());
    Ok(())
}

#[test]
fn cancellation_slot_reuse_and_extremes() -> Result<(), &'static str> {
    let mut q = Timers::new();
    let token = q.schedule(i64::MAX, 30).ok_or("insert")?;
    assert!(!q.cancel(token, 6));
    assert!(q.cancel(token, 30));
    assert!(!q.cancel(token, 30));
    let second = q.schedule(55, 6).ok_or("insert")?;
    assert_eq!(token, second);
    assert!(!q.cancel(token, 30));
    assert_eq!(q.due(55, 0), Some(6));
    assert!(!q.cancel(second, 6));
    assert!(!q.cancel(usize::MAX, 30));
    q.schedule(i64::MIN, 12).ok_or("insert")?;
    assert_eq!(q.wait(0, 0, -1), i64::MAX);
    assert_eq!(q.due(0, i64::MAX as u64), None);
    assert_eq!(q.due(0, i64::MIN.unsigned_abs()), Some(12));
    Ok(())
}

#[test]
fn mixed_operations_match_ordered_reference() -> Result<(), &'static str> {
    // Compare the indexed heaps against a separate ordered model with
    // frequent duplicates and wall clock changes in both directions.
    let mut q = Timers::new();
    let mut entries = BTreeMap::new();
    let mut seed = 0xc0446cbd_u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut mono = 1_u64;
    for cookie in 1..=40000usize {
        let wall = (mono + 4000).saturating_sub(u64::from(random() % 400));
        let delta = u64::from(random() % 512);
        let deadline = if random() & 1 == 0 {
            (wall + delta) as i64
        } else {
            -((mono + delta) as i64)
        };
        let token = q.schedule(deadline, cookie).ok_or("insert")?;
        entries.insert(cookie, (token, deadline));
        if random() % 3 == 0
            && let Some((k, (token, _))) = entries
                .iter()
                .nth(random() as usize % entries.len())
                .map(|(k, v)| (*k, *v))
        {
            assert!(q.cancel(token, k));
            entries.remove(&k);
        }
        if cookie % 4 == 0 {
            mono += u64::from(random() % 25);
            let mut due = Vec::new();
            let mut remaining = None;
            for (&k, &(_, d)) in &entries {
                let now = if d > 0 { wall } else { mono };
                if d.unsigned_abs() <= now {
                    due.push((d <= 0, d.unsigned_abs(), Reverse(k)));
                } else {
                    let diff = d.unsigned_abs() - now;
                    remaining = Some(remaining.map_or(diff, |t: u64| t.min(diff)));
                }
            }
            due.sort_unstable();
            for (_, _, Reverse(k)) in due {
                assert_eq!(q.due(wall, mono), Some(k));
                entries.remove(&k);
            }
            assert_eq!(q.due(wall, mono), None);
            assert_eq!(q.wait(wall, mono, -1), remaining.map_or(-1, |n| n as i64));
        }
    }
    Ok(())
}
