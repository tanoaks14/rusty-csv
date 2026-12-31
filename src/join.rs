//! Fast columnar hash join (`inner`, `left`, `outer`) across two [`Table`]s.

use std::collections::{HashMap, HashSet};

use crate::domain::address::col_to_index;
use crate::domain::cell::ColumnType;
use crate::domain::schema::{ColumnDef, Schema};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};

/// Join semantics for [`hash_join`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinKind {
    Inner,
    Left,
    Outer,
}

impl JoinKind {
    pub fn parse(text: &str) -> AppResult<Self> {
        match text.to_ascii_lowercase().as_str() {
            "inner" => Ok(Self::Inner),
            "left" => Ok(Self::Left),
            "outer" | "full" => Ok(Self::Outer),
            other => Err(AppError::InvalidInput(format!(
                "unknown join kind '{other}' (use inner, left, outer)"
            ))),
        }
    }
}

/// Join `left` and `right` on `key_col` using a hash index over `right`.
/// Output columns are returned as strings inside a rectangular `Table`.
pub fn hash_join(left: &Table, right: &Table, key_col: &str, kind: JoinKind) -> AppResult<Table> {
    let l_key = find_col(left, key_col)?;
    let r_key = find_col(right, key_col)?;
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for r in 0..right.nrows() {
        index
            .entry(cell_str(&right.columns()[r_key], r))
            .or_default()
            .push(r);
    }

    let l_cols = left.schema().columns();
    let r_cols = right.schema().columns();
    let mut defs = Vec::with_capacity(l_cols.len() + r_cols.len().saturating_sub(1));
    for c in l_cols {
        defs.push(ColumnDef {
            name: c.name.clone(),
            kind: ColumnType::Text,
        });
    }
    let r_keep: Vec<usize> = (0..r_cols.len()).filter(|&i| i != r_key).collect();
    for &i in &r_keep {
        defs.push(ColumnDef {
            name: format!("right_{}", r_cols[i].name),
            kind: ColumnType::Text,
        });
    }

    let mut out_cols: Vec<Vec<String>> = vec![Vec::new(); defs.len()];
    let mut matched_right: HashSet<usize> = HashSet::new();
    for lr in 0..left.nrows() {
        let key = cell_str(&left.columns()[l_key], lr);
        if let Some(matches) = index.get(&key) {
            for &rr in matches {
                matched_right.insert(rr);
                push_pair(&mut out_cols, left, lr, Some((right, rr)), &r_keep);
            }
        } else if matches!(kind, JoinKind::Left | JoinKind::Outer) {
            push_pair(&mut out_cols, left, lr, None, &r_keep);
        }
    }
    if kind == JoinKind::Outer {
        push_unmatched_right(
            &mut out_cols,
            (left, right),
            (l_key, r_key),
            &r_keep,
            &matched_right,
        );
    }

    let data = out_cols.into_iter().map(ColumnData::Text).collect();
    Table::new(Schema::new(defs)?, data)
}

fn push_unmatched_right(
    out_cols: &mut [Vec<String>],
    tables: (&Table, &Table),
    keys: (usize, usize),
    r_keep: &[usize],
    matched: &HashSet<usize>,
) {
    let (left, right) = tables;
    let (l_key, r_key) = keys;
    let l_len = left.columns().len();
    for rr in 0..right.nrows() {
        if matched.contains(&rr) {
            continue;
        }
        for (ci, dst) in out_cols.iter_mut().enumerate().take(l_len) {
            dst.push(if ci == l_key {
                cell_str(&right.columns()[r_key], rr)
            } else {
                String::new()
            });
        }
        for (off, &ri) in r_keep.iter().enumerate() {
            out_cols[l_len + off].push(cell_str(&right.columns()[ri], rr));
        }
    }
}

fn push_pair(
    out_cols: &mut [Vec<String>],
    left: &Table,
    lr: usize,
    right: Option<(&Table, usize)>,
    r_keep: &[usize],
) {
    let l_len = left.columns().len();
    for (ci, col) in left.columns().iter().enumerate() {
        out_cols[ci].push(cell_str(col, lr));
    }
    for (off, &ri) in r_keep.iter().enumerate() {
        let val = right.map_or_else(String::new, |(rt, rr)| cell_str(&rt.columns()[ri], rr));
        out_cols[l_len + off].push(val);
    }
}

fn cell_str(col: &ColumnData, row: usize) -> String {
    match col {
        ColumnData::Text(v) => v[row].clone(),
        ColumnData::Int(v) => v[row].to_string(),
        ColumnData::Float(v) => v[row].to_string(),
        ColumnData::Bool(v) => if v[row] { "true" } else { "false" }.to_owned(),
        ColumnData::Date(v) => v[row].to_string(),
    }
}

fn find_col(table: &Table, selector: &str) -> AppResult<usize> {
    let cols = table.schema().columns();
    cols.iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
        .or_else(|| col_to_index(selector).filter(|&i| i < cols.len()))
        .ok_or_else(|| AppError::InvalidInput(format!("unknown column '{selector}'")))
}

#[cfg(test)]
mod tests {
    use super::{JoinKind, hash_join};
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;

    #[test]
    fn hash_join_supports_inner_left_and_outer() -> AppResult<()> {
        let ls = Schema::new(vec![
            ColumnDef {
                name: "id".into(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "name".into(),
                kind: ColumnType::Text,
            },
        ])?;
        let rs = Schema::new(vec![
            ColumnDef {
                name: "id".into(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "city".into(),
                kind: ColumnType::Text,
            },
        ])?;
        let left = Table::new(
            ls,
            vec![
                ColumnData::Int(vec![1, 2]),
                ColumnData::Text(vec!["A".into(), "B".into()]),
            ],
        )?;
        let right = Table::new(
            rs,
            vec![
                ColumnData::Int(vec![2, 3]),
                ColumnData::Text(vec!["NYC".into(), "LA".into()]),
            ],
        )?;
        assert_eq!(hash_join(&left, &right, "id", JoinKind::Inner)?.nrows(), 1);
        assert_eq!(hash_join(&left, &right, "id", JoinKind::Left)?.nrows(), 2);
        assert_eq!(hash_join(&left, &right, "id", JoinKind::Outer)?.nrows(), 3);
        Ok(())
    }
}
