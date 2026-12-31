//! Portable Vulkan/WGSL compute backend (`wgpu 30.0.1`) for RTX / AMD / Intel GPUs.

use std::time::Instant;

use crate::error::{AppError, AppResult};
use crate::gpu::shaders::{GEMM_WGSL, PAIRWISE_L2_WGSL};

/// Active GPU compute context holding the selected high-performance adapter.
#[derive(Debug)]
pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub adapter_name: String,
    pub backend: String,
}

impl GpuContext {
    /// Initialize a high-performance compute device (prefers discrete GPUs).
    pub fn new() -> AppResult<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .map_err(|e| AppError::Storage(format!("GPU adapter error: {e}")))?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rusty-csv-gpu"),
            ..wgpu::DeviceDescriptor::default()
        }))
        .map_err(|e| AppError::Storage(format!("GPU device error: {e}")))?;
        Ok(Self {
            device,
            queue,
            adapter_name: info.name,
            backend: format!("{:?}", info.backend),
        })
    }

    /// Multiply `lhs (m x k)` and `rhs (k x n)` on the GPU using tiled 16x16 WGSL GEMM.
    pub fn matmul_f32(
        &self,
        lhs: &[f32],
        rhs: &[f32],
        dims: (usize, usize, usize),
    ) -> AppResult<Vec<f32>> {
        let (rows_a, inner, cols_b) = dims;
        if lhs.len() != rows_a * inner || rhs.len() != inner * cols_b {
            return Err(AppError::InvalidInput(
                "GPU matmul dimension mismatch".to_owned(),
            ));
        }
        self.dispatch_pair((GEMM_WGSL, "gemm"), lhs, rhs, dims)
    }

    /// Compute pairwise squared L2 distances `D (m x n)` between `a (m x k)` and `b (n x k)`.
    pub fn pairwise_l2_f32(
        &self,
        lhs: &[f32],
        rhs: &[f32],
        dims: (usize, usize, usize),
    ) -> AppResult<Vec<f32>> {
        let (rows_a, inner, rows_b) = dims;
        if lhs.len() != rows_a * inner || rhs.len() != rows_b * inner {
            return Err(AppError::InvalidInput(
                "GPU pairwise_l2 dimension mismatch".to_owned(),
            ));
        }
        self.dispatch_pair((PAIRWISE_L2_WGSL, "pairwise_l2"), lhs, rhs, dims)
    }

    fn dispatch_pair(
        &self,
        shader_spec: (&str, &str),
        lhs: &[f32],
        rhs: &[f32],
        dims: (usize, usize, usize),
    ) -> AppResult<Vec<f32>> {
        let (wgsl, entry) = shader_spec;
        let (rows_a, inner, cols_b) = dims;
        let out_bytes = u64::try_from(rows_a * cols_b * 4)
            .map_err(|_| AppError::Storage("GPU output buffer too large".to_owned()))?;
        let u_buf = self.init_buf(
            "dims",
            &encode_dims(rows_a, inner, cols_b)?,
            wgpu::BufferUsages::UNIFORM,
        );
        let a_buf = self.init_buf("lhs", &f32_to_bytes(lhs), wgpu::BufferUsages::STORAGE);
        let b_buf = self.init_buf("rhs", &f32_to_bytes(rhs), wgpu::BufferUsages::STORAGE);
        let out_buf = self.make_buf(
            "out",
            out_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let read_buf = self.make_buf(
            "readback",
            out_bytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let (pipeline, bg) = self.build_pipeline(wgsl, entry, [&u_buf, &a_buf, &b_buf, &out_buf]);
        self.submit_and_read(
            (&pipeline, &bg),
            (&out_buf, &read_buf),
            out_bytes,
            (rows_a, cols_b),
        )
    }

    fn make_buf(&self, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    }

    fn build_pipeline(
        &self,
        wgsl: &str,
        entry: &str,
        bufs: [&wgpu::Buffer; 4],
    ) -> (wgpu::ComputePipeline, wgpu::BindGroup) {
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(entry),
                source: wgpu::ShaderSource::Wgsl(wgsl.into()),
            });
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &shader,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            });
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bg"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                bg_entry(0, bufs[0]),
                bg_entry(1, bufs[1]),
                bg_entry(2, bufs[2]),
                bg_entry(3, bufs[3]),
            ],
        });
        (pipeline, bg)
    }

    fn submit_and_read(
        &self,
        pl: (&wgpu::ComputePipeline, &wgpu::BindGroup),
        bufs: (&wgpu::Buffer, &wgpu::Buffer),
        out_bytes: u64,
        out_shape: (usize, usize),
    ) -> AppResult<Vec<f32>> {
        let wg_x = u32::try_from(out_shape.1.div_ceil(16))
            .map_err(|_| AppError::Storage("workgroup x overflow".to_owned()))?;
        let wg_y = u32::try_from(out_shape.0.div_ceil(16))
            .map_err(|_| AppError::Storage("workgroup y overflow".to_owned()))?;
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(pl.0);
            pass.set_bind_group(0, pl.1, &[]);
            pass.dispatch_workgroups(wg_x, wg_y, 1);
        }
        enc.copy_buffer_to_buffer(bufs.0, 0, bufs.1, 0, out_bytes);
        self.queue.submit(Some(enc.finish()));
        self.read_back_f32(bufs.1)
    }

    fn init_buf(&self, label: &str, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: u64::try_from(data.len()).unwrap_or(0),
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buf, 0, data);
        buf
    }

    fn read_back_f32(&self, read_buf: &wgpu::Buffer) -> AppResult<Vec<f32>> {
        let (tx, rx) = std::sync::mpsc::channel();
        read_buf.map_async(wgpu::MapMode::Read, .., move |res| {
            let _ = tx.send(res);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| AppError::Storage(format!("GPU map channel error: {e}")))?
            .map_err(|e| AppError::Storage(format!("GPU map error: {e}")))?;
        let view = read_buf
            .get_mapped_range(..)
            .map_err(|e| AppError::Storage(format!("GPU mapped range error: {e}")))?;
        let out: Vec<f32> = view
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        drop(view);
        read_buf.unmap();
        Ok(out)
    }
}

/// Run a live CPU vs GPU `f32` GEMM benchmark and return a formatted report.
pub fn benchmark_gpu_vs_cpu(rows_a: usize, inner: usize, cols_b: usize) -> AppResult<String> {
    let ctx = GpuContext::new()?;
    let lhs: Vec<f32> = (0..(rows_a * inner))
        .map(|i| f32::from(u16::try_from(i % 97).unwrap_or(0)) * 0.01)
        .collect();
    let rhs: Vec<f32> = (0..(inner * cols_b))
        .map(|i| f32::from(u16::try_from(i % 89).unwrap_or(0)) * 0.01)
        .collect();

    // Warm up GPU shader pipeline once.
    let _ = ctx.matmul_f32(&lhs, &rhs, (rows_a, inner, cols_b))?;
    let gpu_start = Instant::now();
    let gpu_out = ctx.matmul_f32(&lhs, &rhs, (rows_a, inner, cols_b))?;
    let gpu_ms = gpu_start.elapsed().as_secs_f64() * 1_000.0;

    let cpu_start = Instant::now();
    let cpu_out = cpu_matmul_f32(&lhs, &rhs, rows_a, inner, cols_b);
    let cpu_ms = cpu_start.elapsed().as_secs_f64() * 1_000.0;

    let max_err = cpu_out
        .iter()
        .zip(&gpu_out)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    let speedup = if gpu_ms > 0.0 { cpu_ms / gpu_ms } else { 0.0 };
    Ok(format!(
        "GPU: {} ({})\nGEMM {rows_a}x{inner} @ {inner}x{cols_b}\n  CPU: {cpu_ms:.2} ms\n  GPU: {gpu_ms:.2} ms (incl. PCIe copy)\n  Speedup: {speedup:.2}x | max_abs_err: {max_err:.2e}\n",
        ctx.adapter_name, ctx.backend
    ))
}

fn cpu_matmul_f32(
    lhs: &[f32],
    rhs: &[f32],
    rows_a: usize,
    inner: usize,
    cols_b: usize,
) -> Vec<f32> {
    let mut out = vec![0.0_f32; rows_a * cols_b];
    for row in 0..rows_a {
        for mid in 0..inner {
            let a_val = lhs[row * inner + mid];
            let b_row = &rhs[mid * cols_b..(mid + 1) * cols_b];
            let c_row = &mut out[row * cols_b..(row + 1) * cols_b];
            for (dst, &bv) in c_row.iter_mut().zip(b_row) {
                *dst += a_val * bv;
            }
        }
    }
    out
}

fn bg_entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn encode_dims(rows_a: usize, inner: usize, cols_b: usize) -> AppResult<[u8; 16]> {
    let rm = u32::try_from(rows_a).map_err(|_| AppError::Storage("dim m overflow".to_owned()))?;
    let rk = u32::try_from(inner).map_err(|_| AppError::Storage("dim k overflow".to_owned()))?;
    let rn = u32::try_from(cols_b).map_err(|_| AppError::Storage("dim n overflow".to_owned()))?;
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&rm.to_le_bytes());
    out[4..8].copy_from_slice(&rk.to_le_bytes());
    out[8..12].copy_from_slice(&rn.to_le_bytes());
    Ok(out)
}

fn f32_to_bytes(vals: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vals.len() * 4);
    for &v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::GpuContext;
    use crate::error::AppResult;

    #[test]
    fn gpu_gemm_and_pairwise_l2_match_cpu() -> AppResult<()> {
        let Ok(ctx) = GpuContext::new() else {
            return Ok(());
        };
        let a = [1.0_f32, 2.0, 3.0, 4.0];
        let b = [5.0_f32, 6.0, 7.0, 8.0];
        let c = ctx.matmul_f32(&a, &b, (2, 2, 2))?;
        assert_eq!(c, vec![19.0, 22.0, 43.0, 50.0]);
        let d = ctx.pairwise_l2_f32(&[0.0, 0.0, 3.0, 4.0], &[0.0, 0.0, 1.0, 0.0], (2, 2, 2))?;
        assert!((d[0] - 0.0).abs() < 1e-5);
        assert!((d[2] - 25.0).abs() < 1e-5);
        Ok(())
    }
}
