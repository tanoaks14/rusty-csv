//! Safe multi-file `INNER`/`LEFT JOIN` loader for SQL v2.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::{SheetResolver, format_value};
use crate::ops::load_sheet;
use crate::sql::JoinSpec;
use crate::sql::exec::{read_val, resolve_col};

fn resolve_join_path(raw: &str, base_dir: Option<&Path>) -> AppResult<PathBuf> {
    let candidate = Path::new(raw);
    let Some(base) = base_dir else {
        return Ok(candidate.to_path_buf());
    };
    if candidate.is_absolute()
        || candidate
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(AppError::InvalidInput(format!(
            "JOIN path '{raw}' rejected (must stay inside base directory)"
        )));
    }
    let joined = base.join(candidate);
    let canon_base = base
        .canonicalize()
        .map_err(|e| AppError::InvalidInput(format!("invalid base dir: {e}")))?;
    let canon_target = joined
        .canonicalize()
        .map_err(|e| AppError::InvalidInput(format!("JOIN file '{raw}': {e}")))?;
    if !canon_target.starts_with(&canon_base) {
        return Err(AppError::InvalidInput(format!(
            "JOIN path '{raw}' escapes base directory"
        )));
    }
    Ok(canon_target)
}

/// Hash-join `left` with the external table specified by `spec`.
pub(super) fn apply_sql_join(
    left: &Sheet,
    spec: &JoinSpec,
    base_dir: Option<&Path>,
) -> AppResult<Sheet> {
    let right_path = resolve_join_path(&spec.path, base_dir)?;
    let right = load_sheet(&right_path)?;
    let l_key_idx = resolve_col(left, &spec.left_col)?;
    let r_key_idx = resolve_col(&right, &spec.right_col)?;

    let mut headers = left.headers().to_vec();
    for h in right.headers() {
        if headers.iter().any(|eh| eh.eq_ignore_ascii_case(h)) {
            headers.push(format!("{h}_r"));
        } else {
            headers.push(h.clone());
        }
    }

    let r_res = SheetResolver::new(&right);
    let mut r_map: HashMap<String, Vec<usize>> = HashMap::new();
    for r in 0..right.nrows() {
        let key = read_val(&right, &r_res, r_key_idx, r)
            .map_or_else(String::new, |v| format_value(&v).trim().to_lowercase());
        r_map.entry(key).or_default().push(r);
    }

    let l_res = SheetResolver::new(left);
    let r_ncols = right.ncols();
    let mut out_rows = Vec::new();
    for lr in 0..left.nrows() {
        let key = read_val(left, &l_res, l_key_idx, lr)
            .map_or_else(String::new, |v| format_value(&v).trim().to_lowercase());
        let l_cells = &left.rows()[lr];
        if let Some(matches) = r_map.get(&key) {
            for &rr in matches {
                let mut row = Vec::with_capacity(l_cells.len() + r_ncols);
                row.extend_from_slice(l_cells);
                row.extend_from_slice(&right.rows()[rr]);
                out_rows.push(row);
            }
        } else if spec.is_left {
            let mut row = Vec::with_capacity(l_cells.len() + r_ncols);
            row.extend_from_slice(l_cells);
            row.resize(l_cells.len() + r_ncols, CellEntry::Empty);
            out_rows.push(row);
        }
    }
    Ok(Sheet::new(headers, out_rows))
}

pub(super) fn parse_join_clause(tokens: &[String], pos: &mut usize) -> AppResult<Option<JoinSpec>> {
    let is_left = if matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("LEFT")) {
        *pos += 1;
        true
    } else if matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("INNER")) {
        *pos += 1;
        false
    } else if matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("JOIN")) {
        false
    } else {
        return Ok(None);
    };
    if !matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("JOIN")) {
        return Err(AppError::InvalidInput("expected JOIN keyword".into()));
    }
    *pos += 1;
    let path = tokens
        .get(*pos)
        .ok_or_else(|| AppError::InvalidInput("JOIN missing file path".into()))?
        .clone();
    *pos += 1;
    if !matches!(tokens.get(*pos), Some(t) if t.eq_ignore_ascii_case("ON")) {
        return Err(AppError::InvalidInput("JOIN requires ON <l> = <r>".into()));
    }
    *pos += 1;
    let left_col = tokens
        .get(*pos)
        .ok_or_else(|| AppError::InvalidInput("JOIN ON missing left column".into()))?
        .clone();
    if tokens.get(*pos + 1).map(String::as_str) != Some("=") {
        return Err(AppError::InvalidInput("JOIN ON requires '='".into()));
    }
    let right_col = tokens
        .get(*pos + 2)
        .ok_or_else(|| AppError::InvalidInput("JOIN ON missing right column".into()))?
        .clone();
    *pos += 3;
    Ok(Some(JoinSpec {
        path,
        left_col,
        right_col,
        is_left,
    }))
}
