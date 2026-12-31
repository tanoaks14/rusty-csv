//! Extended MCP tools (`v1.3.0`/`v1.4.0`): `fuzzy_dedup`, `fuzzy_join`,
//! `sheet_diff`, `paged_read`.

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
        "paged_read" => Some(tool_paged_read(state, args)),
        other => crate::mcp::tools_v7::call_tool_v7(state, other, args),
    }
}

fn tool_paged_read(state: &McpState, args: &str) -> AppResult<String> {
    let raw_path = req_str(args, "path")?;
    let path = resolve_export_path(&raw_path, state.base_dir.as_deref())?;
    let offset = extract_raw(args, "offset")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let limit = extract_raw(args, "limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(25)
        .min(200);
    let idx = crate::storage::paged_csv::PagedCsvIndex::build_index(&path)?;
    let sheet = idx.page_to_sheet(offset, limit)?;
    let end = offset.saturating_add(sheet.nrows());
    Ok(format!(
        "Paged CSV: rows {offset}..{end} of {} ({} checkpoints)\n{}",
        idx.total_rows,
        idx.checkpoints.len(),
        render_grid(&sheet, &GridView::default())
    ))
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
