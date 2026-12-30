//! Core TUI types: modes, viewport, hit-test layout, input buffer, and actions.

use std::collections::HashMap;
use std::path::PathBuf;

use crate::ai::ProposedDiff;
use crate::domain::cond_fmt::ConditionalRule;
use crate::domain::format::CellFormat;
use crate::domain::sheet::Sheet;
use crate::domain::workbook::Workbook;
use crate::formula::{DepGraph, SpillMap};
use crate::recipe::RecipeStep;
use crate::tui::selection::{ClipboardRange, Selection};

/// Current interaction mode of the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Edit,
    Command,
    Search,
    Help,
    Stats,
    Info,
    CleanReview,
}

/// Cursor position and virtualized viewport window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub row_offset: usize,
    pub col_offset: usize,
    pub visible_rows: usize,
    pub visible_cols: usize,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            cursor_row: 0,
            cursor_col: 0,
            row_offset: 0,
            col_offset: 0,
            visible_rows: 24,
            visible_cols: 8,
        }
    }
}

/// Screen geometry captured during rendering for exact mouse hit-testing.
#[derive(Debug, Clone, Default)]
pub struct GridLayout {
    pub formula_bottom_y: u16,
    pub grid_top_y: u16,
    pub body_top_y: u16,
    pub grid_bottom_y: u16,
    pub grid_left_x: u16,
    pub gutter_w: u16,
    /// `(sheet_col_index, screen_x, width)` for each currently visible column.
    pub cols: Vec<(usize, u16, u16)>,
}

/// Exit confirmation state when exiting with unsaved edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitState {
    Running,
    Warned,
    Exiting,
}

/// Presentation, selection, workbook, and AI-review state attached to [`TuiExtras`].
#[derive(Debug, Clone, Default)]
pub struct ViewOpts {
    pub formats: HashMap<usize, CellFormat>,
    pub custom_widths: HashMap<usize, usize>,
    pub freeze_cols: usize,
    pub spills: SpillMap,
    pub selection: Option<Selection>,
    pub clipboard: Option<ClipboardRange>,
    pub workbook: Option<Workbook>,
    pub clean_queue: Vec<ProposedDiff>,
}

/// Extended engine state wired into the live TUI (DAG, WAL, filters, AI, CF).
#[derive(Debug, Clone, Default)]
pub struct TuiExtras {
    pub backup_sheet: Option<Sheet>,
    pub cond_rules: Vec<ConditionalRule>,
    pub dag: DepGraph,
    pub recipe: Vec<RecipeStep>,
    pub modal_title: String,
    pub modal_body: String,
    pub wal_path: Option<PathBuf>,
    pub view: ViewOpts,
}

/// Session flags and search/file metadata.
#[derive(Debug, Clone)]
pub struct SessionMeta {
    pub path: PathBuf,
    pub dirty: bool,
    pub quit: QuitState,
    pub last_search: String,
    pub needs_redraw: bool,
    pub last_sort: Option<(usize, bool)>,
    pub layout: GridLayout,
    pub extras: TuiExtras,
}

/// Single-line editable text buffer with char-indexed cursor.
#[derive(Debug, Clone, Default)]
pub struct InputBuf {
    pub text: String,
    pub cursor: usize,
}

impl InputBuf {
    pub fn set(&mut self, value: String) {
        self.cursor = value.chars().count();
        self.text = value;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    pub fn take(&mut self) -> String {
        self.cursor = 0;
        std::mem::take(&mut self.text)
    }

    pub fn insert_char(&mut self, ch: char) {
        let byte = self.byte_index(self.cursor);
        self.text.insert(byte, ch);
        self.cursor += 1;
    }

    pub fn insert_str(&mut self, s: &str) {
        for ch in s.chars() {
            if ch != '\r' && ch != '\n' {
                self.insert_char(ch);
            }
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let end = self.byte_index(self.cursor);
        self.cursor -= 1;
        let start = self.byte_index(self.cursor);
        self.text.drain(start..end);
    }

    pub fn delete(&mut self) {
        let len = self.text.chars().count();
        if self.cursor >= len {
            return;
        }
        let start = self.byte_index(self.cursor);
        let end = self.byte_index(self.cursor + 1);
        self.text.drain(start..end);
    }

    pub fn move_left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        let len = self.text.chars().count();
        self.cursor = (self.cursor + 1).min(len);
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    /// Split into `(before_cursor, after_cursor)` for rendering the cursor glyph.
    pub fn split_at_cursor(&self) -> (&str, &str) {
        let idx = self.byte_index(self.cursor);
        (&self.text[..idx], &self.text[idx..])
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(byte, _)| byte)
    }
}

/// High-level terminal-independent input actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Move(isize, isize),
    SelectMove(isize, isize),
    Copy,
    PasteRange,
    ResizeCol(isize),
    SwitchTab(usize),
    QuickPivot,
    QuickFilter,
    QuickFillDown,
    ReviewYes,
    ReviewNo,
    ReviewAll,
    Page(isize),
    ScrollRows(isize),
    ScrollCols(isize),
    HomeRow,
    EndRow,
    FirstCol,
    LastCol,
    Char(char),
    Paste(String),
    Enter,
    Tab(isize),
    EditCell,
    EditFormula,
    InputLeft,
    InputRight,
    InputHome,
    InputEnd,
    Backspace,
    Delete,
    Escape,
    Undo,
    Redo,
    Save,
    SortAsc,
    SortDesc,
    AddRow,
    AddCol,
    StartSearch,
    NextSearch,
    StartCommand,
    ToggleHelp,
    Click(u16, u16),
    Quit,
}
