//! CLI handlers for `v1.3.0+` commands: `fuzzydedup`, `fuzzyjoin`, `page`.

use std::path::Path;

use crate::error::{AppError, AppResult};
use crate::fuzzy::{
    FuzzyJoinOpts, format_fuzzy_dedup_report, fuzzy_dedup_sheet, fuzzy_join_sheets,
};
use crate::grid::{GridView, render_grid};
use crate::ops::{load_sheet, save_sheet};

/// Dispatch `v1.3.0+` CLI commands.
pub(crate) fn run_v5(cmd: &str, args: &[String]) -> AppResult<String> {
    match cmd {
        "fuzzydedup" => run_fuzzydedup(args),
        "fuzzyjoin" => run_fuzzyjoin(args),
        "page" => run_page(args),
        other => Err(AppError::InvalidInput(format!("unknown command '{other}'"))),
    }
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
