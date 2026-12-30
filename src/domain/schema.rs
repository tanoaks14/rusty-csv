//! Sheet schema: ordered, named, typed column definitions.

use std::collections::HashSet;

use crate::domain::cell::ColumnType;
use crate::error::{AppError, AppResult};

/// Maximum column-name length in bytes (`u16` in the RCF format).
pub const MAX_NAME_LEN: usize = u16::MAX as usize;

/// One column definition: name + logical type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDef {
    pub name: String,
    pub kind: ColumnType,
}

/// Validated schema: at least one column, non-empty unique names.
/// Names are normalized (whitespace trimmed) on construction, so invalid
/// states are unrepresentable after [`Schema::new`] succeeds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    columns: Vec<ColumnDef>,
}

impl Schema {
    pub fn new(columns: Vec<ColumnDef>) -> AppResult<Self> {
        if columns.is_empty() {
            return Err(AppError::InvalidInput(
                "schema needs at least one column".to_owned(),
            ));
        }
        let mut seen = HashSet::with_capacity(columns.len());
        let mut normalized = Vec::with_capacity(columns.len());
        for (index, ColumnDef { name, kind }) in columns.into_iter().enumerate() {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(AppError::InvalidInput(format!(
                    "column {index}: name must not be empty"
                )));
            }
            if trimmed.len() > MAX_NAME_LEN {
                return Err(AppError::InvalidInput(format!(
                    "column {index}: name exceeds {MAX_NAME_LEN} bytes"
                )));
            }
            // `seen` owns its keys: the loop-local `trimmed` borrow does not
            // outlive a single iteration, so a `&str` key would not live long
            // enough for the set that persists across iterations.
            if !seen.insert(trimmed.to_owned()) {
                return Err(AppError::InvalidInput(format!(
                    "column {index}: duplicate name '{trimmed}'"
                )));
            }
            normalized.push(ColumnDef {
                name: trimmed.to_owned(),
                kind,
            });
        }
        Ok(Self {
            columns: normalized,
        })
    }

    pub fn columns(&self) -> &[ColumnDef] {
        &self.columns
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(name: &str, kind: ColumnType) -> ColumnDef {
        ColumnDef {
            name: name.to_owned(),
            kind,
        }
    }

    #[test]
    fn accepts_valid_schema_and_trims_names() -> AppResult<()> {
        let schema = Schema::new(vec![
            def(" id ", ColumnType::Int),
            def("name", ColumnType::Text),
        ])?;
        assert_eq!(
            schema.columns(),
            [def("id", ColumnType::Int), def("name", ColumnType::Text)].as_slice()
        );
        Ok(())
    }

    #[test]
    fn rejects_empty_column_list() {
        assert!(matches!(
            Schema::new(vec![]),
            Err(AppError::InvalidInput(_))
        ));
    }

    #[test]
    fn rejects_blank_name() {
        assert!(matches!(
            Schema::new(vec![def("   ", ColumnType::Int)]),
            Err(AppError::InvalidInput(_))
        ));
    }

    #[test]
    fn rejects_duplicate_names_after_trim() {
        assert!(matches!(
            Schema::new(vec![def("a", ColumnType::Int), def(" a", ColumnType::Text)]),
            Err(AppError::InvalidInput(_))
        ));
    }
}
