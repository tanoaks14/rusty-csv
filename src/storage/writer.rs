//! RCF v1 writer: header, schema, zone maps, then per-column typed chunks.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::domain::table::{ColumnData, Table};
use crate::domain::zone::{chunk_ranges, compute_zone_map};
use crate::error::{AppError, AppResult};
use crate::storage::codec;
use crate::storage::{CHUNK_SIZE, MAGIC, VERSION};

/// Write `table` to `path` as an RCF v1 file using a sibling temporary file,
/// `sync_all()`, and atomic rename so interrupted writes never corrupt `path`.
///
/// # Examples
///
/// ```
/// use rusty_csv::domain::cell::ColumnType;
/// use rusty_csv::domain::schema::{ColumnDef, Schema};
/// use rusty_csv::domain::table::{ColumnData, Table};
/// use rusty_csv::storage::writer;
/// # fn main() -> Result<(), rusty_csv::AppError> {
/// let schema = Schema::new(vec![ColumnDef { name: "n".into(), kind: ColumnType::Int }])?;
/// let table = Table::new(schema, vec![ColumnData::Int(vec![1, 2, 3])])?;
/// let path = std::env::temp_dir().join(format!("rusty-csv-doc-{}.rcf", std::process::id()));
/// writer::write_table(&path, &table)?;
/// let back = rusty_csv::storage::reader::read_table(&path)?;
/// let _ = std::fs::remove_file(&path);
/// assert_eq!(back, table);
/// # Ok(())
/// # }
/// ```
pub fn write_table(path: impl AsRef<Path>, table: &Table) -> AppResult<()> {
    let dest = path.as_ref();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("table.rcf");
    let tmp_name = format!(".{file_name}.{}.{nanos}.tmp", std::process::id());
    let tmp_path = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(
            || std::path::PathBuf::from(&tmp_name),
            |p| p.join(&tmp_name),
        );

    let guard = TempCleanup(tmp_path.clone());
    let file = File::create(&guard.0)?;
    let mut w = BufWriter::new(file);
    write_table_to(&mut w, table)?;
    w.flush()?;
    w.into_inner()
        .map_err(|e| AppError::Storage(format!("flush error: {e}")))?
        .sync_all()?;
    std::fs::rename(&guard.0, dest)?;
    std::mem::forget(guard);
    Ok(())
}

struct TempCleanup(std::path::PathBuf);

impl Drop for TempCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Write `table` as RCF v1 bytes into any [`Write`] sink — a file, an in-memory
/// buffer, or a compressor. The caller owns flushing; the header, schema, zone
/// maps, and chunk sections are written in order.
pub fn write_table_to<W: Write>(w: &mut W, table: &Table) -> AppResult<()> {
    write_header(w, table)?;
    write_schema(w, table)?;
    write_zone_maps(w, table)?;
    let encoded_texts = prepare_text_encodings(table);
    write_col_offsets(w, table, &encoded_texts)?;
    write_chunks(w, table, &encoded_texts)?;
    Ok(())
}

fn write_header<W: Write>(w: &mut W, table: &Table) -> AppResult<()> {
    let ncols = u32::try_from(table.schema().columns().len())
        .map_err(|_| AppError::Storage("column count exceeds u32".to_owned()))?;
    let nrows = u32::try_from(table.nrows())
        .map_err(|_| AppError::Storage("row count exceeds u32".to_owned()))?;
    w.write_all(MAGIC)?;
    w.write_all(&VERSION.to_le_bytes())?;
    w.write_all(&0u16.to_le_bytes())?; // reserved flags
    w.write_all(&ncols.to_le_bytes())?;
    w.write_all(&nrows.to_le_bytes())?;
    Ok(())
}

fn write_schema<W: Write>(w: &mut W, table: &Table) -> AppResult<()> {
    for col in table.schema().columns() {
        let len = u16::try_from(col.name.len())
            .map_err(|_| AppError::Storage("column name exceeds u16".to_owned()))?;
        w.write_all(&len.to_le_bytes())?;
        w.write_all(col.name.as_bytes())?;
        w.write_all(&[col.kind.kind_byte()])?;
    }
    Ok(())
}

fn write_zone_maps<W: Write>(w: &mut W, table: &Table) -> AppResult<()> {
    let ranges = chunk_ranges(table.nrows(), CHUNK_SIZE);
    for col in table.columns() {
        for &(start, len) in &ranges {
            codec::write_zone_map(w, &compute_zone_map(col, start, len))?;
        }
    }
    Ok(())
}

type DictText<'a> = Option<(Vec<&'a str>, Vec<u32>)>;

fn prepare_text_encodings(table: &Table) -> Vec<DictText<'_>> {
    table
        .columns()
        .iter()
        .map(|col| match col {
            ColumnData::Text(values) if values.len() >= 16 => try_dict_encode(values),
            _ => None,
        })
        .collect()
}

fn write_col_offsets<W: Write>(
    w: &mut W,
    table: &Table,
    encoded: &[DictText<'_>],
) -> AppResult<()> {
    let mut offset = 0_u64;
    for (col, dict_opt) in table.columns().iter().zip(encoded.iter()) {
        w.write_all(&offset.to_le_bytes())?;
        let col_len = match col {
            ColumnData::Bool(v) => v.len() as u64,
            ColumnData::Int(v) => (v.len() as u64) * 8,
            ColumnData::Float(v) => (v.len() as u64) * 8,
            ColumnData::Date(v) => (v.len() as u64) * 4,
            ColumnData::Text(v) => {
                if let Some((dict, indices)) = dict_opt {
                    let mut n = 1_u64 + 4_u64 + (indices.len() as u64) * 4;
                    for s in dict {
                        n += 4 + s.len() as u64;
                    }
                    n
                } else {
                    let mut n = 1_u64;
                    for s in v {
                        n += 4 + s.len() as u64;
                    }
                    n
                }
            }
        };
        offset += col_len;
    }
    Ok(())
}

fn write_chunks<W: Write>(w: &mut W, table: &Table, encoded: &[DictText<'_>]) -> AppResult<()> {
    for (col, dict_opt) in table.columns().iter().zip(encoded.iter()) {
        match col {
            ColumnData::Bool(values) => {
                for &flag in values {
                    w.write_all(&[u8::from(flag)])?;
                }
            }
            ColumnData::Int(values) => {
                for &value in values {
                    w.write_all(&value.to_le_bytes())?;
                }
            }
            ColumnData::Float(values) => {
                for &value in values {
                    w.write_all(&value.to_le_bytes())?;
                }
            }
            ColumnData::Date(values) => {
                for &value in values {
                    w.write_all(&value.to_le_bytes())?;
                }
            }
            ColumnData::Text(values) => write_text_column(w, values, dict_opt.as_ref())?,
        }
    }
    Ok(())
}

fn write_text_column<W: Write>(
    w: &mut W,
    values: &[String],
    dict_opt: Option<&(Vec<&str>, Vec<u32>)>,
) -> AppResult<()> {
    if let Some((dict, indices)) = dict_opt {
        w.write_all(&[1u8])?;
        let dlen = u32::try_from(dict.len())
            .map_err(|_| AppError::Storage("dictionary exceeds u32".to_owned()))?;
        w.write_all(&dlen.to_le_bytes())?;
        for s in dict {
            let len = u32::try_from(s.len())
                .map_err(|_| AppError::Storage("text value exceeds u32".to_owned()))?;
            w.write_all(&len.to_le_bytes())?;
            w.write_all(s.as_bytes())?;
        }
        let mut buf = Vec::with_capacity(indices.len() * 4);
        for idx in indices {
            buf.extend_from_slice(&idx.to_le_bytes());
        }
        w.write_all(&buf)?;
        return Ok(());
    }
    w.write_all(&[0u8])?;
    for value in values {
        let len = u32::try_from(value.len())
            .map_err(|_| AppError::Storage("text value exceeds u32".to_owned()))?;
        w.write_all(&len.to_le_bytes())?;
        w.write_all(value.as_bytes())?;
    }
    Ok(())
}

fn try_dict_encode(values: &[String]) -> Option<(Vec<&str>, Vec<u32>)> {
    let cap = values.len() / 2;
    let mut table: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    let mut dict: Vec<&str> = Vec::new();
    let mut indices: Vec<u32> = Vec::with_capacity(values.len());
    for s in values {
        let key = s.as_str();
        let idx = if let Some(&existing) = table.get(key) {
            existing
        } else {
            if dict.len() > cap {
                return None;
            }
            let next = u32::try_from(dict.len()).ok()?;
            dict.push(key);
            table.insert(key, next);
            next
        };
        indices.push(idx);
    }
    Some((dict, indices))
}
