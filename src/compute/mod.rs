//! Vectorized compute kernels.
//!
//! Phase A (current): safe Rust only, relying on LLVM auto-vectorization for
//! sum/min/max. Scoped `std::arch` intrinsics (a `simd/` submodule) are gated
//! behind criterion benchmarks per `docs/ARCHITECTURE.md` §6 — never premature.

pub mod agg;
pub mod scan;
pub mod scan_f64;
