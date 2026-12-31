//! CLI handlers for `rusty-csv np ...` and `rusty-csv ml ...`.

use std::fmt::Write as _;
use std::path::Path;

use crate::domain::address::col_to_index;
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::ml::{accuracy, fit_logistic, fit_ridge, mae, r2_score, rmse};
use crate::num::npy::{NpyArray, write_npz};
use crate::num::ops::{corr_matrix, zscore};
use crate::ops::load_table;

/// Dispatch `rusty-csv np <subcmd> ...`.
pub(crate) fn run_np(args: &[String]) -> AppResult<String> {
    let sub = req(args, 0, "np subcommand (corr|zscore|export-npz)")?;
    let table = load_table(Path::new(req(args, 1, "file")?))?;
    match sub {
        "corr" => np_corr(&table, req(args, 2, "cols")?),
        "zscore" => {
            let col = req(args, 2, "col")?;
            let zs = zscore(&extract_col_f64(&table, col)?);
            let preview: Vec<String> = zs.iter().take(12).map(|v| format!("{v:.4}")).collect();
            Ok(format!(
                "zscore({col}) [showing {} of {}]: {}\n",
                preview.len(),
                zs.len(),
                preview.join(", ")
            ))
        }
        "export-npz" => np_export_npz(&table, Path::new(req(args, 2, "out.npz")?)),
        other => Err(AppError::InvalidInput(format!(
            "unknown np subcommand '{other}' (use corr, zscore, export-npz)"
        ))),
    }
}

fn np_corr(table: &Table, spec: &str) -> AppResult<String> {
    let names: Vec<&str> = spec.split(',').collect();
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| extract_col_f64(table, c))
        .collect::<AppResult<_>>()?;
    let refs: Vec<&[f64]> = cols.iter().map(Vec::as_slice).collect();
    let mat = corr_matrix(&refs)?;
    let mut out = format!("Correlation Matrix ({})\n{:>12}", names.join(", "), "");
    for n in &names {
        let _ = write!(out, " {n:>10}");
    }
    out.push('\n');
    for (i, n) in names.iter().enumerate() {
        let _ = write!(out, "{n:>12}");
        for &v in &mat[i] {
            let _ = write!(out, " {v:>10.4}");
        }
        out.push('\n');
    }
    Ok(out)
}

fn np_export_npz(table: &Table, out_path: &Path) -> AppResult<String> {
    let mut arrays: Vec<(String, NpyArray)> = Vec::new();
    for (def, col) in table.schema().columns().iter().zip(table.columns()) {
        match col {
            ColumnData::Int(v) => {
                let vals: Vec<f64> = v.iter().copied().map(i64_to_f64).collect();
                arrays.push((def.name.clone(), NpyArray::f64_1d(vals)));
            }
            ColumnData::Float(v) => {
                arrays.push((def.name.clone(), NpyArray::f64_1d(v.clone())));
            }
            _ => {}
        }
    }
    if arrays.is_empty() {
        return Err(AppError::InvalidInput(
            "no numeric columns to export".to_owned(),
        ));
    }
    let refs: Vec<(&str, &NpyArray)> = arrays.iter().map(|(n, a)| (n.as_str(), a)).collect();
    write_npz(out_path, &refs)?;
    Ok(format!(
        "Saved {} numeric array(s) to {}\n",
        refs.len(),
        out_path.display()
    ))
}

/// Dispatch `rusty-csv ml <subcmd> ...`.
pub(crate) fn run_ml(args: &[String]) -> AppResult<String> {
    let sub = req(args, 0, "ml subcommand (ols|ridge|logistic|kmeans|bench)")?;
    if sub == "bench" {
        let size = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1024);
        return crate::gpu::benchmark_gpu_vs_cpu(size, size, size);
    }
    let table = load_table(Path::new(req(args, 1, "file")?))?;
    let feat_names: Vec<&str> = req(args, 2, "feature_cols")?.split(',').collect();
    let (x, n, d) = build_feature_matrix(&table, &feat_names)?;
    match sub {
        "ols" | "ridge" => ml_linear(&table, sub, &feat_names, (&x, n, d), args),
        "logistic" => ml_logistic(&table, (&x, n, d), args),
        "kmeans" => ml_kmeans(&x, n, d, req(args, 3, "k")?, args.get(4..).unwrap_or(&[])),
        other => Err(AppError::InvalidInput(format!(
            "unknown ml subcommand '{other}' (use ols, ridge, logistic, kmeans, bench)"
        ))),
    }
}

fn ml_linear(
    table: &Table,
    sub: &str,
    feat_names: &[&str],
    mat: (&[f64], usize, usize),
    args: &[String],
) -> AppResult<String> {
    let (x, n, d) = mat;
    let y_col = req(args, 3, "target_col")?;
    let y = extract_col_f64(table, y_col)?;
    let lambda = if sub == "ridge" {
        args.get(4)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(1.0)
    } else {
        0.0
    };
    let model = fit_ridge(x, &y, n, d, lambda)?;
    let preds = model.predict(x, n, d);
    let mut out = format!(
        "{sub}(lambda={lambda}) target={y_col} n={n}\n  intercept: {:.6}\n",
        model.intercept
    );
    for (name, w) in feat_names.iter().zip(&model.weights) {
        let _ = writeln!(out, "  {name}: {w:.6}");
    }
    let _ = writeln!(
        out,
        "  R2={:.4}  RMSE={:.4}  MAE={:.4}",
        r2_score(&y, &preds)?,
        rmse(&y, &preds)?,
        mae(&y, &preds)?
    );
    Ok(out)
}

fn ml_logistic(table: &Table, mat: (&[f64], usize, usize), args: &[String]) -> AppResult<String> {
    let (x, n, d) = mat;
    let y_col = req(args, 3, "target_col")?;
    let y = extract_col_f64(table, y_col)?;
    let epochs = args
        .get(4)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(300);
    let model = fit_logistic(x, &y, (n, d), 0.1, epochs)?;
    let probs = model.predict_proba(x, n, d);
    let acc = accuracy(&y, &probs)?;
    Ok(format!(
        "logistic target={y_col} n={n} epochs={epochs}\n  intercept: {:.6}\n  weights: {:?}\n  accuracy: {:.4}\n",
        model.intercept, model.weights, acc
    ))
}

fn ml_kmeans(x: &[f64], n: usize, d: usize, k_str: &str, extra: &[String]) -> AppResult<String> {
    let k = k_str
        .parse::<usize>()
        .map_err(|_| AppError::InvalidInput("invalid k".to_owned()))?;
    let device_arg = if extra.first().map(String::as_str) == Some("--device") {
        extra.get(1).map_or("auto", String::as_str)
    } else {
        "auto"
    };
    let use_gpu = match device_arg {
        "gpu" => true,
        "cpu" => false,
        _ => n.saturating_mul(k) >= 65_536 && crate::gpu::gpu_enabled(),
    };
    let (model, used) = crate::ml::kmeans::fit_kmeans_device(x, n, d, k, use_gpu)?;
    let mut counts = vec![0_usize; k];
    for label in model.predict(x, n) {
        counts[label] += 1;
    }
    Ok(format!(
        "kmeans k={k} n={n} device={used} inertia={:.4}\n  cluster_sizes: {counts:?}\n",
        model.inertia
    ))
}

fn build_feature_matrix(table: &Table, names: &[&str]) -> AppResult<(Vec<f64>, usize, usize)> {
    let cols: Vec<Vec<f64>> = names
        .iter()
        .map(|c| extract_col_f64(table, c))
        .collect::<AppResult<_>>()?;
    let n = table.nrows();
    let d = cols.len();
    let mut x = Vec::with_capacity(n * d);
    for r in 0..n {
        for col in &cols {
            x.push(col[r]);
        }
    }
    Ok((x, n, d))
}

fn extract_col_f64(table: &Table, selector: &str) -> AppResult<Vec<f64>> {
    let schema_cols = table.schema().columns();
    let idx = schema_cols
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
        .or_else(|| col_to_index(selector).filter(|&i| i < schema_cols.len()))
        .ok_or_else(|| AppError::InvalidInput(format!("unknown column '{selector}'")))?;
    match &table.columns()[idx] {
        ColumnData::Int(v) => Ok(v.iter().copied().map(i64_to_f64).collect()),
        ColumnData::Float(v) => Ok(v.clone()),
        ColumnData::Bool(v) => Ok(v.iter().map(|&b| if b { 1.0 } else { 0.0 }).collect()),
        _ => Err(AppError::InvalidInput(format!(
            "column '{selector}' is not numeric"
        ))),
    }
}

fn i64_to_f64(v: i64) -> f64 {
    // ALLOW: numeric ML/NumPy conversion uses f64.
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

fn req<'a>(args: &'a [String], idx: usize, name: &str) -> AppResult<&'a str> {
    args.get(idx)
        .map(String::as_str)
        .ok_or_else(|| AppError::InvalidInput(format!("missing required argument <{name}>")))
}
