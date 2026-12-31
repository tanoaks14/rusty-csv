//! Cycle-safe live formula evaluation and display formatting over a [`Sheet`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::domain::address::col_to_index;
use crate::domain::formula::{CellRef, FormulaError, Value};
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::AppResult;
use crate::formula::builtins::format_excel_date;
use crate::formula::resolver::Resolver;
use crate::formula::{evaluate_with, lexer, parser};

/// Memoized, cycle-detecting [`Resolver`] backed by an editable [`Sheet`].
#[derive(Debug)]
pub struct SheetResolver<'a> {
    sheet: &'a Sheet,
    cache: RefCell<HashMap<(usize, usize), Value>>,
    visiting: RefCell<HashSet<(usize, usize)>>,
    now_serial: Option<f64>,
}

/// Convert the current system wall-clock time to an Excel serial timestamp.
pub fn system_now_serial() -> Option<f64> {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(dur.as_secs_f64() / 86_400.0 + 25_569.0)
}

impl<'a> SheetResolver<'a> {
    pub fn new(sheet: &'a Sheet) -> Self {
        Self {
            sheet,
            cache: RefCell::new(HashMap::new()),
            visiting: RefCell::new(HashSet::new()),
            now_serial: system_now_serial(),
        }
    }

    /// Construct a resolver with a deterministic clock for `TODAY()`/`NOW()`.
    pub fn with_clock(sheet: &'a Sheet, serial: f64) -> Self {
        Self {
            sheet,
            cache: RefCell::new(HashMap::new()),
            visiting: RefCell::new(HashSet::new()),
            now_serial: Some(serial),
        }
    }

    /// Evaluate the cell at 0-based `(col, row)`, returning `None` if empty or
    /// out of bounds. Cycles resolve to `#REF!`.
    pub fn eval_coords(&self, col: usize, row: usize) -> Option<Value> {
        let entry = self.sheet.get(col, row)?;
        let src = match entry {
            CellEntry::Empty => return None,
            CellEntry::Value(v) => return Some(v.clone()),
            CellEntry::Formula(src) => src,
        };
        if let Some(cached) = self.cache.borrow().get(&(col, row)) {
            return Some(cached.clone());
        }
        if !self.visiting.borrow_mut().insert((col, row)) {
            return Some(Value::Error(FormulaError::RefError));
        }
        let expanded = crate::formula::table_ref::expand_structured_refs(
            src,
            self.sheet.headers(),
            self.sheet.nrows(),
            Some(row),
        );
        let result =
            evaluate_with(&expanded, self).unwrap_or(Value::Error(FormulaError::ValueError));
        self.visiting.borrow_mut().remove(&(col, row));
        self.cache.borrow_mut().insert((col, row), result.clone());
        Some(result)
    }
}

impl Resolver for SheetResolver<'_> {
    fn resolve(&self, reference: &CellRef) -> Option<Value> {
        let col = col_to_index(&reference.column)?;
        let row = usize::try_from(reference.row.checked_sub(1)?).ok()?;
        self.eval_coords(col, row)
    }

    fn now_serial(&self) -> Option<f64> {
        self.now_serial
    }

    fn is_formula(&self, reference: &CellRef) -> bool {
        let Some(col) = col_to_index(&reference.column) else {
            return false;
        };
        let Some(row) = reference
            .row
            .checked_sub(1)
            .and_then(|r| usize::try_from(r).ok())
        else {
            return false;
        };
        matches!(self.sheet.get(col, row), Some(CellEntry::Formula(_)))
    }
}

/// Evaluate a standalone formula expression against a live [`Sheet`].
pub fn eval_sheet_formula(sheet: &Sheet, src: &str) -> AppResult<Value> {
    let trimmed = src.trim().strip_prefix('=').unwrap_or(src.trim());
    let expanded = crate::formula::table_ref::expand_structured_refs(
        trimmed,
        sheet.headers(),
        sheet.nrows(),
        None,
    );
    let resolver = SheetResolver::new(sheet);
    let tokens = lexer::lex(&expanded)?;
    let expr = parser::parse(&tokens)?;
    Ok(crate::formula::evaluator::eval_with(&expr, &resolver))
}

/// Evaluate every cell in `sheet` into a row-major display matrix of [`Value`]s.
/// Empty cells map to `Value::Text("")`.
pub fn eval_sheet_all(sheet: &Sheet) -> Vec<Vec<Value>> {
    let resolver = SheetResolver::new(sheet);
    let nrows = sheet.nrows();
    let ncols = sheet.ncols();
    let mut matrix = Vec::with_capacity(nrows);
    for row in 0..nrows {
        let mut out_row = Vec::with_capacity(ncols);
        for col in 0..ncols {
            out_row.push(
                resolver
                    .eval_coords(col, row)
                    .unwrap_or_else(|| Value::Text(String::new())),
            );
        }
        matrix.push(out_row);
    }
    matrix
}

/// Format a formula [`Value`] for human-readable grid or CSV display.
pub fn format_value(value: &Value) -> String {
    match value {
        Value::Number(n) => {
            if n.is_finite() && n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{n:.0}")
            } else {
                format!("{n}")
            }
        }
        Value::Bool(true) => "TRUE".to_owned(),
        Value::Bool(false) => "FALSE".to_owned(),
        Value::Text(s) => s.clone(),
        Value::Date(serial) => format_excel_date(*serial).unwrap_or_else(|| format!("{serial}")),
        Value::Array(items) => items
            .iter()
            .map(format_value)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Error(FormulaError::DivByZero) => "#DIV/0!".to_owned(),
        Value::Error(FormulaError::ValueError) => "#VALUE!".to_owned(),
        Value::Error(FormulaError::RefError) => "#REF!".to_owned(),
        Value::Error(FormulaError::NameError) => "#NAME?".to_owned(),
        Value::Error(FormulaError::NotAvailable) => "#N/A".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{eval_sheet_all, eval_sheet_formula, format_value};
    use crate::domain::formula::{FormulaError, Value};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn evaluates_chained_formulas() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["A".to_owned(), "B".to_owned(), "C".to_owned()], vec![]);
        sheet.set_input("A1", "10")?;
        sheet.set_input("B1", "=A1 * 2")?;
        sheet.set_input("C1", "=B1 + 5")?;
        let grid = eval_sheet_all(&sheet);
        assert_eq!(grid[0][2], Value::Number(25.0));
        assert_eq!(
            eval_sheet_formula(&sheet, "=SUM(A1:A1)+C1")?,
            Value::Number(35.0)
        );
        Ok(())
    }

    #[test]
    fn detects_circular_reference() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["A".to_owned(), "B".to_owned()], vec![]);
        sheet.set_input("A1", "=B1")?;
        sheet.set_input("B1", "=A1")?;
        let grid = eval_sheet_all(&sheet);
        assert_eq!(grid[0][0], Value::Error(FormulaError::RefError));
        Ok(())
    }

    #[test]
    fn formats_values_cleanly() {
        assert_eq!(format_value(&Value::Number(42.0)), "42");
        assert_eq!(format_value(&Value::Bool(true)), "TRUE");
        assert_eq!(format_value(&Value::Date(25_569.0)), "1970-01-01");
        assert_eq!(
            format_value(&Value::Error(FormulaError::DivByZero)),
            "#DIV/0!"
        );
    }
}
