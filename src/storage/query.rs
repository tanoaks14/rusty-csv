//! Predicate queries over RCF files using the zone maps *stored* in the file.
//!
//! Unlike [`crate::compute::scan::filter_i64`], which recomputes zone maps from
//! in-memory column data on every call, [`query_int_column`] reads the zone maps
//! already persisted in the file, prunes chunks with [`prune_chunks`], then seeks
//! to and decodes only the surviving chunks. That removes the O(rows) recompute
//! floor, so a selective query costs roughly what it visits rather than the whole
//! column.
//!
//! The core is generic over any [`Read`] + [`Seek`] source: [`query_int_column_path`]
//! points it at a file, while tests and benchmarks drive it from an in-memory
//! buffer (see [`crate::storage::writer::write_table_to`]).

use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::domain::cell::ColumnType;
use crate::domain::predicate::{Predicate, prune_chunks};
use crate::domain::schema::Schema;
use crate::domain::zone::chunk_ranges;
use crate::error::{AppError, AppResult};
use crate::storage::CHUNK_SIZE;
use crate::storage::codec;
use crate::storage::reader::{parse_header, parse_schema, parse_zone_maps};

/// Query the integer column `col` of the RCF stream `r` for rows matching `pred`.
///
/// Uses the file's stored zone maps to skip chunks that cannot match, then seeks
/// to and decodes only those chunks. Returns matching row indices (into the
/// column) in ascending order.
///
/// A non-`Int` target column can never satisfy an i64 predicate, so it yields an
/// empty result. Columns preceding the target must be fixed-width
/// (Bool/Int/Float/Date); a [`ColumnType::Text`] column before the target is an
/// error in v1 because its variable-width values make the offset uncomputable
/// without scanning.
pub fn query_int_column<R: Read + Seek>(
    r: &mut R,
    col: usize,
    pred: &Predicate,
) -> AppResult<Vec<usize>> {
    let (ncols, nrows) = parse_header(r)?;
    let ncols = codec::to_usize(ncols)?;
    let schema = parse_schema(r, ncols)?;
    if col >= ncols {
        return Err(AppError::InvalidInput(format!(
            "column {col} out of range (file has {ncols} columns)"
        )));
    }
    if schema.columns()[col].kind != ColumnType::Int {
        return Ok(Vec::new());
    }
    let ranges = chunk_ranges(nrows, CHUNK_SIZE);
    let zones = parse_zone_maps(r, ncols, &ranges)?;
    let matching = prune_chunks(&zones[col], pred);

    // Byte offset of this column's first chunk: the chunk-section start (where
    // the cursor sits after the zone maps) plus the bytes of every fixed-width
    // column that precedes it.
    let col_start = r.stream_position()? + prefix_bytes(&schema, col, nrows)?;
    let mut chunk_offsets = Vec::with_capacity(ranges.len());
    let mut offset = col_start;
    for &(_, len) in &ranges {
        chunk_offsets.push(offset);
        offset += chunk_bytes(len)?;
    }

    let mut out = Vec::new();
    for &chunk in &matching {
        let (start, len) = ranges[chunk];
        r.seek(SeekFrom::Start(chunk_offsets[chunk]))?;
        let values = read_int_chunk(r, len)?;
        for (i, &value) in values.iter().enumerate() {
            if pred.matches(value) {
                out.push(start + i);
            }
        }
    }
    Ok(out)
}

/// Query the integer column `col` of the RCF file at `path`.
pub fn query_int_column_path(
    path: impl AsRef<Path>,
    col: usize,
    pred: &Predicate,
) -> AppResult<Vec<usize>> {
    let mut file = File::open(path)?;
    query_int_column(&mut file, col, pred)
}

/// Bytes per row for a fixed-width column kind; `Text` is variable-width.
fn bytes_per_row(kind: ColumnType) -> AppResult<u64> {
    match kind {
        ColumnType::Bool => Ok(1),
        ColumnType::Int | ColumnType::Float => Ok(8),
        ColumnType::Date => Ok(4),
        ColumnType::Text => Err(AppError::Storage(
            "query: cannot skip a Text column; only fixed-width columns may precede the target"
                .to_owned(),
        )),
    }
}

/// Total bytes of columns `0..col` — the fixed-width prefix before the target.
fn prefix_bytes(schema: &Schema, col: usize, nrows: usize) -> AppResult<u64> {
    let rows =
        u64::try_from(nrows).map_err(|_| AppError::Storage("row count exceeds u64".to_owned()))?;
    let mut total = 0u64;
    for def in schema.columns().iter().take(col) {
        total += rows * bytes_per_row(def.kind)?;
    }
    Ok(total)
}

/// Bytes occupied by one Int chunk of `len` values (8 bytes per i64).
fn chunk_bytes(len: usize) -> AppResult<u64> {
    let l =
        u64::try_from(len).map_err(|_| AppError::Storage("chunk length exceeds u64".to_owned()))?;
    Ok(l * 8)
}

/// Read one Int chunk (8 bytes per value, little-endian) from `r` at the current
/// position into a [`Vec<i64>`].
fn read_int_chunk<R: Read>(r: &mut R, len: usize) -> AppResult<Vec<i64>> {
    let mut buf = vec![0u8; len * 8];
    r.read_exact(&mut buf)?;
    let mut cur = Cursor::new(buf);
    let mut values = Vec::with_capacity(len);
    for _ in 0..len {
        values.push(codec::read_i64(&mut cur)?);
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::query_int_column;
    use crate::domain::cell::ColumnType;
    use crate::domain::predicate::Predicate;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::storage::writer::write_table_to;

    fn sample_table() -> AppResult<Table> {
        let schema = Schema::new(vec![ColumnDef {
            name: "n".into(),
            kind: ColumnType::Int,
        }])?;
        Table::new(schema, vec![ColumnData::Int(vec![1, 2, 3, 4, 5])])
    }

    /// Serialize `table` to RCF bytes in memory, then query column `col`.
    fn query(table: &Table, col: usize, pred: &Predicate) -> AppResult<Vec<usize>> {
        let mut buf = Vec::new();
        write_table_to(&mut buf, table)?;
        let mut cur = Cursor::new(buf);
        query_int_column(&mut cur, col, pred)
    }

    #[test]
    fn eq_finds_matching_rows() -> AppResult<()> {
        let table = sample_table()?;
        assert_eq!(query(&table, 0, &Predicate::Eq(3))?, vec![2]);
        Ok(())
    }

    #[test]
    fn pruned_chunk_yields_no_matches() -> AppResult<()> {
        let table = sample_table()?;
        assert_eq!(query(&table, 0, &Predicate::Eq(99))?, vec![]);
        Ok(())
    }

    #[test]
    fn between_spans_rows() -> AppResult<()> {
        let table = sample_table()?;
        assert_eq!(
            query(&table, 0, &Predicate::Between { lo: 2, hi: 4 })?,
            vec![1, 2, 3]
        );
        Ok(())
    }

    #[test]
    fn non_int_column_is_empty() -> AppResult<()> {
        let schema = Schema::new(vec![ColumnDef {
            name: "f".into(),
            kind: ColumnType::Float,
        }])?;
        let table = Table::new(schema, vec![ColumnData::Float(vec![1.0, 2.0])])?;
        assert_eq!(query(&table, 0, &Predicate::Eq(1))?, vec![]);
        Ok(())
    }

    #[test]
    fn out_of_range_column_is_error() -> AppResult<()> {
        let table = sample_table()?;
        assert!(query(&table, 5, &Predicate::Eq(1)).is_err());
        Ok(())
    }

    #[test]
    fn multi_column_skips_fixed_width_prefix() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "a".into(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "b".into(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Int(vec![10, 20, 30]),
                ColumnData::Int(vec![1, 2, 3]),
            ],
        )?;
        assert_eq!(query(&table, 1, &Predicate::Eq(2))?, vec![1]);
        Ok(())
    }

    #[test]
    fn text_prefix_is_rejected() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "t".into(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "n".into(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec!["x".into(), "y".into()]),
                ColumnData::Int(vec![1, 2]),
            ],
        )?;
        assert!(query(&table, 1, &Predicate::Eq(2)).is_err());
        Ok(())
    }
}
