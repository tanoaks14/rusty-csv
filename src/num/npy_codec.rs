//! Low-level `.npy` binary payload and header dictionary codec.

use crate::error::{AppError, AppResult};
use crate::num::npy::ArrayData;

pub(crate) fn encode_payload(data: &ArrayData, out: &mut Vec<u8>) {
    match data {
        ArrayData::F64(v) => v
            .iter()
            .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
        ArrayData::I64(v) => v
            .iter()
            .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
        ArrayData::F32(v) => v
            .iter()
            .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
        ArrayData::I32(v) => v
            .iter()
            .for_each(|x| out.extend_from_slice(&x.to_le_bytes())),
        ArrayData::Bool(v) => v.iter().for_each(|&b| out.push(u8::from(b))),
    }
}

pub(crate) fn decode_payload(descr: &str, raw: &[u8], count: usize) -> AppResult<ArrayData> {
    match descr {
        "<f8" | "=f8" => Ok(ArrayData::F64(decode_chunks::<8, _>(
            raw,
            count,
            f64::from_le_bytes,
        )?)),
        "<i8" | "=i8" => Ok(ArrayData::I64(decode_chunks::<8, _>(
            raw,
            count,
            i64::from_le_bytes,
        )?)),
        "<f4" | "=f4" => Ok(ArrayData::F32(decode_chunks::<4, _>(
            raw,
            count,
            f32::from_le_bytes,
        )?)),
        "<i4" | "=i4" => Ok(ArrayData::I32(decode_chunks::<4, _>(
            raw,
            count,
            i32::from_le_bytes,
        )?)),
        "|b1" => {
            let need = check_len(raw, count, 1)?;
            Ok(ArrayData::Bool(
                raw[..need].iter().map(|&b| b != 0).collect(),
            ))
        }
        other => Err(AppError::InvalidInput(format!(
            "unsupported .npy dtype '{other}'"
        ))),
    }
}

fn decode_chunks<const N: usize, T>(
    raw: &[u8],
    count: usize,
    convert: fn([u8; N]) -> T,
) -> AppResult<Vec<T>> {
    let need = check_len(raw, count, N)?;
    Ok(raw[..need]
        .as_chunks::<N>()
        .0
        .iter()
        .copied()
        .map(convert)
        .collect())
}

pub(crate) fn extract_quoted<'a>(hdr: &'a str, key: &str) -> Option<&'a str> {
    let start = hdr.find(key)? + key.len();
    let rest = hdr[start..].trim_start().strip_prefix(':')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let body = &rest[1..];
    let end = body.find(quote)?;
    Some(&body[..end])
}

pub(crate) fn parse_shape(hdr: &str) -> AppResult<Vec<usize>> {
    let start = hdr
        .find("'shape'")
        .ok_or_else(|| AppError::Storage("missing shape in .npy header".to_owned()))?;
    let rest = &hdr[start..];
    let lp = rest
        .find('(')
        .ok_or_else(|| AppError::Storage("missing '(' in shape".to_owned()))?;
    let rp = rest[lp..]
        .find(')')
        .ok_or_else(|| AppError::Storage("missing ')' in shape".to_owned()))?;
    let inner = rest[lp + 1..lp + rp].trim();
    if inner.is_empty() {
        return Ok(vec![1]);
    }
    inner
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse::<usize>()
                .map_err(|_| AppError::Storage(format!("invalid shape dim '{s}'")))
        })
        .collect()
}

fn check_len(raw: &[u8], count: usize, elem: usize) -> AppResult<usize> {
    let need = count
        .checked_mul(elem)
        .ok_or_else(|| AppError::Storage(".npy payload size overflow".to_owned()))?;
    if raw.len() < need {
        return Err(AppError::Storage("truncated .npy payload".to_owned()));
    }
    Ok(need)
}
