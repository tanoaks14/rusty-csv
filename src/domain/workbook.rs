//! Pure multi-sheet workbook model managing named tabs and the active sheet.

use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};

/// Collection of named worksheets with one active tab.
#[derive(Debug, Clone, PartialEq)]
pub struct Workbook {
    sheets: Vec<(String, Sheet)>,
    active: usize,
}

impl Workbook {
    /// Create a workbook containing a single named sheet.
    pub fn new(name: String, sheet: Sheet) -> Self {
        Self {
            sheets: vec![(name, sheet)],
            active: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.sheets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sheets.is_empty()
    }

    pub fn sheets(&self) -> &[(String, Sheet)] {
        &self.sheets
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active_name(&self) -> &str {
        &self.sheets[self.active].0
    }

    pub fn active(&self) -> &Sheet {
        &self.sheets[self.active].1
    }

    pub fn active_mut(&mut self) -> &mut Sheet {
        &mut self.sheets[self.active].1
    }

    /// Look up a sheet by case-insensitive tab name.
    pub fn find_index(&self, name: &str) -> Option<usize> {
        self.sheets
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    pub fn get_sheet(&self, name: &str) -> Option<&Sheet> {
        self.find_index(name).map(|i| &self.sheets[i].1)
    }

    /// Append a new tab (rejects empty or duplicate names).
    pub fn add_sheet(&mut self, name: &str, sheet: Sheet) -> AppResult<usize> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "sheet name cannot be empty".to_owned(),
            ));
        }
        if self.find_index(trimmed).is_some() {
            return Err(AppError::InvalidInput(format!(
                "sheet '{trimmed}' already exists"
            )));
        }
        self.sheets.push((trimmed.to_owned(), sheet));
        Ok(self.sheets.len() - 1)
    }

    /// Rename the tab at `idx`.
    pub fn rename_sheet(&mut self, idx: usize, new_name: &str) -> AppResult<()> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "sheet name cannot be empty".to_owned(),
            ));
        }
        if let Some(existing) = self.find_index(trimmed)
            && existing != idx
        {
            return Err(AppError::InvalidInput(format!(
                "sheet '{trimmed}' already exists"
            )));
        }
        let slot = self
            .sheets
            .get_mut(idx)
            .ok_or_else(|| AppError::InvalidInput(format!("sheet index {idx} out of range")))?;
        trimmed.clone_into(&mut slot.0);
        Ok(())
    }

    /// Delete the tab at `idx` (refuses deleting the sole remaining sheet).
    pub fn delete_sheet(&mut self, idx: usize) -> AppResult<Sheet> {
        if self.sheets.len() <= 1 {
            return Err(AppError::InvalidInput(
                "cannot delete the last sheet in a workbook".to_owned(),
            ));
        }
        if idx >= self.sheets.len() {
            return Err(AppError::InvalidInput(format!(
                "sheet index {idx} out of range"
            )));
        }
        let (_, removed) = self.sheets.remove(idx);
        if self.active >= self.sheets.len() {
            self.active = self.sheets.len() - 1;
        }
        Ok(removed)
    }

    pub fn switch_to(&mut self, idx: usize) -> AppResult<()> {
        if idx >= self.sheets.len() {
            return Err(AppError::InvalidInput(format!(
                "sheet index {idx} out of range"
            )));
        }
        self.active = idx;
        Ok(())
    }

    pub fn switch_by_name(&mut self, name: &str) -> AppResult<()> {
        let idx = self
            .find_index(name)
            .ok_or_else(|| AppError::InvalidInput(format!("unknown sheet '{name}'")))?;
        self.active = idx;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Workbook;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn manages_tabs_add_rename_switch_delete() -> AppResult<()> {
        let mut wb = Workbook::new("Sales".to_owned(), Sheet::new(vec!["a".to_owned()], vec![]));
        let idx = wb.add_sheet("Summary", Sheet::new(vec!["b".to_owned()], vec![]))?;
        assert_eq!(wb.len(), 2);
        wb.switch_to(idx)?;
        assert_eq!(wb.active_name(), "Summary");
        wb.rename_sheet(idx, "Totals")?;
        wb.switch_by_name("totals")?;
        assert!(wb.add_sheet("SALES", Sheet::new(vec![], vec![])).is_err());
        let _ = wb.delete_sheet(idx)?;
        assert_eq!(wb.active_name(), "Sales");
        assert!(wb.delete_sheet(0).is_err());
        Ok(())
    }
}
