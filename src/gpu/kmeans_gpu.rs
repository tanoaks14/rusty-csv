//! Resident-VRAM GPU K-Means assignment session.
//!
//! Compiles the WGSL pairwise-L2 pipeline and uploads the dataset `x` to VRAM
//! **once**, then updates only the tiny centroid buffer each iteration.

use crate::error::{AppError, AppResult};
use crate::gpu::engine::GpuContext;
use crate::gpu::shaders::PAIRWISE_L2_WGSL;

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
    wg: (u32, u32),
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
        let out_bytes = u64::try_from(rows * clusters * 4)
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
            PAIRWISE_L2_WGSL,
            "pairwise_l2",
            [&u_buf, &x_buf, &c_buf, &out_buf],
        );
        let wg_x = u32::try_from(clusters.div_ceil(16))
            .map_err(|_| AppError::Storage("workgroup x overflow".to_owned()))?;
        let wg_y = u32::try_from(rows.div_ceil(16))
            .map_err(|_| AppError::Storage("workgroup y overflow".to_owned()))?;

        Ok(Self {
            ctx,
            c_buf,
            out_buf,
            read_buf,
            pipeline,
            bind_group,
            out_bytes,
            wg: (wg_x, wg_y),
        })
    }

    /// Update centroids in VRAM (tiny write) and return `(rows x clusters)` squared L2 distances.
    pub fn assign_dists(&self, centroids_f32: &[f32]) -> AppResult<Vec<f32>> {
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
            pass.dispatch_workgroups(self.wg.0, self.wg.1, 1);
        }
        enc.copy_buffer_to_buffer(&self.out_buf, 0, &self.read_buf, 0, self.out_bytes);
        self.ctx.queue.submit(Some(enc.finish()));
        self.ctx.read_back_f32(&self.read_buf)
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
