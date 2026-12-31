//! Zero-dependency `NumPy` v1.0 `.npy` and `.npz` reader/writer.
//!
//! Interoperates directly with `numpy.load` / `numpy.save` / `numpy.savez`
//! for contiguous C-order `<f8`, `<i8`, `<f4`, `<i4`, and `|b1` arrays.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::error::{AppError, AppResult};
use crate::num::npy_codec::{decode_payload, encode_payload, extract_quoted, parse_shape};
use crate::storage::xlsx::build_stored_zip;
use crate::storage::zip_read::extract_zip;

const NPY_MAGIC: &[u8; 6] = b"\x93NUMPY";
const MAX_NPY_BYTES: u64 = 512 * 1024 * 1024;

/// Typed payload stored inside an [`NpyArray`].
#[derive(Debug, Clone, PartialEq)]
pub enum ArrayData {
    F64(Vec<f64>),
    I64(Vec<i64>),
    F32(Vec<f32>),
    I32(Vec<i32>),
    Bool(Vec<bool>),
}

impl ArrayData {
    /// Convert any numeric/bool array to contiguous `f64` values.
    pub fn to_f64_vec(&self) -> Vec<f64> {
        match self {
            Self::F64(v) => v.clone(),
            Self::F32(v) => v.iter().copied().map(f64::from).collect(),
            Self::I32(v) => v.iter().copied().map(f64::from).collect(),
            Self::I64(v) => v
                .iter()
                .copied()
                .map(|x| {
                    // ALLOW: numeric ML/NumPy conversion uses f64.
                    #[allow(clippy::cast_precision_loss)]
                    {
                        x as f64
                    }
                })
                .collect(),
            Self::Bool(v) => v.iter().map(|&b| if b { 1.0 } else { 0.0 }).collect(),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::F64(v) => v.len(),
            Self::I64(v) => v.len(),
            Self::F32(v) => v.len(),
            Self::I32(v) => v.len(),
            Self::Bool(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    const fn descr(&self) -> &'static str {
        match self {
            Self::F64(_) => "<f8",
            Self::I64(_) => "<i8",
            Self::F32(_) => "<f4",
            Self::I32(_) => "<i4",
            Self::Bool(_) => "|b1",
        }
    }
}

/// A dense C-order `NumPy` array with shape and typed data.
#[derive(Debug, Clone, PartialEq)]
pub struct NpyArray {
    pub shape: Vec<usize>,
    pub data: ArrayData,
}

impl NpyArray {
    /// Construct a 1D `f64` array.
    pub fn f64_1d(vals: Vec<f64>) -> Self {
        let len = vals.len();
        Self {
            shape: vec![len],
            data: ArrayData::F64(vals),
        }
    }

    /// Construct a 2D row-major `f64` matrix (`rows x cols`).
    pub fn f64_2d(rows: usize, cols: usize, vals: Vec<f64>) -> AppResult<Self> {
        if rows.checked_mul(cols) != Some(vals.len()) {
            return Err(AppError::InvalidInput(format!(
                "shape ({rows}, {cols}) does not match {} elements",
                vals.len()
            )));
        }
        Ok(Self {
            shape: vec![rows, cols],
            data: ArrayData::F64(vals),
        })
    }

    /// Encode this array as `NumPy` v1.0 `.npy` bytes.
    pub fn to_bytes(&self) -> AppResult<Vec<u8>> {
        let shape_str = match self.shape.as_slice() {
            [n] => format!("({n},)"),
            dims => {
                let parts: Vec<String> = dims.iter().map(usize::to_string).collect();
                format!("({})", parts.join(", "))
            }
        };
        let mut dict = format!(
            "{{'descr': '{}', 'fortran_order': False, 'shape': {shape_str}, }}",
            self.data.descr()
        );
        let base = 10 + dict.len() + 1;
        let pad = (64 - (base % 64)) % 64;
        for _ in 0..pad {
            dict.push(' ');
        }
        dict.push('\n');
        let hlen = u16::try_from(dict.len())
            .map_err(|_| AppError::Storage("npy header exceeds u16".to_owned()))?;
        let mut out = Vec::with_capacity(10 + dict.len() + self.data.len() * 8);
        out.extend_from_slice(NPY_MAGIC);
        out.extend_from_slice(&[1, 0]);
        out.extend_from_slice(&hlen.to_le_bytes());
        out.extend_from_slice(dict.as_bytes());
        encode_payload(&self.data, &mut out);
        Ok(out)
    }

    /// Decode a `NumPy` v1.0/v2.0 `.npy` byte slice.
    pub fn from_bytes(bytes: &[u8]) -> AppResult<Self> {
        if bytes.len() < 10 || &bytes[..6] != NPY_MAGIC {
            return Err(AppError::Storage("bad magic: not a .npy file".to_owned()));
        }
        let major = bytes[6];
        let (hlen, hdr_start) = match major {
            1 => (usize::from(u16::from_le_bytes([bytes[8], bytes[9]])), 10),
            2 if bytes.len() >= 12 => {
                let h = usize::try_from(u32::from_le_bytes([
                    bytes[8], bytes[9], bytes[10], bytes[11],
                ]))
                .map_err(|_| AppError::Storage("npy v2 header overflow".to_owned()))?;
                (h, 12)
            }
            _ => {
                return Err(AppError::Storage(format!(
                    "unsupported .npy version {major}"
                )));
            }
        };
        let hdr = std::str::from_utf8(
            bytes
                .get(hdr_start..hdr_start + hlen)
                .ok_or_else(|| AppError::Storage("truncated .npy header".to_owned()))?,
        )
        .map_err(|_| AppError::Storage(".npy header is not UTF-8".to_owned()))?;
        if hdr.contains("'fortran_order': True") {
            return Err(AppError::InvalidInput(
                "Fortran-order .npy arrays are not yet supported".to_owned(),
            ));
        }
        let descr = extract_quoted(hdr, "'descr'")
            .ok_or_else(|| AppError::Storage("missing descr in .npy header".to_owned()))?;
        let shape = parse_shape(hdr)?;
        let count = shape
            .iter()
            .try_fold(1_usize, |acc, &d| acc.checked_mul(d))
            .ok_or_else(|| AppError::Storage(".npy shape overflow".to_owned()))?;
        let raw = bytes
            .get(hdr_start + hlen..)
            .ok_or_else(|| AppError::Storage("truncated .npy payload".to_owned()))?;
        Ok(Self {
            shape,
            data: decode_payload(descr, raw, count)?,
        })
    }
}

/// Write an [`NpyArray`] to `path`.
pub fn write_npy(path: impl AsRef<Path>, arr: &NpyArray) -> AppResult<()> {
    let bytes = arr.to_bytes()?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&bytes)?;
    w.flush()?;
    Ok(())
}

/// Read an [`NpyArray`] from `path` (capped at 512 MiB).
pub fn read_npy(path: impl AsRef<Path>) -> AppResult<NpyArray> {
    let buf = read_capped_npy(path.as_ref())?;
    NpyArray::from_bytes(&buf)
}

/// Write named [`NpyArray`]s into a `NumPy` `.npz` archive (stored ZIP).
pub fn write_npz(path: impl AsRef<Path>, arrays: &[(&str, &NpyArray)]) -> AppResult<()> {
    let mut entries = Vec::with_capacity(arrays.len());
    for &(name, arr) in arrays {
        entries.push((format!("{name}.npy"), arr.to_bytes()?));
    }
    let zip = build_stored_zip(&entries)?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&zip)?;
    w.flush()?;
    Ok(())
}

/// Read all `.npy` arrays from a `NumPy` `.npz` archive (stored or DEFLATE).
pub fn read_npz(path: impl AsRef<Path>) -> AppResult<HashMap<String, NpyArray>> {
    let buf = read_capped_npy(path.as_ref())?;
    let entries = extract_zip(&buf)?;
    let mut out = HashMap::new();
    for (fname, raw) in entries {
        if let Some(stem) = fname.strip_suffix(".npy") {
            out.insert(stem.to_owned(), NpyArray::from_bytes(&raw)?);
        }
    }
    Ok(out)
}

fn read_capped_npy(path: &Path) -> AppResult<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_NPY_BYTES {
        return Err(AppError::InvalidInput(
            "NumPy file exceeds 512 MiB limit".to_owned(),
        ));
    }
    let mut reader = BufReader::new(File::open(path)?).take(MAX_NPY_BYTES + 1);
    let mut buf = Vec::new();
    reader.read_to_end(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::{ArrayData, NpyArray};
    use crate::error::AppResult;

    #[test]
    fn round_trips_1d_and_2d_npy_arrays() -> AppResult<()> {
        let a1 = NpyArray::f64_1d(vec![1.5, 2.5, -3.0]);
        let b1 = a1.to_bytes()?;
        assert_eq!(b1.len() % 8, 0);
        assert_eq!(NpyArray::from_bytes(&b1)?, a1);

        let a2 = NpyArray::f64_2d(2, 3, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0])?;
        assert_eq!(NpyArray::from_bytes(&a2.to_bytes()?)?, a2);

        let ints = NpyArray {
            shape: vec![2],
            data: ArrayData::I64(vec![10, 20]),
        };
        assert_eq!(
            NpyArray::from_bytes(&ints.to_bytes()?)?.data.to_f64_vec(),
            vec![10.0, 20.0]
        );
        Ok(())
    }
}
