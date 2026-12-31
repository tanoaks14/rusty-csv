//! CLI handlers for `v0.8.0`–`v1.1.0` analytics: `sql`, `anomaly`, `forecast`,
//! `pca`, `hist`, `eda`, `freq`, `rolling`, `plot`, `automl`.

use std::fmt::Write as _;
use std::path::Path;

use crate::analytics::column_numbers;
use crate::error::{AppError, AppResult};
use crate::grid::{GridView, render_grid};
use crate::ml::timeseries::{
    detect_anomalies_mad, fit_pca, format_histogram_unicode, histogram, holt_linear_forecast,
};
use crate::ops::load_sheet;
use crate::sql::query_sheet;

/// Dispatch `rusty-csv <sql|anomaly|forecast|pca|hist|eda|freq|rolling> ...`.
pub(crate) fn run_v4(cmd: &str, args: &[String]) -> AppResult<String> {
    match cmd {
        "sql" => run_sql(args),
        "anomaly" => run_anomaly(args),
        "forecast" => run_forecast(args),
        "pca" => run_pca(args),
        "hist" => run_hist(args),
        "eda" => run_eda(args),
        "freq" => run_freq(args),
        "rolling" => run_rolling(args),
        "plot" => run_plot(args),
        "automl" => run_automl_cli(args),
        other => Err(AppError::InvalidInput(format!("unknown command '{other}'"))),
    }
}

fn run_plot(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let kind = req(args, 1, "line|scatter|box|bar")?;
    let col1 = req(args, 2, "col1")?;
    match kind.to_ascii_lowercase().as_str() {
        "line" => crate::braille::render_braille_line(
            &format!("Line: {col1}"),
            &column_numbers(&sheet, col1)?,
        ),
        "box" => crate::braille::render_braille_box(
            &format!("Box: {col1}"),
            &column_numbers(&sheet, col1)?,
        ),
        "scatter" => {
            let col2 = req(args, 3, "y_col")?;
            crate::braille::render_braille_scatter(
                &format!("Scatter: {col2} vs {col1}"),
                &column_numbers(&sheet, col1)?,
                &column_numbers(&sheet, col2)?,
            )
        }
        "bar" => {
            let (_, items) = crate::analytics_v1::value_counts(&sheet, col1, 12)?;
            let pairs: Vec<(String, f64)> = items
                .into_iter()
                .map(|i| {
                    (
                        i.value,
                        f64::from(u32::try_from(i.count).unwrap_or(u32::MAX)),
                    )
                })
                .collect();
            crate::braille::render_braille_bar(&format!("Bar: {col1}"), &pairs)
        }
        other => Err(AppError::InvalidInput(format!(
            "unknown plot kind '{other}' (use line, scatter, box, bar)"
        ))),
    }
}

fn run_automl_cli(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let target = req(args, 1, "target_col")?;
    let feats: Option<Vec<&str>> = args.get(2).map(|s| {
        s.split(',')
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .collect()
    });
    let rep = crate::ml::automl::run_automl(&sheet, target, feats.as_deref())?;
    Ok(crate::ml::automl::format_automl_report(&rep))
}

fn run_eda(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    crate::analytics_v1::auto_eda(&sheet)
}

fn run_freq(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "column")?;
    let top = flag_usize(args, "--top", 20)?;
    let (total, items) = crate::analytics_v1::value_counts(&sheet, col, top)?;
    Ok(crate::analytics_v1::format_value_counts(col, total, &items))
}

fn run_rolling(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "column")?;
    let window = req(args, 2, "window")?
        .parse::<usize>()
        .map_err(|_| AppError::InvalidInput("window must be an integer >= 2".into()))?;
    let op = args
        .iter()
        .position(|a| a == "--op")
        .and_then(|p| args.get(p + 1))
        .map_or("mean", String::as_str);
    let vals = column_numbers(&sheet, col)?;
    let rep = crate::analytics_v1::rolling_stats(&vals, window, op)?;
    Ok(format!(
        "Rolling {}({col}, w={}): count={} min={:.4} max={:.4} mean={:.4}\n  head={:?}\n  tail={:?}\n",
        rep.op, rep.window, rep.count, rep.min, rep.max, rep.mean, rep.head, rep.tail
    ))
}

fn run_sql(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let query = req(args, 1, "SELECT ...")?;
    let res = query_sheet(&sheet, query)?;
    Ok(render_grid(&res, &GridView::default()))
}

fn run_anomaly(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "column")?;
    let threshold = flag_f64(args, "--threshold", 3.5)?;
    let top = flag_usize(args, "--top", 20)?;
    let vals = column_numbers(&sheet, col)?;
    let rep = detect_anomalies_mad(&vals, threshold)?;
    let mut out = format!(
        "MAD Anomaly Detection ({col}): median={:.4}, MAD={:.4}, threshold={:.2}, outliers={}\n",
        rep.median,
        rep.mad,
        rep.threshold,
        rep.outliers.len()
    );
    for (row, val, score) in rep.outliers.iter().take(top) {
        let _ = writeln!(
            out,
            "  row {:>8}  value={val:>12.4}  mod_z={score:>8.3}",
            row + 1
        );
    }
    Ok(out)
}

fn run_forecast(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "column")?;
    let steps = flag_usize(args, "--steps", 5)?;
    let alpha = flag_f64(args, "--alpha", 0.3)?;
    let beta = flag_f64(args, "--beta", 0.1)?;
    let vals = column_numbers(&sheet, col)?;
    let rep = holt_linear_forecast(&vals, steps, alpha, beta)?;
    let mut out = format!(
        "Holt Linear Forecast ({col}): last={:.4}, trend={:.4}, RMSE={:.4}\n",
        rep.fitted_last, rep.trend, rep.rmse
    );
    for (i, pred) in rep.forecast.iter().enumerate() {
        let _ = writeln!(out, "  t+{:<4} = {pred:.4}", i + 1);
    }
    Ok(out)
}

fn run_pca(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let spec = req(args, 1, "c1,c2,...")?;
    let k = flag_usize(args, "--components", 2)?;
    let names: Vec<&str> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| column_numbers(&sheet, c))
        .collect::<AppResult<_>>()?;
    let rows = cols.first().map_or(0, Vec::len);
    if names.is_empty() || rows == 0 || cols.iter().any(|c| c.len() != rows) {
        return Err(AppError::InvalidInput(
            "feature columns must be non-empty with equal numeric lengths".into(),
        ));
    }
    let dims = cols.len();
    let mut x = Vec::with_capacity(rows * dims);
    for r in 0..rows {
        for c in &cols {
            x.push(c[r]);
        }
    }
    let rep = fit_pca(&x, rows, dims, k)?;
    let mut out = format!(
        "PCA ({}, rows={rows}, components={})\n",
        names.join(","),
        rep.components.len()
    );
    for (i, (var, ratio)) in rep
        .explained_variance
        .iter()
        .zip(&rep.explained_ratio)
        .enumerate()
    {
        let _ = writeln!(
            out,
            "  PC{}: variance={var:.4} ({:.2}%)",
            i + 1,
            ratio * 100.0
        );
    }
    Ok(out)
}

fn run_hist(args: &[String]) -> AppResult<String> {
    let sheet = load_sheet(Path::new(req(args, 0, "file")?))?;
    let col = req(args, 1, "column")?;
    let bins_n = flag_usize(args, "--bins", 10)?;
    let vals = column_numbers(&sheet, col)?;
    let bins = histogram(&vals, bins_n)?;
    Ok(format_histogram_unicode(col, &bins))
}

fn req<'a>(args: &'a [String], idx: usize, name: &str) -> AppResult<&'a str> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required argument <{name}>")))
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
        .map_err(|_| AppError::InvalidInput(format!("{flag} must be a positive integer")))
}
