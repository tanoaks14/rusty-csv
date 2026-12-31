//! Fast NumPy-compatible numerical array I/O (`.npy` / `.npz`) and vectorized
//! CPU operations over contiguous `f64` slices.

pub mod npy;
mod npy_codec;
pub mod ops;

pub use npy::{ArrayData, NpyArray, read_npy, read_npz, write_npy, write_npz};
