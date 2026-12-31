//! Optional GPU compute acceleration via `wgpu` WGSL shaders (`--features gpu`).

#[cfg(feature = "gpu")]
mod engine;
#[cfg(feature = "gpu")]
mod kmeans_gpu;
#[cfg(feature = "gpu")]
mod shaders;

#[cfg(feature = "gpu")]
pub use engine::{GpuContext, benchmark_gpu_vs_cpu};
#[cfg(feature = "gpu")]
pub use kmeans_gpu::GpuKMeansSession;

/// Whether this binary was compiled with the `gpu` feature enabled.
pub const fn gpu_enabled() -> bool {
    cfg!(feature = "gpu")
}

/// Stub returned when compiled without `--features gpu`.
#[cfg(not(feature = "gpu"))]
pub fn benchmark_gpu_vs_cpu(
    _rows_a: usize,
    _inner: usize,
    _cols_b: usize,
) -> crate::error::AppResult<String> {
    Err(crate::error::AppError::InvalidInput(
        "GPU backend disabled — rebuild with `cargo build --release --features gpu`".to_owned(),
    ))
}
