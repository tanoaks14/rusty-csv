//! Resident-VRAM GPU K-Means assignment session with fused WGSL `argmin`.
//!
//! Compiles the shader and uploads `x` once; each iteration updates only the
//! tiny centroid buffer and reads back **8 bytes/row** (`(cluster_id, dist_sq)`)
//! regardless of `k` (8x less `PCIe` readback at `k=16`, 32x less at `k=64`).

use crate::error::{AppError, AppResult};
use crate::gpu::engine::GpuContext;
use crate::gpu::shaders::KMEANS_ASSIGN_WGSL;

/// Reusable GPU compute session for iterative K-Means assignment steps.
#[derive(Debug)]
pub struct GpuKMeansSession<'a> {
    ctx: &'a GpuContext,
    c_buf: wgpu::Buffer,
    out_buf: wgpu::Buffer,
    read_buf: wgpu::Buffer,
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    out_bytes: u64,
    wg_x: u32,
}

impl<'a> GpuKMeansSession<'a> {
    /// Allocate GPU buffers and upload `x (rows x feats)` once.
    pub fn new(
        ctx: &'a GpuContext,
        x_f32: &[f32],
        rows: usize,
        feats: usize,
        clusters: usize,
    ) -> AppResult<Self> {
        let out_bytes = u64::try_from(rows * 8)
            .map_err(|_| AppError::Storage("GPU K-Means output buffer too large".to_owned()))?;
        let c_bytes = u64::try_from(clusters * feats * 4)
            .map_err(|_| AppError::Storage("GPU K-Means centroid buffer too large".to_owned()))?;

        let u_buf = ctx.init_buf(
            "km_dims",
            &encode_dims(rows, feats, clusters)?,
            wgpu::BufferUsages::UNIFORM,
        );
        let x_buf = ctx.init_buf("km_x", &f32_to_bytes(x_f32), wgpu::BufferUsages::STORAGE);
        let c_buf = ctx.make_buf(
            "km_c",
            c_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let out_buf = ctx.make_buf(
            "km_out",
            out_bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let read_buf = ctx.make_buf(
            "km_read",
            out_bytes,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let (pipeline, bind_group) = ctx.build_pipeline(
            KMEANS_ASSIGN_WGSL,
            "assign_argmin",
            [&u_buf, &x_buf, &c_buf, &out_buf],
        );
        let wg_x = u32::try_from(rows.div_ceil(256))
            .map_err(|_| AppError::Storage("workgroup x overflow".to_owned()))?;

        Ok(Self {
            ctx,
            c_buf,
            out_buf,
            read_buf,
            pipeline,
            bind_group,
            out_bytes,
            wg_x,
        })
    }

    /// Update centroids in VRAM and compute fused `(labels, total_inertia)` on GPU.
    pub fn assign_argmin(
        &self,
        centroids_f32: &[f32],
        labels: &mut [usize],
    ) -> AppResult<(bool, f64)> {
        self.ctx
            .queue
            .write_buffer(&self.c_buf, 0, &f32_to_bytes(centroids_f32));
        let mut enc = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.dispatch_workgroups(self.wg_x, 1, 1);
        }
        enc.copy_buffer_to_buffer(&self.out_buf, 0, &self.read_buf, 0, self.out_bytes);
        self.ctx.queue.submit(Some(enc.finish()));

        let (tx, rx) = std::sync::mpsc::channel();
        self.read_buf
            .map_async(wgpu::MapMode::Read, .., move |res| {
                let _ = tx.send(res);
            });
        let _ = self.ctx.device.poll(wgpu::PollType::wait_indefinitely());
        rx.recv()
            .map_err(|e| AppError::Storage(format!("GPU map channel error: {e}")))?
            .map_err(|e| AppError::Storage(format!("GPU map error: {e}")))?;
        let view = self
            .read_buf
            .get_mapped_range(..)
            .map_err(|e| AppError::Storage(format!("GPU mapped range error: {e}")))?;
        let mut changed = false;
        let mut inertia = 0.0_f64;
        for (dst, chunk) in labels.iter_mut().zip(view.as_chunks::<8>().0) {
            let cid = usize::try_from(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                .unwrap_or(0);
            let dist = f32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            inertia += f64::from(dist);
            if *dst != cid {
                *dst = cid;
                changed = true;
            }
        }
        drop(view);
        self.read_buf.unmap();
        Ok((changed, inertia))
    }
}

pub(crate) fn encode_dims(rows_a: usize, inner: usize, cols_b: usize) -> AppResult<[u8; 16]> {
    let rm = u32::try_from(rows_a).map_err(|_| AppError::Storage("dim m overflow".to_owned()))?;
    let rk = u32::try_from(inner).map_err(|_| AppError::Storage("dim k overflow".to_owned()))?;
    let rn = u32::try_from(cols_b).map_err(|_| AppError::Storage("dim n overflow".to_owned()))?;
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&rm.to_le_bytes());
    out[4..8].copy_from_slice(&rk.to_le_bytes());
    out[8..12].copy_from_slice(&rn.to_le_bytes());
    Ok(out)
}

pub(crate) fn f32_to_bytes(vals: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vals.len() * 4);
    for &v in vals {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}
