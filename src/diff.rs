//! Cell-level and schema-level spreadsheet diff for Git-friendly CSV/RCF review.

use std::fmt::Write as _;

use crate::domain::address::format_cell_ref;
use crate::domain::sheet::Sheet;
use crate::formula::{eval_sheet_all, format_value};

/// A single changed cell between two sheets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellDiff {
    pub cell_ref: String,
    pub before: String,
    pub after: String,
}

/// Complete diff report between two [`Sheet`]s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetDiff {
    pub header_changed: bool,
    pub old_rows: usize,
    pub new_rows: usize,
    pub old_cols: usize,
    pub new_cols: usize,
    pub cell_diffs: Vec<CellDiff>,
}

/// Compare evaluated values and schemas of `old` and `new`.
pub fn diff_sheets(old: &Sheet, new: &Sheet) -> SheetDiff {
    let old_m = eval_sheet_all(old);
    let new_m = eval_sheet_all(new);
    let header_changed = old.headers() != new.headers();
    let max_rows = old_m.len().max(new_m.len());
    let max_cols = old.ncols().max(new.ncols());
    let mut cell_diffs = Vec::new();
    for r in 0..max_rows {
        for c in 0..max_cols {
            let before = old_m
                .get(r)
                .and_then(|row| row.get(c))
                .map_or_else(String::new, format_value);
            let after = new_m
                .get(r)
                .and_then(|row| row.get(c))
                .map_or_else(String::new, format_value);
            if before != after {
                cell_diffs.push(CellDiff {
                    cell_ref: format_cell_ref(c, r),
                    before,
                    after,
                });
            }
        }
    }
    SheetDiff {
        header_changed,
        old_rows: old.nrows(),
        new_rows: new.nrows(),
        old_cols: old.ncols(),
        new_cols: new.ncols(),
        cell_diffs,
    }
}

/// Format a [`SheetDiff`] as a concise terminal report.
pub fn format_diff(diff: &SheetDiff) -> String {
    if !diff.header_changed && diff.cell_diffs.is_empty() && diff.old_rows == diff.new_rows {
        return "No differences found.\n".to_owned();
    }
    let mut out = format!(
        "Shape: {}x{} -> {}x{} | Header changed: {} | Cell diffs: {}\n",
        diff.old_rows,
        diff.old_cols,
        diff.new_rows,
        diff.new_cols,
        diff.header_changed,
        diff.cell_diffs.len()
    );
    for d in diff.cell_diffs.iter().take(50) {
        let _ = writeln!(out, "  ~ {:<6} '{}' -> '{}'", d.cell_ref, d.before, d.after);
    }
    if diff.cell_diffs.len() > 50 {
        let _ = writeln!(out, "  ... ({} more diffs)", diff.cell_diffs.len() - 50);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{diff_sheets, format_diff};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn detects_cell_and_row_diffs() -> AppResult<()> {
        let mut a = Sheet::new(vec!["item".to_owned(), "qty".to_owned()], vec![]);
        a.set_input("A1", "apple")?;
        a.set_input("B1", "3")?;
        let mut b = a.clone();
        b.set_input("B1", "7")?;
        let diff = diff_sheets(&a, &b);
        assert_eq!(diff.cell_diffs.len(), 1);
        assert_eq!(diff.cell_diffs[0].cell_ref, "B1");
        assert!(format_diff(&diff).contains("'3' -> '7'"));
        Ok(())
    }
}
