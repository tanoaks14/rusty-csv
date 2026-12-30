//! A [`Resolver`] that reads cell values from a [`Table`], bridging the formula
//! engine to real spreadsheet data.
//!
//! Numeric (`Int`/`Float`) and `Bool` cells map to formula [`Value`]s, `Text`
//! cells map to [`Value::Text`], and `Date` cells (Unix days) map to
//! [`Value::Date`] Excel serial numbers via [`EXCEL_EPOCH_OFFSET`].

use super::resolver::Resolver;
use crate::domain::formula::{CellRef, Value};
use crate::domain::table::{ColumnData, Table};

/// Days between the Excel epoch (1899-12-30) and the Unix epoch (1970-01-01).
///
/// Storage dates are Unix days; formula dates are Excel serial numbers, so
/// resolving a date cell adds this offset. (Excel's serial 1 is 1900-01-01;
/// the extra day accounts for its 1900 leap-year bug.)
const EXCEL_EPOCH_OFFSET: f64 = 25_569.0;

/// A [`Resolver`] backed by a [`Table`]: a `CellRef{column, row}` resolves to
/// the cell at that column/row.
///
/// Column letters are A1-style (`"A"` -> 0, `"Z"` -> 25, `"AA"` -> 26,
/// `"BC"` -> 54); rows are 1-based.
#[derive(Debug, Clone, Copy)]
pub struct TableResolver<'a> {
    table: &'a Table,
}

impl<'a> TableResolver<'a> {
    /// Wrap `table` so its cells can be resolved.
    pub fn new(table: &'a Table) -> Self {
        Self { table }
    }
}

impl Resolver for TableResolver<'_> {
    fn resolve(&self, reference: &CellRef) -> Option<Value> {
        let col = col_index(&reference.column)?;
        let column = self.table.columns().get(col)?;
        let row = usize::try_from(reference.row).ok()?.checked_sub(1)?;
        cell_value(column, row)
    }
}

/// Convert the `row`-th element of `column` (0-based) into a formula [`Value`].
// ALLOW: formula engine uses Excel's f64 numeric model; i64 -> f64 via `as` is lossy above 2^53 (as in Excel), and f64::from(i64) does not exist.
#[allow(clippy::cast_precision_loss)]
fn cell_value(column: &ColumnData, row: usize) -> Option<Value> {
    match column {
        ColumnData::Int(values) => Some(Value::Number(*values.get(row)? as f64)),
        ColumnData::Float(values) => Some(Value::Number(*values.get(row)?)),
        ColumnData::Bool(values) => Some(Value::Bool(*values.get(row)?)),
        ColumnData::Text(values) => Some(Value::Text(values.get(row)?.clone())),
        ColumnData::Date(values) => Some(Value::Date(
            f64::from(*values.get(row)?) + EXCEL_EPOCH_OFFSET,
        )),
    }
}

/// A1 column letters -> 0-based index (bijective base-26: `A` -> 0, `Z` -> 25,
/// `AA` -> 26, `BC` -> 54). `None` for empty or non-uppercase input.
fn col_index(letters: &str) -> Option<usize> {
    if letters.is_empty() {
        return None;
    }
    let mut value: usize = 0;
    for b in letters.bytes() {
        if !b.is_ascii_uppercase() {
            return None;
        }
        value = value
            .checked_mul(26)?
            .checked_add(usize::from(b - b'A') + 1)?;
    }
    Some(value - 1)
}

#[cfg(test)]
mod tests {
    use super::{TableResolver, col_index};
    use crate::domain::cell::ColumnType;
    use crate::domain::formula::{CellRef, Value};
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::formula::evaluate_with;
    use crate::formula::resolver::Resolver;

    fn sample_table() -> AppResult<Table> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "a".to_owned(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "b".to_owned(),
                kind: ColumnType::Float,
            },
            ColumnDef {
                name: "c".to_owned(),
                kind: ColumnType::Bool,
            },
        ])?;
        Table::new(
            schema,
            vec![
                ColumnData::Int(vec![10, 20, 30]),
                ColumnData::Float(vec![1.5, 2.5, 3.5]),
                ColumnData::Bool(vec![true, false, true]),
            ],
        )
    }

    #[test]
    fn col_index_maps_letters() {
        assert_eq!(col_index("A"), Some(0));
        assert_eq!(col_index("Z"), Some(25));
        assert_eq!(col_index("AA"), Some(26));
        assert_eq!(col_index("AZ"), Some(51));
        assert_eq!(col_index("BA"), Some(52));
        assert_eq!(col_index("BC"), Some(54));
    }

    #[test]
    fn col_index_rejects_empty_and_non_uppercase() {
        assert_eq!(col_index(""), None);
        assert_eq!(col_index("1A"), None);
        assert_eq!(col_index("a"), None);
    }

    #[test]
    fn resolves_int_cell() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        let reference = CellRef {
            column: "A".to_owned(),
            row: 2,
        };
        assert_eq!(resolver.resolve(&reference), Some(Value::Number(20.0)));
        Ok(())
    }

    #[test]
    fn resolves_float_cell() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        let reference = CellRef {
            column: "B".to_owned(),
            row: 1,
        };
        assert_eq!(resolver.resolve(&reference), Some(Value::Number(1.5)));
        Ok(())
    }

    #[test]
    fn resolves_bool_cell() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        let reference = CellRef {
            column: "C".to_owned(),
            row: 3,
        };
        assert_eq!(resolver.resolve(&reference), Some(Value::Bool(true)));
        Ok(())
    }

    #[test]
    fn out_of_range_is_none() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        let bad_row = CellRef {
            column: "A".to_owned(),
            row: 99,
        };
        let bad_col = CellRef {
            column: "D".to_owned(),
            row: 1,
        };
        assert_eq!(resolver.resolve(&bad_row), None);
        assert_eq!(resolver.resolve(&bad_col), None);
        Ok(())
    }

    #[test]
    fn text_cell_resolves_to_text() -> AppResult<()> {
        let table = text_table("hi")?;
        let resolver = TableResolver::new(&table);
        let reference = CellRef {
            column: "A".to_owned(),
            row: 1,
        };
        assert_eq!(
            resolver.resolve(&reference),
            Some(Value::Text("hi".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn evaluates_text_function_over_text_column() -> AppResult<()> {
        let table = text_table("hello")?;
        let resolver = TableResolver::new(&table);
        assert_eq!(evaluate_with("LEN(A1)", &resolver)?, Value::Number(5.0));
        Ok(())
    }

    /// A one-column, one-row table whose single cell holds `text`.
    fn text_table(text: &str) -> AppResult<Table> {
        let schema = Schema::new(vec![ColumnDef {
            name: "t".to_owned(),
            kind: ColumnType::Text,
        }])?;
        Table::new(schema, vec![ColumnData::Text(vec![text.to_owned()])])
    }

    #[test]
    fn date_cell_resolves_to_excel_serial() -> AppResult<()> {
        let schema = Schema::new(vec![ColumnDef {
            name: "d".to_owned(),
            kind: ColumnType::Date,
        }])?;
        // Unix day 0 is 1970-01-01, whose Excel serial is 25569.
        let table = Table::new(schema, vec![ColumnData::Date(vec![0])])?;
        let resolver = TableResolver::new(&table);
        let reference = CellRef {
            column: "A".to_owned(),
            row: 1,
        };
        assert_eq!(resolver.resolve(&reference), Some(Value::Date(25_569.0)));
        Ok(())
    }

    #[test]
    fn evaluates_date_difference_over_table() -> AppResult<()> {
        let schema = Schema::new(vec![ColumnDef {
            name: "d".to_owned(),
            kind: ColumnType::Date,
        }])?;
        // Unix days 0 and 30: the epoch offset cancels in the difference.
        let table = Table::new(schema, vec![ColumnData::Date(vec![0, 30])])?;
        let resolver = TableResolver::new(&table);
        assert_eq!(evaluate_with("A2 - A1", &resolver)?, Value::Number(30.0));
        Ok(())
    }

    #[test]
    fn evaluates_formula_over_table() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        // A1 = 10 (Int), B2 = 2.5 (Float) -> 10 + 2.5 = 12.5
        assert_eq!(evaluate_with("A1 + B2", &resolver)?, Value::Number(12.5));
        Ok(())
    }

    #[test]
    fn evaluates_sum_over_table_range() -> AppResult<()> {
        let table = sample_table()?;
        let resolver = TableResolver::new(&table);
        // A1:A3 = 10 + 20 + 30 = 60
        assert_eq!(evaluate_with("SUM(A1:A3)", &resolver)?, Value::Number(60.0));
        Ok(())
    }
}
