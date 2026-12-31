//! Classical ML model fitting and prediction: OLS/Ridge linear regression,
//! Logistic Regression, and K-Means clustering (pure safe Rust).

use crate::error::{AppError, AppResult};
use crate::ml::{check_matrix, usize_f64};

/// Fitted linear model (`y = intercept + dot(weights, x)`).
#[derive(Debug, Clone, PartialEq)]
pub struct LinearModel {
    pub weights: Vec<f64>,
    pub intercept: f64,
}

impl LinearModel {
    pub fn predict_row(&self, row: &[f64]) -> f64 {
        self.intercept
            + self
                .weights
                .iter()
                .zip(row)
                .map(|(&w, &x)| w * x)
                .sum::<f64>()
    }

    pub fn predict(&self, x: &[f64], n: usize, d: usize) -> Vec<f64> {
        (0..n)
            .map(|i| self.predict_row(&x[i * d..(i + 1) * d]))
            .collect()
    }
}

/// Fitted binary logistic regression model (`p = sigmoid(intercept + dot(weights, x))`).
#[derive(Debug, Clone, PartialEq)]
pub struct LogisticModel {
    pub weights: Vec<f64>,
    pub intercept: f64,
}

impl LogisticModel {
    pub fn predict_proba(&self, x: &[f64], n: usize, d: usize) -> Vec<f64> {
        (0..n)
            .map(|i| {
                let row = &x[i * d..(i + 1) * d];
                let z = self.intercept
                    + self
                        .weights
                        .iter()
                        .zip(row)
                        .map(|(&w, &v)| w * v)
                        .sum::<f64>();
                sigmoid(z)
            })
            .collect()
    }
}

/// Fit Ordinary Least Squares (`lambda = 0.0`) or Ridge regression via normal
/// equations `(X^T X + lambda I) w = X^T y` with Gauss-Jordan partial pivoting.
pub fn fit_ridge(
    x: &[f64],
    y: &[f64],
    rows: usize,
    dims: usize,
    lambda: f64,
) -> AppResult<LinearModel> {
    check_matrix(x, rows, dims)?;
    if y.len() != rows || rows == 0 || dims == 0 {
        return Err(AppError::InvalidInput(
            "invalid regression dataset shape".to_owned(),
        ));
    }
    let params = dims + 1;
    let mut mat = vec![0.0; params * params];
    let mut rhs = vec![0.0; params];
    for row_i in 0..rows {
        let row = &x[row_i * dims..(row_i + 1) * dims];
        for rr in 0..params {
            let xr = if rr == 0 { 1.0 } else { row[rr - 1] };
            rhs[rr] += xr * y[row_i];
            for cc in 0..params {
                let xc = if cc == 0 { 1.0 } else { row[cc - 1] };
                mat[rr * params + cc] += xr * xc;
            }
        }
    }
    for rr in 1..params {
        mat[rr * params + rr] += lambda.max(0.0);
    }
    let sol = solve_linear_system(mat, rhs, params)?;
    Ok(LinearModel {
        intercept: sol[0],
        weights: sol[1..].to_vec(),
    })
}

/// Fit binary logistic regression using batch gradient descent.
pub fn fit_logistic(
    x: &[f64],
    y: &[f64],
    dims: (usize, usize),
    lr: f64,
    epochs: usize,
) -> AppResult<LogisticModel> {
    let (rows, feats) = dims;
    check_matrix(x, rows, feats)?;
    if y.len() != rows || rows == 0 || feats == 0 {
        return Err(AppError::InvalidInput(
            "invalid logistic dataset shape".to_owned(),
        ));
    }
    let mut weights = vec![0.0; feats];
    let mut grad_w = vec![0.0; feats];
    let mut bias = 0.0;
    let inv_n = 1.0 / usize_f64(rows);
    for _ in 0..epochs {
        grad_w.fill(0.0);
        let mut grad_b = 0.0;
        for row_i in 0..rows {
            let row = &x[row_i * feats..(row_i + 1) * feats];
            let logit = bias
                + weights
                    .iter()
                    .zip(row)
                    .map(|(&wi, &xi)| wi * xi)
                    .sum::<f64>();
            let err = sigmoid(logit) - y[row_i];
            grad_b += err;
            for (g, &xi) in grad_w.iter_mut().zip(row) {
                *g += err * xi;
            }
        }
        bias -= lr * grad_b * inv_n;
        for (wi, &gi) in weights.iter_mut().zip(&grad_w) {
            *wi -= lr * gi * inv_n;
        }
    }
    Ok(LogisticModel {
        weights,
        intercept: bias,
    })
}

fn solve_linear_system(mut a: Vec<f64>, mut b: Vec<f64>, p: usize) -> AppResult<Vec<f64>> {
    for col in 0..p {
        let mut pivot_row = col;
        let mut max_abs = a[col * p + col].abs();
        for r in (col + 1)..p {
            let v = a[r * p + col].abs();
            if v > max_abs {
                max_abs = v;
                pivot_row = r;
            }
        }
        if max_abs < 1e-12 {
            return Err(AppError::InvalidInput(
                "singular matrix — add ridge penalty or drop collinear columns".to_owned(),
            ));
        }
        if pivot_row != col {
            for c in col..p {
                a.swap(col * p + c, pivot_row * p + c);
            }
            b.swap(col, pivot_row);
        }
        let piv = a[col * p + col];
        for c in col..p {
            a[col * p + c] /= piv;
        }
        b[col] /= piv;
        for r in 0..p {
            if r == col {
                continue;
            }
            let factor = a[r * p + col];
            if factor == 0.0 {
                continue;
            }
            for c in col..p {
                a[r * p + c] -= factor * a[col * p + c];
            }
            b[r] -= factor * b[col];
        }
    }
    Ok(b)
}

fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z.clamp(-60.0, 60.0)).exp())
}

#[cfg(test)]
mod tests {
    use super::{fit_logistic, fit_ridge};
    use crate::error::AppResult;
    use crate::ml::{accuracy, fit_kmeans, r2_score};

    #[test]
    fn fits_ols_logistic_and_kmeans() -> AppResult<()> {
        // y = 2 + 3*x1 - 1*x2
        let x = [1.0, 0.0, 2.0, 1.0, 3.0, 2.0, 4.0, 0.0];
        let y = [5.0, 7.0, 9.0, 14.0];
        let model = fit_ridge(&x, &y, 4, 2, 0.0)?;
        assert!((model.intercept - 2.0).abs() < 1e-9);
        assert!((model.weights[0] - 3.0).abs() < 1e-9);
        assert!((model.weights[1] + 1.0).abs() < 1e-9);
        assert!((r2_score(&y, &model.predict(&x, 4, 2))? - 1.0).abs() < 1e-9);

        let lx = [-2.0, -1.0, 1.0, 2.0];
        let ly = [0.0, 0.0, 1.0, 1.0];
        let lmodel = fit_logistic(&lx, &ly, (4, 1), 0.5, 200)?;
        assert!(accuracy(&ly, &lmodel.predict_proba(&lx, 4, 1))? >= 0.99);

        let kx = [0.0, 0.0, 0.2, 0.1, 10.0, 10.0, 10.2, 9.9];
        let km = fit_kmeans(&kx, 4, 2, 2, 20)?;
        let labels = km.predict(&kx, 4);
        assert_eq!(labels[0], labels[1]);
        assert_eq!(labels[2], labels[3]);
        assert_ne!(labels[0], labels[2]);
        Ok(())
    }
}
