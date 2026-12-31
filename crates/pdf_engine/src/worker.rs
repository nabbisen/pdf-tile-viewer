//! Serialized engine worker (RFC 004 §8, ADR §3.4).
//!
//! PDFium is not thread-safe, so all engine calls are executed on one
//! dedicated OS thread that owns the [`PdfEngine`]. UI/services interact
//! only through [`EngineHandle`], which sends commands over a channel and
//! returns runtime-agnostic `oneshot` futures (no Tokio dependency, works
//! under the Dioxus desktop runtime and plain `block_on`-style tests).
//!
//! Native PDFium handles never cross this boundary; every reply is built
//! from `domain` types and carries `document_id` + `generation` so callers
//! can discard stale results (Appendix A §8).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use domain::document::{DocumentError, DocumentId, DocumentPassword, DocumentSession};
use domain::navigation::{
    DocumentOutline, DocumentOutlineRequest, NavigationError, PageLinkSet, PageLinksRequest,
};
use domain::render::{RenderError, RenderPageRequest, RenderedPageImage};
use domain::search::{
    CancelSearch, SEARCH_UNIT_BUDGET_MS, SearchError, SearchHighlightSet, SearchJobId,
    SearchRequest, SearchResultSet, StartSearch,
};
use domain::text::{PageTextLayer, TextLayerError, TextLayerRequest};
use futures_channel::oneshot;

use crate::engine::PdfEngine;
use crate::loader::{self, PdfiumLoadError, PdfiumLoadReport};
use crate::navigation;
use crate::render;
use crate::search;
use crate::search::PageOutcome;
use crate::search_job::{Clock, EventSink, JobHost, JobTable, RealClock, event_channel};
use crate::text_layer;

pub use crate::search_job::SearchEvents;

/// Commands executed sequentially on the engine thread.
enum Command {
    OpenDocument {
        path: PathBuf,
        password: Option<DocumentPassword>,
        reply: oneshot::Sender<Result<DocumentSession, DocumentError>>,
    },
    CloseDocument {
        id: DocumentId,
        reply: oneshot::Sender<bool>,
    },
    RenderPage {
        request: RenderPageRequest,
        reply: oneshot::Sender<Result<RenderedPageImage, RenderError>>,
    },
    SearchDocument {
        request: SearchRequest,
        reply: oneshot::Sender<Result<SearchResultSet, SearchError>>,
    },
    SearchDocumentWithHighlights {
        request: SearchRequest,
        reply: oneshot::Sender<Result<(SearchResultSet, SearchHighlightSet), SearchError>>,
    },
    ExtractPageTextLayer {
        request: TextLayerRequest,
        reply: oneshot::Sender<Result<PageTextLayer, TextLayerError>>,
    },
    ExtractDocumentOutline {
        request: DocumentOutlineRequest,
        reply: oneshot::Sender<Result<DocumentOutline, NavigationError>>,
    },
    ExtractPageLinks {
        request: PageLinksRequest,
        reply: oneshot::Sender<Result<PageLinkSet, NavigationError>>,
    },
    /// RFC 049: a search as a job. The sink is this process's end of the job's event slot; the message
    /// itself is plain data.
    StartSearch {
        message: StartSearch,
        sink: EventSink,
    },
    CancelSearch(CancelSearch),
    DebugSessionCount {
        reply: oneshot::Sender<usize>,
    },
    DebugSearchJobCount {
        reply: oneshot::Sender<usize>,
    },
    DebugSetSearchUnitBudget {
        micros: u64,
    },
    Shutdown,
}

/// A started search: its name and the reader of its events (RFC 049).
pub struct SearchJob {
    pub id: SearchJobId,
    pub events: SearchEvents,
}

/// Error returned when the engine thread is gone (channel closed).
///
/// Callers map this onto their own `EngineUnavailable`-style variants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EngineGone;

impl std::fmt::Display for EngineGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PDF engine worker is not available")
    }
}

impl std::error::Error for EngineGone {}

/// Cloneable handle to the serialized engine worker.
///
/// Dropping the last clone does not stop the thread; call
/// [`EngineHandle::shutdown`] (or let process exit reap it) — the vertical
/// slice keeps one handle alive for the app lifetime (RFC 005).
#[derive(Clone)]
pub struct EngineHandle {
    sender: mpsc::Sender<Command>,
    pub load_report: PdfiumLoadReport,
    /// Identity token — two clones of the same handle share this Arc.
    identity: std::sync::Arc<()>,
    /// The next search job id; clones of a handle share it, so ids never repeat.
    next_job: Arc<AtomicU64>,
}

impl PartialEq for EngineHandle {
    /// Two handles are equal when they share the same identity Arc.
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.identity, &other.identity)
    }
}

impl EngineHandle {
    /// Spawn the engine thread, binding PDFium from `library_dir`.
    ///
    /// Binding happens on the worker thread itself so that every PDFium
    /// call — including `FPDF_InitLibrary` via the first bind — stays on
    /// one thread.
    pub fn spawn(library_dir: PathBuf) -> Result<(Self, EngineThread), PdfiumLoadError> {
        let (sender, receiver) = mpsc::channel::<Command>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<PdfiumLoadReport, PdfiumLoadError>>();

        let join = std::thread::Builder::new()
            .name("pdf-engine".to_string())
            .spawn(move || {
                let (pdfium, report) = match loader::bind_from_dir(&library_dir) {
                    Ok(ok) => ok,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(report));
                serve(
                    &mut PdfiumHost(PdfEngine::new(pdfium)),
                    &receiver,
                    &RealClock::new(),
                );
            })
            .expect("failed to spawn pdf-engine thread");

        let load_report = ready_rx
            .recv()
            .map_err(|_| PdfiumLoadError::BindFailed("engine thread died".to_string()))??;

        Ok((
            EngineHandle {
                sender,
                load_report,
                identity: std::sync::Arc::new(()),
                next_job: Arc::new(AtomicU64::new(1)),
            },
            EngineThread { join },
        ))
    }

    /// A handle with no worker behind it: every request fails with [`EngineGone`].
    ///
    /// For callers that need the services' cache logic without PDFium (tests of
    /// `app_services`); it never binds or spawns anything.
    ///
    /// **Test support only**: not part of the engine's public contract, hidden from the docs.
    #[doc(hidden)]
    pub fn unavailable() -> Self {
        let (sender, _receiver) = mpsc::channel::<Command>();
        EngineHandle {
            sender,
            load_report: PdfiumLoadReport {
                resolved_dir: PathBuf::new(),
                version: None,
            },
            identity: std::sync::Arc::new(()),
            next_job: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn open_document(
        &self,
        path: PathBuf,
    ) -> impl std::future::Future<
        Output = Result<Result<DocumentSession, DocumentError>, EngineGone>,
    > + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::OpenDocument {
            path,
            password: None,
            reply,
        });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn open_document_with_password(
        &self,
        path: PathBuf,
        password: DocumentPassword,
    ) -> impl std::future::Future<
        Output = Result<Result<DocumentSession, DocumentError>, EngineGone>,
    > + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::OpenDocument {
            path,
            password: Some(password),
            reply,
        });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn debug_session_count(
        &self,
    ) -> impl std::future::Future<Output = Result<usize, EngineGone>> + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::DebugSessionCount { reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn close_document(
        &self,
        id: DocumentId,
    ) -> impl std::future::Future<Output = Result<bool, EngineGone>> + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::CloseDocument { id, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn render_page(
        &self,
        request: RenderPageRequest,
    ) -> impl std::future::Future<
        Output = Result<Result<RenderedPageImage, RenderError>, EngineGone>,
    > + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::RenderPage { request, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    /// Starts a search as a job (RFC 049): the engine searches in units of at most 50 ms and between
    /// units serves every other request, so a render waits at most one unit. Read the events from the
    /// returned job; the last one is `Finished` or `Cancelled`. If the engine is gone the reader ends
    /// with `None`.
    pub fn start_search(&self, request: SearchRequest) -> SearchJob {
        let id = SearchJobId(self.next_job.fetch_add(1, Ordering::Relaxed));
        let (sink, events) = event_channel();
        // A send that fails drops the command and with it the sink: the reader then ends.
        let _ = self.sender.send(Command::StartSearch {
            message: StartSearch { job: id, request },
            sink,
        });
        SearchJob { id, events }
    }

    /// Stops a search job; it is seen within one unit, and the job ends with `Cancelled`. A job that
    /// has ended already ignores it.
    pub fn cancel_search(&self, job: SearchJobId) {
        let _ = self
            .sender
            .send(Command::CancelSearch(CancelSearch { job }));
    }

    /// The number of running search jobs (a debug count, like `debug_session_count`).
    pub fn debug_search_job_count(
        &self,
    ) -> impl std::future::Future<Output = Result<usize, EngineGone>> + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::DebugSearchJobCount { reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    /// Changes the time budget of a search unit; the engine takes it up before the next command.
    ///
    /// **Test and measurement support only**: not part of the engine's public contract.
    #[doc(hidden)]
    pub fn debug_set_search_unit_budget(&self, budget: Duration) {
        let micros = u64::try_from(budget.as_micros()).unwrap_or(u64::MAX);
        let _ = self
            .sender
            .send(Command::DebugSetSearchUnitBudget { micros });
    }

    pub fn search_document(
        &self,
        request: SearchRequest,
    ) -> impl std::future::Future<Output = Result<Result<SearchResultSet, SearchError>, EngineGone>>
    + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self.sender.send(Command::SearchDocument { request, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn search_document_with_highlights(
        &self,
        request: SearchRequest,
    ) -> impl std::future::Future<
        Output = Result<Result<(SearchResultSet, SearchHighlightSet), SearchError>, EngineGone>,
    > + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self
            .sender
            .send(Command::SearchDocumentWithHighlights { request, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn extract_page_text_layer(
        &self,
        request: TextLayerRequest,
    ) -> impl std::future::Future<Output = Result<Result<PageTextLayer, TextLayerError>, EngineGone>>
    + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self
            .sender
            .send(Command::ExtractPageTextLayer { request, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn extract_document_outline(
        &self,
        request: DocumentOutlineRequest,
    ) -> impl std::future::Future<
        Output = Result<Result<DocumentOutline, NavigationError>, EngineGone>,
    > + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self
            .sender
            .send(Command::ExtractDocumentOutline { request, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    pub fn extract_page_links(
        &self,
        request: PageLinksRequest,
    ) -> impl std::future::Future<Output = Result<Result<PageLinkSet, NavigationError>, EngineGone>>
    + use<> {
        let (reply, rx) = oneshot::channel();
        let sent = self
            .sender
            .send(Command::ExtractPageLinks { request, reply });
        async move {
            sent.map_err(|_| EngineGone)?;
            rx.await.map_err(|_| EngineGone)
        }
    }

    /// Ask the worker to exit after draining queued commands.
    pub fn shutdown(&self) {
        let _ = self.sender.send(Command::Shutdown);
    }
}

/// Owner of the engine thread; join on app shutdown for clean teardown.
pub struct EngineThread {
    join: JoinHandle<()>,
}

impl EngineThread {
    pub fn join(self) {
        let _ = self.join.join();
    }
}

/// What `serve` needs from the engine: the search job's page calls ([`JobHost`]) and the execution of
/// every command that is not about search jobs.
trait Host: JobHost {
    fn execute(&mut self, command: Command);
}

/// The engine over PDFium.
struct PdfiumHost(PdfEngine);

impl JobHost for PdfiumHost {
    fn begin(&mut self, request: &SearchRequest) -> Result<usize, SearchError> {
        search::begin_search(&self.0, request)
    }

    fn page(
        &mut self,
        request: &SearchRequest,
        index: usize,
    ) -> Result<Option<PageOutcome>, SearchError> {
        search::search_page(&self.0, request, index)
    }
}

impl Host for PdfiumHost {
    fn execute(&mut self, command: Command) {
        let engine = &mut self.0;
        match command {
            Command::OpenDocument {
                path,
                password,
                reply,
            } => {
                let _ = reply.send(engine.open_document_with_password(&path, password.as_ref()));
            }
            Command::CloseDocument { id, reply } => {
                let _ = reply.send(engine.close_document(id));
            }
            Command::RenderPage { request, reply } => {
                let _ = reply.send(render::render_page(engine, &request));
            }
            Command::SearchDocument { request, reply } => {
                let _ = reply.send(search::search_document(engine, &request));
            }
            Command::SearchDocumentWithHighlights { request, reply } => {
                let _ = reply.send(search::search_document_with_highlights(engine, &request));
            }
            Command::ExtractPageTextLayer { request, reply } => {
                let _ = reply.send(text_layer::extract_page_text_layer(engine, &request));
            }
            Command::ExtractDocumentOutline { request, reply } => {
                let _ = reply.send(navigation::extract_document_outline(engine, &request));
            }
            Command::ExtractPageLinks { request, reply } => {
                let _ = reply.send(navigation::extract_page_links(engine, &request));
            }
            Command::DebugSessionCount { reply } => {
                let _ = reply.send(engine.session_count());
            }
            // Served by `serve` itself, never handed on.
            Command::StartSearch { .. }
            | Command::CancelSearch(_)
            | Command::DebugSearchJobCount { .. }
            | Command::DebugSetSearchUnitBudget { .. }
            | Command::Shutdown => {}
        }
    }
}

/// The engine loop (RFC 049 § 11): **every other command first**; a search unit runs only when no
/// command waits. Between two units the channel is looked at (`try_recv`), so a command that arrives
/// during a search waits at most one unit, and a cancel is seen within one unit. With no job the loop
/// blocks on the channel as before.
fn serve(host: &mut impl Host, receiver: &mpsc::Receiver<Command>, clock: &impl Clock) {
    let mut jobs = JobTable::default();
    let mut budget_us = SEARCH_UNIT_BUDGET_MS * 1_000;
    loop {
        let command = if jobs.is_empty() {
            match receiver.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        } else {
            match receiver.try_recv() {
                Ok(command) => Some(command),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        };
        match command {
            None => jobs.run_unit(host, clock, budget_us),
            Some(Command::Shutdown) => break,
            Some(Command::StartSearch { message, sink }) => {
                jobs.start(host, clock, message, sink);
            }
            Some(Command::CancelSearch(message)) => jobs.cancel(message),
            // Closing a document drops its jobs first (RFC 049 § 9a R3).
            Some(Command::CloseDocument { id, reply }) => {
                jobs.close_document(id);
                host.execute(Command::CloseDocument { id, reply });
            }
            Some(Command::DebugSearchJobCount { reply }) => {
                let _ = reply.send(jobs.len());
            }
            Some(Command::DebugSetSearchUnitBudget { micros }) => budget_us = micros,
            Some(other) => host.execute(other),
        }
    }
    // The host (the engine) drops here: sessions first, then the Pdfium bindings. Jobs that are still
    // running drop with their sinks, which ends their readers.
}

#[cfg(test)]
mod tests;
