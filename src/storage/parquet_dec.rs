//! Parquet page decompression (GZIP), RLE/bit-packed definition levels,
//! and `PLAIN` column value decoders.

use crate::domain::cell::ColumnType;
use crate::domain::table::ColumnData;
use crate::error::{AppError, AppResult};

/// Decompress an RFC 1952 GZIP buffer using `miniz_oxide`.
pub(crate) fn decompress_gzip(bytes: &[u8]) -> AppResult<Vec<u8>> {
    if bytes.len() < 18 || bytes[0] != 0x1F || bytes[1] != 0x8B || bytes[2] != 0x08 {
        return Err(AppError::Storage("invalid gzip header in parquet".into()));
    }
    let flags = bytes[3];
    let mut pos = 10_usize;
    if (flags & 0x04) != 0 {
        let xlen = u16::from_le_bytes([
            *bytes.get(pos).unwrap_or(&0),
            *bytes.get(pos + 1).unwrap_or(&0),
        ]);
        pos = pos.saturating_add(2 + usize::from(xlen));
    }
    if (flags & 0x08) != 0 {
        pos = skip_cstr(bytes, pos)?;
    }
    if (flags & 0x10) != 0 {
        pos = skip_cstr(bytes, pos)?;
    }
    if (flags & 0x02) != 0 {
        pos = pos.saturating_add(2);
    }
    let body_end = bytes
        .len()
        .checked_sub(8)
        .filter(|&e| e >= pos)
        .ok_or_else(|| AppError::Storage("truncated gzip payload in parquet".into()))?;
    miniz_oxide::inflate::decompress_to_vec(&bytes[pos..body_end])
        .map_err(|e| AppError::Storage(format!("gzip inflate error: {e:?}")))
}

fn skip_cstr(bytes: &[u8], mut pos: usize) -> AppResult<usize> {
    while let Some(&b) = bytes.get(pos) {
        pos += 1;
        if b == 0 {
            return Ok(pos);
        }
    }
    Err(AppError::Storage("unterminated gzip string field".into()))
}

/// Decode 4-byte-LE-length-prefixed RLE/Bit-Packed hybrid definition levels
/// with `bit_width = 1`. Returns `(present_flags, bytes_consumed)`.
pub(crate) fn decode_def_levels_prefixed(
    data: &[u8],
    num_values: usize,
) -> AppResult<(Vec<bool>, usize)> {
    if data.len() < 4 {
        return Err(AppError::Storage("truncated parquet def levels".into()));
    }
    let rle_len = usize::try_from(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
        .map_err(|_| AppError::Storage("def level length overflow".into()))?;
    let end = 4_usize
        .checked_add(rle_len)
        .filter(|&e| e <= data.len())
        .ok_or_else(|| AppError::Storage("parquet def level out of bounds".into()))?;
    let flags = decode_rle_bw1(&data[4..end], num_values)?;
    Ok((flags, end))
}

/// Decode raw RLE/Bit-Packed hybrid stream for `bit_width = 1`.
pub(crate) fn decode_rle_bw1(src: &[u8], num_values: usize) -> AppResult<Vec<bool>> {
    let mut out = Vec::with_capacity(num_values);
    let mut pos = 0_usize;
    while out.len() < num_values && pos < src.len() {
        let (header, next_pos) = read_varint_slice(src, pos)?;
        pos = next_pos;
        if (header & 1) == 0 {
            let count = usize::try_from(header >> 1).unwrap_or(0);
            let val = (*src
                .get(pos)
                .ok_or_else(|| AppError::Storage("truncated RLE run byte".into()))?
                & 1)
                == 1;
            pos += 1;
            let take = count.min(num_values - out.len());
            out.resize(out.len() + take, val);
        } else {
            let groups = usize::try_from(header >> 1).unwrap_or(0);
            for _ in 0..groups {
                let byte = *src
                    .get(pos)
                    .ok_or_else(|| AppError::Storage("truncated bit-packed run".into()))?;
                pos += 1;
                for bit in 0..8_u8 {
                    if out.len() >= num_values {
                        break;
                    }
                    out.push(((byte >> bit) & 1) == 1);
                }
            }
        }
    }
    if out.len() != num_values {
        return Err(AppError::Storage("def level count mismatch".into()));
    }
    Ok(out)
}

fn read_varint_slice(src: &[u8], mut pos: usize) -> AppResult<(u64, usize)> {
    let mut val = 0_u64;
    let mut shift = 0_u32;
    loop {
        let b = *src
            .get(pos)
            .ok_or_else(|| AppError::Storage("truncated RLE varint".into()))?;
        pos += 1;
        val |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return Ok((val, pos));
        }
        shift += 7;
        if shift >= 64 {
            return Err(AppError::Storage("RLE varint overflow".into()));
        }
    }
}

/// Map Parquet physical type ID to [`ColumnType`].
pub(crate) fn map_column_type(phys_type: i32) -> ColumnType {
    match phys_type {
        0 => ColumnType::Bool,
        1 | 2 => ColumnType::Int,
        4 | 5 => ColumnType::Float,
        _ => ColumnType::Text,
    }
}

/// Decode `PLAIN`-encoded Parquet values according to `phys_type` and `present`.
pub(crate) fn decode_plain_values(
    phys_type: i32,
    raw: &[u8],
    present: &[bool],
) -> AppResult<ColumnData> {
    match phys_type {
        0 => decode_bools(raw, present),
        1 => decode_i32_as_i64(raw, present),
        2 => decode_i64s(raw, present),
        4 => decode_f32_as_f64(raw, present),
        5 => decode_f64s(raw, present),
        _ => decode_byte_arrays(raw, present),
    }
}

fn decode_bools(raw: &[u8], present: &[bool]) -> AppResult<ColumnData> {
    let mut out = Vec::with_capacity(present.len());
    let mut bit_idx = 0_usize;
    for &p in present {
        if !p {
            out.push(false);
            continue;
        }
        let b = *raw
            .get(bit_idx / 8)
            .ok_or_else(|| AppError::Storage("truncated parquet bool data".into()))?;
        out.push(((b >> (bit_idx % 8)) & 1) == 1);
        bit_idx += 1;
    }
    Ok(ColumnData::Bool(out))
}

fn decode_i32_as_i64(raw: &[u8], present: &[bool]) -> AppResult<ColumnData> {
    let mut out = Vec::with_capacity(present.len());
    let mut pos = 0_usize;
    for &p in present {
        if !p {
            out.push(0);
            continue;
        }
        let s = raw
            .get(pos..pos + 4)
            .ok_or_else(|| AppError::Storage("truncated parquet i32".into()))?;
        out.push(i64::from(i32::from_le_bytes([s[0], s[1], s[2], s[3]])));
        pos += 4;
    }
    Ok(ColumnData::Int(out))
}

fn decode_i64s(raw: &[u8], present: &[bool]) -> AppResult<ColumnData> {
    let mut out = Vec::with_capacity(present.len());
    let mut pos = 0_usize;
    for &p in present {
        if !p {
            out.push(0);
            continue;
        }
        let s = raw
            .get(pos..pos + 8)
            .ok_or_else(|| AppError::Storage("truncated parquet i64".into()))?;
        out.push(i64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]));
        pos += 8;
    }
    Ok(ColumnData::Int(out))
}

fn decode_f32_as_f64(raw: &[u8], present: &[bool]) -> AppResult<ColumnData> {
    let mut out = Vec::with_capacity(present.len());
    let mut pos = 0_usize;
    for &p in present {
        if !p {
            out.push(0.0);
            continue;
        }
        let s = raw
            .get(pos..pos + 4)
            .ok_or_else(|| AppError::Storage("truncated parquet f32".into()))?;
        let v = f64::from(f32::from_le_bytes([s[0], s[1], s[2], s[3]]));
        out.push(if v.is_finite() { v } else { 0.0 });
        pos += 4;
    }
    Ok(ColumnData::Float(out))
}

fn decode_f64s(raw: &[u8], present: &[bool]) -> AppResult<ColumnData> {
    let mut out = Vec::with_capacity(present.len());
    let mut pos = 0_usize;
    for &p in present {
        if !p {
            out.push(0.0);
            continue;
        }
        let s = raw
            .get(pos..pos + 8)
            .ok_or_else(|| AppError::Storage("truncated parquet f64".into()))?;
        let v = f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]);
        out.push(if v.is_finite() { v } else { 0.0 });
        pos += 8;
    }
    Ok(ColumnData::Float(out))
}

fn decode_byte_arrays(raw: &[u8], present: &[bool]) -> AppResult<ColumnData> {
    let mut out = Vec::with_capacity(present.len());
    let mut pos = 0_usize;
    for &p in present {
        if !p {
            out.push(String::new());
            continue;
        }
        let ls = raw
            .get(pos..pos + 4)
            .ok_or_else(|| AppError::Storage("truncated parquet string len".into()))?;
        let len = usize::try_from(u32::from_le_bytes([ls[0], ls[1], ls[2], ls[3]]))
            .map_err(|_| AppError::Storage("parquet string len overflow".into()))?;
        pos += 4;
        let sb = raw
            .get(pos..pos + len)
            .ok_or_else(|| AppError::Storage("truncated parquet string body".into()))?;
        let text = std::str::from_utf8(sb)
            .map_err(|_| AppError::Storage("invalid UTF-8 in parquet string".into()))?;
        out.push(text.to_owned());
        pos += len;
    }
    Ok(ColumnData::Text(out))
}
