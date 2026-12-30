//! Extended analytics: Unicode horizontal bar charts and self-contained HTML export.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use crate::analytics::pivot_sum;
use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};

/// Render a Unicode horizontal bar chart comparing `label_col` against numeric `val_col`.
pub fn render_bar_chart(
    sheet: &Sheet,
    label_col: &str,
    val_col: &str,
    bar_width: usize,
) -> AppResult<String> {
    let l_idx = sheet.find_column(label_col)?;
    let v_idx = sheet.find_column(val_col)?;
    let matrix = eval_sheet_all(sheet);
    let mut rows: Vec<(String, f64)> = Vec::new();
    for row in &matrix {
        if let Value::Number(n) = row[v_idx]
            && n.is_finite()
        {
            rows.push((format_value(&row[l_idx]), n.max(0.0)));
        }
    }
    if rows.is_empty() {
        return Err(AppError::InvalidInput(format!(
            "column '{val_col}' has no numeric values for chart"
        )));
    }
    let max_val = rows.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let max_lbl = rows
        .iter()
        .map(|(l, _)| l.chars().count())
        .max()
        .unwrap_or(4)
        .min(20);
    let width = bar_width.clamp(8, 50);
    let mut out = format!("Chart: {label_col} vs {val_col}\n");
    for (lbl, val) in rows {
        let short: String = lbl.chars().take(max_lbl).collect();
        let len = if max_val > 0.0 {
            format!(
                "{:.0}",
                (val / max_val) * f64::from(u32::try_from(width).unwrap_or(20))
            )
            .parse::<usize>()
            .unwrap_or(0)
        } else {
            0
        };
        let bar = "█".repeat(len);
        let _ = writeln!(out, "{short:<max_lbl$} | {bar:<width$} {val}");
    }
    Ok(out)
}

/// Export `sheet` as a self-contained dark-mode HTML table report.
pub fn export_html(sheet: &Sheet, title: &str) -> String {
    export_html_with_chart(sheet, title, None)
}

/// Export `sheet` as a dark-mode HTML table report with an optional inline SVG chart.
pub fn export_html_with_chart(sheet: &Sheet, title: &str, svg_chart: Option<&str>) -> String {
    let matrix = eval_sheet_all(sheet);
    let mut out = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title>\
<style>body{{background:#161820;color:#dce0ec;font-family:system-ui,sans-serif;padding:20px}}\
table{{border-collapse:collapse;width:100%}}th,td{{border:1px solid #353b52;padding:6px 10px}}\
th{{background:#242838;text-align:left}}tr:nth-child(even){{background:#1b1e28}}\
.chart{{margin:16px 0}}</style>\
</head><body><h1>{}</h1>",
        html_escape(title),
        html_escape(title)
    );
    if let Some(svg) = svg_chart {
        let _ = write!(out, "<div class=\"chart\">{svg}</div>");
    }
    out.push_str("<table><thead><tr>");
    for h in sheet.headers() {
        let _ = write!(out, "<th>{}</th>", html_escape(h));
    }
    out.push_str("</tr></thead><tbody>");
    for row in &matrix {
        out.push_str("<tr>");
        for val in row {
            let align = if matches!(val, Value::Number(_)) {
                " style=\"text-align:right\""
            } else {
                ""
            };
            let _ = write!(out, "<td{align}>{}</td>", html_escape(&format_value(val)));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></body></html>\n");
    out
}

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// Build a `PivotTable` summary directly over a columnar [`Table`] without
/// materializing a `Sheet` or allocating a `String` key per row.
pub fn pivot_table_sum(table: &Table, group_col: &str, value_col: &str) -> AppResult<Sheet> {
    let g_idx = find_table_column(table, group_col)?;
    let v_idx = find_table_column(table, value_col)?;
    let g_name = &table.schema().columns()[g_idx].name;
    let v_name = &table.schema().columns()[v_idx].name;
    let cols = table.columns();
    match &cols[g_idx] {
        ColumnData::Text(keys) => {
            let mut groups: HashMap<&str, (f64, usize)> = HashMap::new();
            accumulate_by_key(&cols[v_idx], keys.len(), |i, val| {
                let entry = groups.entry(keys[i].as_str()).or_insert((0.0, 0));
                if let Some(n) = val {
                    entry.0 += n;
                }
                entry.1 += 1;
            });
            let mut pairs: Vec<(String, (f64, usize))> =
                groups.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            Ok(build_pivot_sheet(g_name, v_name, pairs))
        }
        ColumnData::Int(keys) => {
            let mut groups: BTreeMap<i64, (f64, usize)> = BTreeMap::new();
            accumulate_by_key(&cols[v_idx], keys.len(), |i, val| {
                let entry = groups.entry(keys[i]).or_insert((0.0, 0));
                if let Some(n) = val {
                    entry.0 += n;
                }
                entry.1 += 1;
            });
            let pairs = groups
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect();
            Ok(build_pivot_sheet(g_name, v_name, pairs))
        }
        _ => pivot_sum(&Sheet::from_table(table), group_col, value_col),
    }
}

/// Extract finite numeric values from a columnar [`Table`] without
/// materializing a `Sheet`.
pub fn column_numbers_table(table: &Table, col_selector: &str) -> AppResult<Vec<f64>> {
    let idx = find_table_column(table, col_selector)?;
    let nums: Vec<f64> = match &table.columns()[idx] {
        ColumnData::Int(vals) => vals.iter().copied().map(i64_to_f64).collect(),
        ColumnData::Float(vals) => vals.iter().copied().filter(|n| n.is_finite()).collect(),
        _ => Vec::new(),
    };
    if nums.is_empty() {
        return Err(AppError::InvalidInput(format!(
            "column '{col_selector}' has no numeric values"
        )));
    }
    Ok(nums)
}

fn accumulate_by_key(val_col: &ColumnData, nrows: usize, mut add: impl FnMut(usize, Option<f64>)) {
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

fn build_pivot_sheet(g_name: &str, v_name: &str, groups: Vec<(String, (f64, usize))>) -> Sheet {
    let headers = vec![
        g_name.to_owned(),
        format!("sum_{v_name}"),
        "count".to_owned(),
    ];
    let rows = groups
        .into_iter()
        .map(|(k, (sum, count))| {
            vec![
                CellEntry::Value(Value::Text(k)),
                CellEntry::Value(Value::Number(sum)),
                CellEntry::Value(Value::Number(f64::from(
                    u32::try_from(count).unwrap_or(u32::MAX),
                ))),
            ]
        })
        .collect();
    Sheet::new(headers, rows)
}

fn find_table_column(table: &Table, selector: &str) -> AppResult<usize> {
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
    use super::{column_numbers_table, export_html, pivot_table_sum, render_bar_chart};
    use crate::analytics::pivot_sum;
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::sheet::Sheet;
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;

    #[test]
    fn renders_chart_and_escaped_html() -> AppResult<()> {
        let mut s = Sheet::new(vec!["name".to_owned(), "val".to_owned()], vec![]);
        s.set_input("A1", "<Alpha>")?;
        s.set_input("B1", "10")?;
        s.set_input("A2", "Beta")?;
        s.set_input("B2", "5")?;
        let chart = render_bar_chart(&s, "name", "val", 10)?;
        assert!(chart.contains('█'));
        let html = export_html(&s, "Demo");
        assert!(html.contains("&lt;Alpha&gt;"));
        assert!(html.contains("text-align:right"));
        Ok(())
    }

    #[test]
    fn table_pivot_and_numbers_match_sheet_path() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "region".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "qty".to_owned(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec!["North".into(), "South".into(), "North".into()]),
                ColumnData::Int(vec![10, 5, 20]),
            ],
        )?;
        let from_table = pivot_table_sum(&table, "region", "qty")?;
        let from_sheet = pivot_sum(&Sheet::from_table(&table), "region", "qty")?;
        assert_eq!(from_table.headers(), from_sheet.headers());
        assert_eq!(eval_sheet_all(&from_table), eval_sheet_all(&from_sheet));
        assert_eq!(column_numbers_table(&table, "B")?, vec![10.0, 5.0, 20.0]);
        assert!(column_numbers_table(&table, "region").is_err());
        Ok(())
    }
}
