//! Aggregation kernels over contiguous typed column slices.
//!
//! These are the primitive reductions the formula layer composes into SUM /
//! AVERAGE / MIN / MAX. Phase A: safe Rust, letting LLVM auto-vectorize the
//! loops. Integer SUM accumulates in `i128` so overflow is detected, not
//! silently wrapped.

use crate::error::{AppError, AppResult};

/// Sum of `i64` values. Empty input sums to `0`. Overflow (beyond `i64`) is
/// reported as [`AppError::Overflow`] rather than wrapping.
pub fn sum_i64(values: &[i64]) -> AppResult<i64> {
    let total: i128 = values.iter().fold(0, |acc, v| acc + i128::from(*v));
    i64::try_from(total)
        .map_err(|_| AppError::Overflow("sum of column exceeds i64 range".to_owned()))
}

/// Sum of `f64` values. Empty input sums to `0.0`; a NaN anywhere propagates.
pub fn sum_f64(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |acc, v| acc + *v)
}

/// Minimum `i64` value. Empty input is an error.
pub fn min_i64(values: &[i64]) -> AppResult<i64> {
    values
        .iter()
        .min()
        .copied()
        .ok_or_else(|| AppError::InvalidInput("cannot compute min of an empty column".to_owned()))
}

/// Maximum `i64` value. Empty input is an error.
pub fn max_i64(values: &[i64]) -> AppResult<i64> {
    values
        .iter()
        .max()
        .copied()
        .ok_or_else(|| AppError::InvalidInput("cannot compute max of an empty column".to_owned()))
}

/// Minimum `f64` value. Empty input is an error.
pub fn min_f64(values: &[f64]) -> AppResult<f64> {
    let first = values.first().ok_or_else(|| {
        AppError::InvalidInput("cannot compute min of an empty column".to_owned())
    })?;
    Ok(values.iter().copied().fold(*first, f64::min))
}

/// Maximum `f64` value. Empty input is an error.
pub fn max_f64(values: &[f64]) -> AppResult<f64> {
    let first = values.first().ok_or_else(|| {
        AppError::InvalidInput("cannot compute max of an empty column".to_owned())
    })?;
    Ok(values.iter().copied().fold(*first, f64::max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sum_i64_basic() -> AppResult<()> {
        assert_eq!(sum_i64(&[1, 2, 3])?, 6);
        assert_eq!(sum_i64(&[])?, 0);
        assert_eq!(sum_i64(&[-5, 5])?, 0);
        Ok(())
    }

    #[test]
    fn sum_i64_detects_overflow() {
        let res = sum_i64(&[i64::MAX, 1]);
        assert!(matches!(res, Err(AppError::Overflow(_))));
    }

    #[test]
    fn sum_f64_basic() {
        assert_eq!(sum_f64(&[1.5, 2.5, 3.0]), 7.0);
        assert_eq!(sum_f64(&[]), 0.0);
        assert!(sum_f64(&[f64::NAN, 1.0]).is_nan());
    }

    #[test]
    fn min_max_i64() -> AppResult<()> {
        assert_eq!(min_i64(&[3, 1, 2])?, 1);
        assert_eq!(max_i64(&[3, 1, 2])?, 3);
        assert_eq!(min_i64(&[-1])?, -1);
        Ok(())
    }

    #[test]
    fn min_max_i64_reject_empty() {
        assert!(matches!(min_i64(&[]), Err(AppError::InvalidInput(_))));
        assert!(matches!(max_i64(&[]), Err(AppError::InvalidInput(_))));
    }

    #[test]
    fn min_max_f64() -> AppResult<()> {
        assert_eq!(min_f64(&[1.5, 0.5, 2.5])?, 0.5);
        assert_eq!(max_f64(&[1.5, 0.5, 2.5])?, 2.5);
        Ok(())
    }

    #[test]
    fn min_max_f64_reject_empty() {
        assert!(matches!(min_f64(&[]), Err(AppError::InvalidInput(_))));
        assert!(matches!(max_f64(&[]), Err(AppError::InvalidInput(_))));
    }
}
