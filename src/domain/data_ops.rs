//! Pure P4 data management operations: deduplication, text-to-columns, and
//! column data validation.

use std::collections::HashSet;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};

/// Validation constraint applied to every cell of a column.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationRule {
    NonEmpty,
    NumberRange { min: f64, max: f64 },
    OneOf(Vec<String>),
    MinLen(usize),
}

/// A single cell failing a [`ValidationRule`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    pub col: usize,
    pub row: usize,
    pub reason: String,
}

/// Return a deduplicated copy of `sheet` keeping the first row seen for each
/// key in `col`, along with the number of removed rows.
pub fn remove_duplicates(sheet: &Sheet, col: usize) -> AppResult<(Sheet, usize)> {
    if col >= sheet.ncols() {
        return Err(AppError::InvalidInput(format!("column {col} out of range")));
    }
    let mut seen = HashSet::new();
    let mut keep = Vec::with_capacity(sheet.nrows());
    let mut removed = 0usize;
    for row in sheet.rows() {
        let key = entry_key(&row[col]);
        if seen.insert(key) {
            keep.push(true);
        } else {
            keep.push(false);
            removed += 1;
        }
    }
    let deduped = sheet.filter_rows(&keep)?;
    Ok((deduped, removed))
}

/// Split text values in column `col` on `delimiter`, replacing `col` with
/// `<name>_1`, `<name>_2`, ... columns.
pub fn text_to_columns(sheet: &Sheet, col: usize, delimiter: &str) -> AppResult<Sheet> {
    if col >= sheet.ncols() {
        return Err(AppError::InvalidInput(format!("column {col} out of range")));
    }
    if delimiter.is_empty() {
        return Err(AppError::InvalidInput(
            "delimiter must not be empty".to_owned(),
        ));
    }
    let split_rows: Vec<Vec<String>> = sheet
        .rows()
        .iter()
        .map(|row| match &row[col] {
            CellEntry::Value(Value::Text(s)) => {
                s.split(delimiter).map(|p| p.trim().to_owned()).collect()
            }
            CellEntry::Empty => vec![String::new()],
            other => vec![entry_key(other)],
        })
        .collect();
    let max_parts = split_rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let base_name = &sheet.headers()[col];
    let mut headers = Vec::with_capacity(sheet.ncols() + max_parts - 1);
    for (idx, name) in sheet.headers().iter().enumerate() {
        if idx == col {
            for part in 1..=max_parts {
                headers.push(format!("{base_name}_{part}"));
            }
        } else {
            headers.push(name.clone());
        }
    }
    let mut rows = Vec::with_capacity(sheet.nrows());
    for (r_idx, row) in sheet.rows().iter().enumerate() {
        let mut out_row = Vec::with_capacity(headers.len());
        for (c_idx, entry) in row.iter().enumerate() {
            if c_idx == col {
                let parts = &split_rows[r_idx];
                for p in 0..max_parts {
                    let raw = parts.get(p).map_or("", String::as_str);
                    out_row.push(Sheet::parse_input(raw));
                }
            } else {
                out_row.push(entry.clone());
            }
        }
        rows.push(out_row);
    }
    Ok(Sheet::new(headers, rows))
}

/// Validate every cell in `col` against `rule`, returning all violations.
pub fn validate_column(
    sheet: &Sheet,
    col: usize,
    rule: &ValidationRule,
) -> AppResult<Vec<ValidationIssue>> {
    if col >= sheet.ncols() {
        return Err(AppError::InvalidInput(format!("column {col} out of range")));
    }
    let mut issues = Vec::new();
    for (row_idx, row) in sheet.rows().iter().enumerate() {
        if let Some(reason) = check_entry(&row[col], rule) {
            issues.push(ValidationIssue {
                col,
                row: row_idx,
                reason,
            });
        }
    }
    Ok(issues)
}

fn check_entry(entry: &CellEntry, rule: &ValidationRule) -> Option<String> {
    match rule {
        ValidationRule::NonEmpty => match entry {
            CellEntry::Empty => Some("empty cell".to_owned()),
            CellEntry::Value(Value::Text(s)) if s.trim().is_empty() => {
                Some("blank text".to_owned())
            }
            _ => None,
        },
        ValidationRule::NumberRange { min, max } => match entry {
            CellEntry::Value(Value::Number(n)) if n.is_finite() && *n >= *min && *n <= *max => None,
            _ => Some(format!("expected number in [{min}, {max}]")),
        },
        ValidationRule::OneOf(allowed) => {
            let key = entry_key(entry);
            if allowed.iter().any(|a| a.eq_ignore_ascii_case(&key)) {
                None
            } else {
                Some(format!("'{key}' is not in allowed list"))
            }
        }
        ValidationRule::MinLen(min_len) => {
            let len = entry_key(entry).chars().count();
            if len >= *min_len {
                None
            } else {
                Some(format!("length {len} < minimum {min_len}"))
            }
        }
    }
}

fn entry_key(entry: &CellEntry) -> String {
    match entry {
        CellEntry::Empty => String::new(),
        CellEntry::Value(Value::Number(n)) => format!("{n}"),
        CellEntry::Value(Value::Bool(b)) => b.to_string(),
        CellEntry::Value(Value::Text(s)) => s.clone(),
        CellEntry::Value(Value::Date(d)) => format!("{d}"),
        CellEntry::Value(Value::Array(_)) => "[array]".to_owned(),
        CellEntry::Value(Value::Error(_)) => "#ERR".to_owned(),
        CellEntry::Formula(src) => format!("={src}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{ValidationRule, remove_duplicates, text_to_columns, validate_column};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn dedup_split_and_validate() -> AppResult<()> {
        let mut s = Sheet::new(vec!["tag".to_owned(), "qty".to_owned()], vec![]);
        s.set_input("A1", "a-1")?;
        s.set_input("B1", "10")?;
        s.set_input("A2", "a-1")?;
        s.set_input("B2", "500")?;
        s.set_input("A3", "b-2")?;
        s.set_input("B3", "5")?;

        let (deduped, removed) = remove_duplicates(&s, 0)?;
        assert_eq!(removed, 1);
        assert_eq!(deduped.nrows(), 2);

        let split = text_to_columns(&deduped, 0, "-")?;
        assert_eq!(split.headers(), &["tag_1", "tag_2", "qty"]);
        assert_eq!(split.ncols(), 3);

        let issues = validate_column(
            &s,
            1,
            &ValidationRule::NumberRange {
                min: 1.0,
                max: 100.0,
            },
        )?;
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].row, 1);
        Ok(())
    }
}
