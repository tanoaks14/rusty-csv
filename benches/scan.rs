//! Benchmark for the zone-map pruned scan (`compute::scan::filter_i64`).
//!
//! Two predicates over the same 10M-row column: a *selective* one that can only
//! match a single chunk (every other chunk is pruned by its zone map) and an
//! *all-match* one that visits every chunk. The gap isolates the scan-phase work
//! that zone-map pruning saves. (Zone maps are recomputed in-memory here, an O(N)
//! floor; the stored-zone-map RCF read path removes even that — see roadmap.)

use criterion::{Criterion, criterion_group, criterion_main};
use rusty_csv::compute::scan::filter_i64;
use rusty_csv::domain::predicate::Predicate;
use rusty_csv::domain::table::ColumnData;
use rusty_csv::storage::CHUNK_SIZE;
use std::hint::black_box;

const ROWS: i64 = 10_000_000;

fn bench_filter(c: &mut Criterion) {
    let col = ColumnData::Int((0..ROWS).collect());

    c.bench_function("filter_i64/10M selective", |b| {
        b.iter(|| {
            black_box(filter_i64(
                black_box(&col),
                &Predicate::Eq(5_000_000),
                CHUNK_SIZE,
            ))
        });
    });

    c.bench_function("filter_i64/10M all-chunks", |b| {
        b.iter(|| black_box(filter_i64(black_box(&col), &Predicate::Gt(-1), CHUNK_SIZE)));
    });
}

criterion_group!(benches, bench_filter);
criterion_main!(benches);
