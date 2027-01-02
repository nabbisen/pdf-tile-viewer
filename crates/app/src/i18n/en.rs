//! English reference catalog (RFC 017 §5). The exhaustive `match` makes
//! completeness compiler-enforced: a new `MessageKey` cannot ship without
//! an English string.

use super::MessageKey;

pub fn message(key: MessageKey) -> &'static str {
    match key {
        MessageKey::AppTitle => "PDF Tile Viewer",
        MessageKey::DashboardHeading => "Open a PDF to get started",
        MessageKey::OpenPdfButton => "Open PDF…",
        MessageKey::OpeningDocument => "Opening document…",
        MessageKey::RecentSessionsHeading => "This session",
        MessageKey::RecentSessionsEmpty => "Documents you open will be listed here.",
        MessageKey::ViewerBackToDashboard => "← Back",
        MessageKey::ViewerPageOnePreview => "Page 1 preview",
        MessageKey::RenderingPage => "Rendering page…",
        MessageKey::EngineUnavailableTitle => "PDF engine unavailable",
        MessageKey::EngineUnavailableBody => {
            "PDF Tile Viewer needs its bundled PDF engine library to open, render, and search PDFs, but that library was not found."
        }
        MessageKey::EngineUnavailableDevelopmentHelp => {
            "If you installed the app, download the full official release archive again, extract it into a directory, and launch it without moving `bin/` away from `resources/`. If you are building from source, see `docs/src/contributors/dev.md` for PDFium setup."
        }
        MessageKey::EngineUnavailablePackagedHelp => {
            "This install appears incomplete. Re-extract the official release archive and keep `bin/` and `resources/` together in the same directory."
        }
        MessageKey::DiagnosticDetailsLabel => "Diagnostic detail",
        MessageKey::ErrFileNotFound => "The file could not be found.",
        MessageKey::ErrNotAFile => "That item is not a file.",
        MessageKey::ErrWrongExtension => "Only .pdf files can be opened.",
        MessageKey::ErrNotAPdf => "This file is not a valid PDF document.",
        MessageKey::ErrUnreadable => "The file could not be read.",
        MessageKey::ErrPdfParseFailed => "The PDF could not be parsed.",
        MessageKey::ErrTooLarge => "This document exceeds the size limit.",
        MessageKey::ErrUnknown => "An unexpected error occurred.",
        MessageKey::ErrRenderFailed => "The page could not be rendered.",
        MessageKey::ErrMultipleFilesDropped => {
            "Only one PDF can be opened at a time. Drop a single file."
        }
        MessageKey::DropZoneHint => "Drop a PDF here or click \"Open PDF\u{2026}\"",
        MessageKey::PasswordPromptTitle => "Password required",
        MessageKey::PasswordPromptBody => "This PDF is password-protected.",
        MessageKey::PasswordPromptField => "Password",
        MessageKey::PasswordPromptRejected => "The password was not accepted.",
        MessageKey::PasswordPromptOpen => "Open",
        MessageKey::PasswordPromptCancel => "Cancel",
        MessageKey::RevealInFileManager => "Show in File Manager",
        MessageKey::OutlinePanelLabel => "Outline",
        MessageKey::OutlineClose => "Close outline",
        MessageKey::OutlineLoading => "Loading outline…",
        MessageKey::OutlineEmpty => "No outline",
        MessageKey::OutlineUntitled => "Untitled",
        MessageKey::OutlineUnsupported => "Unsupported outline target",
        MessageKey::OutlineExpand => "Expand",
        MessageKey::OutlineCollapse => "Collapse",
        MessageKey::SearchButton => "Search",
        MessageKey::SearchClear => "Clear",
        MessageKey::SearchPlaceholder => "Find text…",
        MessageKey::SearchSummaryMatches => "matches found",
        MessageKey::SearchNoMatches => "No matches found.",
        MessageKey::Searching => "Searching…",
        MessageKey::SearchingProgress => "Searching… {done} of {total} pages",
        MessageKey::SearchStop => "Stop",
        MessageKey::SearchStopped => "Search stopped at page {done} of {total}",
        MessageKey::SearchStoppedAtStart => "Search stopped",
        MessageKey::SearchPagesPrefix => "p.",
        MessageKey::SearchMatchBadgeSuffix => "matches",
        MessageKey::CloseSearch => "Close search",
        MessageKey::ZoomClose => "Close (Esc)",
        MessageKey::ZoomPrevPage => "← Previous",
        MessageKey::ZoomNextPage => "Next →",
        MessageKey::ZoomIn => "Zoom in",
        MessageKey::ZoomOut => "Zoom out",
        MessageKey::PageZoomView => "Page zoom view",
        MessageKey::PageImageAltPrefix => "Page",
        MessageKey::PageTileOf => "of",
        MessageKey::PageTileSeparator => ", ",
        MessageKey::PageGridGroupLabel => "Pages",
        MessageKey::ZoomPageIndicator => "Page",
        MessageKey::ZoomScaleLabel => "Zoom",
        MessageKey::ZoomTextSelectionUnavailable => "Text selection is unavailable for this page.",
        MessageKey::ZoomLinkInternal => "Go to linked page",
        MessageKey::ZoomLinkExternalDisabled => "External link",
        MessageKey::ZoomLinkDisabled => "Unsupported PDF link target",
        MessageKey::ExternalUriDialogTitle => "External link",
        MessageKey::ExternalUriCopyOnlyBody => {
            "This PDF link points outside the document. Opening external links is not enabled yet."
        }
        MessageKey::ExternalUriRejectedBody => {
            "This PDF link is not openable by policy. You can copy the raw target."
        }
        MessageKey::ExternalUriOpenUnavailable => "No external application will be launched.",
        MessageKey::ExternalUriTargetLabel => "Target",
        MessageKey::ExternalUriCopy => "Copy",
        MessageKey::ExternalUriCopyDone => "Copied.",
        MessageKey::ExternalUriCopyFailed => "Copy failed.",
        MessageKey::ExternalUriCancel => "Cancel",
        MessageKey::ZoomModeEnter => "Zoom",
        MessageKey::MoreControls => "More controls",
        MessageKey::ColumnsLabel => "Columns",
        MessageKey::ColumnsAuto => "Auto",
        MessageKey::ColumnsFixed => "Fixed",
        MessageKey::PageNumbersLabel => "Page numbers",
        MessageKey::JumpToPageLabel => "Go to page",
        MessageKey::JumpGoButton => "Go",
        MessageKey::ZenModeEnter => "Zen",
        MessageKey::ZenModeExit => "Exit Zen (Esc)",
        MessageKey::ReopenDocument => "Reopen",
        MessageKey::PageCountSuffix => "p",
        MessageKey::ErrDocumentNotOpen => "This document is no longer open.",
        MessageKey::ErrSearchFailed => "Search could not be completed. Try again.",
        MessageKey::ErrNavigationFailed => {
            "The outline or links of this document could not be read."
        }
        MessageKey::ErrRevealNoFolder => "The folder of this document could not be determined.",
        MessageKey::ErrRevealFailed => "The file manager could not be opened.",
        MessageKey::SearchQueryTooShort => "Enter at least 2 characters.",
        MessageKey::JumpInvalidPage => "Enter a page number between 1 and the last page.",
        MessageKey::SearchToggleLabel => "Find in document",
        MessageKey::TileSizeLabel => "Tile size",
        MessageKey::SearchSummaryMatchOne => "match found",
        MessageKey::SearchMatchBadgeOne => "match",
        MessageKey::SearchPreviousMatch => "Previous match",
        MessageKey::SearchNextMatch => "Next match",
        MessageKey::SearchPositionStatus => "Match {number} of {total} \u{2014} page {page}",
        MessageKey::SearchWrappedForward => {
            "Match {number} of {total} \u{2014} page {page}. Reached the end, continued from the start."
        }
        MessageKey::SearchWrappedBackward => {
            "Match {number} of {total} \u{2014} page {page}. Reached the start, continued from the end."
        }
        MessageKey::SearchNothingToStep => "There are no search results to move through yet.",
        MessageKey::SearchOptionMatchCase => "Match case",
        MessageKey::SearchOptionWholeWord => "Whole word",
        MessageKey::SearchWholeWordHelp => {
            "Matches whole words only. Words are separated by spaces and punctuation; digits and underscores belong to the word. It has no effect on Japanese text."
        }
        MessageKey::SearchOptionMatchCaseNote => "match case",
        MessageKey::SearchOptionWholeWordNote => "whole word",
        MessageKey::SearchOptionsJoin => ", ",
        MessageKey::SearchSummaryOptionsNote => " ({options})",
        MessageKey::SearchNoMatchesWithOptions => "No matches found ({options}).",
        MessageKey::SettingsNoticeDamagedFile => {
            "The settings file could not be read, so default settings are in use. The damaged file was kept next to it."
        }
        MessageKey::SettingsNoticeNewerSchema => {
            "These settings were saved by a newer version of PDF Tile Viewer. They are used as they are and are not changed unless you change a setting."
        }
        MessageKey::SettingsNoticeNoConfigDir => {
            "Settings cannot be saved on this computer. They apply until you close the app."
        }
        MessageKey::SettingsNoticeLocaleUnrecognised => {
            "The language setting was not recognised, so the system language is used."
        }
        MessageKey::SettingsNoticeSaveFailed => {
            "A setting could not be saved. It stays in effect until you close the app."
        }
        MessageKey::SettingsNoticeDismiss => "Dismiss",
        MessageKey::SettingsShowFile => "Show the settings file",
        MessageKey::SettingsButton => "Settings",
        MessageKey::SettingsDialogTitle => "Settings",
        MessageKey::SettingsDialogClose => "Close",
        MessageKey::SettingsLanguageLegend => "Language",
        MessageKey::SettingsLanguageSystem => "System default",
        MessageKey::SettingsLanguageNow => "now",
        MessageKey::SettingsLanguageHelp => {
            "The language of menus and messages. \"System default\" follows your computer."
        }
        MessageKey::SettingsTitleLegend => "Window title",
        MessageKey::SettingsFullPathLabel => "Show the full file path in the window title",
        MessageKey::SettingsFullPathHelp => {
            "Off: only the file name is shown, so folder names do not appear in screenshots or window lists."
        }
        MessageKey::SettingsStoredLocally => "Settings are stored on this computer only.",
        MessageKey::SettingsResetButton => "Reset all settings…",
        MessageKey::SettingsResetQuestion => {
            "Reset all settings, including zoom and column choices? A saved list of recent files is erased too."
        }
        MessageKey::SettingsResetConfirm => "Reset",
        MessageKey::SettingsResetCancel => "Cancel",
        MessageKey::SettingsStatusResetDone => "All settings were reset.",
        MessageKey::RecentFilesHeading => "Recent files",
        MessageKey::SettingsRecentLegend => "Recent files",
        MessageKey::SettingsRememberLabel => "Remember recently opened files between runs",
        MessageKey::SettingsRememberHelp => {
            "Off: the list is forgotten when the app closes. On: the paths of the files you open, and the folder of the last one, are saved on this computer. Turning it off erases them."
        }
        MessageKey::SettingsClearListButton => "Clear the list",
        MessageKey::SettingsStatusSavedListErased => {
            "Saved list erased. The list on the dashboard stays until you close the app."
        }
        MessageKey::SettingsStatusSavedListErasedShort => "Saved list erased.",
        MessageKey::SettingsStatusListCleared => "The list was cleared.",
        MessageKey::SettingsStatusEraseFailed => {
            "The saved list could not be erased. The file is here:"
        }
        MessageKey::SettingsStatusListNotSaved => {
            "The list could not be saved on this computer. It is kept until you close the app."
        }
    }
}
