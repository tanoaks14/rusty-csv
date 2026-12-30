//! Pure state machine and keyboard/mouse reducer for the virtualized TUI.
//!
//! Zero terminal I/O here — all navigation, editing, cursor motion, mouse
//! hit-testing, search, and command execution are unit-testable without a TTY.

use std::path::PathBuf;

use crate::domain::address::{format_cell_ref, index_to_col};
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet, parse_coords};
use crate::error::AppResult;
use crate::formula::{eval_sheet_all, eval_sheet_formula, format_value};
use crate::ops::{FilterOp, filter_sheet, save_sheet, sort_sheet};
pub use crate::tui::types::{Action, GridLayout, InputBuf, Mode, QuitState, SessionMeta, Viewport};

const MAX_COL_WIDTH: usize = 24;
const MIN_COL_WIDTH: usize = 6;
const WIDTH_SAMPLE_ROWS: usize = 512;

/// Complete TUI application state with cached evaluation matrix and hit layout.
#[derive(Debug)]
pub struct TuiApp {
    pub sheet: Sheet,
    pub meta: SessionMeta,
    pub eval_cache: Vec<Vec<Value>>,
    pub col_widths: Vec<usize>,
    pub viewport: Viewport,
    pub layout: GridLayout,
    pub mode: Mode,
    pub input: InputBuf,
    pub status: String,
}

impl TuiApp {
    /// Construct a new TUI session, evaluating formulas and sampling widths once.
    pub fn new(sheet: Sheet, path: PathBuf) -> Self {
        let eval_cache = eval_sheet_all(&sheet);
        let col_widths = compute_widths(&sheet, &eval_cache);
        let status = format!(
            "{}x{} | click/arrows/Tab · Enter/F2 edit · Ctrl+S save · ? help",
            sheet.nrows(),
            sheet.ncols()
        );
        Self {
            sheet,
            meta: SessionMeta {
                path,
                dirty: false,
                quit: QuitState::Running,
                last_search: String::new(),
                needs_redraw: true,
                last_sort: None,
            },
            eval_cache,
            col_widths,
            viewport: Viewport::default(),
            layout: GridLayout::default(),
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
            Mode::Help | Mode::Stats => {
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
        match action {
            Action::Move(dr, dc) => self.move_cursor(*dr, *dc),
            Action::Tab(dc) => self.move_cursor(0, *dc),
            Action::Page(dir) => {
                let step = isize::try_from(self.viewport.visible_rows.max(1)).unwrap_or(20);
                self.move_cursor(dir.saturating_mul(step), 0);
            }
            Action::ScrollRows(delta) => self.scroll_rows(*delta),
            Action::ScrollCols(delta) => self.scroll_cols(*delta),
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
            Action::Enter | Action::EditCell => self.begin_edit(self.active_raw()),
            Action::EditFormula => self.begin_edit("=".to_owned()),
            Action::Paste(text) => self.begin_edit(text.replace(['\r', '\n'], " ")),
            Action::Delete | Action::Backspace => self.clear_active_cell(),
            Action::Undo => self.do_undo(),
            Action::Redo => self.do_redo(),
            Action::Save => self.cmd_save(&[]),
            Action::SortAsc => self.do_sort(self.viewport.cursor_col, true),
            Action::SortDesc => self.do_sort(self.viewport.cursor_col, false),
            Action::AddRow => self.add_row(),
            Action::AddCol => self.add_col(None),
            Action::StartSearch => {
                self.input.clear();
                self.mode = Mode::Search;
            }
            Action::NextSearch => self.repeat_search(),
            Action::StartCommand => {
                self.input.clear();
                self.mode = Mode::Command;
            }
            Action::ToggleHelp => self.mode = Mode::Help,
            Action::Click(x, y) => self.handle_click(*x, *y),
            Action::Quit => self.request_quit(false),
            _ => {}
        }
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
            Action::Tab(dc) if self.mode == Mode::Edit => {
                let text = self.input.take();
                self.mode = Mode::Normal;
                self.commit_edit(&text);
                self.move_cursor(0, *dc);
            }
            Action::Enter => self.finish_input(true),
            Action::Click(x, y) if *y >= self.layout.grid_top_y => {
                self.finish_input(false);
                self.handle_click(*x, *y);
            }
            _ => {}
        }
    }

    fn begin_edit(&mut self, initial: String) {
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

    fn handle_click(&mut self, x: u16, y: u16) {
        if y < self.layout.formula_bottom_y {
            self.begin_edit(self.active_raw());
            return;
        }
        if y < self.layout.grid_top_y || y >= self.layout.grid_bottom_y {
            return;
        }
        let col_hit = self
            .layout
            .cols
            .iter()
            .find(|&&(_, cx, cw)| x >= cx && x < cx.saturating_add(cw))
            .map(|&(c, _, _)| c);
        let Some(col) = col_hit else {
            return;
        };
        if y < self.layout.body_top_y {
            let asc = self.meta.last_sort != Some((col, true));
            self.do_sort(col, asc);
            return;
        }
        let row = self.viewport.row_offset + usize::from(y - self.layout.body_top_y);
        if row >= self.sheet.nrows() {
            return;
        }
        if row == self.viewport.cursor_row && col == self.viewport.cursor_col {
            self.begin_edit(self.active_raw());
        } else {
            self.jump_to(row, col);
        }
    }

    fn scroll_rows(&mut self, delta: isize) {
        let max_off = self
            .sheet
            .nrows()
            .saturating_sub(self.viewport.visible_rows);
        self.viewport.row_offset = self
            .viewport
            .row_offset
            .saturating_add_signed(delta)
            .min(max_off);
    }

    fn scroll_cols(&mut self, delta: isize) {
        let max_off = self.sheet.ncols().saturating_sub(1);
        self.viewport.col_offset = self
            .viewport
            .col_offset
            .saturating_add_signed(delta)
            .min(max_off);
    }

    fn move_cursor(&mut self, dr: isize, dc: isize) {
        let max_row = self.sheet.nrows().saturating_sub(1);
        let max_col = self.sheet.ncols().saturating_sub(1);
        let next_row = self
            .viewport
            .cursor_row
            .saturating_add_signed(dr)
            .min(max_row);
        let next_col = self
            .viewport
            .cursor_col
            .saturating_add_signed(dc)
            .min(max_col);
        self.jump_to(next_row, next_col);
    }

    fn jump_to(&mut self, row: usize, col: usize) {
        self.viewport.cursor_row = row.min(self.sheet.nrows().saturating_sub(1));
        self.viewport.cursor_col = col.min(self.sheet.ncols().saturating_sub(1));
        self.clamp_scroll();
    }

    fn clamp_scroll(&mut self) {
        let v = &mut self.viewport;
        if v.cursor_row < v.row_offset {
            v.row_offset = v.cursor_row;
        } else if v.cursor_row >= v.row_offset.saturating_add(v.visible_rows) {
            v.row_offset = v
                .cursor_row
                .saturating_sub(v.visible_rows.saturating_sub(1));
        }
        if v.cursor_col < v.col_offset {
            v.col_offset = v.cursor_col;
        } else if v.cursor_col >= v.col_offset.saturating_add(v.visible_cols) {
            v.col_offset = v
                .cursor_col
                .saturating_sub(v.visible_cols.saturating_sub(1));
        }
    }

    fn commit_edit(&mut self, text: &str) {
        let entry = Sheet::parse_input(text);
        self.sheet
            .set_cell(self.viewport.cursor_col, self.viewport.cursor_row, entry);
        self.meta.dirty = true;
        self.recompute();
        self.status = format!("Updated {}", self.active_ref());
    }

    fn clear_active_cell(&mut self) {
        if self.sheet.nrows() == 0 || self.sheet.ncols() == 0 {
            return;
        }
        self.sheet.set_cell(
            self.viewport.cursor_col,
            self.viewport.cursor_row,
            CellEntry::Empty,
        );
        self.meta.dirty = true;
        self.recompute();
        self.status = format!("Cleared {}", self.active_ref());
    }

    fn add_row(&mut self) {
        let row = self.sheet.nrows();
        self.sheet.set_cell(0, row, CellEntry::Empty);
        self.meta.dirty = true;
        self.recompute();
        self.jump_to(row, self.viewport.cursor_col);
        self.status = format!("Added row {}", row + 1);
    }

    fn add_col(&mut self, name: Option<&str>) {
        let col = self.sheet.ncols();
        let row = self.viewport.cursor_row;
        self.sheet.set_cell(col, row, CellEntry::Empty);
        if let Some(hdr) = name {
            let _ = self.sheet.set_header(col, hdr.to_owned());
        }
        self.meta.dirty = true;
        self.recompute();
        self.jump_to(row, col);
        self.status = format!("Added column {}", index_to_col(col));
    }

    fn do_undo(&mut self) {
        if self.sheet.undo() {
            self.recompute();
            "Undone".clone_into(&mut self.status);
        } else {
            "Nothing to undo".clone_into(&mut self.status);
        }
    }

    fn do_redo(&mut self) {
        if self.sheet.redo() {
            self.recompute();
            "Redone".clone_into(&mut self.status);
        } else {
            "Nothing to redo".clone_into(&mut self.status);
        }
    }

    fn do_sort(&mut self, col: usize, ascending: bool) {
        let label = index_to_col(col);
        match sort_sheet(&mut self.sheet, &label, ascending) {
            Ok(()) => {
                self.meta.dirty = true;
                self.meta.last_sort = Some((col, ascending));
                self.recompute();
                let dir = if ascending { "asc" } else { "desc" };
                self.status = format!("Sorted by column {label} ({dir})");
            }
            Err(err) => self.status = format!("Sort error: {err}"),
        }
    }

    fn run_search(&mut self, query: &str) {
        if query.is_empty() {
            return;
        }
        query.clone_into(&mut self.meta.last_search);
        self.repeat_search();
    }

    fn repeat_search(&mut self) {
        let needle = self.meta.last_search.to_lowercase();
        if needle.is_empty() || self.eval_cache.is_empty() {
            "No search query".clone_into(&mut self.status);
            return;
        }
        let nrows = self.eval_cache.len();
        let ncols = self.sheet.ncols().max(1);
        let total = nrows.saturating_mul(ncols);
        let start = self.viewport.cursor_row.saturating_mul(ncols) + self.viewport.cursor_col + 1;
        for step in 0..total {
            let idx = (start + step) % total;
            let r = idx / ncols;
            let c = idx % ncols;
            if let Some(val) = self.eval_cache.get(r).and_then(|row| row.get(c))
                && format_value(val).to_lowercase().contains(&needle)
            {
                self.jump_to(r, c);
                self.status = format!("Found '{}' at {}", self.meta.last_search, self.active_ref());
                return;
            }
        }
        self.status = format!("Not found: '{}'", self.meta.last_search);
    }

    fn run_command(&mut self, raw: &str) {
        let mut parts = raw.split_whitespace();
        let Some(cmd) = parts.next() else {
            return;
        };
        let args: Vec<&str> = parts.collect();
        match cmd {
            "q" | "quit" => self.request_quit(false),
            "q!" | "quit!" => self.request_quit(true),
            "w" | "save" => self.cmd_save(&args),
            "wq" => {
                self.cmd_save(&args);
                if !self.meta.dirty {
                    self.meta.quit = QuitState::Exiting;
                }
            }
            "goto" | "g" => self.cmd_goto(&args),
            "sort" => self.cmd_sort(&args),
            "filter" => self.cmd_filter(&args),
            "eval" => self.cmd_eval(&args),
            "addrow" => self.add_row(),
            "addcol" => self.add_col(args.first().copied()),
            "stats" => self.mode = Mode::Stats,
            "help" => self.mode = Mode::Help,
            other => self.status = format!("Unknown command ':{other}'"),
        }
    }

    fn request_quit(&mut self, force: bool) {
        if force || !self.meta.dirty || self.meta.quit == QuitState::Warned {
            self.meta.quit = QuitState::Exiting;
        } else {
            self.meta.quit = QuitState::Warned;
            "Unsaved changes — press q again or :q! to discard, Ctrl+S to save"
                .clone_into(&mut self.status);
        }
    }

    fn cmd_save(&mut self, args: &[&str]) {
        let dest = args
            .first()
            .map_or_else(|| self.meta.path.clone(), PathBuf::from);
        match save_sheet(&self.sheet, &dest) {
            Ok(()) => {
                self.meta.path.clone_from(&dest);
                self.meta.dirty = false;
                self.status = format!("Saved to {}", dest.display());
            }
            Err(err) => self.status = format!("Save failed: {err}"),
        }
    }

    fn cmd_goto(&mut self, args: &[&str]) {
        let Some(&target) = args.first() else {
            "Usage: :goto <row|A1>".clone_into(&mut self.status);
            return;
        };
        if let Ok((col, row)) = parse_coords(target) {
            self.jump_to(row, col);
            self.status = format!("Jumped to {}", self.active_ref());
        } else if let Ok(row_1) = target.parse::<usize>()
            && row_1 > 0
        {
            self.jump_to(row_1 - 1, self.viewport.cursor_col);
            self.status = format!("Jumped to row {}", self.viewport.cursor_row + 1);
        } else {
            self.status = format!("Invalid target '{target}'");
        }
    }

    fn cmd_sort(&mut self, args: &[&str]) {
        let Some(&col_sel) = args.first() else {
            "Usage: :sort <col> [asc|desc]".clone_into(&mut self.status);
            return;
        };
        let asc = !args.get(1).is_some_and(|d| d.eq_ignore_ascii_case("desc"));
        match self.sheet.find_column(col_sel) {
            Ok(idx) => self.do_sort(idx, asc),
            Err(err) => self.status = format!("Sort error: {err}"),
        }
    }

    fn cmd_filter(&mut self, args: &[&str]) {
        let (Some(&col), Some(&op_s), Some(&val)) = (args.first(), args.get(1), args.get(2)) else {
            "Usage: :filter <col> <op> <value>".clone_into(&mut self.status);
            return;
        };
        let res: AppResult<Sheet> =
            FilterOp::parse(op_s).and_then(|op| filter_sheet(&self.sheet, col, op, val));
        match res {
            Ok(filtered) => {
                self.sheet = filtered;
                self.viewport.cursor_row = 0;
                self.viewport.row_offset = 0;
                self.meta.dirty = true;
                self.recompute();
                self.status = format!("Filtered to {} rows", self.sheet.nrows());
            }
            Err(err) => self.status = format!("Filter error: {err}"),
        }
    }

    fn cmd_eval(&mut self, args: &[&str]) {
        let expr = args.join(" ");
        match eval_sheet_formula(&self.sheet, &expr) {
            Ok(val) => self.status = format!("= {}", format_value(&val)),
            Err(err) => self.status = format!("Eval error: {err}"),
        }
    }

    fn recompute(&mut self) {
        self.eval_cache = eval_sheet_all(&self.sheet);
        self.col_widths = compute_widths(&self.sheet, &self.eval_cache);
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
        assert_eq!(a.active_ref(), "B2"); // Enter advances down like Excel
        assert!(a.meta.dirty);
        assert_eq!(a.eval_cache[0][2], Value::Number(70.0));
        a.apply(&Action::Undo);
        assert_eq!(a.eval_cache[0][2], Value::Number(30.0));
        Ok(())
    }

    #[test]
    fn mouse_click_selects_double_click_edits_header_sorts() -> AppResult<()> {
        let mut a = app()?;
        a.layout = GridLayout {
            formula_bottom_y: 3,
            grid_top_y: 3,
            body_top_y: 5,
            grid_bottom_y: 12,
            grid_left_x: 0,
            gutter_w: 5,
            cols: vec![(0, 5, 10), (1, 15, 10), (2, 25, 10)],
        };
        a.apply(&Action::Click(17, 6)); // B2
        assert_eq!(a.active_ref(), "B2");
        a.apply(&Action::Click(17, 6)); // click selected cell -> edit
        assert_eq!(a.mode, Mode::Edit);
        a.apply(&Action::Escape);
        a.apply(&Action::Click(17, 4)); // header B -> sort asc
        assert_eq!(a.meta.last_sort, Some((1, true)));
        a.apply(&Action::Click(17, 4)); // click again -> sort desc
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
