//! A value that is reported often and acted on once it has stopped changing: the pure
//! [`domain::settle::Settle`] machine with a clock and a waiting task around it (RFC 041 § 5.3, § 5.7).
//!
//! Used for the window's size (written to the settings after 1 s of quiet) and for the page area's size
//! (the layout follows it after 200 ms of quiet). The task sleeps exactly until the value could be
//! settled and ends when nothing is pending; a burst of reports starts one task, not one per report.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use dioxus::document::eval;
use dioxus::prelude::*;

use domain::settle::Settle;

/// What a reporter remembers between reports: the clock the machine counts on, the machine, and
/// whether a task is already waiting for it.
pub(super) struct SettleWatch<T> {
    started: Instant,
    settle: Settle<T>,
    waiting: bool,
}

impl<T: Clone + PartialEq> SettleWatch<T> {
    /// A watch that settles after `quiet_ms` without a change.
    pub(super) fn shared(quiet_ms: u64) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            started: Instant::now(),
            settle: Settle::new(quiet_ms),
            waiting: false,
        }))
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// A timer, in the web view (the app has no other one). `false` when it could not be waited for.
async fn sleep_ms(ms: u64) -> bool {
    eval(&format!(
        "await new Promise(r => setTimeout(r, {ms})); return 0;"
    ))
    .join::<u32>()
    .await
    .is_ok()
}

/// One report of `value`. `on_settled` is called, once per settled value, with the value that the
/// reports stopped on. With `first_at_once` the very first report is settled at once (there is nothing
/// to settle against) and handed to `on_settled` before this returns.
pub(super) fn report<T>(
    watch: &Rc<RefCell<SettleWatch<T>>>,
    value: T,
    first_at_once: bool,
    on_settled: Rc<dyn Fn(T)>,
) where
    T: Clone + PartialEq + 'static,
{
    let adopted = {
        let mut w = watch.borrow_mut();
        let now = w.now_ms();
        if first_at_once && w.settle.latest().is_none() {
            w.settle.adopt(now, value.clone());
            true
        } else {
            w.settle.report(now, value.clone());
            false
        }
    };
    if adopted {
        on_settled(value);
        return;
    }
    let start_waiter = !std::mem::replace(&mut watch.borrow_mut().waiting, true);
    if !start_waiter {
        return;
    }
    let watch = Rc::clone(watch);
    spawn(async move {
        loop {
            let wait = {
                let w = watch.borrow();
                w.settle.wait_ms(w.now_ms())
            };
            // Nothing pending, or the timer failed: stop waiting; the next report starts a new wait.
            let Some(ms) = wait else {
                watch.borrow_mut().waiting = false;
                return;
            };
            if !sleep_ms(ms).await {
                watch.borrow_mut().waiting = false;
                return;
            }
            let due = {
                let mut w = watch.borrow_mut();
                let now = w.now_ms();
                w.settle.due(now)
            };
            if let Some(settled) = due {
                on_settled(settled);
            }
        }
    });
}
