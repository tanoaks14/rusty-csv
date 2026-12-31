//! Executor for parsed SQL v2 queries against an in-memory [`Sheet`].

use std::path::Path;

use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{SheetResolver, format_value};
use crate::sql::group::{apply_having, dedup_rows, exec_grouped, sort_rows};
use crate::sql::join_sql::apply_sql_join;
use crate::sql::window::{compute_window_col, eval_arith_expr};
use crate::sql::{Combinator, SelectItem, SqlQuery, WhereCond, WhereOp, parse_sql};

/// Execute a SQL query against `sheet` without external `JOIN` base restriction.
pub fn query_sheet(sheet: &Sheet, sql: &str) -> AppResult<Sheet> {
    query_sheet_in_dir(sheet, sql, None)
}

/// Execute a SQL query against `sheet`, constraining any `JOIN` file to `base_dir`.
pub fn query_sheet_in_dir(sheet: &Sheet, sql: &str, base_dir: Option<&Path>) -> AppResult<Sheet> {
    let q = parse_sql(sql)?;
    let joined_owned;
    let src = if let Some(ref spec) = q.join {
        joined_owned = apply_sql_join(sheet, spec, base_dir)?;
        &joined_owned
    } else {
        sheet
    };
    let resolver = SheetResolver::new(src);
    let where_idx: Vec<(usize, &WhereCond)> = q
        .filters
        .iter()
        .map(|w| Ok((resolve_col(src, &w.col)?, w)))
        .collect::<AppResult<_>>()?;
    let matching: Vec<usize> = (0..src.nrows())
        .filter(|&row| row_matches(src, &resolver, row, &where_idx))
        .collect();
    let has_agg =
        !q.group_by.is_empty() || q.select.iter().any(|s| matches!(s, SelectItem::Agg { .. }));
    let (headers, mut rows) = if has_agg {
        exec_grouped(src, &resolver, &matching, &q)?
    } else {
        exec_project(src, &resolver, &matching, &q)?
    };
    if !q.having.is_empty() {
        rows = apply_having(&headers, rows, &q.having)?;
    }
    if q.distinct {
        dedup_rows(&mut rows);
    }
    if let Some((ref col, asc)) = q.order_by {
        sort_rows(&headers, &mut rows, col, asc)?;
    }
    if let Some(lim) = q.limit {
        rows.truncate(lim);
    }
    Ok(Sheet::new(headers, rows))
}

pub(super) fn resolve_col(sheet: &Sheet, name: &str) -> AppResult<usize> {
    sheet
        .headers()
        .iter()
        .position(|h| h.eq_ignore_ascii_case(name))
        .or_else(|| col_to_index(name).filter(|&i| i < sheet.ncols()))
        .ok_or_else(|| AppError::InvalidInput(format!("unknown column '{name}'")))
}

pub(super) fn read_val(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    col: usize,
    row: usize,
) -> Option<Value> {
    match sheet.get(col, row)? {
        CellEntry::Empty => None,
        CellEntry::Value(v) => Some(v.clone()),
        CellEntry::Formula(_) => resolver.eval_coords(col, row),
    }
}

pub(super) fn val_text(val: Option<&Value>) -> String {
    val.map_or_else(String::new, format_value)
}

pub(super) fn val_num(val: Option<&Value>) -> Option<f64> {
    match val? {
        Value::Number(n) | Value::Date(n) if n.is_finite() => Some(*n),
        Value::Text(s) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()),
        _ => None,
    }
}

pub(super) fn row_matches(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    row: usize,
    where_idx: &[(usize, &WhereCond)],
) -> bool {
    let mut acc = true;
    for (pos, &(col, cond)) in where_idx.iter().enumerate() {
        let hit = eval_cond(read_val(sheet, resolver, col, row).as_ref(), cond);
        acc = if pos == 0 {
            hit
        } else {
            match cond.comb {
                Combinator::And => acc && hit,
                Combinator::Or => acc || hit,
            }
        };
    }
    acc
}

fn eval_cond(cell: Option<&Value>, cond: &WhereCond) -> bool {
    let text = val_text(cell);
    let rhs_num = cond.rhs.parse::<f64>().ok().filter(|n| n.is_finite());
    if let (Some(a), Some(b)) = (val_num(cell), rhs_num) {
        return match cond.op {
            WhereOp::Eq => (a - b).abs() == 0.0,
            WhereOp::Neq => (a - b).abs() != 0.0,
            WhereOp::Gt => a > b,
            WhereOp::Gte => a >= b,
            WhereOp::Lt => a < b,
            WhereOp::Lte => a <= b,
            WhereOp::Like => like_match(&text, &cond.rhs),
        };
    }
    match cond.op {
        WhereOp::Eq => text.eq_ignore_ascii_case(&cond.rhs),
        WhereOp::Neq => !text.eq_ignore_ascii_case(&cond.rhs),
        WhereOp::Gt => text.to_lowercase() > cond.rhs.to_lowercase(),
        WhereOp::Gte => text.to_lowercase() >= cond.rhs.to_lowercase(),
        WhereOp::Lt => text.to_lowercase() < cond.rhs.to_lowercase(),
        WhereOp::Lte => text.to_lowercase() <= cond.rhs.to_lowercase(),
        WhereOp::Like => like_match(&text, &cond.rhs),
    }
}

fn like_match(text: &str, pattern: &str) -> bool {
    let hay = text.to_lowercase();
    let pat = pattern.to_lowercase();
    let parts: Vec<&str> = pat.split('%').collect();
    if parts.len() == 1 {
        return hay == pat;
    }
    let mut rem = hay.as_str();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            let Some(rest) = rem.strip_prefix(part) else {
                return false;
            };
            rem = rest;
        } else if i == parts.len() - 1 {
            return rem.ends_with(part);
        } else if let Some(idx) = rem.find(part) {
            rem = &rem[idx + part.len()..];
        } else {
            return false;
        }
    }
    true
}

type ProjPlan<'a> = (
    Vec<String>,
    Vec<Result<usize, (&'a str, crate::sql::ArithOp, &'a str)>>,
    Vec<Option<Vec<CellEntry>>>,
);

fn exec_project(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    q: &SqlQuery,
) -> AppResult<(Vec<String>, Vec<Vec<CellEntry>>)> {
    let (headers, expanded, win_cols) = build_proj_plan(sheet, resolver, matching, q)?;
    let mut rows = Vec::with_capacity(matching.len());
    for (pos, &r) in matching.iter().enumerate() {
        let mut out_row = Vec::with_capacity(headers.len());
        for (ci, spec) in expanded.iter().enumerate() {
            let entry = if let Some(wc) = &win_cols[ci] {
                wc[pos].clone()
            } else {
                match spec {
                    Ok(col) => read_val(sheet, resolver, *col, r)
                        .map_or(CellEntry::Empty, CellEntry::Value),
                    Err((lhs, op, rhs)) => eval_arith_expr(sheet, resolver, r, (lhs, *op, rhs))
                        .map_or(CellEntry::Empty, |n| CellEntry::Value(Value::Number(n))),
                }
            };
            out_row.push(entry);
        }
        rows.push(out_row);
    }
    Ok((headers, rows))
}

fn build_proj_plan<'a>(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    q: &'a SqlQuery,
) -> AppResult<ProjPlan<'a>> {
    let mut headers = Vec::new();
    let mut win_cols: Vec<Option<Vec<CellEntry>>> = Vec::new();
    let mut expanded = Vec::new();
    for item in &q.select {
        match item {
            SelectItem::Star => {
                for (i, h) in sheet.headers().iter().enumerate() {
                    headers.push(h.clone());
                    expanded.push(Ok(i));
                    win_cols.push(None);
                }
            }
            SelectItem::Col { name, alias } => {
                headers.push(alias.clone());
                expanded.push(Ok(resolve_col(sheet, name)?));
                win_cols.push(None);
            }
            SelectItem::Expr {
                lhs,
                op,
                rhs,
                alias,
            } => {
                headers.push(alias.clone());
                expanded.push(Err((lhs.as_str(), *op, rhs.as_str())));
                win_cols.push(None);
            }
            SelectItem::Window(spec) => {
                headers.push(spec.alias.clone());
                expanded.push(Ok(usize::MAX));
                win_cols.push(Some(compute_window_col(sheet, resolver, matching, spec)?));
            }
            SelectItem::Agg { .. } => {}
        }
    }
    Ok((headers, expanded, win_cols))
}

#[cfg(test)]
mod tests {
    use super::query_sheet;
    use crate::domain::formula::Value;
    use crate::domain::sheet::{CellEntry, Sheet};
    use crate::error::AppResult;

    fn demo() -> AppResult<Sheet> {
        let mut s = Sheet::new(vec!["region".into(), "qty".into(), "price".into()], vec![]);
        for (i, (r, q, p)) in [
            ("North", "10", "5"),
            ("South", "20", "10"),
            ("North", "30", "15"),
            ("East", "40", "20"),
        ]
        .iter()
        .enumerate()
        {
            let row = i + 1;
            s.set_input(&format!("A{row}"), r)?;
            s.set_input(&format!("B{row}"), q)?;
            s.set_input(&format!("C{row}"), p)?;
        }
        Ok(s)
    }

    #[test]
    fn sql_where_group_order_limit_and_having() -> AppResult<()> {
        let s = demo()?;
        let res = query_sheet(
            &s,
            "SELECT region, SUM(qty) AS total, MEDIAN(qty) AS med FROM t WHERE qty >= 10 GROUP BY region HAVING total >= 40 ORDER BY total DESC LIMIT 2",
        )?;
        assert_eq!(res.nrows(), 2);
        assert_eq!(res.headers(), &["region", "total", "med"]);
        assert_eq!(
            res.get(0, 0),
            Some(&CellEntry::Value(Value::Text("North".into())))
        );
        assert_eq!(res.get(1, 0), Some(&CellEntry::Value(Value::Number(40.0))));
        Ok(())
    }

    #[test]
    fn sql_distinct_expr_and_window_functions() -> AppResult<()> {
        let s = demo()?;
        let dist = query_sheet(&s, "SELECT DISTINCT region FROM t ORDER BY region ASC")?;
        assert_eq!(dist.nrows(), 3);
        let expr = query_sheet(
            &s,
            "SELECT region, qty * price AS rev FROM t WHERE region = 'East'",
        )?;
        assert_eq!(
            expr.get(1, 0),
            Some(&CellEntry::Value(Value::Number(800.0)))
        );
        let win = query_sheet(
            &s,
            "SELECT region, qty, ROW_NUMBER() OVER (PARTITION BY region ORDER BY qty DESC) AS rn, SUM(qty) OVER (PARTITION BY region ORDER BY qty) AS rsum FROM t WHERE region = 'North' ORDER BY qty ASC",
        )?;
        assert_eq!(win.get(2, 0), Some(&CellEntry::Value(Value::Number(2.0))));
        assert_eq!(win.get(3, 1), Some(&CellEntry::Value(Value::Number(40.0))));
        Ok(())
    }

    #[test]
    fn sql_like_and_or() -> AppResult<()> {
        let s = demo()?;
        let res = query_sheet(&s, "SELECT * FROM t WHERE region LIKE 'Nor%' OR price = 20")?;
        assert_eq!(res.nrows(), 3);
        Ok(())
    }
}
