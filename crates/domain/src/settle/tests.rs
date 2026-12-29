use super::*;

#[test]
fn nothing_is_due_before_the_first_report() {
    let mut s: Settle<(u32, u32)> = Settle::new(1000);
    assert_eq!(s.due(0), None);
    assert_eq!(s.due(10_000), None);
    assert_eq!(s.wait_ms(10_000), None);
    assert_eq!(s.latest(), None);
}

#[test]
fn a_value_is_due_after_the_quiet_time_and_only_once() {
    let mut s = Settle::new(1000);
    s.report(0, (1200u32, 800u32));
    assert_eq!(s.due(999), None);
    assert_eq!(s.due(1000), Some((1200, 800)));
    assert_eq!(s.due(1001), None, "handed out once");
    assert_eq!(s.due(60_000), None);
    assert_eq!(s.wait_ms(60_000), None, "nothing left to wait for");
}

#[test]
fn a_change_during_the_wait_restarts_it() {
    let mut s = Settle::new(200);
    s.report(0, 1000u32);
    s.report(150, 1010);
    assert_eq!(
        s.due(250),
        None,
        "200 ms after the first report, but the value changed at 150"
    );
    assert_eq!(s.wait_ms(250), Some(100));
    assert_eq!(s.due(350), Some(1010), "the settled value is the last one");
}

#[test]
fn equal_reports_do_not_restart_the_wait_and_are_not_a_change() {
    let mut s = Settle::new(1000);
    s.report(0, 7u32);
    s.report(500, 7);
    s.report(900, 7);
    assert_eq!(
        s.due(1000),
        Some(7),
        "the wait ran from the first report of this value"
    );
    s.report(1500, 7);
    assert_eq!(
        s.due(9000),
        None,
        "the same value again is not a change: not due again"
    );
}

#[test]
fn a_burst_of_one_hundred_reports_in_a_second_is_due_once() {
    let mut s = Settle::new(1000);
    let mut handed_out = 0;
    for i in 0..100u64 {
        let now = i * 10; // 0..990 ms
        s.report(now, (1000 + i as u32, 700u32));
        if s.due(now).is_some() {
            handed_out += 1;
        }
    }
    assert_eq!(handed_out, 0, "nothing while it is still changing");
    // then it stops
    assert_eq!(s.due(990 + 999), None);
    assert_eq!(s.due(990 + 1000), Some((1099, 700)));
    assert_eq!(s.due(990 + 5000), None);
}

#[test]
fn a_new_value_after_a_settled_one_is_due_again() {
    let mut s = Settle::new(200);
    s.report(0, 1u32);
    assert_eq!(s.due(200), Some(1));
    s.report(5000, 2);
    assert_eq!(s.wait_ms(5000), Some(200));
    assert_eq!(s.due(5200), Some(2));
}

#[test]
fn a_change_back_to_the_settled_value_is_still_a_change() {
    // 1 -> settled; 2 reported; 1 reported again before 2 settled: the value is "1", but it
    // changed twice, so the machine hands it out again (the caller compares with what it stored).
    let mut s = Settle::new(200);
    s.report(0, 1u32);
    assert_eq!(s.due(200), Some(1));
    s.report(300, 2);
    s.report(350, 1);
    assert_eq!(s.due(549), None);
    assert_eq!(s.due(550), Some(1));
}

#[test]
fn the_wait_is_never_negative() {
    let mut s = Settle::new(100);
    s.report(0, 1u8);
    assert_eq!(s.wait_ms(100), Some(0));
    assert_eq!(s.wait_ms(10_000), Some(0));
}

#[test]
fn an_adopted_value_is_settled_at_once_and_a_change_waits_as_usual() {
    let mut s = Settle::new(200);
    s.adopt(0, 1200u32);
    assert_eq!(
        s.due(0),
        None,
        "adopting hands nothing out: the caller has the value"
    );
    assert_eq!(s.wait_ms(0), None);
    assert_eq!(s.latest(), Some(&1200));
    s.report(10, 1200);
    assert_eq!(s.wait_ms(10), None, "the same value is not a change");
    s.report(20, 1300);
    assert_eq!(s.due(219), None);
    assert_eq!(s.due(220), Some(1300));
}
