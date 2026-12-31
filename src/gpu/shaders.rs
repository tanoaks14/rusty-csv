//! WGSL compute shaders for tiled GPU GEMM and pairwise squared L2 distances.

/// 16x16 workgroup-tiled `f32` matrix multiply: `C (M x N) = A (M x K) @ B (K x N)`.
pub(crate) const GEMM_WGSL: &str = r"
struct Dims {
    m: u32,
    k: u32,
    n: u32,
    _pad: u32,
}

@group(0) @binding(0) var<uniform> dims: Dims;
@group(0) @binding(1) var<storage, read> a: array<f32>;
@group(0) @binding(2) var<storage, read> b: array<f32>;
@group(0) @binding(3) var<storage, read_write> c: array<f32>;

var<workgroup> tile_a: array<array<f32, 16>, 16>;
var<workgroup> tile_b: array<array<f32, 16>, 16>;

@compute @workgroup_size(16, 16, 1)
fn gemm(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let row = gid.y;
    let col = gid.x;
    var acc: f32 = 0.0;
    let tiles = (dims.k + 15u) / 16u;

    for (var t: u32 = 0u; t < tiles; t = t + 1u) {
        let a_col = t * 16u + lid.x;
        let b_row = t * 16u + lid.y;
        if (row < dims.m && a_col < dims.k) {
            tile_a[lid.y][lid.x] = a[row * dims.k + a_col];
        } else {
            tile_a[lid.y][lid.x] = 0.0;
        }
        if (b_row < dims.k && col < dims.n) {
            tile_b[lid.y][lid.x] = b[b_row * dims.n + col];
        } else {
            tile_b[lid.y][lid.x] = 0.0;
        }
        workgroupBarrier();
        for (var i: u32 = 0u; i < 16u; i = i + 1u) {
            acc = acc + tile_a[lid.y][i] * tile_b[i][lid.x];
        }
        workgroupBarrier();
    }
    if (row < dims.m && col < dims.n) {
        c[row * dims.n + col] = acc;
    }
}
";

/// Pairwise squared Euclidean distance matrix: `D (M x N)` between `A (M x K)` and `B (N x K)`.
pub(crate) const PAIRWISE_L2_WGSL: &str = r"
struct Dims {
    m: u32,
    k: u32,
    n: u32,
    _pad: u32,
}

@group(0) @binding(0) var<uniform> dims: Dims;
@group(0) @binding(1) var<storage, read> a: array<f32>;
@group(0) @binding(2) var<storage, read> b: array<f32>;
@group(0) @binding(3) var<storage, read_write> out: array<f32>;

@compute @workgroup_size(16, 16, 1)
fn pairwise_l2(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = gid.y;
    let col = gid.x;
    if (row >= dims.m || col >= dims.n) {
        return;
    }
    var sum: f32 = 0.0;
    let a_base = row * dims.k;
    let b_base = col * dims.k;
    for (var i: u32 = 0u; i < dims.k; i = i + 1u) {
        let diff = a[a_base + i] - b[b_base + i];
        sum = sum + diff * diff;
    }
    out[row * dims.n + col] = sum;
}
";

/// Fused K-Means row-assignment + argmin shader: 1 thread per row, writes
/// `[best_cluster_id, bitcast<u32>(best_dist_sq)]` (8 bytes/row regardless of `k`).
pub(crate) const KMEANS_ASSIGN_WGSL: &str = r"
struct Dims {
    m: u32,
    k: u32,
    n: u32,
    _pad: u32,
}

@group(0) @binding(0) var<uniform> dims: Dims;
@group(0) @binding(1) var<storage, read> x: array<f32>;
@group(0) @binding(2) var<storage, read> centroids: array<f32>;
@group(0) @binding(3) var<storage, read_write> out: array<u32>;

@compute @workgroup_size(256, 1, 1)
fn assign_argmin(@builtin(global_invocation_id) gid: vec3<u32>) {
    let row = gid.x;
    if (row >= dims.m) {
        return;
    }
    let feats = dims.k;
    let clusters = dims.n;
    let x_base = row * feats;
    var best_c: u32 = 0u;
    var best_d: f32 = 3.402823466e+38;
    for (var c: u32 = 0u; c < clusters; c = c + 1u) {
        let c_base = c * feats;
        var sum: f32 = 0.0;
        for (var j: u32 = 0u; j < feats; j = j + 1u) {
            let diff = x[x_base + j] - centroids[c_base + j];
            sum = sum + diff * diff;
        }
        if (sum < best_d) {
            best_d = sum;
            best_c = c;
        }
    }
    out[row * 2u] = best_c;
    out[row * 2u + 1u] = bitcast<u32>(best_d);
}
";
