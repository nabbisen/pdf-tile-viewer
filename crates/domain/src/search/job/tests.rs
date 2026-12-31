use super::*;

#[test]
fn gate_lets_the_first_through_and_then_one_per_interval() {
    let mut gate = ProgressGate::new(100);
    assert!(gate.allow(5), "the first goes at once");
    assert!(!gate.allow(5));
    assert!(!gate.allow(50));
    assert!(!gate.allow(104), "99 ms after the last one is too early");
    assert!(gate.allow(105), "exactly the interval later is allowed");
    assert!(!gate.allow(150));
    assert!(gate.allow(1_000));
}

#[test]
fn gate_never_allows_more_than_ten_in_a_second() {
    let mut gate = ProgressGate::for_search();
    let allowed = (0..=1_000).filter(|ms| gate.allow(*ms)).count();
    assert_eq!(
        allowed, 11,
        "0, 100, ..., 1000: the first at once, then one per 100 ms"
    );
    let mut gate = ProgressGate::for_search();
    let in_window = (0..1_000).filter(|ms| gate.allow(*ms)).count();
    assert!(
        in_window <= 10,
        "at most ten in any second, got {in_window}"
    );
}

#[test]
fn gate_survives_a_clock_that_stands_still_or_goes_back() {
    let mut gate = ProgressGate::new(100);
    assert!(gate.allow(500));
    assert!(
        !gate.allow(400),
        "an earlier time is not 'a long time later'"
    );
}

#[test]
fn only_progress_is_not_terminal() {
    let job = SearchJobId(1);
    let progress = SearchEvent::Progress(SearchProgress {
        job,
        pages_done: 1,
        pages_total: 2,
        matches_so_far: 0,
    });
    assert!(!progress.is_terminal());
    assert!(
        SearchEvent::Cancelled {
            job,
            pages_done: 1,
            pages_total: 2
        }
        .is_terminal()
    );
    assert!(
        SearchEvent::Finished {
            job,
            result: Err(SearchError::DocumentNotOpen)
        }
        .is_terminal()
    );
}

/// RFC 049 § 3.5: the message types hold plain data. A scan of the code of this file (not its tests, not
/// its comments) for the things a message must not contain.
#[test]
fn message_types_hold_plain_data_only() {
    let source = include_str!("../job.rs");
    let code: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .take_while(|line| !line.contains("#[cfg(test)]"))
        .collect::<Vec<_>>()
        .join(" ");
    for forbidden in [
        "Arc<", "Rc<", "Mutex", "RwLock", "Sender", "Receiver", "oneshot", "mpsc", "Waker", "dyn ",
        "Fn(", "FnMut", "FnOnce", "Callback", "Signal<", "RefCell",
    ] {
        assert!(
            !code.contains(forbidden),
            "a message type of the search job must be plain data; found `{forbidden}`"
        );
    }
    // The scan itself must be able to see something: it finds the types it protects.
    assert!(code.contains("pub struct StartSearch") && code.contains("pub enum SearchEvent"));
}
