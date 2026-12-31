//! Text search (RFC 010): non-mutating, page-level match summaries.
//!
//! PDF bytes are never modified; results are an app-side model.

use std::time::SystemTime;

use domain::document::PageIndex;
use domain::search::{
    PageHighlightSet, PageSearchSummary, SearchError, SearchHighlightSet, SearchRequest,
    SearchResultSet, TextHighlight,
};
use pdfium_render::prelude::*;

use crate::engine::PdfEngine;
use crate::user_space::UserRect;

pub fn search_document(
    engine: &PdfEngine,
    request: &SearchRequest,
) -> Result<SearchResultSet, SearchError> {
    if !request.query.is_runnable() {
        return Err(SearchError::QueryTooShort);
    }
    let session = engine
        .session(request.document_id)
        .ok_or(SearchError::DocumentNotOpen)?;
    if session.generation != request.generation {
        return Err(SearchError::DocumentNotOpen);
    }
    let document = engine
        .native(request.document_id)
        .ok_or(SearchError::DocumentNotOpen)?;

    let mut options = PdfSearchOptions::new();
    if request.query.case_sensitive {
        options = options.match_case(true);
    }
    if request.query.whole_word {
        options = options.match_whole_word(true);
    }

    let mut pages_out: Vec<PageSearchSummary> = Vec::new();
    let mut total = 0usize;

    for (index, page) in document.pages().iter().enumerate() {
        let text = match page.text() {
            Ok(text) => text,
            Err(e) => return Err(SearchError::SearchFailed(e.to_string())),
        };
        let search = match text.search(&request.query.text, &options) {
            Ok(search) => search,
            Err(e) => return Err(SearchError::SearchFailed(e.to_string())),
        };
        let count = search.iter(PdfSearchDirection::SearchForward).count();
        if count > 0 {
            pages_out.push(PageSearchSummary {
                page_index: PageIndex(index),
                match_count: count,
            });
            total += count;
        }
    }

    Ok(SearchResultSet {
        document_id: request.document_id,
        generation: request.generation,
        query: request.query.clone(),
        pages: pages_out,
        total_matches: total,
        searched_at: SystemTime::now(),
    })
}

/// What one page of a search yields (RFC 049 § 5.3): the page-level summary (RFC 010) and the highlight
/// rectangles (RFC 011). A page without a match yields neither.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct PageOutcome {
    pub summary: Option<PageSearchSummary>,
    pub highlights: Option<PageHighlightSet>,
}

/// Checks that a search may start and returns the number of pages to search (RFC 010 § 9, RFC 004 § 8).
pub(crate) fn begin_search(
    engine: &PdfEngine,
    request: &SearchRequest,
) -> Result<usize, SearchError> {
    if !request.query.is_runnable() {
        return Err(SearchError::QueryTooShort);
    }
    let session = engine
        .session(request.document_id)
        .ok_or(SearchError::DocumentNotOpen)?;
    if session.generation != request.generation {
        return Err(SearchError::DocumentNotOpen);
    }
    let document = engine
        .native(request.document_id)
        .ok_or(SearchError::DocumentNotOpen)?;
    Ok(usize::try_from(document.pages().len()).unwrap_or(0))
}

/// Searches one page. `Ok(None)` means there is no page at `index` (the end of the pages: PDFium
/// reports a page it cannot load the same way as one past the end, as the old single loop did).
///
/// The one place where a page is searched: the single command and the job both call it, so their
/// results cannot differ (RFC 049 § 10). The document and its generation are checked on **every** call:
/// a job spans many units, and the document may be closed or replaced between two of them.
pub(crate) fn search_page(
    engine: &PdfEngine,
    request: &SearchRequest,
    index: usize,
) -> Result<Option<PageOutcome>, SearchError> {
    let session = engine
        .session(request.document_id)
        .ok_or(SearchError::DocumentNotOpen)?;
    if session.generation != request.generation {
        return Err(SearchError::DocumentNotOpen);
    }
    let document = engine
        .native(request.document_id)
        .ok_or(SearchError::DocumentNotOpen)?;
    let Ok(pdfium_index) = i32::try_from(index) else {
        return Ok(None);
    };
    let Ok(page) = document.pages().get(pdfium_index) else {
        return Ok(None);
    };

    let mut options = PdfSearchOptions::new();
    if request.query.case_sensitive {
        options = options.match_case(true);
    }
    if request.query.whole_word {
        options = options.match_whole_word(true);
    }

    let text = page
        .text()
        .map_err(|e| SearchError::SearchFailed(e.to_string()))?;
    let search = text
        .search(&request.query.text, &options)
        .map_err(|e| SearchError::SearchFailed(e.to_string()))?;

    let geometry = engine.geometry(request.document_id, index);
    let mut highlights: Vec<TextHighlight> = Vec::new();
    let mut match_count = 0usize;
    for (match_idx, segments) in search.iter(PdfSearchDirection::SearchForward).enumerate() {
        match_count += 1;
        // Rects that cannot be converted (inconsistent page, degenerate) are dropped;
        // the match itself still counts, only its overlay is lost.
        let rects: Vec<domain::geometry::PageRect> = segments
            .iter()
            .filter_map(|seg| {
                let b = seg.bounds();
                geometry?.rect_to_display(UserRect {
                    left: b.left().value,
                    bottom: b.bottom().value,
                    right: b.right().value,
                    top: b.top().value,
                })
            })
            .collect();
        if !rects.is_empty() {
            highlights.push(TextHighlight {
                match_index: match_idx,
                page_rects: rects,
            });
        }
    }

    if match_count == 0 {
        return Ok(Some(PageOutcome::default()));
    }
    Ok(Some(PageOutcome {
        summary: Some(PageSearchSummary {
            page_index: PageIndex(index),
            match_count,
        }),
        highlights: (!highlights.is_empty()).then_some(PageHighlightSet {
            page_index: PageIndex(index),
            highlights,
        }),
    }))
}

/// Search with per-match rectangle extraction (RFC 011), the whole document in one command.
///
/// Returns both page-level summaries (RFC 010) and highlight coordinates (RFC 011) in one PDFium pass.
/// The app searches through the job (`worker::EngineHandle::start_search`, RFC 049); this command stays
/// as the reference the job's result is compared with (RFC 049 § 10) and for the baseline harness.
pub fn search_document_with_highlights(
    engine: &PdfEngine,
    request: &SearchRequest,
) -> Result<(SearchResultSet, SearchHighlightSet), SearchError> {
    let mut summary_pages: Vec<PageSearchSummary> = Vec::new();
    let mut highlight_pages: Vec<PageHighlightSet> = Vec::new();
    let mut total = 0usize;

    let pages = begin_search(engine, request)?;
    for index in 0..pages {
        let Some(outcome) = search_page(engine, request, index)? else {
            break;
        };
        if let Some(summary) = outcome.summary {
            total += summary.match_count;
            summary_pages.push(summary);
        }
        if let Some(highlights) = outcome.highlights {
            highlight_pages.push(highlights);
        }
    }

    Ok(sets(request, summary_pages, highlight_pages, total))
}

/// The two result sets of a finished search (the same construction for the command and the job).
pub(crate) fn sets(
    request: &SearchRequest,
    summary_pages: Vec<PageSearchSummary>,
    highlight_pages: Vec<PageHighlightSet>,
    total: usize,
) -> (SearchResultSet, SearchHighlightSet) {
    (
        SearchResultSet {
            document_id: request.document_id,
            generation: request.generation,
            query: request.query.clone(),
            pages: summary_pages,
            total_matches: total,
            searched_at: SystemTime::now(),
        },
        SearchHighlightSet {
            document_id: request.document_id,
            generation: request.generation,
            query: request.query.clone(),
            pages: highlight_pages,
        },
    )
}
