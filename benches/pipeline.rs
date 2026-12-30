//! Benchmark for the fused filter+aggregate kernels (`compute::scan`).
//!
//! The SUMIF / COUNTIF shape over a 10M-row column: filter by predicate, then
//! aggregate the matching values in a single zone-map-skipped pass, with no
//! row-index materialization. A *selective* predicate prunes to one chunk; an
//! *all-match* predicate visits every chunk. Like the scan bench, zone maps are
//! recomputed in-memory here (an O(N) floor); the stored-zone-map RCF read path
//! removes even that.

use criterion::{Criterion, criterion_group, criterion_main};
use rusty_csv::compute::scan::{count_where_i64, sum_where_i64};
use rusty_csv::domain::predicate::Predicate;
use rusty_csv::domain::table::ColumnData;
use rusty_csv::storage::CHUNK_SIZE;
use std::hint::black_box;

const ROWS: i64 = 10_000_000;

fn bench_pipeline(c: &mut Criterion) {
    let col = ColumnData::Int((0..ROWS).collect());

    c.bench_function("sum_where/10M selective", |b| {
        b.iter(|| {
            black_box(sum_where_i64(
                black_box(&col),
                &Predicate::Eq(5_000_000),
                CHUNK_SIZE,
            ))
        });
    });

    c.bench_function("sum_where/10M all-chunks", |b| {
        b.iter(|| {
            black_box(sum_where_i64(
                black_box(&col),
                &Predicate::Gt(-1),
                CHUNK_SIZE,
            ))
        });
    });

    c.bench_function("count_where/10M selective", |b| {
        b.iter(|| {
            black_box(count_where_i64(
                black_box(&col),
                &Predicate::Eq(5_000_000),
                CHUNK_SIZE,
            ))
        });
    });
}

criterion_group!(benches, bench_pipeline);
criterion_main!(benches);
