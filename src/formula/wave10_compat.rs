//! Wave 10 legacy Excel compatibility aliases (+27):
//! `BETADIST`, `BETAINV`, `BINOMDIST`, `CHIDIST`, `CHIINV`, `CHITEST`,
//! `CONFIDENCE`, `EXPONDIST`, `FDIST`, `FINV`, `FTEST`, `GAMMADIST`,
//! `GAMMAINV`, `HYPGEOMDIST`, `LOGINV`, `LOGNORMDIST`, `NEGBINOMDIST`,
//! `NORMDIST`, `NORMINV`, `NORMSDIST`, `NORMSINV`, `POISSON`, `TDIST`,
//! `TINV`, `TTEST`, `WEIBULL`, `ZTEST`.

use crate::domain::formula::{Expr, FormulaError, Value};
use crate::formula::resolver::Resolver;
use crate::formula::{wave5_dist, wave6_cont, wave6_dist, wave8_stat2, wave9_stat, wave9_stat_inv};

/// Intercept legacy Excel statistical functions requiring unevaluated ranges/exprs.
pub(crate) fn try_eval(name: &str, args: &[Expr], resolver: &dyn Resolver) -> Option<Value> {
    match name {
        "CHITEST" => wave9_stat::try_eval("CHISQ.TEST", args, resolver),
        "FTEST" => wave9_stat::try_eval("F.TEST", args, resolver),
        "TTEST" => wave8_stat2::try_eval("T.TEST", args, resolver),
        "ZTEST" => wave8_stat2::try_eval("Z.TEST", args, resolver),
        "CHIINV" => wave8_stat2::try_eval("CHISQ.INV.RT", args, resolver),
        "GAMMAINV" => wave8_stat2::try_eval("GAMMA.INV", args, resolver),
        "TINV" => wave8_stat2::try_eval("T.INV.2T", args, resolver),
        "CONFIDENCE" => wave5_dist::try_eval("CONFIDENCE.NORM", args, resolver),
        "NORMDIST" => wave5_dist::try_eval("NORM.DIST", args, resolver),
        "NORMINV" => wave5_dist::try_eval("NORM.INV", args, resolver),
        "NORMSINV" => wave5_dist::try_eval("NORM.S.INV", args, resolver),
        "NORMSDIST" => Some(eval_normsdist(args, resolver)),
        _ => None,
    }
}

/// Dispatch legacy Excel distribution aliases over flattened values.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "BETADIST" => Some(eval_betadist(args)),
        "BETAINV" => wave9_stat_inv::call("BETA.INV", args),
        "BINOMDIST" => wave6_dist::call("BINOM.DIST", args),
        "CHIDIST" => wave6_cont::call("CHISQ.DIST.RT", args),
        "EXPONDIST" => wave6_dist::call("EXPON.DIST", args),
        "FDIST" => wave6_cont::call("F.DIST.RT", args),
        "FINV" => wave9_stat_inv::call("F.INV.RT", args),
        "GAMMADIST" => wave6_dist::call("GAMMA.DIST", args),
        "HYPGEOMDIST" => Some(append_bool_call("HYPGEOM.DIST", args, 4, false)),
        "LOGINV" => wave6_dist::call("LOGNORM.INV", args),
        "LOGNORMDIST" => Some(append_bool_call("LOGNORM.DIST", args, 3, true)),
        "NEGBINOMDIST" => Some(append_bool_call("NEGBINOM.DIST", args, 3, false)),
        "POISSON" => wave6_dist::call("POISSON.DIST", args),
        "TDIST" => Some(eval_tdist(args)),
        "WEIBULL" => wave6_dist::call("WEIBULL.DIST", args),
        _ => None,
    }
}

fn eval_normsdist(args: &[Expr], resolver: &dyn Resolver) -> Value {
    let [z_expr] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let forwarded = [z_expr.clone(), Expr::Bool(true)];
    wave5_dist::try_eval("NORM.S.DIST", &forwarded, resolver)
        .unwrap_or(Value::Error(FormulaError::ValueError))
}

fn eval_betadist(args: &[Value]) -> Value {
    if args.len() != 3 && args.len() != 5 {
        return Value::Error(FormulaError::ValueError);
    }
    let (Value::Number(val), Value::Number(alpha), Value::Number(beta)) =
        (&args[0], &args[1], &args[2])
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (low, high) = if args.len() == 5 {
        let (Value::Number(lo_v), Value::Number(hi_v)) = (&args[3], &args[4]) else {
            return Value::Error(FormulaError::ValueError);
        };
        (*lo_v, *hi_v)
    } else {
        (0.0, 1.0)
    };
    if !low.is_finite() || !high.is_finite() || low >= high {
        return Value::Error(FormulaError::ValueError);
    }
    let scaled = (val - low) / (high - low);
    let forwarded = [
        Value::Number(scaled),
        Value::Number(*alpha),
        Value::Number(*beta),
        Value::Bool(true),
    ];
    wave6_cont::call("BETA.DIST", &forwarded).unwrap_or(Value::Error(FormulaError::ValueError))
}

fn append_bool_call(target: &str, args: &[Value], expected_len: usize, flag: bool) -> Value {
    if args.len() != expected_len {
        return Value::Error(FormulaError::ValueError);
    }
    let mut forwarded = Vec::with_capacity(expected_len + 1);
    forwarded.extend_from_slice(args);
    forwarded.push(Value::Bool(flag));
    wave6_dist::call(target, &forwarded).unwrap_or(Value::Error(FormulaError::ValueError))
}

fn eval_tdist(args: &[Value]) -> Value {
    let [x, df, Value::Number(tails)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let target = if (tails - 1.0).abs() == 0.0 {
        "T.DIST.RT"
    } else if (tails - 2.0).abs() == 0.0 {
        "T.DIST.2T"
    } else {
        return Value::Error(FormulaError::ValueError);
    };
    let forwarded = [x.clone(), df.clone()];
    wave6_cont::call(target, &forwarded).unwrap_or(Value::Error(FormulaError::ValueError))
}
