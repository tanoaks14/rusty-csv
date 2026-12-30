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
use crate::storage::{CHUNK_SIZE, MAGIC, MAX_COLUMNS, VERSION};

/// Read an entire RCF file back into a [`Table`] using buffered streaming.
pub fn read_table(path: impl AsRef<Path>) -> AppResult<Table> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let (ncols, nrows) = parse_header(&mut reader)?;
    let schema = parse_schema(&mut reader, codec::to_usize(ncols)?)?;
    let ranges = chunk_ranges(nrows, CHUNK_SIZE);
    let _ = parse_zone_maps(&mut reader, codec::to_usize(ncols)?, &ranges)?;
    let columns = parse_chunks(&mut reader, &schema, nrows)?;
    Table::new(schema, columns)
}

/// Read just the per-column zone maps (one [`ZoneMap`] per chunk per column),
/// without materializing column data.
pub fn read_zone_maps(path: impl AsRef<Path>) -> AppResult<Vec<Vec<ZoneMap>>> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let (ncols, nrows) = parse_header(&mut reader)?;
    let _ = parse_schema(&mut reader, codec::to_usize(ncols)?)?;
    let ranges = chunk_ranges(nrows, CHUNK_SIZE);
    parse_zone_maps(&mut reader, codec::to_usize(ncols)?, &ranges)
}

pub(crate) fn parse_header<R: Read>(r: &mut R) -> AppResult<(u32, usize)> {
    let magic = codec::read_array::<4, _>(r)?;
    if &magic != MAGIC {
        return Err(AppError::Storage("bad magic: not an RCF file".to_owned()));
    }
    let version = codec::read_u16(r)?;
    if version != VERSION {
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
    Ok((ncols, codec::to_usize(nrows)?))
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

fn parse_chunks<R: Read>(r: &mut R, schema: &Schema, nrows: usize) -> AppResult<Vec<ColumnData>> {
    let mut columns = Vec::with_capacity(schema.columns().len());
    for def in schema.columns() {
        let column = match def.kind {
            ColumnType::Bool => ColumnData::Bool(read_bools(r, nrows)?),
            ColumnType::Int => ColumnData::Int(read_ints(r, nrows)?),
            ColumnType::Float => ColumnData::Float(read_floats(r, nrows)?),
            ColumnType::Text => ColumnData::Text(read_texts(r, nrows)?),
            ColumnType::Date => ColumnData::Date(read_dates(r, nrows)?),
        };
        columns.push(column);
    }
    Ok(columns)
}

fn read_bools<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<bool>> {
    let mut values = Vec::new();
    for _ in 0..n {
        match codec::read_u8(r)? {
            0 => values.push(false),
            1 => values.push(true),
            other => return Err(AppError::Storage(format!("invalid bool byte {other}"))),
        }
    }
    Ok(values)
}

fn read_ints<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<i64>> {
    let mut values = Vec::new();
    for _ in 0..n {
        values.push(codec::read_i64(r)?);
    }
    Ok(values)
}

fn read_floats<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<f64>> {
    let mut values = Vec::new();
    for _ in 0..n {
        values.push(codec::read_f64(r)?);
    }
    Ok(values)
}

fn read_dates<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<i32>> {
    let mut values = Vec::new();
    for _ in 0..n {
        values.push(codec::read_i32(r)?);
    }
    Ok(values)
}

fn read_texts<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<String>> {
    let mut values = Vec::new();
    for _ in 0..n {
        let len = codec::read_u32(r)?;
        let bytes = codec::read_bytes(r, codec::to_usize(len)?)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::Storage("text value is not valid UTF-8".to_owned()))?;
        values.push(text);
    }
    Ok(values)
}
