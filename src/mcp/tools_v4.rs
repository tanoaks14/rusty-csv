//! Extended MCP tools (`v0.8.0`/`v0.9.0`): `sql_query`, `anomaly_detect`,
//! `ts_forecast`, `ml_pca`, `insert_row`, `delete_row`.

use std::fmt::Write as _;

use crate::analytics::column_numbers;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::grid::{GridView, render_grid};
use crate::mcp::McpState;
use crate::mcp::json::{extract_raw, extract_str};
use crate::mcp::tools::req_str;
use crate::ml::timeseries::{detect_anomalies_mad, fit_pca, holt_linear_forecast};

/// Dispatch `v0.8.0`/`v0.9.0` MCP tools; returns `None` if `name` is not handled here.
pub(crate) fn call_tool_v4(
    state: &mut McpState,
    name: &str,
    args: &str,
) -> Option<AppResult<String>> {
    match name {
        "sql_query" => Some(tool_sql_query(state, args)),
        "anomaly_detect" => Some(tool_anomaly_detect(state, args)),
        "ts_forecast" => Some(tool_ts_forecast(state, args)),
        "ml_pca" => Some(tool_ml_pca(state, args)),
        "insert_row" => Some(tool_insert_row(state, args)),
        "delete_row" => Some(tool_delete_row(state, args)),
        other => crate::mcp::tools_v5::call_tool_v5(state, other, args),
    }
}

fn tool_sql_query(state: &McpState, args: &str) -> AppResult<String> {
    let query = req_str(args, "query")?;
    let res = crate::sql::query_sheet_in_dir(&state.sheet, &query, state.base_dir.as_deref())?;
    Ok(render_grid(&res, &GridView::default()))
}

fn opt_f64(args: &str, key: &str, default: f64) -> AppResult<f64> {
    match extract_raw(args, key) {
        Some(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| AppError::InvalidInput(format!("{key} must be a finite number"))),
        None => Ok(default),
    }
}

fn opt_usize(args: &str, key: &str, default: usize) -> AppResult<usize> {
    match extract_raw(args, key) {
        Some(raw) => raw
            .parse::<usize>()
            .map_err(|_| AppError::InvalidInput(format!("{key} must be a positive integer"))),
        None => Ok(default),
    }
}

fn tool_anomaly_detect(state: &McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let threshold = opt_f64(args, "threshold", 3.5)?;
    let top = opt_usize(args, "top", 10)?;
    let vals = column_numbers(&state.sheet, &col)?;
    let rep = detect_anomalies_mad(&vals, threshold)?;
    let mut out = format!(
        "MAD Anomaly Detection ({col}): median={:.4}, MAD={:.4}, threshold={:.2}, outliers={}\n",
        rep.median,
        rep.mad,
        rep.threshold,
        rep.outliers.len()
    );
    for (row, val, score) in rep.outliers.iter().take(top) {
        let _ = writeln!(out, "row={} value={val:.4} mod_z={score:.3}", row + 1);
    }
    Ok(out)
}

fn tool_ts_forecast(state: &McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let steps = opt_usize(args, "steps", 5)?;
    let alpha = opt_f64(args, "alpha", 0.3)?;
    let beta = opt_f64(args, "beta", 0.1)?;
    let vals = column_numbers(&state.sheet, &col)?;
    let rep = holt_linear_forecast(&vals, steps, alpha, beta)?;
    let mut out = format!(
        "Holt Linear Forecast ({col}): last={:.4}, trend={:.4}, RMSE={:.4}\n",
        rep.fitted_last, rep.trend, rep.rmse
    );
    for (i, pred) in rep.forecast.iter().enumerate() {
        let _ = writeln!(out, "t+{} = {pred:.4}", i + 1);
    }
    Ok(out)
}

fn tool_ml_pca(state: &McpState, args: &str) -> AppResult<String> {
    let spec = req_str(args, "feature_cols")?;
    let k = opt_usize(args, "components", 2)?;
    let names: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| column_numbers(&state.sheet, c))
        .collect::<AppResult<_>>()?;
    let rows = cols.first().map_or(0, Vec::len);
    if names.is_empty() || rows == 0 || cols.iter().any(|c| c.len() != rows) {
        return Err(AppError::InvalidInput(
            "feature_cols must be non-empty numeric columns of equal length".into(),
        ));
    }
    let dims = cols.len();
    let mut x = Vec::with_capacity(rows * dims);
    for r in 0..rows {
        for c in &cols {
            x.push(c[r]);
        }
    }
    let rep = fit_pca(&x, rows, dims, k)?;
    let mut out = format!(
        "PCA ({}, rows={rows}, components={})\n",
        names.join(","),
        rep.components.len()
    );
    for (i, (var, ratio)) in rep
        .explained_variance
        .iter()
        .zip(&rep.explained_ratio)
        .enumerate()
    {
        let _ = writeln!(
            out,
            "PC{}: variance={var:.4} ({:.2}%)",
            i + 1,
            ratio * 100.0
        );
    }
    Ok(out)
}

fn parse_pos(raw: &str, nrows: usize) -> AppResult<usize> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "top" => Ok(0),
        "mid" | "middle" => Ok(nrows / 2),
        "bottom" | "end" => Ok(nrows),
        other => other
            .parse::<usize>()
            .ok()
            .filter(|&n| n >= 1)
            .map(|n| (n - 1).min(nrows))
            .ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "invalid position '{other}' (use top, mid, bottom, or 1-based row)"
                ))
            }),
    }
}

fn tool_insert_row(state: &mut McpState, args: &str) -> AppResult<String> {
    let pos_raw = extract_str(args, "position").unwrap_or_else(|| "top".to_owned());
    let idx = parse_pos(&pos_raw, state.sheet.nrows())?;
    let row_cells = if let Some(src_raw) = extract_raw(args, "copy_from_row") {
        let src_1 = src_raw
            .parse::<usize>()
            .ok()
            .filter(|&n| n >= 1 && n <= state.sheet.nrows())
            .ok_or_else(|| AppError::InvalidInput("copy_from_row out of range".into()))?;
        state.sheet.rows()[src_1 - 1].clone()
    } else if let Some(vals_raw) = extract_str(args, "values") {
        vals_raw.split(',').map(Sheet::parse_input).collect()
    } else {
        vec![CellEntry::Empty; state.sheet.ncols()]
    };
    let inserted = state.sheet.insert_row(idx, row_cells)?;
    Ok(format!(
        "Inserted row {} (total rows: {})",
        inserted + 1,
        state.sheet.nrows()
    ))
}

fn tool_delete_row(state: &mut McpState, args: &str) -> AppResult<String> {
    let nrows = state.sheet.nrows();
    if nrows == 0 {
        return Err(AppError::InvalidInput("sheet has no rows to delete".into()));
    }
    let pos_raw = req_str(args, "position")?;
    let idx = parse_pos(&pos_raw, nrows - 1)?;
    state.sheet.delete_row(idx)?;
    Ok(format!(
        "Deleted row {} (total rows: {})",
        idx + 1,
        state.sheet.nrows()
    ))
}
