//! CLI handlers for `v0.3.0+` commands: `join`, `crosstab`, `svgchart`, `xlsxchart`.

use std::path::Path;

use crate::chart::{ChartOptions, aggregate_chart_table, render_svg_bar_chart};
use crate::chart_types::{render_svg_line_chart, render_svg_pie_chart, render_svg_scatter_chart};
use crate::domain::address::col_to_index;
use crate::domain::sheet::Sheet;
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::grid::{GridView, render_grid};
use crate::join::{JoinKind, hash_join};
use crate::ops::load_table;
use crate::pivot::PivotAgg;
use crate::pivot_crosstab::pivot_crosstab_table;

/// Dispatch `rusty-csv <join|crosstab|svgchart|xlsxchart> ...`.
pub(crate) fn run_v3(cmd: &str, args: &[String]) -> AppResult<String> {
    match cmd {
        "join" => run_join(args),
        "crosstab" => run_crosstab(args),
        "svgchart" => run_svgchart(args),
        "xlsxchart" => run_xlsxchart(args),
        other => Err(AppError::InvalidInput(format!("unknown command '{other}'"))),
    }
}

fn run_xlsxchart(args: &[String]) -> AppResult<String> {
    use crate::storage::xlsx_chart::{XlsxChartKind, XlsxChartSpec, write_sheet_xlsx_chart};
    let sheet = crate::ops::load_sheet(Path::new(req(args, 0, "file")?))?;
    let cat_col = req(args, 1, "cat_col")?;
    let val_col = req(args, 2, "val_col")?;
    let out_path = Path::new(req(args, 3, "out.xlsx")?);
    let kind = match args.get(4).map(String::as_str) {
        Some("--kind") => XlsxChartKind::parse(req(args, 5, "col|bar|line|pie")?)?,
        Some(raw) => XlsxChartKind::parse(raw)?,
        None => XlsxChartKind::Col,
    };
    let sheet_name = out_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Sheet1");
    let spec = XlsxChartSpec {
        sheet_name,
        cat_col,
        val_col,
        kind,
    };
    write_sheet_xlsx_chart(out_path, &sheet, &spec)?;
    Ok(format!(
        "Wrote XLSX with embedded {} chart ({val_col} by {cat_col}) to {}\n",
        kind.label(),
        out_path.display()
    ))
}

fn run_join(args: &[String]) -> AppResult<String> {
    let left = load_table(Path::new(req(args, 0, "left_file")?))?;
    let right = load_table(Path::new(req(args, 1, "right_file")?))?;
    let key = req(args, 2, "key_col")?;
    let kind = if args.get(3).map(String::as_str) == Some("--how") {
        JoinKind::parse(req(args, 4, "inner|left|outer")?)?
    } else {
        JoinKind::Inner
    };
    let joined = hash_join(&left, &right, key, kind)?;
    Ok(render_grid(
        &Sheet::from_table(&joined),
        &GridView::default(),
    ))
}

fn run_crosstab(args: &[String]) -> AppResult<String> {
    let table = load_table(Path::new(req(args, 0, "file")?))?;
    let agg = args
        .get(4)
        .map_or(Ok(PivotAgg::Sum), |s| PivotAgg::parse(s))?;
    let ct = pivot_crosstab_table(
        &table,
        req(args, 1, "row_col")?,
        req(args, 2, "col_col")?,
        req(args, 3, "val_col")?,
        agg,
    )?;
    Ok(render_grid(&ct, &GridView::default()))
}

fn run_svgchart(args: &[String]) -> AppResult<String> {
    let table = load_table(Path::new(req(args, 0, "file")?))?;
    let kind = req(args, 1, "bar|line|pie|scatter")?;
    let x_col = req(args, 2, "x_col")?;
    let y_col = req(args, 3, "y_col")?;
    let title = format!("{kind}: {y_col} vs {x_col}");
    match kind.to_ascii_lowercase().as_str() {
        "bar" => {
            let series = aggregate_chart_table(&table, x_col, y_col, &ChartOptions::default())?;
            Ok(render_svg_bar_chart(&series, &title, 680))
        }
        "line" => {
            let series = aggregate_chart_table(&table, x_col, y_col, &ChartOptions::default())?;
            Ok(render_svg_line_chart(&series, &title, 680))
        }
        "pie" => {
            let series = aggregate_chart_table(&table, x_col, y_col, &ChartOptions::default())?;
            Ok(render_svg_pie_chart(&series, &title, 600))
        }
        "scatter" => Ok(render_svg_scatter_chart(
            &col_f64(&table, x_col)?,
            &col_f64(&table, y_col)?,
            &title,
            680,
        )),
        other => Err(AppError::InvalidInput(format!(
            "unknown svgchart kind '{other}' (use bar, line, pie, scatter)"
        ))),
    }
}

fn col_f64(table: &Table, selector: &str) -> AppResult<Vec<f64>> {
    let cols = table.schema().columns();
    let idx = cols
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
        .or_else(|| col_to_index(selector).filter(|&i| i < cols.len()))
        .ok_or_else(|| AppError::InvalidInput(format!("unknown column '{selector}'")))?;
    match &table.columns()[idx] {
        ColumnData::Int(v) => Ok(v
            .iter()
            .copied()
            .map(|x| {
                // ALLOW: SVG coordinates use f64.
                #[allow(clippy::cast_precision_loss)]
                {
                    x as f64
                }
            })
            .collect()),
        ColumnData::Float(v) => Ok(v.clone()),
        _ => Err(AppError::InvalidInput(format!(
            "column '{selector}' is not numeric"
        ))),
    }
}

fn req<'a>(args: &'a [String], idx: usize, name: &str) -> AppResult<&'a str> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required argument <{name}>")))
}
