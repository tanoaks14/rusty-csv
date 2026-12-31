//! Extended CLI subcommands: `pivot`, `spark`, `dedup`, `export`, and `ai`.

use std::fmt::Write as _;
use std::path::Path;

use crate::ai::{explain_formula, nl_to_formula, suggest_cleaning};
use crate::analytics::{sheet_to_json, sheet_to_tsv, sparkline};
use crate::analytics_ext::{column_numbers_table, export_html_with_chart, pivot_table_sum};
use crate::chart::{
    ChartAgg, ChartOptions, aggregate_chart_table, render_smart_bar_chart, render_svg_bar_chart,
};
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
        "chart" => run_chart(args),
        "goalseek" => run_goalseek(args),
        "ai" => run_ai(args),
        "diff" => {
            let old = load_sheet(Path::new(req(args, 0, "old_file")?))?;
            let new = load_sheet(Path::new(req(args, 1, "new_file")?))?;
            Ok(format_diff(&diff_sheets(&old, &new)))
        }
        "profile" => {
            let path = Path::new(req(args, 0, "file")?);
            if is_xlsx(path) {
                let sheet = load_sheet(path)?;
                Ok(format_profile(&profile_sheet(&sheet), sheet.nrows()))
            } else {
                let table = load_table(path)?;
                Ok(format_profile(
                    &crate::quality::profile_table(&table),
                    table.nrows(),
                ))
            }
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

pub(crate) fn run_stats(path: &Path) -> AppResult<String> {
    if is_xlsx(path) {
        let sheet = load_sheet(path)?;
        Ok(crate::ops::format_summary(
            &crate::ops::summarize_sheet(&sheet),
            sheet.nrows(),
        ))
    } else {
        let table = load_table(path)?;
        Ok(crate::ops::format_summary(
            &crate::table_ops::summarize_table(&table),
            table.nrows(),
        ))
    }
}

pub(crate) fn run_filter_fast(
    path: &Path,
    col: &str,
    op: crate::ops::FilterOp,
    val: &str,
) -> AppResult<Sheet> {
    if is_xlsx(path) {
        crate::ops::filter_sheet(&load_sheet(path)?, col, op, val)
    } else {
        crate::table_ops::filter_table(&load_table(path)?, col, op, val)
    }
}

fn is_xlsx(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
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
    let group_spec = req(args, 1, "group_col")?;
    let val_col = req(args, 2, "val_col")?;
    let group_cols: Vec<&str> = group_spec.split(',').collect();
    if args.get(3).map(String::as_str) == Some("--agg") {
        let metrics = crate::pivot::parse_agg_list(req(args, 4, "aggs")?)?;
        let pivot = crate::pivot::pivot_table_multi(&table, &group_cols, val_col, &metrics)?;
        Ok(render_grid(&pivot, &GridView::default()))
    } else if group_cols.len() == 1 {
        let pivot = pivot_table_sum(&table, group_cols[0], val_col)?;
        Ok(render_grid(&pivot, &GridView::default()))
    } else {
        let metrics = [crate::pivot::PivotAgg::Sum, crate::pivot::PivotAgg::Count];
        let pivot = crate::pivot::pivot_table_multi(&table, &group_cols, val_col, &metrics)?;
        Ok(render_grid(&pivot, &GridView::default()))
    }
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

fn run_chart(args: &[String]) -> AppResult<String> {
    let table = load_table(Path::new(req(args, 0, "file")?))?;
    let lbl = req(args, 1, "label_col")?;
    let val = req(args, 2, "val_col")?;
    let mut opts = ChartOptions::default();
    let mut svg = false;
    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--agg" => {
                opts.agg = ChartAgg::parse(req(args, i + 1, "agg")?)?;
                i += 2;
            }
            "--top" => {
                opts.top = req(args, i + 1, "top")?
                    .parse::<usize>()
                    .map_err(|_| AppError::InvalidInput("invalid --top".to_owned()))?;
                i += 2;
            }
            "--width" => {
                opts.width = req(args, i + 1, "width")?
                    .parse::<usize>()
                    .map_err(|_| AppError::InvalidInput("invalid --width".to_owned()))?;
                i += 2;
            }
            "--asc" => {
                opts.sort_desc = false;
                i += 1;
            }
            "--svg" => {
                svg = true;
                i += 1;
            }
            other => return Err(AppError::InvalidInput(format!("unknown flag '{other}'"))),
        }
    }
    let series = aggregate_chart_table(&table, lbl, val, &opts)?;
    let title = format!("Chart: {}({val}) by {lbl}", opts.agg.label());
    if svg {
        Ok(render_svg_bar_chart(&series, &title, 640))
    } else {
        Ok(render_smart_bar_chart(&series, &title, &opts))
    }
}

fn run_export(args: &[String]) -> AppResult<String> {
    let path = Path::new(req(args, 0, "file")?);
    let table = load_table(path)?;
    let sheet = Sheet::from_table(&table);
    match req(args, 1, "format")?.to_ascii_lowercase().as_str() {
        "json" => Ok(sheet_to_json(&sheet)),
        "tsv" => Ok(sheet_to_tsv(&sheet)),
        "html" => {
            let svg = if args.get(2).map(String::as_str) == Some("--chart") {
                let lbl = req(args, 3, "label_col")?;
                let val = req(args, 4, "val_col")?;
                let opts = ChartOptions::default();
                let series = aggregate_chart_table(&table, lbl, val, &opts)?;
                let title = format!("sum({val}) by {lbl}");
                Some(render_svg_bar_chart(&series, &title, 680))
            } else {
                None
            };
            Ok(export_html_with_chart(
                &sheet,
                "rusty-csv report",
                svg.as_deref(),
            ))
        }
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
            let q_args = args.get(2..).unwrap_or(&[]);
            if q_args.first().map(String::as_str) == Some("--ollama") {
                let model = q_args.get(1).map_or("llama3.2", String::as_str);
                let q = q_args.get(2..).unwrap_or(&[]).join(" ");
                let ans = crate::ai::ollama::ask_with_headers(model, &q, sheet.headers())?;
                return Ok(format!("{ans}\n"));
            }
            let q = q_args.join(" ");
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
