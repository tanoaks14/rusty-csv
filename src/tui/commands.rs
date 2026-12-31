//! Command palette handlers, search, sort, filter, save, and row/column ops
//! for [`TuiApp`].

use std::path::PathBuf;

use crate::domain::address::index_to_col;
use crate::domain::sheet::{CellEntry, Sheet, UndoOutcome, parse_coords};
use crate::error::AppResult;
use crate::formula::{eval_sheet_formula, format_value};
use crate::ops::{FilterOp, filter_sheet, save_sheet, sort_sheet};
use crate::recipe::RecipeStep;
use crate::storage::wal::truncate_wal;
use crate::tui::state::{Mode, QuitState, TuiApp};

impl TuiApp {
    pub(crate) fn add_row(&mut self) {
        let row = self.sheet.nrows();
        let blank = vec![CellEntry::Empty; self.sheet.ncols()];
        if self.sheet.insert_row(row, blank).is_ok() {
            self.meta.dirty = true;
            self.sync_row_inserted(row);
            self.jump_to(row, self.viewport.cursor_col);
            self.status = format!("Added row {}", row + 1);
        }
    }

    pub(crate) fn add_col(&mut self, name: Option<&str>) {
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

    pub(crate) fn do_undo(&mut self) {
        match self.sheet.undo_detailed() {
            UndoOutcome::None => "Nothing to undo".clone_into(&mut self.status),
            UndoOutcome::Cell(c, r) => {
                self.recalc_cells(&[(c, r)]);
                "Undone".clone_into(&mut self.status);
            }
            UndoOutcome::RowInserted(r) => {
                self.sync_row_inserted(r);
                self.jump_to(r, self.viewport.cursor_col);
                "Undone row delete".clone_into(&mut self.status);
            }
            UndoOutcome::RowDeleted(r) => {
                self.sync_row_deleted(r);
                self.jump_to(r, self.viewport.cursor_col);
                "Undone row insert".clone_into(&mut self.status);
            }
        }
    }

    pub(crate) fn do_redo(&mut self) {
        match self.sheet.redo_detailed() {
            UndoOutcome::None => "Nothing to redo".clone_into(&mut self.status),
            UndoOutcome::Cell(c, r) => {
                self.recalc_cells(&[(c, r)]);
                "Redone".clone_into(&mut self.status);
            }
            UndoOutcome::RowInserted(r) => {
                self.sync_row_inserted(r);
                self.jump_to(r, self.viewport.cursor_col);
                "Redone row insert".clone_into(&mut self.status);
            }
            UndoOutcome::RowDeleted(r) => {
                self.sync_row_deleted(r);
                self.jump_to(r, self.viewport.cursor_col);
                "Redone row delete".clone_into(&mut self.status);
            }
        }
    }

    pub(crate) fn do_sort(&mut self, col: usize, ascending: bool) {
        let label = index_to_col(col);
        match sort_sheet(&mut self.sheet, &label, ascending) {
            Ok(()) => {
                self.meta.extras.recipe.push(RecipeStep::Sort {
                    col: label.clone(),
                    ascending,
                });
                self.meta.dirty = true;
                self.meta.last_sort = Some((col, ascending));
                self.recompute();
                let dir = if ascending { "asc" } else { "desc" };
                self.status = format!("Sorted by column {label} ({dir})");
            }
            Err(err) => self.status = format!("Sort error: {err}"),
        }
    }

    pub(crate) fn run_search(&mut self, query: &str) {
        if query.is_empty() {
            return;
        }
        query.clone_into(&mut self.meta.last_search);
        self.repeat_search();
    }

    pub(crate) fn repeat_search(&mut self) {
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

    pub(crate) fn run_command(&mut self, raw: &str) {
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
            "stats" => {
                let summary = crate::ops::format_summary(
                    &crate::ops::summarize_sheet(&self.sheet),
                    self.sheet.nrows(),
                );
                self.show_modal("Column Statistics", summary);
            }
            "help" => self.mode = Mode::Help,
            other => self.run_tool_command(other, &args),
        }
    }

    pub(crate) fn request_quit(&mut self, force: bool) {
        if force || !self.meta.dirty || self.meta.quit == QuitState::Warned {
            self.meta.quit = QuitState::Exiting;
        } else {
            self.meta.quit = QuitState::Warned;
            "Unsaved changes — press q again or :q! to discard, Ctrl+S to save"
                .clone_into(&mut self.status);
        }
    }

    pub(crate) fn cmd_save(&mut self, args: &[&str]) {
        let dest = args
            .first()
            .map_or_else(|| self.meta.path.clone(), PathBuf::from);
        let is_xlsx = dest
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"));
        let res = if is_xlsx
            && let Some(wb) = &self.meta.extras.view.workbook
            && wb.len() > 1
        {
            self.sync_active_into_workbook();
            match &self.meta.extras.view.workbook {
                Some(synced) => crate::storage::xlsx::write_workbook_xlsx(&dest, synced),
                None => save_sheet(&self.sheet, &dest),
            }
        } else {
            save_sheet(&self.sheet, &dest)
        };
        match res {
            Ok(()) => {
                if let Some(wal) = &self.meta.extras.wal_path {
                    let _ = truncate_wal(wal);
                }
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
                if self.meta.extras.backup_sheet.is_none() {
                    self.meta.extras.backup_sheet = Some(self.sheet.clone());
                }
                self.meta.extras.recipe.push(RecipeStep::Filter {
                    col: col.to_owned(),
                    op: op_s.to_owned(),
                    value: val.to_owned(),
                });
                self.sheet = filtered;
                self.viewport.cursor_row = 0;
                self.viewport.row_offset = 0;
                self.meta.dirty = true;
                self.recompute();
                self.status = format!(
                    "Filtered to {} rows (:unfilter to restore)",
                    self.sheet.nrows()
                );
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
}
