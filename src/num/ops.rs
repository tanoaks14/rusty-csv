//! Fast vectorized NumPy-style CPU operations over contiguous `f64` slices.

use crate::error::{AppError, AppResult};

/// Arithmetic mean of `xs` (returns `0.0` for empty slices).
pub fn mean(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    xs.iter().copied().sum::<f64>() / usize_f64(xs.len())
}

/// Population variance (`ddof = 0`) of `xs`.
pub fn variance(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let m = mean(xs);
    xs.iter().map(|&x| (x - m) * (x - m)).sum::<f64>() / usize_f64(xs.len())
}

/// Population standard deviation (`ddof = 0`) of `xs`.
pub fn std_dev(xs: &[f64]) -> f64 {
    variance(xs).sqrt()
}

/// Standardize `xs` to zero mean and unit variance.
pub fn zscore(xs: &[f64]) -> Vec<f64> {
    let m = mean(xs);
    let s = std_dev(xs);
    if s == 0.0 {
        return vec![0.0; xs.len()];
    }
    xs.iter().map(|&x| (x - m) / s).collect()
}

/// Min-max normalize `xs` into `[0.0, 1.0]`.
pub fn minmax_scale(xs: &[f64]) -> Vec<f64> {
    let (Some(lo), Some(hi)) = (
        xs.iter().copied().reduce(f64::min),
        xs.iter().copied().reduce(f64::max),
    ) else {
        return Vec::new();
    };
    let span = hi - lo;
    if span == 0.0 {
        return vec![0.0; xs.len()];
    }
    xs.iter().map(|&x| (x - lo) / span).collect()
}

/// Cumulative sum (`np.cumsum`).
pub fn cumsum(xs: &[f64]) -> Vec<f64> {
    let mut acc = 0.0;
    let mut out = Vec::with_capacity(xs.len());
    for &x in xs {
        acc += x;
        out.push(acc);
    }
    out
}

/// First discrete difference (`np.diff`).
pub fn diff(xs: &[f64]) -> Vec<f64> {
    xs.windows(2).map(|w| w[1] - w[0]).collect()
}

/// Elementwise `ln(1 + x)` (`np.log1p`).
pub fn log1p(xs: &[f64]) -> Vec<f64> {
    xs.iter().map(|&x| x.ln_1p()).collect()
}

/// Elementwise clamp into `[lo, hi]` (`np.clip`).
pub fn clip(xs: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    xs.iter().map(|&x| x.clamp(lo, hi)).collect()
}

/// O(N) sliding-window rolling mean (leading positions `< window` are `f64::NAN`).
pub fn rolling_mean(xs: &[f64], window: usize) -> AppResult<Vec<f64>> {
    if window == 0 {
        return Err(AppError::InvalidInput(
            "rolling window must be >= 1".to_owned(),
        ));
    }
    let mut out = vec![f64::NAN; xs.len()];
    let mut sum = 0.0;
    let denom = usize_f64(window);
    for (i, &x) in xs.iter().enumerate() {
        sum += x;
        if i >= window {
            sum -= xs[i - window];
        }
        if i + 1 >= window {
            out[i] = sum / denom;
        }
    }
    Ok(out)
}

/// Dot product of two equal-length slices.
pub fn dot(a: &[f64], b: &[f64]) -> AppResult<f64> {
    if a.len() != b.len() {
        return Err(AppError::InvalidInput(
            "dot product length mismatch".to_owned(),
        ));
    }
    Ok(a.iter().zip(b).map(|(&x, &y)| x * y).sum())
}

/// Euclidean L2 norm.
pub fn l2_norm(xs: &[f64]) -> f64 {
    xs.iter().map(|&x| x * x).sum::<f64>().sqrt()
}

/// Pearson correlation coefficient between `a` and `b`.
pub fn pearson_corr(a: &[f64], b: &[f64]) -> AppResult<f64> {
    if a.len() != b.len() {
        return Err(AppError::InvalidInput(
            "correlation length mismatch".to_owned(),
        ));
    }
    if a.is_empty() {
        return Ok(0.0);
    }
    let (ma, mb) = (mean(a), mean(b));
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for (&x, &y) in a.iter().zip(b) {
        let dx = x - ma;
        let dy = y - mb;
        num += dx * dy;
        da += dx * dx;
        db += dy * dy;
    }
    let denom = (da * db).sqrt();
    if denom == 0.0 {
        Ok(0.0)
    } else {
        Ok(num / denom)
    }
}

/// Pairwise Pearson correlation matrix over named numeric columns (`k x k`).
pub fn corr_matrix(cols: &[&[f64]]) -> AppResult<Vec<Vec<f64>>> {
    let k = cols.len();
    let mut mat = vec![vec![0.0; k]; k];
    for i in 0..k {
        mat[i][i] = 1.0;
        for j in (i + 1)..k {
            let r = pearson_corr(cols[i], cols[j])?;
            mat[i][j] = r;
            mat[j][i] = r;
        }
    }
    Ok(mat)
}

/// Cache-friendly row-major matrix multiply `A (rows_a x inner) @ B (inner x cols_b) -> C (rows_a x cols_b)`.
pub fn matmul(
    lhs: &[f64],
    rhs: &[f64],
    rows_a: usize,
    inner: usize,
    cols_b: usize,
) -> AppResult<Vec<f64>> {
    if lhs.len() != rows_a * inner || rhs.len() != inner * cols_b {
        return Err(AppError::InvalidInput(
            "matmul dimension mismatch".to_owned(),
        ));
    }
    let mut out = vec![0.0; rows_a * cols_b];
    for row in 0..rows_a {
        for mid in 0..inner {
            let a_val = lhs[row * inner + mid];
            let b_row = &rhs[mid * cols_b..(mid + 1) * cols_b];
            let c_row = &mut out[row * cols_b..(row + 1) * cols_b];
            for (dst, &bv) in c_row.iter_mut().zip(b_row) {
                *dst += a_val * bv;
            }
        }
    }
    Ok(out)
}

fn usize_f64(n: usize) -> f64 {
    // ALLOW: numerical ops use f64; column counts fit comfortably.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cumsum, diff, dot, l2_norm, matmul, mean, minmax_scale, pearson_corr, rolling_mean,
        std_dev, zscore,
    };
    use crate::error::AppResult;

    #[test]
    fn numpy_vector_and_matrix_ops_match_expected() -> AppResult<()> {
        let xs = [2.0, 4.0, 6.0, 8.0];
        assert!((mean(&xs) - 5.0).abs() < 1e-12);
        assert!((std_dev(&xs) - 5.0_f64.sqrt()).abs() < 1e-12);
        assert!((mean(&zscore(&xs))).abs() < 1e-12);
        assert_eq!(minmax_scale(&xs), vec![0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
        assert_eq!(cumsum(&xs), vec![2.0, 6.0, 12.0, 20.0]);
        assert_eq!(diff(&xs), vec![2.0, 2.0, 2.0]);
        let rm = rolling_mean(&xs, 2)?;
        assert!(rm[0].is_nan());
        assert_eq!(&rm[1..], &[3.0, 5.0, 7.0]);
        assert!((dot(&[1.0, 2.0], &[3.0, 4.0])? - 11.0).abs() < 1e-12);
        assert!((l2_norm(&[3.0, 4.0]) - 5.0).abs() < 1e-12);
        assert!((pearson_corr(&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0])? - 1.0).abs() < 1e-12);
        let c = matmul(&[1.0, 2.0, 3.0, 4.0], &[5.0, 6.0, 7.0, 8.0], 2, 2, 2)?;
        assert_eq!(c, vec![19.0, 22.0, 43.0, 50.0]);
        Ok(())
    }
}
