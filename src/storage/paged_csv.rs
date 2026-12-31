//! Out-of-core paged CSV reader using a sparse byte-offset checkpoint index.
//!
//! Scans a huge CSV once with a 64 KiB `BufReader` to record byte offsets every
//! [`STRIDE`] non-empty data rows. Page reads seek straight to the nearest
//! checkpoint and parse only the requested slice, keeping memory usage tiny
//! even on 10M–50M+ row files.

use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::domain::sheet::Sheet;
use crate::error::{AppError, AppResult};
use crate::storage::csv::parse_csv;

/// Number of non-empty data rows between sparse byte-offset checkpoints.
pub const STRIDE: usize = 1_024;

/// Hard cap on rows parsed per single [`PagedCsvIndex::read_page`] call.
pub const MAX_PAGE_ROWS: usize = 10_000;

/// Sparse byte-offset index for random-access paged reads of a large CSV.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagedCsvIndex {
    pub path: PathBuf,
    pub headers: Vec<String>,
    pub total_rows: usize,
    pub checkpoints: Vec<u64>,
    pub file_bytes: u64,
}

impl PagedCsvIndex {
    /// Build a sparse checkpoint index in a single streaming pass.
    pub fn build_index(path: &Path) -> AppResult<Self> {
        let file = File::open(path)?;
        let file_bytes = file.metadata()?.len();
        let mut reader = BufReader::with_capacity(64 * 1024, file);
        let mut line = String::new();
        let header_bytes = reader.read_line(&mut line)?;
        if header_bytes == 0 {
            return Err(AppError::InvalidInput("csv file is empty".to_owned()));
        }
        let headers = parse_csv(&line)?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::InvalidInput("csv has no header row".to_owned()))?;

        let mut pos = u64::try_from(header_bytes).unwrap_or(0);
        let mut total_rows = 0_usize;
        let mut checkpoints = Vec::new();
        loop {
            line.clear();
            let read = reader.read_line(&mut line)?;
            if read == 0 {
                break;
            }
            if !line.trim().is_empty() {
                if total_rows.is_multiple_of(STRIDE) {
                    checkpoints.push(pos);
                }
                total_rows += 1;
            }
            pos = pos.saturating_add(u64::try_from(read).unwrap_or(0));
        }
        Ok(Self {
            path: path.to_path_buf(),
            headers,
            total_rows,
            checkpoints,
            file_bytes,
        })
    }

    /// Seek to the nearest checkpoint and parse up to `limit` rows starting at
    /// 0-based `start_row`.
    pub fn read_page(&self, start_row: usize, limit: usize) -> AppResult<Vec<Vec<String>>> {
        let capped = limit.min(MAX_PAGE_ROWS);
        if capped == 0 || start_row >= self.total_rows || self.checkpoints.is_empty() {
            return Ok(Vec::new());
        }
        let ckpt_idx = (start_row / STRIDE).min(self.checkpoints.len() - 1);
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(self.checkpoints[ckpt_idx]))?;
        let mut reader = BufReader::with_capacity(64 * 1024, file);
        let mut line = String::new();
        let mut cur_row = ckpt_idx * STRIDE;
        let mut rows = Vec::with_capacity(capped.min(1_024));
        while rows.len() < capped {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            if line.trim().is_empty() {
                continue;
            }
            if cur_row >= start_row
                && let Some(parsed) = parse_csv(&line)?.into_iter().next()
            {
                rows.push(parsed);
            }
            cur_row += 1;
        }
        Ok(rows)
    }

    /// Read a page and convert its rows into an editable [`Sheet`].
    pub fn page_to_sheet(&self, start_row: usize, limit: usize) -> AppResult<Sheet> {
        let raw_rows = self.read_page(start_row, limit)?;
        let mut rows = Vec::with_capacity(raw_rows.len());
        for raw_row in raw_rows {
            rows.push(
                raw_row
                    .into_iter()
                    .map(|s| Sheet::parse_input(&s))
                    .collect(),
            );
        }
        Ok(Sheet::new(self.headers.clone(), rows))
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::path::PathBuf;

    use super::{PagedCsvIndex, STRIDE};
    use crate::error::AppResult;

    struct TempCsv(PathBuf);

    impl Drop for TempCsv {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn builds_sparse_index_and_reads_head_mid_tail_and_oob_pages() -> AppResult<()> {
        let path = std::env::temp_dir().join(format!("rusty-csv-paged-{}.csv", std::process::id()));
        let mut buf = String::from("id,region,price\n");
        let total = 3_500_usize;
        for i in 1..=total {
            let _ = writeln!(buf, "{i},North,{}.5", i * 2);
        }
        std::fs::write(&path, buf)?;
        let _guard = TempCsv(path.clone());

        let idx = PagedCsvIndex::build_index(&path)?;
        assert_eq!(idx.headers, vec!["id", "region", "price"]);
        assert_eq!(idx.total_rows, total);
        assert_eq!(idx.checkpoints.len(), total.div_ceil(STRIDE));

        let head = idx.read_page(0, 3)?;
        assert_eq!(head.len(), 3);
        assert_eq!(head[0][0], "1");

        let mid = idx.read_page(2_500, 4)?;
        assert_eq!(mid.len(), 4);
        assert_eq!(mid[0][0], "2501");
        assert_eq!(mid[3][0], "2504");

        let tail = idx.read_page(3_498, 10)?;
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[1][0], "3500");

        let oob = idx.read_page(4_000, 5)?;
        assert_eq!(oob, Vec::<Vec<String>>::new());

        let sheet = idx.page_to_sheet(1_024, 5)?;
        assert_eq!(sheet.nrows(), 5);
        Ok(())
    }
}
