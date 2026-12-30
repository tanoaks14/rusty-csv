//! Editable spreadsheet model with formula cells and undo/redo history.
//!
//! Pure domain data — no I/O and no dependency on the formula evaluator.

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{CellRef, Value};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};

/// Offset from Unix epoch (1970-01-01) to Excel serial epoch (1899-12-30).
const EXCEL_EPOCH_OFFSET: f64 = 25_569.0;

/// Stored content of a single cell in an editable [`Sheet`].
#[derive(Debug, Clone, PartialEq)]
pub enum CellEntry {
    Empty,
    Value(Value),
    /// Formula source text without the leading `'='`.
    Formula(String),
}

/// Reversible single-cell mutation recorded for undo/redo.
#[derive(Debug, Clone, PartialEq)]
pub struct EditOp {
    pub col: usize,
    pub row: usize,
    pub before: CellEntry,
    pub after: CellEntry,
}

/// Mutable grid of cells backed by column headers and row-major entries.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    headers: Vec<String>,
    rows: Vec<Vec<CellEntry>>,
    undo_stack: Vec<EditOp>,
    redo_stack: Vec<EditOp>,
}

impl Sheet {
    /// Create a sheet from column headers and row-major cell entries.
    pub fn new(headers: Vec<String>, rows: Vec<Vec<CellEntry>>) -> Self {
        Self {
            headers,
            rows,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Build an editable sheet from a typed columnar [`Table`].
    pub fn from_table(table: &Table) -> Self {
        let headers: Vec<String> = table
            .schema()
            .columns()
            .iter()
            .map(|c| c.name.clone())
            .collect();
        let nrows = table.nrows();
        let ncols = table.columns().len();
        let mut rows = Vec::with_capacity(nrows);
        for row_idx in 0..nrows {
            let mut row = Vec::with_capacity(ncols);
            for col in table.columns() {
                row.push(column_cell_entry(col, row_idx));
            }
            rows.push(row);
        }
        Self::new(headers, rows)
    }

    pub fn headers(&self) -> &[String] {
        &self.headers
    }

    pub fn nrows(&self) -> usize {
        self.rows.len()
    }

    pub fn ncols(&self) -> usize {
        self.headers.len()
    }

    pub fn rows(&self) -> &[Vec<CellEntry>] {
        &self.rows
    }

    pub fn get(&self, col: usize, row: usize) -> Option<&CellEntry> {
        self.rows.get(row)?.get(col)
    }

    pub fn get_by_ref(&self, reference: &CellRef) -> Option<&CellEntry> {
        let col = col_to_index(&reference.column)?;
        let row = usize::try_from(reference.row.checked_sub(1)?).ok()?;
        self.get(col, row)
    }

    /// Parse raw user input (`=formula`, bool, number, empty, or text).
    pub fn parse_input(raw: &str) -> CellEntry {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return CellEntry::Empty;
        }
        if let Some(formula) = trimmed.strip_prefix('=') {
            return CellEntry::Formula(formula.trim().to_owned());
        }
        if trimmed.eq_ignore_ascii_case("true") {
            return CellEntry::Value(Value::Bool(true));
        }
        if trimmed.eq_ignore_ascii_case("false") {
            return CellEntry::Value(Value::Bool(false));
        }
        if let Ok(num) = trimmed.parse::<f64>()
            && num.is_finite()
        {
            return CellEntry::Value(Value::Number(num));
        }
        CellEntry::Value(Value::Text(raw.to_owned()))
    }

    /// Set the cell at 0-based `(col, row)`, expanding the grid if needed.
    /// Records the mutation on the undo stack and clears redo history.
    pub fn set_cell(&mut self, col: usize, row: usize, entry: CellEntry) {
        self.ensure_capacity(col, row);
        let before = std::mem::replace(&mut self.rows[row][col], entry.clone());
        if before != entry {
            self.undo_stack.push(EditOp {
                col,
                row,
                before,
                after: entry,
            });
            self.redo_stack.clear();
        }
    }

    /// Parse an A1 address and raw user input, then update that cell.
    pub fn set_input(&mut self, ref_str: &str, raw: &str) -> AppResult<(usize, usize)> {
        let (col, row) = parse_coords(ref_str)?;
        self.set_cell(col, row, Self::parse_input(raw));
        Ok((col, row))
    }

    /// Set a column header by 0-based column index.
    pub fn set_header(&mut self, col: usize, name: String) -> AppResult<()> {
        let slot = self
            .headers
            .get_mut(col)
            .ok_or_else(|| AppError::InvalidInput(format!("column {col} out of range")))?;
        *slot = name;
        Ok(())
    }

    /// Revert the most recent cell edit. Returns `false` when nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(op) = self.undo_stack.pop() else {
            return false;
        };
        if let Some(slot) = self.rows.get_mut(op.row).and_then(|r| r.get_mut(op.col)) {
            *slot = op.before.clone();
        }
        self.redo_stack.push(op);
        true
    }

    /// Reapply the most recently undone cell edit. Returns `false` if empty.
    pub fn redo(&mut self) -> bool {
        let Some(op) = self.redo_stack.pop() else {
            return false;
        };
        self.ensure_capacity(op.col, op.row);
        self.rows[op.row][op.col] = op.after.clone();
        self.undo_stack.push(op);
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Return a new sheet containing only rows where `keep[i]` is `true`.
    pub fn filter_rows(&self, keep: &[bool]) -> AppResult<Self> {
        if keep.len() != self.rows.len() {
            return Err(AppError::InvalidInput(format!(
                "filter mask length {} does not match row count {}",
                keep.len(),
                self.rows.len()
            )));
        }
        let filtered: Vec<Vec<CellEntry>> = self
            .rows
            .iter()
            .zip(keep.iter())
            .filter_map(|(row, &flag)| if flag { Some(row.clone()) } else { None })
            .collect();
        Ok(Self::new(self.headers.clone(), filtered))
    }

    /// Reorder rows according to a permutation of row indices.
    pub fn reorder_rows(&mut self, order: &[usize]) -> AppResult<()> {
        if order.len() != self.rows.len() {
            return Err(AppError::InvalidInput(format!(
                "row order length {} does not match row count {}",
                order.len(),
                self.rows.len()
            )));
        }
        let mut next = Vec::with_capacity(self.rows.len());
        for &idx in order {
            let row = self
                .rows
                .get(idx)
                .ok_or_else(|| AppError::InvalidInput(format!("row index {idx} out of range")))?;
            next.push(row.clone());
        }
        self.rows = next;
        self.undo_stack.clear();
        self.redo_stack.clear();
        Ok(())
    }

    /// Resolve a column selector given as either a column header name
    /// (case-insensitive) or an A1 column letter (`A`, `B`, `AA`).
    pub fn find_column(&self, selector: &str) -> AppResult<usize> {
        if let Some(pos) = self
            .headers
            .iter()
            .position(|h| h.eq_ignore_ascii_case(selector))
        {
            return Ok(pos);
        }
        if let Some(idx) = col_to_index(selector)
            && idx < self.headers.len()
        {
            return Ok(idx);
        }
        Err(AppError::InvalidInput(format!(
            "unknown column '{selector}'"
        )))
    }

    fn ensure_capacity(&mut self, col: usize, row: usize) {
        if col >= self.headers.len() {
            let new_ncols = col + 1;
            for idx in self.headers.len()..new_ncols {
                self.headers.push(index_to_col(idx));
            }
            for existing in &mut self.rows {
                existing.resize(new_ncols, CellEntry::Empty);
            }
        }
        let ncols = self.headers.len();
        while self.rows.len() <= row {
            self.rows.push(vec![CellEntry::Empty; ncols]);
        }
    }
}

/// Parse an A1 address into 0-based `(col, row)`.
pub fn parse_coords(ref_str: &str) -> AppResult<(usize, usize)> {
    let parsed = CellRef::parse(ref_str)
        .ok_or_else(|| AppError::InvalidInput(format!("invalid cell reference '{ref_str}'")))?;
    let col = col_to_index(&parsed.column)
        .ok_or_else(|| AppError::InvalidInput(format!("invalid column in '{ref_str}'")))?;
    let row = usize::try_from(parsed.row - 1)
        .map_err(|_| AppError::InvalidInput(format!("row out of range in '{ref_str}'")))?;
    Ok((col, row))
}

fn column_cell_entry(col: &ColumnData, row: usize) -> CellEntry {
    match col {
        ColumnData::Bool(v) => CellEntry::Value(Value::Bool(v[row])),
        // ALLOW: spreadsheet Value::Number is f64 (matches TableResolver).
        #[allow(clippy::cast_precision_loss)]
        ColumnData::Int(v) => CellEntry::Value(Value::Number(v[row] as f64)),
        ColumnData::Float(v) => CellEntry::Value(Value::Number(v[row])),
        ColumnData::Text(v) => CellEntry::Value(Value::Text(v[row].clone())),
        ColumnData::Date(v) => {
            CellEntry::Value(Value::Date(f64::from(v[row]) + EXCEL_EPOCH_OFFSET))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CellEntry, Sheet};
    use crate::domain::cell::ColumnType;
    use crate::domain::formula::Value;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;

    #[test]
    fn from_table_and_edit_with_undo_redo() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "item".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "qty".to_owned(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec!["apple".to_owned()]),
                ColumnData::Int(vec![3]),
            ],
        )?;
        let mut sheet = Sheet::from_table(&table);
        assert_eq!(sheet.nrows(), 1);
        assert_eq!(sheet.ncols(), 2);

        sheet.set_input("C1", "=B1 * 2")?;
        assert_eq!(sheet.ncols(), 3);
        assert_eq!(
            sheet.get(2, 0),
            Some(&CellEntry::Formula("B1 * 2".to_owned()))
        );

        assert!(sheet.undo());
        assert_eq!(sheet.get(2, 0), Some(&CellEntry::Empty));
        assert!(sheet.redo());
        assert_eq!(
            sheet.get(2, 0),
            Some(&CellEntry::Formula("B1 * 2".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn parse_input_classifies_values() {
        assert_eq!(Sheet::parse_input(""), CellEntry::Empty);
        assert_eq!(
            Sheet::parse_input("=1+2"),
            CellEntry::Formula("1+2".to_owned())
        );
        assert_eq!(
            Sheet::parse_input("true"),
            CellEntry::Value(Value::Bool(true))
        );
        assert_eq!(
            Sheet::parse_input("42.5"),
            CellEntry::Value(Value::Number(42.5))
        );
        assert_eq!(
            Sheet::parse_input("hello"),
            CellEntry::Value(Value::Text("hello".to_owned()))
        );
    }

    #[test]
    fn find_column_accepts_name_or_letter() -> AppResult<()> {
        let sheet = Sheet::new(vec!["name".to_owned(), "price".to_owned()], vec![]);
        assert_eq!(sheet.find_column("PRICE")?, 1);
        assert_eq!(sheet.find_column("a")?, 0);
        assert!(sheet.find_column("missing").is_err());
        Ok(())
    }

    #[test]
    fn undo_redo_flags_header_and_ref_lookup() -> AppResult<()> {
        use crate::domain::formula::CellRef;

        let mut sheet = Sheet::new(vec!["col1".to_owned()], vec![]);
        assert!(!sheet.can_undo());
        assert!(!sheet.can_redo());
        sheet.set_header(0, "amount".to_owned())?;
        assert_eq!(sheet.headers()[0], "amount");
        sheet.set_input("A1", "99")?;
        assert!(sheet.can_undo());
        assert_eq!(
            sheet.get_by_ref(&CellRef {
                column: "A".to_owned(),
                row: 1,
            }),
            Some(&CellEntry::Value(Value::Number(99.0)))
        );
        assert!(sheet.undo());
        assert!(sheet.can_redo());
        Ok(())
    }
}
