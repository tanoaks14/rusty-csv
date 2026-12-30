//! Cell value and column type definitions — pure data, no I/O.

use crate::error::{AppError, AppResult};

/// Logical type of a column. Columns are typed: every value in a column
/// shares the same [`ColumnType`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnType {
    Bool,
    Int,
    Float,
    Text,
    Date,
}

impl ColumnType {
    /// Byte tag identifying this column kind in the RCF file format.
    pub const fn kind_byte(self) -> u8 {
        match self {
            Self::Bool => 0,
            Self::Int => 1,
            Self::Float => 2,
            Self::Text => 3,
            Self::Date => 4,
        }
    }

    /// Inverse of [`ColumnType::kind_byte`]; rejects unknown tags.
    pub fn from_kind_byte(byte: u8) -> AppResult<Self> {
        match byte {
            0 => Ok(Self::Bool),
            1 => Ok(Self::Int),
            2 => Ok(Self::Float),
            3 => Ok(Self::Text),
            4 => Ok(Self::Date),
            other => Err(AppError::Storage(format!(
                "unknown column kind byte: {other}"
            ))),
        }
    }
}

/// A single cell value.
///
/// v1 storage uses typed columns without per-cell nulls; [`CellValue::Null`]
/// is reserved for nullable-column support (a later slice) and the formula
/// engine.
// ALLOW: CellValue contains f64, which cannot implement Eq.
#[allow(clippy::derive_partial_eq_without_eq)]
#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    /// Days since the Unix epoch (1970-01-01).
    Date(i32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_bytes_round_trip() {
        let kinds = [
            ColumnType::Bool,
            ColumnType::Int,
            ColumnType::Float,
            ColumnType::Text,
            ColumnType::Date,
        ];
        for kind in kinds {
            assert_eq!(ColumnType::from_kind_byte(kind.kind_byte()), Ok(kind));
        }
    }

    #[test]
    fn rejects_unknown_kind_byte() {
        assert!(matches!(
            ColumnType::from_kind_byte(9),
            Err(AppError::Storage(_))
        ));
    }

    #[test]
    fn cell_values_compare_equal() {
        assert_eq!(CellValue::Int(7), CellValue::Int(7));
        assert_ne!(
            CellValue::Text("a".to_owned()),
            CellValue::Text("b".to_owned())
        );
    }
}
