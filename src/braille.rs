//! High-resolution Unicode Braille terminal charts (`line`, `scatter` + `OLS`
//! trendline, `box`, and `bar`). Zero external dependencies.

use std::fmt::Write as _;

use crate::braille_canvas::BrailleCanvas;
use crate::error::{AppError, AppResult};

const DEFAULT_COLS: usize = 54;
const DEFAULT_ROWS: usize = 11;

fn usize_f64(n: usize) -> f64 {
    // ALLOW: canvas/bucket counts fit cleanly in f64 mantissa.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}

fn scale_y(val: f64, lo: f64, hi: f64, px_h: usize) -> usize {
    let span = (hi - lo).max(1e-12);
    let frac = ((val - lo) / span).clamp(0.0, 1.0);
    let max_y = px_h.saturating_sub(1);
    // ALLOW: frac in [0, 1], max_y < 100.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let inv = (frac * usize_f64(max_y)).round() as usize;
    max_y.saturating_sub(inv)
}

fn downsample_buckets(values: &[f64], buckets: usize) -> Vec<f64> {
    if values.len() <= buckets {
        return values.to_vec();
    }
    let mut out = Vec::with_capacity(buckets);
    for b in 0..buckets {
        let lo = (b * values.len()) / buckets;
        let hi = (((b + 1) * values.len()) / buckets)
            .max(lo + 1)
            .min(values.len());
        let avg = values[lo..hi].iter().copied().sum::<f64>() / usize_f64(hi - lo);
        out.push(avg);
    }
    out
}

/// Render a high-resolution Unicode Braille line plot with `O(N)` downsampling.
pub fn render_braille_line(title: &str, values: &[f64]) -> AppResult<String> {
    if values.is_empty() {
        return Err(AppError::InvalidInput("cannot plot empty series".into()));
    }
    let mut canvas = BrailleCanvas::new(DEFAULT_COLS, DEFAULT_ROWS);
    let series = downsample_buckets(values, canvas.px_w());
    let lo = series.iter().copied().reduce(f64::min).unwrap_or(0.0);
    let hi = series.iter().copied().reduce(f64::max).unwrap_or(1.0);
    let mean = values.iter().copied().sum::<f64>() / usize_f64(values.len());
    let denom = series.len().saturating_sub(1).max(1);
    let max_x = canvas.px_w().saturating_sub(1);
    let mut prev: Option<(usize, usize)> = None;
    for (i, &v) in series.iter().enumerate() {
        let x = (i * max_x) / denom;
        let y = scale_y(v, lo, hi, canvas.px_h());
        if let Some((px, py)) = prev {
            canvas.draw_line(px, py, x, y);
        } else {
            canvas.set(x, y);
        }
        prev = Some((x, y));
    }
    Ok(format_canvas(
        title,
        &canvas,
        lo,
        hi,
        &format!(
            "n={}  min={lo:.2}  mean={mean:.2}  max={hi:.2}",
            values.len()
        ),
    ))
}

/// Render a Braille scatter plot with an overlaid `OLS` linear trendline.
pub fn render_braille_scatter(title: &str, xs: &[f64], ys: &[f64]) -> AppResult<String> {
    if xs.is_empty() || xs.len() != ys.len() {
        return Err(AppError::InvalidInput(
            "scatter plot requires non-empty equal-length x and y series".into(),
        ));
    }
    let mut canvas = BrailleCanvas::new(DEFAULT_COLS, DEFAULT_ROWS);
    let x_lo = xs.iter().copied().reduce(f64::min).unwrap_or(0.0);
    let x_hi = xs.iter().copied().reduce(f64::max).unwrap_or(1.0);
    let y_lo = ys.iter().copied().reduce(f64::min).unwrap_or(0.0);
    let y_hi = ys.iter().copied().reduce(f64::max).unwrap_or(1.0);
    let step = (xs.len() / 4_000).max(1);
    let (max_x, x_span) = (canvas.px_w().saturating_sub(1), (x_hi - x_lo).max(1e-12));
    for i in (0..xs.len()).step_by(step) {
        let frac = ((xs[i] - x_lo) / x_span).clamp(0.0, 1.0);
        // ALLOW: bounded pixel coordinate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let px = (frac * usize_f64(max_x)).round() as usize;
        let py = scale_y(ys[i], y_lo, y_hi, canvas.px_h());
        canvas.set(px, py);
    }
    let (slope, intercept, r2) = simple_ols(xs, ys);
    let y0 = scale_y(intercept + slope * x_lo, y_lo, y_hi, canvas.px_h());
    let y1 = scale_y(intercept + slope * x_hi, y_lo, y_hi, canvas.px_h());
    canvas.draw_line(0, y0, max_x, y1);
    let footer = format!("n={}  y={slope:.3}x+{intercept:.2}  R²={r2:.4}", xs.len());
    Ok(format_canvas(title, &canvas, y_lo, y_hi, &footer))
}

fn simple_ols(xs: &[f64], ys: &[f64]) -> (f64, f64, f64) {
    let n = usize_f64(xs.len().max(1));
    let mx = xs.iter().copied().sum::<f64>() / n;
    let my = ys.iter().copied().sum::<f64>() / n;
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for (&x, &y) in xs.iter().zip(ys) {
        let (dx, dy) = (x - mx, y - my);
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    if sxx == 0.0 {
        return (0.0, my, 0.0);
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let r2 = if syy > 0.0 {
        (sxy * sxy) / (sxx * syy)
    } else {
        1.0
    };
    (slope, intercept, r2.clamp(0.0, 1.0))
}

fn format_canvas(title: &str, canvas: &BrailleCanvas, lo: f64, hi: f64, footer: &str) -> String {
    let lines = canvas.render_lines();
    let mid_row = lines.len() / 2;
    let mut out = format!("{title}\n");
    for (r, row) in lines.iter().enumerate() {
        let lbl = if r == 0 {
            format!("{hi:>9.2}")
        } else if r == mid_row {
            format!("{:>9.2}", f64::midpoint(lo, hi))
        } else if r + 1 == lines.len() {
            format!("{lo:>9.2}")
        } else {
            "         ".to_owned()
        };
        let _ = writeln!(out, "{lbl} │{row}");
    }
    let _ = writeln!(out, "          └{}", "─".repeat(canvas.cols));
    let _ = writeln!(out, "  {footer}");
    out
}

/// Render a Unicode box-and-whisker distribution plot with 5-number summary.
pub fn render_braille_box(title: &str, values: &[f64]) -> AppResult<String> {
    if values.is_empty() {
        return Err(AppError::InvalidInput("cannot plot empty series".into()));
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let (min_v, q1, med, q3, max_v) = (
        sorted[0],
        sorted[n / 4],
        sorted[n / 2],
        sorted[(n * 3) / 4],
        sorted[n - 1],
    );
    let width = 56_usize;
    let span = (max_v - min_v).max(1e-12);
    let pos = |v: f64| -> usize {
        // ALLOW: clamped to 0..=width-1.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            (((v - min_v) / span).clamp(0.0, 1.0) * usize_f64(width - 1)).round() as usize
        }
    };
    let (p_min, p_q1, p_med, p_q3, p_max) = (pos(min_v), pos(q1), pos(med), pos(q3), pos(max_v));
    let mut top = vec![' '; width];
    let mut mid = vec![' '; width];
    let mut bot = vec![' '; width];
    mid[p_min..=p_max].fill('─');
    top[p_q1..=p_q3].fill('─');
    bot[p_q1..=p_q3].fill('─');
    mid[p_q1..=p_q3].fill(' ');
    (mid[p_min], mid[p_max]) = ('├', '┤');
    (top[p_q1], top[p_q3], bot[p_q1], bot[p_q3]) = ('┌', '┐', '└', '┘');
    (mid[p_q1], mid[p_q3]) = ('│', '│');
    (top[p_med], mid[p_med], bot[p_med]) = ('┬', '│', '┴');
    let s = |v: Vec<char>| v.into_iter().collect::<String>();
    Ok(format!(
        "{title}\n\n  {}\n  {}\n  {}\n\n  min={min_v:.2}  Q1={q1:.2}  med={med:.2}  Q3={q3:.2}  max={max_v:.2}\n  IQR={:.2}  n={n}\n",
        s(top),
        s(mid),
        s(bot),
        q3 - q1
    ))
}

/// Render a top-12 horizontal bar chart with value and share labels.
pub fn render_braille_bar(title: &str, pairs: &[(String, f64)]) -> AppResult<String> {
    if pairs.is_empty() {
        return Err(AppError::InvalidInput("cannot plot empty bars".into()));
    }
    let total: f64 = pairs.iter().map(|(_, v)| v.abs()).sum::<f64>().max(1e-12);
    let max_v = pairs
        .iter()
        .map(|(_, v)| v.abs())
        .reduce(f64::max)
        .unwrap_or(1.0)
        .max(1e-12);
    let mut out = format!("{title}\n");
    for (lbl, val) in pairs.iter().take(12) {
        // ALLOW: bar len bounded to 0..=28.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let len = ((val.abs() / max_v) * 28.0).round() as usize;
        let short: String = lbl.chars().take(14).collect();
        let pct = (val.abs() / total) * 100.0;
        let _ = writeln!(
            out,
            "  {short:<14} │{:<28} {val:>10.2} ({pct:>4.1}%)",
            "█".repeat(len)
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{
        render_braille_bar, render_braille_box, render_braille_line, render_braille_scatter,
    };
    use crate::error::AppResult;

    #[test]
    fn renders_all_braille_chart_kinds() -> AppResult<()> {
        let line = render_braille_line("Trend", &[1.0, 3.0, 2.0, 5.0, 4.0])?;
        assert!(line.contains('│'));
        assert!(line.contains("n=5"));

        let scat = render_braille_scatter("XY", &[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0])?;
        assert!(scat.contains("R²=1.0000"));

        let boxp = render_braille_box("Dist", &[1.0, 2.0, 3.0, 4.0, 5.0])?;
        assert!(boxp.contains("IQR=2.00"));

        let bar = render_braille_bar("Top", &[("A".into(), 30.0), ("B".into(), 70.0)])?;
        assert!(bar.contains("70.0%"));
        assert!(render_braille_line("Empty", &[]).is_err());
        Ok(())
    }
}
