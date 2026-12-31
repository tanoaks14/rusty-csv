//! Executor for parsed SQL queries against an in-memory [`Sheet`].

use std::cmp::Ordering;

use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{SheetResolver, format_value};
use crate::sql::group::exec_grouped;
use crate::sql::{Combinator, SelectItem, SqlQuery, WhereCond, WhereOp, parse_sql};

/// Execute a SQL query against `sheet` and return the result as a new [`Sheet`].
pub fn query_sheet(sheet: &Sheet, sql: &str) -> AppResult<Sheet> {
    let q = parse_sql(sql)?;
    let resolver = SheetResolver::new(sheet);
    let where_idx: Vec<(usize, &WhereCond)> = q
        .filters
        .iter()
        .map(|w| Ok((resolve_col(sheet, &w.col)?, w)))
        .collect::<AppResult<_>>()?;
    let mut matching = Vec::new();
    for row in 0..sheet.nrows() {
        if row_matches(sheet, &resolver, row, &where_idx) {
            matching.push(row);
        }
    }
    let has_agg =
        !q.group_by.is_empty() || q.select.iter().any(|s| matches!(s, SelectItem::Agg { .. }));
    let (headers, mut rows) = if has_agg {
        exec_grouped(sheet, &resolver, &matching, &q)?
    } else {
        exec_project(sheet, &resolver, &matching, &q)?
    };
    if let Some((ref col, asc)) = q.order_by {
        let ord_idx = headers
            .iter()
            .position(|h| h.eq_ignore_ascii_case(col))
            .ok_or_else(|| AppError::InvalidInput(format!("ORDER BY unknown column '{col}'")))?;
        rows.sort_by(|a, b| {
            let ord = cmp_cell(&a[ord_idx], &b[ord_idx]);
            if asc { ord } else { ord.reverse() }
        });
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

fn row_matches(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    row: usize,
    where_idx: &[(usize, &WhereCond)],
) -> bool {
    let mut acc = true;
    for (pos, &(col, cond)) in where_idx.iter().enumerate() {
        let cell = read_val(sheet, resolver, col, row);
        let hit = eval_cond(cell.as_ref(), cond);
        if pos == 0 {
            acc = hit;
        } else {
            acc = match cond.comb {
                Combinator::And => acc && hit,
                Combinator::Or => acc || hit,
            };
        }
    }
    acc
}

fn eval_cond(cell: Option<&Value>, cond: &WhereCond) -> bool {
    let text = val_text(cell);
    let rhs_num = cond.rhs.parse::<f64>().ok().filter(|n| n.is_finite());
    let cell_num = val_num(cell);
    if let (Some(a), Some(b)) = (cell_num, rhs_num) {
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
            if let Some(rest) = rem.strip_prefix(part) {
                rem = rest;
            } else {
                return false;
            }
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

fn exec_project(
    sheet: &Sheet,
    resolver: &SheetResolver<'_>,
    matching: &[usize],
    q: &SqlQuery,
) -> AppResult<(Vec<String>, Vec<Vec<CellEntry>>)> {
    let mut cols = Vec::new();
    let mut headers = Vec::new();
    for item in &q.select {
        match item {
            SelectItem::Star => {
                for (i, h) in sheet.headers().iter().enumerate() {
                    cols.push(i);
                    headers.push(h.clone());
                }
            }
            SelectItem::Col { name, alias } => {
                cols.push(resolve_col(sheet, name)?);
                headers.push(alias.clone());
            }
            SelectItem::Agg { .. } => {}
        }
    }
    let mut rows = Vec::with_capacity(matching.len());
    for &r in matching {
        let mut out_row = Vec::with_capacity(cols.len());
        for &c in &cols {
            let entry = match read_val(sheet, resolver, c, r) {
                Some(v) => CellEntry::Value(v),
                None => CellEntry::Empty,
            };
            out_row.push(entry);
        }
        rows.push(out_row);
    }
    Ok((headers, rows))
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
    fn sql_where_group_order_limit() -> AppResult<()> {
        let s = demo()?;
        let res = query_sheet(
            &s,
            "SELECT region, SUM(qty) AS total, MEDIAN(qty) AS med FROM t WHERE qty >= 10 GROUP BY region ORDER BY total DESC LIMIT 2",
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
    fn sql_like_and_or() -> AppResult<()> {
        let s = demo()?;
        let res = query_sheet(&s, "SELECT * FROM t WHERE region LIKE 'Nor%' OR price = 20")?;
        assert_eq!(res.nrows(), 3);
        Ok(())
    }
}
