//! Classical CPU machine-learning primitives: preprocessing, metrics,
//! OLS/Ridge linear regression, Logistic Regression, and K-Means clustering.

pub mod automl;
pub mod gbdt;
pub mod kmeans;
pub mod models;
pub mod timeseries;

use crate::error::{AppError, AppResult};
use crate::num::ops::{mean, std_dev};

pub use kmeans::{KMeansModel, fit_kmeans};
pub use models::{LinearModel, LogisticModel, fit_logistic, fit_ridge};

/// Feature standardization parameters (`mean`, `std`) per column.
#[derive(Debug, Clone, PartialEq)]
pub struct StandardScaler {
    pub means: Vec<f64>,
    pub stds: Vec<f64>,
}

impl StandardScaler {
    /// Fit per-column mean and standard deviation on row-major `x (n x d)`.
    pub fn fit(x: &[f64], n: usize, d: usize) -> AppResult<Self> {
        check_matrix(x, n, d)?;
        let mut means = Vec::with_capacity(d);
        let mut stds = Vec::with_capacity(d);
        let mut col = Vec::with_capacity(n);
        for j in 0..d {
            col.clear();
            for i in 0..n {
                col.push(x[i * d + j]);
            }
            means.push(mean(&col));
            let s = std_dev(&col);
            stds.push(if s == 0.0 { 1.0 } else { s });
        }
        Ok(Self { means, stds })
    }

    /// Standardize row-major `x (n x d)` using fitted parameters.
    pub fn transform(&self, x: &[f64], n: usize, d: usize) -> AppResult<Vec<f64>> {
        check_matrix(x, n, d)?;
        if d != self.means.len() {
            return Err(AppError::InvalidInput(
                "scaler feature count mismatch".to_owned(),
            ));
        }
        let mut out = Vec::with_capacity(x.len());
        for i in 0..n {
            for j in 0..d {
                out.push((x[i * d + j] - self.means[j]) / self.stds[j]);
            }
        }
        Ok(out)
    }
}

/// Deterministic train/test index split using an LCG shuffle (zero deps).
pub fn train_test_split(n: usize, test_frac: f64, seed: u64) -> (Vec<usize>, Vec<usize>) {
    let mut idxs: Vec<usize> = (0..n).collect();
    let mut state = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    for i in (1..n).rev() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let j = usize::try_from(state >> 32).unwrap_or(0) % (i + 1);
        idxs.swap(i, j);
    }
    let frac = test_frac.clamp(0.0, 0.99);
    let mut n_test = 0_usize;
    let nf = usize_f64(n);
    while n_test < n && usize_f64(n_test) < nf * frac {
        n_test += 1;
    }
    let test = idxs[..n_test].to_vec();
    let train = idxs[n_test..].to_vec();
    (train, test)
}

/// Coefficient of determination (`R^2`).
pub fn r2_score(y_true: &[f64], y_pred: &[f64]) -> AppResult<f64> {
    check_pair(y_true, y_pred)?;
    let ym = mean(y_true);
    let ss_res: f64 = y_true
        .iter()
        .zip(y_pred)
        .map(|(a, b)| (a - b) * (a - b))
        .sum();
    let ss_tot: f64 = y_true.iter().map(|a| (a - ym) * (a - ym)).sum();
    if ss_tot == 0.0 {
        Ok(1.0)
    } else {
        Ok(1.0 - ss_res / ss_tot)
    }
}

/// Root mean squared error.
pub fn rmse(y_true: &[f64], y_pred: &[f64]) -> AppResult<f64> {
    check_pair(y_true, y_pred)?;
    if y_true.is_empty() {
        return Ok(0.0);
    }
    let mse: f64 = y_true
        .iter()
        .zip(y_pred)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f64>()
        / usize_f64(y_true.len());
    Ok(mse.sqrt())
}

/// Mean absolute error.
pub fn mae(y_true: &[f64], y_pred: &[f64]) -> AppResult<f64> {
    check_pair(y_true, y_pred)?;
    if y_true.is_empty() {
        return Ok(0.0);
    }
    Ok(y_true
        .iter()
        .zip(y_pred)
        .map(|(a, b)| (a - b).abs())
        .sum::<f64>()
        / usize_f64(y_true.len()))
}

/// Binary classification accuracy in `[0.0, 1.0]`.
pub fn accuracy(y_true: &[f64], y_pred: &[f64]) -> AppResult<f64> {
    check_pair(y_true, y_pred)?;
    if y_true.is_empty() {
        return Ok(0.0);
    }
    let hits = y_true
        .iter()
        .zip(y_pred)
        .filter(|&(a, b)| (*a >= 0.5) == (*b >= 0.5))
        .count();
    Ok(usize_f64(hits) / usize_f64(y_true.len()))
}

pub(crate) fn check_matrix(x: &[f64], n: usize, d: usize) -> AppResult<()> {
    if x.len() != n.saturating_mul(d) {
        return Err(AppError::InvalidInput(format!(
            "expected {n}x{d} matrix, got {} elements",
            x.len()
        )));
    }
    Ok(())
}

fn check_pair(a: &[f64], b: &[f64]) -> AppResult<()> {
    if a.len() != b.len() {
        return Err(AppError::InvalidInput("metric length mismatch".to_owned()));
    }
    Ok(())
}

pub(crate) fn usize_f64(n: usize) -> f64 {
    // ALLOW: sample/feature counts fit cleanly in f64 mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}
