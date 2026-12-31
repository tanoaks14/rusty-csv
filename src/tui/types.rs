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

/// High-level terminal-independent input actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Move(isize, isize),
    SelectMove(isize, isize),
    Copy,
    Cut,
    YankRow,
    PasteRange,
    InsertPaste,
    InsertRowAbove,
    InsertRowBelow,
    DeleteRow,
    AutoFitCol,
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
    InputUp,
    InputDown,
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
