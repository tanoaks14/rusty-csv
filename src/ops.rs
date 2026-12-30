//! High-level spreadsheet operations uniting storage, formula evaluation, and
//! table transformations (load, save, sort, filter, and column summaries).

use std::cmp::Ordering;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::domain::address::index_to_col;
use crate::domain::cell::ColumnType;
use crate::domain::formula::Value;
use crate::domain::schema::{ColumnDef, Schema};
use crate::domain::sheet::Sheet;
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};
use crate::storage::{csv, reader, writer};

/// Safety limit for in-memory text CSV reads (256 MiB).
const MAX_CSV_BYTES: u64 = 256 * 1024 * 1024;

/// Comparison operator for row filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Contains,
}

impl FilterOp {
    pub fn parse(text: &str) -> AppResult<Self> {
        match text.to_ascii_lowercase().as_str() {
            "=" | "==" | "eq" => Ok(Self::Eq),
            "!=" | "<>" | "ne" => Ok(Self::Ne),
            ">" | "gt" => Ok(Self::Gt),
            ">=" | "ge" => Ok(Self::Ge),
            "<" | "lt" => Ok(Self::Lt),
            "<=" | "le" => Ok(Self::Le),
            "contains" | "~" => Ok(Self::Contains),
            other => Err(AppError::InvalidInput(format!(
                "unknown filter operator '{other}' (use =, !=, >, >=, <, <=, contains)"
            ))),
        }
    }
}

/// Summary metrics for one column of an evaluated sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnSummary {
    pub letter: String,
    pub name: String,
    pub kind: String,
    pub non_empty: usize,
    pub numeric_count: usize,
    pub sum: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// Load a CSV or RCF file into an editable [`Sheet`].
pub fn load_sheet(path: &Path) -> AppResult<Sheet> {
    let table = if is_rcf(path) {
        reader::read_table(path)?
    } else {
        let len = fs::metadata(path)?.len();
        if len > MAX_CSV_BYTES {
            return Err(AppError::InvalidInput(format!(
                "csv file is {len} bytes (exceeds {MAX_CSV_BYTES}-byte interactive limit)"
            )));
        }
        let text = fs::read_to_string(path)?;
        csv::read_csv(&text)?
    };
    Ok(Sheet::from_table(&table))
}

/// Evaluate all formulas in `sheet` and write it as CSV or RCF (by extension).
pub fn save_sheet(sheet: &Sheet, path: &Path) -> AppResult<()> {
    let table = sheet_to_table(sheet)?;
    if is_rcf(path) {
        writer::write_table(path, &table)
    } else {
        let text = csv::write_csv(&table)?;
        fs::write(path, text)?;
        Ok(())
    }
}

/// Evaluate `sheet` and convert it into a typed columnar [`Table`].
pub fn sheet_to_table(sheet: &Sheet) -> AppResult<Table> {
    let matrix = eval_sheet_all(sheet);
    let ncols = sheet.ncols();
    let mut defs = Vec::with_capacity(ncols);
    let mut cols = Vec::with_capacity(ncols);
    for (col_idx, name) in sheet.headers().iter().enumerate() {
        let raw: Vec<String> = matrix
            .iter()
            .map(|row| format_value(&row[col_idx]))
            .collect();
        let kind = csv::infer_column(&raw);
        defs.push(ColumnDef {
            name: name.clone(),
            kind,
        });
        cols.push(column_from_strings(kind, raw)?);
    }
    Table::new(Schema::new(defs)?, cols)
}

/// Stably sort `sheet` in place by the evaluated values of `col_selector`.
pub fn sort_sheet(sheet: &mut Sheet, col_selector: &str, ascending: bool) -> AppResult<()> {
    let col_idx = sheet.find_column(col_selector)?;
    let matrix = eval_sheet_all(sheet);
    let mut order: Vec<usize> = (0..sheet.nrows()).collect();
    order.sort_by(|&a, &b| {
        let ord = cmp_values(&matrix[a][col_idx], &matrix[b][col_idx]);
        if ascending { ord } else { ord.reverse() }
    });
    sheet.reorder_rows(&order)
}

/// Return a new [`Sheet`] containing rows matching `col_selector <op> target`.
pub fn filter_sheet(
    sheet: &Sheet,
    col_selector: &str,
    op: FilterOp,
    target: &str,
) -> AppResult<Sheet> {
    let col_idx = sheet.find_column(col_selector)?;
    let matrix = eval_sheet_all(sheet);
    let target_num = target.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let keep: Vec<bool> = matrix
        .iter()
        .map(|row| matches_filter(&row[col_idx], op, target, target_num))
        .collect();
    sheet.filter_rows(&keep)
}

/// Compute per-column type and numeric summary statistics over `sheet`.
pub fn summarize_sheet(sheet: &Sheet) -> Vec<ColumnSummary> {
    let matrix = eval_sheet_all(sheet);
    let mut out = Vec::with_capacity(sheet.ncols());
    for (col_idx, name) in sheet.headers().iter().enumerate() {
        let raw: Vec<String> = matrix
            .iter()
            .map(|row| format_value(&row[col_idx]))
            .collect();
        let kind = format!("{:?}", csv::infer_column(&raw));
        let non_empty = raw.iter().filter(|s| !s.is_empty()).count();
        let nums: Vec<f64> = matrix
            .iter()
            .filter_map(|row| match row[col_idx] {
                Value::Number(n) if n.is_finite() => Some(n),
                _ => None,
            })
            .collect();
        let (sum, min, max) = if nums.is_empty() {
            (None, None, None)
        } else {
            let s = nums.iter().copied().sum();
            let lo = nums.iter().copied().reduce(f64::min);
            let hi = nums.iter().copied().reduce(f64::max);
            (Some(s), lo, hi)
        };
        out.push(ColumnSummary {
            letter: index_to_col(col_idx),
            name: name.clone(),
            kind,
            non_empty,
            numeric_count: nums.len(),
            sum,
            min,
            max,
        });
    }
    out
}

/// Format column summaries into a compact aligned report.
pub fn format_summary(summaries: &[ColumnSummary], nrows: usize) -> String {
    let mut out = format!("Rows: {nrows} | Columns: {}\n", summaries.len());
    out.push_str("Col  Name                 Type    NonEmpty  Sum            Min            Max\n");
    for s in summaries {
        let sum = s.sum.map_or_else(
            || "-".to_owned(),
            |v| {
                format!("{v:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            },
        );
        let min = s.min.map_or_else(
            || "-".to_owned(),
            |v| {
                format!("{v:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            },
        );
        let max = s.max.map_or_else(
            || "-".to_owned(),
            |v| {
                format!("{v:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            },
        );
        let _ = writeln!(
            out,
            "{:<4} {:<20} {:<7} {:<9} {:<14} {:<14} {}",
            s.letter,
            s.name.chars().take(20).collect::<String>(),
            s.kind,
            s.non_empty,
            sum,
            min,
            max
        );
    }
    out
}

fn is_rcf(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("rcf"))
}

fn column_from_strings(kind: ColumnType, raw: Vec<String>) -> AppResult<ColumnData> {
    match kind {
        ColumnType::Int => raw
            .into_iter()
            .map(|s| {
                s.parse::<i64>()
                    .map_err(|_| AppError::InvalidInput(format!("bad int '{s}'")))
            })
            .collect::<AppResult<Vec<_>>>()
            .map(ColumnData::Int),
        ColumnType::Float => raw
            .into_iter()
            .map(|s| {
                s.parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| AppError::InvalidInput(format!("bad float '{s}'")))
            })
            .collect::<AppResult<Vec<_>>>()
            .map(ColumnData::Float),
        ColumnType::Bool => raw
            .into_iter()
            .map(|s| Ok(s.eq_ignore_ascii_case("true")))
            .collect::<AppResult<Vec<_>>>()
            .map(ColumnData::Bool),
        _ => Ok(ColumnData::Text(raw)),
    }
}

fn cmp_values(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => x.total_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => {
            let sa = format_value(a).to_lowercase();
            let sb = format_value(b).to_lowercase();
            sa.cmp(&sb)
        }
    }
}

fn matches_filter(val: &Value, op: FilterOp, target: &str, target_num: Option<f64>) -> bool {
    if matches!(op, FilterOp::Contains) {
        return format_value(val)
            .to_lowercase()
            .contains(&target.to_lowercase());
    }
    let ord = match (val, target_num) {
        (Value::Number(n), Some(t)) => n.total_cmp(&t),
        _ => format_value(val).to_lowercase().cmp(&target.to_lowercase()),
    };
    match op {
        FilterOp::Eq => ord == Ordering::Equal,
        FilterOp::Ne => ord != Ordering::Equal,
        FilterOp::Gt => ord == Ordering::Greater,
        FilterOp::Ge => ord != Ordering::Less,
        FilterOp::Lt => ord == Ordering::Less,
        FilterOp::Le => ord != Ordering::Greater,
        FilterOp::Contains => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{FilterOp, filter_sheet, sheet_to_table, sort_sheet, summarize_sheet};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    fn sample_sheet() -> AppResult<Sheet> {
        let mut s = Sheet::new(vec!["item".to_owned(), "price".to_owned()], vec![]);
        s.set_input("A1", "pear")?;
        s.set_input("B1", "30")?;
        s.set_input("A2", "apple")?;
        s.set_input("B2", "10")?;
        s.set_input("A3", "banana")?;
        s.set_input("B3", "20")?;
        Ok(s)
    }

    #[test]
    fn sorts_numerically_ascending_and_descending() -> AppResult<()> {
        let mut sheet = sample_sheet()?;
        sort_sheet(&mut sheet, "price", true)?;
        let table = sheet_to_table(&sheet)?;
        assert_eq!(table.nrows(), 3);
        let summary = summarize_sheet(&sheet);
        assert_eq!(summary[1].min, Some(10.0));
        assert_eq!(summary[1].max, Some(30.0));
        assert_eq!(summary[1].sum, Some(60.0));

        sort_sheet(&mut sheet, "B", false)?;
        let top = summarize_sheet(&sheet);
        assert_eq!(top[1].sum, Some(60.0));
        Ok(())
    }

    #[test]
    fn filters_by_numeric_and_text_ops() -> AppResult<()> {
        let sheet = sample_sheet()?;
        let filtered = filter_sheet(&sheet, "price", FilterOp::Ge, "20")?;
        assert_eq!(filtered.nrows(), 2);
        let contains = filter_sheet(&sheet, "item", FilterOp::Contains, "an")?;
        assert_eq!(contains.nrows(), 1);
        Ok(())
    }
}
