//! RCF file format adapters: durable write and read of [`Table`]s.
//!
//! Format v1 (see `docs/ARCHITECTURE.md` §5): little-endian, uncompressed,
//! rectangular (uniform row count), typed columns.
//!
//! ```text
//! [header]  magic(4) version(u16) flags(u16) ncols(u32) nrows(u32)
//! [schema]  per column: name_len(u16) name(utf8) kind(u8)
//! [chunks]  per column: typed values in schema order
//! ```

pub mod reader;
pub mod writer;

/// File magic identifying RCF files.
pub const MAGIC: &[u8; 4] = b"RCF1";

/// Current on-disk format version.
pub const VERSION: u16 = 1;

/// Sanity cap on column count — guards against huge allocations from a
/// corrupt header.
pub const MAX_COLUMNS: u32 = 100_000;

/// Cap on a single value/name read, in bytes — guards against corrupt length
/// prefixes triggering huge allocations.
pub const MAX_VALUE_BYTES: usize = 64 * 1024 * 1024;
