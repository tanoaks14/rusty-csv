//! Columnar pushdown for conditional aggregates: `SUMIF`, `COUNTIF`, `AVERAGEIF`.

use crate::domain::address::col_to_index;
use crate::domain::formula::{Expr, FormulaError, Value};
use crate::domain::table::{ColumnData, Table};

#[derive(Clone, Copy)]
enum Cmp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
}

enum Criteria {
    Text(Cmp, String),
    Num(Cmp, f64),
}

impl Criteria {
    fn from_expr(expr: &Expr) -> Option<Self> {
        match expr {
            Expr::Number(n) if n.is_finite() => Some(Self::Num(Cmp::Eq, *n)),
            Expr::Negate(inner) => match inner.as_ref() {
                Expr::Number(n) if n.is_finite() => Some(Self::Num(Cmp::Eq, -*n)),
                _ => None,
            },
            Expr::Text(s) => Some(parse_criteria_str(s)),
            _ => None,
        }
    }

    fn matches(&self, col: &ColumnData, row: usize) -> bool {
        match (self, col) {
            (Self::Text(cmp, target), ColumnData::Text(vals)) => match cmp {
                Cmp::Eq => vals[row].eq_ignore_ascii_case(target),
                Cmp::Ne => !vals[row].eq_ignore_ascii_case(target),
                _ => false,
            },
            (Self::Num(cmp, target), ColumnData::Int(vals)) => {
                cmp_num(*cmp, i64_to_f64(vals[row]), *target)
            }
            (Self::Num(cmp, target), ColumnData::Float(vals)) => cmp_num(*cmp, vals[row], *target),
            _ => false,
        }
    }
}

fn parse_criteria_str(raw: &str) -> Criteria {
    let trimmed = raw.trim();
    for (prefix, cmp) in [
        (">=", Cmp::Ge),
        ("<=", Cmp::Le),
        ("<>", Cmp::Ne),
        ("!=", Cmp::Ne),
        (">", Cmp::Gt),
        ("<", Cmp::Lt),
        ("=", Cmp::Eq),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let r = rest.trim();
            if let Ok(n) = r.parse::<f64>()
                && n.is_finite()
            {
                return Criteria::Num(cmp, n);
            }
            return Criteria::Text(cmp, r.to_owned());
        }
    }
    if let Ok(n) = trimmed.parse::<f64>()
        && n.is_finite()
    {
        return Criteria::Num(Cmp::Eq, n);
    }
    Criteria::Text(Cmp::Eq, raw.to_owned())
}

fn cmp_num(cmp: Cmp, a: f64, b: f64) -> bool {
    if !a.is_finite() {
        return false;
    }
    match cmp {
        Cmp::Eq => (a - b).abs() == 0.0,
        Cmp::Ne => (a - b).abs() != 0.0,
        Cmp::Gt => a > b,
        Cmp::Ge => a >= b,
        Cmp::Lt => a < b,
        Cmp::Le => a <= b,
    }
}

type CondList<'a> = (Vec<(&'a ColumnData, Criteria)>, usize, usize);

/// Evaluate single-range `COUNTIF`, `COUNTIFS`, `SUMIF`, `SUMIFS`, or `AVERAGEIF`
/// directly over contiguous [`ColumnData`] slices.
pub(crate) fn try_eval_cond(table: &Table, name: &str, args: &[Expr]) -> Option<Value> {
    match (name, args) {
        ("COUNTIF", [Expr::Range { start, end }, crit_expr]) => {
            let (crit_col, lo, hi) = resolve_col_range(table, start, end)?;
            let crit = Criteria::from_expr(crit_expr)?;
            let count = (lo..hi).filter(|&r| crit.matches(crit_col, r)).count();
            Some(Value::Number(f64::from(
                u32::try_from(count).unwrap_or(u32::MAX),
            )))
        }
        ("COUNTIFS", pairs) if pairs.len() >= 2 && pairs.len().is_multiple_of(2) => {
            eval_countifs(table, pairs)
        }
        ("SUMIFS", rest) if rest.len() >= 3 && (rest.len() - 1).is_multiple_of(2) => {
            eval_sumifs(table, rest)
        }
        (
            "SUMIF" | "AVERAGEIF",
            [
                Expr::Range { start: cs, end: ce },
                crit_expr,
                Expr::Range { start: vs, end: ve },
            ],
        ) => {
            let (crit_col, lo, hi) = resolve_col_range(table, cs, ce)?;
            let (val_col, vlo, vhi) = resolve_col_range(table, vs, ve)?;
            if lo != vlo || hi != vhi {
                return None;
            }
            let crit = Criteria::from_expr(crit_expr)?;
            let (sum, count) = sum_matching(crit_col, val_col, lo, hi, &crit)?;
            if name == "AVERAGEIF" {
                if count == 0 {
                    Some(Value::Error(FormulaError::DivByZero))
                } else {
                    Some(Value::Number(sum / f64::from(count)))
                }
            } else {
                Some(Value::Number(sum))
            }
        }
        _ => None,
    }
}

fn eval_countifs(table: &Table, pairs: &[Expr]) -> Option<Value> {
    let (conds, lo, hi) = parse_criteria_pairs(table, pairs)?;
    let count = (lo..hi)
        .filter(|&r| conds.iter().all(|(col, c)| c.matches(col, r)))
        .count();
    Some(Value::Number(f64::from(
        u32::try_from(count).unwrap_or(u32::MAX),
    )))
}

fn eval_sumifs(table: &Table, rest: &[Expr]) -> Option<Value> {
    let (Expr::Range { start: vs, end: ve }, pairs) = (&rest[0], &rest[1..]) else {
        return None;
    };
    let (val_col, vlo, vhi) = resolve_col_range(table, vs, ve)?;
    let (conds, lo, hi) = parse_criteria_pairs(table, pairs)?;
    if vlo != lo || vhi != hi {
        return None;
    }
    let mut sum = 0.0;
    for r in lo..hi {
        if conds.iter().all(|(col, c)| c.matches(col, r)) {
            match val_col {
                ColumnData::Int(v) => sum += i64_to_f64(v[r]),
                ColumnData::Float(v) if v[r].is_finite() => sum += v[r],
                ColumnData::Float(_) => {}
                _ => return None,
            }
        }
    }
    Some(Value::Number(sum))
}

fn parse_criteria_pairs<'a>(table: &'a Table, pairs: &[Expr]) -> Option<CondList<'a>> {
    let mut conds = Vec::with_capacity(pairs.len() / 2);
    let mut bounds: Option<(usize, usize)> = None;
    for pair in pairs.as_chunks::<2>().0 {
        let [Expr::Range { start, end }, crit_expr] = pair else {
            return None;
        };
        let (col, lo, hi) = resolve_col_range(table, start, end)?;
        if let Some((blo, bhi)) = bounds {
            if blo != lo || bhi != hi {
                return None;
            }
        } else {
            bounds = Some((lo, hi));
        }
        conds.push((col, Criteria::from_expr(crit_expr)?));
    }
    let (lo, hi) = bounds?;
    Some((conds, lo, hi))
}

fn sum_matching(
    crit_col: &ColumnData,
    val_col: &ColumnData,
    lo: usize,
    hi: usize,
    crit: &Criteria,
) -> Option<(f64, u32)> {
    let mut sum = 0.0;
    let mut count = 0_u32;
    match val_col {
        ColumnData::Int(vals) => {
            for (r, &v) in vals.iter().enumerate().take(hi).skip(lo) {
                if crit.matches(crit_col, r) {
                    sum += i64_to_f64(v);
                    count = count.saturating_add(1);
                }
            }
        }
        ColumnData::Float(vals) => {
            for (r, &v) in vals.iter().enumerate().take(hi).skip(lo) {
                if crit.matches(crit_col, r) && v.is_finite() {
                    sum += v;
                    count = count.saturating_add(1);
                }
            }
        }
        _ => return None,
    }
    Some((sum, count))
}

fn resolve_col_range<'a>(
    table: &'a Table,
    start: &crate::domain::formula::CellRef,
    end: &crate::domain::formula::CellRef,
) -> Option<(&'a ColumnData, usize, usize)> {
    if start.column != end.column {
        return None;
    }
    let idx = col_to_index(&start.column)?;
    let col = table.columns().get(idx)?;
    let lo_1 = start.row.min(end.row);
    let hi_1 = start.row.max(end.row);
    let lo = usize::try_from(lo_1.checked_sub(1)?).ok()?;
    let hi = usize::try_from(hi_1).ok()?.min(col.len());
    if lo >= hi {
        Some((col, 0, 0))
    } else {
        Some((col, lo, hi))
    }
}

fn i64_to_f64(v: i64) -> f64 {
    // ALLOW: spreadsheet Value::Number is f64 (matches TableResolver).
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::cell::ColumnType;
    use crate::domain::formula::Value;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::formula::{TableResolver, evaluate_with, try_eval_table_fast};

    #[test]
    fn cond_pushdown_matches_scalar_evaluator() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "region".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "qty".to_owned(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec!["East".into(), "South".into(), "South".into()]),
                ColumnData::Int(vec![10, 20, 40]),
            ],
        )?;
        let res = TableResolver::new(&table);
        for f in [
            "COUNTIF(A1:A3, \"South\")",
            "SUMIF(A1:A3, \"South\", B1:B3)",
            "AVERAGEIF(A1:A3, \"South\", B1:B3)",
            "COUNTIF(B1:B3, \">=20\")",
            "COUNTIFS(A1:A3, \"South\", B1:B3, \">=30\")",
            "SUMIFS(B1:B3, A1:A3, \"South\", B1:B3, \">=30\")",
        ] {
            assert_eq!(
                try_eval_table_fast(&table, f)?,
                Some(evaluate_with(f, &res)?)
            );
        }
        assert_eq!(
            try_eval_table_fast(&table, "SUMIF(A1:A3, \"south\", B1:B3)")?,
            Some(Value::Number(60.0))
        );
        Ok(())
    }
}
