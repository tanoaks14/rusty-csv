//! Grouped aggregation executor for SQL `GROUP BY` and aggregate queries.

use std::collections::HashMap;

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{SheetResolver, format_value};
use crate::sql::exec::{read_val, resolve_col, row_matches, val_num, val_text};
use crate::sql::{SelectItem, SqlAgg, SqlQuery, WhereCond};

type GroupResult = AppResult<(Vec<String>, Vec<Vec<CellEntry>>)>;
type AggSpec = (SqlAgg, Option<usize>);
type GroupBuckets = (Vec<Vec<String>>, HashMap<Vec<String>, Vec<usize>>);
type GroupColMap = (Vec<String>, Vec<Result<usize, usize>>);

pub(super) fn exec_grouped(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    q: &SqlQuery,
) -> GroupResult {
    let grp_cols: Vec<usize> = q
        .group_by
        .iter()
        .map(|g| resolve_col(sheet, g))
        .collect::<AppResult<_>>()?;
    let agg_specs = collect_agg_specs(sheet, q)?;
    let (order, buckets) = build_group_buckets(sheet, resolver, matching, &grp_cols);
    let (headers, col_map) = map_group_columns(sheet, q, &grp_cols)?;
    let mut rows = Vec::with_capacity(order.len());
    for key in order {
        let ridxs = &buckets[&key];
        let mut out_row = Vec::with_capacity(col_map.len());
        for &slot in &col_map {
            match slot {
                Ok(gp) => out_row.push(CellEntry::Value(Value::Text(key[gp].clone()))),
                Err(ai) => {
                    let (func, col_opt) = agg_specs[ai];
                    let val = compute_agg(sheet, resolver, ridxs, func, col_opt);
                    out_row.push(CellEntry::Value(Value::Number(val)));
                }
            }
        }
        rows.push(out_row);
    }
    Ok((headers, rows))
}

fn collect_agg_specs(sheet: &Sheet, q: &SqlQuery) -> AppResult<Vec<AggSpec>> {
    q.select
        .iter()
        .filter_map(|item| match item {
            SelectItem::Agg { func, col, .. } => Some((*func, col)),
            _ => None,
        })
        .map(|(f, col)| {
            if col == "*" {
                Ok((f, None))
            } else {
                Ok((f, Some(resolve_col(sheet, col)?)))
            }
        })
        .collect()
}

fn build_group_buckets(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    grp_cols: &[usize],
) -> GroupBuckets {
    let mut order: Vec<Vec<String>> = Vec::new();
    let mut buckets: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    if matching.is_empty() && grp_cols.is_empty() {
        order.push(vec![]);
        buckets.insert(vec![], vec![]);
    }
    for &r in matching {
        let key: Vec<String> = grp_cols
            .iter()
            .map(|&c| val_text(read_val(sheet, resolver, c, r).as_ref()))
            .collect();
        if !buckets.contains_key(&key) {
            order.push(key.clone());
        }
        buckets.entry(key).or_default().push(r);
    }
    (order, buckets)
}

fn map_group_columns(sheet: &Sheet, q: &SqlQuery, grp_cols: &[usize]) -> AppResult<GroupColMap> {
    let mut headers = Vec::new();
    let mut col_map = Vec::new();
    let mut agg_idx = 0_usize;
    for item in &q.select {
        match item {
            SelectItem::Col { name, alias } => {
                let target = resolve_col(sheet, name)?;
                let gp = grp_cols.iter().position(|&c| c == target).ok_or_else(|| {
                    AppError::InvalidInput(format!("column '{name}' must be in GROUP BY"))
                })?;
                headers.push(alias.clone());
                col_map.push(Ok(gp));
            }
            SelectItem::Agg { alias, .. } => {
                headers.push(alias.clone());
                col_map.push(Err(agg_idx));
                agg_idx += 1;
            }
            SelectItem::Star | SelectItem::Expr { .. } | SelectItem::Window(_) => {}
        }
    }
    Ok((headers, col_map))
}

fn compute_agg(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    ridxs: &[usize],
    func: SqlAgg,
    col_opt: Option<usize>,
) -> f64 {
    if func == SqlAgg::Count && col_opt.is_none() {
        return usize_f64(ridxs.len());
    }
    let Some(col) = col_opt else {
        return 0.0;
    };
    let mut nums = Vec::new();
    for &r in ridxs {
        if let Some(n) = val_num(read_val(sheet, resolver, col, r).as_ref()) {
            nums.push(n);
        }
    }
    if nums.is_empty() {
        return 0.0;
    }
    match func {
        SqlAgg::Sum => nums.iter().copied().sum(),
        SqlAgg::Avg => nums.iter().copied().sum::<f64>() / usize_f64(nums.len()),
        SqlAgg::Min => nums.iter().copied().reduce(f64::min).unwrap_or(0.0),
        SqlAgg::Max => nums.iter().copied().reduce(f64::max).unwrap_or(0.0),
        SqlAgg::Count => usize_f64(nums.len()),
        SqlAgg::Median => {
            nums.sort_by(f64::total_cmp);
            let mid = nums.len() / 2;
            if nums.len().is_multiple_of(2) {
                f64::midpoint(nums[mid - 1], nums[mid])
            } else {
                nums[mid]
            }
        }
    }
}

fn usize_f64(n: usize) -> f64 {
    // ALLOW: row counts fit cleanly in f64 mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}

pub(super) fn apply_having(
    headers: &[String],
    rows: Vec<Vec<CellEntry>>,
    having: &[WhereCond],
) -> AppResult<Vec<Vec<CellEntry>>> {
    let tmp = Sheet::new(headers.to_vec(), rows);
    let h_res = SheetResolver::new(&tmp);
    let h_idx: Vec<(usize, &WhereCond)> = having
        .iter()
        .map(|w| Ok((resolve_col(&tmp, &w.col)?, w)))
        .collect::<AppResult<_>>()?;
    Ok((0..tmp.nrows())
        .filter(|&r| row_matches(&tmp, &h_res, r, &h_idx))
        .map(|r| tmp.rows()[r].clone())
        .collect())
}

pub(super) fn dedup_rows(rows: &mut Vec<Vec<CellEntry>>) {
    let mut seen = HashSet::new();
    rows.retain(|row| {
        let key: Vec<String> = row
            .iter()
            .map(|c| match c {
                CellEntry::Value(v) => format_value(v),
                _ => String::new(),
            })
            .collect();
        seen.insert(key)
    });
}

pub(super) fn sort_rows(
    headers: &[String],
    rows: &mut [Vec<CellEntry>],
    col: &str,
    asc: bool,
) -> AppResult<()> {
    let ord_idx = headers
        .iter()
        .position(|h| h.eq_ignore_ascii_case(col))
        .ok_or_else(|| AppError::InvalidInput(format!("ORDER BY unknown column '{col}'")))?;
    rows.sort_by(|a, b| {
        let ord = cmp_cell(&a[ord_idx], &b[ord_idx]);
        if asc { ord } else { ord.reverse() }
    });
    Ok(())
}

fn cmp_cell(a: &CellEntry, b: &CellEntry) -> Ordering {
    match (a, b) {
        (CellEntry::Value(Value::Number(x)), CellEntry::Value(Value::Number(y))) => x.total_cmp(y),
        (CellEntry::Value(x), CellEntry::Value(y)) => format_value(x)
            .to_lowercase()
            .cmp(&format_value(y).to_lowercase()),
        (CellEntry::Empty, CellEntry::Empty) => Ordering::Equal,
        (CellEntry::Empty, _) => Ordering::Less,
        (_, CellEntry::Empty) => Ordering::Greater,
        _ => Ordering::Equal,
    }
}
