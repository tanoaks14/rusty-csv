//! End-to-end RCF storage contract: write → read round-trips and typed errors.
//!
//! Temp files are deterministic per test tag + process id and cleaned up.

use std::path::{Path, PathBuf};

use rusty_csv::domain::cell::ColumnType;
use rusty_csv::domain::schema::{ColumnDef, Schema};
use rusty_csv::domain::table::{ColumnData, Table};
use rusty_csv::error::{AppError, AppResult};
use rusty_csv::storage::{reader, writer};

fn sample_table() -> AppResult<Table> {
    let schema = Schema::new(vec![
        ColumnDef {
            name: "id".to_owned(),
            kind: ColumnType::Int,
        },
        ColumnDef {
            name: "label".to_owned(),
            kind: ColumnType::Text,
        },
        ColumnDef {
            name: "active".to_owned(),
            kind: ColumnType::Bool,
        },
        ColumnDef {
            name: "score".to_owned(),
            kind: ColumnType::Float,
        },
        ColumnDef {
            name: "epoch_day".to_owned(),
            kind: ColumnType::Date,
        },
    ])?;
    Table::new(
        schema,
        vec![
            ColumnData::Int(vec![1, 2, 3]),
            ColumnData::Text(vec![
                "alpha".to_owned(),
                "héllo 🌍".to_owned(),
                String::new(),
            ]),
            ColumnData::Bool(vec![true, false, true]),
            ColumnData::Float(vec![1.5, -2.25, 0.0]),
            ColumnData::Date(vec![0, 19_000, -1]),
        ],
    )
}

fn temp_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rusty-csv-it-{tag}-{}.rcf", std::process::id()))
}

fn cleanup(path: &Path) {
    // Best-effort temp cleanup; removing a missing temp file is harmless.
    let _ = std::fs::remove_file(path);
}

#[test]
fn round_trip_all_column_types() -> AppResult<()> {
    let table = sample_table()?;
    let path = temp_path("roundtrip");
    writer::write_table(&path, &table)?;
    let read_back = reader::read_table(&path)?;
    cleanup(&path);
    assert_eq!(read_back, table);
    Ok(())
}

#[test]
fn single_row_round_trip() -> AppResult<()> {
    let schema = Schema::new(vec![ColumnDef {
        name: "x".to_owned(),
        kind: ColumnType::Int,
    }])?;
    let table = Table::new(schema, vec![ColumnData::Int(vec![-42])])?;
    let path = temp_path("single");
    writer::write_table(&path, &table)?;
    let read_back = reader::read_table(&path)?;
    cleanup(&path);
    assert_eq!(read_back, table);
    Ok(())
}

#[test]
fn large_table_round_trip_smoke() -> AppResult<()> {
    // 100K rows — functional smoke test; real perf lands with criterion benches.
    let n = 100_000usize;
    let schema = Schema::new(vec![
        ColumnDef {
            name: "i".to_owned(),
            kind: ColumnType::Int,
        },
        ColumnDef {
            name: "s".to_owned(),
            kind: ColumnType::Text,
        },
    ])?;
    let table = Table::new(
        schema,
        vec![
            ColumnData::Int((0..100_000i64).collect()),
            ColumnData::Text((0..n).map(|i| format!("row-{i}")).collect()),
        ],
    )?;
    let path = temp_path("large");
    writer::write_table(&path, &table)?;
    let read_back = reader::read_table(&path)?;
    cleanup(&path);
    assert_eq!(read_back.nrows(), n);
    assert_eq!(read_back, table);
    Ok(())
}

#[test]
fn rejects_non_rcf_file() -> AppResult<()> {
    let path = temp_path("badmagic");
    std::fs::write(&path, b"NOTANRCFFILE")?;
    let res = reader::read_table(&path);
    cleanup(&path);
    assert!(matches!(res, Err(AppError::Storage(_))));
    Ok(())
}

#[test]
fn rejects_unsupported_version() -> AppResult<()> {
    let path = temp_path("badversion");
    let mut bytes = b"RCF1".to_vec();
    bytes.extend_from_slice(&2u16.to_le_bytes());
    std::fs::write(&path, &bytes)?;
    let res = reader::read_table(&path);
    cleanup(&path);
    assert!(matches!(res, Err(AppError::Storage(_))));
    Ok(())
}

#[test]
fn rejects_truncated_file() -> AppResult<()> {
    let table = sample_table()?;
    let path = temp_path("truncated");
    writer::write_table(&path, &table)?;
    let full = std::fs::read(&path)?;
    std::fs::write(&path, &full[..full.len() / 2])?;
    let res = reader::read_table(&path);
    cleanup(&path);
    assert!(matches!(res, Err(AppError::Storage(_))));
    Ok(())
}
