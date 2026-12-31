//! Pure domain layer: cell types, schema, and tables.
//!
//! No I/O and no framework types are allowed here — enforced by
//! `arch-diff.py --check-layers` in every gate run.

pub mod address;
pub mod cell;
pub mod cond_fmt;
pub mod data_ops;
pub mod format;
pub mod formula;
pub mod predicate;
pub mod schema;
pub mod sheet;
pub mod sheet_cols;
pub mod sheet_rows;
pub mod table;
pub mod workbook;
pub mod zone;
