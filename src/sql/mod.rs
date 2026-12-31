//! Zero-dependency SQL query engine (`SELECT/WHERE/GROUP BY/ORDER BY/LIMIT`)
//! running directly over an in-memory [`crate::domain::sheet::Sheet`].

mod exec;
mod group;
mod lexer;

pub use exec::query_sheet;
use lexer::tokenize;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SqlAgg {
    Sum,
    Avg,
    Min,
    Max,
    Count,
    Median,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SelectItem {
    Star,
    Col {
        name: String,
        alias: String,
    },
    Agg {
        func: SqlAgg,
        col: String,
        alias: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WhereOp {
    Eq,
    Neq,
    Gt,
    Gte,
    Lt,
    Lte,
    Like,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Combinator {
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WhereCond {
    pub(crate) comb: Combinator,
    pub(crate) col: String,
    pub(crate) op: WhereOp,
    pub(crate) rhs: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SqlQuery {
    pub(crate) select: Vec<SelectItem>,
    pub(crate) filters: Vec<WhereCond>,
    pub(crate) group_by: Vec<String>,
    pub(crate) order_by: Option<(String, bool)>,
    pub(crate) limit: Option<usize>,
}

/// Parse a subset of SQL: `SELECT <items> [FROM <t>] [WHERE <c>] [GROUP BY <cols>] [ORDER BY <col> [ASC|DESC]] [LIMIT <n>]`.
pub(crate) fn parse_sql(src: &str) -> AppResult<SqlQuery> {
    let tokens = tokenize(src.trim().trim_end_matches(';'))?;
    if tokens.is_empty() || !tokens[0].eq_ignore_ascii_case("SELECT") {
        return Err(AppError::InvalidInput("SQL must start with SELECT".into()));
    }
    let mut pos = 1;
    let select = parse_select(&tokens, &mut pos)?;
    if matches!(tokens.get(pos), Some(t) if t.eq_ignore_ascii_case("FROM")) {
        pos += 2; // skip FROM <table>
    }
    let mut filters = Vec::new();
    if matches!(tokens.get(pos), Some(t) if t.eq_ignore_ascii_case("WHERE")) {
        pos += 1;
        filters = parse_where(&tokens, &mut pos)?;
    }
    let mut group_by = Vec::new();
    if is_pair(&tokens, pos, "GROUP", "BY") {
        pos += 2;
        group_by = parse_col_list(&tokens, &mut pos);
    }
    let order_by = parse_order_by(&tokens, &mut pos)?;
    let limit = parse_limit(&tokens, &mut pos)?;
    Ok(SqlQuery {
        select,
        filters,
        group_by,
        order_by,
        limit,
    })
}

fn parse_order_by(tokens: &[String], pos: &mut usize) -> AppResult<Option<(String, bool)>> {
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

fn parse_limit(tokens: &[String], pos: &mut usize) -> AppResult<Option<usize>> {
    if !matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("LIMIT")) {
        return Ok(None);
    }
    *pos += 1;
    let raw = tokens
        .get(*pos)
        .ok_or_else(|| AppError::InvalidInput("LIMIT missing number".into()))?;
    let n = raw
        .parse::<usize>()
        .map_err(|_| AppError::InvalidInput(format!("invalid LIMIT '{raw}'")))?;
    Ok(Some(n))
}

fn is_clause_kw(tok: &str) -> bool {
    matches!(
        tok.to_ascii_uppercase().as_str(),
        "FROM" | "WHERE" | "GROUP" | "ORDER" | "LIMIT"
    )
}

fn is_pair(tokens: &[String], pos: usize, a: &str, b: &str) -> bool {
    tokens.get(pos).is_some_and(|t| t.eq_ignore_ascii_case(a))
        && tokens
            .get(pos + 1)
            .is_some_and(|t| t.eq_ignore_ascii_case(b))
}

fn parse_select(tokens: &[String], pos: &mut usize) -> AppResult<Vec<SelectItem>> {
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
        if tokens.get(*pos + 1).map(String::as_str) == Some("(") {
            let func = parse_agg(tok)?;
            let col = tokens
                .get(*pos + 2)
                .ok_or_else(|| AppError::InvalidInput(format!("{tok}( missing column")))?
                .clone();
            if tokens.get(*pos + 3).map(String::as_str) != Some(")") {
                return Err(AppError::InvalidInput(format!("{tok}( missing ')'")));
            }
            *pos += 4;
            let default_alias = format!("{}_{col}", tok.to_ascii_lowercase());
            let alias = maybe_alias(tokens, pos, default_alias);
            items.push(SelectItem::Agg { func, col, alias });
        } else {
            let name = tok.clone();
            *pos += 1;
            let alias = maybe_alias(tokens, pos, name.clone());
            items.push(SelectItem::Col { name, alias });
        }
    }
    if items.is_empty() {
        return Err(AppError::InvalidInput(
            "SELECT requires at least one column".into(),
        ));
    }
    Ok(items)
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

fn parse_where(tokens: &[String], pos: &mut usize) -> AppResult<Vec<WhereCond>> {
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
            .ok_or_else(|| AppError::InvalidInput("WHERE missing operator".into()))?;
        let rhs = tokens
            .get(*pos + 2)
            .ok_or_else(|| AppError::InvalidInput("WHERE missing value".into()))?
            .clone();
        let op = match op_tok.to_ascii_uppercase().as_str() {
            "=" => WhereOp::Eq,
            "!=" | "<>" => WhereOp::Neq,
            ">" => WhereOp::Gt,
            ">=" => WhereOp::Gte,
            "<" => WhereOp::Lt,
            "<=" => WhereOp::Lte,
            "LIKE" => WhereOp::Like,
            other => {
                return Err(AppError::InvalidInput(format!(
                    "unknown WHERE op '{other}'"
                )));
            }
        };
        conds.push(WhereCond { comb, col, op, rhs });
        *pos += 3;
    }
    Ok(conds)
}

fn parse_col_list(tokens: &[String], pos: &mut usize) -> Vec<String> {
    let mut cols = Vec::new();
    while let Some(tok) = tokens.get(*pos) {
        if is_clause_kw(tok) {
            break;
        }
        if tok != "," {
            cols.push(tok.clone());
        }
        *pos += 1;
    }
    cols
}
