//! Criterion benchmarks for the `compute::agg` kernels.
//!
//! Headline target (docs/ARCHITECTURE.md §5): a 10M-row column SUM in < 50 ms.
//! These establish the Phase-A (safe Rust + LLVM auto-vectorization) baseline
//! that any future `std::arch` SIMD kernel must beat by ≥1.5× to be worth it.

use criterion::{Criterion, criterion_group, criterion_main};
use rusty_csv::compute::agg::{max_i64, min_i64, sum_f64, sum_i64};
use std::hint::black_box;

const ROWS: i64 = 10_000_000;

fn bench_sums(c: &mut Criterion) {
    let ints: Vec<i64> = (0..ROWS).collect();
    c.bench_function("sum_i64/10M", |b| {
        b.iter(|| black_box(sum_i64(black_box(&ints))));
    });

    // i32 range so `f64::from` is lossless — avoids the `as f64` precision-loss lint.
    let floats: Vec<f64> = (0..10_000_000_i32).map(f64::from).collect();
    c.bench_function("sum_f64/10M", |b| {
        b.iter(|| black_box(sum_f64(black_box(&floats))));
    });
}

fn bench_minmax(c: &mut Criterion) {
    let ints: Vec<i64> = (0..ROWS).collect();
    c.bench_function("min_i64/10M", |b| {
        b.iter(|| black_box(min_i64(black_box(&ints))));
    });
    c.bench_function("max_i64/10M", |b| {
        b.iter(|| black_box(max_i64(black_box(&ints))));
    });
}

criterion_group!(benches, bench_sums, bench_minmax);
criterion_main!(benches);
