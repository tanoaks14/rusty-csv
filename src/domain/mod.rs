//! Pure domain layer: cell types, schema, and tables.
//!
//! No I/O and no framework types are allowed here — enforced by
//! `arch-diff.py --check-layers` in every gate run.

pub mod cell;
pub mod formula;
pub mod predicate;
pub mod schema;
pub mod table;
pub mod zone;
