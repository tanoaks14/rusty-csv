//! RCF v1 reader: whole-file parse via `std::fs`; `mmap` arrives in a later
//! slice. Zone maps are parsed (and surfaced by [`read_zone_maps`]) so scan
//! slices can decide which chunks to skip.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use crate::domain::cell::ColumnType;
use crate::domain::schema::{ColumnDef, Schema};
use crate::domain::table::{ColumnData, Table};
use crate::domain::zone::{ZoneMap, chunk_ranges};
use crate::error::{AppError, AppResult};
use crate::storage::codec;
use crate::storage::{CHUNK_SIZE, MAGIC, MAX_COLUMNS, VERSION, VERSION_V1, VERSION_V2};

/// Read an entire RCF file back into a [`Table`] using buffered streaming.
pub fn read_table(path: impl AsRef<Path>) -> AppResult<Table> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let (version, ncols, nrows) = parse_header_version(&mut reader)?;
    let schema = parse_schema(&mut reader, codec::to_usize(ncols)?)?;
    let ranges = chunk_ranges(nrows, CHUNK_SIZE);
    let _ = parse_zone_maps(&mut reader, codec::to_usize(ncols)?, &ranges)?;
    let _ = parse_col_offsets(&mut reader, codec::to_usize(ncols)?, version)?;
    let columns = parse_chunks(&mut reader, &schema, nrows, version)?;
    Table::new(schema, columns)
}

/// Read just the per-column zone maps (one [`ZoneMap`] per chunk per column),
/// without materializing column data.
pub fn read_zone_maps(path: impl AsRef<Path>) -> AppResult<Vec<Vec<ZoneMap>>> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let (_, ncols, nrows) = parse_header_version(&mut reader)?;
    let _ = parse_schema(&mut reader, codec::to_usize(ncols)?)?;
    let ranges = chunk_ranges(nrows, CHUNK_SIZE);
    parse_zone_maps(&mut reader, codec::to_usize(ncols)?, &ranges)
}

pub(crate) fn parse_header_version<R: Read>(r: &mut R) -> AppResult<(u16, u32, usize)> {
    let magic = codec::read_array::<4, _>(r)?;
    if &magic != MAGIC {
        return Err(AppError::Storage("bad magic: not an RCF file".to_owned()));
    }
    let version = codec::read_u16(r)?;
    if !matches!(version, VERSION_V1 | VERSION_V2 | VERSION) {
        return Err(AppError::Storage(format!(
            "unsupported RCF version {version}"
        )));
    }
    codec::read_u16(r)?; // reserved flags
    let ncols = codec::read_u32(r)?;
    let nrows = codec::read_u32(r)?;
    if ncols == 0 || ncols > MAX_COLUMNS {
        return Err(AppError::Storage(format!(
            "implausible column count {ncols}"
        )));
    }
    Ok((version, ncols, codec::to_usize(nrows)?))
}

pub(crate) fn parse_schema<R: Read>(r: &mut R, ncols: usize) -> AppResult<Schema> {
    let mut cols = Vec::with_capacity(ncols);
    for _ in 0..ncols {
        let name_len = codec::read_u16(r)?;
        let name_bytes = codec::read_bytes(r, usize::from(name_len))?;
        let name = String::from_utf8(name_bytes)
            .map_err(|_| AppError::Storage("column name is not valid UTF-8".to_owned()))?;
        let kind = ColumnType::from_kind_byte(codec::read_u8(r)?)?;
        cols.push(ColumnDef { name, kind });
    }
    Schema::new(cols)
}

pub(crate) fn parse_zone_maps<R: Read>(
    r: &mut R,
    ncols: usize,
    ranges: &[(usize, usize)],
) -> AppResult<Vec<Vec<ZoneMap>>> {
    let mut out = Vec::with_capacity(ncols);
    for _ in 0..ncols {
        let mut column_maps = Vec::with_capacity(ranges.len());
        for _ in ranges {
            column_maps.push(codec::read_zone_map(r)?);
        }
        out.push(column_maps);
    }
    Ok(out)
}

fn parse_chunks<R: Read>(
    r: &mut R,
    schema: &Schema,
    nrows: usize,
    version: u16,
) -> AppResult<Vec<ColumnData>> {
    let mut columns = Vec::with_capacity(schema.columns().len());
    for def in schema.columns() {
        let column = match def.kind {
            ColumnType::Bool => ColumnData::Bool(read_bools(r, nrows)?),
            ColumnType::Int => ColumnData::Int(read_ints(r, nrows)?),
            ColumnType::Float => ColumnData::Float(read_floats(r, nrows)?),
            ColumnType::Text => ColumnData::Text(read_texts(r, nrows, version)?),
            ColumnType::Date => ColumnData::Date(read_dates(r, nrows)?),
        };
        columns.push(column);
    }
    Ok(columns)
}

fn read_bools<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<bool>> {
    let mut raw = vec![0u8; n];
    r.read_exact(&mut raw)?;
    let mut values = Vec::with_capacity(n);
    for b in raw {
        match b {
            0 => values.push(false),
            1 => values.push(true),
            other => return Err(AppError::Storage(format!("invalid bool byte {other}"))),
        }
    }
    Ok(values)
}

fn read_ints<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<i64>> {
    let bytes = n
        .checked_mul(8)
        .ok_or_else(|| AppError::Storage("int column size overflow".to_owned()))?;
    let mut raw = vec![0u8; bytes];
    r.read_exact(&mut raw)?;
    let mut values = Vec::with_capacity(n);
    for chunk in raw.as_chunks::<8>().0 {
        values.push(i64::from_le_bytes(*chunk));
    }
    Ok(values)
}

fn read_floats<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<f64>> {
    let bytes = n
        .checked_mul(8)
        .ok_or_else(|| AppError::Storage("float column size overflow".to_owned()))?;
    let mut raw = vec![0u8; bytes];
    r.read_exact(&mut raw)?;
    let mut values = Vec::with_capacity(n);
    for chunk in raw.as_chunks::<8>().0 {
        values.push(f64::from_le_bytes(*chunk));
    }
    Ok(values)
}

fn read_dates<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<i32>> {
    let bytes = n
        .checked_mul(4)
        .ok_or_else(|| AppError::Storage("date column size overflow".to_owned()))?;
    let mut raw = vec![0u8; bytes];
    r.read_exact(&mut raw)?;
    let mut values = Vec::with_capacity(n);
    for chunk in raw.as_chunks::<4>().0 {
        values.push(i32::from_le_bytes(*chunk));
    }
    Ok(values)
}

pub(crate) fn parse_col_offsets<R: Read>(
    r: &mut R,
    ncols: usize,
    version: u16,
) -> AppResult<Option<Vec<u64>>> {
    if version < VERSION {
        return Ok(None);
    }
    let bytes = ncols
        .checked_mul(8)
        .ok_or_else(|| AppError::Storage("col offset table overflow".to_owned()))?;
    let mut raw = vec![0u8; bytes];
    r.read_exact(&mut raw)?;
    let mut out = Vec::with_capacity(ncols);
    for chunk in raw.as_chunks::<8>().0 {
        out.push(u64::from_le_bytes(*chunk));
    }
    Ok(Some(out))
}

fn read_texts<R: Read>(r: &mut R, n: usize, version: u16) -> AppResult<Vec<String>> {
    let enc = if version >= VERSION_V2 {
        codec::read_u8(r)?
    } else {
        0
    };
    match enc {
        0 => read_raw_texts(r, n),
        1 => read_dict_texts(r, n),
        other => Err(AppError::Storage(format!(
            "unsupported text encoding tag {other}"
        ))),
    }
}

fn read_raw_texts<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<String>> {
    let mut values = Vec::with_capacity(n);
    for _ in 0..n {
        let len = codec::read_u32(r)?;
        let bytes = codec::read_bytes(r, codec::to_usize(len)?)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::Storage("text value is not valid UTF-8".to_owned()))?;
        values.push(text);
    }
    Ok(values)
}

fn read_dict_texts<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<String>> {
    let dict_len = codec::to_usize(codec::read_u32(r)?)?;
    if dict_len > n {
        return Err(AppError::Storage(format!(
            "dict length {dict_len} exceeds row count {n}"
        )));
    }
    let dict = read_raw_texts(r, dict_len)?;
    let bytes = n
        .checked_mul(4)
        .ok_or_else(|| AppError::Storage("dict index buffer overflow".to_owned()))?;
    let mut raw = vec![0u8; bytes];
    r.read_exact(&mut raw)?;
    let mut values = Vec::with_capacity(n);
    for chunk in raw.as_chunks::<4>().0 {
        let idx = codec::to_usize(u32::from_le_bytes(*chunk))?;
        let s = dict
            .get(idx)
            .ok_or_else(|| AppError::Storage(format!("dict index {idx} out of bounds")))?;
        values.push(s.clone());
    }
    Ok(values)
}
