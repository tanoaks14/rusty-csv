//! Row insert/delete/duplicate, insert-paste, cut, and row yank for [`TuiApp`].

use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::shift_formula;
use crate::tui::selection::{ClipboardRange, Selection, copy_range};
use crate::tui::state::TuiApp;

/// Parse a row insertion/deletion position (`top`, `mid`, `bottom`, or 1-based row).
pub(crate) fn parse_row_pos(
    arg: Option<&str>,
    cursor: usize,
    nrows: usize,
) -> Result<usize, String> {
    match arg.map(str::to_ascii_lowercase).as_deref() {
        None => Ok(cursor.min(nrows)),
        Some("top") => Ok(0),
        Some("mid" | "middle") => Ok(nrows / 2),
        Some("bottom" | "end") => Ok(nrows),
        Some(raw) => raw
            .parse::<usize>()
            .ok()
            .filter(|&n| n >= 1)
            .map(|n| (n - 1).min(nrows))
            .ok_or_else(|| format!("invalid row position '{raw}' (use top, mid, bottom, or >=1)")),
    }
}

impl TuiApp {
    /// Dispatch `:insertrow`, `:delrow`, `:duprow`, `:insertpaste`, `:autofit`.
    pub(crate) fn row_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "insertrow" => self.cmd_insertrow(args),
            "delrow" => self.cmd_delrow(args),
            "duprow" => self.duplicate_active_row(),
            "insertpaste" => self.cmd_insertpaste(args),
            "autofit" => self.cmd_autofit(args),
            _ => return false,
        }
        true
    }

    pub(crate) fn insert_row_at(&mut self, idx: usize) {
        let blank = vec![CellEntry::Empty; self.sheet.ncols()];
        match self.sheet.insert_row(idx, blank) {
            Ok(pos) => {
                self.meta.dirty = true;
                self.sync_row_inserted(pos);
                self.jump_to(pos, self.viewport.cursor_col);
                self.status = format!("Inserted row {}", pos + 1);
            }
            Err(err) => self.status = format!("Insert error: {err}"),
        }
    }

    pub(crate) fn delete_row_at(&mut self, idx: usize) {
        match self.sheet.delete_row(idx) {
            Ok(_) => {
                self.meta.dirty = true;
                self.sync_row_deleted(idx);
                self.jump_to(idx, self.viewport.cursor_col);
                self.status = format!("Deleted row {} (u to undo)", idx + 1);
            }
            Err(err) => self.status = format!("Delete error: {err}"),
        }
    }

    pub(crate) fn duplicate_active_row(&mut self) {
        match self.sheet.duplicate_row(self.viewport.cursor_row) {
            Ok(pos) => {
                self.meta.dirty = true;
                self.sync_row_inserted(pos);
                self.jump_to(pos, self.viewport.cursor_col);
                self.status = format!("Duplicated row {}", pos + 1);
            }
            Err(err) => self.status = format!("Duplicate error: {err}"),
        }
    }

    pub(crate) fn yank_active_row(&mut self) {
        if self.sheet.nrows() == 0 || self.sheet.ncols() == 0 {
            return;
        }
        let row = self.viewport.cursor_row;
        let sel = Selection {
            anchor: (0, row),
            focus: (self.sheet.ncols() - 1, row),
        };
        let clip = copy_range(&self.sheet, sel);
        crate::tui::clipboard::os_copy(&crate::tui::clipboard::format_tsv(&clip));
        self.meta.extras.view.clipboard = Some(clip);
        self.status = format!("Yanked row {} (P or :insertpaste top|mid)", row + 1);
    }

    pub(crate) fn cut_active(&mut self) {
        if self.sheet.nrows() == 0 || self.sheet.ncols() == 0 {
            return;
        }
        let sel = self.meta.extras.view.selection.unwrap_or_else(|| {
            Selection::single(self.viewport.cursor_col, self.viewport.cursor_row)
        });
        self.copy_active();
        let (c0, r0, c1, r1) = sel.bounds();
        let mut cleared = Vec::with_capacity((r1 - r0 + 1) * (c1 - c0 + 1));
        for r in r0..=r1 {
            for c in c0..=c1 {
                self.sheet.set_cell(c, r, CellEntry::Empty);
                cleared.push((c, r));
            }
        }
        self.meta.dirty = true;
        self.recalc_cells(&cleared);
        self.status = format!("Cut {} cell(s) (Ctrl+V or P)", cleared.len());
    }

    pub(crate) fn insert_paste_at(&mut self, dest_row: usize) {
        let Some(clip) = self.read_clipboard_or_os() else {
            "Clipboard empty (Ctrl+C or y first)".clone_into(&mut self.status);
            return;
        };
        let ncols = self.sheet.ncols();
        let target_row = dest_row.min(self.sheet.nrows());
        for (dr, src_row) in clip.entries.iter().enumerate() {
            let full_row = src_row.len() >= ncols || (clip.origin.0 == 0 && src_row.len() > 1);
            let start_col = if full_row {
                0
            } else {
                self.viewport.cursor_col
            };
            let row_idx = target_row + dr;
            let col_delta = isize::try_from(start_col).unwrap_or(0)
                - isize::try_from(clip.origin.0).unwrap_or(0);
            let row_delta =
                isize::try_from(row_idx).unwrap_or(0) - isize::try_from(clip.origin.1).unwrap_or(0);
            let mut new_row = vec![CellEntry::Empty; ncols.max(start_col + src_row.len())];
            for (dc, entry) in src_row.iter().enumerate() {
                new_row[start_col + dc] = match entry {
                    CellEntry::Formula(f) => {
                        CellEntry::Formula(shift_formula(f, col_delta, row_delta))
                    }
                    other => other.clone(),
                };
            }
            if self.sheet.insert_row(row_idx, new_row).is_ok() {
                self.sync_row_inserted(row_idx);
            }
        }
        self.meta.dirty = true;
        self.jump_to(target_row, self.viewport.cursor_col);
        self.status = format!(
            "Insert-pasted {} row(s) at row {}",
            clip.entries.len(),
            target_row + 1
        );
    }

    fn read_clipboard_or_os(&self) -> Option<ClipboardRange> {
        if let Some(clip) = self.meta.extras.view.clipboard.clone() {
            return Some(clip);
        }
        let text = crate::tui::clipboard::os_paste()?;
        let entries: Vec<Vec<CellEntry>> = text
            .lines()
            .map(|l| l.split('\t').map(Sheet::parse_input).collect())
            .collect();
        (!entries.is_empty()).then_some(ClipboardRange {
            origin: (self.viewport.cursor_col, self.viewport.cursor_row),
            entries,
        })
    }

    fn cmd_insertrow(&mut self, args: &[&str]) {
        match parse_row_pos(
            args.first().copied(),
            self.viewport.cursor_row,
            self.sheet.nrows(),
        ) {
            Ok(idx) => self.insert_row_at(idx),
            Err(msg) => self.status = msg,
        }
    }

    fn cmd_delrow(&mut self, args: &[&str]) {
        let nrows = self.sheet.nrows();
        if nrows == 0 {
            "No rows to delete".clone_into(&mut self.status);
            return;
        }
        match parse_row_pos(args.first().copied(), self.viewport.cursor_row, nrows - 1) {
            Ok(idx) => self.delete_row_at(idx),
            Err(msg) => self.status = msg,
        }
    }

    fn cmd_insertpaste(&mut self, args: &[&str]) {
        match parse_row_pos(
            args.first().copied(),
            self.viewport.cursor_row,
            self.sheet.nrows(),
        ) {
            Ok(idx) => self.insert_paste_at(idx),
            Err(msg) => self.status = msg,
        }
    }

    fn cmd_autofit(&mut self, args: &[&str]) {
        let col = match args.first() {
            Some(&"all") => None,
            Some(&sel) => match self.sheet.find_column(sel) {
                Ok(c) => Some(c),
                Err(err) => {
                    self.status = format!("Autofit error: {err}");
                    return;
                }
            },
            None => Some(self.viewport.cursor_col),
        };
        self.autofit_col(col);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::domain::formula::{FormulaError, Value};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::tui::state::TuiApp;

    fn app_fixture() -> AppResult<TuiApp> {
        let mut s = Sheet::new(vec!["name".into(), "qty".into(), "dbl".into()], vec![]);
        s.set_input("A1", "alpha")?;
        s.set_input("B1", "10")?;
        s.set_input("C1", "=B1*2")?;
        s.set_input("A2", "beta")?;
        s.set_input("B2", "20")?;
        s.set_input("C2", "=B2*2")?;
        Ok(TuiApp::new(s, PathBuf::from("test.csv")))
    }

    #[test]
    fn insert_delete_yank_insertpaste_and_undo() -> AppResult<()> {
        let mut app = app_fixture()?;
        app.run_command("insertrow top");
        assert_eq!(app.sheet.nrows(), 3);
        app.do_undo();
        assert_eq!(app.sheet.nrows(), 2);

        app.jump_to(1, 0);
        app.yank_active_row();
        app.run_command("insertpaste top");
        assert_eq!(app.sheet.nrows(), 3);
        assert_eq!(app.eval_cache[0][0], Value::Text("beta".into()));
        assert_eq!(app.eval_cache[0][2], Value::Number(40.0));

        app.run_command("delrow mid");
        assert_eq!(app.sheet.nrows(), 2);
        app.do_undo();
        assert_eq!(app.sheet.nrows(), 3);
        Ok(())
    }

    #[test]
    fn cut_and_incremental_recalc_update_dependents() -> AppResult<()> {
        let mut app = app_fixture()?;
        app.jump_to(0, 1); // B1 = 10
        app.cut_active();
        assert_eq!(app.eval_cache[0][2], Value::Error(FormulaError::RefError)); // C1 = B1*2 recomputed
        app.jump_to(1, 1);
        app.paste_active();
        assert_eq!(app.eval_cache[1][1], Value::Number(10.0));
        assert_eq!(app.eval_cache[1][2], Value::Number(20.0));
        Ok(())
    }
}
