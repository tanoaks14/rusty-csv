//! Pure state machine and keyboard/mouse reducer for the virtualized TUI.
//!
//! Zero terminal I/O here — command handlers live in `tui::commands`.

use std::path::PathBuf;

use crate::domain::address::{format_cell_ref, index_to_col};
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::{DepGraph, compute_spills, eval_sheet_all, format_value};
pub use crate::tui::types::{
    Action, GridLayout, InputBuf, Mode, QuitState, SessionMeta, TuiExtras, ViewOpts, Viewport,
};

const MAX_COL_WIDTH: usize = 24;
const MIN_COL_WIDTH: usize = 6;
const WIDTH_SAMPLE_ROWS: usize = 512;

/// Complete TUI application state with cached evaluation matrix and widths.
#[derive(Debug)]
pub struct TuiApp {
    pub sheet: Sheet,
    pub meta: SessionMeta,
    pub eval_cache: Vec<Vec<Value>>,
    pub col_widths: Vec<usize>,
    pub viewport: Viewport,
    pub mode: Mode,
    pub input: InputBuf,
    pub status: String,
}

impl TuiApp {
    /// Construct a new TUI session, evaluating formulas and sampling widths once.
    pub fn new(sheet: Sheet, path: PathBuf) -> Self {
        let eval_cache = eval_sheet_all(&sheet);
        let col_widths = compute_widths(&sheet, &eval_cache);
        let spills = compute_spills(&sheet, &eval_cache);
        let status = format!(
            "{}x{} | click/arrows/Tab · Enter/F2 edit · Ctrl+S save · ? help",
            sheet.nrows(),
            sheet.ncols()
        );
        let dag = DepGraph::from_sheet(&sheet);
        Self {
            sheet,
            meta: SessionMeta {
                path,
                dirty: false,
                quit: QuitState::Running,
                last_search: String::new(),
                needs_redraw: true,
                last_sort: None,
                layout: GridLayout::default(),
                extras: TuiExtras {
                    dag,
                    view: ViewOpts {
                        spills,
                        ..ViewOpts::default()
                    },
                    ..TuiExtras::default()
                },
            },
            eval_cache,
            col_widths,
            viewport: Viewport::default(),
            mode: Mode::Normal,
            input: InputBuf::default(),
            status,
        }
    }

    /// Raw formula/value string displayed in the formula bar for the active cell.
    pub fn active_raw(&self) -> String {
        match self
            .sheet
            .get(self.viewport.cursor_col, self.viewport.cursor_row)
        {
            Some(CellEntry::Formula(src)) => format!("={src}"),
            Some(CellEntry::Value(v)) => format_value(v),
            Some(CellEntry::Empty) | None => String::new(),
        }
    }

    /// Active cell reference label such as `"B4"`.
    pub fn active_ref(&self) -> String {
        format_cell_ref(self.viewport.cursor_col, self.viewport.cursor_row)
    }

    /// Update viewport dimensions after terminal layout/resize.
    pub fn set_viewport_size(&mut self, rows: usize, cols: usize) {
        let r = rows.max(1);
        let c = cols.max(1);
        if self.viewport.visible_rows != r || self.viewport.visible_cols != c {
            self.viewport.visible_rows = r;
            self.viewport.visible_cols = c;
            self.clamp_scroll();
            self.meta.needs_redraw = true;
        }
    }

    /// Handle one decoded input [`Action`].
    pub fn apply(&mut self, action: &Action) {
        self.meta.needs_redraw = true;
        match self.mode {
            Mode::Normal => self.apply_normal(action),
            Mode::Edit | Mode::Command | Mode::Search => self.apply_input(action),
            Mode::CleanReview => match action {
                Action::ReviewYes => self.review_step(true, false),
                Action::ReviewNo => self.review_step(false, false),
                Action::ReviewAll => self.review_step(false, true),
                Action::Escape | Action::Quit => self.mode = Mode::Normal,
                _ => {}
            },
            Mode::Help | Mode::Stats | Mode::Info => {
                if matches!(
                    action,
                    Action::Escape
                        | Action::Enter
                        | Action::Quit
                        | Action::ToggleHelp
                        | Action::Click(_, _)
                ) {
                    self.mode = Mode::Normal;
                }
            }
        }
    }

    fn apply_normal(&mut self, action: &Action) {
        if !matches!(action, Action::Quit) {
            self.meta.quit = QuitState::Running;
        }
        if self.apply_normal_nav(action) {
            return;
        }
        match action {
            Action::Enter | Action::EditCell => self.begin_edit(self.active_raw()),
            Action::EditFormula => self.begin_edit("=".to_owned()),
            Action::Paste(t) => self.begin_edit(t.replace(['\r', '\n'], " ")),
            Action::Delete | Action::Backspace => self.clear_active_cell(),
            Action::Copy => self.copy_active(),
            Action::PasteRange => self.paste_active(),
            Action::ResizeCol(d) => self.resize_active_col(*d),
            Action::SwitchTab(idx) => self.switch_tab(*idx),
            Action::QuickPivot => self.quick_pivot_tab(),
            Action::QuickFilter => self.quick_filter_toggle(),
            Action::QuickFillDown => self.quick_fill_down(),
            Action::Undo => self.do_undo(),
            Action::Redo => self.do_redo(),
            Action::Save => self.cmd_save(&[]),
            Action::SortAsc => self.do_sort(self.viewport.cursor_col, true),
            Action::SortDesc => self.do_sort(self.viewport.cursor_col, false),
            Action::AddRow => self.add_row(),
            Action::AddCol => self.add_col(None),
            Action::StartSearch => self.enter_mode(Mode::Search),
            Action::NextSearch => self.repeat_search(),
            Action::StartCommand => self.enter_mode(Mode::Command),
            Action::ToggleHelp => self.mode = Mode::Help,
            Action::Click(x, y) => self.handle_click(*x, *y),
            Action::Quit => self.request_quit(false),
            _ => {}
        }
    }

    fn enter_mode(&mut self, mode: Mode) {
        self.input.clear();
        self.mode = mode;
    }

    fn apply_normal_nav(&mut self, action: &Action) -> bool {
        match action {
            Action::Move(dr, dc) => {
                self.meta.extras.view.selection = None;
                self.move_cursor(*dr, *dc);
            }
            Action::SelectMove(dr, dc) => self.extend_selection(*dr, *dc),
            Action::Tab(dc) => {
                self.meta.extras.view.selection = None;
                self.move_cursor(0, *dc);
            }
            Action::Page(dir) => {
                let step = isize::try_from(self.viewport.visible_rows.max(1)).unwrap_or(20);
                self.move_cursor(dir.saturating_mul(step), 0);
            }
            Action::ScrollRows(d) => self.scroll_rows(*d),
            Action::ScrollCols(d) => self.scroll_cols(*d),
            Action::HomeRow => self.jump_to(0, self.viewport.cursor_col),
            Action::EndRow => self.jump_to(
                self.sheet.nrows().saturating_sub(1),
                self.viewport.cursor_col,
            ),
            Action::FirstCol => self.jump_to(self.viewport.cursor_row, 0),
            Action::LastCol => self.jump_to(
                self.viewport.cursor_row,
                self.sheet.ncols().saturating_sub(1),
            ),
            _ => return false,
        }
        true
    }

    fn apply_input(&mut self, action: &Action) {
        match action {
            Action::Escape => {
                self.input.clear();
                self.mode = Mode::Normal;
            }
            Action::Backspace => self.input.backspace(),
            Action::Delete => self.input.delete(),
            Action::InputLeft => self.input.move_left(),
            Action::InputRight => self.input.move_right(),
            Action::InputHome => self.input.home(),
            Action::InputEnd => self.input.end(),
            Action::Char(c) => self.input.insert_char(*c),
            Action::Paste(text) => self.input.insert_str(text),
            Action::Tab(_) if self.mode == Mode::Command => {
                if let Some(c) = crate::tui::cmd_complete::complete_command(
                    &self.input.text,
                    self.sheet.headers(),
                ) {
                    self.input.set(c);
                }
            }
            Action::Tab(dc) if self.mode == Mode::Edit => {
                if let Some(c) = crate::tui::cmd_complete::complete_formula_input(
                    &self.input.text,
                    self.sheet.headers(),
                ) {
                    self.input.set(c);
                    return;
                }
                let text = self.input.take();
                self.mode = Mode::Normal;
                self.commit_edit(&text);
                self.move_cursor(0, *dc);
            }
            Action::Enter => self.finish_input(true),
            Action::Click(x, y) if *y >= self.meta.layout.grid_top_y => {
                self.finish_input(false);
                self.handle_click(*x, *y);
            }
            _ => {}
        }
    }

    pub(crate) fn begin_edit(&mut self, initial: String) {
        self.input.set(initial);
        self.mode = Mode::Edit;
    }

    fn finish_input(&mut self, advance_down: bool) {
        let text = self.input.take();
        let prev = self.mode;
        self.mode = Mode::Normal;
        match prev {
            Mode::Edit => {
                self.commit_edit(&text);
                if advance_down && self.viewport.cursor_row + 1 < self.sheet.nrows() {
                    self.move_cursor(1, 0);
                }
            }
            Mode::Search => self.run_search(&text),
            Mode::Command => self.run_command(&text),
            _ => {}
        }
    }

    pub(crate) fn recompute(&mut self) {
        self.eval_cache = eval_sheet_all(&self.sheet);
        self.meta.extras.view.spills = compute_spills(&self.sheet, &self.eval_cache);
        let mut widths = compute_widths(&self.sheet, &self.eval_cache);
        for (&col, &custom) in &self.meta.extras.view.custom_widths {
            if let Some(slot) = widths.get_mut(col) {
                *slot = custom;
            }
        }
        self.col_widths = widths;
        self.rebuild_dag();
        self.clamp_scroll();
    }
}

fn compute_widths(sheet: &Sheet, cache: &[Vec<Value>]) -> Vec<usize> {
    (0..sheet.ncols())
        .map(|c| {
            let mut w = MIN_COL_WIDTH
                .max(index_to_col(c).chars().count())
                .max(sheet.headers()[c].chars().count());
            for row in cache.iter().take(WIDTH_SAMPLE_ROWS) {
                if let Some(val) = row.get(c) {
                    w = w.max(format_value(val).chars().count());
                }
            }
            w.min(MAX_COL_WIDTH)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Action, GridLayout, Mode, QuitState, TuiApp};
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    fn app() -> AppResult<TuiApp> {
        let mut s = Sheet::new(
            vec!["item".to_owned(), "qty".to_owned(), "total".to_owned()],
            vec![],
        );
        s.set_input("A1", "apple")?;
        s.set_input("B1", "3")?;
        s.set_input("C1", "=B1*10")?;
        s.set_input("A2", "banana")?;
        s.set_input("B2", "5")?;
        s.set_input("C2", "=B2*10")?;
        Ok(TuiApp::new(s, PathBuf::from("sample.csv")))
    }

    #[test]
    fn navigates_edits_recalcs_and_undoes() -> AppResult<()> {
        let mut a = app()?;
        a.apply(&Action::Tab(1));
        assert_eq!(a.active_ref(), "B1");
        a.apply(&Action::EditCell);
        assert_eq!(a.mode, Mode::Edit);
        a.input.set("7".to_owned());
        a.apply(&Action::Enter);
        assert_eq!(a.mode, Mode::Normal);
        assert_eq!(a.active_ref(), "B2");
        assert!(a.meta.dirty);
        assert_eq!(a.eval_cache[0][2], Value::Number(70.0));
        a.apply(&Action::Undo);
        assert_eq!(a.eval_cache[0][2], Value::Number(30.0));
        Ok(())
    }

    #[test]
    fn mouse_click_selects_double_click_edits_header_sorts() -> AppResult<()> {
        let mut a = app()?;
        a.meta.layout = GridLayout {
            formula_bottom_y: 3,
            grid_top_y: 3,
            body_top_y: 5,
            grid_bottom_y: 12,
            grid_left_x: 0,
            gutter_w: 5,
            cols: vec![(0, 5, 10), (1, 15, 10), (2, 25, 10)],
        };
        a.apply(&Action::Click(17, 6));
        assert_eq!(a.active_ref(), "B2");
        a.apply(&Action::Click(17, 6));
        assert_eq!(a.mode, Mode::Edit);
        a.apply(&Action::Escape);
        a.apply(&Action::Click(17, 4));
        assert_eq!(a.meta.last_sort, Some((1, true)));
        a.apply(&Action::Click(17, 4));
        assert_eq!(a.meta.last_sort, Some((1, false)));
        Ok(())
    }

    #[test]
    fn input_cursor_edits_in_middle() -> AppResult<()> {
        let mut a = app()?;
        a.apply(&Action::EditFormula);
        for ch in "123".chars() {
            a.apply(&Action::Char(ch));
        }
        a.apply(&Action::InputLeft);
        a.apply(&Action::Char('+'));
        assert_eq!(a.input.text, "=12+3");
        a.apply(&Action::Enter);
        assert_eq!(a.eval_cache[0][0], Value::Number(15.0));
        Ok(())
    }

    #[test]
    fn dirty_quit_warns_then_exits() -> AppResult<()> {
        let mut a = app()?;
        a.meta.dirty = true;
        a.apply(&Action::Quit);
        assert_eq!(a.meta.quit, QuitState::Warned);
        a.apply(&Action::Quit);
        assert_eq!(a.meta.quit, QuitState::Exiting);
        Ok(())
    }
}
