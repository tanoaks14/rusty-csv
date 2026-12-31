//! Fuzzy string matching (`jaro_winkler`, `levenshtein_ratio`), smart
//! deduplication, fuzzy join, and side-by-side diff sheet conversion.

use std::collections::HashMap;
use std::fmt::Write as _;

use crate::diff::diff_sheets;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};
use crate::formula::format_value;

pub use crate::fuzzy_sim::{jaro_winkler, levenshtein_ratio};

/// Single duplicate pair identified by [`fuzzy_dedup_sheet`].
#[derive(Debug, Clone, PartialEq)]
pub struct FuzzyDupGroup {
    pub canonical_row: usize,
    pub dup_row: usize,
    pub canonical: String,
    pub duplicate: String,
    pub score: f64,
}

/// Parameters for [`fuzzy_join_sheets`].
#[derive(Debug, Clone, Copy)]
pub struct FuzzyJoinOpts<'a> {
    pub left_col: &'a str,
    pub right_col: &'a str,
    pub threshold: f64,
}

/// Deduplicate `sheet` using exact-normalized hashing plus first-char/length-bucketed
/// Jaro-Winkler matching on `col`.
pub fn fuzzy_dedup_sheet(
    sheet: &Sheet,
    col: &str,
    threshold: f64,
) -> AppResult<(Sheet, Vec<FuzzyDupGroup>)> {
    validate_threshold(threshold)?;
    let col_idx = sheet.find_column(col)?;
    let mut exact: HashMap<String, (usize, String)> = HashMap::new();
    let mut buckets: HashMap<(char, usize), Vec<(usize, String)>> = HashMap::new();
    let mut kept_rows: Vec<Vec<CellEntry>> = Vec::with_capacity(sheet.nrows());
    let mut dups = Vec::new();

    for (r_idx, row) in sheet.rows().iter().enumerate() {
        let raw = entry_text(row.get(col_idx));
        let norm = raw.trim().to_lowercase();
        if norm.is_empty() {
            kept_rows.push(row.clone());
            continue;
        }
        if let Some(&(canon_row, ref canon_val)) = exact.get(&norm) {
            dups.push(FuzzyDupGroup {
                canonical_row: canon_row,
                dup_row: r_idx,
                canonical: canon_val.clone(),
                duplicate: raw,
                score: 1.0,
            });
            continue;
        }
        if let Some((canon_row, canon_val, score)) = find_bucket_match(&buckets, &norm, threshold) {
            dups.push(FuzzyDupGroup {
                canonical_row: canon_row,
                dup_row: r_idx,
                canonical: canon_val.clone(),
                duplicate: raw,
                score,
            });
            exact.insert(norm, (canon_row, canon_val));
            continue;
        }
        let first = norm.chars().next().unwrap_or(' ');
        let len_b = norm.chars().count() / 3;
        buckets
            .entry((first, len_b))
            .or_default()
            .push((r_idx, raw.clone()));
        exact.insert(norm, (r_idx, raw));
        kept_rows.push(row.clone());
    }
    Ok((Sheet::new(sheet.headers().to_vec(), kept_rows), dups))
}

/// Left fuzzy join `left` against `right` on `opts.left_col` / `opts.right_col`.
pub fn fuzzy_join_sheets(
    left: &Sheet,
    right: &Sheet,
    opts: &FuzzyJoinOpts<'_>,
) -> AppResult<Sheet> {
    validate_threshold(opts.threshold)?;
    let l_idx = left.find_column(opts.left_col)?;
    let r_idx = right.find_column(opts.right_col)?;
    let mut exact: HashMap<String, usize> = HashMap::new();
    let mut buckets: HashMap<(char, usize), Vec<(usize, String)>> = HashMap::new();
    for (ri, row) in right.rows().iter().enumerate() {
        let norm = entry_text(row.get(r_idx)).trim().to_lowercase();
        if norm.is_empty() || exact.contains_key(&norm) {
            continue;
        }
        let first = norm.chars().next().unwrap_or(' ');
        buckets
            .entry((first, norm.chars().count() / 3))
            .or_default()
            .push((ri, norm.clone()));
        exact.insert(norm, ri);
    }
    let mut headers = left.headers().to_vec();
    for h in right.headers() {
        headers.push(format!("right_{h}"));
    }
    headers.push("_fuzzy_score".to_owned());
    let mut out_rows = Vec::with_capacity(left.nrows());
    for l_row in left.rows() {
        let norm = entry_text(l_row.get(l_idx)).trim().to_lowercase();
        let matched = exact.get(&norm).map(|&ri| (ri, 1.0)).or_else(|| {
            find_bucket_match(&buckets, &norm, opts.threshold).map(|(ri, _, s)| (ri, s))
        });
        let mut combined = Vec::with_capacity(headers.len());
        combined.extend(l_row.iter().cloned());
        if let Some((ri, score)) = matched {
            combined.extend(right.rows()[ri].iter().cloned());
            combined.push(CellEntry::Value(Value::Number(score)));
        } else {
            combined.extend(std::iter::repeat_n(CellEntry::Empty, right.ncols()));
            combined.push(CellEntry::Empty);
        }
        out_rows.push(combined);
    }
    Ok(Sheet::new(headers, out_rows))
}

/// Convert the cell diff between `old` and `new` into an inspectable [`Sheet`].
pub fn diff_to_sheet(old: &Sheet, new: &Sheet) -> Sheet {
    let diff = diff_sheets(old, new);
    let mut rows = Vec::with_capacity(diff.cell_diffs.len());
    for d in diff.cell_diffs {
        let kind = match (d.before.is_empty(), d.after.is_empty()) {
            (true, false) => "added",
            (false, true) => "removed",
            _ => "modified",
        };
        rows.push(vec![
            CellEntry::Value(Value::Text(d.cell_ref)),
            CellEntry::Value(Value::Text(d.before)),
            CellEntry::Value(Value::Text(d.after)),
            CellEntry::Value(Value::Text(kind.to_owned())),
        ]);
    }
    Sheet::new(
        vec![
            "cell".to_owned(),
            "before".to_owned(),
            "after".to_owned(),
            "change".to_owned(),
        ],
        rows,
    )
}

/// Format a concise text summary of fuzzy deduplication groups.
pub fn format_fuzzy_dedup_report(col: &str, kept: usize, dups: &[FuzzyDupGroup]) -> String {
    let mut out = format!(
        "Fuzzy Dedup ({col}): kept={kept} duplicates_removed={}\n",
        dups.len()
    );
    for g in dups.iter().take(25) {
        let _ = writeln!(
            out,
            "  row {} '{}' -> row {} '{}' (score={:.3})",
            g.dup_row + 1,
            g.duplicate,
            g.canonical_row + 1,
            g.canonical,
            g.score
        );
    }
    if dups.len() > 25 {
        let _ = writeln!(out, "  ... ({} more duplicate(s))", dups.len() - 25);
    }
    out
}

fn find_bucket_match(
    buckets: &HashMap<(char, usize), Vec<(usize, String)>>,
    norm: &str,
    threshold: f64,
) -> Option<(usize, String, f64)> {
    let first = norm.chars().next()?;
    let len_b = norm.chars().count() / 3;
    let mut best: Option<(usize, String, f64)> = None;
    for b in len_b.saturating_sub(1)..=len_b.saturating_add(1) {
        let Some(entries) = buckets.get(&(first, b)) else {
            continue;
        };
        for (row_idx, cand) in entries {
            let s = jaro_winkler(norm, cand);
            if s >= threshold && best.as_ref().is_none_or(|(_, _, prev)| s > *prev) {
                best = Some((*row_idx, cand.clone(), s));
            }
        }
    }
    best
}

fn validate_threshold(threshold: f64) -> AppResult<()> {
    if !threshold.is_finite() || threshold <= 0.0 || threshold > 1.0 {
        return Err(AppError::InvalidInput(
            "threshold must be a finite number in (0.0, 1.0]".to_owned(),
        ));
    }
    Ok(())
}

fn entry_text(entry: Option<&CellEntry>) -> String {
    match entry {
        Some(CellEntry::Value(v)) => format_value(v),
        Some(CellEntry::Formula(f)) => format!("={f}"),
        Some(CellEntry::Empty) | None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FuzzyJoinOpts, diff_to_sheet, fuzzy_dedup_sheet, fuzzy_join_sheets, jaro_winkler,
        levenshtein_ratio,
    };
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn similarity_metrics_handle_typos_and_bounds() {
        assert!((jaro_winkler("Acme Corp", "acme corp") - 1.0).abs() < 1e-9);
        assert!(jaro_winkler("Microsoft", "Microsfot") > 0.92);
        assert!(jaro_winkler("", "abc").abs() < 1e-9);
        assert!((levenshtein_ratio("kitten", "sitting") - (1.0 - 3.0 / 7.0)).abs() < 1e-9);
    }

    #[test]
    fn dedup_join_and_diff_sheet_work() -> AppResult<()> {
        let mut s = Sheet::new(vec!["name".into(), "val".into()], vec![]);
        for (i, (n, v)) in [
            ("Microsoft", "10"),
            ("Microsfot", "20"),
            ("Apple Inc", "30"),
        ]
        .iter()
        .enumerate()
        {
            s.set_input(&format!("A{}", i + 1), n)?;
            s.set_input(&format!("B{}", i + 1), v)?;
        }
        let (deduped, dups) = fuzzy_dedup_sheet(&s, "name", 0.85)?;
        assert_eq!(deduped.nrows(), 2);
        assert_eq!(dups.len(), 1);

        let mut r = Sheet::new(vec!["company".into(), "tier".into()], vec![]);
        r.set_input("A1", "Microsof")?;
        r.set_input("B1", "gold")?;
        let joined = fuzzy_join_sheets(
            &deduped,
            &r,
            &FuzzyJoinOpts {
                left_col: "name",
                right_col: "company",
                threshold: 0.82,
            },
        )?;
        assert_eq!(joined.nrows(), 2);
        assert_eq!(
            joined.headers().last().map(String::as_str),
            Some("_fuzzy_score")
        );

        let mut changed = deduped.clone();
        changed.set_input("B1", "99")?;
        let diff_tab = diff_to_sheet(&deduped, &changed);
        assert_eq!(diff_tab.nrows(), 1);
        assert_eq!(diff_tab.headers(), &["cell", "before", "after", "change"]);
        Ok(())
    }
}
