//! Dynamic-array spill overlay computation (`UNIQUE`, `SORT`, `FILTER`).
//!
//! Computes where array results spill vertically downward without mutating
//! source cells; reports `#SPILL!` when a target cell is already occupied.

use std::collections::HashMap;

use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};

/// Result of resolving all dynamic-array spill anchors in a sheet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpillMap {
    /// Overlay values keyed by 0-based `(col, row)`.
    pub cells: HashMap<(usize, usize), Value>,
    /// Anchor cells blocked by non-empty cells below them.
    pub blocked: Vec<(usize, usize)>,
}

/// Compute vertical spill overlays for every cell whose evaluated value is a
/// [`Value::Array`].
pub fn compute_spills(sheet: &Sheet, eval_cache: &[Vec<Value>]) -> SpillMap {
    let mut out = SpillMap::default();
    for (row_idx, row) in eval_cache.iter().enumerate() {
        for (col_idx, val) in row.iter().enumerate() {
            let Value::Array(items) = val else {
                continue;
            };
            if items.is_empty() {
                out.cells
                    .insert((col_idx, row_idx), Value::Text(String::new()));
                continue;
            }
            let mut blocked = false;
            for offset in 1..items.len() {
                let target = (col_idx, row_idx + offset);
                let occupied_by_user =
                    !matches!(sheet.get(target.0, target.1), None | Some(CellEntry::Empty));
                if occupied_by_user || out.cells.contains_key(&target) {
                    blocked = true;
                    break;
                }
            }
            if blocked {
                out.blocked.push((col_idx, row_idx));
                out.cells
                    .insert((col_idx, row_idx), Value::Text("#SPILL!".to_owned()));
            } else {
                for (offset, item) in items.iter().enumerate() {
                    out.cells.insert((col_idx, row_idx + offset), item.clone());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::compute_spills;
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;

    #[test]
    fn spills_downward_and_detects_collision() -> AppResult<()> {
        let mut s = Sheet::new(vec!["src".to_owned(), "out".to_owned()], vec![]);
        s.set_input("A1", "apple")?;
        s.set_input("A2", "banana")?;
        s.set_input("B1", "=UNIQUE(A1:A2)")?;
        let cache = eval_sheet_all(&s);
        let spills = compute_spills(&s, &cache);
        assert_eq!(spills.blocked, Vec::<(usize, usize)>::new());
        assert_eq!(
            spills.cells.get(&(1, 0)),
            Some(&Value::Text("apple".to_owned()))
        );
        assert_eq!(
            spills.cells.get(&(1, 1)),
            Some(&Value::Text("banana".to_owned()))
        );

        // Block row 2 -> `#SPILL!`
        s.set_input("B2", "blocker")?;
        let cache2 = eval_sheet_all(&s);
        let spills2 = compute_spills(&s, &cache2);
        assert_eq!(spills2.blocked, vec![(1, 0)]);
        assert_eq!(
            spills2.cells.get(&(1, 0)),
            Some(&Value::Text("#SPILL!".to_owned()))
        );
        Ok(())
    }
}
