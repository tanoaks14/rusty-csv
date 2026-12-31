//! End-to-end RCF storage contract: write → read round-trips and typed errors.
//!
//! Temp files are deterministic per test tag + process id and cleaned up.

use std::path::{Path, PathBuf};

use rusty_csv::domain::cell::ColumnType;
use rusty_csv::domain::schema::{ColumnDef, Schema};
use rusty_csv::domain::table::{ColumnData, Table};
use rusty_csv::domain::zone::Bound;
use rusty_csv::error::{AppError, AppResult};
use rusty_csv::storage::{CHUNK_SIZE, reader, writer};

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

struct TempFile(std::path::PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn round_trip_all_column_types() -> AppResult<()> {
    let table = sample_table()?;
    let guard = TempFile(temp_path("roundtrip"));
    writer::write_table(&guard.0, &table)?;
    let read_back = reader::read_table(&guard.0)?;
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

#[test]
fn zone_maps_split_large_column_into_chunks() -> AppResult<()> {
    // 100_000 rows > CHUNK_SIZE, so the single Int column must split into 2
    // chunks, each with its own min/max zone map. Fails if chunking is dropped.
    let total: i64 = 100_000;
    let values: Vec<i64> = (0..total).collect();
    let schema = Schema::new(vec![ColumnDef {
        name: "i".to_owned(),
        kind: ColumnType::Int,
    }])?;
    let table = Table::new(schema, vec![ColumnData::Int(values)])?;
    let path = temp_path("zonemaps");
    writer::write_table(&path, &table)?;
    let zone_maps = reader::read_zone_maps(&path)?;
    cleanup(&path);

    let chunk = i64::try_from(CHUNK_SIZE).map_err(|e| AppError::Storage(e.to_string()))?;
    assert_eq!(zone_maps.len(), 1, "one column");
    assert_eq!(zone_maps[0].len(), 2, "100_000 rows split into 2 chunks");
    assert_eq!(zone_maps[0][0].min, Bound::Int(0));
    assert_eq!(zone_maps[0][0].max, Bound::Int(chunk - 1));
    assert_eq!(zone_maps[0][1].min, Bound::Int(chunk));
    assert_eq!(zone_maps[0][1].max, Bound::Int(total - 1));
    assert_eq!(zone_maps[0][0].null_count, 0);
    Ok(())
}

#[test]
fn zone_maps_match_column_types() -> AppResult<()> {
    // Zone-map bounds must carry the column's own type tag, not Int by default.
    let table = sample_table()?;
    let path = temp_path("zonemaps-types");
    writer::write_table(&path, &table)?;
    let zone_maps = reader::read_zone_maps(&path)?;
    cleanup(&path);

    // id (Int), label (Text), active (Bool), score (Float), epoch_day (Date).
    assert!(matches!(zone_maps[0][0].min, Bound::Int(1)));
    assert!(matches!(zone_maps[1][0].min, Bound::Text(_)));
    assert!(matches!(zone_maps[2][0].min, Bound::Bool(_)));
    assert!(matches!(zone_maps[3][0].min, Bound::Float(_)));
    assert!(matches!(zone_maps[4][0].min, Bound::Date(_)));
    Ok(())
}

struct TempGuard(std::path::PathBuf);

impl Drop for TempGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn cli_end_to_end_csv_formula_convert_pipeline() -> AppResult<()> {
    use rusty_csv::cli::{parse_args, run_command};

    let csv_path = temp_path("pipeline-in").with_extension("csv");
    let rcf_path = temp_path("pipeline-mid").with_extension("rcf");
    let out_csv = temp_path("pipeline-out").with_extension("csv");
    let _g1 = TempGuard(csv_path.clone());
    let _g2 = TempGuard(rcf_path.clone());
    let _g3 = TempGuard(out_csv.clone());

    std::fs::write(
        &csv_path,
        "item,qty,price\napple,3,2.5\nbanana,5,1.0\ncherry,2,4.0\n",
    )?;

    let cs = csv_path.to_string_lossy().into_owned();
    let rs = rcf_path.to_string_lossy().into_owned();
    let os = out_csv.to_string_lossy().into_owned();

    let view_out = run_command(&parse_args(&["view".to_owned(), cs.clone()])?)?;
    assert!(view_out.contains("apple"));
    assert!(view_out.contains("Rows 1-3 of 3"));

    let stats_out = run_command(&parse_args(&["stats".to_owned(), cs.clone()])?)?;
    assert!(stats_out.contains("qty"));
    assert!(stats_out.contains("10"));

    let eval_out = run_command(&parse_args(&[
        "eval".to_owned(),
        cs.clone(),
        "=SUM(B1:B3)".to_owned(),
    ])?)?;
    assert_eq!(eval_out.trim(), "10");

    let filtered = run_command(&parse_args(&[
        "filter".to_owned(),
        cs.clone(),
        "qty".to_owned(),
        ">=".to_owned(),
        "3".to_owned(),
    ])?)?;
    assert!(filtered.contains("apple"));
    assert!(filtered.contains("banana"));
    assert!(!filtered.contains("cherry"));

    run_command(&parse_args(&["convert".to_owned(), cs, rs.clone()])?)?;
    run_command(&parse_args(&[
        "sort".to_owned(),
        rs,
        "price".to_owned(),
        "--desc".to_owned(),
        "-o".to_owned(),
        os,
    ])?)?;

    let sorted_csv = std::fs::read_to_string(&out_csv)?;
    let first_data_row = sorted_csv.lines().nth(1).unwrap_or_default();
    assert!(first_data_row.starts_with("cherry,"));
    Ok(())
}
