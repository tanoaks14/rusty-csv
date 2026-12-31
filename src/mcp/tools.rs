//! MCP tool registry and execution handlers (42 agent-ready spreadsheet tools).

use std::fmt::Write as _;
use std::path::Path;

use crate::ai::{detect_anomalies, diagnose_cell, suggest_cleaning};
use crate::analytics::{pivot_sum, sheet_to_json, sheet_to_tsv};
use crate::analytics_ext::export_html;
use crate::domain::sheet::parse_coords;
use crate::error::{AppError, AppResult};
use crate::formula::{SheetResolver, eval_sheet_formula, format_value};
use crate::grid::{GridView, render_grid};
use crate::mcp::McpState;
use crate::mcp::json::{extract_raw, extract_str};
use crate::ops::{
    FilterOp, filter_sheet, format_summary, save_sheet, sheet_to_table, sort_sheet, summarize_sheet,
};
use crate::pivot::PivotAgg;
use crate::pivot_crosstab::pivot_crosstab_table;
use crate::quality::{format_profile, profile_sheet};
use crate::recipe::fill_down;
use crate::solver::goal_seek;

/// Static JSON list of all 42 MCP tool descriptors returned by `tools/list`.
pub(crate) fn tools_list_json() -> &'static str {
    r#"{"tools":[
{"name":"sheet_info","description":"Return sheet dimensions, headers, types, and numeric summary stats.","inputSchema":{"type":"object","properties":{}}},
{"name":"read_range","description":"Read a viewport window of evaluated rows as an aligned grid.","inputSchema":{"type":"object","properties":{"offset":{"type":"integer"},"limit":{"type":"integer"}}}},
{"name":"set_cell","description":"Set a cell value or =formula and recalculate.","inputSchema":{"type":"object","properties":{"cell":{"type":"string"},"value":{"type":"string"}},"required":["cell","value"]}},
{"name":"eval_formula","description":"Evaluate any Excel formula (485 functions + Table[Col] refs) against the sheet without mutating it.","inputSchema":{"type":"object","properties":{"formula":{"type":"string"}},"required":["formula"]}},
{"name":"list_functions","description":"List all supported Excel worksheet function names.","inputSchema":{"type":"object","properties":{}}},
{"name":"fill_down","description":"Fill a cell formula/value down count rows with relative A1 ref shifting ($A$1 locked).","inputSchema":{"type":"object","properties":{"start_cell":{"type":"string"},"count":{"type":"integer"}},"required":["start_cell","count"]}},
{"name":"sort_sheet","description":"Sort sheet rows by column name or A1 letter.","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"direction":{"type":"string"}},"required":["column"]}},
{"name":"filter_rows","description":"Return a non-destructive preview of rows matching column <op> value.","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"op":{"type":"string"},"value":{"type":"string"}},"required":["column","op","value"]}},
{"name":"pivot_table","description":"Group rows by group_col and sum/count val_col.","inputSchema":{"type":"object","properties":{"group_col":{"type":"string"},"val_col":{"type":"string"}},"required":["group_col","val_col"]}},
{"name":"pivot_multi","description":"Multi-key pivot table supporting sum, avg, min, max, count, and median.","inputSchema":{"type":"object","properties":{"group_cols":{"type":"string"},"val_col":{"type":"string"},"aggs":{"type":"string"}},"required":["group_cols","val_col"]}},
{"name":"crosstab","description":"Build a 2D cross-tab pivot (row_col x col_col) aggregating val_col with grand totals.","inputSchema":{"type":"object","properties":{"row_col":{"type":"string"},"col_col":{"type":"string"},"val_col":{"type":"string"},"agg":{"type":"string"}},"required":["row_col","col_col","val_col"]}},
{"name":"np_corr","description":"Compute the Pearson correlation matrix across numeric columns.","inputSchema":{"type":"object","properties":{"columns":{"type":"string"}},"required":["columns"]}},
{"name":"ml_ols","description":"Fit OLS or Ridge linear regression and report weights, intercept, R2, RMSE, and MAE.","inputSchema":{"type":"object","properties":{"feature_cols":{"type":"string"},"target_col":{"type":"string"},"lambda":{"type":"number"}},"required":["feature_cols","target_col"]}},
{"name":"ml_kmeans","description":"Run K-Means clustering (auto, cpu, or Vulkan/WGSL gpu) and return inertia and centroids.","inputSchema":{"type":"object","properties":{"feature_cols":{"type":"string"},"k":{"type":"integer"},"device":{"type":"string"}},"required":["feature_cols","k"]}},
{"name":"sparkline","description":"Render a downsampled Unicode sparkline for a numeric column.","inputSchema":{"type":"object","properties":{"column":{"type":"string"}},"required":["column"]}},
{"name":"svg_chart","description":"Render a bar, line, pie, or scatter SVG chart (inline or saved safely to path).","inputSchema":{"type":"object","properties":{"kind":{"type":"string"},"x_col":{"type":"string"},"y_col":{"type":"string"},"path":{"type":"string"}},"required":["kind","x_col","y_col"]}},
{"name":"xlsx_chart","description":"Export .xlsx with an embedded OOXML DrawingML chart (col, bar, line, or pie).","inputSchema":{"type":"object","properties":{"kind":{"type":"string"},"cat_col":{"type":"string"},"val_col":{"type":"string"},"path":{"type":"string"}},"required":["cat_col","val_col","path"]}},
{"name":"data_quality","description":"Report empty cells, duplicates, type drift, and IQR outliers.","inputSchema":{"type":"object","properties":{}}},
{"name":"ai_clean_suggestions","description":"Propose non-destructive cleaning and anomaly diffs (never auto-applied).","inputSchema":{"type":"object","properties":{}}},
{"name":"diagnose_cell","description":"Explain a cell formula, list precedents, and diagnose errors.","inputSchema":{"type":"object","properties":{"cell":{"type":"string"}},"required":["cell"]}},
{"name":"goal_seek","description":"Back-solve input_cell so formula_cell equals target.","inputSchema":{"type":"object","properties":{"input_cell":{"type":"string"},"formula_cell":{"type":"string"},"target":{"type":"number"}},"required":["input_cell","formula_cell","target"]}},
{"name":"sql_query","description":"Run a SQL query (SELECT/WHERE/GROUP BY/ORDER BY/LIMIT) directly over the sheet.","inputSchema":{"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}},
{"name":"anomaly_detect","description":"Detect numeric anomalies using modified z-score (MAD).","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"threshold":{"type":"number"},"top":{"type":"integer"}},"required":["column"]}},
{"name":"ts_forecast","description":"Forecast future values with Holt linear double exponential smoothing.","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"steps":{"type":"integer"},"alpha":{"type":"number"},"beta":{"type":"number"}},"required":["column"]}},
{"name":"ml_pca","description":"Run standardized PCA dimensionality reduction and report explained variance.","inputSchema":{"type":"object","properties":{"feature_cols":{"type":"string"},"components":{"type":"integer"}},"required":["feature_cols"]}},
{"name":"insert_row","description":"Insert a blank, value-filled, or copied row at top, mid, bottom, or a 1-based row index.","inputSchema":{"type":"object","properties":{"position":{"type":"string"},"values":{"type":"string"},"copy_from_row":{"type":"integer"}}}},
{"name":"delete_row","description":"Delete the row at top, mid, bottom, or a 1-based row index.","inputSchema":{"type":"object","properties":{"position":{"type":"string"}},"required":["position"]}},
{"name":"auto_eda","description":"Generate a one-shot exploratory data analysis report (types, missing%, quantiles, MAD outliers, correlations).","inputSchema":{"type":"object","properties":{}}},
{"name":"value_counts","description":"Compute sorted distinct value frequencies with percentages, cumulative %, and Unicode bars.","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"top":{"type":"integer"}},"required":["column"]}},
{"name":"rolling_stats","description":"Compute O(N) sliding-window mean, sum, std, min, max, or zscore over a numeric column.","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"window":{"type":"integer"},"op":{"type":"string"}},"required":["column","window"]}},
{"name":"braille_plot","description":"Render a high-resolution Unicode Braille chart (line, scatter+OLS, box, or bar).","inputSchema":{"type":"object","properties":{"kind":{"type":"string"},"x_col":{"type":"string"},"y_col":{"type":"string"}},"required":["kind","x_col"]}},
{"name":"ml_automl","description":"Run an 80/20 AutoML regression leaderboard comparing OLS, Ridge, and histogram-binned GBDT with feature importances.","inputSchema":{"type":"object","properties":{"target_col":{"type":"string"},"feature_cols":{"type":"string"}},"required":["target_col"]}},
{"name":"fuzzy_dedup","description":"Detect and report near-duplicate rows using bucketed Jaro-Winkler similarity.","inputSchema":{"type":"object","properties":{"column":{"type":"string"},"threshold":{"type":"number"}},"required":["column"]}},
{"name":"fuzzy_join","description":"Left fuzzy join the active sheet with another CSV/RCF inside base_dir using Jaro-Winkler matching.","inputSchema":{"type":"object","properties":{"right_path":{"type":"string"},"left_col":{"type":"string"},"right_col":{"type":"string"},"threshold":{"type":"number"}},"required":["right_path","left_col","right_col"]}},
{"name":"sheet_diff","description":"Compare the active sheet against another CSV/RCF inside base_dir and report cell diffs.","inputSchema":{"type":"object","properties":{"other_path":{"type":"string"}},"required":["other_path"]}},
{"name":"paged_read","description":"Stream a bounded row window from a huge CSV inside base_dir using a sparse byte-offset checkpoint index.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"offset":{"type":"integer"},"limit":{"type":"integer"}},"required":["path"]}},
{"name":"solve_model","description":"Multi-variable constrained Solver (max, min, or val:N) over Excel formulas with semicolon-separated constraints.","inputSchema":{"type":"object","properties":{"objective_cell":{"type":"string"},"goal":{"type":"string"},"var_cells":{"type":"string"},"constraints":{"type":"string"}},"required":["objective_cell","goal","var_cells"]}},
{"name":"data_table","description":"Build a 1D or 2D What-If sensitivity Data Table evaluating formula_cell over row/col sweeps.","inputSchema":{"type":"object","properties":{"formula_cell":{"type":"string"},"row_cell":{"type":"string"},"row_values":{"type":"string"},"col_cell":{"type":"string"},"col_values":{"type":"string"}},"required":["formula_cell","row_cell","row_values"]}},
{"name":"xlsx_inspect_meta","description":"Inspect named ranges, merged cells, cell comments, and style size in an .xlsx file inside base_dir.","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}},
{"name":"xlsx_export_rich","description":"Export the active sheet to .xlsx inside base_dir with named ranges, merged cells, and cell comments.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"named_ranges":{"type":"string"},"merges":{"type":"string"},"comments":{"type":"string"}},"required":["path"]}},
{"name":"parquet_info","description":"Inspect Apache Parquet schema, row count, row groups, codec, and file size inside base_dir.","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}},
{"name":"export_sheet","description":"Save evaluated sheet as .csv, .rcf, .xlsx, .parquet, .json, .tsv, or .html.","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}}
]}"#
}

/// Execute the named MCP tool using JSON `args` and return plain-text output.
pub(crate) fn call_tool(state: &mut McpState, name: &str, args: &str) -> AppResult<String> {
    match name {
        "sheet_info" => Ok(format_summary(
            &summarize_sheet(&state.sheet),
            state.sheet.nrows(),
        )),
        "read_range" => Ok(tool_read_range(state, args)),
        "set_cell" => tool_set_cell(state, args),
        "eval_formula" => {
            let f = req_str(args, "formula")?;
            Ok(format_value(&eval_sheet_formula(&state.sheet, &f)?))
        }
        "list_functions" => Ok(crate::formula::FUNCTION_NAMES.join(", ")),
        "crosstab" => tool_crosstab(state, args),
        "fill_down" => tool_fill_down(state, args),
        "sort_sheet" => tool_sort(state, args),
        "filter_rows" => tool_filter(state, args),
        "pivot_table" => {
            let p = pivot_sum(
                &state.sheet,
                &req_str(args, "group_col")?,
                &req_str(args, "val_col")?,
            )?;
            Ok(render_grid(&p, &GridView::default()))
        }
        "data_quality" => Ok(format_profile(
            &profile_sheet(&state.sheet),
            state.sheet.nrows(),
        )),
        "ai_clean_suggestions" => Ok(tool_clean(state)),
        "diagnose_cell" => {
            let (col, row) = parse_coords(&req_str(args, "cell")?)?;
            Ok(diagnose_cell(&state.sheet, col, row))
        }
        "goal_seek" => tool_goal_seek(state, args),
        "export_sheet" => tool_export(state, &req_str(args, "path")?),
        other => crate::mcp::tools_ext::call_tool_ext(state, other, args).unwrap_or_else(|| {
            Err(AppError::InvalidInput(format!(
                "unknown MCP tool '{other}'"
            )))
        }),
    }
}

fn tool_crosstab(state: &McpState, args: &str) -> AppResult<String> {
    let table = sheet_to_table(&state.sheet)?;
    let agg = extract_str(args, "agg").map_or(Ok(PivotAgg::Sum), |s| PivotAgg::parse(&s))?;
    let ct = pivot_crosstab_table(
        &table,
        &req_str(args, "row_col")?,
        &req_str(args, "col_col")?,
        &req_str(args, "val_col")?,
        agg,
    )?;
    Ok(render_grid(&ct, &GridView::default()))
}

fn tool_read_range(state: &McpState, args: &str) -> String {
    let offset = extract_raw(args, "offset")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let limit = extract_raw(args, "limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(25);
    let view = GridView {
        row_offset: offset,
        row_limit: limit.min(200),
        col_offset: 0,
        col_limit: 20,
    };
    render_grid(&state.sheet, &view)
}

fn tool_set_cell(state: &mut McpState, args: &str) -> AppResult<String> {
    let cell = req_str(args, "cell")?;
    let val = req_str(args, "value")?;
    let (col, row) = state.sheet.set_input(&cell, &val)?;
    let rendered = SheetResolver::new(&state.sheet)
        .eval_coords(col, row)
        .map_or_else(String::new, |v| format_value(&v));
    Ok(format!("Updated {cell} = {rendered}"))
}

fn tool_fill_down(state: &mut McpState, args: &str) -> AppResult<String> {
    let start = req_str(args, "start_cell")?;
    let count = extract_raw(args, "count")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1);
    let filled = fill_down(&mut state.sheet, &start, count)?;
    Ok(format!("Filled {filled} row(s) down from {start}"))
}

fn tool_sort(state: &mut McpState, args: &str) -> AppResult<String> {
    let col = req_str(args, "column")?;
    let asc = extract_str(args, "direction").is_none_or(|d| !d.eq_ignore_ascii_case("desc"));
    sort_sheet(&mut state.sheet, &col, asc)?;
    Ok(format!("Sorted by '{col}'"))
}

fn tool_filter(state: &McpState, args: &str) -> AppResult<String> {
    let op = FilterOp::parse(&req_str(args, "op")?)?;
    let filtered = filter_sheet(
        &state.sheet,
        &req_str(args, "column")?,
        op,
        &req_str(args, "value")?,
    )?;
    Ok(render_grid(&filtered, &GridView::default()))
}

fn tool_clean(state: &McpState) -> String {
    let mut diffs = suggest_cleaning(&state.sheet);
    diffs.extend(detect_anomalies(&state.sheet));
    if diffs.is_empty() {
        return "No cleaning or outlier issues found.".to_owned();
    }
    let mut out = String::new();
    for d in diffs {
        let _ = writeln!(
            out,
            "{}: '{}' -> '{}' ({})",
            d.cell_ref, d.before, d.after, d.reason
        );
    }
    out
}

fn tool_goal_seek(state: &McpState, args: &str) -> AppResult<String> {
    let target = extract_raw(args, "target")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .ok_or_else(|| AppError::InvalidInput("target must be a finite number".to_owned()))?;
    let res = goal_seek(
        &state.sheet,
        &req_str(args, "input_cell")?,
        &req_str(args, "formula_cell")?,
        target,
        1.0,
    )?;
    Ok(format!(
        "value={:.6} output={:.6} iterations={} converged={}",
        res.value, res.output, res.iterations, res.converged
    ))
}

fn tool_export(state: &McpState, path_str: &str) -> AppResult<String> {
    let path = resolve_export_path(path_str, state.base_dir.as_deref())?;
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("json") => std::fs::write(&path, sheet_to_json(&state.sheet))?,
        Some("tsv") => std::fs::write(&path, sheet_to_tsv(&state.sheet))?,
        Some("html") => std::fs::write(&path, export_html(&state.sheet, "rusty-csv report"))?,
        _ => save_sheet(&state.sheet, &path)?,
    }
    Ok(format!("Exported to {path_str}"))
}

pub(crate) fn resolve_export_path(
    raw: &str,
    base_dir: Option<&Path>,
) -> AppResult<std::path::PathBuf> {
    use std::path::Component;
    if raw.is_empty() || raw.contains('\0') {
        return Err(AppError::InvalidInput("invalid export path".to_owned()));
    }
    let req = Path::new(raw);
    if req.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(AppError::InvalidInput(
            "path traversal ('..') is not allowed in MCP export".to_owned(),
        ));
    }
    let Some(base) = base_dir else {
        return Ok(req.to_path_buf());
    };
    let canon_base = std::fs::canonicalize(base)?;
    let candidate = if req.is_relative() {
        canon_base.join(req)
    } else {
        req.to_path_buf()
    };
    let Some(file_name) = candidate.file_name() else {
        return Err(AppError::InvalidInput(
            "export path must include a file name".to_owned(),
        ));
    };
    let parent = candidate
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(&canon_base);
    let canon_parent = std::fs::canonicalize(parent).map_err(|_| {
        AppError::InvalidInput("export directory does not exist inside base dir".to_owned())
    })?;
    if !canon_parent.starts_with(&canon_base) {
        return Err(AppError::InvalidInput(
            "export path escapes allowed base directory".to_owned(),
        ));
    }
    Ok(canon_parent.join(file_name))
}

pub(crate) fn req_str(args: &str, key: &str) -> AppResult<String> {
    extract_str(args, key)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required parameter '{key}'")))
}
