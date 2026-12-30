//! RCF v1 reader: whole-file parse via `std::fs`; `mmap` arrives in a later slice.

use std::io::{Cursor, Read};
use std::path::Path;

use crate::domain::cell::ColumnType;
use crate::domain::schema::{ColumnDef, Schema};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::storage::{MAGIC, MAX_COLUMNS, MAX_VALUE_BYTES, VERSION};

/// Read the RCF v1 file at `path` into a validated [`Table`].
pub fn read_table(path: impl AsRef<Path>) -> AppResult<Table> {
    let bytes = std::fs::read(path)?;
    let mut cursor = Cursor::new(bytes);
    let magic = read_array::<4, _>(&mut cursor)?;
    if &magic != MAGIC {
        return Err(AppError::Storage("bad magic: not an RCF file".to_owned()));
    }
    let version = read_u16(&mut cursor)?;
    if version != VERSION {
        return Err(AppError::Storage(format!(
            "unsupported RCF version {version}"
        )));
    }
    read_u16(&mut cursor)?; // reserved flags
    let ncols = read_u32(&mut cursor)?;
    let nrows = read_u32(&mut cursor)?;
    if ncols == 0 || ncols > MAX_COLUMNS {
        return Err(AppError::Storage(format!(
            "implausible column count {ncols}"
        )));
    }
    let schema = read_schema(&mut cursor, to_usize(ncols)?)?;
    let columns = read_chunks(&mut cursor, &schema, to_usize(nrows)?)?;
    Table::new(schema, columns)
}

fn to_usize(value: u32) -> AppResult<usize> {
    usize::try_from(value)
        .map_err(|_| AppError::Storage(format!("value {value} exceeds platform usize")))
}

fn read_schema<R: Read>(r: &mut R, ncols: usize) -> AppResult<Schema> {
    let mut cols = Vec::with_capacity(ncols);
    for _ in 0..ncols {
        let name_len = read_u16(r)?;
        let name_bytes = read_bytes(r, usize::from(name_len))?;
        let name = String::from_utf8(name_bytes)
            .map_err(|_| AppError::Storage("column name is not valid UTF-8".to_owned()))?;
        let kind = ColumnType::from_kind_byte(read_u8(r)?)?;
        cols.push(ColumnDef { name, kind });
    }
    Schema::new(cols)
}

fn read_chunks<R: Read>(r: &mut R, schema: &Schema, nrows: usize) -> AppResult<Vec<ColumnData>> {
    let mut columns = Vec::with_capacity(schema.columns().len());
    for def in schema.columns() {
        // No preallocation by `nrows`: a corrupt huge row count must fail at
        // EOF, not by attempting a giant allocation.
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
        match read_u8(r)? {
            0 => values.push(false),
            1 => values.push(true),
            other => {
                return Err(AppError::Storage(format!("invalid bool byte {other}")));
            }
        }
    }
    Ok(values)
}

fn read_ints<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<i64>> {
    let mut values = Vec::new();
    for _ in 0..n {
        values.push(read_i64(r)?);
    }
    Ok(values)
}

fn read_floats<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<f64>> {
    let mut values = Vec::new();
    for _ in 0..n {
        values.push(read_f64(r)?);
    }
    Ok(values)
}

fn read_dates<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<i32>> {
    let mut values = Vec::new();
    for _ in 0..n {
        values.push(read_i32(r)?);
    }
    Ok(values)
}

fn read_texts<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<String>> {
    let mut values = Vec::new();
    for _ in 0..n {
        let len = read_u32(r)?;
        let bytes = read_bytes(r, to_usize(len)?)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| AppError::Storage("text value is not valid UTF-8".to_owned()))?;
        values.push(text);
    }
    Ok(values)
}

fn eof_err(e: &std::io::Error) -> AppError {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        AppError::Storage("truncated file".to_owned())
    } else {
        AppError::Storage(e.to_string())
    }
}

fn read_bytes<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<u8>> {
    if n > MAX_VALUE_BYTES {
        return Err(AppError::Storage(format!(
            "value of {n} bytes exceeds {MAX_VALUE_BYTES}-byte cap"
        )));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).map_err(|e| eof_err(&e))?;
    Ok(buf)
}

fn read_array<const N: usize, R: Read>(r: &mut R) -> AppResult<[u8; N]> {
    read_bytes(r, N)?
        .try_into()
        .map_err(|_| AppError::Storage("internal: short read".to_owned()))
}

fn read_u8<R: Read>(r: &mut R) -> AppResult<u8> {
    Ok(read_array::<1, _>(r)?[0])
}

fn read_u16<R: Read>(r: &mut R) -> AppResult<u16> {
    Ok(u16::from_le_bytes(read_array::<2, _>(r)?))
}

fn read_u32<R: Read>(r: &mut R) -> AppResult<u32> {
    Ok(u32::from_le_bytes(read_array::<4, _>(r)?))
}

fn read_i32<R: Read>(r: &mut R) -> AppResult<i32> {
    Ok(i32::from_le_bytes(read_array::<4, _>(r)?))
}

fn read_i64<R: Read>(r: &mut R) -> AppResult<i64> {
    Ok(i64::from_le_bytes(read_array::<8, _>(r)?))
}

fn read_f64<R: Read>(r: &mut R) -> AppResult<f64> {
    Ok(f64::from_le_bytes(read_array::<8, _>(r)?))
}
