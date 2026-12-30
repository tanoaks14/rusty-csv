//! Formula error diagnostics and IQR anomaly proposals (offline, deterministic).

use crate::ai::{ProposedDiff, explain_formula};
use crate::domain::address::format_cell_ref;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::{eval_sheet_all, extract_precedents, format_value};
use crate::quality::profile_sheet;

/// Produce a human-readable diagnostic for a cell (formula explanation,
/// precedents, evaluated value, and root-cause hints when an error occurs).
pub fn diagnose_cell(sheet: &Sheet, col: usize, row: usize) -> String {
    let cell_ref = format_cell_ref(col, row);
    let matrix = eval_sheet_all(sheet);
    let val = matrix.get(row).and_then(|r| r.get(col));
    let val_str = val.map_or_else(String::new, format_value);
    match sheet.get(col, row) {
        Some(CellEntry::Formula(src)) => {
            let preds: Vec<String> = extract_precedents(src)
                .into_iter()
                .map(|(c, r)| format_cell_ref(c, r))
                .collect();
            let err_hint = match val {
                Some(Value::Error(e)) => format!(" | Error: {e:?} (wrap in IFERROR or check refs)"),
                _ => String::new(),
            };
            format!(
                "{cell_ref} = {val_str} | {} | Reads: [{}]{err_hint}",
                explain_formula(src),
                preds.join(", ")
            )
        }
        Some(CellEntry::Value(_)) => format!("{cell_ref} = {val_str} (literal value)"),
        Some(CellEntry::Empty) | None => format!("{cell_ref} (empty)"),
    }
}

/// Surface numeric IQR outliers across `sheet` as non-destructive [`ProposedDiff`]s.
pub fn detect_anomalies(sheet: &Sheet) -> Vec<ProposedDiff> {
    let profiles = profile_sheet(sheet);
    let matrix = eval_sheet_all(sheet);
    let mut out = Vec::new();
    for (col_idx, prof) in profiles.iter().enumerate() {
        for &row_idx in &prof.outlier_indices {
            let val = matrix
                .get(row_idx)
                .and_then(|r| r.get(col_idx))
                .map_or_else(String::new, format_value);
            out.push(ProposedDiff {
                cell_ref: format_cell_ref(col_idx, row_idx),
                before: val,
                after: "(review)".to_owned(),
                reason: format!("IQR outlier in column '{}'", prof.name),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{detect_anomalies, diagnose_cell};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn diagnoses_errors_and_flags_outliers() -> AppResult<()> {
        let mut s = Sheet::new(vec!["x".to_owned(), "bad".to_owned()], vec![]);
        for (i, v) in [10, 11, 12, 11, 10, 12, 999].iter().enumerate() {
            s.set_input(&format!("A{}", i + 1), &v.to_string())?;
        }
        s.set_input("B1", "=A1/0")?;
        let diag = diagnose_cell(&s, 1, 0);
        assert!(diag.contains("DivByZero"));
        assert!(diag.contains("A1"));
        let anomalies = detect_anomalies(&s);
        assert_eq!(anomalies.len(), 1);
        assert_eq!(anomalies[0].cell_ref, "A7");
        Ok(())
    }
}
