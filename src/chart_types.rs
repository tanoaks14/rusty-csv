//! Additional zero-JS dark-mode inline `<svg>` chart types: line, pie, and
//! scatter plot with an optional OLS linear-regression trendline.

use std::fmt::Write as _;

use crate::ml::fit_ridge;

const PALETTE: [&str; 6] = [
    "#5b9cf6", "#50fa7b", "#ffb86c", "#ff79c6", "#bd93f9", "#f1fa8c",
];

/// Render a zero-JS inline `<svg>` line chart from ordered `(label, value)` points.
pub fn render_svg_line_chart(series: &[(String, f64)], title: &str, width: usize) -> String {
    let svg_w = width.clamp(360, 1200);
    let svg_h = 260_usize;
    let (pad_l, pad_r, pad_t, pad_b) = (56.0, 24.0, 44.0, 40.0);
    let plot_w = usize_f64(svg_w) - pad_l - pad_r;
    let plot_h = usize_f64(svg_h) - pad_t - pad_b;
    let min_v = series.iter().map(|(_, v)| *v).fold(f64::INFINITY, f64::min);
    let max_v = series
        .iter()
        .map(|(_, v)| *v)
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(1e-9);
    let count = series.len().max(1);
    let mut pts = String::new();
    let mut dots = String::new();
    for (idx, (_, val)) in series.iter().enumerate() {
        let px = if count == 1 {
            pad_l + plot_w / 2.0
        } else {
            pad_l + (usize_f64(idx) / usize_f64(count - 1)) * plot_w
        };
        let py = pad_t + plot_h - ((val - min_v) / span) * plot_h;
        let _ = write!(pts, "{px:.1},{py:.1} ");
        let _ = write!(
            dots,
            "<circle cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"3.5\" fill=\"#5b9cf6\"/>"
        );
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{svg_w}\" height=\"{svg_h}\" \
style=\"background:#161820;font-family:system-ui,sans-serif;border-radius:8px\">\
<text x=\"16\" y=\"26\" fill=\"#dce0ec\" font-size=\"14\" font-weight=\"600\">{}</text>\
<line x1=\"{pad_l}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"#4a526e\"/>\
<polyline fill=\"none\" stroke=\"#5b9cf6\" stroke-width=\"2.5\" points=\"{pts}\"/>{dots}</svg>\n",
        xml_escape(title),
        pad_t + plot_h,
        pad_l + plot_w,
        pad_t + plot_h
    )
}

/// Render a zero-JS inline `<svg>` pie chart from non-negative `(label, value)` slices.
pub fn render_svg_pie_chart(series: &[(String, f64)], title: &str, width: usize) -> String {
    let w = width.clamp(420, 1000);
    let h = 280_usize;
    let (cx, cy, r) = (135.0_f64, 150.0_f64, 96.0_f64);
    let total: f64 = series
        .iter()
        .map(|(_, v)| v.max(0.0))
        .sum::<f64>()
        .max(1e-12);
    let mut angle = -std::f64::consts::FRAC_PI_2;
    let mut body = String::new();
    for (i, (lbl, raw)) in series.iter().enumerate() {
        let val = raw.max(0.0);
        let sweep = (val / total) * std::f64::consts::TAU;
        let (x1, y1) = (cx + r * angle.cos(), cy + r * angle.sin());
        angle += sweep;
        let (x2, y2) = (cx + r * angle.cos(), cy + r * angle.sin());
        let large = u8::from(sweep > std::f64::consts::PI);
        let color = PALETTE[i % PALETTE.len()];
        let _ = write!(
            body,
            "<path d=\"M {cx:.1} {cy:.1} L {x1:.1} {y1:.1} A {r:.1} {r:.1} 0 {large} 1 {x2:.1} {y2:.1} Z\" fill=\"{color}\"/>"
        );
        let ly = 64 + i * 20;
        let pct = (val / total) * 100.0;
        let _ = write!(
            body,
            "<rect x=\"270\" y=\"{}\" width=\"12\" height=\"12\" rx=\"2\" fill=\"{color}\"/>\
<text x=\"288\" y=\"{}\" fill=\"#dce0ec\" font-size=\"12\">{} ({pct:.1}%)</text>",
            ly - 10,
            ly,
            xml_escape(lbl)
        );
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" \
style=\"background:#161820;font-family:system-ui,sans-serif;border-radius:8px\">\
<text x=\"16\" y=\"26\" fill=\"#dce0ec\" font-size=\"14\" font-weight=\"600\">{}</text>{body}</svg>\n",
        xml_escape(title)
    )
}

/// Render a zero-JS inline `<svg>` scatter plot with an OLS linear trendline.
pub fn render_svg_scatter_chart(xs: &[f64], ys: &[f64], title: &str, width: usize) -> String {
    let w = width.clamp(380, 1200);
    let h = 280_usize;
    let (pad_l, pad_r, pad_t, pad_b) = (48.0, 24.0, 44.0, 36.0);
    let plot_w = usize_f64(w) - pad_l - pad_r;
    let plot_h = usize_f64(h) - pad_t - pad_b;
    let n = xs.len().min(ys.len());
    let (min_x, max_x) = bounds(&xs[..n]);
    let (min_y, max_y) = bounds(&ys[..n]);
    let (span_x, span_y) = ((max_x - min_x).max(1e-9), (max_y - min_y).max(1e-9));
    let mut body = String::new();
    let step = (n / 400).max(1);
    for i in (0..n).step_by(step) {
        let px = pad_l + ((xs[i] - min_x) / span_x) * plot_w;
        let py = pad_t + plot_h - ((ys[i] - min_y) / span_y) * plot_h;
        let _ = write!(
            body,
            "<circle cx=\"{px:.1}\" cy=\"{py:.1}\" r=\"2.8\" fill=\"#5b9cf6\" opacity=\"0.8\"/>"
        );
    }
    if n >= 2
        && let Ok(model) = fit_ridge(&xs[..n], &ys[..n], n, 1, 0.0)
    {
        let y0 = model.intercept + model.weights[0] * min_x;
        let y1 = model.intercept + model.weights[0] * max_x;
        let sy0 = pad_t + plot_h - ((y0 - min_y) / span_y) * plot_h;
        let sy1 = pad_t + plot_h - ((y1 - min_y) / span_y) * plot_h;
        let _ = write!(
            body,
            "<line x1=\"{pad_l:.1}\" y1=\"{sy0:.1}\" x2=\"{:.1}\" y2=\"{sy1:.1}\" stroke=\"#ff79c6\" stroke-width=\"2\" stroke-dasharray=\"5,4\"/>",
            pad_l + plot_w
        );
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" \
style=\"background:#161820;font-family:system-ui,sans-serif;border-radius:8px\">\
<text x=\"16\" y=\"26\" fill=\"#dce0ec\" font-size=\"14\" font-weight=\"600\">{}</text>{body}</svg>\n",
        xml_escape(title)
    )
}

fn bounds(vals: &[f64]) -> (f64, f64) {
    let min = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let max = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if min.is_finite() && max.is_finite() {
        (min, max)
    } else {
        (0.0, 1.0)
    }
}

fn usize_f64(n: usize) -> f64 {
    // ALLOW: SVG coordinates use f64.
    #[allow(clippy::cast_precision_loss)]
    {
        n as f64
    }
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{render_svg_line_chart, render_svg_pie_chart, render_svg_scatter_chart};

    #[test]
    fn renders_line_pie_and_scatter_svgs() {
        let s = vec![("A".into(), 10.0), ("B".into(), 20.0), ("C".into(), 15.0)];
        assert!(render_svg_line_chart(&s, "Line", 500).contains("<polyline"));
        assert!(render_svg_pie_chart(&s, "Pie", 500).contains("<path"));
        let sc = render_svg_scatter_chart(&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0], "Scatter", 500);
        assert!(sc.contains("<circle") && sc.contains("stroke-dasharray"));
    }
}
