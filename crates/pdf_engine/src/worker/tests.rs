//! The engine loop without PDFium (RFC 049 § 11): a fake host whose pages cost fake time and which puts
//! commands into the channel *while a unit runs*, as a person does while a search is going on.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use domain::document::{DocumentGeneration, DocumentId};
use domain::search::{SearchEvent, SearchQuery};

use super::*;

#[derive(Clone)]
struct FakeClock(Rc<Cell<u64>>);

impl Clock for FakeClock {
    fn now_us(&self) -> u64 {
        self.0.get()
    }
}

type Log = Rc<RefCell<Vec<String>>>;
/// Called with the index of the page that runs; may send commands (they arrive during that unit).
type Inject = Box<dyn FnMut(usize, &mpsc::Sender<Command>)>;

/// A host with `pages` pages of 10 ms each. `inject` is called with the page index when a page runs:
/// it may send commands (they then arrive *during* that unit).
struct FakeHost {
    clock: Rc<Cell<u64>>,
    log: Log,
    pages: usize,
    sender: mpsc::Sender<Command>,
    inject: Inject,
}

impl JobHost for FakeHost {
    fn begin(&mut self, _: &SearchRequest) -> Result<usize, SearchError> {
        Ok(self.pages)
    }

    fn page(
        &mut self,
        _: &SearchRequest,
        index: usize,
    ) -> Result<Option<PageOutcome>, SearchError> {
        self.clock.set(self.clock.get() + 10_000);
        self.log.borrow_mut().push(format!("page {index}"));
        (self.inject)(index, &self.sender);
        Ok(Some(PageOutcome::default()))
    }
}

impl Host for FakeHost {
    fn execute(&mut self, command: Command) {
        match command {
            Command::DebugSessionCount { reply } => {
                self.log.borrow_mut().push("count".to_string());
                let _ = reply.send(0);
            }
            Command::CloseDocument { id, reply } => {
                self.log.borrow_mut().push(format!("close {}", id.0));
                let _ = reply.send(true);
            }
            _ => self.log.borrow_mut().push("other".to_string()),
        }
    }
}

fn request() -> SearchRequest {
    SearchRequest {
        document_id: DocumentId(1),
        generation: DocumentGeneration(1),
        query: SearchQuery::plain("ab"),
    }
}

fn start_command(job: u64) -> (Command, SearchEvents) {
    let (sink, events) = event_channel();
    (
        Command::StartSearch {
            message: StartSearch {
                job: SearchJobId(job),
                request: request(),
            },
            sink,
        },
        events,
    )
}

fn run(
    pages: usize,
    queued: Vec<Command>,
    inject: impl FnMut(usize, &mpsc::Sender<Command>) + 'static,
) -> Vec<String> {
    let (sender, receiver) = mpsc::channel();
    let clock = Rc::new(Cell::new(0));
    let log: Log = Rc::default();
    for command in queued {
        sender.send(command).unwrap();
    }
    let mut host = FakeHost {
        clock: clock.clone(),
        log: log.clone(),
        pages,
        sender,
        inject: Box::new(inject),
    };
    serve(&mut host, &receiver, &FakeClock(clock));
    log.borrow().clone()
}

fn count_command() -> Command {
    let (reply, _rx) = oneshot::channel();
    Command::DebugSessionCount { reply }
}

#[test]
fn every_other_command_runs_before_the_next_search_unit() {
    let (start, _events) = start_command(1);
    // Queued behind the start: three other commands, then the end of the test.
    let queued = vec![
        start,
        count_command(),
        count_command(),
        count_command(),
        Command::Shutdown,
    ];
    let log = run(10, queued, |_, _| {});
    assert_eq!(
        log,
        vec!["count", "count", "count"],
        "no search unit ran before them, and Shutdown ended it"
    );
}

#[test]
fn a_command_that_arrives_during_a_unit_waits_at_most_that_unit() {
    let (start, _events) = start_command(1);
    // 10 ms pages, 50 ms budget: a unit is five pages. A command arrives during page 1.
    let log = run(10, vec![start], |index, sender| {
        if index == 1 {
            sender.send(count_command()).unwrap();
        }
        if index == 9 {
            sender.send(Command::Shutdown).unwrap();
        }
    });
    let at = log
        .iter()
        .position(|l| l == "count")
        .expect("the command ran");
    assert_eq!(
        &log[..at],
        &["page 0", "page 1", "page 2", "page 3", "page 4"],
        "it ran after the unit it arrived in, and before the next page: {log:?}"
    );
    assert_eq!(log[at + 1], "page 5");
}

#[test]
fn a_cancel_that_arrives_during_a_unit_stops_the_job_after_that_unit() {
    let (start, mut events) = start_command(5);
    let log = run(100, vec![start], |index, sender| {
        if index == 2 {
            sender
                .send(Command::CancelSearch(CancelSearch {
                    job: SearchJobId(5),
                }))
                .unwrap();
            sender.send(Command::Shutdown).unwrap();
        }
    });
    let pages = log.iter().filter(|l| l.starts_with("page")).count();
    assert_eq!(
        pages, 5,
        "the unit it arrived in was finished, no page after it: {log:?}"
    );
    match events.try_next() {
        Some(SearchEvent::Cancelled {
            job,
            pages_done,
            pages_total,
        }) => {
            assert_eq!((job, pages_done, pages_total), (SearchJobId(5), 5, 100));
        }
        other => panic!("expected Cancelled, got {other:?}"),
    }
}

#[test]
fn closing_the_document_drops_the_job_before_the_close_runs() {
    let (start, mut events) = start_command(1);
    let log = run(100, vec![start], move |index, sender| {
        if index == 0 {
            let (reply, _rx) = oneshot::channel();
            let _ = sender.send(Command::CloseDocument {
                id: DocumentId(1),
                reply,
            });
            sender.send(Command::Shutdown).unwrap();
        }
    });
    assert!(log.contains(&"close 1".to_string()));
    assert!(matches!(
        events.try_next(),
        Some(SearchEvent::Cancelled { .. })
    ));
}

#[test]
fn the_job_count_is_the_number_of_running_jobs() {
    let (start, _events) = start_command(1);
    let (sender, receiver) = mpsc::channel();
    let (reply, mut rx) = oneshot::channel();
    sender.send(start).unwrap();
    sender.send(Command::DebugSearchJobCount { reply }).unwrap();
    sender.send(Command::Shutdown).unwrap();
    let clock = Rc::new(Cell::new(0));
    let mut host = FakeHost {
        clock: clock.clone(),
        log: Rc::default(),
        pages: 10,
        sender,
        inject: Box::new(|_, _| {}),
    };
    serve(&mut host, &receiver, &FakeClock(clock));
    assert_eq!(rx.try_recv().unwrap(), Some(1));
}

#[test]
fn a_new_job_id_is_never_reused_by_clones_of_a_handle() {
    let a = EngineHandle::unavailable();
    let b = a.clone();
    let ids: Vec<u64> = (0..3)
        .flat_map(|_| {
            [
                a.start_search(request()).id.0,
                b.start_search(request()).id.0,
            ]
        })
        .collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), ids.len(), "{ids:?}");
}

#[test]
fn a_search_on_an_engine_that_is_gone_ends_its_reader() {
    let engine = EngineHandle::unavailable();
    let mut job = engine.start_search(request());
    assert!(futures_executor::block_on(job.events.next()).is_none());
}
