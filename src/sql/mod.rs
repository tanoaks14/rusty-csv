//! Zero-dependency SQL query engine (`v1.2.0`) supporting `SELECT`, `DISTINCT`,
//! arithmetic expressions, window functions (`OVER`), `JOIN`, `WHERE`,
//! `GROUP BY`, `HAVING`, `ORDER BY`, and `LIMIT` directly over a [`Sheet`].

mod exec;
mod group;
mod join_sql;
mod lexer;
mod parse_ext;
mod window;

pub use exec::{query_sheet, query_sheet_in_dir};
use join_sql::parse_join_clause;
use lexer::tokenize;
use parse_ext::{is_clause_kw, is_pair, parse_limit, parse_order_by, parse_select, parse_where};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WinFunc {
    RowNumber,
    Rank,
    Lag,
    Lead,
    RunSum,
    RunAvg,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowSpec {
    pub(crate) func: WinFunc,
    pub(crate) col: Option<String>,
    pub(crate) partition_by: Vec<String>,
    pub(crate) order_by: Option<(String, bool)>,
    pub(crate) alias: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JoinSpec {
    pub(crate) path: String,
    pub(crate) left_col: String,
    pub(crate) right_col: String,
    pub(crate) is_left: bool,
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
    Expr {
        lhs: String,
        op: ArithOp,
        rhs: String,
        alias: String,
    },
    Window(WindowSpec),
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
    pub(crate) distinct: bool,
    pub(crate) select: Vec<SelectItem>,
    pub(crate) join: Option<JoinSpec>,
    pub(crate) filters: Vec<WhereCond>,
    pub(crate) group_by: Vec<String>,
    pub(crate) having: Vec<WhereCond>,
    pub(crate) order_by: Option<(String, bool)>,
    pub(crate) limit: Option<usize>,
}

/// Parse a SQL query string into a [`SqlQuery`].
pub(crate) fn parse_sql(src: &str) -> AppResult<SqlQuery> {
    let tokens = tokenize(src.trim().trim_end_matches(';'))?;
    if tokens.is_empty() || !tokens[0].eq_ignore_ascii_case("SELECT") {
        return Err(AppError::InvalidInput("SQL must start with SELECT".into()));
    }
    let mut pos = 1;
    let distinct = if matches!(tokens.get(pos), Some(t) if t.eq_ignore_ascii_case("DISTINCT")) {
        pos += 1;
        true
    } else {
        false
    };
    let select = parse_select(&tokens, &mut pos)?;
    if matches!(tokens.get(pos), Some(t) if t.eq_ignore_ascii_case("FROM")) {
        pos += 2;
    }
    let join = parse_join_clause(&tokens, &mut pos)?;
    let filters = if matches!(tokens.get(pos), Some(t) if t.eq_ignore_ascii_case("WHERE")) {
        pos += 1;
        parse_where(&tokens, &mut pos)?
    } else {
        Vec::new()
    };
    let group_by = if is_pair(&tokens, pos, "GROUP", "BY") {
        pos += 2;
        parse_col_list(&tokens, &mut pos)
    } else {
        Vec::new()
    };
    let having = if matches!(tokens.get(pos), Some(t) if t.eq_ignore_ascii_case("HAVING")) {
        pos += 1;
        parse_where(&tokens, &mut pos)?
    } else {
        Vec::new()
    };
    let order_by = parse_order_by(&tokens, &mut pos)?;
    let limit = parse_limit(&tokens, &mut pos)?;
    Ok(SqlQuery {
        distinct,
        select,
        join,
        filters,
        group_by,
        having,
        order_by,
        limit,
    })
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
