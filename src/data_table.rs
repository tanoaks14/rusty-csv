//! 1D and 2D What-If sensitivity Data Tables over Excel formulas.

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet, parse_coords};
use crate::error::{AppError, AppResult};
use crate::formula::SheetResolver;

/// Parse a value sweep (`"10,20,30"` or `"10:50:10"`), capped at 200 points.
pub fn parse_sweep(raw: &str) -> AppResult<Vec<f64>> {
    let trimmed = raw.trim();
    if trimmed.contains(':') {
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() != 3 {
            return Err(AppError::InvalidInput(
                "range sweep must use start:end:step".to_owned(),
            ));
        }
        let start = parse_finite(parts[0], "sweep start")?;
        let end = parse_finite(parts[1], "sweep end")?;
        let step = parse_finite(parts[2], "sweep step")?;
        if step <= 0.0 || end < start {
            return Err(AppError::InvalidInput(
                "range sweep requires step > 0 and end >= start".to_owned(),
            ));
        }
        let mut out = Vec::new();
        let mut cur = start;
        while cur <= end + step * 1e-9 && out.len() < 200 {
            out.push(cur);
            cur += step;
        }
        return Ok(out);
    }
    let mut out = Vec::new();
    for tok in trimmed.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if out.len() >= 200 {
            break;
        }
        out.push(parse_finite(tok, "sweep value")?);
    }
    if out.is_empty() {
        return Err(AppError::InvalidInput("sweep values are empty".to_owned()));
    }
    Ok(out)
}

/// Build a 1D or 2D sensitivity Data Table evaluating `formula_cell`.
pub fn data_table_2d(
    sheet: &Sheet,
    formula_cell: &str,
    row_spec: (&str, &[f64]),
    col_spec: Option<(&str, &[f64])>,
) -> AppResult<Sheet> {
    let (f_col, f_row) = parse_coords(formula_cell)?;
    let (r_col, r_row) = parse_coords(row_spec.0)?;
    let c_parsed = col_spec
        .map(|(ref_s, vals)| Ok::<_, AppError>((parse_coords(ref_s)?, vals)))
        .transpose()?;
    let mut work = sheet.clone();
    let mut headers = vec![format!("{} \\ {}", row_spec.0, formula_cell)];
    if let Some((_, c_vals)) = &c_parsed {
        for &cv in *c_vals {
            headers.push(format!("{cv:.4}"));
        }
    } else {
        headers.push(formula_cell.to_owned());
    }
    let mut rows = Vec::with_capacity(row_spec.1.len());
    for &rv in row_spec.1 {
        work.set_cell(r_col, r_row, CellEntry::Value(Value::Number(rv)));
        let mut out_row = vec![CellEntry::Value(Value::Number(rv))];
        if let Some(((cc, cr), c_vals)) = &c_parsed {
            for &cv in *c_vals {
                work.set_cell(*cc, *cr, CellEntry::Value(Value::Number(cv)));
                out_row.push(CellEntry::Value(Value::Number(eval_num(
                    &work, f_col, f_row,
                )?)));
            }
        } else {
            out_row.push(CellEntry::Value(Value::Number(eval_num(
                &work, f_col, f_row,
            )?)));
        }
        rows.push(out_row);
    }
    Ok(Sheet::new(headers, rows))
}

fn eval_num(sheet: &Sheet, col: usize, row: usize) -> AppResult<f64> {
    match SheetResolver::new(sheet).eval_coords(col, row) {
        Some(Value::Number(n) | Value::Date(n)) if n.is_finite() => Ok(n),
        other => Err(AppError::InvalidInput(format!(
            "data table cell evaluated to non-numeric {other:?}"
        ))),
    }
}

fn parse_finite(raw: &str, label: &str) -> AppResult<f64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| AppError::InvalidInput(format!("invalid {label} '{raw}'")))
}

#[cfg(test)]
mod tests {
    use super::{data_table_2d, parse_sweep};
    use crate::domain::formula::Value;
    use crate::domain::sheet::{CellEntry, Sheet};
    use crate::error::AppResult;

    #[test]
    fn builds_2d_data_table() -> AppResult<()> {
        let mut s = Sheet::new(vec!["a".into(), "b".into(), "p".into()], vec![]);
        s.set_input("A1", "2")?;
        s.set_input("B1", "3")?;
        s.set_input("C1", "=A1*B1")?;
        let rvals = parse_sweep("1,2,3")?;
        let cvals = parse_sweep("10:30:10")?;
        let tbl = data_table_2d(&s, "C1", ("A1", &rvals), Some(("B1", &cvals)))?;
        assert_eq!(tbl.nrows(), 3);
        assert_eq!(tbl.ncols(), 4);
        assert_eq!(tbl.get(3, 2), Some(&CellEntry::Value(Value::Number(90.0))));
        Ok(())
    }
}
