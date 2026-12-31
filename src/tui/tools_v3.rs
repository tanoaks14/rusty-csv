//! TUI handlers for `v0.3.0+` commands: `:crosstab` and `:svgchart`.

use std::path::Path;

use crate::chart::{ChartOptions, aggregate_chart_table, render_svg_bar_chart};
use crate::chart_types::{render_svg_line_chart, render_svg_pie_chart};
use crate::ops::sheet_to_table;
use crate::pivot::PivotAgg;
use crate::pivot_crosstab::pivot_crosstab_table;
use crate::tui::state::TuiApp;

impl TuiApp {
    /// Dispatch `:crosstab` and `:svgchart`; returns `true` if handled.
    pub(crate) fn v3_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "crosstab" => {
                self.tool_crosstab(args);
                true
            }
            "svgchart" => {
                self.tool_svgchart(args);
                true
            }
            _ => false,
        }
    }

    fn tool_crosstab(&mut self, args: &[&str]) {
        let (Some(&r_col), Some(&c_col), Some(&v_col)) = (args.first(), args.get(1), args.get(2))
        else {
            "Usage: :crosstab <row_col> <col_col> <val_col> [sum|avg|count]"
                .clone_into(&mut self.status);
            return;
        };
        let agg = match args.get(3) {
            Some(&s) => match PivotAgg::parse(s) {
                Ok(a) => a,
                Err(err) => {
                    self.status = format!("Crosstab error: {err}");
                    return;
                }
            },
            None => PivotAgg::Sum,
        };
        let table = match sheet_to_table(&self.sheet) {
            Ok(t) => t,
            Err(err) => {
                self.status = format!("Crosstab error: {err}");
                return;
            }
        };
        match pivot_crosstab_table(&table, r_col, c_col, v_col, agg) {
            Ok(ct) => {
                let raw = format!("xtab_{r_col}_{c_col}");
                let wb = self.ensure_workbook();
                let mut name = raw.clone();
                let mut n = 2_usize;
                while wb.find_index(&name).is_some() {
                    name = format!("{raw}_{n}");
                    n += 1;
                }
                match wb.add_sheet(&name, ct) {
                    Ok(idx) => {
                        self.switch_tab(idx);
                        self.status = format!("Crosstab tab '{name}' (Alt+1 for data)");
                    }
                    Err(err) => self.status = format!("Crosstab tab error: {err}"),
                }
            }
            Err(err) => self.status = format!("Crosstab error: {err}"),
        }
    }

    fn tool_svgchart(&mut self, args: &[&str]) {
        let (Some(&kind), Some(&x_col), Some(&y_col), Some(&out_path)) =
            (args.first(), args.get(1), args.get(2), args.get(3))
        else {
            "Usage: :svgchart <bar|line|pie> <x_col> <y_col> <file.svg>"
                .clone_into(&mut self.status);
            return;
        };
        let table = match sheet_to_table(&self.sheet) {
            Ok(t) => t,
            Err(err) => {
                self.status = format!("SVG chart error: {err}");
                return;
            }
        };
        let series = match aggregate_chart_table(&table, x_col, y_col, &ChartOptions::default()) {
            Ok(s) => s,
            Err(err) => {
                self.status = format!("SVG chart error: {err}");
                return;
            }
        };
        let title = format!("{kind}: {y_col} vs {x_col}");
        let svg = match kind.to_ascii_lowercase().as_str() {
            "bar" => render_svg_bar_chart(&series, &title, 680),
            "line" => render_svg_line_chart(&series, &title, 680),
            "pie" => render_svg_pie_chart(&series, &title, 600),
            other => {
                self.status = format!("Unknown SVG chart kind '{other}' (use bar, line, pie)");
                return;
            }
        };
        match std::fs::write(Path::new(out_path), svg) {
            Ok(()) => self.status = format!("Wrote SVG chart to {out_path}"),
            Err(err) => self.status = format!("SVG write error: {err}"),
        }
    }
}
