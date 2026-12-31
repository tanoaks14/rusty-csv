//! Parsing helpers for SQL v2 `SELECT`, `WHERE`/`HAVING`, `OVER (...)`, and `JOIN`.

use crate::error::{AppError, AppResult};
use crate::sql::{
    ArithOp, Combinator, SelectItem, SqlAgg, WhereCond, WhereOp, WinFunc, WindowSpec,
};

pub(super) fn is_clause_kw(tok: &str) -> bool {
    matches!(
        tok.to_ascii_uppercase().as_str(),
        "FROM" | "JOIN" | "INNER" | "LEFT" | "WHERE" | "GROUP" | "HAVING" | "ORDER" | "LIMIT"
    )
}

pub(super) fn is_pair(tokens: &[String], pos: usize, a: &str, b: &str) -> bool {
    tokens.get(pos).is_some_and(|t| t.eq_ignore_ascii_case(a))
        && tokens
            .get(pos + 1)
            .is_some_and(|t| t.eq_ignore_ascii_case(b))
}

pub(super) fn parse_order_by(
    tokens: &[String],
    pos: &mut usize,
) -> AppResult<Option<(String, bool)>> {
    if !is_pair(tokens, *pos, "ORDER", "BY") {
        return Ok(None);
    }
    *pos += 2;
    let col = tokens
        .get(*pos)
        .ok_or_else(|| AppError::InvalidInput("ORDER BY missing column".into()))?
        .clone();
    *pos += 1;
    let asc = match tokens.get(*pos).map(|s| s.to_ascii_uppercase()).as_deref() {
        Some("DESC") => {
            *pos += 1;
            false
        }
        Some("ASC") => {
            *pos += 1;
            true
        }
        _ => true,
    };
    Ok(Some((col, asc)))
}

pub(super) fn parse_limit(tokens: &[String], pos: &mut usize) -> AppResult<Option<usize>> {
    if !matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("LIMIT")) {
        return Ok(None);
    }
    *pos += 1;
    let raw = tokens
        .get(*pos)
        .ok_or_else(|| AppError::InvalidInput("LIMIT missing number".into()))?;
    raw.parse::<usize>()
        .map(Some)
        .map_err(|_| AppError::InvalidInput(format!("invalid LIMIT '{raw}'")))
}

pub(super) fn parse_select(tokens: &[String], pos: &mut usize) -> AppResult<Vec<SelectItem>> {
    let mut items = Vec::new();
    while let Some(tok) = tokens.get(*pos) {
        if is_clause_kw(tok) {
            break;
        }
        if tok == "," {
            *pos += 1;
            continue;
        }
        if tok == "*" {
            items.push(SelectItem::Star);
            *pos += 1;
            continue;
        }
        items.push(parse_select_item(tokens, pos)?);
    }
    if items.is_empty() {
        return Err(AppError::InvalidInput(
            "SELECT requires at least one column".into(),
        ));
    }
    Ok(items)
}

fn parse_select_item(tokens: &[String], pos: &mut usize) -> AppResult<SelectItem> {
    let tok = tokens[*pos].clone();
    if tokens.get(*pos + 1).map(String::as_str) == Some("(") {
        let arg_col = if tokens.get(*pos + 2).map(String::as_str) == Some(")") {
            *pos += 3;
            None
        } else {
            let c = tokens
                .get(*pos + 2)
                .ok_or_else(|| AppError::InvalidInput(format!("{tok}( missing column")))?
                .clone();
            if tokens.get(*pos + 3).map(String::as_str) != Some(")") {
                return Err(AppError::InvalidInput(format!("{tok}( missing ')'")));
            }
            *pos += 4;
            Some(c)
        };
        if matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("OVER")) {
            return Ok(SelectItem::Window(parse_window_spec(
                tokens, pos, &tok, arg_col,
            )?));
        }
        let col = arg_col.ok_or_else(|| AppError::InvalidInput(format!("{tok}() needs column")))?;
        let func = parse_agg(&tok)?;
        let alias = maybe_alias(tokens, pos, format!("{}_{col}", tok.to_ascii_lowercase()));
        return Ok(SelectItem::Agg { func, col, alias });
    }
    if let Some(op) = tokens.get(*pos + 1).and_then(|t| parse_arith_op(t))
        && let Some(rhs) = tokens.get(*pos + 2)
    {
        let rhs = rhs.clone();
        *pos += 3;
        let alias = maybe_alias(tokens, pos, format!("{tok}_{rhs}"));
        return Ok(SelectItem::Expr {
            lhs: tok,
            op,
            rhs,
            alias,
        });
    }
    *pos += 1;
    let alias = maybe_alias(tokens, pos, tok.clone());
    Ok(SelectItem::Col { name: tok, alias })
}

fn maybe_alias(tokens: &[String], pos: &mut usize, default: String) -> String {
    if matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("AS"))
        && let Some(alias) = tokens.get(*pos + 1)
    {
        *pos += 2;
        return alias.clone();
    }
    default
}

fn parse_agg(raw: &str) -> AppResult<SqlAgg> {
    match raw.to_ascii_uppercase().as_str() {
        "SUM" => Ok(SqlAgg::Sum),
        "AVG" | "AVERAGE" => Ok(SqlAgg::Avg),
        "MIN" => Ok(SqlAgg::Min),
        "MAX" => Ok(SqlAgg::Max),
        "COUNT" => Ok(SqlAgg::Count),
        "MEDIAN" => Ok(SqlAgg::Median),
        other => Err(AppError::InvalidInput(format!(
            "unknown SQL aggregate '{other}'"
        ))),
    }
}

pub(super) fn parse_where(tokens: &[String], pos: &mut usize) -> AppResult<Vec<WhereCond>> {
    let mut conds = Vec::new();
    let mut comb = Combinator::And;
    while let Some(tok) = tokens.get(*pos) {
        if is_clause_kw(tok) {
            break;
        }
        if tok.eq_ignore_ascii_case("AND") {
            comb = Combinator::And;
            *pos += 1;
            continue;
        }
        if tok.eq_ignore_ascii_case("OR") {
            comb = Combinator::Or;
            *pos += 1;
            continue;
        }
        let col = tok.clone();
        let op_tok = tokens
            .get(*pos + 1)
            .ok_or_else(|| AppError::InvalidInput("WHERE/HAVING missing operator".into()))?;
        let rhs = tokens
            .get(*pos + 2)
            .ok_or_else(|| AppError::InvalidInput("WHERE/HAVING missing value".into()))?
            .clone();
        let op = match op_tok.to_ascii_uppercase().as_str() {
            "=" => WhereOp::Eq,
            "!=" | "<>" => WhereOp::Neq,
            ">" => WhereOp::Gt,
            ">=" => WhereOp::Gte,
            "<" => WhereOp::Lt,
            "<=" => WhereOp::Lte,
            "LIKE" => WhereOp::Like,
            other => return Err(AppError::InvalidInput(format!("unknown op '{other}'"))),
        };
        conds.push(WhereCond { comb, col, op, rhs });
        *pos += 3;
    }
    Ok(conds)
}

fn parse_arith_op(tok: &str) -> Option<ArithOp> {
    match tok {
        "+" => Some(ArithOp::Add),
        "-" => Some(ArithOp::Sub),
        "*" => Some(ArithOp::Mul),
        "/" => Some(ArithOp::Div),
        _ => None,
    }
}

fn parse_window_spec(
    tokens: &[String],
    pos: &mut usize,
    fn_name: &str,
    arg_col: Option<String>,
) -> AppResult<WindowSpec> {
    let func = match fn_name.to_ascii_uppercase().as_str() {
        "ROW_NUMBER" => WinFunc::RowNumber,
        "RANK" => WinFunc::Rank,
        "LAG" => WinFunc::Lag,
        "LEAD" => WinFunc::Lead,
        "SUM" => WinFunc::RunSum,
        "AVG" | "AVERAGE" => WinFunc::RunAvg,
        other => {
            return Err(AppError::InvalidInput(format!(
                "unsupported window function '{other}'"
            )));
        }
    };
    *pos += 1; // skip OVER
    if tokens.get(*pos).map(String::as_str) != Some("(") {
        return Err(AppError::InvalidInput("OVER requires '('".into()));
    }
    *pos += 1;
    let mut partition_by = Vec::new();
    if is_pair(tokens, *pos, "PARTITION", "BY") {
        *pos += 2;
        while let Some(t) = tokens.get(*pos) {
            if t == ")" || is_pair(tokens, *pos, "ORDER", "BY") {
                break;
            }
            if t != "," {
                partition_by.push(t.clone());
            }
            *pos += 1;
        }
    }
    let order_by = parse_order_by(tokens, pos)?;
    if tokens.get(*pos).map(String::as_str) != Some(")") {
        return Err(AppError::InvalidInput("OVER clause missing ')'".into()));
    }
    *pos += 1;
    let alias = maybe_alias(tokens, pos, fn_name.to_ascii_lowercase());
    Ok(WindowSpec {
        func,
        col: arg_col,
        partition_by,
        order_by,
        alias,
    })
}
