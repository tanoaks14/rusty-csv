//! RCF file format adapters: durable write and read of [`Table`]s.
//!
//! Format v1 (see `docs/ARCHITECTURE.md` §5): little-endian, uncompressed,
//! rectangular (uniform row count), typed columns, chunked with zone maps.
//!
//! ```text
//! [header]    magic(4) version(u16) flags(u16) ncols(u32) nrows(u32)
//! [schema]    per column: name_len(u16) name(utf8) kind(u8)
//! [zone maps] per column, per chunk: min Bound, max Bound, null_count(u64)
//! [chunks]    per column: typed values in schema order
//! ```

pub mod codec;
pub mod csv;
pub mod paged_csv;
mod parquet_dec;
mod parquet_meta;
pub mod parquet_read;
pub mod parquet_write;
pub mod query;
pub mod reader;
pub mod stream_csv;
pub(crate) mod thrift;
pub mod wal;
pub mod writer;
pub mod xlsx;
pub mod xlsx_chart;
pub mod xlsx_meta;
mod xlsx_meta_write;
pub mod xlsx_read;
mod xlsx_styles;
pub(crate) mod zip_read;

/// File magic identifying RCF files.
pub const MAGIC: &[u8; 4] = b"RCF1";

/// Legacy RCF v1 format version (still readable).
pub const VERSION_V1: u16 = 1;

/// Legacy RCF v2 format version (dict-encoded text, no column offset table).
pub const VERSION_V2: u16 = 2;

/// Current on-disk format version (v3 adds a `ncols * u64` column offset table
/// after zone maps so skip-scan queries seek past variable-width `Text` columns).
pub const VERSION: u16 = 3;

/// Values per chunk. Zone maps are computed per chunk so later scan slices can
/// skip chunks whose min/max cannot match a predicate.
pub const CHUNK_SIZE: usize = 65_536;

/// Sanity cap on column count — guards against huge allocations from a
/// corrupt header.
pub const MAX_COLUMNS: u32 = 100_000;

/// Cap on a single value/name read, in bytes — guards against corrupt length
/// prefixes triggering huge allocations.
pub const MAX_VALUE_BYTES: usize = 64 * 1024 * 1024;
