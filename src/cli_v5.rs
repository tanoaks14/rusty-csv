//! CLI handlers for `v1.3.0+` commands: `fuzzydedup`, `fuzzyjoin`, `page`, `solver`,
//! `datatable`, `xlsxmeta`, `evalnamed`.

use std::fmt::Write as _;
use std::path::Path;

use crate::error::{AppError, AppResult};
use crate::fuzzy::{
    FuzzyJoinOpts, format_fuzzy_dedup_report, fuzzy_dedup_sheet, fuzzy_join_sheets,
};
use crate::grid::{GridView, render_grid};
use crate::ops::{load_sheet, save_sheet};
use crate::solver_multi::{
    SolverSpec, data_table_2d, parse_constraints, parse_objective, parse_sweep, solve_constrained,
};

/// Return `true` if `cmd` is handled by [`run_v5`].
pub(crate) fn is_v5_cmd(cmd: &str) -> bool {
    matches!(
        cmd,
        "fuzzydedup"
            | "fuzzyjoin"
            | "page"
            | "solver"
            | "datatable"
            | "xlsxmeta"
            | "evalnamed"
            | "parquetinfo"
    )
}

/// Return `true` if `cmd` is any extended non-core CLI subcommand.
pub(crate) fn is_extra_cmd(cmd: &str) -> bool {
    is_v5_cmd(cmd)
        || matches!(
            cmd,
            "pivot"
                | "spark"
                | "dedup"
                | "export"
                | "chart"
                | "goalseek"
                | "ai"
                | "diff"
                | "profile"
                | "recipe"
                | "np"
                | "ml"
                | "join"
                | "crosstab"
                | "svgchart"
                | "xlsxchart"
        )
}

/// Dispatch `v1.3.0+` CLI commands.
pub(crate) fn run_v5(cmd: &str, args: &[String]) -> AppResult<String> {
    match cmd {
        "fuzzydedup" => run_fuzzydedup(args),
        "fuzzyjoin" => run_fuzzyjoin(args),
        "page" => run_page(args),
        "solver" => run_solver(args),
        "datatable" => run_datatable(args),
        "xlsxmeta" => run_xlsxmeta(args),
        "evalnamed" => run_evalnamed(args),
        "parquetinfo" => run_parquetinfo(args),
        other => Err(AppError::InvalidInput(format!("unknown command '{other}'"))),
    }
}

fn run_parquetinfo(args: &[String]) -> AppResult<String> {
    let info = crate::storage::parquet_read::inspect_parquet(req(args, 0, "file.parquet")?)?;
    Ok(crate::storage::parquet_read::format_parquet_info(&info))
}

fn run_xlsxmeta(args: &[String]) -> AppResult<String> {
    let meta = crate::storage::xlsx_meta::read_xlsx_metadata(req(args, 0, "file.xlsx")?)?;
    Ok(crate::storage::xlsx_meta::format_xlsx_metadata(&meta))
}

fn run_evalnamed(args: &[String]) -> AppResult<String> {
    let path = Path::new(req(args, 0, "file.xlsx")?);
    let formula = req(args, 1, "formula")?;
    let sheet = load_sheet(path)?;
    let meta = crate::storage::xlsx_meta::read_xlsx_metadata(path)?;
    let val = crate::formula::eval_sheet_formula_named(&sheet, &meta.named_ranges, formula)?;
    Ok(format!("{}\n", crate::formula::format_value(&val)))
}

fn run_solver(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let obj_cell = req(args, 1, "obj_cell")?;
    let objective = parse_objective(req(args, 2, "max|min|val:N")?)?;
    let var_cells: Vec<String> = req(args, 3, "var1,var2,...")?
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let constraints = match flag_str(args, "--where") {
        Some(raw) => parse_constraints(raw)?,
        None => Vec::new(),
    };
    let res = solve_constrained(
        &sheet,
        &SolverSpec {
            objective_cell: obj_cell.to_owned(),
            objective,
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
        let _ = writeln!(out, "  {cell} = {val:.6}");
    }
    Ok(out)
}

fn run_datatable(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let f_cell = req(args, 1, "formula_cell")?;
    let r_cell = req(args, 2, "row_cell")?;
    let r_vals = parse_sweep(req(args, 3, "row_vals")?)?;
    let c_opt = match (args.get(4), args.get(5)) {
        (Some(cc), Some(cvs)) => Some((cc.as_str(), parse_sweep(cvs)?)),
        _ => None,
    };
    let col_spec = c_opt.as_ref().map(|(c, v)| (*c, v.as_slice()));
    let tbl = data_table_2d(&sheet, f_cell, (r_cell, &r_vals), col_spec)?;
    Ok(render_grid(&tbl, &GridView::default()))
}

fn run_page(args: &[String]) -> AppResult<String> {
    let path = Path::new(req(args, 0, "file")?);
    let offset = flag_usize(args, "--offset", 0)?;
    let rows = flag_usize(args, "--rows", 25)?;
    let idx = crate::storage::paged_csv::PagedCsvIndex::build_index(path)?;
    let sheet = idx.page_to_sheet(offset, rows)?;
    let end = offset.saturating_add(sheet.nrows());
    let mb = usize_to_f64_u64(idx.file_bytes) / (1024.0 * 1024.0);
    let banner = format!(
        "Paged CSV: rows {offset}..{end} of {} ({mb:.2} MB, {} checkpoints)\n",
        idx.total_rows,
        idx.checkpoints.len()
    );
    Ok(format!(
        "{banner}{}",
        render_grid(&sheet, &GridView::default())
    ))
}

fn run_fuzzydedup(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "column")?;
    let threshold = flag_f64(args, "--threshold", 0.85)?;
    let (deduped, dups) = fuzzy_dedup_sheet(&sheet, col, threshold)?;
    if let Some(out) = flag_str(args, "-o").or_else(|| flag_str(args, "--out")) {
        save_sheet(&deduped, Path::new(out))?;
        return Ok(format!(
            "{}Saved {} rows to {out}\n",
            format_fuzzy_dedup_report(col, deduped.nrows(), &dups),
            deduped.nrows()
        ));
    }
    Ok(format_fuzzy_dedup_report(col, deduped.nrows(), &dups))
}

fn run_fuzzyjoin(args: &[String]) -> AppResult<String> {
    let left = load_sheet(Path::new(req(args, 0, "left_file")?))?;
    let left_col = req(args, 1, "left_col")?;
    let right = load_sheet(Path::new(req(args, 2, "right_file")?))?;
    let right_col = req(args, 3, "right_col")?;
    let threshold = flag_f64(args, "--threshold", 0.82)?;
    let joined = fuzzy_join_sheets(
        &left,
        &right,
        &FuzzyJoinOpts {
            left_col,
            right_col,
            threshold,
        },
    )?;
    if let Some(out) = flag_str(args, "-o").or_else(|| flag_str(args, "--out")) {
        save_sheet(&joined, Path::new(out))?;
        return Ok(format!(
            "Saved fuzzy join ({} rows x {} cols) to {out}\n",
            joined.nrows(),
            joined.ncols()
        ));
    }
    Ok(render_grid(&joined, &GridView::default()))
}

fn req<'a>(args: &'a [String], idx: usize, name: &str) -> AppResult<&'a str> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required argument <{name}>")))
}

fn flag_str<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|p| args.get(p + 1))
        .map(String::as_str)
}

fn flag_f64(args: &[String], flag: &str, default: f64) -> AppResult<f64> {
    let Some(pos) = args.iter().position(|a| a == flag) else {
        return Ok(default);
    };
    req(args, pos + 1, flag)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| AppError::InvalidInput(format!("{flag} must be a finite number")))
}

fn flag_usize(args: &[String], flag: &str, default: usize) -> AppResult<usize> {
    let Some(pos) = args.iter().position(|a| a == flag) else {
        return Ok(default);
    };
    req(args, pos + 1, flag)?
        .parse::<usize>()
        .map_err(|_| AppError::InvalidInput(format!("{flag} must be a non-negative integer")))
}

fn usize_to_f64_u64(bytes: u64) -> f64 {
    f64::from(u32::try_from(bytes / 1_024).unwrap_or(u32::MAX)) * 1_024.0
}
