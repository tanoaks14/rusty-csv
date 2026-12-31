//! Resolution context for cell references: the [`Resolver`] trait plus a
//! trivial "resolves nothing" impl and a simple map-backed impl.

use std::collections::HashMap;

use crate::domain::formula::{CellRef, Value};
use crate::error::{AppError, AppResult};

/// Provides cell values for [`CellRef`]s encountered during evaluation.
///
/// Returns `None` for a reference that cannot be resolved; the evaluator turns
/// that into a `#REF!` error value.
pub trait Resolver {
    /// Look up `reference`, returning `None` when it is not resolvable.
    fn resolve(&self, reference: &CellRef) -> Option<Value>;

    /// Current timestamp as an Excel serial number for `TODAY()`/`NOW()`.
    ///
    /// Pure/default resolvers return `None` (no implicit `std::time` dependency).
    fn now_serial(&self) -> Option<f64> {
        None
    }

    /// Returns `true` when `reference` points to a formula cell (`=...`).
    fn is_formula(&self, _reference: &CellRef) -> bool {
        false
    }
}

/// A resolver that resolves no references (every cell is `#REF!`).
///
/// Used by [`evaluate`][crate::formula::evaluate] for formulas that contain no
/// cell references.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoResolver;

impl Resolver for NoResolver {
    fn resolve(&self, _reference: &CellRef) -> Option<Value> {
        None
    }
}

/// A [`Resolver`] backed by a fixed map of cell reference to value.
///
/// References are keyed by their parsed (column-normalized) [`CellRef`], so
/// `"a1"` and `"A1"` address the same cell.
#[derive(Debug, Clone, Default)]
pub struct MapResolver {
    cells: HashMap<CellRef, Value>,
    now: Option<f64>,
}

impl MapResolver {
    /// Create an empty resolver.
    pub fn new() -> Self {
        Self::default()
    }

    /// Inject a deterministic Excel serial timestamp for `TODAY()`/`NOW()`.
    pub fn set_now_serial(&mut self, serial: f64) {
        self.now = Some(serial);
    }

    /// Bind `reference` (A1-style text) to `value`.
    ///
    /// Returns [`AppError::InvalidInput`] when `reference` is not a valid
    /// A1-style reference.
    pub fn insert(&mut self, reference: &str, value: Value) -> AppResult<()> {
        let parsed = CellRef::parse(reference).ok_or_else(|| {
            AppError::InvalidInput(format!("invalid cell reference '{reference}'"))
        })?;
        self.cells.insert(parsed, value);
        Ok(())
    }
}

impl Resolver for MapResolver {
    fn resolve(&self, reference: &CellRef) -> Option<Value> {
        self.cells.get(reference).cloned()
    }

    fn now_serial(&self) -> Option<f64> {
        self.now
    }
}

#[cfg(test)]
mod tests {
    use super::{MapResolver, NoResolver, Resolver};
    use crate::domain::formula::{CellRef, Value};
    use crate::error::AppResult;

    #[test]
    fn no_resolver_resolves_nothing() {
        let reference = CellRef {
            column: "A".to_owned(),
            row: 1,
        };
        assert_eq!(NoResolver.resolve(&reference), None);
    }

    #[test]
    fn map_resolver_insert_and_resolve() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("A1", Value::Number(5.0))?;
        let reference = CellRef {
            column: "A".to_owned(),
            row: 1,
        };
        assert_eq!(resolver.resolve(&reference), Some(Value::Number(5.0)));
        Ok(())
    }

    #[test]
    fn map_resolver_is_case_insensitive() -> AppResult<()> {
        let mut resolver = MapResolver::new();
        resolver.insert("a1", Value::Number(7.0))?;
        let reference = CellRef {
            column: "A".to_owned(),
            row: 1,
        };
        assert_eq!(resolver.resolve(&reference), Some(Value::Number(7.0)));
        Ok(())
    }

    #[test]
    fn map_resolver_missing_is_none() {
        let resolver = MapResolver::new();
        let reference = CellRef {
            column: "Z".to_owned(),
            row: 99,
        };
        assert_eq!(resolver.resolve(&reference), None);
    }

    #[test]
    fn map_resolver_rejects_invalid_reference() {
        let mut resolver = MapResolver::new();
        assert!(resolver.insert("123", Value::Number(1.0)).is_err());
    }
}
