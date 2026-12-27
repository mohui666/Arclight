use super::*;
use std::thread;
#[test]
fn apc_priority_and_index() {
    let sem = Slot::new(SEMAPHORE, 0, 2);
    let auto = Slot::new(AUTO_EVENT, 1, 0);
    let alert = Slot::new(MANUAL_EVENT, 1, 0);
    let objects = [&sem, &auto];
    for mode in [Wait::All, Wait::Any] {
        assert_eq!(attempt(&objects, mode, Some(&alert), 1).status, USER_APC);
        assert_eq!(auto.low(), 1);
    }
    assert_eq!(alert.reset_event(), 1);
    assert_eq!(attempt(&objects, Wait::Any, Some(&alert), 1).status, 1);
    assert_eq!(auto.low(), 0);
    assert_eq!(attempt(&objects, Wait::Any, None, 1).status, PENDING);
    assert_eq!(sem.release_semaphore(2), Ok(0));
    assert_eq!(sem.release_semaphore(u32::MAX), Err(SEMAPHORE_LIMIT));
    assert_eq!(sem.low(), 2);
    assert_eq!(attempt(&objects, Wait::All, None, 1).park, 1);
    assert_eq!(sem.low(), 2);
}

#[test]
fn lost_race_preserves_recursion_abandonment_and_wakeups() {
    let owned = Slot::new(MUTEX, 9, 3);
    let abandoned = Slot::new(MUTEX, OWNER_DIED, 0);
    let sem = Slot::new(SEMAPHORE, 1, 3);
    let automatic = Slot::new(AUTO_EVENT, 1, 0);
    let contended = Slot::new(MUTEX, 73, 1);
    // Bypass the observation pass: another process just won the last slot.
    let result = collect_all(&[&owned, &abandoned, &sem, &automatic, &contended], 9, 0);
    assert_eq!(result, Attempt::pending(4, 0b1110));
    assert_eq!((owned.low(), owned.high()), (9, 3));
    assert_eq!((abandoned.low(), abandoned.high()), (OWNER_DIED, 0));
    assert_eq!((sem.low(), automatic.low()), (1, 1));
    assert_eq!((contended.low(), contended.high()), (73, 1));
    let rotated = collect_all(&[&sem, &contended, &abandoned, &owned, &automatic], 9, 2);
    assert_eq!(rotated, Attempt::pending(1, 0b10101));
    assert_eq!((owned.low(), owned.high()), (9, 3));
    assert_eq!((abandoned.low(), abandoned.high()), (OWNER_DIED, 0));
    assert_eq!((sem.low(), automatic.low()), (1, 1));
    assert_eq!(
        attempt(&[&owned, &abandoned], Wait::All, None, 9).status,
        ABANDONED
    );
    assert_eq!((owned.high(), abandoned.high()), (4, 1));
    assert!(owned.abandon(9));
    assert_eq!(attempt(&[&owned], Wait::Any, None, 73).status, ABANDONED);
    assert_eq!(owned.release_mutex(9), Err(MUTANT_NOT_OWNED));
    assert_eq!(owned.release_mutex(73), Ok(1));
    assert_eq!(owned.low(), 0);
}

#[test]
fn exactly_one_concurrent_winner_per_permit() {
    let sem = Slot::new(SEMAPHORE, 20_000, 20_000);
    let winners = AtomicU32::new(0);
    thread::scope(|scope| {
        for tid in 1..=4 {
            let sem = &sem;
            let winners = &winners;
            scope.spawn(move || {
                while attempt(&[sem], Wait::Any, None, tid).status == 0 {
                    winners.fetch_add(1, SeqCst);
                }
            });
        }
    });
    assert_eq!(sem.low(), 0);
    assert_eq!(winners.load(SeqCst), 20_000);
}

#[test]
fn bounds_and_manual_signals() {
    let manual = Slot::new(MANUAL_SERVER, 1, 0);
    let objects = [&manual; MAX_WAIT];
    for _ in 0..3 {
        assert_eq!(attempt(&objects, Wait::All, None, 2).status, 0);
    }
    assert_eq!(manual.low(), 1);
    assert_eq!(
        attempt(&[&manual; MAX_WAIT + 1], Wait::Any, None, 2).status,
        INVALID_PARAMETER
    );
    let recursive = Slot::new(MUTEX, 5, i32::MAX as u32);
    assert_eq!(
        attempt(&[&recursive], Wait::Any, None, 5).status,
        MUTANT_LIMIT
    );
    assert_eq!(recursive.high(), i32::MAX as u32);
}
