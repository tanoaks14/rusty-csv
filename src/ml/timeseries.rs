//! Time-series forecasting (`Holt` double exponential smoothing), `MAD`
//! modified z-score anomaly detection, `PCA` dimensionality reduction, and
//! Unicode histograms.

use std::fmt::Write as _;

use crate::error::{AppError, AppResult};
use crate::ml::{StandardScaler, check_matrix, usize_f64};
use crate::num::ops::{mean, std_dev};

/// Result of modified z-score (`MAD`) anomaly detection.
#[derive(Debug, Clone, PartialEq)]
pub struct AnomalyReport {
    pub median: f64,
    pub mad: f64,
    pub threshold: f64,
    /// `(0-based row index, value, score)` sorted by `|score|` descending.
    pub outliers: Vec<(usize, f64, f64)>,
}

/// Result of `Holt` linear trend double exponential smoothing.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastReport {
    pub alpha: f64,
    pub beta: f64,
    pub rmse: f64,
    pub fitted_last: f64,
    pub trend: f64,
    pub forecast: Vec<f64>,
}

/// Result of `PCA` via covariance eigendecomposition (deflated power iteration).
#[derive(Debug, Clone, PartialEq)]
pub struct PcaReport {
    pub explained_variance: Vec<f64>,
    pub explained_ratio: Vec<f64>,
    pub components: Vec<Vec<f64>>,
    pub projected_preview: Vec<Vec<f64>>,
}

/// One bucket of a numeric histogram.
#[derive(Debug, Clone, PartialEq)]
pub struct HistogramBin {
    pub lo: f64,
    pub hi: f64,
    pub count: usize,
}

fn median_of(vals: &[f64]) -> f64 {
    let mut sorted = vals.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        f64::midpoint(sorted[mid - 1], sorted[mid])
    } else {
        sorted[mid]
    }
}

/// Detect anomalies using modified z-score `0.6745 * (x - median) / MAD`,
/// falling back to standard z-score when `MAD == 0` and `std > 0`.
pub fn detect_anomalies_mad(values: &[f64], threshold: f64) -> AppResult<AnomalyReport> {
    if values.is_empty() || !threshold.is_finite() || threshold <= 0.0 {
        return Err(AppError::InvalidInput(
            "values must be non-empty and threshold > 0".into(),
        ));
    }
    let med = median_of(values);
    let abs_devs: Vec<f64> = values.iter().map(|v| (v - med).abs()).collect();
    let mad = median_of(&abs_devs);
    let (center, scale, factor) = if mad > 0.0 {
        (med, mad, 0.6745)
    } else {
        let s = std_dev(values);
        if s == 0.0 {
            return Ok(AnomalyReport {
                median: med,
                mad: 0.0,
                threshold,
                outliers: Vec::new(),
            });
        }
        (mean(values), s, 1.0)
    };
    let mut outliers: Vec<(usize, f64, f64)> = values
        .iter()
        .enumerate()
        .filter_map(|(idx, &v)| {
            let score = factor * (v - center) / scale;
            (score.abs() > threshold).then_some((idx, v, score))
        })
        .collect();
    outliers.sort_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
    Ok(AnomalyReport {
        median: med,
        mad,
        threshold,
        outliers,
    })
}

/// Fit `Holt` double exponential smoothing and forecast `steps` periods ahead.
pub fn holt_linear_forecast(
    values: &[f64],
    steps: usize,
    alpha: f64,
    beta: f64,
) -> AppResult<ForecastReport> {
    if values.len() < 2 {
        return Err(AppError::InvalidInput(
            "forecast requires at least 2 numeric observations".into(),
        ));
    }
    if steps == 0 || steps > 1000 || !(0.0..=1.0).contains(&alpha) || !(0.0..=1.0).contains(&beta) {
        return Err(AppError::InvalidInput(
            "steps must be 1..=1000 and alpha/beta in [0, 1]".into(),
        ));
    }
    let mut level = values[0];
    let mut trend = values[1] - values[0];
    let mut sq_err = 0.0;
    for &y in &values[1..] {
        let pred = level + trend;
        let err = y - pred;
        sq_err += err * err;
        let prev_level = level;
        level = alpha * y + (1.0 - alpha) * pred;
        trend = beta * (level - prev_level) + (1.0 - beta) * trend;
    }
    let rmse = (sq_err / usize_f64(values.len() - 1)).sqrt();
    let forecast = (1..=steps).map(|h| level + usize_f64(h) * trend).collect();
    Ok(ForecastReport {
        alpha,
        beta,
        rmse,
        fitted_last: level,
        trend,
        forecast,
    })
}

/// Fit standardized `PCA` via covariance matrix + deflated power iteration.
pub fn fit_pca(x: &[f64], rows: usize, dims: usize, k: usize) -> AppResult<PcaReport> {
    check_matrix(x, rows, dims)?;
    if rows < 2 || dims == 0 || k == 0 {
        return Err(AppError::InvalidInput(
            "PCA requires rows >= 2, dims >= 1, and components >= 1".into(),
        ));
    }
    let k_eff = k.min(dims);
    let scaler = StandardScaler::fit(x, rows, dims)?;
    let z = scaler.transform(x, rows, dims)?;
    let mut work = cov_matrix(&z, rows, dims);
    let trace: f64 = (0..dims).map(|i| work[i * dims + i]).sum();
    let mut explained_variance = Vec::with_capacity(k_eff);
    let mut components = Vec::with_capacity(k_eff);
    for comp_idx in 0..k_eff {
        let (eigval, eigvec) = power_iteration(&work, dims, comp_idx);
        explained_variance.push(eigval.max(0.0));
        for i in 0..dims {
            for j in 0..dims {
                work[i * dims + j] -= eigval * eigvec[i] * eigvec[j];
            }
        }
        components.push(eigvec);
    }
    let denom = if trace > 0.0 { trace } else { 1.0 };
    let explained_ratio = explained_variance.iter().map(|v| v / denom).collect();
    let preview_rows = rows.min(5);
    let mut projected_preview = Vec::with_capacity(preview_rows);
    for r in 0..preview_rows {
        let row = &z[r * dims..(r + 1) * dims];
        let proj = components
            .iter()
            .map(|c| row.iter().zip(c).map(|(a, b)| a * b).sum())
            .collect();
        projected_preview.push(proj);
    }
    Ok(PcaReport {
        explained_variance,
        explained_ratio,
        components,
        projected_preview,
    })
}

fn cov_matrix(z: &[f64], rows: usize, dims: usize) -> Vec<f64> {
    let mut cov = vec![0.0; dims * dims];
    let inv_n = 1.0 / usize_f64(rows - 1);
    for r in 0..rows {
        let row = &z[r * dims..(r + 1) * dims];
        for i in 0..dims {
            let ri = row[i];
            for j in i..dims {
                cov[i * dims + j] += ri * row[j];
            }
        }
    }
    for i in 0..dims {
        for j in i..dims {
            let v = cov[i * dims + j] * inv_n;
            cov[i * dims + j] = v;
            cov[j * dims + i] = v;
        }
    }
    cov
}

fn power_iteration(mat: &[f64], d: usize, seed: usize) -> (f64, Vec<f64>) {
    let mut vec: Vec<f64> = (0..d)
        .map(|i| if i == seed % d { 1.0 } else { 0.1 })
        .collect();
    let norm0 = vec.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-12);
    for v in &mut vec {
        *v /= norm0;
    }
    let mut eig = 0.0;
    let mut next = vec![0.0; d];
    for _ in 0..200 {
        for i in 0..d {
            let mut sum = 0.0;
            for j in 0..d {
                sum += mat[i * d + j] * vec[j];
            }
            next[i] = sum;
        }
        let norm = next.iter().map(|v| v * v).sum::<f64>().sqrt();
        if norm < 1e-12 {
            return (0.0, vec);
        }
        let new_eig: f64 = vec.iter().zip(&next).map(|(a, b)| a * b).sum();
        for i in 0..d {
            vec[i] = next[i] / norm;
        }
        if (new_eig - eig).abs() < 1e-10 {
            eig = new_eig;
            break;
        }
        eig = new_eig;
    }
    (eig, vec)
}

/// Compute equal-width histogram bins for `values`.
pub fn histogram(values: &[f64], bins: usize) -> AppResult<Vec<HistogramBin>> {
    if values.is_empty() || bins == 0 || bins > 200 {
        return Err(AppError::InvalidInput(
            "values must be non-empty and bins in 1..=200".into(),
        ));
    }
    let lo = values.iter().copied().reduce(f64::min).unwrap_or(0.0);
    let hi = values.iter().copied().reduce(f64::max).unwrap_or(0.0);
    let span = hi - lo;
    let width = if span == 0.0 {
        1.0
    } else {
        span / usize_f64(bins)
    };
    let mut counts = vec![0_usize; bins];
    for &v in values {
        let idx = if span == 0.0 {
            0
        } else {
            let raw = ((v - lo) / width).floor();
            // ALLOW: raw bounded to [0, bins] before min(bins - 1).
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let i = raw.max(0.0) as usize;
            i.min(bins - 1)
        };
        counts[idx] += 1;
    }
    Ok((0..bins)
        .map(|i| HistogramBin {
            lo: lo + usize_f64(i) * width,
            hi: lo + usize_f64(i + 1) * width,
            count: counts[i],
        })
        .collect())
}

/// Render histogram bins as a compact Unicode horizontal bar chart.
pub fn format_histogram_unicode(col: &str, bins: &[HistogramBin]) -> String {
    let max_c = bins.iter().map(|b| b.count).max().unwrap_or(1).max(1);
    let mut out = format!("Histogram: {col}\n");
    for b in bins {
        let bar_len = (b.count * 24) / max_c;
        let bar = "█".repeat(bar_len);
        let _ = writeln!(out, "[{:>9.2}, {:>9.2}) {:>8} {bar}", b.lo, b.hi, b.count);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{detect_anomalies_mad, fit_pca, histogram, holt_linear_forecast};
    use crate::error::AppResult;

    #[test]
    fn mad_finds_injected_outlier() -> AppResult<()> {
        let data = [10.0, 11.0, 10.5, 9.5, 10.2, 50.0, 9.8];
        let rep = detect_anomalies_mad(&data, 3.5)?;
        assert_eq!(rep.outliers.len(), 1);
        assert_eq!(rep.outliers[0].0, 5);
        Ok(())
    }

    #[test]
    fn holt_recovers_exact_linear_trend() -> AppResult<()> {
        let data = [10.0, 12.0, 14.0, 16.0, 18.0];
        let rep = holt_linear_forecast(&data, 3, 0.5, 0.5)?;
        assert!(rep.rmse < 1e-6);
        assert!((rep.forecast[0] - 20.0).abs() < 1e-6);
        assert!((rep.forecast[2] - 24.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn pca_collinear_explains_all_variance() -> AppResult<()> {
        let x = [1.0, 2.0, 2.0, 4.0, 3.0, 6.0, 4.0, 8.0];
        let rep = fit_pca(&x, 4, 2, 2)?;
        assert!((rep.explained_ratio[0] - 1.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn histogram_counts_sum_to_len() -> AppResult<()> {
        let data = [1.0, 2.0, 2.5, 3.0, 9.0, 10.0];
        let bins = histogram(&data, 4)?;
        assert_eq!(bins.iter().map(|b| b.count).sum::<usize>(), data.len());
        Ok(())
    }
}
