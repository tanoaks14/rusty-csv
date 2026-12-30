//! Fast columnar grouped bar charts (Unicode terminal + zero-JS inline SVG).

use std::collections::HashMap;
use std::fmt::Write as _;

pub use crate::chart_svg::render_svg_bar_chart;
use crate::chart_svg::scale_len;
use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::Sheet;
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};

/// Aggregation mode for grouped smart charts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartAgg {
    Sum,
    Avg,
    Count,
    Min,
    Max,
}

impl ChartAgg {
    pub fn parse(text: &str) -> AppResult<Self> {
        match text.to_ascii_lowercase().as_str() {
            "sum" => Ok(Self::Sum),
            "avg" | "mean" | "average" => Ok(Self::Avg),
            "count" | "cnt" => Ok(Self::Count),
            "min" => Ok(Self::Min),
            "max" => Ok(Self::Max),
            other => Err(AppError::InvalidInput(format!(
                "unknown chart agg '{other}' (use sum, avg, count, min, max)"
            ))),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Count => "count",
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

/// Configuration for [`aggregate_chart_table`] and [`render_smart_bar_chart`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChartOptions {
    pub agg: ChartAgg,
    pub top: usize,
    pub width: usize,
    pub sort_desc: bool,
    pub show_pct: bool,
}

impl Default for ChartOptions {
    fn default() -> Self {
        Self {
            agg: ChartAgg::Sum,
            top: 15,
            width: 28,
            sort_desc: true,
            show_pct: true,
        }
    }
}

#[derive(Default)]
struct GroupAcc {
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
    count: usize,
}

impl GroupAcc {
    fn push(&mut self, val: Option<f64>) {
        self.count += 1;
        if let Some(n) = val.filter(|v| v.is_finite()) {
            self.sum += n;
            self.min = Some(self.min.map_or(n, |m| m.min(n)));
            self.max = Some(self.max.map_or(n, |m| m.max(n)));
        }
    }

    fn finish(&self, agg: ChartAgg) -> f64 {
        let count_f = f64::from(u32::try_from(self.count).unwrap_or(u32::MAX));
        match agg {
            ChartAgg::Sum => self.sum,
            ChartAgg::Avg => {
                if self.count == 0 {
                    0.0
                } else {
                    self.sum / count_f
                }
            }
            ChartAgg::Count => count_f,
            ChartAgg::Min => self.min.unwrap_or(0.0),
            ChartAgg::Max => self.max.unwrap_or(0.0),
        }
    }
}

/// Group and aggregate a columnar [`Table`] into `(label, value)` chart bars
/// without materializing a `Sheet`.
pub fn aggregate_chart_table(
    table: &Table,
    label_col: &str,
    val_col: &str,
    opts: &ChartOptions,
) -> AppResult<Vec<(String, f64)>> {
    let l_idx = find_table_col(table, label_col)?;
    let v_idx = find_table_col(table, val_col)?;
    let cols = table.columns();
    let pairs = match &cols[l_idx] {
        ColumnData::Text(labels) => {
            let mut map: HashMap<&str, GroupAcc> = HashMap::new();
            feed_values(&cols[v_idx], labels.len(), |i, v| {
                map.entry(labels[i].as_str()).or_default().push(v);
            });
            map.into_iter()
                .map(|(k, acc)| (k.to_owned(), acc.finish(opts.agg)))
                .collect()
        }
        ColumnData::Int(labels) => {
            let mut map: HashMap<i64, GroupAcc> = HashMap::new();
            feed_values(&cols[v_idx], labels.len(), |i, v| {
                map.entry(labels[i]).or_default().push(v);
            });
            map.into_iter()
                .map(|(k, acc)| (k.to_string(), acc.finish(opts.agg)))
                .collect()
        }
        _ => return aggregate_chart_sheet(&Sheet::from_table(table), label_col, val_col, opts),
    };
    finalize_series(pairs, opts, val_col)
}

/// Group and aggregate an in-memory [`Sheet`] into `(label, value)` chart bars.
pub fn aggregate_chart_sheet(
    sheet: &Sheet,
    label_col: &str,
    val_col: &str,
    opts: &ChartOptions,
) -> AppResult<Vec<(String, f64)>> {
    let l_idx = sheet.find_column(label_col)?;
    let v_idx = sheet.find_column(val_col)?;
    let matrix = eval_sheet_all(sheet);
    let mut map: HashMap<String, GroupAcc> = HashMap::new();
    for row in &matrix {
        let key = format_value(&row[l_idx]);
        let val = match row[v_idx] {
            Value::Number(n) if n.is_finite() => Some(n),
            _ => None,
        };
        map.entry(key).or_default().push(val);
    }
    let pairs = map
        .into_iter()
        .map(|(k, acc)| (k, acc.finish(opts.agg)))
        .collect();
    finalize_series(pairs, opts, val_col)
}

/// Render a Unicode horizontal bar chart supporting negative values and `%` share.
pub fn render_smart_bar_chart(
    series: &[(String, f64)],
    title: &str,
    opts: &ChartOptions,
) -> String {
    let width = opts.width.clamp(8, 50);
    let max_lbl = series
        .iter()
        .map(|(l, _)| l.chars().count())
        .max()
        .unwrap_or(4)
        .min(20);
    let min_v = series.iter().map(|(_, v)| *v).fold(0.0_f64, f64::min);
    let max_v = series.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let total: f64 = series.iter().map(|(_, v)| v.max(0.0)).sum();
    let has_neg = min_v < 0.0;
    let abs_max = min_v.abs().max(max_v.abs()).max(1e-12);
    let mut out = format!("{title}\n");
    for (lbl, val) in series {
        let short: String = lbl.chars().take(max_lbl).collect();
        let bar = if has_neg {
            bidi_bar(*val, abs_max, width)
        } else {
            let len = scale_len(*val / max_v.max(1e-12), width);
            format!("{:<width$}", "█".repeat(len))
        };
        if opts.show_pct && !has_neg && total > 0.0 {
            let pct = (*val / total) * 100.0;
            let _ = writeln!(out, "{short:<max_lbl$} | {bar} {val:>10.2} ({pct:5.1}%)");
        } else {
            let _ = writeln!(out, "{short:<max_lbl$} | {bar} {val:>10.2}");
        }
    }
    out
}

fn finalize_series(
    mut pairs: Vec<(String, f64)>,
    opts: &ChartOptions,
    val_col: &str,
) -> AppResult<Vec<(String, f64)>> {
    if pairs.is_empty() {
        return Err(AppError::InvalidInput(format!(
            "column '{val_col}' has no values for chart"
        )));
    }
    pairs.sort_by(|a, b| {
        let ord = a.1.total_cmp(&b.1);
        let ordered = if opts.sort_desc { ord.reverse() } else { ord };
        ordered.then_with(|| a.0.cmp(&b.0))
    });
    if opts.top > 0 && pairs.len() > opts.top {
        pairs.truncate(opts.top);
    }
    Ok(pairs)
}

fn feed_values(val_col: &ColumnData, nrows: usize, mut add: impl FnMut(usize, Option<f64>)) {
    match val_col {
        ColumnData::Int(vals) => {
            for (i, &v) in vals.iter().enumerate().take(nrows) {
                add(i, Some(i64_to_f64(v)));
            }
        }
        ColumnData::Float(vals) => {
            for (i, &v) in vals.iter().enumerate().take(nrows) {
                add(i, v.is_finite().then_some(v));
            }
        }
        _ => {
            for i in 0..nrows {
                add(i, None);
            }
        }
    }
}

fn bidi_bar(val: f64, abs_max: f64, width: usize) -> String {
    let half = (width / 2).max(4);
    let len = scale_len(val.abs() / abs_max, half);
    if val < 0.0 {
        format!("{:>half$}┤{:width$}", "█".repeat(len), "", width = half)
    } else {
        format!("{:>half$}┤{:<width$}", "", "█".repeat(len), width = half)
    }
}

fn find_table_col(table: &Table, selector: &str) -> AppResult<usize> {
    let cols = table.schema().columns();
    if let Some(pos) = cols
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
    {
        return Ok(pos);
    }
    if let Some(idx) = col_to_index(selector)
        && idx < cols.len()
    {
        return Ok(idx);
    }
    Err(AppError::InvalidInput(format!(
        "unknown column '{selector}'"
    )))
}

fn i64_to_f64(v: i64) -> f64 {
    // ALLOW: spreadsheet Value::Number is f64 (matches TableResolver).
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ChartAgg, ChartOptions, aggregate_chart_table, render_smart_bar_chart, render_svg_bar_chart,
    };
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;

    #[test]
    fn groups_sorts_renders_bidi_and_svg_charts() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "region".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "pnl".to_owned(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec![
                    "East".into(),
                    "West".into(),
                    "East".into(),
                    "North".into(),
                ]),
                ColumnData::Int(vec![10, -5, 20, 15]),
            ],
        )?;
        let opts = ChartOptions {
            agg: ChartAgg::Sum,
            top: 3,
            width: 16,
            sort_desc: true,
            show_pct: true,
        };
        let series = aggregate_chart_table(&table, "region", "pnl", &opts)?;
        assert_eq!(series[0], ("East".to_owned(), 30.0));
        assert_eq!(series[2], ("West".to_owned(), -5.0));

        let txt = render_smart_bar_chart(&series, "PnL", &opts);
        assert!(txt.contains('┤') && txt.contains('█'));

        let svg = render_svg_bar_chart(&series, "PnL <Q1>", 600);
        assert!(svg.contains("<svg") && svg.contains("&lt;Q1&gt;") && svg.contains("#f07178"));

        let avg = aggregate_chart_table(
            &table,
            "region",
            "pnl",
            &ChartOptions {
                agg: ChartAgg::Avg,
                ..opts
            },
        )?;
        assert_eq!(avg[0], ("East".to_owned(), 15.0));
        Ok(())
    }
}
