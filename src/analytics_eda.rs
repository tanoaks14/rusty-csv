//! One-shot exploratory data analysis (`EDA`) summary for [`Sheet`].

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::analytics_v1::usize_f64;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::AppResult;
use crate::formula::{SheetResolver, format_value};
use crate::ml::timeseries::detect_anomalies_mad;
use crate::num::ops::{corr_matrix, mean, std_dev};

/// Produce a one-shot exploratory data analysis (`EDA`) summary for `sheet`.
pub fn auto_eda(sheet: &Sheet) -> AppResult<String> {
    let nrows = sheet.nrows();
    let ncols = sheet.ncols();
    let total_cells = nrows.saturating_mul(ncols);
    let mut missing_total = 0_usize;
    let mut out = format!("Auto-EDA Report: {nrows} rows x {ncols} cols\n");
    let mut num_cols: Vec<(String, Vec<f64>)> = Vec::new();
    let resolver = SheetResolver::new(sheet);
    for c in 0..ncols {
        let (miss, num_opt) = profile_col(sheet, &resolver, c, &mut out);
        missing_total += miss;
        if let Some(pair) = num_opt
            && num_cols.len() < 12
        {
            num_cols.push(pair);
        }
    }
    let overall_miss = (usize_f64(missing_total) / usize_f64(total_cells.max(1))) * 100.0;
    let _ = writeln!(
        out,
        "Missing cells: {missing_total}/{total_cells} ({overall_miss:.2}%)"
    );
    append_strong_corrs(&mut out, &num_cols);
    Ok(out)
}

fn profile_col(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    col: usize,
    out: &mut String,
) -> (usize, Option<(String, Vec<f64>)>) {
    let nrows = sheet.nrows();
    let name = &sheet.headers()[col];
    let mut nums = Vec::new();
    let mut cats: HashMap<String, usize> = HashMap::new();
    let mut miss = 0_usize;
    for r in 0..nrows {
        let val = match sheet.get(col, r) {
            Some(CellEntry::Empty) | None => None,
            Some(CellEntry::Value(v)) => Some(v.clone()),
            Some(CellEntry::Formula(_)) => resolver.eval_coords(col, r),
        };
        match val {
            None => miss += 1,
            Some(Value::Number(n)) if n.is_finite() => nums.push(n),
            Some(Value::Text(s)) if s.trim().is_empty() => miss += 1,
            Some(v) => *cats.entry(format_value(&v)).or_insert(0) += 1,
        }
    }
    let miss_pct = (usize_f64(miss) / usize_f64(nrows.max(1))) * 100.0;
    if nums.len() >= 2 && nums.len() >= cats.values().sum::<usize>() {
        fmt_num_col(out, name, &nums, miss_pct);
        return (miss, Some((name.clone(), nums)));
    }
    fmt_cat_col(out, name, cats, nrows, miss_pct);
    (miss, None)
}

fn fmt_num_col(out: &mut String, name: &str, nums: &[f64], miss_pct: f64) {
    let mut sorted = nums.to_vec();
    sorted.sort_by(f64::total_cmp);
    let (q1, med, q3) = (
        sorted[sorted.len() / 4],
        sorted[sorted.len() / 2],
        sorted[(sorted.len() * 3) / 4],
    );
    let anom = detect_anomalies_mad(nums, 3.5).map_or(0, |r| r.outliers.len());
    let _ = writeln!(
        out,
        "  [NUM] {name}: n={} miss={miss_pct:.1}% mean={:.2} std={:.2} min={:.2} Q1={q1:.2} med={med:.2} Q3={q3:.2} max={:.2} outliers={anom}",
        nums.len(),
        mean(nums),
        std_dev(nums),
        sorted[0],
        sorted[sorted.len() - 1],
    );
}

fn fmt_cat_col(
    out: &mut String,
    name: &str,
    cats: HashMap<String, usize>,
    nrows: usize,
    miss_pct: f64,
) {
    let mut top: Vec<(String, usize)> = cats.into_iter().collect();
    top.sort_by_key(|entry| std::cmp::Reverse(entry.1));
    let preview: Vec<String> = top
        .iter()
        .take(3)
        .map(|(k, v)| {
            format!(
                "{k}({:.1}%)",
                (usize_f64(*v) / usize_f64(nrows.max(1))) * 100.0
            )
        })
        .collect();
    let _ = writeln!(
        out,
        "  [CAT] {name}: miss={miss_pct:.1}% distinct={} top=[{}]",
        top.len(),
        preview.join(", ")
    );
}

fn append_strong_corrs(out: &mut String, num_cols: &[(String, Vec<f64>)]) {
    if num_cols.len() < 2 {
        return;
    }
    let len0 = num_cols[0].1.len();
    if num_cols.iter().any(|(_, v)| v.len() != len0) {
        return;
    }
    let refs: Vec<&[f64]> = num_cols.iter().map(|(_, v)| v.as_slice()).collect();
    if let Ok(mat) = corr_matrix(&refs) {
        let mut pairs = Vec::new();
        for i in 0..num_cols.len() {
            for j in (i + 1)..num_cols.len() {
                let r = mat[i][j];
                if r.is_finite() && r.abs() >= 0.5 {
                    pairs.push(format!("{}-{}={r:.3}", num_cols[i].0, num_cols[j].0));
                }
            }
        }
        if !pairs.is_empty() {
            let _ = writeln!(out, "Strong correlations (|r|>=0.5): {}", pairs.join(", "));
        }
    }
}
