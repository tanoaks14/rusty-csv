//! TUI handlers for `v1.3.0`/`v1.4.0` commands: `:fuzzydedup`, `:fuzzyjoin`,
//! `:snapshot`, `:diffsnap`, `:difffile`, `:page`.

use std::path::Path;

use crate::domain::sheet::Sheet;
use crate::fuzzy::{
    FuzzyJoinOpts, diff_to_sheet, format_fuzzy_dedup_report, fuzzy_dedup_sheet, fuzzy_join_sheets,
};
use crate::ops::load_sheet;
use crate::tui::state::TuiApp;

const SNAPSHOT_TAB: &str = "__snapshot";

impl TuiApp {
    /// Dispatch `v1.3.0` fuzzy matching and diff commands.
    pub(crate) fn v6_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "fuzzydedup" => self.tool_fuzzydedup(args),
            "fuzzyjoin" => self.tool_fuzzyjoin(args),
            "snapshot" => self.tool_snapshot(),
            "diffsnap" => self.tool_diffsnap(),
            "difffile" => self.tool_difffile(args),
            "page" => self.tool_page(args),
            _ => return false,
        }
        true
    }

    fn tool_page(&mut self, args: &[&str]) {
        let Some(&row_s) = args.first() else {
            "Usage: :page <1based_row> [count]".clone_into(&mut self.status);
            return;
        };
        let Ok(row_1) = row_s.parse::<usize>() else {
            self.status = format!("Invalid row '{row_s}'");
            return;
        };
        let count = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(5_000)
            .min(crate::storage::paged_csv::MAX_PAGE_ROWS);
        let offset = row_1.saturating_sub(1);
        let path = self.meta.path.clone();
        match crate::storage::paged_csv::PagedCsvIndex::build_index(&path).and_then(|idx| {
            idx.page_to_sheet(offset, count)
                .map(|s| (idx.total_rows, s))
        }) {
            Ok((total, next)) => {
                let end = offset.saturating_add(next.nrows());
                self.sheet = next;
                self.viewport.cursor_row = 0;
                self.viewport.cursor_col = 0;
                self.viewport.row_offset = 0;
                self.viewport.col_offset = 0;
                self.recompute();
                self.status = format!("Paged rows {}..{end} of {total}", offset + 1);
            }
            Err(err) => self.status = format!("Page error: {err}"),
        }
    }

    fn tool_fuzzydedup(&mut self, args: &[&str]) {
        let Some(&col) = args.first() else {
            "Usage: :fuzzydedup <col> [threshold]".clone_into(&mut self.status);
            return;
        };
        let threshold = match args.get(1) {
            Some(&s) => match s.parse::<f64>() {
                Ok(v) if v.is_finite() => v,
                _ => {
                    self.status = format!("Invalid threshold '{s}'");
                    return;
                }
            },
            None => 0.85,
        };
        match fuzzy_dedup_sheet(&self.sheet, col, threshold) {
            Ok((deduped, dups)) => {
                let kept = deduped.nrows();
                let removed = dups.len();
                let report = format_fuzzy_dedup_report(col, kept, &dups);
                self.open_named_tab(&format!("dedup_{col}"), deduped);
                self.show_modal("Fuzzy Dedup Report", report);
                self.status = format!("Fuzzy dedup '{col}': kept {kept}, removed {removed}");
            }
            Err(err) => self.status = format!("Fuzzy dedup error: {err}"),
        }
    }

    fn tool_fuzzyjoin(&mut self, args: &[&str]) {
        let (Some(&right_file), Some(&left_col), Some(&right_col)) =
            (args.first(), args.get(1), args.get(2))
        else {
            "Usage: :fuzzyjoin <right_file> <left_col> <right_col> [threshold]"
                .clone_into(&mut self.status);
            return;
        };
        let threshold = args
            .get(3)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.82);
        let right = match load_sheet(Path::new(right_file)) {
            Ok(s) => s,
            Err(err) => {
                self.status = format!("Fuzzy join load error: {err}");
                return;
            }
        };
        match fuzzy_join_sheets(
            &self.sheet,
            &right,
            &FuzzyJoinOpts {
                left_col,
                right_col,
                threshold,
            },
        ) {
            Ok(joined) => {
                let nrows = joined.nrows();
                self.open_named_tab("fjoin", joined);
                self.status = format!("Fuzzy join complete ({nrows} rows)");
            }
            Err(err) => self.status = format!("Fuzzy join error: {err}"),
        }
    }

    fn tool_snapshot(&mut self) {
        let snap = self.sheet.clone();
        let active_idx = {
            let wb = self.ensure_workbook();
            let prev = wb.active_index();
            if let Some(idx) = wb.find_index(SNAPSHOT_TAB) {
                let _ = wb.delete_sheet(idx);
            }
            let _ = wb.add_sheet(SNAPSHOT_TAB, snap);
            prev.min(wb.len().saturating_sub(1))
        };
        if let Some(wb) = self.meta.extras.view.workbook.as_mut() {
            let _ = wb.switch_to(active_idx);
        }
        self.status = format!(
            "Saved snapshot ({} rows x {} cols) — run :diffsnap after edits",
            self.sheet.nrows(),
            self.sheet.ncols()
        );
    }

    fn tool_diffsnap(&mut self) {
        let snap = self
            .meta
            .extras
            .view
            .workbook
            .as_ref()
            .and_then(|wb| wb.get_sheet(SNAPSHOT_TAB))
            .cloned();
        let Some(old) = snap else {
            "No snapshot saved — run :snapshot first".clone_into(&mut self.status);
            return;
        };
        self.open_diff_tab(&old);
    }

    fn tool_difffile(&mut self, args: &[&str]) {
        let Some(&other_path) = args.first() else {
            "Usage: :difffile <other_file>".clone_into(&mut self.status);
            return;
        };
        match load_sheet(Path::new(other_path)) {
            Ok(other) => self.open_diff_tab(&other),
            Err(err) => self.status = format!("Diff load error: {err}"),
        }
    }

    fn open_diff_tab(&mut self, old: &Sheet) {
        let diff_sheet = diff_to_sheet(old, &self.sheet);
        let count = diff_sheet.nrows();
        if count == 0 {
            "No differences found.".clone_into(&mut self.status);
            return;
        }
        self.open_named_tab("diff", diff_sheet);
        self.status = format!("Diff tab opened ({count} cell difference(s))");
    }

    pub(crate) fn open_named_tab(&mut self, base: &str, sheet: Sheet) {
        let wb = self.ensure_workbook();
        let mut name = base.to_owned();
        let mut n = 2_usize;
        while wb.find_index(&name).is_some() {
            name = format!("{base}_{n}");
            n += 1;
        }
        if let Ok(idx) = wb.add_sheet(&name, sheet) {
            self.switch_tab(idx);
        }
    }
}
