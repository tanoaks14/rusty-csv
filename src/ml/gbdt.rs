//! Pure-Rust histogram-binned Gradient Boosted Decision Tree (`GBDT`) regressor.

use crate::error::{AppError, AppResult};
use crate::ml::{check_matrix, usize_f64};

const NUM_BINS: usize = 24;
const MAX_DEPTH: usize = 3;
const MIN_LEAF: usize = 4;

#[derive(Debug)]
enum TreeNode {
    Leaf(f64),
    Split {
        feat: usize,
        thresh: f64,
        left: Box<TreeNode>,
        right: Box<TreeNode>,
    },
}

/// Gradient-boosted regression tree ensemble with normalized feature importances.
#[derive(Debug)]
pub struct GbdtRegressor {
    init_pred: f64,
    learning_rate: f64,
    trees: Vec<TreeNode>,
    pub feature_importances: Vec<f64>,
}

struct FitCtx<'a> {
    x: &'a [f64],
    dims: usize,
    importances: &'a mut [f64],
}

/// Fit a histogram-binned `GBDT` regressor on row-major `x (rows x dims)` and `y`.
pub fn fit_gbdt(
    x: &[f64],
    y: &[f64],
    rows: usize,
    dims: usize,
    n_trees: usize,
) -> AppResult<GbdtRegressor> {
    check_matrix(x, rows, dims)?;
    if y.len() != rows || rows < 4 || dims == 0 || n_trees == 0 {
        return Err(AppError::InvalidInput(
            "GBDT requires rows >= 4, dims >= 1, n_trees >= 1, matching y".into(),
        ));
    }
    let init_pred = y.iter().copied().sum::<f64>() / usize_f64(rows);
    let learning_rate = 0.15;
    let mut preds = vec![init_pred; rows];
    let mut residuals = vec![0.0; rows];
    let idxs: Vec<usize> = (0..rows).collect();
    let mut importances = vec![0.0; dims];
    let mut trees = Vec::with_capacity(n_trees);
    let mut ctx = FitCtx {
        x,
        dims,
        importances: &mut importances,
    };
    for _ in 0..n_trees {
        for i in 0..rows {
            residuals[i] = y[i] - preds[i];
        }
        let tree = build_node(&mut ctx, &residuals, &idxs, 0);
        for i in 0..rows {
            preds[i] += learning_rate * eval_node(&tree, &x[i * dims..(i + 1) * dims]);
        }
        trees.push(tree);
    }
    let imp_sum: f64 = importances.iter().copied().sum();
    if imp_sum > 0.0 {
        for v in &mut importances {
            *v /= imp_sum;
        }
    }
    Ok(GbdtRegressor {
        init_pred,
        learning_rate,
        trees,
        feature_importances: importances,
    })
}

impl GbdtRegressor {
    /// Predict targets for row-major `x (rows x dims)`.
    pub fn predict(&self, x: &[f64], rows: usize, dims: usize) -> Vec<f64> {
        let mut out = vec![self.init_pred; rows];
        for i in 0..rows {
            let row = &x[i * dims..(i + 1) * dims];
            let mut sum = 0.0;
            for tree in &self.trees {
                sum += eval_node(tree, row);
            }
            out[i] += self.learning_rate * sum;
        }
        out
    }
}

fn eval_node(node: &TreeNode, row: &[f64]) -> f64 {
    match node {
        TreeNode::Leaf(v) => *v,
        TreeNode::Split {
            feat,
            thresh,
            left,
            right,
        } => {
            if row[*feat] <= *thresh {
                eval_node(left, row)
            } else {
                eval_node(right, row)
            }
        }
    }
}

fn build_node(ctx: &mut FitCtx<'_>, res: &[f64], idxs: &[usize], depth: usize) -> TreeNode {
    let mean_r = idxs.iter().map(|&i| res[i]).sum::<f64>() / usize_f64(idxs.len().max(1));
    if depth >= MAX_DEPTH || idxs.len() < MIN_LEAF * 2 {
        return TreeNode::Leaf(mean_r);
    }
    let Some((feat, thresh, gain)) = best_split(ctx, res, idxs) else {
        return TreeNode::Leaf(mean_r);
    };
    let mut left_idx = Vec::with_capacity(idxs.len());
    let mut right_idx = Vec::with_capacity(idxs.len());
    for &i in idxs {
        if ctx.x[i * ctx.dims + feat] <= thresh {
            left_idx.push(i);
        } else {
            right_idx.push(i);
        }
    }
    if left_idx.len() < MIN_LEAF || right_idx.len() < MIN_LEAF {
        return TreeNode::Leaf(mean_r);
    }
    ctx.importances[feat] += gain;
    let left = Box::new(build_node(ctx, res, &left_idx, depth + 1));
    let right = Box::new(build_node(ctx, res, &right_idx, depth + 1));
    TreeNode::Split {
        feat,
        thresh,
        left,
        right,
    }
}

fn best_split(ctx: &FitCtx<'_>, res: &[f64], idxs: &[usize]) -> Option<(usize, f64, f64)> {
    let total_sum: f64 = idxs.iter().map(|&i| res[i]).sum();
    let total_n = usize_f64(idxs.len());
    let base_score = (total_sum * total_sum) / total_n;
    let mut best: Option<(usize, f64, f64)> = None;
    for feat in 0..ctx.dims {
        if let Some((thresh, gain)) = best_feat_split(ctx, feat, res, idxs, base_score)
            && best.is_none_or(|b| gain > b.2)
        {
            best = Some((feat, thresh, gain));
        }
    }
    best
}

fn best_feat_split(
    ctx: &FitCtx<'_>,
    feat: usize,
    res: &[f64],
    idxs: &[usize],
    base_score: f64,
) -> Option<(f64, f64)> {
    let (x, dims) = (ctx.x, ctx.dims);
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &i in idxs {
        let v = x[i * dims + feat];
        lo = lo.min(v);
        hi = hi.max(v);
    }
    let span = hi - lo;
    if !span.is_finite() || span <= 1e-12 {
        return None;
    }
    let mut sums = [0.0_f64; NUM_BINS];
    let mut counts = [0_usize; NUM_BINS];
    let inv = usize_f64(NUM_BINS) / span;
    for &i in idxs {
        let raw = ((x[i * dims + feat] - lo) * inv).floor();
        // ALLOW: clamped to 0..NUM_BINS.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bin = (raw.max(0.0) as usize).min(NUM_BINS - 1);
        sums[bin] += res[i];
        counts[bin] += 1;
    }
    let total_sum: f64 = sums.iter().copied().sum();
    let total_n = idxs.len();
    let (mut l_sum, mut l_cnt) = (0.0, 0_usize);
    let mut best: Option<(f64, f64)> = None;
    for b in 0..(NUM_BINS - 1) {
        l_sum += sums[b];
        l_cnt += counts[b];
        let r_cnt = total_n - l_cnt;
        if l_cnt < MIN_LEAF || r_cnt < MIN_LEAF {
            continue;
        }
        let r_sum = total_sum - l_sum;
        let score = (l_sum * l_sum) / usize_f64(l_cnt) + (r_sum * r_sum) / usize_f64(r_cnt);
        let gain = score - base_score;
        if gain > 1e-10 && best.is_none_or(|p| gain > p.1) {
            let thresh = lo + (usize_f64(b + 1) / usize_f64(NUM_BINS)) * span;
            best = Some((thresh, gain));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::fit_gbdt;
    use crate::error::AppResult;
    use crate::ml::r2_score;

    #[test]
    fn gbdt_learns_nonlinear_quadratic_and_ranks_signal() -> AppResult<()> {
        let n = 80_usize;
        let mut x = Vec::with_capacity(n * 2);
        let mut y = Vec::with_capacity(n);
        for i in 0..n {
            let fi = f64::from(u32::try_from(i).unwrap_or(0));
            let sig = (fi - 40.0) / 10.0;
            let noise = f64::from(u32::try_from((i * 17) % 7).unwrap_or(0)) * 0.01;
            x.push(sig);
            x.push(noise);
            y.push(sig * sig);
        }
        let model = fit_gbdt(&x, &y, n, 2, 35)?;
        let preds = model.predict(&x, n, 2);
        assert!(r2_score(&y, &preds)? > 0.90);
        assert!(model.feature_importances[0] > model.feature_importances[1]);
        Ok(())
    }
}
