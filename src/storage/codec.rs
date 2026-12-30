//! Little-endian binary primitives for RCF, plus [`Bound`] / [`ZoneMap`]
//! serialization shared by the writer and the reader.
//!
//! All integers are little-endian. [`Bound`] is a tagged union: a one-byte tag
//! followed by its payload. Tags: `0` Bool, `1` Int, `2` Float, `3` Text,
//! `4` Date, `5` Empty.

use std::io::{Read, Write};

use crate::domain::zone::{Bound, ZoneMap};
use crate::error::{AppError, AppResult};
use crate::storage::MAX_VALUE_BYTES;

const BOUND_BOOL: u8 = 0;
const BOUND_INT: u8 = 1;
const BOUND_FLOAT: u8 = 2;
const BOUND_TEXT: u8 = 3;
const BOUND_DATE: u8 = 4;
const BOUND_EMPTY: u8 = 5;

// --- write primitives ---

pub fn write_u8<W: Write>(w: &mut W, v: u8) -> AppResult<()> {
    w.write_all(&[v])?;
    Ok(())
}

pub fn write_u16<W: Write>(w: &mut W, v: u16) -> AppResult<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

pub fn write_u32<W: Write>(w: &mut W, v: u32) -> AppResult<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

pub fn write_u64<W: Write>(w: &mut W, v: u64) -> AppResult<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

pub fn write_i32<W: Write>(w: &mut W, v: i32) -> AppResult<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

pub fn write_i64<W: Write>(w: &mut W, v: i64) -> AppResult<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

pub fn write_f64<W: Write>(w: &mut W, v: f64) -> AppResult<()> {
    w.write_all(&v.to_le_bytes())?;
    Ok(())
}

pub fn write_bytes<W: Write>(w: &mut W, bytes: &[u8]) -> AppResult<()> {
    w.write_all(bytes)?;
    Ok(())
}

// --- read primitives ---

pub fn to_usize(value: u32) -> AppResult<usize> {
    usize::try_from(value)
        .map_err(|_| AppError::Storage(format!("value {value} exceeds platform usize")))
}

fn eof_err(e: &std::io::Error) -> AppError {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        AppError::Storage("truncated file".to_owned())
    } else {
        AppError::Storage(e.to_string())
    }
}

pub fn read_bytes<R: Read>(r: &mut R, n: usize) -> AppResult<Vec<u8>> {
    if n > MAX_VALUE_BYTES {
        return Err(AppError::Storage(format!(
            "value of {n} bytes exceeds {MAX_VALUE_BYTES}-byte cap"
        )));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).map_err(|e| eof_err(&e))?;
    Ok(buf)
}

pub fn read_array<const N: usize, R: Read>(r: &mut R) -> AppResult<[u8; N]> {
    read_bytes(r, N)?
        .try_into()
        .map_err(|_| AppError::Storage("internal: short read".to_owned()))
}

pub fn read_u8<R: Read>(r: &mut R) -> AppResult<u8> {
    Ok(read_array::<1, _>(r)?[0])
}

pub fn read_u16<R: Read>(r: &mut R) -> AppResult<u16> {
    Ok(u16::from_le_bytes(read_array::<2, _>(r)?))
}

pub fn read_u32<R: Read>(r: &mut R) -> AppResult<u32> {
    Ok(u32::from_le_bytes(read_array::<4, _>(r)?))
}

pub fn read_u64<R: Read>(r: &mut R) -> AppResult<u64> {
    Ok(u64::from_le_bytes(read_array::<8, _>(r)?))
}

pub fn read_i32<R: Read>(r: &mut R) -> AppResult<i32> {
    Ok(i32::from_le_bytes(read_array::<4, _>(r)?))
}

pub fn read_i64<R: Read>(r: &mut R) -> AppResult<i64> {
    Ok(i64::from_le_bytes(read_array::<8, _>(r)?))
}

pub fn read_f64<R: Read>(r: &mut R) -> AppResult<f64> {
    Ok(f64::from_le_bytes(read_array::<8, _>(r)?))
}

// --- Bound codec ---

pub fn write_bound<W: Write>(w: &mut W, b: &Bound) -> AppResult<()> {
    match b {
        Bound::Bool(v) => {
            write_u8(w, BOUND_BOOL)?;
            write_u8(w, u8::from(*v))?;
        }
        Bound::Int(v) => {
            write_u8(w, BOUND_INT)?;
            write_i64(w, *v)?;
        }
        Bound::Float(v) => {
            write_u8(w, BOUND_FLOAT)?;
            write_f64(w, *v)?;
        }
        Bound::Text(v) => {
            write_u8(w, BOUND_TEXT)?;
            let len = u32::try_from(v.len())
                .map_err(|_| AppError::Storage("bound text exceeds u32".to_owned()))?;
            write_u32(w, len)?;
            write_bytes(w, v.as_bytes())?;
        }
        Bound::Date(v) => {
            write_u8(w, BOUND_DATE)?;
            write_i32(w, *v)?;
        }
        Bound::Empty => write_u8(w, BOUND_EMPTY)?,
    }
    Ok(())
}

pub fn read_bound<R: Read>(r: &mut R) -> AppResult<Bound> {
    match read_u8(r)? {
        BOUND_BOOL => Ok(Bound::Bool(read_u8(r)? != 0)),
        BOUND_INT => Ok(Bound::Int(read_i64(r)?)),
        BOUND_FLOAT => Ok(Bound::Float(read_f64(r)?)),
        BOUND_TEXT => {
            let len = read_u32(r)?;
            let bytes = read_bytes(r, to_usize(len)?)?;
            String::from_utf8(bytes)
                .map(Bound::Text)
                .map_err(|_| AppError::Storage("bound text is not valid UTF-8".to_owned()))
        }
        BOUND_DATE => Ok(Bound::Date(read_i32(r)?)),
        BOUND_EMPTY => Ok(Bound::Empty),
        other => Err(AppError::Storage(format!("unknown bound tag {other}"))),
    }
}

// --- ZoneMap codec ---

pub fn write_zone_map<W: Write>(w: &mut W, z: &ZoneMap) -> AppResult<()> {
    write_bound(w, &z.min)?;
    write_bound(w, &z.max)?;
    write_u64(w, z.null_count)
}

pub fn read_zone_map<R: Read>(r: &mut R) -> AppResult<ZoneMap> {
    let min = read_bound(r)?;
    let max = read_bound(r)?;
    let null_count = read_u64(r)?;
    Ok(ZoneMap {
        min,
        max,
        null_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip_bound(b: &Bound) -> AppResult<Bound> {
        let mut buf = Vec::new();
        write_bound(&mut buf, b)?;
        let mut cursor = std::io::Cursor::new(buf);
        read_bound(&mut cursor)
    }

    #[test]
    fn round_trip_all_bound_variants() -> AppResult<()> {
        for b in [
            Bound::Bool(true),
            Bound::Bool(false),
            Bound::Int(-42),
            Bound::Float(3.5),
            Bound::Text("hi".to_owned()),
            Bound::Date(1_900_000),
            Bound::Empty,
        ] {
            assert_eq!(round_trip_bound(&b)?, b);
        }
        Ok(())
    }

    #[test]
    fn round_trip_zone_map() -> AppResult<()> {
        let z = ZoneMap {
            min: Bound::Int(1),
            max: Bound::Int(9),
            null_count: 7,
        };
        let mut buf = Vec::new();
        write_zone_map(&mut buf, &z)?;
        let mut cursor = std::io::Cursor::new(buf);
        assert_eq!(read_zone_map(&mut cursor)?, z);
        Ok(())
    }

    #[test]
    fn rejects_unknown_bound_tag() {
        let mut cursor = std::io::Cursor::new(vec![99u8]);
        assert!(read_bound(&mut cursor).is_err());
    }

    #[test]
    fn primitives_round_trip() -> AppResult<()> {
        let mut buf = Vec::new();
        write_u16(&mut buf, 7)?;
        write_u32(&mut buf, 70_000)?;
        write_i64(&mut buf, -5)?;
        write_f64(&mut buf, 1.5)?;
        let mut cursor = std::io::Cursor::new(buf);
        assert_eq!(read_u16(&mut cursor)?, 7);
        assert_eq!(read_u32(&mut cursor)?, 70_000);
        assert_eq!(read_i64(&mut cursor)?, -5);
        assert_eq!(read_f64(&mut cursor)?, 1.5);
        Ok(())
    }
}
