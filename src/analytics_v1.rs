//! Beyond-Excel data-science helpers: `value_counts`, `O(N)` `rolling_stats`,
//! and one-shot `auto_eda` dataset profiling.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;

pub use crate::analytics_eda::auto_eda;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{SheetResolver, format_value};

/// One frequency entry returned by [`value_counts`].
#[derive(Debug, Clone, PartialEq)]
pub struct ValueCount {
    pub value: String,
    pub count: usize,
    pub pct: f64,
    pub cum_pct: f64,
}

/// Summary and preview endpoints of an `O(N)` sliding-window calculation.
#[derive(Debug, Clone, PartialEq)]
pub struct RollingReport {
    pub window: usize,
    pub op: String,
    pub count: usize,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub head: Vec<f64>,
    pub tail: Vec<f64>,
}

pub(crate) fn usize_f64(n: usize) -> f64 {
    // ALLOW: row counts fit cleanly in f64 mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}

/// Count distinct values in `col`, sorted by frequency descending.
pub fn value_counts(sheet: &Sheet, col: &str, top: usize) -> AppResult<(usize, Vec<ValueCount>)> {
    let idx = sheet.find_column(col)?;
    let total = sheet.nrows();
    let resolver = SheetResolver::new(sheet);
    let mut counts: HashMap<String, usize> = HashMap::new();
    for r in 0..total {
        let key = match sheet.get(idx, r) {
            Some(CellEntry::Value(v)) => format_value(v),
            Some(CellEntry::Formula(_)) => resolver
                .eval_coords(idx, r)
                .map_or_else(String::new, |v| format_value(&v)),
            _ => String::new(),
        };
        *counts.entry(key).or_insert(0) += 1;
    }
    let mut sorted: Vec<(String, usize)> = counts.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let denom = usize_f64(total.max(1));
    let mut cum = 0_usize;
    let limit = if top == 0 { sorted.len() } else { top };
    let items = sorted
        .into_iter()
        .take(limit)
        .map(|(value, count)| {
            cum += count;
            ValueCount {
                value,
                count,
                pct: (usize_f64(count) / denom) * 100.0,
                cum_pct: (usize_f64(cum) / denom) * 100.0,
            }
        })
        .collect();
    Ok((total, items))
}

/// Render [`value_counts`] output as an aligned text table with Unicode bars.
pub fn format_value_counts(col: &str, total: usize, items: &[ValueCount]) -> String {
    let max_c = items.iter().map(|i| i.count).max().unwrap_or(1).max(1);
    let mut out = format!("Value Counts: {col} ({total} rows)\n");
    for item in items {
        let lbl = if item.value.is_empty() {
            "(empty)"
        } else {
            &item.value
        };
        let bar = "█".repeat((item.count * 20) / max_c);
        let _ = writeln!(
            out,
            "  {lbl:<20} {:>8}  {:>6.2}%  cum {:>6.2}%  {bar}",
            item.count, item.pct, item.cum_pct
        );
    }
    out
}

/// Compute `O(N)` sliding-window statistics (`mean`, `sum`, `std`, `min`, `max`, `zscore`).
pub fn rolling_stats(values: &[f64], window: usize, op: &str) -> AppResult<RollingReport> {
    if window < 2 || window > values.len() {
        return Err(AppError::InvalidInput(format!(
            "window must be in 2..={} (got {window})",
            values.len()
        )));
    }
    let op_low = op.trim().to_ascii_lowercase();
    let series = match op_low.as_str() {
        "mean" | "sum" | "std" | "zscore" => rolling_sum_op(values, window, &op_low),
        "min" => rolling_extreme(values, window, true),
        "max" => rolling_extreme(values, window, false),
        other => {
            return Err(AppError::InvalidInput(format!(
                "unknown rolling op '{other}' (use mean, sum, std, min, max, zscore)"
            )));
        }
    };
    let count = series.len();
    let min = series.iter().copied().reduce(f64::min).unwrap_or(0.0);
    let max = series.iter().copied().reduce(f64::max).unwrap_or(0.0);
    let avg = series.iter().copied().sum::<f64>() / usize_f64(count.max(1));
    let head = series.iter().copied().take(5).collect();
    let tail = series[count.saturating_sub(5)..].to_vec();
    Ok(RollingReport {
        window,
        op: op_low,
        count,
        min,
        max,
        mean: avg,
        head,
        tail,
    })
}

fn rolling_sum_op(values: &[f64], window: usize, op: &str) -> Vec<f64> {
    let wf = usize_f64(window);
    let mut sum = 0.0;
    let mut sum_sq = 0.0;
    let mut out = Vec::with_capacity(values.len() - window + 1);
    for (i, &v) in values.iter().enumerate() {
        sum += v;
        sum_sq += v * v;
        if i >= window {
            let old = values[i - window];
            sum -= old;
            sum_sq -= old * old;
        }
        if i + 1 >= window {
            let avg = sum / wf;
            let var = ((sum_sq / wf) - avg * avg).max(0.0);
            let sd = var.sqrt();
            let val = match op {
                "sum" => sum,
                "std" => sd,
                "zscore" => {
                    if sd > 0.0 {
                        (v - avg) / sd
                    } else {
                        0.0
                    }
                }
                _ => avg,
            };
            out.push(val);
        }
    }
    out
}

fn rolling_extreme(values: &[f64], window: usize, is_min: bool) -> Vec<f64> {
    let mut dq: VecDeque<usize> = VecDeque::with_capacity(window);
    let mut out = Vec::with_capacity(values.len() - window + 1);
    for (i, &v) in values.iter().enumerate() {
        while let Some(&front) = dq.front() {
            if front + window <= i {
                dq.pop_front();
            } else {
                break;
            }
        }
        while let Some(&back) = dq.back() {
            let drop = if is_min {
                values[back] >= v
            } else {
                values[back] <= v
            };
            if drop {
                dq.pop_back();
            } else {
                break;
            }
        }
        dq.push_back(i);
        if i + 1 >= window
            && let Some(&front) = dq.front()
        {
            out.push(values[front]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{auto_eda, rolling_stats, value_counts};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn value_counts_and_rolling_and_eda() -> AppResult<()> {
        let mut s = Sheet::new(vec!["cat".into(), "x".into(), "y".into()], vec![]);
        for (i, (c, x, y)) in [
            ("A", "10", "20"),
            ("A", "20", "40"),
            ("B", "30", "60"),
            ("B", "40", "80"),
        ]
        .iter()
        .enumerate()
        {
            s.set_input(&format!("A{}", i + 1), c)?;
            s.set_input(&format!("B{}", i + 1), x)?;
            s.set_input(&format!("C{}", i + 1), y)?;
        }
        let (total, vc) = value_counts(&s, "cat", 10)?;
        assert_eq!(total, 4);
        assert!((vc[0].pct + vc[1].pct - 100.0).abs() < 1e-6);

        let r_mean = rolling_stats(&[10.0, 20.0, 30.0, 40.0], 2, "mean")?;
        assert_eq!(r_mean.head, vec![15.0, 25.0, 35.0]);
        assert_eq!(
            rolling_stats(&[10.0, 20.0, 5.0, 40.0], 2, "min")?.head,
            vec![10.0, 5.0, 5.0]
        );
        assert_eq!(
            rolling_stats(&[10.0, 20.0, 5.0, 40.0], 2, "max")?.head,
            vec![20.0, 20.0, 40.0]
        );

        let eda = auto_eda(&s)?;
        assert!(eda.contains("Auto-EDA Report: 4 rows x 3 cols"));
        assert!(eda.contains("[NUM] x:"));
        assert!(eda.contains("Strong correlations"));
        Ok(())
    }
}
