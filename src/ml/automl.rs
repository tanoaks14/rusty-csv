//! One-command `AutoML` regression leaderboard comparing `OLS`, `Ridge`, and `GBDT`.

use std::fmt::Write as _;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::ml::gbdt::fit_gbdt;
use crate::ml::{fit_ridge, mae, r2_score, rmse, train_test_split};

const MAX_AUTOML_ROWS: usize = 50_000;
const MAX_AUTO_FEATURES: usize = 16;

/// Test-set evaluation metrics for one candidate model.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelScore {
    pub name: String,
    pub r2: f64,
    pub rmse: f64,
    pub mae: f64,
}

/// Complete `AutoML` leaderboard and normalized `GBDT` feature importances.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoMlReport {
    pub target: String,
    pub features: Vec<String>,
    pub train_rows: usize,
    pub test_rows: usize,
    pub leaderboard: Vec<ModelScore>,
    pub importances: Vec<(String, f64)>,
}

/// Run an 80/20 benchmark of `OLS`, `Ridge (L2=1.0)`, and `GBDT (25 trees)`.
pub fn run_automl(
    sheet: &Sheet,
    target_col: &str,
    feature_cols: Option<&[&str]>,
) -> AppResult<AutoMlReport> {
    let target_idx = sheet.find_column(target_col)?;
    let feat_idxs = resolve_features(sheet, target_idx, feature_cols)?;
    let features: Vec<String> = feat_idxs
        .iter()
        .map(|&i| sheet.headers()[i].clone())
        .collect();
    let (x, y, rows) = extract_sampled_xy(sheet, &feat_idxs, target_idx)?;
    let dims = feat_idxs.len();
    let (train_idx, test_idx) = train_test_split(rows, 0.2, 42);
    let (train_x, train_y) = gather(&x, &y, dims, &train_idx);
    let (test_x, test_y) = gather(&x, &y, dims, &test_idx);
    let mut leaderboard = Vec::with_capacity(3);
    if let Ok(ols) = fit_ridge(&train_x, &train_y, train_idx.len(), dims, 0.0) {
        let preds = ols.predict(&test_x, test_idx.len(), dims);
        leaderboard.push(score("OLS Linear", &test_y, &preds)?);
    }
    if let Ok(ridge) = fit_ridge(&train_x, &train_y, train_idx.len(), dims, 1.0) {
        let preds = ridge.predict(&test_x, test_idx.len(), dims);
        leaderboard.push(score("Ridge (L2=1.0)", &test_y, &preds)?);
    }
    let gbdt = fit_gbdt(&train_x, &train_y, train_idx.len(), dims, 25)?;
    let g_preds = gbdt.predict(&test_x, test_idx.len(), dims);
    leaderboard.push(score("GBDT (25 trees)", &test_y, &g_preds)?);
    leaderboard.sort_by(|a, b| b.r2.total_cmp(&a.r2));
    let mut importances: Vec<(String, f64)> = features
        .iter()
        .cloned()
        .zip(gbdt.feature_importances)
        .map(|(n, v)| (n, v * 100.0))
        .collect();
    importances.sort_by(|a, b| b.1.total_cmp(&a.1));
    Ok(AutoMlReport {
        target: sheet.headers()[target_idx].clone(),
        features,
        train_rows: train_idx.len(),
        test_rows: test_idx.len(),
        leaderboard,
        importances,
    })
}

fn score(name: &str, y_true: &[f64], y_pred: &[f64]) -> AppResult<ModelScore> {
    Ok(ModelScore {
        name: name.to_owned(),
        r2: r2_score(y_true, y_pred)?,
        rmse: rmse(y_true, y_pred)?,
        mae: mae(y_true, y_pred)?,
    })
}

fn resolve_features(
    sheet: &Sheet,
    target_idx: usize,
    explicit: Option<&[&str]>,
) -> AppResult<Vec<usize>> {
    if let Some(names) = explicit {
        let idxs: Vec<usize> = names
            .iter()
            .map(|n| sheet.find_column(n))
            .collect::<AppResult<_>>()?;
        if idxs.is_empty() {
            return Err(AppError::InvalidInput(
                "need at least 1 feature column".into(),
            ));
        }
        return Ok(idxs);
    }
    let sample = sheet.nrows().min(100);
    let mut out = Vec::new();
    for c in 0..sheet.ncols() {
        if c == target_idx {
            continue;
        }
        let num_hits = (0..sample)
            .filter(|&r| matches!(sheet.get(c, r), Some(CellEntry::Value(Value::Number(n))) if n.is_finite()))
            .count();
        if sample > 0 && num_hits * 2 >= sample {
            out.push(c);
            if out.len() >= MAX_AUTO_FEATURES {
                break;
            }
        }
    }
    if out.is_empty() {
        return Err(AppError::InvalidInput(
            "no numeric feature columns found for AutoML".into(),
        ));
    }
    Ok(out)
}

fn extract_sampled_xy(
    sheet: &Sheet,
    feat_idxs: &[usize],
    target_idx: usize,
) -> AppResult<(Vec<f64>, Vec<f64>, usize)> {
    let nrows = sheet.nrows();
    let step = (nrows / MAX_AUTOML_ROWS).max(1);
    let mut x = Vec::with_capacity((nrows / step + 1) * feat_idxs.len());
    let mut y = Vec::with_capacity(nrows / step + 1);
    for r in (0..nrows).step_by(step) {
        let Some(CellEntry::Value(Value::Number(tv))) = sheet.get(target_idx, r) else {
            continue;
        };
        if !tv.is_finite() {
            continue;
        }
        let start_len = x.len();
        let mut ok = true;
        for &c in feat_idxs {
            match sheet.get(c, r) {
                Some(CellEntry::Value(Value::Number(v))) if v.is_finite() => x.push(*v),
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            y.push(*tv);
        } else {
            x.truncate(start_len);
        }
    }
    if y.len() < 10 {
        return Err(AppError::InvalidInput(
            "AutoML requires at least 10 complete numeric rows".into(),
        ));
    }
    let count = y.len();
    Ok((x, y, count))
}

fn gather(x: &[f64], y: &[f64], dims: usize, idxs: &[usize]) -> (Vec<f64>, Vec<f64>) {
    let mut ox = Vec::with_capacity(idxs.len() * dims);
    let mut oy = Vec::with_capacity(idxs.len());
    for &i in idxs {
        ox.extend_from_slice(&x[i * dims..(i + 1) * dims]);
        oy.push(y[i]);
    }
    (ox, oy)
}

/// Format an [`AutoMlReport`] as a compact terminal/modal leaderboard.
pub fn format_automl_report(rep: &AutoMlReport) -> String {
    let mut out = format!(
        "AutoML Leaderboard (target={}, train={}, test={})\n",
        rep.target, rep.train_rows, rep.test_rows
    );
    let _ = writeln!(
        out,
        "  {:<18} {:>9} {:>10} {:>10}",
        "Model", "R²", "RMSE", "MAE"
    );
    for (rank, m) in rep.leaderboard.iter().enumerate() {
        let star = if rank == 0 { "★" } else { " " };
        let _ = writeln!(
            out,
            "{star} {:<18} {:>9.4} {:>10.4} {:>10.4}",
            m.name, m.r2, m.rmse, m.mae
        );
    }
    out.push_str("\nFeature Importances (GBDT):\n");
    let max_imp = rep.importances.first().map_or(1.0, |p| p.1.max(1e-6));
    for (name, pct) in &rep.importances {
        // ALLOW: bounded bar length 0..=20.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bar_len = ((pct / max_imp) * 20.0).round() as usize;
        let _ = writeln!(out, "  {name:<16} {pct:>6.2}%  {}", "█".repeat(bar_len));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{format_automl_report, run_automl};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn automl_ranks_gbdt_over_ols_on_quadratic() -> AppResult<()> {
        let mut s = Sheet::new(vec!["x".into(), "y".into()], vec![]);
        for i in 0..80_usize {
            let fi = f64::from(u32::try_from(i).unwrap_or(0));
            let xv = (fi - 40.0) / 10.0;
            s.set_input(&format!("A{}", i + 1), &format!("{xv:.3}"))?;
            s.set_input(&format!("B{}", i + 1), &format!("{:.3}", xv * xv))?;
        }
        let rep = run_automl(&s, "y", None)?;
        assert_eq!(rep.leaderboard.len(), 3);
        assert_eq!(rep.leaderboard[0].name, "GBDT (25 trees)");
        assert!(format_automl_report(&rep).contains("★ GBDT"));
        Ok(())
    }
}
