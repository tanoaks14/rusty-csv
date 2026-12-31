//! Structural column editing (`insert_col`, `delete_col`, `rename_col`) for [`Sheet`].

use crate::domain::address::index_to_col;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};

impl Sheet {
    /// Insert a blank column at 0-based `index` (`0..=ncols()`), shifting right columns.
    ///
    /// Clears undo/redo history because column indices shift structurally.
    pub fn insert_col(&mut self, index: usize, name: &str) -> AppResult<usize> {
        if index > self.headers.len() {
            return Err(AppError::InvalidInput(format!(
                "insert column index {index} out of range (max {})",
                self.headers.len()
            )));
        }
        let trimmed = name.trim();
        let header = if trimmed.is_empty() {
            index_to_col(index)
        } else {
            trimmed.to_owned()
        };
        self.headers.insert(index, header);
        for row in &mut self.rows {
            row.insert(index, CellEntry::Empty);
        }
        self.undo_stack.clear();
        self.redo_stack.clear();
        Ok(index)
    }

    /// Delete column `index` (`0..ncols()`), keeping at least one column.
    ///
    /// Clears undo/redo history because column indices shift structurally.
    pub fn delete_col(&mut self, index: usize) -> AppResult<String> {
        if index >= self.headers.len() {
            return Err(AppError::InvalidInput(format!(
                "delete column index {index} out of range (ncols {})",
                self.headers.len()
            )));
        }
        if self.headers.len() <= 1 {
            return Err(AppError::InvalidInput(
                "cannot delete the only remaining column".into(),
            ));
        }
        let removed = self.headers.remove(index);
        for row in &mut self.rows {
            if index < row.len() {
                row.remove(index);
            }
        }
        self.undo_stack.clear();
        self.redo_stack.clear();
        Ok(removed)
    }

    /// Rename the column selected by header name or A1 letter.
    pub fn rename_col(&mut self, selector: &str, new_name: &str) -> AppResult<usize> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "new column name must not be blank".into(),
            ));
        }
        let idx = self.find_column(selector)?;
        trimmed.clone_into(&mut self.headers[idx]);
        Ok(idx)
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::formula::Value;
    use crate::domain::sheet::{CellEntry, Sheet};
    use crate::error::AppResult;

    #[test]
    fn insert_rename_and_delete_columns() -> AppResult<()> {
        let mut s = Sheet::new(vec!["a".into(), "b".into()], vec![]);
        s.set_input("A1", "10")?;
        s.set_input("B1", "20")?;

        assert_eq!(s.insert_col(1, "mid")?, 1);
        assert_eq!(s.headers(), &["a", "mid", "b"]);
        assert_eq!(s.get(1, 0), Some(&CellEntry::Empty));
        assert_eq!(s.get(2, 0), Some(&CellEntry::Value(Value::Number(20.0))));

        assert_eq!(s.rename_col("mid", "middle")?, 1);
        assert_eq!(s.headers()[1], "middle");
        assert!(s.rename_col("middle", "  ").is_err());

        assert_eq!(s.delete_col(1)?, "middle");
        assert_eq!(s.headers(), &["a", "b"]);
        assert!(s.insert_col(99, "bad").is_err());
        assert!(s.delete_col(99).is_err());
        let _ = s.delete_col(1)?;
        assert!(s.delete_col(0).is_err());
        Ok(())
    }
}
