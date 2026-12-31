//! Extended sheet operations: multi-key stable sort.

use std::cmp::Ordering;
use std::fs;
use std::path::Path;

use crate::domain::formula::Value;
use crate::domain::sheet::Sheet;
use crate::error::AppResult;
use crate::formula::{eval_sheet_all, format_value};
use crate::ops::sheet_to_table;
use crate::storage::{csv, writer, xlsx};

/// Evaluate and write `sheet` as CSV, RCF, or native `.xlsx` (by extension).
pub fn save_sheet_any(sheet: &Sheet, path: &Path) -> AppResult<()> {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
    {
        return xlsx::write_sheet_xlsx(path, sheet, "Sheet1");
    }
    let table = sheet_to_table(sheet)?;
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("parquet"))
    {
        return crate::storage::parquet_write::write_parquet(path, &table);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rcf"))
    {
        writer::write_table(path, &table)
    } else {
        fs::write(path, csv::write_csv(&table)?)?;
        Ok(())
    }
}

/// Stably sort `sheet` in place by multiple `(column_selector, ascending)` keys
/// in priority order (Excel multi-level Sort).
pub fn multisort_sheet(sheet: &mut Sheet, keys: &[(&str, bool)]) -> AppResult<()> {
    let mut resolved = Vec::with_capacity(keys.len());
    for &(sel, asc) in keys {
        resolved.push((sheet.find_column(sel)?, asc));
    }
    let matrix = eval_sheet_all(sheet);
    let mut order: Vec<usize> = (0..sheet.nrows()).collect();
    order.sort_by(|&a, &b| {
        for &(col, asc) in &resolved {
            let ord = cmp_cells(&matrix[a][col], &matrix[b][col]);
            if ord != Ordering::Equal {
                return if asc { ord } else { ord.reverse() };
            }
        }
        Ordering::Equal
    });
    sheet.reorder_rows(&order)
}

fn cmp_cells(a: &Value, b: &Value) -> Ordering {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) | (Value::Date(x), Value::Date(y)) => x.total_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => format_value(a)
            .to_lowercase()
            .cmp(&format_value(b).to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::multisort_sheet;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::{eval_sheet_all, format_value};

    #[test]
    fn sorts_by_region_asc_then_qty_desc() -> AppResult<()> {
        let mut s = Sheet::new(vec!["region".to_owned(), "qty".to_owned()], vec![]);
        s.set_input("A1", "South")?;
        s.set_input("B1", "5")?;
        s.set_input("A2", "North")?;
        s.set_input("B2", "10")?;
        s.set_input("A3", "North")?;
        s.set_input("B3", "30")?;
        multisort_sheet(&mut s, &[("region", true), ("qty", false)])?;
        let m = eval_sheet_all(&s);
        assert_eq!(format_value(&m[0][0]), "North");
        assert_eq!(format_value(&m[0][1]), "30");
        assert_eq!(format_value(&m[1][1]), "10");
        assert_eq!(format_value(&m[2][0]), "South");
        Ok(())
    }
}
