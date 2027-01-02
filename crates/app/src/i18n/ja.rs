//! Japanese catalog (RFC 017 §5). Returning `Option` allows the catalog
//! to lag behind English; lookup falls back to the reference catalog.

use super::MessageKey;

pub fn message(key: MessageKey) -> Option<&'static str> {
    Some(match key {
        MessageKey::AppTitle => "PDF タイルビューア",
        MessageKey::DashboardHeading => "PDF を開いて始めましょう",
        MessageKey::OpenPdfButton => "PDF を開く…",
        MessageKey::OpeningDocument => "ドキュメントを開いています…",
        MessageKey::RecentSessionsHeading => "このセッション",
        MessageKey::RecentSessionsEmpty => "開いたドキュメントがここに表示されます。",
        MessageKey::ViewerBackToDashboard => "← 戻る",
        MessageKey::ViewerPageOnePreview => "1 ページ目のプレビュー",
        MessageKey::RenderingPage => "ページを描画しています…",
        MessageKey::EngineUnavailableTitle => "PDF エンジンを利用できません",
        MessageKey::EngineUnavailableBody => {
            "PDF を開く、描画する、検索するには同梱の PDF エンジンライブラリが必要ですが、そのライブラリが見つかりませんでした。"
        }
        MessageKey::EngineUnavailableDevelopmentHelp => {
            "アプリをインストールした場合は、公式リリースアーカイブ全体をもう一度ダウンロードしてディレクトリに展開し、`bin/` を `resources/` から離して移動せずに起動してください。ソースからビルドしている場合は、PDFium のセットアップについて `docs/src/contributors/dev.md` を参照してください。"
        }
        MessageKey::EngineUnavailablePackagedHelp => {
            "このインストールは不完全なようです。公式リリースアーカイブを展開し直し、`bin/` と `resources/` を同じディレクトリに置いたままにしてください。"
        }
        MessageKey::DiagnosticDetailsLabel => "診断情報",
        MessageKey::ErrFileNotFound => "ファイルが見つかりませんでした。",
        MessageKey::ErrNotAFile => "ファイルではありません。",
        MessageKey::ErrWrongExtension => "開けるのは .pdf ファイルのみです。",
        MessageKey::ErrNotAPdf => "有効な PDF ドキュメントではありません。",
        MessageKey::ErrUnreadable => "ファイルを読み取れませんでした。",
        MessageKey::ErrPdfParseFailed => "PDF を解析できませんでした。",
        MessageKey::ErrTooLarge => "このドキュメントはサイズ制限を超えています。",
        MessageKey::ErrUnknown => "予期しないエラーが発生しました。",
        MessageKey::ErrRenderFailed => "ページを描画できませんでした。",
        MessageKey::ErrMultipleFilesDropped => "一度に開けるのは 1 つの PDF のみです。",
        MessageKey::DropZoneHint => "PDF をここにドロップするか「PDF を開く…」をクリック",
        MessageKey::PasswordPromptTitle => "パスワードが必要です",
        MessageKey::PasswordPromptBody => "この PDF はパスワードで保護されています。",
        MessageKey::PasswordPromptField => "パスワード",
        MessageKey::PasswordPromptRejected => "パスワードが受け付けられませんでした。",
        MessageKey::PasswordPromptOpen => "開く",
        MessageKey::PasswordPromptCancel => "キャンセル",
        MessageKey::RevealInFileManager => "ファイルマネージャーで表示",
        MessageKey::OutlinePanelLabel => "アウトライン",
        MessageKey::OutlineClose => "アウトラインを閉じる",
        MessageKey::OutlineLoading => "アウトラインを読み込んでいます…",
        MessageKey::OutlineEmpty => "アウトラインはありません",
        MessageKey::OutlineUntitled => "無題",
        MessageKey::OutlineUnsupported => "未対応のアウトライン先です",
        MessageKey::OutlineExpand => "展開",
        MessageKey::OutlineCollapse => "折りたたむ",
        MessageKey::SearchButton => "検索",
        MessageKey::SearchClear => "クリア",
        MessageKey::SearchPlaceholder => "テキストを検索…",
        MessageKey::SearchSummaryMatches => "件一致",
        MessageKey::SearchNoMatches => "一致するテキストが見つかりません。",
        MessageKey::Searching => "検索中…",
        MessageKey::SearchingProgress => "検索中… {total} ページ中 {done} ページ",
        MessageKey::SearchStop => "停止",
        MessageKey::SearchStopped => "検索を停止しました（{total} ページ中 {done} ページ目まで）",
        MessageKey::SearchStoppedAtStart => "検索を停止しました",
        MessageKey::SearchPagesPrefix => "ページ",
        MessageKey::SearchMatchBadgeSuffix => "件一致",
        MessageKey::CloseSearch => "検索を閉じる",
        MessageKey::ZoomClose => "閉じる (Esc)",
        MessageKey::ZoomPrevPage => "← 前",
        MessageKey::ZoomNextPage => "次 →",
        MessageKey::ZoomIn => "拡大",
        MessageKey::ZoomOut => "縮小",
        MessageKey::PageZoomView => "ページ拡大表示",
        MessageKey::PageImageAltPrefix => "ページ",
        MessageKey::PageTileOf => "/",
        MessageKey::PageTileSeparator => "、",
        MessageKey::PageGridGroupLabel => "ページ",
        MessageKey::ZoomPageIndicator => "ページ",
        MessageKey::ZoomScaleLabel => "ズーム",
        MessageKey::ZoomTextSelectionUnavailable => "このページではテキスト選択を利用できません。",
        MessageKey::ZoomLinkInternal => "リンク先ページへ移動",
        MessageKey::ZoomLinkExternalDisabled => "外部リンク",
        MessageKey::ZoomLinkDisabled => "未対応の PDF リンク先です",
        MessageKey::ExternalUriDialogTitle => "外部リンク",
        MessageKey::ExternalUriCopyOnlyBody => {
            "この PDF リンクはドキュメント外を指しています。外部リンクを開く機能はまだ有効ではありません。"
        }
        MessageKey::ExternalUriRejectedBody => {
            "この PDF リンクはポリシーにより開けません。リンク先の文字列はコピーできます。"
        }
        MessageKey::ExternalUriOpenUnavailable => "外部アプリケーションは起動されません。",
        MessageKey::ExternalUriTargetLabel => "リンク先",
        MessageKey::ExternalUriCopy => "コピー",
        MessageKey::ExternalUriCopyDone => "コピーしました。",
        MessageKey::ExternalUriCopyFailed => "コピーに失敗しました。",
        MessageKey::ExternalUriCancel => "キャンセル",
        MessageKey::ZoomModeEnter => "ズーム",
        MessageKey::MoreControls => "その他の操作",
        MessageKey::ColumnsLabel => "列数",
        MessageKey::ColumnsAuto => "自動",
        MessageKey::ColumnsFixed => "固定",
        MessageKey::PageNumbersLabel => "ページ番号",
        MessageKey::JumpToPageLabel => "ページへ移動",
        MessageKey::JumpGoButton => "移動",
        MessageKey::ZenModeEnter => "禅",
        MessageKey::ZenModeExit => "禅モードを終了 (Esc)",
        MessageKey::ReopenDocument => "再度開く",
        MessageKey::PageCountSuffix => "ページ",
        MessageKey::ErrDocumentNotOpen => "このドキュメントはすでに閉じられています。",
        MessageKey::ErrSearchFailed => "検索を完了できませんでした。もう一度お試しください。",
        MessageKey::ErrNavigationFailed => {
            "このドキュメントのアウトラインまたはリンクを読み取れませんでした。"
        }
        MessageKey::ErrRevealNoFolder => "このドキュメントのフォルダーを特定できませんでした。",
        MessageKey::ErrRevealFailed => "ファイルマネージャーを開けませんでした。",
        MessageKey::SearchQueryTooShort => "2 文字以上入力してください。",
        MessageKey::JumpInvalidPage => "1 から最終ページまでのページ番号を入力してください。",
        MessageKey::SearchToggleLabel => "ドキュメント内を検索",
        MessageKey::TileSizeLabel => "タイルサイズ",
        MessageKey::SearchSummaryMatchOne => "件一致",
        MessageKey::SearchMatchBadgeOne => "件一致",
        MessageKey::SearchPreviousMatch => "前の一致",
        MessageKey::SearchNextMatch => "次の一致",
        MessageKey::SearchPositionStatus => "{total} 件中 {number} 件目 \u{2014} ページ {page}",
        MessageKey::SearchWrappedForward => {
            "{total} 件中 {number} 件目 \u{2014} ページ {page}。最後まで到達したため、先頭から続けます。"
        }
        MessageKey::SearchWrappedBackward => {
            "{total} 件中 {number} 件目 \u{2014} ページ {page}。先頭まで到達したため、最後から続けます。"
        }
        MessageKey::SearchNothingToStep => "移動できる検索結果がまだありません。",
        MessageKey::SearchOptionMatchCase => "大文字と小文字を区別する",
        MessageKey::SearchOptionWholeWord => "単語単位で検索",
        MessageKey::SearchWholeWordHelp => {
            "単語全体に一致するものだけを探します。単語の区切りは空白と句読点で、数字とアンダースコアは単語の一部として扱います。日本語のテキストには効果がありません。"
        }
        MessageKey::SearchOptionMatchCaseNote => "大文字と小文字を区別",
        MessageKey::SearchOptionWholeWordNote => "単語単位",
        MessageKey::SearchOptionsJoin => "、",
        MessageKey::SearchSummaryOptionsNote => "（{options}）",
        MessageKey::SearchNoMatchesWithOptions => "一致するテキストが見つかりません（{options}）。",
        MessageKey::SettingsNoticeDamagedFile => {
            "設定ファイルを読み込めなかったため、初期設定を使用しています。破損したファイルは同じフォルダーに保管されています。"
        }
        MessageKey::SettingsNoticeNewerSchema => {
            "この設定は、より新しいバージョンの PDF Tile Viewer で保存されたものです。そのまま使用し、設定を変更しない限り書き換えません。"
        }
        MessageKey::SettingsNoticeNoConfigDir => {
            "このコンピューターでは設定を保存できません。設定はアプリを閉じるまで有効です。"
        }
        MessageKey::SettingsNoticeLocaleUnrecognised => {
            "言語の設定を認識できなかったため、システムの言語を使用します。"
        }
        MessageKey::SettingsNoticeSaveFailed => {
            "設定を保存できませんでした。アプリを閉じるまでは有効です。"
        }
        MessageKey::SettingsNoticeDismiss => "閉じる",
        MessageKey::SettingsShowFile => "設定ファイルを表示",
        MessageKey::SettingsButton => "設定",
        MessageKey::SettingsDialogTitle => "設定",
        MessageKey::SettingsDialogClose => "閉じる",
        MessageKey::SettingsLanguageLegend => "言語",
        MessageKey::SettingsLanguageSystem => "システムの設定に従う",
        MessageKey::SettingsLanguageNow => "現在",
        MessageKey::SettingsLanguageHelp => {
            "メニューやメッセージの言語です。「システムの設定に従う」を選ぶと、お使いのコンピューターの言語になります。"
        }
        MessageKey::SettingsTitleLegend => "ウィンドウのタイトル",
        MessageKey::SettingsFullPathLabel => "ウィンドウのタイトルにファイルのフルパスを表示する",
        MessageKey::SettingsFullPathHelp => {
            "オフの間は、ファイル名だけを表示します。フォルダー名がスクリーンショットやウィンドウの一覧に表示されません。"
        }
        MessageKey::SettingsStoredLocally => "設定は、このコンピューターにだけ保存されます。",
        MessageKey::SettingsResetButton => "すべての設定をリセット…",
        MessageKey::SettingsResetQuestion => {
            "ズームや列数の選択を含め、すべての設定をリセットしますか？保存した最近のファイルの一覧も消去されます。"
        }
        MessageKey::SettingsResetConfirm => "リセット",
        MessageKey::SettingsResetCancel => "キャンセル",
        MessageKey::SettingsStatusResetDone => "すべての設定をリセットしました。",
        MessageKey::RecentFilesHeading => "最近開いたファイル",
        MessageKey::SettingsRecentLegend => "最近開いたファイル",
        MessageKey::SettingsRememberLabel => "最近開いたファイルを次回以降も記憶する",
        MessageKey::SettingsRememberHelp => {
            "オフ：アプリを閉じると一覧は破棄されます。オン：開いたファイルのパスと、最後に開いたファイルのフォルダーを、このコンピューターに保存します。オフにすると、保存したものは消去されます。"
        }
        MessageKey::SettingsClearListButton => "一覧を消去",
        MessageKey::SettingsStatusSavedListErased => {
            "保存した一覧を消去しました。ダッシュボードの一覧は、アプリを閉じるまで残ります。"
        }
        MessageKey::SettingsStatusSavedListErasedShort => "保存した一覧を消去しました。",
        MessageKey::SettingsStatusListCleared => "一覧を消去しました。",
        MessageKey::SettingsStatusEraseFailed => {
            "保存した一覧を消去できませんでした。ファイルの場所："
        }
        MessageKey::SettingsStatusListNotSaved => {
            "一覧をこのコンピューターに保存できませんでした。アプリを閉じるまでは保持されます。"
        }
    })
}
