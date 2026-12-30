//! Append-only Write-Ahead Log (WAL) for crash-safe cell edits.
//!
//! Frame layout (little-endian):
//! `magic(4 = "WAL1") | payload_len(u32) | fnv1a_checksum(u64) | payload`
//! Payload: `col(u32) | row(u32) | raw_len(u32) | raw_utf8(bytes)`

use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::storage::MAX_VALUE_BYTES;

const WAL_MAGIC: &[u8; 4] = b"WAL1";
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// One durable single-cell edit record stored in the WAL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalEntry {
    pub col: u32,
    pub row: u32,
    pub raw_input: String,
}

/// Append a single edit frame to `wal_path` and `sync_all()` for durability.
pub fn append_edit(wal_path: &Path, entry: &WalEntry) -> AppResult<()> {
    let mut payload = Vec::with_capacity(12 + entry.raw_input.len());
    payload.extend_from_slice(&entry.col.to_le_bytes());
    payload.extend_from_slice(&entry.row.to_le_bytes());
    let raw_len = u32::try_from(entry.raw_input.len())
        .map_err(|_| AppError::Storage("wal entry exceeds u32".to_owned()))?;
    payload.extend_from_slice(&raw_len.to_le_bytes());
    payload.extend_from_slice(entry.raw_input.as_bytes());

    let payload_len = u32::try_from(payload.len())
        .map_err(|_| AppError::Storage("wal payload exceeds u32".to_owned()))?;
    let checksum = fnv1a(&payload);

    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(wal_path)?;
    let mut w = BufWriter::new(file);
    w.write_all(WAL_MAGIC)?;
    w.write_all(&payload_len.to_le_bytes())?;
    w.write_all(&checksum.to_le_bytes())?;
    w.write_all(&payload)?;
    w.flush()?;
    w.into_inner()
        .map_err(|e| AppError::Storage(format!("wal flush error: {e}")))?
        .sync_all()?;
    Ok(())
}

/// Read and checksum-verify all complete frames from `wal_path`.
///
/// A missing WAL returns an empty list; a corrupted frame returns
/// [`AppError::Storage`].
pub fn read_wal(wal_path: &Path) -> AppResult<Vec<WalEntry>> {
    if !wal_path.exists() {
        return Ok(Vec::new());
    }
    let mut reader = BufReader::new(File::open(wal_path)?);
    let mut entries = Vec::new();
    let mut magic = [0u8; 4];
    loop {
        match reader.read(&mut magic) {
            Ok(0) => break,
            Ok(n) if n < 4 => reader.read_exact(&mut magic[n..])?,
            Ok(_) => {}
            Err(e) => return Err(e.into()),
        }
        if &magic != WAL_MAGIC {
            return Err(AppError::Storage("corrupt WAL frame magic".to_owned()));
        }
        entries.push(read_frame_body(&mut reader)?);
    }
    Ok(entries)
}

/// Replay all WAL frames onto `sheet`, returning the number of edits applied.
pub fn replay_wal(wal_path: &Path, sheet: &mut Sheet) -> AppResult<usize> {
    let entries = read_wal(wal_path)?;
    let count = entries.len();
    for e in entries {
        let col = usize::try_from(e.col)
            .map_err(|_| AppError::Storage("wal col exceeds usize".to_owned()))?;
        let row = usize::try_from(e.row)
            .map_err(|_| AppError::Storage("wal row exceeds usize".to_owned()))?;
        sheet.set_cell(col, row, Sheet::parse_input(&e.raw_input));
    }
    Ok(count)
}

/// Remove the WAL file after edits have been checkpointed atomically.
pub fn truncate_wal(wal_path: &Path) -> AppResult<()> {
    if wal_path.exists() {
        std::fs::remove_file(wal_path)?;
    }
    Ok(())
}

fn read_frame_body<R: Read>(r: &mut R) -> AppResult<WalEntry> {
    let mut len_b = [0u8; 4];
    let mut sum_b = [0u8; 8];
    r.read_exact(&mut len_b)?;
    r.read_exact(&mut sum_b)?;
    let payload_len = usize::try_from(u32::from_le_bytes(len_b))
        .map_err(|_| AppError::Storage("wal length overflow".to_owned()))?;
    if !(12..=MAX_VALUE_BYTES).contains(&payload_len) {
        return Err(AppError::Storage(
            "wal payload length out of bounds".to_owned(),
        ));
    }
    let expected = u64::from_le_bytes(sum_b);
    let mut payload = vec![0u8; payload_len];
    r.read_exact(&mut payload)?;
    if fnv1a(&payload) != expected {
        return Err(AppError::Storage("WAL checksum mismatch".to_owned()));
    }
    let col = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let row = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let raw_len = usize::try_from(u32::from_le_bytes([
        payload[8],
        payload[9],
        payload[10],
        payload[11],
    ]))
    .map_err(|_| AppError::Storage("wal raw length overflow".to_owned()))?;
    if 12 + raw_len != payload_len {
        return Err(AppError::Storage("WAL payload framing mismatch".to_owned()));
    }
    let raw_input = String::from_utf8(payload[12..].to_vec())
        .map_err(|_| AppError::Storage("WAL payload is not valid UTF-8".to_owned()))?;
    Ok(WalEntry {
        col,
        row,
        raw_input,
    })
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::{WalEntry, append_edit, read_wal, replay_wal, truncate_wal};
    use crate::domain::sheet::{CellEntry, Sheet};
    use crate::error::AppResult;

    #[test]
    fn wal_appends_replays_detects_corruption_and_truncates() -> AppResult<()> {
        let path = std::env::temp_dir().join(format!("rusty-csv-wal-{}.wal", std::process::id()));
        let _ = std::fs::remove_file(&path);
        append_edit(
            &path,
            &WalEntry {
                col: 0,
                row: 0,
                raw_input: "42".to_owned(),
            },
        )?;
        append_edit(
            &path,
            &WalEntry {
                col: 1,
                row: 0,
                raw_input: "=A1*2".to_owned(),
            },
        )?;
        let mut sheet = Sheet::new(vec!["a".to_owned(), "b".to_owned()], vec![]);
        assert_eq!(replay_wal(&path, &mut sheet)?, 2);
        assert_eq!(
            sheet.get(1, 0),
            Some(&CellEntry::Formula("A1*2".to_owned()))
        );

        // Flip a byte to confirm checksum validation catches corruption.
        let mut raw = std::fs::read(&path)?;
        let last = raw.len() - 1;
        raw[last] ^= 0xFF;
        std::fs::write(&path, raw)?;
        assert!(read_wal(&path).is_err());

        truncate_wal(&path)?;
        assert!(!path.exists());
        Ok(())
    }
}
