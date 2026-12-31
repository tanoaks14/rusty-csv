//! Zero-dependency safe-Rust Apache Parquet v1 writer (`PLAIN` encoding +
//! RLE definition levels + optional RFC 1952 `GZIP` compression via `miniz_oxide`).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::storage::thrift::{CompactWriter, WT_BINARY, WT_I32, WT_I64, WT_LIST, WT_STRUCT};
use crate::storage::xlsx::crc32;

const CODEC_UNCOMPRESSED: i32 = 0;
const CODEC_GZIP: i32 = 2;

struct ChunkMeta {
    name: String,
    phys_type: i32,
    converted_type: Option<i32>,
    data_page_offset: i64,
    uncompressed_size: i64,
    compressed_size: i64,
    num_values: i64,
}

/// Write `table` to `path` as a GZIP-compressed Apache Parquet v1 file.
pub fn write_parquet(path: impl AsRef<Path>, table: &Table) -> AppResult<()> {
    let bytes = write_parquet_bytes(table, true)?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&bytes)?;
    w.flush()?;
    Ok(())
}

/// Encode `table` into Apache Parquet v1 bytes (`UNCOMPRESSED` or `GZIP`).
pub fn write_parquet_bytes(table: &Table, use_gzip: bool) -> AppResult<Vec<u8>> {
    let mut out = Vec::with_capacity(1024);
    out.extend_from_slice(b"PAR1");
    let codec = if use_gzip {
        CODEC_GZIP
    } else {
        CODEC_UNCOMPRESSED
    };
    let num_values = i64::try_from(table.nrows()).unwrap_or(0);
    let mut chunks = Vec::with_capacity(table.columns().len());

    for (def, col) in table.schema().columns().iter().zip(table.columns()) {
        let (phys_type, converted_type, raw_page) = encode_column_page(col);
        let compressed = if use_gzip {
            compress_gzip(&raw_page)
        } else {
            raw_page.clone()
        };
        let header = encode_page_header(raw_page.len(), compressed.len(), num_values);
        let page_offset = i64::try_from(out.len()).unwrap_or(0);
        let total_uncomp = i64::try_from(header.len() + raw_page.len()).unwrap_or(0);
        let total_comp = i64::try_from(header.len() + compressed.len()).unwrap_or(0);
        out.extend_from_slice(&header);
        out.extend_from_slice(&compressed);
        chunks.push(ChunkMeta {
            name: def.name.clone(),
            phys_type,
            converted_type,
            data_page_offset: page_offset,
            uncompressed_size: total_uncomp,
            compressed_size: total_comp,
            num_values,
        });
    }

    let footer = encode_file_metadata(&chunks, num_values, codec);
    let footer_len = u32::try_from(footer.len())
        .map_err(|_| AppError::Storage("parquet footer exceeds 4 GiB".into()))?;
    out.extend_from_slice(&footer);
    out.extend_from_slice(&footer_len.to_le_bytes());
    out.extend_from_slice(b"PAR1");
    Ok(out)
}

fn encode_column_page(col: &ColumnData) -> (i32, Option<i32>, Vec<u8>) {
    let mut vals = Vec::new();
    let (phys, conv) = match col {
        ColumnData::Bool(items) => {
            encode_bools(items, &mut vals);
            (0, None)
        }
        ColumnData::Int(items) => {
            vals.reserve(items.len() * 8);
            for &v in items {
                vals.extend_from_slice(&v.to_le_bytes());
            }
            (2, None)
        }
        ColumnData::Date(items) => {
            vals.reserve(items.len() * 4);
            for &v in items {
                vals.extend_from_slice(&v.to_le_bytes());
            }
            (1, Some(6))
        }
        ColumnData::Float(items) => {
            vals.reserve(items.len() * 8);
            for &v in items {
                vals.extend_from_slice(&v.to_le_bytes());
            }
            (5, None)
        }
        ColumnData::Text(items) => {
            for s in items {
                let len = u32::try_from(s.len()).unwrap_or(u32::MAX);
                vals.extend_from_slice(&len.to_le_bytes());
                vals.extend_from_slice(s.as_bytes());
            }
            (6, Some(0))
        }
    };
    let rle = encode_all_present(col.len());
    let rle_len = u32::try_from(rle.len()).unwrap_or(0);
    let mut page = Vec::with_capacity(4 + rle.len() + vals.len());
    page.extend_from_slice(&rle_len.to_le_bytes());
    page.extend_from_slice(&rle);
    page.extend_from_slice(&vals);
    (phys, conv, page)
}

fn encode_bools(items: &[bool], out: &mut Vec<u8>) {
    let mut byte = 0_u8;
    let mut bit = 0_u8;
    for &b in items {
        if b {
            byte |= 1 << bit;
        }
        bit += 1;
        if bit == 8 {
            out.push(byte);
            byte = 0;
            bit = 0;
        }
    }
    if bit > 0 {
        out.push(byte);
    }
}

fn encode_all_present(count: usize) -> Vec<u8> {
    if count == 0 {
        return Vec::new();
    }
    let mut cw = CompactWriter::new();
    cw.write_varint(u64::try_from(count << 1).unwrap_or(0));
    cw.buf.push(1);
    cw.buf
}

fn compress_gzip(raw: &[u8]) -> Vec<u8> {
    let deflated = miniz_oxide::deflate::compress_to_vec(raw, 6);
    let mut gz = Vec::with_capacity(18 + deflated.len());
    gz.extend_from_slice(&[0x1F, 0x8B, 0x08, 0, 0, 0, 0, 0, 0, 0xFF]);
    gz.extend_from_slice(&deflated);
    gz.extend_from_slice(&crc32(raw).to_le_bytes());
    let isize = u32::try_from(raw.len() & 0xFFFF_FFFF).unwrap_or(0);
    gz.extend_from_slice(&isize.to_le_bytes());
    gz
}

fn encode_page_header(uncomp: usize, comp: usize, num_values: i64) -> Vec<u8> {
    let mut w = CompactWriter::new();
    w.write_field_header(1, WT_I32);
    w.write_i32(0); // DATA_PAGE
    w.write_field_header(2, WT_I32);
    w.write_i32(i32::try_from(uncomp).unwrap_or(i32::MAX));
    w.write_field_header(3, WT_I32);
    w.write_i32(i32::try_from(comp).unwrap_or(i32::MAX));
    w.write_field_header(5, WT_STRUCT);
    w.begin_struct();
    w.write_field_header(1, WT_I32);
    w.write_i32(i32::try_from(num_values).unwrap_or(i32::MAX));
    w.write_field_header(2, WT_I32);
    w.write_i32(0); // PLAIN
    w.write_field_header(3, WT_I32);
    w.write_i32(3); // RLE def levels
    w.write_field_header(4, WT_I32);
    w.write_i32(3); // RLE rep levels
    w.end_struct();
    w.end_struct();
    w.buf
}

fn encode_file_metadata(chunks: &[ChunkMeta], num_rows: i64, codec: i32) -> Vec<u8> {
    let mut w = CompactWriter::new();
    w.write_field_header(1, WT_I32);
    w.write_i32(1); // format version
    w.write_field_header(2, WT_LIST);
    w.write_list_header(chunks.len() + 1, WT_STRUCT);
    // Root schema element.
    w.begin_struct();
    w.write_field_header(4, WT_BINARY);
    w.write_str("schema");
    w.write_field_header(5, WT_I32);
    w.write_i32(i32::try_from(chunks.len()).unwrap_or(0));
    w.end_struct();
    for ch in chunks {
        w.begin_struct();
        w.write_field_header(1, WT_I32);
        w.write_i32(ch.phys_type);
        w.write_field_header(3, WT_I32);
        w.write_i32(1); // OPTIONAL
        w.write_field_header(4, WT_BINARY);
        w.write_str(&ch.name);
        if let Some(ct) = ch.converted_type {
            w.write_field_header(6, WT_I32);
            w.write_i32(ct);
        }
        w.end_struct();
    }
    w.write_field_header(3, WT_I64);
    w.write_i64(num_rows);
    w.write_field_header(4, WT_LIST);
    w.write_list_header(1, WT_STRUCT);
    write_row_group(&mut w, chunks, num_rows, codec);
    w.write_field_header(6, WT_BINARY);
    w.write_str(concat!("rusty-csv ", env!("CARGO_PKG_VERSION")));
    w.end_struct();
    w.buf
}

fn write_row_group(w: &mut CompactWriter, chunks: &[ChunkMeta], num_rows: i64, codec: i32) {
    let total_bytes: i64 = chunks.iter().map(|c| c.uncompressed_size).sum();
    w.begin_struct();
    w.write_field_header(1, WT_LIST);
    w.write_list_header(chunks.len(), WT_STRUCT);
    for ch in chunks {
        w.begin_struct();
        w.write_field_header(2, WT_I64);
        w.write_i64(ch.data_page_offset);
        w.write_field_header(3, WT_STRUCT);
        w.begin_struct();
        w.write_field_header(1, WT_I32);
        w.write_i32(ch.phys_type);
        w.write_field_header(2, WT_LIST);
        w.write_list_header(2, WT_I32);
        w.write_i32(0); // PLAIN
        w.write_i32(3); // RLE
        w.write_field_header(3, WT_LIST);
        w.write_list_header(1, WT_BINARY);
        w.write_str(&ch.name);
        w.write_field_header(4, WT_I32);
        w.write_i32(codec);
        w.write_field_header(5, WT_I64);
        w.write_i64(ch.num_values);
        w.write_field_header(6, WT_I64);
        w.write_i64(ch.uncompressed_size);
        w.write_field_header(7, WT_I64);
        w.write_i64(ch.compressed_size);
        w.write_field_header(9, WT_I64);
        w.write_i64(ch.data_page_offset);
        w.end_struct();
        w.end_struct();
    }
    w.write_field_header(2, WT_I64);
    w.write_i64(total_bytes);
    w.write_field_header(3, WT_I64);
    w.write_i64(num_rows);
    w.end_struct();
}
