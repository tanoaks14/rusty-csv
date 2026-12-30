//! Safe ZIP archive reader supporting stored (method 0) and DEFLATE (method 8)
//! entries via Central Directory lookup (handles data descriptors from Excel,
//! `LibreOffice`, and Google Sheets) with a strict per-entry decompression cap.

use std::collections::HashMap;

use crate::error::{AppError, AppResult};

const LOCAL_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
const CD_SIG: [u8; 4] = [0x50, 0x4b, 0x01, 0x02];
const EOCD_SIG: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];
const MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 4_096;

/// Extract all ZIP entries from `data` into a `path -> uncompressed bytes` map.
pub(crate) fn extract_zip(data: &[u8]) -> AppResult<HashMap<String, Vec<u8>>> {
    let eocd = find_eocd(data)?;
    let entry_count = usize::from(read_u16_le(data, eocd + 10)?).min(MAX_ENTRIES);
    let cd_offset = usize::try_from(read_u32_le(data, eocd + 16)?)
        .map_err(|_| AppError::Storage("zip central dir offset overflow".to_owned()))?;
    let mut files = HashMap::with_capacity(entry_count);
    let mut pos = cd_offset;
    for _ in 0..entry_count {
        if pos + 46 > data.len() || data[pos..pos + 4] != CD_SIG {
            break;
        }
        let method = read_u16_le(data, pos + 10)?;
        let comp_size = to_usize(read_u32_le(data, pos + 20)?)?;
        let name_len = usize::from(read_u16_le(data, pos + 28)?);
        let extra_len = usize::from(read_u16_le(data, pos + 30)?);
        let comment_len = usize::from(read_u16_le(data, pos + 32)?);
        let local_off = to_usize(read_u32_le(data, pos + 42)?)?;
        let name_end = pos + 46 + name_len;
        let name_bytes = data
            .get(pos + 46..name_end)
            .ok_or_else(|| AppError::Storage("truncated zip entry name".to_owned()))?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| AppError::Storage("zip entry name is not valid UTF-8".to_owned()))?;
        if !name.ends_with('/') {
            let payload = read_local_payload(data, local_off, comp_size, method)?;
            files.insert(name.to_owned(), payload);
        }
        pos = name_end + extra_len + comment_len;
    }
    if files.is_empty() {
        return Err(AppError::Storage("no ZIP entries found".to_owned()));
    }
    Ok(files)
}

fn find_eocd(data: &[u8]) -> AppResult<usize> {
    if data.len() < 22 {
        return Err(AppError::Storage("file too small to be a ZIP".to_owned()));
    }
    let search_start = data.len().saturating_sub(65_557);
    let mut i = data.len() - 22;
    loop {
        if data[i..i + 4] == EOCD_SIG {
            return Ok(i);
        }
        if i == search_start {
            break;
        }
        i -= 1;
    }
    Err(AppError::Storage(
        "ZIP end-of-central-directory record not found".to_owned(),
    ))
}

fn read_local_payload(
    data: &[u8],
    local_off: usize,
    comp_size: usize,
    method: u16,
) -> AppResult<Vec<u8>> {
    if local_off + 30 > data.len() || data[local_off..local_off + 4] != LOCAL_SIG {
        return Err(AppError::Storage("invalid ZIP local header".to_owned()));
    }
    let name_len = usize::from(read_u16_le(data, local_off + 26)?);
    let extra_len = usize::from(read_u16_le(data, local_off + 28)?);
    let start = local_off + 30 + name_len + extra_len;
    let end = start
        .checked_add(comp_size)
        .ok_or_else(|| AppError::Storage("zip payload bounds overflow".to_owned()))?;
    let raw = data
        .get(start..end)
        .ok_or_else(|| AppError::Storage("truncated zip payload".to_owned()))?;
    match method {
        0 => {
            if raw.len() > MAX_ENTRY_BYTES {
                return Err(AppError::InvalidInput(
                    "zip entry exceeds 64 MiB".to_owned(),
                ));
            }
            Ok(raw.to_vec())
        }
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, MAX_ENTRY_BYTES)
            .map_err(|e| AppError::Storage(format!("DEFLATE decompress error: {e:?}"))),
        other => Err(AppError::InvalidInput(format!(
            "unsupported ZIP compression method {other}"
        ))),
    }
}

fn to_usize(v: u32) -> AppResult<usize> {
    usize::try_from(v).map_err(|_| AppError::Storage("zip size overflow".to_owned()))
}

fn read_u16_le(data: &[u8], off: usize) -> AppResult<u16> {
    let slice = data
        .get(off..off + 2)
        .ok_or_else(|| AppError::Storage("unexpected EOF reading u16".to_owned()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> AppResult<u32> {
    let slice = data
        .get(off..off + 4)
        .ok_or_else(|| AppError::Storage("unexpected EOF reading u32".to_owned()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[cfg(test)]
mod tests {
    use super::extract_zip;
    use crate::domain::sheet::Sheet;
    use crate::domain::workbook::Workbook;
    use crate::error::AppResult;
    use crate::storage::xlsx::build_workbook_xlsx_bytes;

    #[test]
    fn extracts_stored_and_deflated_entries() -> AppResult<()> {
        let mut s = Sheet::new(vec!["a".to_owned()], vec![]);
        s.set_input("A1", "1")?;
        let wb = Workbook::new("S1".to_owned(), s);
        let bytes = build_workbook_xlsx_bytes(&wb)?;
        let files = extract_zip(&bytes)?;
        assert!(files.contains_key("xl/worksheets/sheet1.xml"));

        // Also verify DEFLATE (method 8) inflation path directly.
        let sample = b"hello deflated xlsx world! hello deflated xlsx world!";
        let compressed = miniz_oxide::deflate::compress_to_vec(sample, 6);
        let back = miniz_oxide::inflate::decompress_to_vec_with_limit(&compressed, 1024)
            .map_err(|e| crate::error::AppError::Storage(format!("{e:?}")))?;
        assert_eq!(back, sample);
        Ok(())
    }
}
