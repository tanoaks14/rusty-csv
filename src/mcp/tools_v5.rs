//! Extended MCP tools (`v1.0.0`): `auto_eda`, `value_counts`, `rolling_stats`.

use crate::analytics::column_numbers;
use crate::analytics_v1::{auto_eda, format_value_counts, rolling_stats, value_counts};
use crate::error::{AppError, AppResult};
use crate::mcp::McpState;
use crate::mcp::json::{extract_raw, extract_str};
use crate::mcp::tools::req_str;

/// Dispatch `v1.0.0` MCP data-science tools; returns `None` if unhandled.
pub(crate) fn call_tool_v5(
    state: &mut McpState,
    name: &str,
    args: &str,
) -> Option<AppResult<String>> {
    match name {
        "auto_eda" => Some(auto_eda(&state.sheet)),
        "value_counts" => Some(tool_value_counts(state, args)),
        "rolling_stats" => Some(tool_rolling_stats(state, args)),
        _ => None,
    }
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
