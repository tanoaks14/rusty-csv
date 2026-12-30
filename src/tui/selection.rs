//! Range selection, live selection aggregates (`SUM`/`AVG`/`COUNT`), and
//! relative-reference-shifting clipboard copy/paste for the spreadsheet TUI.

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::shift_formula;

/// Rectangular cell selection anchored at `anchor` and extended to `focus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: (usize, usize),
    pub focus: (usize, usize),
}

impl Selection {
    pub fn single(col: usize, row: usize) -> Self {
        Self {
            anchor: (col, row),
            focus: (col, row),
        }
    }

    /// Inclusive `(col_lo, row_lo, col_hi, row_hi)`.
    pub fn bounds(self) -> (usize, usize, usize, usize) {
        (
            self.anchor.0.min(self.focus.0),
            self.anchor.1.min(self.focus.1),
            self.anchor.0.max(self.focus.0),
            self.anchor.1.max(self.focus.1),
        )
    }

    pub fn contains(self, col: usize, row: usize) -> bool {
        let (c0, r0, c1, r1) = self.bounds();
        col >= c0 && col <= c1 && row >= r0 && row <= r1
    }

    /// Compute `(count, sum, avg)` across numeric values in this selection.
    pub fn numeric_stats(self, eval_cache: &[Vec<Value>]) -> (usize, f64, Option<f64>) {
        let (c0, r0, c1, r1) = self.bounds();
        let mut count = 0usize;
        let mut sum = 0.0_f64;
        for row in r0..=r1 {
            for col in c0..=c1 {
                if let Some(Value::Number(n)) = eval_cache.get(row).and_then(|r| r.get(col))
                    && n.is_finite()
                {
                    sum += n;
                    count += 1;
                }
            }
        }
        let avg = (count > 0).then(|| sum / f64::from(u32::try_from(count).unwrap_or(u32::MAX)));
        (count, sum, avg)
    }
}

/// Captured rectangular clipboard preserving raw formula text for shifting.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipboardRange {
    pub origin: (usize, usize),
    pub entries: Vec<Vec<CellEntry>>,
}

/// Copy cells inside `sel` from `sheet`.
pub fn copy_range(sheet: &Sheet, sel: Selection) -> ClipboardRange {
    let (c0, r0, c1, r1) = sel.bounds();
    let mut entries = Vec::with_capacity(r1 - r0 + 1);
    for r in r0..=r1 {
        let mut row = Vec::with_capacity(c1 - c0 + 1);
        for c in c0..=c1 {
            row.push(sheet.get(c, r).cloned().unwrap_or(CellEntry::Empty));
        }
        entries.push(row);
    }
    ClipboardRange {
        origin: (c0, r0),
        entries,
    }
}

/// Paste `clip` at `(dest_col, dest_row)`, shifting unlocked formula references
/// relative to the displacement vector while respecting `$A$1` locks.
pub fn paste_range(sheet: &mut Sheet, clip: &ClipboardRange, dest: (usize, usize)) -> usize {
    let col_delta =
        isize::try_from(dest.0).unwrap_or(0) - isize::try_from(clip.origin.0).unwrap_or(0);
    let row_delta =
        isize::try_from(dest.1).unwrap_or(0) - isize::try_from(clip.origin.1).unwrap_or(0);
    let mut pasted = 0usize;
    for (dr, row) in clip.entries.iter().enumerate() {
        for (dc, entry) in row.iter().enumerate() {
            let next = match entry {
                CellEntry::Formula(src) => {
                    CellEntry::Formula(shift_formula(src, col_delta, row_delta))
                }
                other => other.clone(),
            };
            sheet.set_cell(dest.0 + dc, dest.1 + dr, next);
            pasted += 1;
        }
    }
    pasted
}

#[cfg(test)]
mod tests {
    use super::{Selection, copy_range, paste_range};
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;

    #[test]
    fn selection_stats_and_relative_paste_work() -> AppResult<()> {
        let mut s = Sheet::new(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()], vec![]);
        s.set_input("A1", "10")?;
        s.set_input("B1", "2")?;
        s.set_input("C1", "=A1*$B$1")?;
        s.set_input("A2", "20")?;

        let cache = eval_sheet_all(&s);
        let sel = Selection {
            anchor: (0, 0),
            focus: (0, 1),
        };
        let (count, sum, avg) = sel.numeric_stats(&cache);
        assert_eq!((count, sum, avg), (2, 30.0, Some(15.0)));

        let clip = copy_range(&s, Selection::single(2, 0));
        assert_eq!(paste_range(&mut s, &clip, (2, 1)), 1);
        let after = eval_sheet_all(&s);
        assert_eq!(after[1][2], Value::Number(40.0)); // =A2*$B$1
        Ok(())
    }
}
