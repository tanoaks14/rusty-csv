//! Extended MCP tools (`v1.5.0`/`v1.6.0`): `solve_model`, `data_table`,
//! `xlsx_inspect_meta`, `xlsx_export_rich`.

use std::fmt::Write as _;

use crate::error::AppResult;
use crate::grid::{GridView, render_grid};
use crate::mcp::McpState;
use crate::mcp::json::extract_str;
use crate::mcp::tools::{req_str, resolve_export_path};
use crate::solver_multi::{
    SolverSpec, data_table_2d, parse_constraints, parse_objective, parse_sweep, solve_constrained,
};

/// Dispatch `v1.5.0+` MCP solver and data-table tools; returns `None` if unhandled.
pub(crate) fn call_tool_v7(
    state: &mut McpState,
    name: &str,
    args: &str,
) -> Option<AppResult<String>> {
    match name {
        "solve_model" => Some(tool_solve_model(state, args)),
        "data_table" => Some(tool_data_table(state, args)),
        "xlsx_inspect_meta" => Some(tool_xlsx_inspect_meta(state, args)),
        "xlsx_export_rich" => Some(tool_xlsx_export_rich(state, args)),
        "parquet_info" => Some(tool_parquet_info(state, args)),
        _ => None,
    }
}

fn tool_parquet_info(state: &McpState, args: &str) -> AppResult<String> {
    let raw = req_str(args, "path")?;
    let path = resolve_export_path(&raw, state.base_dir.as_deref())?;
    let info = crate::storage::parquet_read::inspect_parquet(&path)?;
    Ok(crate::storage::parquet_read::format_parquet_info(&info))
}

fn tool_xlsx_inspect_meta(state: &McpState, args: &str) -> AppResult<String> {
    let raw = req_str(args, "path")?;
    let path = resolve_export_path(&raw, state.base_dir.as_deref())?;
    let meta = crate::storage::xlsx_meta::read_xlsx_metadata(&path)?;
    Ok(crate::storage::xlsx_meta::format_xlsx_metadata(&meta))
}

fn tool_xlsx_export_rich(state: &McpState, args: &str) -> AppResult<String> {
    let raw = req_str(args, "path")?;
    let path = resolve_export_path(&raw, state.base_dir.as_deref())?;
    let mut named_ranges = crate::formula::NamedRanges::new();
    if let Some(nr_s) = extract_str(args, "named_ranges") {
        for part in nr_s.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            if let Some((k, v)) = part.split_once('=') {
                named_ranges.define(k.trim(), v.trim())?;
            }
        }
    }
    let merged_cells = extract_str(args, "merges")
        .map(|ms| {
            ms.split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|m| (0_usize, m.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    let comments = extract_str(args, "comments")
        .map(|cs| {
            cs.split(';')
                .map(str::trim)
                .filter_map(|part| {
                    let (cell, text) = part.split_once(':')?;
                    Some(crate::storage::xlsx_meta::CellComment {
                        sheet_idx: 0,
                        cell_ref: cell.trim().to_owned(),
                        author: "mcp".to_owned(),
                        text: text.trim().to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let meta = crate::storage::xlsx_meta::XlsxMetadata {
        named_ranges,
        merged_cells,
        comments,
        styles_xml: None,
    };
    let wb = crate::domain::workbook::Workbook::new("Sheet1".to_owned(), state.sheet.clone());
    crate::storage::xlsx_meta::write_workbook_xlsx_with_meta(&path, &wb, &meta)?;
    Ok(format!("Exported rich XLSX to {raw}"))
}

fn tool_solve_model(state: &McpState, args: &str) -> AppResult<String> {
    let obj_cell = req_str(args, "objective_cell")?;
    let goal = parse_objective(&req_str(args, "goal")?)?;
    let vars_raw = req_str(args, "var_cells")?;
    let var_cells: Vec<String> = vars_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let constraints = match extract_str(args, "constraints") {
        Some(raw) if !raw.trim().is_empty() => parse_constraints(&raw)?,
        _ => Vec::new(),
    };
    let res = solve_constrained(
        &state.sheet,
        &SolverSpec {
            objective_cell: obj_cell.clone(),
            objective: goal,
            var_cells,
            constraints,
            max_iters: 2_000,
        },
    )?;
    let mut out = format!(
        "Solver ({obj_cell}): objective={:.6} feasible={} max_violation={:.6} iterations={}\n",
        res.objective, res.feasible, res.max_violation, res.iterations
    );
    for (cell, val) in res.values {
        let _ = writeln!(out, "{cell} = {val:.6}");
    }
    Ok(out)
}

fn tool_data_table(state: &McpState, args: &str) -> AppResult<String> {
    let f_cell = req_str(args, "formula_cell")?;
    let r_cell = req_str(args, "row_cell")?;
    let r_vals = parse_sweep(&req_str(args, "row_values")?)?;
    let c_opt = match (
        extract_str(args, "col_cell"),
        extract_str(args, "col_values"),
    ) {
        (Some(cc), Some(cvs)) => Some((cc, parse_sweep(&cvs)?)),
        _ => None,
    };
    let col_spec = c_opt.as_ref().map(|(c, v)| (c.as_str(), v.as_slice()));
    let tbl = data_table_2d(&state.sheet, &f_cell, (&r_cell, &r_vals), col_spec)?;
    Ok(render_grid(&tbl, &GridView::default()))
}
