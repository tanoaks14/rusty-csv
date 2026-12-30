//! Extended CLI subcommands: `pivot`, `spark`, `dedup`, `export`, and `ai`.

use std::fmt::Write as _;
use std::path::Path;

use crate::ai::{explain_formula, nl_to_formula, suggest_cleaning};
use crate::analytics::{sheet_to_json, sheet_to_tsv, sparkline};
use crate::analytics_ext::{column_numbers_table, export_html, pivot_table_sum, render_bar_chart};
use crate::diff::{diff_sheets, format_diff};
use crate::domain::data_ops::remove_duplicates;
use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_formula, format_value, try_eval_table_fast};
use crate::grid::{GridView, render_grid};
use crate::ops::{load_sheet, load_table};
use crate::quality::{format_profile, profile_sheet};
use crate::recipe::{parse_recipe, replay_recipe};
use crate::solver::goal_seek;

/// Execute extended subcommands (`pivot`, `spark`, `dedup`, `export`, `ai`,
/// `diff`, `profile`, `recipe`).
pub(crate) fn run_extra(cmd: &str, args: &[String]) -> AppResult<String> {
    match cmd {
        "pivot" => run_pivot(args),
        "spark" => run_spark(args),
        "dedup" => run_dedup(args),
        "export" => run_export(args),
        "chart" => {
            let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
            render_bar_chart(
                &sheet,
                req(args, 1, "label_col")?,
                req(args, 2, "val_col")?,
                24,
            )
        }
        "goalseek" => run_goalseek(args),
        "ai" => run_ai(args),
        "diff" => {
            let old = load_sheet(Path::new(req(args, 0, "old_file")?))?;
            let new = load_sheet(Path::new(req(args, 1, "new_file")?))?;
            Ok(format_diff(&diff_sheets(&old, &new)))
        }
        "profile" => {
            let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
            Ok(format_profile(&profile_sheet(&sheet), sheet.nrows()))
        }
        "recipe" => {
            use std::io::Read as _;
            let mut sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
            let rpath = Path::new(req(args, 1, "recipe_file")?);
            let mut reader = std::io::BufReader::new(std::fs::File::open(rpath)?).take(1_048_577);
            let mut script = String::new();
            reader.read_to_string(&mut script)?;
            if script.len() > 1_048_576 {
                return Err(AppError::InvalidInput(
                    "recipe file exceeds 1 MiB".to_owned(),
                ));
            }
            let steps = parse_recipe(&script)?;
            replay_recipe(&mut sheet, &steps)?;
            Ok(render_grid(&sheet, &GridView::default()))
        }
        other => Err(AppError::InvalidInput(format!("unknown command '{other}'"))),
    }
}

fn run_goalseek(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let target = req(args, 3, "target")?
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| AppError::InvalidInput("target must be finite number".to_owned()))?;
    let guess = args
        .get(4)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .unwrap_or(1.0);
    let res = goal_seek(
        &sheet,
        req(args, 1, "input_cell")?,
        req(args, 2, "formula_cell")?,
        target,
        guess,
    )?;
    Ok(format!(
        "value={:.6} output={:.6} iterations={} converged={}\n",
        res.value, res.output, res.iterations, res.converged
    ))
}

/// Evaluate a formula against `path`, using the columnar `compute::agg`
/// pushdown fast path whenever applicable.
pub(crate) fn run_eval(path: &Path, formula: &str) -> AppResult<String> {
    let table = load_table(path)?;
    let val = if let Some(fast) = try_eval_table_fast(&table, formula)? {
        fast
    } else {
        eval_sheet_formula(&Sheet::from_table(&table), formula)?
    };
    Ok(format!("{}\n", format_value(&val)))
}

fn run_pivot(args: &[String]) -> AppResult<String> {
    let table = load_table(Path::new(req(args, 0, "file")?))?;
    let pivot = pivot_table_sum(&table, req(args, 1, "group_col")?, req(args, 2, "val_col")?)?;
    Ok(render_grid(&pivot, &GridView::default()))
}

fn run_spark(args: &[String]) -> AppResult<String> {
    let table = load_table(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "col")?;
    let nums = column_numbers_table(&table, col)?;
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
        "html" => Ok(export_html(&sheet, "rusty-csv report")),
        other => Err(AppError::InvalidInput(format!(
            "unsupported export format '{other}' (use json, tsv, or html)"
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
