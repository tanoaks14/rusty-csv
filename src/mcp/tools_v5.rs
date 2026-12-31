//! Extended MCP tools (`v1.0.0`/`v1.1.0`): `auto_eda`, `value_counts`,
//! `rolling_stats`, `braille_plot`, `ml_automl`.

use crate::analytics::column_numbers;
use crate::analytics_v1::{auto_eda, format_value_counts, rolling_stats, value_counts};
use crate::error::{AppError, AppResult};
use crate::mcp::McpState;
use crate::mcp::json::{extract_raw, extract_str};
use crate::mcp::tools::req_str;

/// Dispatch `v1.0.0`/`v1.1.0` MCP data-science tools; returns `None` if unhandled.
pub(crate) fn call_tool_v5(
    state: &mut McpState,
    name: &str,
    args: &str,
) -> Option<AppResult<String>> {
    match name {
        "auto_eda" => Some(auto_eda(&state.sheet)),
        "value_counts" => Some(tool_value_counts(state, args)),
        "rolling_stats" => Some(tool_rolling_stats(state, args)),
        "braille_plot" => Some(tool_braille_plot(state, args)),
        "ml_automl" => Some(tool_ml_automl(state, args)),
        other => crate::mcp::tools_v6::call_tool_v6(state, other, args),
    }
}

fn tool_braille_plot(state: &McpState, args: &str) -> AppResult<String> {
    let kind = req_str(args, "kind")?;
    let x_col = req_str(args, "x_col")?;
    match kind.to_ascii_lowercase().as_str() {
        "line" => crate::braille::render_braille_line(
            &format!("Line: {x_col}"),
            &column_numbers(&state.sheet, &x_col)?,
        ),
        "box" => crate::braille::render_braille_box(
            &format!("Box: {x_col}"),
            &column_numbers(&state.sheet, &x_col)?,
        ),
        "scatter" => {
            let y_col = req_str(args, "y_col")?;
            crate::braille::render_braille_scatter(
                &format!("Scatter: {y_col} vs {x_col}"),
                &column_numbers(&state.sheet, &x_col)?,
                &column_numbers(&state.sheet, &y_col)?,
            )
        }
        "bar" => {
            let (_, items) = value_counts(&state.sheet, &x_col, 12)?;
            let pairs: Vec<(String, f64)> = items
                .into_iter()
                .map(|i| {
                    (
                        i.value,
                        f64::from(u32::try_from(i.count).unwrap_or(u32::MAX)),
                    )
                })
                .collect();
            crate::braille::render_braille_bar(&format!("Bar: {x_col}"), &pairs)
        }
        other => Err(AppError::InvalidInput(format!(
            "unknown braille_plot kind '{other}' (use line, scatter, box, bar)"
        ))),
    }
}

fn tool_ml_automl(state: &McpState, args: &str) -> AppResult<String> {
    let target = req_str(args, "target_col")?;
    let feats_owned = extract_str(args, "feature_cols");
    let feats: Option<Vec<&str>> = feats_owned.as_deref().map(|s| {
        s.split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .collect()
    });
    let rep = crate::ml::automl::run_automl(&state.sheet, &target, feats.as_deref())?;
    Ok(crate::ml::automl::format_automl_report(&rep))
}

fn tool_value_counts(state: &McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let top = extract_raw(args, "top")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(20);
    let (total, items) = value_counts(&state.sheet, &col, top)?;
    Ok(format_value_counts(&col, total, &items))
}

fn tool_rolling_stats(state: &McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let window = extract_raw(args, "window")
        .and_then(|v| v.parse::<usize>().ok())
        .ok_or_else(|| AppError::InvalidInput("window must be an integer >= 2".into()))?;
    let op = extract_str(args, "op").unwrap_or_else(|| "mean".to_owned());
    let vals = column_numbers(&state.sheet, &col)?;
    let rep = rolling_stats(&vals, window, &op)?;
    Ok(format!(
        "Rolling {}({col}, w={}): count={} min={:.4} max={:.4} mean={:.4}\nhead={:?}\ntail={:?}",
        rep.op, rep.window, rep.count, rep.min, rep.max, rep.mean, rep.head, rep.tail
    ))
}
