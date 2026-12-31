//! Dependency DAG and incremental topological recalculation for [`Sheet`].
//!
//! Tracks precedents (`cell -> inputs`) and dependents (`input -> formulas`),
//! allowing edits to recalculate only the affected subgraph in topological order.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::domain::address::col_to_index;
use crate::domain::formula::{CellRef, Expr, Value};
use crate::domain::sheet::{CellEntry, Sheet};
use crate::formula::{SheetResolver, lexer, parser};

/// Zero-based `(col, row)` coordinate inside a [`Sheet`].
pub type Coord = (usize, usize);

/// Cap on cells expanded per range when building the dependency graph.
const MAX_RANGE_EXPAND: usize = 100_000;

/// Bidirectional formula dependency graph over a [`Sheet`].
#[derive(Debug, Default, Clone)]
pub struct DepGraph {
    precedents: HashMap<Coord, Vec<Coord>>,
    dependents: HashMap<Coord, Vec<Coord>>,
}

impl DepGraph {
    /// Build the dependency graph for every formula cell currently in `sheet`.
    pub fn from_sheet(sheet: &Sheet) -> Self {
        let mut graph = Self::default();
        for (row, cells) in sheet.rows().iter().enumerate() {
            for (col, entry) in cells.iter().enumerate() {
                if let CellEntry::Formula(src) = entry {
                    let preds = extract_precedents(src);
                    graph.set_precedents((col, row), preds);
                }
            }
        }
        graph
    }

    /// Replace the precedent list for `cell`, keeping reverse edges consistent.
    pub fn set_precedents(&mut self, cell: Coord, preds: Vec<Coord>) {
        if let Some(old) = self.precedents.remove(&cell) {
            for p in old {
                if let Some(deps) = self.dependents.get_mut(&p) {
                    deps.retain(|&d| d != cell);
                }
            }
        }
        for &p in &preds {
            self.dependents.entry(p).or_default().push(cell);
        }
        if !preds.is_empty() {
            self.precedents.insert(cell, preds);
        }
    }

    /// Direct precedent cells read by `cell`.
    pub fn precedents_of(&self, cell: Coord) -> &[Coord] {
        self.precedents.get(&cell).map_or(&[], Vec::as_slice)
    }

    /// Direct dependent formula cells that read `cell`.
    pub fn dependents_of(&self, cell: Coord) -> &[Coord] {
        self.dependents.get(&cell).map_or(&[], Vec::as_slice)
    }

    /// Returns `true` when the sheet currently has no formula dependencies.
    pub fn is_empty(&self) -> bool {
        self.precedents.is_empty() && self.dependents.is_empty()
    }

    /// Compute the topological order of `roots` and all transitive dependents.
    ///
    /// Cells participating in a cycle are appended after acyclic nodes so the
    /// cycle-safe [`SheetResolver`] turns them into `#REF!`.
    pub fn affected_order(&self, roots: &[Coord]) -> Vec<Coord> {
        let mut affected = HashSet::new();
        let mut queue = VecDeque::new();
        for &root in roots {
            if affected.insert(root) {
                queue.push_back(root);
            }
        }
        while let Some(node) = queue.pop_front() {
            for &dep in self.dependents_of(node) {
                if affected.insert(dep) {
                    queue.push_back(dep);
                }
            }
        }
        topo_sort(&affected, &self.precedents, &self.dependents)
    }

    /// Incrementally recalculate only `changed` cells and their dependents in
    /// `cache`, returning the number of cells updated.
    pub fn recalc_dirty(
        &self,
        sheet: &Sheet,
        cache: &mut [Vec<Value>],
        changed: &[Coord],
    ) -> usize {
        let order = self.affected_order(changed);
        let resolver = SheetResolver::new(sheet);
        let mut updated = 0;
        for (col, row) in order {
            if let Some(slot) = cache.get_mut(row).and_then(|r| r.get_mut(col)) {
                *slot = resolver
                    .eval_coords(col, row)
                    .unwrap_or_else(|| Value::Text(String::new()));
                updated += 1;
            }
        }
        updated
    }
}

/// Extract all `(col, row)` coordinates referenced by formula source `src`.
pub fn extract_precedents(src: &str) -> Vec<Coord> {
    let trimmed = src.trim().strip_prefix('=').unwrap_or(src.trim());
    let Ok(tokens) = lexer::lex(trimmed) else {
        return Vec::new();
    };
    let Ok(expr) = parser::parse(&tokens) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect_expr_refs(&expr, &mut out);
    out.sort_unstable();
    out.dedup();
    out
}

fn collect_expr_refs(expr: &Expr, out: &mut Vec<Coord>) {
    match expr {
        Expr::Cell(r) => {
            if let Some(coord) = ref_to_coord(r) {
                out.push(coord);
            }
        }
        Expr::Range { start, end } => collect_range_refs(start, end, out),
        Expr::Negate(inner) => collect_expr_refs(inner, out),
        Expr::Binary { lhs, rhs, .. } | Expr::Compare { lhs, rhs, .. } => {
            collect_expr_refs(lhs, out);
            collect_expr_refs(rhs, out);
        }
        Expr::Call { args, .. } => {
            for arg in args {
                collect_expr_refs(arg, out);
            }
        }
        Expr::Number(_) | Expr::Bool(_) | Expr::Text(_) => {}
    }
}

fn collect_range_refs(start: &CellRef, end: &CellRef, out: &mut Vec<Coord>) {
    let (Some(a), Some(b)) = (ref_to_coord(start), ref_to_coord(end)) else {
        return;
    };
    let (c_lo, c_hi) = (a.0.min(b.0), a.0.max(b.0));
    let (r_lo, r_hi) = (a.1.min(b.1), a.1.max(b.1));
    let mut count = 0usize;
    for col in c_lo..=c_hi {
        for row in r_lo..=r_hi {
            if count >= MAX_RANGE_EXPAND {
                return;
            }
            out.push((col, row));
            count += 1;
        }
    }
}

fn ref_to_coord(reference: &CellRef) -> Option<Coord> {
    let col = col_to_index(&reference.column)?;
    let row = usize::try_from(reference.row.checked_sub(1)?).ok()?;
    Some((col, row))
}

fn topo_sort(
    affected: &HashSet<Coord>,
    precedents: &HashMap<Coord, Vec<Coord>>,
    dependents: &HashMap<Coord, Vec<Coord>>,
) -> Vec<Coord> {
    let mut indegree: HashMap<Coord, usize> = HashMap::with_capacity(affected.len());
    for &node in affected {
        let deg = precedents
            .get(&node)
            .map_or(0, |ps| ps.iter().filter(|p| affected.contains(p)).count());
        indegree.insert(node, deg);
    }
    let mut ready: VecDeque<Coord> = indegree
        .iter()
        .filter_map(|(&node, &deg)| if deg == 0 { Some(node) } else { None })
        .collect();
    let mut order = Vec::with_capacity(affected.len());
    while let Some(node) = ready.pop_front() {
        order.push(node);
        if let Some(deps) = dependents.get(&node) {
            for &dep in deps {
                if let Some(deg) = indegree.get_mut(&dep) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.push_back(dep);
                    }
                }
            }
        }
    }
    // Append any cyclic nodes so callers still refresh them to `#REF!`.
    for &node in affected {
        if !order.contains(&node) {
            order.push(node);
        }
    }
    order
}

#[cfg(test)]
mod tests {
    use super::{DepGraph, extract_precedents};
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;

    #[test]
    fn extracts_cell_and_range_precedents() {
        let preds = extract_precedents("=SUM(A1:A3) + C2");
        assert_eq!(preds, vec![(0, 0), (0, 1), (0, 2), (2, 1)]);
    }

    #[test]
    fn incremental_recalc_updates_only_affected_subgraph() -> AppResult<()> {
        let mut sheet = Sheet::new(
            vec![
                "A".to_owned(),
                "B".to_owned(),
                "C".to_owned(),
                "D".to_owned(),
            ],
            vec![],
        );
        sheet.set_input("A1", "10")?;
        sheet.set_input("B1", "=A1 * 2")?;
        sheet.set_input("C1", "=B1 + 5")?;
        sheet.set_input("D1", "999")?; // independent cell

        let dag = DepGraph::from_sheet(&sheet);
        let mut cache = eval_sheet_all(&sheet);
        assert_eq!(cache[0][2], Value::Number(25.0));

        sheet.set_input("A1", "20")?;
        let count = dag.recalc_dirty(&sheet, &mut cache, &[(0, 0)]);
        assert_eq!(count, 3); // A1, B1, C1 only — D1 untouched
        assert_eq!(cache[0][1], Value::Number(40.0));
        assert_eq!(cache[0][2], Value::Number(45.0));
        assert_eq!(cache[0][3], Value::Number(999.0));
        Ok(())
    }

    #[test]
    fn cycle_in_graph_does_not_hang() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["A".to_owned(), "B".to_owned()], vec![]);
        sheet.set_input("A1", "=B1")?;
        sheet.set_input("B1", "=A1")?;
        let dag = DepGraph::from_sheet(&sheet);
        let order = dag.affected_order(&[(0, 0)]);
        assert_eq!(order.len(), 2);
        Ok(())
    }
}
