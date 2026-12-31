//! Zero-dependency safe-Rust Apache Parquet v1 reader supporting `UNCOMPRESSED`
//! and `GZIP` codecs, `DATA_PAGE` / `DATA_PAGE_V2`, `PLAIN` encoding, and
//! RLE/bit-packed definition levels for nullable columns.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

use crate::domain::schema::{ColumnDef, Schema};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::storage::parquet_dec::{
    decode_def_levels_prefixed, decode_plain_values, decode_rle_bw1, decompress_gzip,
    map_column_type,
};
use crate::storage::parquet_meta::{ParsedChunk, ParsedSchema, parse_footer, read_page_header};
use crate::storage::thrift::CompactReader;

const MAX_PARQUET_BYTES: u64 = 256 * 1024 * 1024;

/// High-level metadata summary returned by [`inspect_parquet`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParquetInfo {
    pub num_rows: usize,
    pub num_row_groups: usize,
    pub columns: Vec<(String, String)>,
    pub codec: String,
    pub file_bytes: u64,
}

/// Inspect schema, row counts, row groups, and codec of a `.parquet` file.
pub fn inspect_parquet(path: impl AsRef<Path>) -> AppResult<ParquetInfo> {
    let bytes = read_parquet_raw(path.as_ref())?;
    let meta = parse_footer(&bytes)?;
    let leaves: Vec<&ParsedSchema> = meta.schemas.iter().skip(1).collect();
    let columns = leaves
        .iter()
        .map(|s| (s.name.clone(), phys_type_name(s.phys_type).to_owned()))
        .collect();
    let codec_id = meta
        .row_groups
        .first()
        .and_then(|rg| rg.first())
        .map_or(0, |c| c.codec);
    Ok(ParquetInfo {
        num_rows: meta.num_rows,
        num_row_groups: meta.row_groups.len(),
        columns,
        codec: codec_name(codec_id).to_owned(),
        file_bytes: u64::try_from(bytes.len()).unwrap_or(0),
    })
}

/// Format a [`ParquetInfo`] summary for CLI or MCP output.
pub fn format_parquet_info(info: &ParquetInfo) -> String {
    let kb = info.file_bytes / 1_024;
    let mut out = format!(
        "Parquet: rows={} row_groups={} cols={} codec={} size={} KB\n",
        info.num_rows,
        info.num_row_groups,
        info.columns.len(),
        info.codec,
        kb
    );
    for (name, ty) in &info.columns {
        let _ = writeln!(out, "  {name}: {ty}");
    }
    out
}

/// Read an Apache Parquet file from disk into a typed [`Table`].
pub fn read_parquet(path: impl AsRef<Path>) -> AppResult<Table> {
    let bytes = read_parquet_raw(path.as_ref())?;
    read_parquet_bytes(&bytes)
}

/// Parse an Apache Parquet archive from raw bytes into a typed [`Table`].
pub fn read_parquet_bytes(bytes: &[u8]) -> AppResult<Table> {
    let meta = parse_footer(bytes)?;
    let leaves: Vec<&ParsedSchema> = meta.schemas.iter().skip(1).collect();
    if leaves.is_empty() {
        return Err(AppError::Storage("parquet has no leaf columns".into()));
    }
    let Some(rg) = meta.row_groups.first() else {
        return Err(AppError::Storage("parquet has no row groups".into()));
    };
    let mut defs = Vec::with_capacity(leaves.len());
    let mut cols = Vec::with_capacity(leaves.len());
    for (leaf, chunk) in leaves.iter().zip(rg) {
        let col = decode_column_chunk(bytes, leaf, chunk)?;
        defs.push(ColumnDef {
            name: leaf.name.clone(),
            kind: map_column_type(chunk.phys_type),
        });
        cols.push(col);
    }
    Table::new(Schema::new(defs)?, cols)
}

fn read_parquet_raw(path: &Path) -> AppResult<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_PARQUET_BYTES {
        return Err(AppError::InvalidInput(format!(
            "parquet file is {} bytes (exceeds {MAX_PARQUET_BYTES}-byte limit)",
            meta.len()
        )));
    }
    let mut reader = BufReader::new(File::open(path)?).take(MAX_PARQUET_BYTES + 1);
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn decompress_page(codec: i32, data: &[u8]) -> AppResult<Vec<u8>> {
    match codec {
        2 => decompress_gzip(data),
        0 => Ok(data.to_vec()),
        other => Err(AppError::Storage(format!(
            "unsupported parquet codec {other}"
        ))),
    }
}

fn decode_column_chunk(
    bytes: &[u8],
    leaf: &ParsedSchema,
    chunk: &ParsedChunk,
) -> AppResult<ColumnData> {
    let slice = bytes
        .get(chunk.data_page_offset..)
        .ok_or_else(|| AppError::Storage("parquet page offset out of bounds".into()))?;
    let mut r = CompactReader::new(slice);
    let hdr = read_page_header(&mut r)?;
    let payload_end = r
        .pos
        .checked_add(hdr.comp_size)
        .filter(|&e| e <= slice.len())
        .ok_or_else(|| AppError::Storage("parquet page payload out of bounds".into()))?;
    let comp_slice = &slice[r.pos..payload_end];
    let target_vals = if hdr.num_vals > 0 {
        hdr.num_vals
    } else {
        chunk.num_values
    };
    if hdr.page_type == 3 {
        let split = hdr.def_len_v2.min(comp_slice.len());
        let dec = decompress_page(chunk.codec, &comp_slice[split..])?;
        let present = if leaf.rep_type == 1 {
            decode_rle_bw1(&comp_slice[..split], target_vals)?
        } else {
            vec![true; target_vals]
        };
        return decode_plain_values(chunk.phys_type, &dec, &present);
    }
    let dec = decompress_page(chunk.codec, comp_slice)?;
    let (present, used) = if leaf.rep_type == 1 {
        decode_def_levels_prefixed(&dec, target_vals)?
    } else {
        (vec![true; target_vals], 0)
    };
    decode_plain_values(chunk.phys_type, &dec[used..], &present)
}

fn phys_type_name(t: i32) -> &'static str {
    match t {
        0 => "BOOLEAN",
        1 => "INT32",
        2 => "INT64",
        4 => "FLOAT",
        5 => "DOUBLE",
        _ => "BYTE_ARRAY",
    }
}

fn codec_name(c: i32) -> &'static str {
    match c {
        0 => "UNCOMPRESSED",
        1 => "SNAPPY",
        2 => "GZIP",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::{format_parquet_info, inspect_parquet, read_parquet_bytes};
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::storage::parquet_write::{write_parquet, write_parquet_bytes};

    #[test]
    fn round_trips_all_types_nulls_and_codecs() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "id".into(),
                kind: ColumnType::Int,
            },
            ColumnDef {
                name: "price".into(),
                kind: ColumnType::Float,
            },
            ColumnDef {
                name: "ok".into(),
                kind: ColumnType::Bool,
            },
            ColumnDef {
                name: "label".into(),
                kind: ColumnType::Text,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Int(vec![-7, 0, 42]),
                ColumnData::Float(vec![1.5, 2.25, 0.0]),
                ColumnData::Bool(vec![true, false, true]),
                ColumnData::Text(vec!["alpha".into(), String::new(), "café".into()]),
            ],
        )?;
        for use_gzip in [false, true] {
            let bytes = write_parquet_bytes(&table, use_gzip)?;
            let got = read_parquet_bytes(&bytes)?;
            assert_eq!(got, table);
        }
        let path =
            std::env::temp_dir().join(format!("rusty-csv-pq-{}.parquet", std::process::id()));
        write_parquet(&path, &table)?;
        let info = inspect_parquet(&path)?;
        let _ = std::fs::remove_file(&path);
        assert_eq!(info.num_rows, 3);
        assert_eq!(info.codec, "GZIP");
        assert!(format_parquet_info(&info).contains("label: BYTE_ARRAY"));

        assert!(read_parquet_bytes(b"BAD1").is_err());
        assert!(read_parquet_bytes(b"PAR1xxxxPAR1").is_err());
        Ok(())
    }
}
