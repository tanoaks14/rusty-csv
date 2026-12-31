//! Extended MCP tools (`v1.3.0`): `fuzzy_dedup`, `fuzzy_join`, `sheet_diff`.

use crate::diff::{diff_sheets, format_diff};
use crate::error::{AppError, AppResult};
use crate::fuzzy::{
    FuzzyJoinOpts, format_fuzzy_dedup_report, fuzzy_dedup_sheet, fuzzy_join_sheets,
};
use crate::grid::{GridView, render_grid};
use crate::mcp::McpState;
use crate::mcp::json::extract_raw;
use crate::mcp::tools::{req_str, resolve_export_path};
use crate::ops::load_sheet;

/// Dispatch `v1.3.0` MCP fuzzy/diff tools; returns `None` if unhandled.
pub(crate) fn call_tool_v6(
    state: &mut McpState,
    name: &str,
    args: &str,
) -> Option<AppResult<String>> {
    match name {
        "fuzzy_dedup" => Some(tool_fuzzy_dedup(state, args)),
        "fuzzy_join" => Some(tool_fuzzy_join(state, args)),
        "sheet_diff" => Some(tool_sheet_diff(state, args)),
        _ => None,
    }
}

fn tool_fuzzy_dedup(state: &McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let threshold = opt_threshold(args, 0.85)?;
    let (deduped, dups) = fuzzy_dedup_sheet(&state.sheet, &col, threshold)?;
    Ok(format_fuzzy_dedup_report(&col, deduped.nrows(), &dups))
}

fn tool_fuzzy_join(state: &McpState, args: &str) -> AppResult<String> {
    let right_raw = req_str(args, "right_path")?;
    let right_path = resolve_export_path(&right_raw, state.base_dir.as_deref())?;
    let left_col = req_str(args, "left_col")?;
    let right_col = req_str(args, "right_col")?;
    let threshold = opt_threshold(args, 0.82)?;
    let right = load_sheet(&right_path)?;
    let joined = fuzzy_join_sheets(
        &state.sheet,
        &right,
        &FuzzyJoinOpts {
            left_col: &left_col,
            right_col: &right_col,
            threshold,
        },
    )?;
    Ok(render_grid(&joined, &GridView::default()))
}

fn tool_sheet_diff(state: &McpState, args: &str) -> AppResult<String> {
    let other_raw = req_str(args, "other_path")?;
    let other_path = resolve_export_path(&other_raw, state.base_dir.as_deref())?;
    let other = load_sheet(&other_path)?;
    Ok(format_diff(&diff_sheets(&other, &state.sheet)))
}

fn opt_threshold(args: &str, default: f64) -> AppResult<f64> {
    match extract_raw(args, "threshold") {
        Some(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0 && *v <= 1.0)
            .ok_or_else(|| {
                AppError::InvalidInput("threshold must be a finite number in (0.0, 1.0]".into())
            }),
        None => Ok(default),
    }
}
