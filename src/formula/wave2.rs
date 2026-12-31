//! Wave-2 worksheet functions: stats, text, and date utilities.

use crate::domain::formula::{FormulaError, Value};
use crate::formula::builtins::{civil_from_days, days_from_civil};
use crate::formula::function::{numbers_of, to_text};

const EXCEL_EPOCH_OFFSET: i64 = 25_569;

/// Dispatch Wave-2 scalar/aggregate functions. Returns `None` if unknown.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    match name {
        "VAR" => Some(var_of(args)),
        "STDEV" => Some(stdev_of(args)),
        "PERCENTILE" => Some(percentile_of(args)),
        "LARGE" => Some(kth_of(args, true)),
        "SMALL" => Some(kth_of(args, false)),
        "RANK" | "RANK.EQ" => Some(rank_of(args)),
        "FIND" => Some(find_of(args, true)),
        "SEARCH" => Some(find_of(args, false)),
        "PROPER" => Some(proper_of(args)),
        "TEXTBEFORE" => Some(text_split_of(args, true)),
        "TEXTAFTER" => Some(text_split_of(args, false)),
        "VALUE" => Some(value_of(args)),
        "CLEAN" => Some(clean_of(args)),
        "REPT" => Some(rept_of(args)),
        "EOMONTH" => Some(eomonth_of(args)),
        "EDATE" => Some(edate_of(args)),
        "WEEKDAY" => Some(weekday_of(args)),
        "DAYS" => Some(days_of(args)),
        _ => None,
    }
}

fn var_nums(nums: &[f64]) -> Option<f64> {
    if nums.len() < 2 {
        return None;
    }
    let n = f64::from(u32::try_from(nums.len()).unwrap_or(u32::MAX));
    let mean = nums.iter().copied().sum::<f64>() / n;
    let sum_sq: f64 = nums.iter().map(|x| (x - mean) * (x - mean)).sum();
    Some(sum_sq / (n - 1.0))
}

fn var_of(args: &[Value]) -> Value {
    let nums = numbers_of(args);
    var_nums(&nums).map_or(Value::Error(FormulaError::DivByZero), Value::Number)
}

fn stdev_of(args: &[Value]) -> Value {
    let nums = numbers_of(args);
    var_nums(&nums).map_or(Value::Error(FormulaError::DivByZero), |v| {
        Value::Number(v.sqrt())
    })
}

fn percentile_of(args: &[Value]) -> Value {
    let Some((k_val, rest)) = args.split_last() else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(k) = *k_val else {
        return Value::Error(FormulaError::ValueError);
    };
    if !(0.0..=1.0).contains(&k) {
        return Value::Error(FormulaError::ValueError);
    }
    let mut nums = numbers_of(rest);
    if nums.is_empty() {
        return Value::Error(FormulaError::ValueError);
    }
    nums.sort_by(f64::total_cmp);
    let max_idx = f64::from(u32::try_from(nums.len() - 1).unwrap_or(0));
    let pos = k * max_idx;
    let lo_f = pos.floor();
    // ALLOW: pos is bounded within [0, nums.len()-1].
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let lo = (lo_f as usize).min(nums.len() - 1);
    let hi = (lo + 1).min(nums.len() - 1);
    let frac = pos - lo_f;
    Value::Number(nums[lo] + (nums[hi] - nums[lo]) * frac)
}

fn kth_of(args: &[Value], largest: bool) -> Value {
    let Some((k_val, rest)) = args.split_last() else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(k) = to_pos_usize(k_val) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut nums = numbers_of(rest);
    if k > nums.len() {
        return Value::Error(FormulaError::NotAvailable);
    }
    nums.sort_by(f64::total_cmp);
    let idx = if largest { nums.len() - k } else { k - 1 };
    Value::Number(nums[idx])
}

fn rank_of(args: &[Value]) -> Value {
    let Some((target, rest)) = args.split_first() else {
        return Value::Error(FormulaError::ValueError);
    };
    let Value::Number(num) = *target else {
        return Value::Error(FormulaError::ValueError);
    };
    let nums = numbers_of(rest);
    if !nums.iter().any(|x| x.total_cmp(&num).is_eq()) {
        return Value::Error(FormulaError::NotAvailable);
    }
    let higher = nums.iter().filter(|&&x| x > num).count();
    Value::Number(f64::from(u32::try_from(higher + 1).unwrap_or(u32::MAX)))
}

fn find_of(args: &[Value], case_sensitive: bool) -> Value {
    let (needle, hay) = match args {
        [n, h] => (to_text(n), to_text(h)),
        _ => return Value::Error(FormulaError::ValueError),
    };
    let (Some(n), Some(h)) = (needle, hay) else {
        return Value::Error(FormulaError::ValueError);
    };
    let (n_cmp, h_cmp) = if case_sensitive {
        (n, h)
    } else {
        (n.to_lowercase(), h.to_lowercase())
    };
    let Some(byte_pos) = h_cmp.find(&n_cmp) else {
        return Value::Error(FormulaError::NotAvailable);
    };
    let char_pos = h_cmp[..byte_pos].chars().count() + 1;
    Value::Number(f64::from(u32::try_from(char_pos).unwrap_or(u32::MAX)))
}

fn proper_of(args: &[Value]) -> Value {
    let [one] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(text) = to_text(one) else {
        return Value::Error(FormulaError::ValueError);
    };
    let mut out = String::with_capacity(text.len());
    let mut cap = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if cap {
                out.extend(ch.to_uppercase());
            } else {
                out.extend(ch.to_lowercase());
            }
            cap = false;
        } else {
            out.push(ch);
            cap = true;
        }
    }
    Value::Text(out)
}

fn text_split_of(args: &[Value], before: bool) -> Value {
    let [t, d] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(text), Some(delim)) = (to_text(t), to_text(d)) else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some((left, right)) = text.split_once(&delim) else {
        return Value::Error(FormulaError::NotAvailable);
    };
    Value::Text(if before { left } else { right }.to_owned())
}

fn value_of(args: &[Value]) -> Value {
    let [one] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(text) = to_text(one) else {
        return Value::Error(FormulaError::ValueError);
    };
    text.trim()
        .replace(',', "")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .map_or(Value::Error(FormulaError::ValueError), Value::Number)
}

fn clean_of(args: &[Value]) -> Value {
    let [one] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(text) = to_text(one) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Text(text.chars().filter(|c| !c.is_control()).collect())
}

fn rept_of(args: &[Value]) -> Value {
    let [t, count_val] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(text), Some(count)) = (to_text(t), to_non_neg_usize(count_val)) else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Text(text.repeat(count.min(10_000)))
}

fn eomonth_of(args: &[Value]) -> Value {
    let [Value::Date(serial), months] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(base_days), Some(offset_m)) = (to_trunc_i64(*serial), to_trunc_i64_val(months))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (y, m, _) = civil_from_days(base_days - EXCEL_EPOCH_OFFSET);
    let zero_m = i64::from(m) - 1 + offset_m + 1;
    let target_y = y + zero_m.div_euclid(12);
    let target_m = zero_m.rem_euclid(12) + 1;
    let last_day = days_from_civil(target_y, target_m, 1) - 1;
    Value::Date(i64_to_f64(last_day + EXCEL_EPOCH_OFFSET))
}

fn edate_of(args: &[Value]) -> Value {
    let [Value::Date(serial), months] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let (Some(base_days), Some(offset_m)) = (to_trunc_i64(*serial), to_trunc_i64_val(months))
    else {
        return Value::Error(FormulaError::ValueError);
    };
    let (y, m, d) = civil_from_days(base_days - EXCEL_EPOCH_OFFSET);
    let zero_m = i64::from(m) - 1 + offset_m;
    let target_y = y + zero_m.div_euclid(12);
    let target_m = zero_m.rem_euclid(12) + 1;
    let next_m_zero = zero_m + 1;
    let next_first = days_from_civil(
        y + next_m_zero.div_euclid(12),
        next_m_zero.rem_euclid(12) + 1,
        1,
    );
    let first = days_from_civil(target_y, target_m, 1);
    let max_day = next_first - first;
    let clamped_d = i64::from(d).min(max_day);
    Value::Date(i64_to_f64(first + clamped_d - 1 + EXCEL_EPOCH_OFFSET))
}

fn weekday_of(args: &[Value]) -> Value {
    let [Value::Date(serial)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    let Some(days) = to_trunc_i64(*serial) else {
        return Value::Error(FormulaError::ValueError);
    };
    // 1970-01-01 was Thursday (5 in Excel Sunday=1..Saturday=7).
    let unix_days = days - EXCEL_EPOCH_OFFSET;
    let excel_wd = (unix_days + 4).rem_euclid(7) + 1;
    Value::Number(i64_to_f64(excel_wd))
}

fn days_of(args: &[Value]) -> Value {
    let [Value::Date(end), Value::Date(start)] = args else {
        return Value::Error(FormulaError::ValueError);
    };
    Value::Number((end - start).floor())
}

fn to_trunc_i64(n: f64) -> Option<i64> {
    if n.is_finite() && (-4_503_599_627_370_496.0..=4_503_599_627_370_496.0).contains(&n.trunc()) {
        // ALLOW: truncated finite float checked inside +/- 2^52.
        #[allow(clippy::cast_possible_truncation)]
        Some(n.trunc() as i64)
    } else {
        None
    }
}

fn to_trunc_i64_val(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => to_trunc_i64(*n),
        _ => None,
    }
}

fn to_non_neg_usize(v: &Value) -> Option<usize> {
    usize::try_from(to_trunc_i64_val(v)?).ok()
}

fn to_pos_usize(v: &Value) -> Option<usize> {
    let n = to_non_neg_usize(v)?;
    (n >= 1).then_some(n)
}

fn i64_to_f64(v: i64) -> f64 {
    // ALLOW: date serials and weekday integers fit in f64's 53-bit mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use super::call;
    use crate::domain::formula::Value;

    #[test]
    fn stats_text_and_date_wave2_work() {
        let nums = [Value::Number(2.0), Value::Number(4.0), Value::Number(6.0)];
        assert_eq!(call("VAR", &nums), Some(Value::Number(4.0)));
        assert_eq!(call("STDEV", &nums), Some(Value::Number(2.0)));
        assert_eq!(
            call(
                "LARGE",
                &[
                    Value::Number(2.0),
                    Value::Number(9.0),
                    Value::Number(5.0),
                    Value::Number(1.0)
                ]
            ),
            Some(Value::Number(9.0))
        );
        assert_eq!(
            call("PROPER", &[Value::Text("hello WORLD".to_owned())]),
            Some(Value::Text("Hello World".to_owned()))
        );
        assert_eq!(
            call(
                "FIND",
                &[Value::Text("b".to_owned()), Value::Text("abc".to_owned())]
            ),
            Some(Value::Number(2.0))
        );
        assert_eq!(
            call(
                "TEXTBEFORE",
                &[Value::Text("a-b-c".to_owned()), Value::Text("-".to_owned())]
            ),
            Some(Value::Text("a".to_owned()))
        );
        assert_eq!(
            call("VALUE", &[Value::Text("1,234.5".to_owned())]),
            Some(Value::Number(1234.5))
        );
        assert_eq!(
            call("WEEKDAY", &[Value::Date(25_569.0)]), // 1970-01-01 = Thursday (5)
            Some(Value::Number(5.0))
        );
        assert_eq!(
            call("DAYS", &[Value::Date(25_579.0), Value::Date(25_569.0)]),
            Some(Value::Number(10.0))
        );
    }
}
