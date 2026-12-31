//! Row insertion, deletion, duplication, and row-aware undo/redo for [`Sheet`].

use crate::domain::sheet::{CellEntry, HistoryOp, Sheet};
use crate::error::{AppError, AppResult};

/// Describes the exact mutation reversed or reapplied by undo/redo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoOutcome {
    None,
    Cell(usize, usize),
    RowInserted(usize),
    RowDeleted(usize),
}

impl Sheet {
    /// Insert a row at 0-based `index` (`0..=nrows()`), shifting lower rows down.
    ///
    /// Expands columns if `cells` is wider than the sheet, pads shorter rows
    /// with [`CellEntry::Empty`], and records the operation on the undo stack.
    pub fn insert_row(&mut self, index: usize, mut cells: Vec<CellEntry>) -> AppResult<usize> {
        if index > self.rows.len() {
            return Err(AppError::InvalidInput(format!(
                "insert row index {index} out of range (max {})",
                self.rows.len()
            )));
        }
        if cells.len() > self.headers.len() {
            let new_ncols = cells.len();
            for col in self.headers.len()..new_ncols {
                self.headers.push(crate::domain::address::index_to_col(col));
            }
            for row in &mut self.rows {
                row.resize(new_ncols, CellEntry::Empty);
            }
        }
        cells.resize(self.headers.len(), CellEntry::Empty);
        self.rows.insert(index, cells.clone());
        self.undo_stack
            .push(HistoryOp::InsertRow { row: index, cells });
        self.redo_stack.clear();
        Ok(index)
    }

    /// Delete the row at 0-based `index` (`0..nrows()`), shifting lower rows up.
    ///
    /// Records the removed row on the undo stack so it can be restored intact.
    pub fn delete_row(&mut self, index: usize) -> AppResult<Vec<CellEntry>> {
        if index >= self.rows.len() {
            return Err(AppError::InvalidInput(format!(
                "delete row index {index} out of range (nrows {})",
                self.rows.len()
            )));
        }
        let removed = self.rows.remove(index);
        self.undo_stack.push(HistoryOp::DeleteRow {
            row: index,
            cells: removed.clone(),
        });
        self.redo_stack.clear();
        Ok(removed)
    }

    /// Duplicate row `index` immediately below itself (`index + 1`).
    pub fn duplicate_row(&mut self, index: usize) -> AppResult<usize> {
        let copy = self
            .rows
            .get(index)
            .cloned()
            .ok_or_else(|| AppError::InvalidInput(format!("row index {index} out of range")))?;
        self.insert_row(index + 1, copy)
    }

    /// Revert the most recent cell or row edit and report what changed.
    pub fn undo_detailed(&mut self) -> UndoOutcome {
        let Some(op) = self.undo_stack.pop() else {
            return UndoOutcome::None;
        };
        let outcome = match &op {
            HistoryOp::Cell(edit) => {
                if let Some(slot) = self
                    .rows
                    .get_mut(edit.row)
                    .and_then(|r| r.get_mut(edit.col))
                {
                    *slot = edit.before.clone();
                }
                UndoOutcome::Cell(edit.col, edit.row)
            }
            HistoryOp::InsertRow { row, .. } => {
                if *row < self.rows.len() {
                    self.rows.remove(*row);
                }
                UndoOutcome::RowDeleted(*row)
            }
            HistoryOp::DeleteRow { row, cells } => {
                let target = (*row).min(self.rows.len());
                let mut restored = cells.clone();
                restored.resize(self.headers.len(), CellEntry::Empty);
                self.rows.insert(target, restored);
                UndoOutcome::RowInserted(target)
            }
        };
        self.redo_stack.push(op);
        outcome
    }

    /// Reapply the most recently undone cell or row edit and report what changed.
    pub fn redo_detailed(&mut self) -> UndoOutcome {
        let Some(op) = self.redo_stack.pop() else {
            return UndoOutcome::None;
        };
        let outcome = match &op {
            HistoryOp::Cell(edit) => {
                self.ensure_capacity(edit.col, edit.row);
                self.rows[edit.row][edit.col] = edit.after.clone();
                UndoOutcome::Cell(edit.col, edit.row)
            }
            HistoryOp::InsertRow { row, cells } => {
                let target = (*row).min(self.rows.len());
                let mut restored = cells.clone();
                restored.resize(self.headers.len(), CellEntry::Empty);
                self.rows.insert(target, restored);
                UndoOutcome::RowInserted(target)
            }
            HistoryOp::DeleteRow { row, .. } => {
                if *row < self.rows.len() {
                    self.rows.remove(*row);
                }
                UndoOutcome::RowDeleted(*row)
            }
        };
        self.undo_stack.push(op);
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::UndoOutcome;
    use crate::domain::formula::Value;
    use crate::domain::sheet::{CellEntry, Sheet};
    use crate::error::AppResult;

    fn sample() -> AppResult<Sheet> {
        let mut s = Sheet::new(vec!["a".into(), "b".into()], vec![]);
        s.set_input("A1", "r1")?;
        s.set_input("B1", "1")?;
        s.set_input("A2", "r2")?;
        s.set_input("B2", "2")?;
        Ok(s)
    }

    #[test]
    fn insert_top_mid_end_and_undo_redo() -> AppResult<()> {
        let mut s = sample()?;
        let top = vec![
            CellEntry::Value(Value::Text("top".into())),
            CellEntry::Value(Value::Number(0.0)),
        ];
        assert_eq!(s.insert_row(0, top)?, 0);
        assert_eq!(s.nrows(), 3);
        assert_eq!(
            s.get(0, 0),
            Some(&CellEntry::Value(Value::Text("top".into())))
        );
        assert_eq!(
            s.get(0, 1),
            Some(&CellEntry::Value(Value::Text("r1".into())))
        );

        let mid = vec![CellEntry::Value(Value::Text("mid".into()))];
        assert_eq!(s.insert_row(1, mid)?, 1);
        assert_eq!(s.get(1, 1), Some(&CellEntry::Empty));
        assert_eq!(s.undo_detailed(), UndoOutcome::RowDeleted(1));
        assert_eq!(s.nrows(), 3);
        assert_eq!(s.redo_detailed(), UndoOutcome::RowInserted(1));
        assert_eq!(s.nrows(), 4);
        assert!(s.insert_row(99, vec![]).is_err());
        Ok(())
    }

    #[test]
    fn delete_duplicate_and_undo_redo() -> AppResult<()> {
        let mut s = sample()?;
        let dup_idx = s.duplicate_row(0)?;
        assert_eq!(dup_idx, 1);
        assert_eq!(s.nrows(), 3);
        assert_eq!(
            s.get(0, 1),
            Some(&CellEntry::Value(Value::Text("r1".into())))
        );

        let removed = s.delete_row(0)?;
        assert_eq!(removed[0], CellEntry::Value(Value::Text("r1".into())));
        assert_eq!(s.nrows(), 2);
        assert_eq!(s.undo_detailed(), UndoOutcome::RowInserted(0));
        assert_eq!(s.nrows(), 3);
        assert_eq!(s.redo_detailed(), UndoOutcome::RowDeleted(0));
        assert_eq!(s.nrows(), 2);
        assert!(s.delete_row(99).is_err());
        Ok(())
    }
}
