//! CSV import/export: RFC-4180-style parsing and formatting between external
//! CSV text and internal typed [`Table`]s.
//!
//! v1 supports Bool/Int/Float/Text columns. Date columns are deferred (export
//! rejects them; date-like text imports as Text). Nullable cells are also
//! deferred: a column containing any empty field imports as Text.

use crate::domain::cell::ColumnType;
use crate::domain::schema::{ColumnDef, Schema};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};

/// Parse CSV text into rows of raw string fields (RFC-4180 subset: quoted
/// fields with `""` escapes, embedded commas/newlines, LF or CRLF endings).
pub fn parse_csv(input: &str) -> AppResult<Vec<Vec<String>>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            row.push(std::mem::take(&mut field));
        } else if c == '\r' {
            // A bare CR only occurs as part of a CRLF ending; the LF ends the row.
        } else if c == '\n' {
            row.push(std::mem::take(&mut field));
            rows.push(std::mem::take(&mut row));
        } else {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

/// Infer a column's logical type from its raw fields. Any empty field forces
/// Text (v1 columns are non-nullable); otherwise the precedence is
/// Int > Float > Bool > Text.
pub fn infer_column(values: &[String]) -> ColumnType {
    if values.is_empty() || values.iter().any(String::is_empty) {
        return ColumnType::Text;
    }
    if values.iter().all(|v| v.parse::<i64>().is_ok()) {
        return ColumnType::Int;
    }
    if values
        .iter()
        .all(|v| v.parse::<f64>().is_ok_and(f64::is_finite))
    {
        return ColumnType::Float;
    }
    if values
        .iter()
        .all(|v| v.eq_ignore_ascii_case("true") || v.eq_ignore_ascii_case("false"))
    {
        return ColumnType::Bool;
    }
    ColumnType::Text
}

/// Parse CSV text (header row, then data rows) into a typed [`Table`].
pub fn read_csv(input: &str) -> AppResult<Table> {
    let mut rows = parse_csv(input)?.into_iter();
    let header = rows
        .next()
        .ok_or_else(|| AppError::InvalidInput("csv has no header row".to_owned()))?;
    let ncols = header.len();
    if ncols == 0 {
        return Err(AppError::InvalidInput(
            "csv header has no columns".to_owned(),
        ));
    }
    let mut data: Vec<Vec<String>> = Vec::new();
    for (index, row) in rows.enumerate() {
        if row.len() != ncols {
            return Err(AppError::InvalidInput(format!(
                "csv row {} has {} fields, expected {ncols}",
                index + 2,
                row.len()
            )));
        }
        data.push(row);
    }
    let mut col_values: Vec<Vec<String>> =
        (0..ncols).map(|_| Vec::with_capacity(data.len())).collect();
    for row in data {
        for (col, cell) in row.into_iter().enumerate() {
            col_values[col].push(cell);
        }
    }
    let mut schema_cols = Vec::with_capacity(ncols);
    let mut columns = Vec::with_capacity(ncols);
    for (name, values) in header.into_iter().zip(col_values) {
        let kind = infer_column(&values);
        schema_cols.push(ColumnDef { name, kind });
        columns.push(build_column(kind, values)?);
    }
    Table::new(Schema::new(schema_cols)?, columns)
}

fn build_column(kind: ColumnType, values: Vec<String>) -> AppResult<ColumnData> {
    match kind {
        ColumnType::Int => {
            let mut out = Vec::with_capacity(values.len());
            for v in values {
                out.push(
                    v.parse::<i64>()
                        .map_err(|_| AppError::InvalidInput(format!("csv int field '{v}'")))?,
                );
            }
            Ok(ColumnData::Int(out))
        }
        ColumnType::Float => {
            let mut out = Vec::with_capacity(values.len());
            for v in values {
                out.push(
                    v.parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite())
                        .ok_or_else(|| AppError::InvalidInput(format!("csv float field '{v}'")))?,
                );
            }
            Ok(ColumnData::Float(out))
        }
        ColumnType::Bool => {
            let mut out = Vec::with_capacity(values.len());
            for v in values {
                out.push(parse_bool(&v)?);
            }
            Ok(ColumnData::Bool(out))
        }
        ColumnType::Text => Ok(ColumnData::Text(values)),
        ColumnType::Date => Err(AppError::InvalidInput(
            "csv import does not produce date columns".to_owned(),
        )),
    }
}

fn parse_bool(v: &str) -> AppResult<bool> {
    if v.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if v.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(AppError::InvalidInput(format!(
            "csv bool field '{v}' is not true/false"
        )))
    }
}

/// Format a [`Table`] as CSV text: a header row of column names, then one row
/// per record. Floats use `Debug` formatting so whole values keep their type
/// across a CSV round-trip (`2.0` stays `"2.0"` and re-imports as Float).
pub fn write_csv(table: &Table) -> AppResult<String> {
    let mut out = String::new();
    for (idx, col) in table.schema().columns().iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        push_escaped(&mut out, &col.name);
    }
    out.push('\n');
    for row in 0..table.nrows() {
        for (idx, column) in table.columns().iter().enumerate() {
            if idx > 0 {
                out.push(',');
            }
            push_cell(&mut out, column, row)?;
        }
        out.push('\n');
    }
    Ok(out)
}

fn push_cell(out: &mut String, column: &ColumnData, row: usize) -> AppResult<()> {
    use std::fmt::Write;
    match column {
        ColumnData::Bool(v) => out.push_str(if v[row] { "true" } else { "false" }),
        ColumnData::Int(v) => {
            let _ = write!(out, "{}", v[row]);
        }
        ColumnData::Float(v) => {
            let _ = write!(out, "{:?}", v[row]);
        }
        ColumnData::Text(v) => push_escaped(out, &v[row]),
        ColumnData::Date(_) => {
            return Err(AppError::InvalidInput(
                "csv export does not support date columns".to_owned(),
            ));
        }
    }
    Ok(())
}

fn push_escaped(out: &mut String, s: &str) {
    if s.contains([',', '"', '\n', '\r']) {
        out.push('"');
        for ch in s.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
    } else {
        out.push_str(s);
    }
}

#[cfg(test)]
mod tests {
    use super::{infer_column, parse_csv, read_csv, write_csv};
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;

    fn strs(items: &[&str]) -> Vec<String> {
        items.iter().map(|&s| s.to_owned()).collect()
    }

    fn sample_table() -> AppResult<Table> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "id".to_owned(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "name".to_owned(),
                kind: ColumnType::Text,
            },
        ])?;
        Table::new(
            schema,
            vec![
                ColumnData::Int(vec![1, 2]),
                ColumnData::Text(vec!["alice".to_owned(), "bob".to_owned()]),
            ],
        )
    }

    #[test]
    fn parse_csv_simple_rows() -> AppResult<()> {
        let rows = parse_csv("a,b\n1,2\n")?;
        assert_eq!(
            rows,
            vec![
                vec!["a".to_owned(), "b".to_owned()],
                vec!["1".to_owned(), "2".to_owned()]
            ]
        );
        Ok(())
    }

    #[test]
    fn parse_csv_quoted_field_with_comma() -> AppResult<()> {
        let rows = parse_csv("name,note\nalice,\"x,y\"\n")?;
        assert_eq!(rows[1][1], "x,y");
        Ok(())
    }

    #[test]
    fn parse_csv_escaped_quote() -> AppResult<()> {
        let rows = parse_csv("a,\"say \"\"hi\"\"\"\n")?;
        assert_eq!(rows[0][1], "say \"hi\"");
        Ok(())
    }

    #[test]
    fn infer_int_column() {
        assert_eq!(infer_column(&strs(&["1", "2", "3"])), ColumnType::Int);
    }

    #[test]
    fn infer_float_column() {
        assert_eq!(infer_column(&strs(&["1.5", "2.5"])), ColumnType::Float);
    }

    #[test]
    fn infer_bool_column() {
        assert_eq!(infer_column(&strs(&["true", "false"])), ColumnType::Bool);
    }

    #[test]
    fn infer_text_column() {
        assert_eq!(infer_column(&strs(&["a", "b"])), ColumnType::Text);
    }

    #[test]
    fn read_csv_builds_typed_table() -> AppResult<()> {
        let table = read_csv("id,name\n1,alice\n2,bob\n")?;
        assert_eq!(table.nrows(), 2);
        assert_eq!(table.columns()[0].kind(), ColumnType::Int);
        assert_eq!(table.columns()[1].kind(), ColumnType::Text);
        Ok(())
    }

    #[test]
    fn write_csv_formats_header_and_rows() -> AppResult<()> {
        let csv = write_csv(&sample_table()?)?;
        assert!(csv.starts_with("id,name\n"));
        assert!(csv.contains("1,alice"));
        Ok(())
    }

    #[test]
    fn write_csv_escapes_commas_and_quotes() -> AppResult<()> {
        let table = Table::new(
            Schema::new(vec![ColumnDef {
                name: "t".to_owned(),
                kind: ColumnType::Text,
            }])?,
            vec![ColumnData::Text(vec![
                "a,b".to_owned(),
                "say \"hi\"".to_owned(),
            ])],
        )?;
        let csv = write_csv(&table)?;
        assert!(csv.contains("\"a,b\""));
        assert!(csv.contains("\"say \"\"hi\"\"\""));
        Ok(())
    }

    #[test]
    fn csv_round_trip_preserves_table() -> AppResult<()> {
        let table = sample_table()?;
        let csv = write_csv(&table)?;
        let back = read_csv(&csv)?;
        assert_eq!(back, table);
        Ok(())
    }
}
