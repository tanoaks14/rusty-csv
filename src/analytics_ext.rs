//! Extended analytics: Unicode horizontal bar charts and self-contained HTML export.

use std::fmt::Write as _;

use crate::domain::formula::Value;
use crate::domain::sheet::Sheet;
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
    let matrix = eval_sheet_all(sheet);
    let mut out = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title>\
<style>body{{background:#161820;color:#dce0ec;font-family:system-ui,sans-serif;padding:20px}}\
table{{border-collapse:collapse;width:100%}}th,td{{border:1px solid #353b52;padding:6px 10px}}\
th{{background:#242838;text-align:left}}tr:nth-child(even){{background:#1b1e28}}</style>\
</head><body><h1>{}</h1><table><thead><tr>",
        html_escape(title),
        html_escape(title)
    );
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

#[cfg(test)]
mod tests {
    use super::{export_html, render_bar_chart};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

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
}
