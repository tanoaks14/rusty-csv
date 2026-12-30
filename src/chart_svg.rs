//! Zero-JS dark-mode inline `<svg>` horizontal bar chart renderer.

use std::fmt::Write as _;

/// Render a self-contained dark-mode inline `<svg>` horizontal bar chart.
pub fn render_svg_bar_chart(series: &[(String, f64)], title: &str, svg_width: usize) -> String {
    let w = svg_width.clamp(360, 1200);
    let row_h = 26_usize;
    let h = 44 + series.len() * row_h + 16;
    let label_x = 12_usize;
    let plot_x = 160_usize;
    let plot_w = w.saturating_sub(plot_x + 90);
    let min_v = series.iter().map(|(_, v)| *v).fold(0.0_f64, f64::min);
    let max_v = series.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let span = (max_v - min_v).max(1e-12);
    let zero_x = plot_x + scale_len((0.0 - min_v) / span, plot_w);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" \
style=\"background:#161820;font-family:system-ui,sans-serif;border-radius:8px\">\
<text x=\"{label_x}\" y=\"26\" fill=\"#dce0ec\" font-size=\"14\" font-weight=\"600\">{}</text>\
<line x1=\"{zero_x}\" y1=\"36\" x2=\"{zero_x}\" y2=\"{}\" stroke=\"#4a526e\" stroke-width=\"1\"/>",
        xml_escape(title),
        h - 14
    );
    for (idx, (lbl, val)) in series.iter().enumerate() {
        let y = 44 + idx * row_h;
        let end_x = plot_x + scale_len((*val - min_v) / span, plot_w);
        let (bx, bw, fill) = if *val >= 0.0 {
            (zero_x, end_x.saturating_sub(zero_x).max(1), "#5b9cf6")
        } else {
            (end_x, zero_x.saturating_sub(end_x).max(1), "#f07178")
        };
        let short: String = lbl.chars().take(18).collect();
        let _ = write!(
            out,
            "<text x=\"{label_x}\" y=\"{}\" fill=\"#c3cbe0\" font-size=\"12\">{}</text>\
<rect x=\"{bx}\" y=\"{y}\" width=\"{bw}\" height=\"16\" rx=\"3\" fill=\"{fill}\"/>\
<text x=\"{}\" y=\"{}\" fill=\"#dce0ec\" font-size=\"11\">{val:.2}</text>",
            y + 13,
            xml_escape(&short),
            w.saturating_sub(82),
            y + 13
        );
    }
    out.push_str("</svg>\n");
    out
}

pub(crate) fn scale_len(ratio: f64, width: usize) -> usize {
    let clamped = ratio.clamp(0.0, 1.0);
    let denom = f64::from(u32::try_from(width.max(1)).unwrap_or(1));
    let mut len = 0;
    while len < width && (f64::from(u32::try_from(len).unwrap_or(0)) + 0.5) / denom <= clamped {
        len += 1;
    }
    len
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
