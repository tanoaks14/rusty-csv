//! Wave 6 fractional-dollar (`DOLLARDE`, `DOLLARFR`), paired-array
//! (`SUMX2MY2`, `SUMX2PY2`, `SUMXMY2`), `TRIMMEAN`, `FACTDOUBLE`, and
//! `MULTINOMIAL`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::resolver::Resolver;
use crate::formula::wave6_cont::ln_gamma;
use crate::formula::wave6_fin::{collect_nums, eval_num};

/// Intercept Wave 6 math/paired-array functions before argument flattening.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "DOLLARDE" => Some(eval_dollarde(args, resolver)),
        "DOLLARFR" => Some(eval_dollarfr(args, resolver)),
        "SUMX2MY2" => Some(eval_sumx(args, resolver, SumXOp::DiffSq)),
        "SUMX2PY2" => Some(eval_sumx(args, resolver, SumXOp::SumSq)),
        "SUMXMY2" => Some(eval_sumx(args, resolver, SumXOp::SqDiff)),
        "TRIMMEAN" => Some(eval_trimmean(args, resolver)),
        "FACTDOUBLE" => Some(eval_factdouble(args, resolver)),
        "MULTINOMIAL" => Some(eval_multinomial(args, resolver)),
        _ => None,
    }
}

fn eval_dollarde(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [d_e, f_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(dol), Ok(frac)) = (eval_num(d_e, resolver), eval_num(f_e, resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let denom = frac.trunc();
    if denom < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let scale = 10.0_f64.powf(denom.log10().ceil());
    let whole = dol.trunc();
    Value::Number(whole + (dol - whole) * scale / denom)
}

fn eval_dollarfr(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [d_e, f_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(dol), Ok(frac)) = (eval_num(d_e, resolver), eval_num(f_e, resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let denom = frac.trunc();
    if denom < 1.0 {
        return Value::Error(FormulaError::ValueError);
    }
    let scale = 10.0_f64.powf(denom.log10().ceil());
    let whole = dol.trunc();
    Value::Number(whole + (dol - whole) * denom / scale)
}

#[derive(Clone, Copy)]
enum SumXOp {
    DiffSq,
    SumSq,
    SqDiff,
}

fn eval_sumx(args: &[Expr], resolver: &dyn Resolver, op: SumXOp) -> Value {
    let [x_e, y_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(xs), Ok(ys)) = (collect_nums(x_e, resolver), collect_nums(y_e, resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if xs.len() != ys.len() {
        return Value::Error(FormulaError::NotAvailable);
    }
    let total: f64 = xs
        .iter()
        .zip(ys.iter())
        .map(|(&x, &y)| match op {
            SumXOp::DiffSq => x * x - y * y,
            SumXOp::SumSq => x * x + y * y,
            SumXOp::SqDiff => (x - y) * (x - y),
        })
        .sum();
    Value::Number(total)
}

fn eval_trimmean(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [arr_e, pct_e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Ok(mut nums), Ok(pct)) = (collect_nums(arr_e, resolver), eval_num(pct_e, resolver)) else {
        return Value::Error(FormulaError::ValueError);
    };
    if nums.is_empty() || !(0.0..1.0).contains(&pct) {
        return Value::Error(FormulaError::ValueError);
    }
    nums.sort_by(f64::total_cmp);
    // ALLOW: trimmed count is < nums.len() / 2.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let trim = ((f64::from(u32::try_from(nums.len()).unwrap_or(0)) * pct) / 2.0).floor() as usize;
    let slice = &nums[trim..nums.len() - trim];
    let count = f64::from(u32::try_from(slice.len()).unwrap_or(1));
    Value::Number(slice.iter().copied().sum::<f64>() / count)
}

fn eval_factdouble(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [e] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Ok(n) = eval_num(e, resolver) else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(-1.0..=300.0).contains(&n) {
        return Value::Error(FormulaError::ValueError);
    }
    // ALLOW: n bounded to [-1, 300].
    #[allow(clippy::cast_possible_truncation)]
    let mut k = n.trunc() as i64;
    let mut acc = 1.0;
    while k > 1 {
        // ALLOW: k <= 300, exact in f64.
        #[allow(clippy::cast_precision_loss)]
        {
            acc *= k as f64;
        }
        k -= 2;
    }
    Value::Number(acc)
}

fn eval_multinomial(args: &[Expr], resolver: &dyn Resolver) -> Value {
    if args.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    let mut sum = 0.0;
    let mut ln_den = 0.0;
    for arg in args {
        let Ok(nums) = collect_nums(arg, resolver) else {
            return Value::Error(FormulaError::ValueError);
        };
        for n in nums {
            if n < 0.0 {
                return Value::Error(FormulaError::ValueError);
            }
            let k = n.trunc();
            sum += k;
            ln_den += ln_gamma(k + 1.0);
        }
    }
    Value::Number((ln_gamma(sum + 1.0) - ln_den).exp().round())
}
