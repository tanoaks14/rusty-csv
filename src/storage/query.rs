//! Predicate queries over RCF files using the zone maps *stored* in the file.
//!
//! Unlike [`crate::compute::scan::filter_i64`], which recomputes zone maps from
//! in-memory column data on every call, [`query_int_column`] reads the zone maps
//! already persisted in the file, prunes chunks with [`prune_chunks`], then seeks
//! to and decodes only the surviving chunks. That removes the O(rows) recompute
//! floor, so a selective query costs roughly what it visits rather than the whole
//! column.
//!
//! [`sum_where_rcf`] and [`count_where_rcf`] fuse the filter with an aggregate
//! (the SUMIF / COUNTIF shape) over the same stored-zone pruning, accumulating
//! into a scalar instead of materializing matching row indices.
//!
//! The core is generic over any [`Read`] + [`Seek`] source: [`query_int_column_path`]
//! points it at a file, while tests and benchmarks drive it from an in-memory
//! buffer (see [`crate::storage::writer::write_table_to`]).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::domain::cell::ColumnType;
use crate::domain::predicate::{Predicate, prune_chunks};
use crate::domain::schema::Schema;
use crate::domain::zone::chunk_ranges;
use crate::error::{AppError, AppResult};
use crate::storage::CHUNK_SIZE;
use crate::storage::codec;
use crate::storage::reader::{
    parse_col_offsets, parse_header_version, parse_schema, parse_zone_maps,
};

/// The chunk-scan plan for one integer column: every chunk's row range and byte
/// offset, plus the chunk indices that survive zone-map pruning for `pred`.
#[derive(Debug)]
struct IntChunkPlan {
    ranges: Vec<(usize, usize)>,
    chunk_offsets: Vec<u64>,
    matching: Vec<usize>,
}

/// Parse the RCF header, schema, and stored zone maps for column `col`, prune
/// chunks against `pred`, and compute each chunk's byte offset. Returns `None`
/// when the column is not `Int` (an i64 predicate can never match it), so the
/// caller can return an empty/zero result without decoding anything.
fn int_chunk_plan<R: Read + Seek>(
    r: &mut R,
    col: usize,
    pred: &Predicate,
) -> AppResult<Option<IntChunkPlan>> {
    let (version, ncols, nrows) = parse_header_version(r)?;
    let ncols = codec::to_usize(ncols)?;
    let schema = parse_schema(r, ncols)?;
    if col >= ncols {
        return Err(AppError::InvalidInput(format!(
            "column {col} out of range (file has {ncols} columns)"
        )));
    }
    if schema.columns()[col].kind != ColumnType::Int {
        return Ok(None);
    }
    let ranges = chunk_ranges(nrows, CHUNK_SIZE);
    let zones = parse_zone_maps(r, ncols, &ranges)?;
    let col_offsets = parse_col_offsets(r, ncols, version)?;
    let matching = prune_chunks(&zones[col], pred);

    // Byte offset of this column's first chunk: use the v3 column offset table
    // when present (supports skipping past Text columns), else v1/v2 fixed-width math.
    let col_rel = if let Some(offsets) = col_offsets {
        offsets[col]
    } else {
        prefix_bytes(&schema, col, nrows)?
    };
    let col_start = r.stream_position()? + col_rel;
    let mut chunk_offsets = Vec::with_capacity(ranges.len());
    let mut offset = col_start;
    for &(_, len) in &ranges {
        chunk_offsets.push(offset);
        offset += chunk_bytes(len)?;
    }
    Ok(Some(IntChunkPlan {
        ranges,
        chunk_offsets,
        matching,
    }))
}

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
    let Some(plan) = int_chunk_plan(r, col, pred)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for &chunk in &plan.matching {
        let (start, len) = plan.ranges[chunk];
        r.seek(SeekFrom::Start(plan.chunk_offsets[chunk]))?;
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

/// Sum the values in integer column `col` that satisfy `pred`, decoding only the
/// chunks the file's stored zone maps say may match. Overflow (beyond `i64`) is
/// reported as [`AppError::Overflow`]. A non-`Int` column sums to `0`.
pub fn sum_where_rcf<R: Read + Seek>(r: &mut R, col: usize, pred: &Predicate) -> AppResult<i64> {
    let Some(plan) = int_chunk_plan(r, col, pred)? else {
        return Ok(0);
    };
    let mut total: i128 = 0;
    for &chunk in &plan.matching {
        let (_, len) = plan.ranges[chunk];
        r.seek(SeekFrom::Start(plan.chunk_offsets[chunk]))?;
        let values = read_int_chunk(r, len)?;
        for &value in &values {
            if pred.matches(value) {
                total += i128::from(value);
            }
        }
    }
    i64::try_from(total)
        .map_err(|_| AppError::Overflow("filtered sum exceeds i64 range".to_owned()))
}

/// Count the values in integer column `col` that satisfy `pred`, decoding only
/// the chunks the file's stored zone maps say may match. A non-`Int` column
/// counts `0`.
pub fn count_where_rcf<R: Read + Seek>(
    r: &mut R,
    col: usize,
    pred: &Predicate,
) -> AppResult<usize> {
    let Some(plan) = int_chunk_plan(r, col, pred)? else {
        return Ok(0);
    };
    let mut count = 0usize;
    for &chunk in &plan.matching {
        let (_, len) = plan.ranges[chunk];
        r.seek(SeekFrom::Start(plan.chunk_offsets[chunk]))?;
        let values = read_int_chunk(r, len)?;
        for &value in &values {
            if pred.matches(value) {
                count += 1;
            }
        }
    }
    Ok(count)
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
/// position into a [`Vec<i64>`] via bulk slice decoding (no per-value `Read`).
fn read_int_chunk<R: Read>(r: &mut R, len: usize) -> AppResult<Vec<i64>> {
    let mut buf = vec![0u8; len * 8];
    r.read_exact(&mut buf)?;
    let (chunks, _) = buf.as_chunks::<8>();
    Ok(chunks.iter().map(|&b| i64::from_le_bytes(b)).collect())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::{count_where_rcf, query_int_column, sum_where_rcf};
    use crate::domain::cell::ColumnType;
    use crate::domain::predicate::Predicate;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::{AppError, AppResult};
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

    /// Serialize `table` to RCF bytes in memory, then sum column `col`.
    fn sum_where(table: &Table, col: usize, pred: &Predicate) -> AppResult<i64> {
        let mut buf = Vec::new();
        write_table_to(&mut buf, table)?;
        let mut cur = Cursor::new(buf);
        sum_where_rcf(&mut cur, col, pred)
    }

    /// Serialize `table` to RCF bytes in memory, then count column `col`.
    fn count_where(table: &Table, col: usize, pred: &Predicate) -> AppResult<usize> {
        let mut buf = Vec::new();
        write_table_to(&mut buf, table)?;
        let mut cur = Cursor::new(buf);
        count_where_rcf(&mut cur, col, pred)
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
    fn skips_text_prefix_in_rcf_v3() -> AppResult<()> {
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
                ColumnData::Text(vec!["alpha".into(), "beta".into()]),
                ColumnData::Int(vec![1, 2]),
            ],
        )?;
        assert_eq!(query(&table, 1, &Predicate::Eq(2))?, vec![1]);
        Ok(())
    }

    #[test]
    fn sum_where_rcf_sums_matching() -> AppResult<()> {
        let table = sample_table()?;
        // Between { 2, 4 } matches rows 1, 2, 3 -> 2 + 3 + 4 = 9.
        assert_eq!(
            sum_where(&table, 0, &Predicate::Between { lo: 2, hi: 4 })?,
            9
        );
        Ok(())
    }

    #[test]
    fn sum_where_rcf_pruned_is_zero() -> AppResult<()> {
        let table = sample_table()?;
        assert_eq!(sum_where(&table, 0, &Predicate::Eq(99))?, 0);
        Ok(())
    }

    #[test]
    fn sum_where_rcf_non_int_is_zero() -> AppResult<()> {
        let schema = Schema::new(vec![ColumnDef {
            name: "f".into(),
            kind: ColumnType::Float,
        }])?;
        let table = Table::new(schema, vec![ColumnData::Float(vec![1.0, 2.0])])?;
        assert_eq!(sum_where(&table, 0, &Predicate::Eq(1))?, 0);
        Ok(())
    }

    #[test]
    fn sum_where_rcf_detects_overflow() -> AppResult<()> {
        let schema = Schema::new(vec![ColumnDef {
            name: "n".into(),
            kind: ColumnType::Int,
        }])?;
        let table = Table::new(schema, vec![ColumnData::Int(vec![i64::MAX, 1])])?;
        assert!(matches!(
            sum_where(&table, 0, &Predicate::Gt(-1)),
            Err(AppError::Overflow(_))
        ));
        Ok(())
    }

    #[test]
    fn count_where_rcf_counts_matching() -> AppResult<()> {
        let table = sample_table()?;
        assert_eq!(count_where(&table, 0, &Predicate::Eq(3))?, 1);
        assert_eq!(
            count_where(&table, 0, &Predicate::Between { lo: 2, hi: 4 })?,
            3
        );
        Ok(())
    }

    #[test]
    fn count_where_rcf_non_int_is_zero() -> AppResult<()> {
        let schema = Schema::new(vec![ColumnDef {
            name: "f".into(),
            kind: ColumnType::Float,
        }])?;
        let table = Table::new(schema, vec![ColumnData::Float(vec![1.0, 2.0])])?;
        assert_eq!(count_where(&table, 0, &Predicate::Eq(1))?, 0);
        Ok(())
    }
}
