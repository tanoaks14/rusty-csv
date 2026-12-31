//! Wave 10 matrix algebra functions (+4):
//! `MUNIT`, `MDETERM`, `MINVERSE`, `MMULT`.

use crate::domain::address::{col_to_index, index_to_col};
use crate::domain::formula::{CellRef, Expr, FormulaError, Value};
use crate::formula::evaluator::eval_with;
use crate::formula::resolver::Resolver;
use crate::formula::wave5_cond::to_pos_usize;

const MAX_MAT_DIM: usize = 64;
const MAX_ARRAY_LEN: usize = 10_000;

/// Intercept Wave 10 matrix algebra functions before flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "MUNIT" => Some(eval_munit(args, resolver)),
        "MDETERM" => Some(eval_mdeterm(args, resolver)),
        "MINVERSE" => Some(eval_minverse(args, resolver)),
        "MMULT" => Some(eval_mmult(args, resolver)),
        _ => crate::formula::wave10_arr::try_eval(name, args, resolver),
    }
}

pub(crate) fn read_num_matrix(
    expr: &Expr,
    resolver: &dyn Resolver,
) -> Result<(usize, usize, Vec<f64>), FormulaError> {
    if let Expr::Range { start, end } = expr {
        let (Some(c1), Some(c2)) = (col_to_index(&start.column), col_to_index(&end.column)) else {
            return Err(FormulaError::RefError);
        };
        let (c_lo, c_hi) = (c1.min(c2), c1.max(c2));
        let (r_lo, r_hi) = (start.row.min(end.row), start.row.max(end.row));
        let rows = usize::try_from(r_hi - r_lo + 1).map_err(|_| FormulaError::ValueError)?;
        let cols = c_hi - c_lo + 1;
        if rows.saturating_mul(cols) > MAX_ARRAY_LEN {
            return Err(FormulaError::ValueError);
        }
        let mut data = Vec::with_capacity(rows * cols);
        for r in r_lo..=r_hi {
            for c in c_lo..=c_hi {
                let cell = CellRef {
                    column: index_to_col(c),
                    row: r,
                };
                match resolver.resolve(&cell) {
                    Some(Value::Number(n)) if n.is_finite() => data.push(n),
                    Some(Value::Error(e)) => return Err(e),
                    _ => return Err(FormulaError::ValueError),
                }
            }
        }
        return Ok((rows, cols, data));
    }
    match eval_with(expr, resolver) {
        Value::Number(n) if n.is_finite() => Ok((1, 1, vec![n])),
        Value::Array(items) => {
            let mut data = Vec::with_capacity(items.len());
            for v in items {
                match v {
                    Value::Number(n) if n.is_finite() => data.push(n),
                    Value::Error(e) => return Err(e),
                    _ => return Err(FormulaError::ValueError),
                }
            }
            let len = data.len();
            Ok((len, 1, data))
        }
        Value::Error(e) => Err(e),
        _ => Err(FormulaError::ValueError),
    }
}

fn eval_munit(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [dim_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(dim) = to_pos_usize(&eval_with(dim_e, resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if dim > 100 {
        return Value::Error(FormulaError::ValueError);
    }
    let mut out = Vec::with_capacity(dim * dim);
    for r in 0..dim {
        for c in 0..dim {
            out.push(Value::Number(if r == c { 1.0 } else { 0.0 }));
        }
    }
    Value::Array(out)
}

fn eval_mdeterm(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arr_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (rows, cols, mut mat) = match read_num_matrix(arr_e, resolver) {
        Ok(m) => m,
        Err(e) => return Value::Error(e),
    };
    let (rows, cols) = reshape_square_if_flat(arr_e, rows, cols);
    if rows != cols || rows == 0 || rows > MAX_MAT_DIM {
        return Value::Error(FormulaError::ValueError);
    }
    let n = rows;
    let mut det = 1.0;
    for i in 0..n {
        let mut pivot = i;
        for r in (i + 1)..n {
            if mat[r * n + i].abs() > mat[pivot * n + i].abs() {
                pivot = r;
            }
        }
        if mat[pivot * n + i].abs() < 1e-12 {
            return Value::Number(0.0);
        }
        if pivot != i {
            det = -det;
            for c in i..n {
                mat.swap(i * n + c, pivot * n + c);
            }
        }
        let diag = mat[i * n + i];
        det *= diag;
        for r in (i + 1)..n {
            let factor = mat[r * n + i] / diag;
            for c in i..n {
                mat[r * n + c] -= factor * mat[i * n + c];
            }
        }
    }
    Value::Number(det)
}

fn eval_minverse(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arr_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (rows, cols, mut a) = match read_num_matrix(arr_e, resolver) {
        Ok(m) => m,
        Err(e) => return Value::Error(e),
    };
    let (rows, cols) = reshape_square_if_flat(arr_e, rows, cols);
    if rows != cols || rows == 0 || rows > MAX_MAT_DIM {
        return Value::Error(FormulaError::ValueError);
    }
    let n = rows;
    let mut inv = vec![0.0; n * n];
    for i in 0..n {
        inv[i * n + i] = 1.0;
    }
    if !gauss_jordan(&mut a, &mut inv, n) {
        return Value::Error(FormulaError::ValueError);
    }
    Value::Array(inv.into_iter().map(Value::Number).collect())
}

fn gauss_jordan(a: &mut [f64], inv: &mut [f64], n: usize) -> bool {
    for i in 0..n {
        let mut pivot = i;
        for r in (i + 1)..n {
            if a[r * n + i].abs() > a[pivot * n + i].abs() {
                pivot = r;
            }
        }
        if a[pivot * n + i].abs() < 1e-12 {
            return false;
        }
        if pivot != i {
            for c in 0..n {
                a.swap(i * n + c, pivot * n + c);
                inv.swap(i * n + c, pivot * n + c);
            }
        }
        let diag = a[i * n + i];
        for c in 0..n {
            a[i * n + c] /= diag;
            inv[i * n + c] /= diag;
        }
        for r in 0..n {
            if r == i {
                continue;
            }
            let factor = a[r * n + i];
            for c in 0..n {
                a[r * n + c] -= factor * a[i * n + c];
                inv[r * n + c] -= factor * inv[i * n + c];
            }
        }
    }
    true
}

fn reshape_square_if_flat(expr: &Expr, rows: usize, cols: usize) -> (usize, usize) {
    if matches!(expr, Expr::Range { .. }) || cols != 1 {
        return (rows, cols);
    }
    // ALLOW: rows <= MAX_ARRAY_LEN (10_000), exact integer square root.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let side = (rows as f64).sqrt().round() as usize;
    if side > 0 && side * side == rows {
        (side, side)
    } else {
        (rows, cols)
    }
}

fn eval_mmult(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [a_e, b_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok((mut r1, mut c1, a)), Ok((mut r2, mut c2, b))) = (
        read_num_matrix(a_e, resolver),
        read_num_matrix(b_e, resolver),
    ) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !matches!(b_e, Expr::Range { .. }) && c2 == 1 && r2 != c1 && c1 > 0 && r2 % c1 == 0 {
        c2 = r2 / c1;
        r2 = c1;
    } else if !matches!(a_e, Expr::Range { .. }) && c1 == 1 && c1 != r2 && r2 > 0 && r1 % r2 == 0 {
        c1 = r2;
        r1 /= r2;
    }
    if c1 != r2 || r1.saturating_mul(c2) > MAX_ARRAY_LEN {
        return Value::Error(FormulaError::ValueError);
    }
    let mut out = vec![0.0; r1 * c2];
    for i in 0..r1 {
        for k in 0..c1 {
            let aik = a[i * c1 + k];
            for j in 0..c2 {
                out[i * c2 + j] += aik * b[k * c2 + j];
            }
        }
    }
    Value::Array(out.into_iter().map(Value::Number).collect())
}
