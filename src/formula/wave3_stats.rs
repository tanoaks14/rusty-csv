//! Wave 3 statistical and multi-value aggregate functions.

use std::collections::HashMap;

use crate::domain::formula::{FormulaError, Value};
use crate::formula::function::numbers_of;

/// Dispatch Wave 3 statistical functions (`None` when `name` is not handled here).
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    let nums = numbers_of(args);
    match name {
        "PRODUCT" => Some(Value::Number(nums.iter().copied().product())),
        "GEOMEAN" => Some(geomean(&nums)),
        "HARMEAN" => Some(harmean(&nums)),
        "AVEDEV" => Some(avedev(&nums)),
        "DEVSQ" => Some(devsq(&nums)),
        "STDEVP" | "STDEV.P" => Some(
            variance(&nums, false).map_or(Value::Error(FormulaError::DivByZero), |v| {
                Value::Number(v.sqrt())
            }),
        ),
        "STDEV.S" => Some(
            variance(&nums, true).map_or(Value::Error(FormulaError::DivByZero), |v| {
                Value::Number(v.sqrt())
            }),
        ),
        "VARP" | "VAR.P" => Some(
            variance(&nums, false).map_or(Value::Error(FormulaError::DivByZero), Value::Number),
        ),
        "VAR.S" => {
            Some(variance(&nums, true).map_or(Value::Error(FormulaError::DivByZero), Value::Number))
        }
        "SKEW" => Some(skew(&nums)),
        "KURT" => Some(kurt(&nums)),
        "MODE" | "MODE.SNGL" => Some(mode_sngl(&nums)),
        "QUARTILE" | "QUARTILE.INC" => Some(quartile(&nums)),
        "COUNTBLANK" => Some(count_blank(args)),
        "AVERAGEA" => Some(average_a(args)),
        "MAXA" => Some(extreme_a(args, f64::max)),
        "MINA" => Some(extreme_a(args, f64::min)),
        "SUMPRODUCT" => Some(sumproduct_flat(&nums)),
        _ => None,
    }
}

fn geomean(nums: &[f64]) -> Value {
    if nums.is_empty() || nums.iter().any(|&x| x <= 0.0) {
        return Value::Error(FormulaError::ValueError);
    }
    let avg_ln: f64 = nums.iter().map(|x| x.ln()).sum::<f64>() / len_f64(nums.len());
    Value::Number(avg_ln.exp())
}

fn harmean(nums: &[f64]) -> Value {
    if nums.is_empty() || nums.iter().any(|&x| x <= 0.0) {
        return Value::Error(FormulaError::ValueError);
    }
    let inv_sum: f64 = nums.iter().map(|x| 1.0 / x).sum();
    Value::Number(len_f64(nums.len()) / inv_sum)
}

fn avedev(nums: &[f64]) -> Value {
    if nums.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    let m = mean(nums);
    Value::Number(nums.iter().map(|x| (x - m).abs()).sum::<f64>() / len_f64(nums.len()))
}

fn devsq(nums: &[f64]) -> Value {
    if nums.is_empty() {
        return Value::Number(0.0);
    }
    let m = mean(nums);
    Value::Number(nums.iter().map(|x| (x - m) * (x - m)).sum())
}

fn skew(nums: &[f64]) -> Value {
    let n = nums.len();
    if n < 3 {
        return Value::Error(FormulaError::DivByZero);
    }
    let Some(s) = variance(nums, true).map(f64::sqrt).filter(|&v| v > 0.0) else {
        return Value::Error(FormulaError::DivByZero);
    };
    let m = mean(nums);
    let nf = len_f64(n);
    let acc: f64 = nums.iter().map(|x| ((x - m) / s).powi(3)).sum();
    Value::Number((nf / ((nf - 1.0) * (nf - 2.0))) * acc)
}

fn kurt(nums: &[f64]) -> Value {
    let n = nums.len();
    if n < 4 {
        return Value::Error(FormulaError::DivByZero);
    }
    let Some(s) = variance(nums, true).map(f64::sqrt).filter(|&v| v > 0.0) else {
        return Value::Error(FormulaError::DivByZero);
    };
    let m = mean(nums);
    let nf = len_f64(n);
    let acc: f64 = nums.iter().map(|x| ((x - m) / s).powi(4)).sum();
    let t1 = (nf * (nf + 1.0)) / ((nf - 1.0) * (nf - 2.0) * (nf - 3.0)) * acc;
    let t2 = (3.0 * (nf - 1.0) * (nf - 1.0)) / ((nf - 2.0) * (nf - 3.0));
    Value::Number(t1 - t2)
}

fn mode_sngl(nums: &[f64]) -> Value {
    let mut counts: HashMap<u64, (f64, usize)> = HashMap::new();
    for &x in nums {
        let key = if x == 0.0 {
            0.0_f64.to_bits()
        } else {
            x.to_bits()
        };
        let entry = counts.entry(key).or_insert((x, 0));
        entry.1 += 1;
    }
    counts
        .into_values()
        .filter(|&(_, c)| c > 1)
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.total_cmp(&a.0)))
        .map_or(Value::Error(FormulaError::NotAvailable), |(v, _)| {
            Value::Number(v)
        })
}

fn quartile(nums: &[f64]) -> Value {
    if nums.len() < 2 {
        return Value::Error(FormulaError::ValueError);
    }
    let q = nums[nums.len() - 1];
    let mut data: Vec<f64> = nums[..nums.len() - 1].to_vec();
    data.sort_by(f64::total_cmp);
    let p = match q {
        0.0 => 0.0,
        1.0 => 0.25,
        2.0 => 0.5,
        3.0 => 0.75,
        4.0 => 1.0,
        _ => return Value::Error(FormulaError::ValueError),
    };
    let pos = p * len_f64(data.len() - 1);
    let lo_i = format!("{:.0}", pos.floor()).parse::<usize>().unwrap_or(0);
    let hi_i = (lo_i + 1).min(data.len() - 1);
    let frac = pos - pos.floor();
    Value::Number(data[lo_i] + (data[hi_i] - data[lo_i]) * frac)
}

fn count_blank(args: &[Value]) -> Value {
    let n = args
        .iter()
        .filter(|v| matches!(v, Value::Text(s) if s.is_empty()))
        .count();
    Value::Number(len_f64(n))
}

fn average_a(args: &[Value]) -> Value {
    let vals = coerce_a(args);
    if vals.is_empty() {
        Value::Error(FormulaError::DivByZero)
    } else {
        Value::Number(mean(&vals))
    }
}

fn extreme_a(args: &[Value], op: fn(f64, f64) -> f64) -> Value {
    let vals = coerce_a(args);
    Value::Number(vals.into_iter().reduce(op).unwrap_or(0.0))
}

fn coerce_a(args: &[Value]) -> Vec<f64> {
    args.iter()
        .filter_map(|v| match v {
            Value::Number(n) => Some(*n),
            Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Value::Text(_) => Some(0.0),
            _ => None,
        })
        .collect()
}

fn sumproduct_flat(nums: &[f64]) -> Value {
    if nums.is_empty() || !nums.len().is_multiple_of(2) {
        return Value::Error(FormulaError::ValueError);
    }
    let half = nums.len() / 2;
    let sum: f64 = nums[..half]
        .iter()
        .zip(&nums[half..])
        .map(|(a, b)| a * b)
        .sum();
    Value::Number(sum)
}

fn mean(xs: &[f64]) -> f64 {
    xs.iter().copied().sum::<f64>() / len_f64(xs.len())
}

fn variance(xs: &[f64], sample: bool) -> Option<f64> {
    let denom = if sample {
        xs.len().checked_sub(1)?
    } else {
        xs.len()
    };
    if denom == 0 {
        return None;
    }
    let m = mean(xs);
    Some(xs.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / len_f64(denom))
}

fn len_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::Value;

    #[test]
    fn wave3_stats_functions_work() {
        assert_eq!(
            call(
                "PRODUCT",
                &[Value::Number(2.0), Value::Number(3.0), Value::Number(4.0)]
            ),
            Some(Value::Number(24.0))
        );
        assert_eq!(
            call(
                "MODE.SNGL",
                &[Value::Number(1.0), Value::Number(2.0), Value::Number(2.0)]
            ),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call(
                "SUMPRODUCT",
                &[
                    Value::Number(2.0),
                    Value::Number(3.0),
                    Value::Number(4.0),
                    Value::Number(5.0)
                ]
            ),
            Some(Value::Number(23.0))
        );
        assert_eq!(
            call(
                "DEVSQ",
                &[Value::Number(1.0), Value::Number(2.0), Value::Number(3.0)]
            ),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call(
                "COUNTBLANK",
                &[Value::Text(String::new()), Value::Text("a".into())]
            ),
            Some(Value::Number(1.0))
        );
    }
}
