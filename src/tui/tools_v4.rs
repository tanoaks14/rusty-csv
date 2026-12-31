//! TUI handlers for `v0.8.0` wow analytics: `:sql`, `:anomaly`, `:forecast`, `:pca`, `:hist`.

use crate::analytics::column_numbers;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::ml::timeseries::{detect_anomalies_mad, fit_pca, histogram, holt_linear_forecast};
use crate::sql::query_sheet;
use crate::tui::state::TuiApp;

impl TuiApp {
    /// Dispatch `:sql`, `:anomaly`, `:forecast`, `:pca`, and `:hist`.
    pub(crate) fn v4_command(&mut self, cmd: &str, args: &[&str]) -> bool {
        match cmd {
            "sql" => self.tool_sql(args),
            "anomaly" => self.tool_anomaly(args),
            "forecast" => self.tool_forecast(args),
            "pca" => self.tool_pca(args),
            "hist" => self.tool_hist(args),
            _ => return false,
        }
        true
    }

    fn open_result_tab(&mut self, prefix: &str, tab_sheet: Sheet, msg: &str) {
        let wb = self.ensure_workbook();
        let mut name = prefix.to_owned();
        let mut n = 2_usize;
        while wb.find_index(&name).is_some() {
            name = format!("{prefix}_{n}");
            n += 1;
        }
        match wb.add_sheet(&name, tab_sheet) {
            Ok(idx) => {
                self.switch_tab(idx);
                self.status = format!("{msg} (tab '{name}', Alt+1 for data)");
            }
            Err(err) => self.status = format!("Tab error: {err}"),
        }
    }

    fn tool_sql(&mut self, args: &[&str]) {
        if args.is_empty() {
            "Usage: :sql SELECT ... [WHERE ...] [GROUP BY ...] [ORDER BY ...] [LIMIT N]"
                .clone_into(&mut self.status);
            return;
        }
        let query = args.join(" ");
        match query_sheet(&self.sheet, &query) {
            Ok(res) => {
                let n = res.nrows();
                self.open_result_tab("sql", res, &format!("SQL returned {n} rows"));
            }
            Err(err) => self.status = format!("SQL error: {err}"),
        }
    }

    fn tool_anomaly(&mut self, args: &[&str]) {
        let Some(&col) = args.first() else {
            "Usage: :anomaly <col> [threshold]".clone_into(&mut self.status);
            return;
        };
        let threshold = args
            .get(1)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(3.5);
        let vals = match column_numbers(&self.sheet, col) {
            Ok(v) => v,
            Err(err) => {
                self.status = format!("Anomaly error: {err}");
                return;
            }
        };
        match detect_anomalies_mad(&vals, threshold) {
            Ok(rep) => {
                let rows = rep
                    .outliers
                    .iter()
                    .take(200)
                    .map(|&(r, v, z)| {
                        vec![
                            CellEntry::Value(Value::Number(f64::from(
                                u32::try_from(r + 1).unwrap_or(u32::MAX),
                            ))),
                            CellEntry::Value(Value::Number(v)),
                            CellEntry::Value(Value::Number(z)),
                        ]
                    })
                    .collect();
                let tab = Sheet::new(vec!["row".into(), "value".into(), "mod_z".into()], rows);
                self.open_result_tab(
                    &format!("anom_{col}"),
                    tab,
                    &format!("Found {} outliers (MAD={:.3})", rep.outliers.len(), rep.mad),
                );
            }
            Err(err) => self.status = format!("Anomaly error: {err}"),
        }
    }

    fn tool_forecast(&mut self, args: &[&str]) {
        let Some(&col) = args.first() else {
            "Usage: :forecast <col> [steps]".clone_into(&mut self.status);
            return;
        };
        let steps = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(5);
        let vals = match column_numbers(&self.sheet, col) {
            Ok(v) => v,
            Err(err) => {
                self.status = format!("Forecast error: {err}");
                return;
            }
        };
        match holt_linear_forecast(&vals, steps, 0.3, 0.1) {
            Ok(rep) => {
                let rows = rep
                    .forecast
                    .iter()
                    .enumerate()
                    .map(|(i, &p)| {
                        vec![
                            CellEntry::Value(Value::Text(format!("t+{}", i + 1))),
                            CellEntry::Value(Value::Number(p)),
                        ]
                    })
                    .collect();
                let tab = Sheet::new(vec!["step".into(), "forecast".into()], rows);
                self.open_result_tab(
                    &format!("fc_{col}"),
                    tab,
                    &format!("Trend={:.3}, RMSE={:.3}", rep.trend, rep.rmse),
                );
            }
            Err(err) => self.status = format!("Forecast error: {err}"),
        }
    }

    fn tool_pca(&mut self, args: &[&str]) {
        let Some(&spec) = args.first() else {
            "Usage: :pca <c1,c2,...> [k]".clone_into(&mut self.status);
            return;
        };
        let k = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(2);
        let Some((x, rows, dims)) = build_pca_matrix(&self.sheet, spec) else {
            self.status = "PCA error: invalid numeric feature columns".into();
            return;
        };
        match fit_pca(&x, rows, dims, k) {
            Ok(rep) => {
                let out_rows = rep
                    .explained_variance
                    .iter()
                    .zip(&rep.explained_ratio)
                    .enumerate()
                    .map(|(i, (&v, &r))| {
                        vec![
                            CellEntry::Value(Value::Text(format!("PC{}", i + 1))),
                            CellEntry::Value(Value::Number(v)),
                            CellEntry::Value(Value::Number(r * 100.0)),
                        ]
                    })
                    .collect();
                let tab = Sheet::new(
                    vec!["component".into(), "variance".into(), "pct".into()],
                    out_rows,
                );
                self.open_result_tab(
                    "pca",
                    tab,
                    &format!("PCA ({} components)", rep.components.len()),
                );
            }
            Err(err) => self.status = format!("PCA error: {err}"),
        }
    }

    fn tool_hist(&mut self, args: &[&str]) {
        let Some(&col) = args.first() else {
            "Usage: :hist <col> [bins]".clone_into(&mut self.status);
            return;
        };
        let bins_n = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(10);
        let vals = match column_numbers(&self.sheet, col) {
            Ok(v) => v,
            Err(err) => {
                self.status = format!("Histogram error: {err}");
                return;
            }
        };
        match histogram(&vals, bins_n) {
            Ok(bins) => {
                let max_c = bins.iter().map(|b| b.count).max().unwrap_or(1).max(1);
                let out_rows = bins
                    .iter()
                    .map(|b| {
                        let bar = "█".repeat((b.count * 20) / max_c);
                        vec![
                            CellEntry::Value(Value::Text(format!("[{:.2}, {:.2})", b.lo, b.hi))),
                            CellEntry::Value(Value::Number(f64::from(
                                u32::try_from(b.count).unwrap_or(u32::MAX),
                            ))),
                            CellEntry::Value(Value::Text(bar)),
                        ]
                    })
                    .collect();
                let tab = Sheet::new(vec!["range".into(), "count".into(), "bar".into()], out_rows);
                self.open_result_tab(
                    &format!("hist_{col}"),
                    tab,
                    &format!("Histogram ({} bins)", bins.len()),
                );
            }
            Err(err) => self.status = format!("Histogram error: {err}"),
        }
    }
}

fn build_pca_matrix(sheet: &Sheet, spec: &str) -> Option<(Vec<f64>, usize, usize)> {
    let names: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| column_numbers(sheet, c))
        .collect::<Result<_, _>>()
        .ok()?;
    if cols.is_empty() || cols.iter().any(|v| v.len() != cols[0].len()) {
        return None;
    }
    let rows = cols[0].len();
    let dims = cols.len();
    let mut x = Vec::with_capacity(rows * dims);
    for r in 0..rows {
        for c in &cols {
            x.push(c[r]);
        }
    }
    Some((x, rows, dims))
}
