//! K-Means clustering with deterministic farthest-first initialization.

use crate::error::{AppError, AppResult};
use crate::ml::{check_matrix, usize_f64};

/// Fitted K-Means clustering model with `k` centroids of dimension `d`.
#[derive(Debug, Clone, PartialEq)]
pub struct KMeansModel {
    pub k: usize,
    pub d: usize,
    pub centroids: Vec<f64>,
    pub inertia: f64,
}

impl KMeansModel {
    /// Assign each row of `x (n x d)` to its nearest centroid index.
    pub fn predict(&self, x: &[f64], n: usize) -> Vec<usize> {
        (0..n)
            .map(|i| {
                nearest_centroid(
                    &x[i * self.d..(i + 1) * self.d],
                    &self.centroids,
                    self.k,
                    self.d,
                )
                .0
            })
            .collect()
    }
}

/// Fit K-Means clustering using deterministic farthest-first initialization.
pub fn fit_kmeans(
    x: &[f64],
    rows: usize,
    feats: usize,
    clusters: usize,
    max_iter: usize,
) -> AppResult<KMeansModel> {
    check_matrix(x, rows, feats)?;
    if clusters == 0 || clusters > rows || feats == 0 {
        return Err(AppError::InvalidInput(
            "invalid k-means parameters".to_owned(),
        ));
    }
    let mut centroids = init_centroids(x, rows, feats, clusters);
    let mut labels = vec![0_usize; rows];
    let mut inertia = 0.0;
    for _ in 0..max_iter {
        let mut changed = false;
        inertia = 0.0;
        for row_i in 0..rows {
            let row = &x[row_i * feats..(row_i + 1) * feats];
            let (cid, dist) = nearest_centroid(row, &centroids, clusters, feats);
            inertia += dist;
            if labels[row_i] != cid {
                labels[row_i] = cid;
                changed = true;
            }
        }
        update_centroids(x, &labels, &mut centroids, (rows, feats, clusters));
        if !changed {
            break;
        }
    }
    Ok(KMeansModel {
        k: clusters,
        d: feats,
        centroids,
        inertia,
    })
}

fn init_centroids(x: &[f64], rows: usize, feats: usize, clusters: usize) -> Vec<f64> {
    let mut centroids = Vec::with_capacity(clusters * feats);
    centroids.extend_from_slice(&x[..feats]);
    while centroids.len() / feats < clusters {
        let cur_k = centroids.len() / feats;
        let mut best_i = 0_usize;
        let mut best_dist = -1.0_f64;
        for row_i in 0..rows {
            let row = &x[row_i * feats..(row_i + 1) * feats];
            let dist = nearest_centroid(row, &centroids, cur_k, feats).1;
            if dist > best_dist {
                best_dist = dist;
                best_i = row_i;
            }
        }
        centroids.extend_from_slice(&x[best_i * feats..(best_i + 1) * feats]);
    }
    centroids
}

fn update_centroids(
    x: &[f64],
    labels: &[usize],
    centroids: &mut [f64],
    shape: (usize, usize, usize),
) {
    let (rows, feats, clusters) = shape;
    let mut sums = vec![0.0; clusters * feats];
    let mut counts = vec![0_usize; clusters];
    for row_i in 0..rows {
        let cid = labels[row_i];
        counts[cid] += 1;
        for col_i in 0..feats {
            sums[cid * feats + col_i] += x[row_i * feats + col_i];
        }
    }
    for cid in 0..clusters {
        if counts[cid] > 0 {
            let inv = 1.0 / usize_f64(counts[cid]);
            for col_i in 0..feats {
                centroids[cid * feats + col_i] = sums[cid * feats + col_i] * inv;
            }
        }
    }
}

fn nearest_centroid(row: &[f64], centroids: &[f64], k: usize, d: usize) -> (usize, f64) {
    let mut best_c = 0_usize;
    let mut best_d = f64::INFINITY;
    for c in 0..k {
        let cent = &centroids[c * d..(c + 1) * d];
        let dist: f64 = row.iter().zip(cent).map(|(a, b)| (a - b) * (a - b)).sum();
        if dist < best_d {
            best_d = dist;
            best_c = c;
        }
    }
    (best_c, best_d)
}
