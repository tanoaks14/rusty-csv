//! Streaming CSV reader for inspecting huge files with bounded memory.
//!
//! Uses `BufReader::read_line` so only the requested row window is held in RAM.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::error::{AppError, AppResult};
use crate::storage::csv::parse_csv;

/// Result of reading a bounded row window from a large CSV file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvWindow {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
}

/// Stream `path` line by line, returning the header plus rows
/// `[offset .. offset + limit)` and the total data-row count without buffering
/// the whole file in memory.
pub fn read_csv_window(path: &Path, offset: usize, limit: usize) -> AppResult<CsvWindow> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(AppError::InvalidInput("csv file is empty".to_owned()));
    }
    let headers = parse_csv(&line)?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::InvalidInput("csv has no header row".to_owned()))?;

    let mut rows = Vec::with_capacity(limit.min(1024));
    let mut total_rows = 0usize;
    let end = offset.saturating_add(limit);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        if total_rows >= offset
            && total_rows < end
            && let Some(parsed) = parse_csv(&line)?.into_iter().next()
        {
            rows.push(parsed);
        }
        total_rows += 1;
    }
    Ok(CsvWindow {
        headers,
        rows,
        total_rows,
    })
}

/// Count data rows (excluding header and blank lines) in a CSV file via streaming.
pub fn count_csv_rows(path: &Path) -> AppResult<usize> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(0);
    }
    let mut count = 0usize;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if !line.trim().is_empty() {
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::{count_csv_rows, read_csv_window};
    use crate::error::AppResult;

    #[test]
    fn streams_requested_window_and_counts_rows() -> AppResult<()> {
        let path =
            std::env::temp_dir().join(format!("rusty-csv-stream-{}.csv", std::process::id()));
        let mut text = String::from("id,name\n");
        for i in 1..=20 {
            use std::fmt::Write as _;
            let _ = writeln!(text, "{i},row{i}");
        }
        std::fs::write(&path, text)?;
        let win = read_csv_window(&path, 5, 3)?;
        let count = count_csv_rows(&path)?;
        let _ = std::fs::remove_file(&path);

        assert_eq!(win.headers, vec!["id", "name"]);
        assert_eq!(win.rows.len(), 3);
        assert_eq!(win.rows[0], vec!["6", "row6"]);
        assert_eq!(win.total_rows, 20);
        assert_eq!(count, 20);
        Ok(())
    }
}
