use iced::widget::{text_editor, Id};
use iced::{Event, Subscription, Task, Theme};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::preferences::{SessionData, UserPreferences};
use crate::{
    DEFAULT_FONT_SIZE, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MAX_FONT_SIZE, MIN_FONT_SIZE,
};

pub const MAX_UNDO_HISTORY: usize = 200;
pub const LARGE_FILE_UNDO_HISTORY: usize = 20;
pub const UNDO_BATCH_TIMEOUT_MS: u128 = 300;
pub const FILE_SIZE_WARN_MB: u64 = 50;
pub const FILE_SIZE_LIMIT_MB: u64 = 500;
pub const MENU_BAR_HEIGHT: f32 = 30.0;
pub const TAB_BAR_HEIGHT: f32 = 32.0;
pub const MENU_ITEM_WIDTH: f32 = 220.0;

pub fn find_input_id() -> Id {
    Id::new("find_input")
}

pub fn replace_input_id() -> Id {
    Id::new("replace_input")
}

pub fn goto_input_id() -> Id {
    Id::new("goto_input")
}

pub struct TextSnapshot {
    pub text: String,
    pub cursor_line: usize,
    pub cursor_col: usize,
}

// --- Per-document state ---

pub struct Document {
    pub content: text_editor::Content,
    pub file_path: Option<PathBuf>,
    pub is_modified: bool,
    pub undo_stack: VecDeque<TextSnapshot>,
    pub redo_stack: Vec<TextSnapshot>,
    pub last_edit_time: Option<Instant>,
    pub line_ending: LineEnding,
    pub encoding: &'static encoding_rs::Encoding,
    pub has_bom: bool,
    pub scroll_offset: f32,
    pub status_message: Option<String>,
    pub max_undo: usize,

    // Cached stats (updated on edit, not every frame)
    pub cached_word_count: usize,
    pub cached_char_count: usize,

    // File watching
    pub last_file_modified: Option<std::time::SystemTime>,
    pub externally_modified: bool,
}

impl Default for Document {
    fn default() -> Self {
        let mut content = text_editor::Content::new();
        content.perform(text_editor::Action::Click(iced::Point::new(0.0, 0.0)));
        Self {
            content,
            file_path: None,
            is_modified: false,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            last_edit_time: None,
            line_ending: LineEnding::Lf,
            encoding: encoding_rs::UTF_8,
            has_bom: false,
            scroll_offset: 0.0,
            max_undo: MAX_UNDO_HISTORY,
            status_message: None,
            cached_word_count: 0,
            cached_char_count: 0,
            last_file_modified: None,
            externally_modified: false,
        }
    }
}

impl Document {
    pub fn title_label(&self) -> String {
        let name = self
            .file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Sans titre");
        if self.is_modified {
            format!("{name} *")
        } else {
            name.to_string()
        }
    }

    /// The BOM to write back, or empty if the file had none.
    fn bom(&self) -> &'static [u8] {
        if !self.has_bom {
            return &[];
        }
        match self.encoding {
            e if e == encoding_rs::UTF_8 => &[0xEF, 0xBB, 0xBF],
            e if e == encoding_rs::UTF_16LE => &[0xFF, 0xFE],
            e if e == encoding_rs::UTF_16BE => &[0xFE, 0xFF],
            _ => &[],
        }
    }

    pub fn encode_content(&self) -> Vec<u8> {
        // The editor tags each line with its own ending, and newly typed lines
        // always get LF — so normalize to the document's ending before writing,
        // otherwise editing a CRLF file leaves it with mixed endings.
        let content = match self.line_ending {
            LineEnding::Lf => self.content.text().replace("\r\n", "\n"),
            LineEnding::CrLf => self.content.text().replace("\r\n", "\n").replace('\n', "\r\n"),
        };

        let mut bytes = self.bom().to_vec();
        let big_endian = self.encoding == encoding_rs::UTF_16BE;

        if big_endian || self.encoding == encoding_rs::UTF_16LE {
            // encoding_rs maps the UTF-16 labels to UTF-8 on output (per the
            // Encoding Standard), so encode() would silently write UTF-8 here.
            bytes.reserve(content.len() * 2);
            for unit in content.encode_utf16() {
                let pair = if big_endian {
                    unit.to_be_bytes()
                } else {
                    unit.to_le_bytes()
                };
                bytes.extend_from_slice(&pair);
            }
        } else if self.encoding == encoding_rs::UTF_8 {
            bytes.extend_from_slice(content.as_bytes());
        } else {
            let (encoded, _, _) = self.encoding.encode(&content);
            bytes.extend_from_slice(&encoded);
        }

        bytes
    }

    pub fn update_stats_cache(&mut self) {
        let text = self.content.text();
        self.cached_char_count = text.chars().count();
        self.cached_word_count = text.split_whitespace().count();
    }
}


// --- Enums ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    File,
    Edit,
    Search,
    View,
    Format,
}

#[derive(Debug, Clone)]
pub enum FileMsg {
    NewTab,
    CloseTab(usize),
    ConfirmCloseTabResult(bool, usize),
    SwitchTab(usize),
    Save,
    SaveAs,
    Open,
    SaveFileSelected(Option<PathBuf>),
    OpenFileSelected(Option<PathBuf>),
    CloseRequested(iced::window::Id),
    ConfirmCloseResult(bool, iced::window::Id),
    AutoSave,
    CheckExternalChanges,
    ReloadFile(usize),
    ConfirmReloadResult(bool, usize),
    IgnoreExternalChange(usize),
}

#[derive(Debug, Clone)]
pub enum EditMsg {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
    InsertDateTime,
}

#[derive(Debug, Clone)]
pub enum SearchMsg {
    OpenFind,
    OpenReplace,
    CloseFind,
    FindQueryChanged(String),
    ReplaceQueryChanged(String),
    FindNext,
    FindPrevious,
    ReplaceOne,
    ReplaceAll,
    OpenGoTo,
    CloseGoTo,
    GoToInputChanged(String),
    GoToLineSubmit,
    ToggleCaseSensitive,
    ToggleRegex,
}

#[derive(Debug, Clone)]
pub enum ViewMsg {
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleDarkMode,
    ToggleWordWrap,
    ToggleLineNumbers,
    ToggleLineCount,
}

#[derive(Debug, Clone)]
pub enum SettingsMsg {
    Open,
    Close,
    SetDarkMode(bool),
    SetFontSize(f32),
    SetWordWrap(bool),
    SetRestoreSession(bool),
    SetLineNumbers(bool),
    SetLineCount(bool),
}

#[derive(Debug, Clone)]
pub enum FormatMsg {
    SetFontFamily(String),
}

#[derive(Debug, Clone)]
pub enum MenuMsg {
    Toggle(Menu),
    Hover(Menu),
    CloseAll,
    ShowContext,
}

#[derive(Debug, Clone)]
pub enum Message {
    EditorAction(text_editor::Action),
    EventOccurred(Event),
    File(FileMsg),
    Edit(EditMsg),
    Search(SearchMsg),
    View(ViewMsg),
    Settings(SettingsMsg),
    Format(FormatMsg),
    Menu(MenuMsg),
    ScrollbarClick(f32),
}

// --- Line ending ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn detect(text: &str) -> Self {
        if text.contains("\r\n") {
            Self::CrLf
        } else {
            Self::Lf
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }
}

// --- Application state ---

pub struct Notepad {
    // Tabs
    pub tabs: Vec<Document>,
    pub active_tab: usize,

    // App-wide
    pub clipboard: Option<arboard::Clipboard>,
    pub font_size: f32,
    pub font_family: String,
    pub dark_mode: bool,
    pub word_wrap: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub restore_session: bool,
    pub show_line_numbers: bool,
    pub show_line_count: bool,

    // Find & Replace (shared across tabs)
    pub show_find: bool,
    pub show_replace: bool,
    pub find_query: String,
    pub replace_query: String,
    pub find_cursor: usize,
    pub case_sensitive: bool,
    pub use_regex: bool,

    // Go to line
    pub show_goto: bool,
    pub goto_input: String,

    // Modifier tracking
    pub ctrl_pressed: bool,

    // Settings modal
    pub show_settings: bool,

    // Menu state
    pub active_menu: Option<Menu>,
    pub show_context_menu: bool,
    pub mouse_position: iced::Point,
    pub context_menu_position: iced::Point,
}

impl Default for Notepad {
    fn default() -> Self {
        Self {
            tabs: vec![Document::default()],
            active_tab: 0,
            clipboard: arboard::Clipboard::new().ok(),
            font_size: DEFAULT_FONT_SIZE,
            font_family: crate::DEFAULT_FONT_FAMILY.to_string(),
            dark_mode: false,
            word_wrap: true,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            restore_session: true,
            show_line_numbers: true,
            show_line_count: true,
            show_find: false,
            show_replace: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_cursor: 0,
            case_sensitive: true,
            use_regex: false,
            show_goto: false,
            goto_input: String::new(),
            ctrl_pressed: false,
            show_settings: false,
            active_menu: None,
            show_context_menu: false,
            mouse_position: iced::Point::ORIGIN,
            context_menu_position: iced::Point::ORIGIN,
        }
    }
}

impl Notepad {
    #[cfg(test)]
    pub fn test_default() -> Self {
        Self::default()
    }

    pub fn new(cli_files: &[PathBuf]) -> (Self, Task<Message>) {
        let prefs = UserPreferences::load();
        let mut notepad = Self {
            font_size: prefs.font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE),
            font_family: prefs.font_family,
            dark_mode: prefs.dark_mode,
            word_wrap: prefs.word_wrap,
            window_width: prefs.window_width,
            window_height: prefs.window_height,
            restore_session: prefs.restore_session,
            show_line_numbers: prefs.show_line_numbers,
            show_line_count: prefs.show_line_count,
            ..Self::default()
        };

        if prefs.restore_session {
            let session = SessionData::load();
            if !session.tabs.is_empty() {
                notepad.restore_session_data(&session);
                SessionData::clear();
            }
        }

        notepad.open_cli_files(cli_files);

        (notepad, Task::none())
    }

    /// Opens each path given on the command line in its own tab, appended after
    /// any restored session so nothing the user had open is hidden.
    fn open_cli_files(&mut self, files: &[PathBuf]) {
        for path in files {
            if path.is_dir() {
                continue;
            }

            // Don't leave the startup "Sans titre" tab behind
            let reuse = self.tabs.len() == 1
                && !self.tabs[0].is_modified
                && self.tabs[0].file_path.is_none()
                && self.tabs[0].content.text().is_empty();
            if !reuse {
                self.tabs.push(Document::default());
            }
            self.active_tab = self.tabs.len() - 1;

            match std::fs::metadata(path).map(|m| m.len() / (1024 * 1024)) {
                Ok(size_mb) if size_mb > FILE_SIZE_LIMIT_MB => {
                    // Leave file_path unset so Ctrl+S can't truncate the file
                    self.active_doc_mut().status_message = Some(format!(
                        "Fichier trop volumineux ({size_mb} Mo, limite {FILE_SIZE_LIMIT_MB} Mo)"
                    ));
                }
                Ok(_) => self.load_from_file_silent(path.clone()),
                // No metadata: treat it as a file to create, like `notepad new.txt`
                Err(_) => self.active_doc_mut().file_path = Some(path.clone()),
            }
        }
    }

    fn restore_session_data(&mut self, session: &SessionData) {
        let mut restored = Vec::new();

        for tab in &session.tabs {
            if let Some(ref path) = tab.file_path {
                if path.exists() {
                    // File tab — load from disk
                    self.tabs.push(Document::default());
                    self.active_tab = self.tabs.len() - 1;
                    self.load_from_file_silent(path.clone());
                    // If saved session had unsaved changes, overlay the content
                    if tab.is_modified {
                        if let Some(ref content) = tab.unsaved_content {
                            let doc = self.active_doc_mut();
                            doc.content = text_editor::Content::with_text(content);
                            doc.is_modified = true;
                            doc.update_stats_cache();
                        }
                    }
                    restored.push(self.tabs.len() - 1);
                }
            } else if let Some(ref content) = tab.unsaved_content {
                // "Sans titre" tab with unsaved content
                let mut doc = Document {
                    content: text_editor::Content::with_text(content),
                    is_modified: true,
                    ..Document::default()
                };
                doc.update_stats_cache();
                self.tabs.push(doc);
                restored.push(self.tabs.len() - 1);
            }
        }

        if !restored.is_empty() {
            // Remove the initial empty default tab
            self.tabs.remove(0);
            self.active_tab = session
                .active_tab
                .min(self.tabs.len().saturating_sub(1));
        }
    }

    pub fn active_doc(&self) -> &Document {
        &self.tabs[self.active_tab]
    }

    pub fn active_doc_mut(&mut self) -> &mut Document {
        &mut self.tabs[self.active_tab]
    }

    pub fn title(&self) -> String {
        let doc = self.active_doc();
        let name = doc
            .file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("Sans titre");
        let modified = if doc.is_modified { " *" } else { "" };
        format!("{name}{modified} - Notepad")
    }

    pub fn theme(&self) -> Theme {
        if self.dark_mode {
            Theme::Dark
        } else {
            Theme::Light
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            iced::event::listen().map(Message::EventOccurred),
            iced::window::close_requests()
                .map(|id| Message::File(FileMsg::CloseRequested(id))),
        ];
        // Auto-save if any tab is modified and has a file path
        let any_modified = self
            .tabs
            .iter()
            .any(|doc| doc.is_modified && doc.file_path.is_some());
        if any_modified {
            subs.push(
                iced::time::every(Duration::from_secs(30))
                    .map(|_| Message::File(FileMsg::AutoSave)),
            );
        }
        // File watching: poll every 5 seconds if any tab has a file
        let any_file = self.tabs.iter().any(|doc| doc.file_path.is_some());
        if any_file {
            subs.push(
                iced::time::every(Duration::from_secs(5))
                    .map(|_| Message::File(FileMsg::CheckExternalChanges)),
            );
        }
        Subscription::batch(subs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // --- LineEnding::detect ---

    #[test]
    fn detect_crlf() {
        assert_eq!(LineEnding::detect("hello\r\nworld"), LineEnding::CrLf);
    }

    #[test]
    fn detect_lf_only() {
        assert_eq!(LineEnding::detect("hello\nworld"), LineEnding::Lf);
    }

    #[test]
    fn detect_no_newline() {
        assert_eq!(LineEnding::detect("hello world"), LineEnding::Lf);
    }

    #[test]
    fn detect_mixed_prefers_crlf() {
        assert_eq!(LineEnding::detect("a\nb\r\nc"), LineEnding::CrLf);
    }

    // --- LineEnding::label ---

    #[test]
    fn label_lf() {
        assert_eq!(LineEnding::Lf.label(), "LF");
    }

    #[test]
    fn label_crlf() {
        assert_eq!(LineEnding::CrLf.label(), "CRLF");
    }

    // --- Document::title_label ---

    #[test]
    fn doc_title_no_file() {
        let doc = Document::default();
        assert_eq!(doc.title_label(), "Sans titre");
    }

    #[test]
    fn doc_title_with_file() {
        let mut doc = Document::default();
        doc.file_path = Some(PathBuf::from("/tmp/test.txt"));
        assert_eq!(doc.title_label(), "test.txt");
    }

    #[test]
    fn doc_title_modified() {
        let mut doc = Document::default();
        doc.is_modified = true;
        assert_eq!(doc.title_label(), "Sans titre *");
    }

    // --- Document::encode_content ---

    fn doc_with(text: &str, line_ending: LineEnding) -> Document {
        Document {
            content: text_editor::Content::with_text(text),
            line_ending,
            ..Document::default()
        }
    }

    #[test]
    fn encode_keeps_crlf() {
        let doc = doc_with("a\r\nb\r\nc", LineEnding::CrLf);
        assert_eq!(doc.encode_content(), b"a\r\nb\r\nc");
    }

    #[test]
    fn encode_normalizes_mixed_to_crlf() {
        // A line typed into a CRLF file gets an LF ending from the editor
        let doc = doc_with("a\r\nb\nc", LineEnding::CrLf);
        assert_eq!(doc.encode_content(), b"a\r\nb\r\nc");
    }

    #[test]
    fn encode_normalizes_mixed_to_lf() {
        let doc = doc_with("a\r\nb\nc", LineEnding::Lf);
        assert_eq!(doc.encode_content(), b"a\nb\nc");
    }

    #[test]
    fn encode_crlf_is_idempotent() {
        let doc = doc_with("a\r\nb", LineEnding::CrLf);
        let once = doc.encode_content();
        let twice = doc_with(
            std::str::from_utf8(&once).unwrap(),
            LineEnding::CrLf,
        )
        .encode_content();
        assert_eq!(once, twice);
    }

    fn doc_with_encoding(
        text: &str,
        encoding: &'static encoding_rs::Encoding,
        has_bom: bool,
    ) -> Document {
        Document {
            content: text_editor::Content::with_text(text),
            encoding,
            has_bom,
            ..Document::default()
        }
    }

    #[test]
    fn encode_utf16le_writes_code_units() {
        let doc = doc_with_encoding("Hi", encoding_rs::UTF_16LE, true);
        assert_eq!(doc.encode_content(), vec![0xFF, 0xFE, 0x48, 0x00, 0x69, 0x00]);
    }

    #[test]
    fn encode_utf16be_writes_code_units() {
        let doc = doc_with_encoding("Hi", encoding_rs::UTF_16BE, true);
        assert_eq!(doc.encode_content(), vec![0xFE, 0xFF, 0x00, 0x48, 0x00, 0x69]);
    }

    #[test]
    fn encode_utf16_handles_surrogate_pairs() {
        // U+1F600 needs a surrogate pair in UTF-16
        let doc = doc_with_encoding("😀", encoding_rs::UTF_16LE, false);
        assert_eq!(doc.encode_content(), vec![0x3D, 0xD8, 0x00, 0xDE]);
    }

    #[test]
    fn encode_keeps_utf8_bom() {
        let doc = doc_with_encoding("Hi", encoding_rs::UTF_8, true);
        assert_eq!(doc.encode_content(), b"\xEF\xBB\xBFHi");
    }

    #[test]
    fn encode_adds_no_bom_when_absent() {
        let doc = doc_with_encoding("Hi", encoding_rs::UTF_8, false);
        assert_eq!(doc.encode_content(), b"Hi");
    }

    #[test]
    fn encode_latin1_has_no_bom() {
        let doc = doc_with_encoding("Helloé", encoding_rs::WINDOWS_1252, false);
        assert_eq!(doc.encode_content(), vec![0x48, 0x65, 0x6C, 0x6C, 0x6F, 0xE9]);
    }

    // --- Document::update_stats_cache ---

    #[test]
    fn char_count_counts_chars_not_bytes() {
        let mut doc = doc_with("café", LineEnding::Lf);
        doc.update_stats_cache();
        assert_eq!(doc.cached_char_count, 4);
    }

    #[test]
    fn char_count_empty_document_is_zero() {
        let mut doc = Document::default();
        doc.update_stats_cache();
        assert_eq!(doc.cached_char_count, 0);
    }

    // --- Notepad::title ---

    #[test]
    fn title_no_file_not_modified() {
        let n = Notepad::test_default();
        assert_eq!(n.title(), "Sans titre - Notepad");
    }

    #[test]
    fn title_no_file_modified() {
        let mut n = Notepad::test_default();
        n.active_doc_mut().is_modified = true;
        assert_eq!(n.title(), "Sans titre * - Notepad");
    }

    #[test]
    fn title_with_file_not_modified() {
        let mut n = Notepad::test_default();
        n.active_doc_mut().file_path = Some(PathBuf::from("/tmp/test.txt"));
        assert_eq!(n.title(), "test.txt - Notepad");
    }

    #[test]
    fn title_with_file_modified() {
        let mut n = Notepad::test_default();
        let doc = n.active_doc_mut();
        doc.file_path = Some(PathBuf::from("/tmp/test.txt"));
        doc.is_modified = true;
        assert_eq!(n.title(), "test.txt * - Notepad");
    }

    // --- Notepad::open_cli_files ---

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("notepad_cli_{}_{tag}.txt", std::process::id()))
    }

    fn temp_file(tag: &str, contents: &str) -> PathBuf {
        let path = temp_path(tag);
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn cli_file_reuses_startup_tab() {
        let path = temp_file("reuse", "hello");
        let mut n = Notepad::test_default();
        n.open_cli_files(std::slice::from_ref(&path));

        assert_eq!(n.tabs.len(), 1);
        assert_eq!(n.active_doc().file_path.as_ref(), Some(&path));
        assert_eq!(n.active_doc().content.text().trim_end(), "hello");
        assert!(!n.active_doc().is_modified);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cli_opens_one_tab_per_file() {
        let a = temp_file("multi_a", "aaa");
        let b = temp_file("multi_b", "bbb");
        let mut n = Notepad::test_default();
        n.open_cli_files(&[a.clone(), b.clone()]);

        assert_eq!(n.tabs.len(), 2);
        assert_eq!(n.active_tab, 1);
        assert_eq!(n.tabs[0].content.text().trim_end(), "aaa");
        assert_eq!(n.tabs[1].content.text().trim_end(), "bbb");

        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn cli_missing_file_becomes_new_document() {
        let path = temp_path("absent");
        let _ = std::fs::remove_file(&path);

        let mut n = Notepad::test_default();
        n.open_cli_files(std::slice::from_ref(&path));

        assert_eq!(n.tabs.len(), 1);
        assert_eq!(n.active_doc().file_path.as_ref(), Some(&path));
        assert!(n.active_doc().content.text().is_empty());
        assert!(!n.active_doc().is_modified);
    }

    #[test]
    fn cli_skips_directories() {
        let mut n = Notepad::test_default();
        n.open_cli_files(&[std::env::temp_dir()]);

        assert_eq!(n.tabs.len(), 1);
        assert!(n.active_doc().file_path.is_none());
    }

    #[test]
    fn cli_file_appends_after_restored_tabs() {
        let path = temp_file("append", "from cli");
        let mut n = Notepad::test_default();
        // Stand in for a restored session holding unsaved work
        n.tabs[0].content = text_editor::Content::with_text("restored work");
        n.tabs[0].is_modified = true;

        n.open_cli_files(std::slice::from_ref(&path));

        assert_eq!(n.tabs.len(), 2);
        assert_eq!(n.active_tab, 1);
        assert_eq!(n.tabs[0].content.text().trim_end(), "restored work");
        assert!(n.tabs[0].is_modified);
        assert_eq!(n.tabs[1].file_path.as_ref(), Some(&path));

        let _ = std::fs::remove_file(&path);
    }
}
