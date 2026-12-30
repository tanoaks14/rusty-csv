//! Extended CLI subcommands: `pivot`, `spark`, `dedup`, `export`, and `ai`.

use std::fmt::Write as _;
use std::path::Path;

use crate::ai::{explain_formula, nl_to_formula, suggest_cleaning};
use crate::analytics::{column_numbers, pivot_sum, sheet_to_json, sheet_to_tsv, sparkline};
use crate::domain::data_ops::remove_duplicates;
use crate::error::{AppError, AppResult};
use crate::grid::{GridView, render_grid};
use crate::ops::load_sheet;

/// Execute extended subcommands (`pivot`, `spark`, `dedup`, `export`, `ai`).
pub(crate) fn run_extra(cmd: &str, args: &[String]) -> AppResult<String> {
    match cmd {
        "pivot" => run_pivot(args),
        "spark" => run_spark(args),
        "dedup" => run_dedup(args),
        "export" => run_export(args),
        "ai" => run_ai(args),
        other => Err(AppError::InvalidInput(format!("unknown command '{other}'"))),
    }
}

fn run_pivot(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let pivot = pivot_sum(&sheet, req(args, 1, "group_col")?, req(args, 2, "val_col")?)?;
    Ok(render_grid(&pivot, &GridView::default()))
}

fn run_spark(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "col")?;
    let nums = column_numbers(&sheet, col)?;
    Ok(format!("{col}: {}\n", sparkline(&nums)))
}

fn run_dedup(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col_idx = sheet.find_column(req(args, 1, "col")?)?;
    let (deduped, removed) = remove_duplicates(&sheet, col_idx)?;
    Ok(format!(
        "Removed {removed} duplicate row(s)\n{}",
        render_grid(&deduped, &GridView::default())
    ))
}

fn run_export(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    match req(args, 1, "format")?.to_ascii_lowercase().as_str() {
        "json" => Ok(sheet_to_json(&sheet)),
        "tsv" => Ok(sheet_to_tsv(&sheet)),
        other => Err(AppError::InvalidInput(format!(
            "unsupported export format '{other}' (use json or tsv)"
        ))),
    }
}

fn run_ai(args: &[String]) -> AppResult<String> {
    match req(args, 0, "subcommand")? {
        "explain" => Ok(format!("{}\n", explain_formula(req(args, 1, "formula")?))),
        "clean" => {
            let sheet = load_sheet(Path::new(req(args, 1, "file")?))?;
            let diffs = suggest_cleaning(&sheet);
            if diffs.is_empty() {
                return Ok("No cleaning issues found.\n".to_owned());
            }
            let mut out = String::new();
            for d in diffs {
                let _ = writeln!(
                    out,
                    "{}: '{}' -> '{}' ({})",
                    d.cell_ref, d.before, d.after, d.reason
                );
            }
            Ok(out)
        }
        "ask" => {
            let sheet = load_sheet(Path::new(req(args, 1, "file")?))?;
            let q = args.get(2..).unwrap_or(&[]).join(" ");
            let formula = nl_to_formula(&sheet, &q).ok_or_else(|| {
                AppError::InvalidInput(format!("could not map question '{q}' to a formula"))
            })?;
            Ok(format!("{formula}\n"))
        }
        other => Err(AppError::InvalidInput(format!(
            "unknown ai subcommand '{other}' (use explain, clean, ask)"
        ))),
    }
}

fn req<'a>(args: &'a [String], idx: usize, name: &str) -> AppResult<&'a str> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required argument <{name}>")))
}

#[cfg(test)]
mod tests {
    use super::run_extra;
    use crate::error::AppResult;

    #[test]
    fn ai_explain_runs_offline() -> AppResult<()> {
        let out = run_extra("ai", &["explain".to_owned(), "=SUM(A1:A5)".to_owned()])?;
        assert!(out.contains("adds numeric"));
        Ok(())
    }
}
