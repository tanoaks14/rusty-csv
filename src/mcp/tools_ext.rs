//! Extended MCP tools: `pivot_multi`, `np_corr`, `ml_ols`, `ml_kmeans`,
//! `sparkline`, `svg_chart`, and `xlsx_chart`.

use std::fmt::Write as _;
use std::path::Path;

use crate::analytics::{column_numbers, sparkline};
use crate::chart::{ChartOptions, aggregate_chart_table, render_svg_bar_chart};
use crate::chart_types::{render_svg_line_chart, render_svg_pie_chart, render_svg_scatter_chart};
use crate::error::{AppError, AppResult};
use crate::grid::{GridView, render_grid};
use crate::mcp::McpState;
use crate::mcp::json::{extract_raw, extract_str};
use crate::mcp::tools::{req_str, resolve_export_path};
use crate::ml::kmeans::fit_kmeans_device;
use crate::ml::{fit_ridge, mae, r2_score, rmse};
use crate::num::ops::corr_matrix;
use crate::ops::sheet_to_table;
use crate::pivot::{parse_agg_list, pivot_sheet_multi};
use crate::storage::xlsx_chart::{XlsxChartKind, XlsxChartSpec, write_sheet_xlsx_chart};

/// Dispatch extended MCP tools; returns `None` if `name` is not handled here.
pub(crate) fn call_tool_ext(
    state: &mut McpState,
    name: &str,
    args: &str,
) -> Option<AppResult<String>> {
    match name {
        "pivot_multi" => Some(tool_pivot_multi(state, args)),
        "np_corr" => Some(tool_np_corr(state, args)),
        "ml_ols" => Some(tool_ml_ols(state, args)),
        "ml_kmeans" => Some(tool_ml_kmeans(state, args)),
        "sparkline" => Some(tool_sparkline(state, args)),
        "svg_chart" => Some(tool_svg_chart(state, args)),
        "xlsx_chart" => Some(tool_xlsx_chart(state, args)),
        other => crate::mcp::tools_v4::call_tool_v4(state, other, args),
    }
}

fn tool_pivot_multi(state: &McpState, args: &str) -> AppResult<String> {
    let groups_raw = req_str(args, "group_cols")?;
    let groups: Vec<&str> = groups_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if groups.is_empty() {
        return Err(AppError::InvalidInput(
            "group_cols must name at least one column".to_owned(),
        ));
    }
    let val_col = req_str(args, "val_col")?;
    let aggs_spec =
        extract_str(args, "aggs").unwrap_or_else(|| "sum,avg,min,max,count,median".to_owned());
    let metrics = parse_agg_list(&aggs_spec)?;
    let piv = pivot_sheet_multi(&state.sheet, &groups, &val_col, &metrics)?;
    Ok(render_grid(&piv, &GridView::default()))
}

fn tool_np_corr(state: &McpState, args: &str) -> AppResult<String> {
    let spec = req_str(args, "columns")?;
    let names: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        return Err(AppError::InvalidInput(
            "columns must name at least one numeric column".to_owned(),
        ));
    }
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| column_numbers(&state.sheet, c))
        .collect::<AppResult<_>>()?;
    let refs: Vec<&[f64]> = cols.iter().map(Vec::as_slice).collect();
    let mat = corr_matrix(&refs)?;
    let mut out = format!("Correlation Matrix ({})\n{:>12}", names.join(", "), "");
    for n in &names {
        let _ = write!(out, " {n:>10}");
    }
    out.push('\n');
    for (i, n) in names.iter().enumerate() {
        let _ = write!(out, "{n:>12}");
        for &v in &mat[i] {
            let _ = write!(out, " {v:>10.4}");
        }
        out.push('\n');
    }
    Ok(out)
}

fn build_features(
    state: &McpState,
    spec: &str,
) -> AppResult<(Vec<String>, Vec<f64>, usize, usize)> {
    let names: Vec<String> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if names.is_empty() {
        return Err(AppError::InvalidInput(
            "feature_cols must name at least one numeric column".to_owned(),
        ));
    }
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| column_numbers(&state.sheet, c))
        .collect::<AppResult<_>>()?;
    let rows = cols[0].len();
    if rows == 0 || cols.iter().any(|c| c.len() != rows) {
        return Err(AppError::InvalidInput(
            "feature columns must be non-empty and have equal numeric lengths".to_owned(),
        ));
    }
    let dims = cols.len();
    let mut x = Vec::with_capacity(rows * dims);
    for r in 0..rows {
        for col in &cols {
            x.push(col[r]);
        }
    }
    Ok((names, x, rows, dims))
}

fn tool_ml_ols(state: &McpState, args: &str) -> AppResult<String> {
    let (names, x, rows, dims) = build_features(state, &req_str(args, "feature_cols")?)?;
    let target_col = req_str(args, "target_col")?;
    let y = column_numbers(&state.sheet, &target_col)?;
    if y.len() != rows {
        return Err(AppError::InvalidInput(
            "target column numeric length must match feature columns".to_owned(),
        ));
    }
    let lambda = match extract_raw(args, "lambda") {
        Some(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or_else(|| {
                AppError::InvalidInput("lambda must be a non-negative finite number".to_owned())
            })?,
        None => 0.0,
    };
    let model = fit_ridge(&x, &y, rows, dims, lambda)?;
    let preds = model.predict(&x, rows, dims);
    let label = if lambda > 0.0 { "Ridge" } else { "OLS" };
    let mut out =
        format!("{label} Regression (target={target_col}, rows={rows}, lambda={lambda})\n");
    let _ = writeln!(out, "intercept = {:.6}", model.intercept);
    for (name, &w) in names.iter().zip(&model.weights) {
        let _ = writeln!(out, "weight[{name}] = {w:.6}");
    }
    let _ = writeln!(
        out,
        "R2 = {:.6} | RMSE = {:.6} | MAE = {:.6}",
        r2_score(&y, &preds)?,
        rmse(&y, &preds)?,
        mae(&y, &preds)?
    );
    Ok(out)
}

fn tool_ml_kmeans(state: &McpState, args: &str) -> AppResult<String> {
    let (names, x, rows, dims) = build_features(state, &req_str(args, "feature_cols")?)?;
    let k = extract_raw(args, "k")
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&k| k >= 1)
        .ok_or_else(|| AppError::InvalidInput("k must be an integer >= 1".to_owned()))?;
    let device = extract_str(args, "device").unwrap_or_else(|| "auto".to_owned());
    let use_gpu = match device.to_ascii_lowercase().as_str() {
        "cpu" => false,
        "gpu" => true,
        _ => rows.saturating_mul(k) >= 100_000,
    };
    let (model, backend) = fit_kmeans_device(&x, rows, dims, k, use_gpu)?;
    let mut out = format!(
        "K-Means (backend={backend}, k={}, features={}, inertia={:.4})\n",
        model.k,
        names.join(","),
        model.inertia
    );
    for ci in 0..model.k {
        let row = &model.centroids[ci * model.d..(ci + 1) * model.d];
        let _ = write!(out, "centroid[{ci}] =");
        for (name, &v) in names.iter().zip(row) {
            let _ = write!(out, " {name}={v:.4}");
        }
        out.push('\n');
    }
    Ok(out)
}

fn tool_sparkline(state: &McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let nums = column_numbers(&state.sheet, &col)?;
    Ok(format!("{col}: {}", sparkline(&nums)))
}

fn tool_svg_chart(state: &McpState, args: &str) -> AppResult<String> {
    let kind = req_str(args, "kind")?;
    let x_col = req_str(args, "x_col")?;
    let y_col = req_str(args, "y_col")?;
    let title = format!("{kind}: {y_col} vs {x_col}");
    let svg = match kind.to_ascii_lowercase().as_str() {
        "bar" | "line" | "pie" => {
            let table = sheet_to_table(&state.sheet)?;
            let series = aggregate_chart_table(&table, &x_col, &y_col, &ChartOptions::default())?;
            match kind.to_ascii_lowercase().as_str() {
                "bar" => render_svg_bar_chart(&series, &title, 680),
                "line" => render_svg_line_chart(&series, &title, 680),
                _ => render_svg_pie_chart(&series, &title, 600),
            }
        }
        "scatter" => render_svg_scatter_chart(
            &column_numbers(&state.sheet, &x_col)?,
            &column_numbers(&state.sheet, &y_col)?,
            &title,
            680,
        ),
        other => {
            return Err(AppError::InvalidInput(format!(
                "unknown svg_chart kind '{other}' (use bar, line, pie, scatter)"
            )));
        }
    };
    if let Some(raw_path) = extract_str(args, "path") {
        let resolved = resolve_export_path(&raw_path, state.base_dir.as_deref())?;
        std::fs::write(&resolved, &svg)?;
        return Ok(format!("Wrote SVG chart to {raw_path}"));
    }
    Ok(svg)
}

fn tool_xlsx_chart(state: &McpState, args: &str) -> AppResult<String> {
    let kind = match extract_str(args, "kind") {
        Some(raw) => XlsxChartKind::parse(&raw)?,
        None => XlsxChartKind::Col,
    };
    let cat_col = req_str(args, "cat_col")?;
    let val_col = req_str(args, "val_col")?;
    let raw_path = req_str(args, "path")?;
    let resolved = resolve_export_path(&raw_path, state.base_dir.as_deref())?;
    let sheet_name = Path::new(&raw_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Sheet1");
    let spec = XlsxChartSpec {
        sheet_name,
        cat_col: &cat_col,
        val_col: &val_col,
        kind,
    };
    write_sheet_xlsx_chart(&resolved, &state.sheet, &spec)?;
    Ok(format!(
        "Wrote XLSX {} chart ({val_col} by {cat_col}) to {raw_path}",
        kind.label()
    ))
}
