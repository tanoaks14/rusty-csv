//! Benchmark for the stored-zone-map RCF query path (`storage::query`).
//!
//! Same 10M-row column and predicates as the `scan` bench, but here the zone
//! maps are read from the RCF bytes (no in-memory recompute) and only matching
//! chunks are decoded. The selective case should drop well below the
//! `filter_i64` selective baseline because the O(rows) zone recompute is gone;
//! the all-match case still visits every chunk.
//!
//! `sum_where_rcf` / `count_where_rcf` fuse the filter with an aggregate over
//! the same stored-zone pruning, so the selective case also skips the index
//! materialization the in-memory `sum_where_i64` would do.
//!
//! Driven from an in-memory buffer so the measurement isolates CPU work (stored
//! -zone pruning + partial decode) from file I/O.

use criterion::{Criterion, criterion_group, criterion_main};
use rusty_csv::domain::cell::ColumnType;
use rusty_csv::domain::predicate::Predicate;
use rusty_csv::domain::schema::{ColumnDef, Schema};
use rusty_csv::domain::table::{ColumnData, Table};
use rusty_csv::storage::query::{count_where_rcf, query_int_column, sum_where_rcf};
use rusty_csv::storage::writer::write_table_to;
use std::hint::black_box;
use std::io::Cursor;

const ROWS: i64 = 10_000_000;

/// Build the RCF bytes for a single 10M-row Int column. Returns `None` only if
/// construction fails (it cannot for this valid data); the bench then skips.
fn build_rcf() -> Option<Vec<u8>> {
    let schema = Schema::new(vec![ColumnDef {
        name: "n".into(),
        kind: ColumnType::Int,
    }])
    .ok()?;
    let table = Table::new(schema, vec![ColumnData::Int((0..ROWS).collect())]).ok()?;
    let mut bytes = Vec::new();
    write_table_to(&mut bytes, &table).ok()?;
    Some(bytes)
}

fn bench_query(c: &mut Criterion) {
    let Some(bytes) = build_rcf() else {
        return;
    };

    c.bench_function("query/10M selective", |b| {
        b.iter(|| {
            let mut cur = Cursor::new(bytes.as_slice());
            black_box(query_int_column(&mut cur, 0, &Predicate::Eq(5_000_000)))
        });
    });

    c.bench_function("query/10M all-chunks", |b| {
        b.iter(|| {
            let mut cur = Cursor::new(bytes.as_slice());
            black_box(query_int_column(&mut cur, 0, &Predicate::Gt(-1)))
        });
    });
}

fn bench_rcf_agg(c: &mut Criterion) {
    let Some(bytes) = build_rcf() else {
        return;
    };

    c.bench_function("sum_where_rcf/10M selective", |b| {
        b.iter(|| {
            let mut cur = Cursor::new(bytes.as_slice());
            black_box(sum_where_rcf(&mut cur, 0, &Predicate::Eq(5_000_000)))
        });
    });

    c.bench_function("sum_where_rcf/10M all-chunks", |b| {
        b.iter(|| {
            let mut cur = Cursor::new(bytes.as_slice());
            black_box(sum_where_rcf(&mut cur, 0, &Predicate::Gt(-1)))
        });
    });

    c.bench_function("count_where_rcf/10M selective", |b| {
        b.iter(|| {
            let mut cur = Cursor::new(bytes.as_slice());
            black_box(count_where_rcf(&mut cur, 0, &Predicate::Eq(5_000_000)))
        });
    });
}

criterion_group!(benches, bench_query, bench_rcf_agg);
criterion_main!(benches);
