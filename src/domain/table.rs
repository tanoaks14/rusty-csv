//! Rectangular table: a schema plus one typed column per schema entry.

use crate::domain::cell::ColumnType;
use crate::domain::schema::Schema;
use crate::error::{AppError, AppResult};

/// One column of contiguous typed values.
// ALLOW: ColumnData contains f64 vectors, which cannot implement Eq.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq)]
pub enum ColumnData {
    Bool(Vec<bool>),
    Int(Vec<i64>),
    Float(Vec<f64>),
    Text(Vec<String>),
    /// Days since the Unix epoch.
    Date(Vec<i32>),
}

impl ColumnData {
    pub const fn kind(&self) -> ColumnType {
        match self {
            Self::Bool(_) => ColumnType::Bool,
            Self::Int(_) => ColumnType::Int,
            Self::Float(_) => ColumnType::Float,
            Self::Text(_) => ColumnType::Text,
            Self::Date(_) => ColumnType::Date,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Bool(v) => v.len(),
            Self::Int(v) => v.len(),
            Self::Float(v) => v.len(),
            Self::Text(v) => v.len(),
            Self::Date(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A validated rectangular table. Invalid states (column/schema mismatch,
/// ragged rows, type drift) are unrepresentable: always construct via
/// [`Table::new`].
// ALLOW: Table contains ColumnData (f64), which cannot implement Eq.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    schema: Schema,
    columns: Vec<ColumnData>,
}

impl Table {
    pub fn new(schema: Schema, columns: Vec<ColumnData>) -> AppResult<Self> {
        if columns.len() != schema.columns().len() {
            return Err(AppError::InvalidInput(format!(
                "expected {} columns, got {}",
                schema.columns().len(),
                columns.len()
            )));
        }
        let nrows = columns.first().map_or(0, ColumnData::len);
        for (index, col) in columns.iter().enumerate() {
            if col.len() != nrows {
                return Err(AppError::InvalidInput(format!(
                    "column {index} has {} rows, expected {nrows}",
                    col.len()
                )));
            }
            let def = &schema.columns()[index];
            if col.kind() != def.kind {
                return Err(AppError::InvalidInput(format!(
                    "column {index} ('{}') type mismatch: schema says {:?}, data is {:?}",
                    def.name,
                    def.kind,
                    col.kind()
                )));
            }
        }
        Ok(Self { schema, columns })
    }

    pub fn schema(&self) -> &Schema {
        &self.schema
    }

    pub fn columns(&self) -> &[ColumnData] {
        &self.columns
    }

    pub fn nrows(&self) -> usize {
        self.columns.first().map_or(0, ColumnData::len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::schema::ColumnDef;

    fn two_col_schema() -> AppResult<Schema> {
        Schema::new(vec![
            ColumnDef {
                name: "id".to_owned(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "name".to_owned(),
                kind: ColumnType::Text,
            },
        ])
    }

    #[test]
    fn accepts_matching_rectangular_table() -> AppResult<()> {
        let table = Table::new(
            two_col_schema()?,
            vec![
                ColumnData::Int(vec![1, 2]),
                ColumnData::Text(vec!["a".to_owned(), "b".to_owned()]),
            ],
        )?;
        assert_eq!(table.nrows(), 2);
        assert_eq!(table.columns().len(), 2);
        Ok(())
    }

    #[test]
    fn rejects_column_count_mismatch() -> AppResult<()> {
        let res = Table::new(two_col_schema()?, vec![ColumnData::Int(vec![1])]);
        assert!(matches!(res, Err(AppError::InvalidInput(_))));
        Ok(())
    }

    #[test]
    fn rejects_ragged_rows() -> AppResult<()> {
        let res = Table::new(
            two_col_schema()?,
            vec![
                ColumnData::Int(vec![1, 2]),
                ColumnData::Text(vec!["a".to_owned()]),
            ],
        );
        assert!(matches!(res, Err(AppError::InvalidInput(_))));
        Ok(())
    }

    #[test]
    fn rejects_type_mismatch() -> AppResult<()> {
        let res = Table::new(
            two_col_schema()?,
            vec![
                ColumnData::Text(vec!["a".to_owned()]),
                ColumnData::Text(vec!["b".to_owned()]),
            ],
        );
        assert!(matches!(res, Err(AppError::InvalidInput(_))));
        Ok(())
    }

    #[test]
    fn column_data_len_kind_empty() {
        assert_eq!(ColumnData::Float(vec![1.0]).len(), 1);
        assert!(ColumnData::Float(vec![]).is_empty());
        assert_eq!(ColumnData::Date(vec![0]).kind(), ColumnType::Date);
    }
}
