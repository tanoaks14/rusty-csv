//! Excel-style terminal grid renderer for a [`Sheet`].

use std::fmt::Write as _;
use std::ops::Range;

use crate::domain::address::index_to_col;
use crate::domain::formula::Value;
use crate::domain::sheet::Sheet;
use crate::formula::{SheetResolver, format_value};

/// Maximum displayed width for any single column.
const MAX_COL_WIDTH: usize = 24;
/// Minimum displayed width for any single column.
const MIN_COL_WIDTH: usize = 4;

/// Viewport window defining which rows and columns to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridView {
    pub row_offset: usize,
    pub row_limit: usize,
    pub col_offset: usize,
    pub col_limit: usize,
}

impl Default for GridView {
    fn default() -> Self {
        Self {
            row_offset: 0,
            row_limit: 25,
            col_offset: 0,
            col_limit: 12,
        }
    }
}

/// Render the visible slice of `sheet` as an aligned spreadsheet table with
/// A1 column letters, header names, and 1-based row numbers.
pub fn render_grid(sheet: &Sheet, view: &GridView) -> String {
    if sheet.ncols() == 0 {
        return "(empty sheet)\n".to_owned();
    }
    let col_start = view.col_offset.min(sheet.ncols());
    let col_end = col_start.saturating_add(view.col_limit).min(sheet.ncols());
    let row_start = view.row_offset.min(sheet.nrows());
    let row_end = row_start.saturating_add(view.row_limit).min(sheet.nrows());

    let resolver = SheetResolver::new(sheet);
    let mut window = Vec::with_capacity(row_end.saturating_sub(row_start));
    for r in row_start..row_end {
        let mut row_vals = Vec::with_capacity(col_end.saturating_sub(col_start));
        for c in col_start..col_end {
            row_vals.push(
                resolver
                    .eval_coords(c, r)
                    .unwrap_or_else(|| Value::Text(String::new())),
            );
        }
        window.push(row_vals);
    }

    let row_num_w = row_end.max(1).to_string().len().max(3);
    let widths: Vec<usize> = (col_start..col_end)
        .enumerate()
        .map(|(off, c)| measure_col_width(sheet, &window, c, off))
        .collect();

    let mut out = String::new();
    let sep = build_separator(row_num_w, &widths);

    out.push_str(&sep);
    push_letter_row(&mut out, row_num_w, col_start, &widths);
    push_header_row(&mut out, sheet, row_num_w, col_start, &widths);
    out.push_str(&sep);

    for (win_r, row) in window.iter().enumerate() {
        let _ = write!(out, "| {:>row_num_w$} ", row_start + win_r + 1);
        for (offset, &width) in widths.iter().enumerate() {
            let val = &row[offset];
            let text = truncate(&format_value(val), width);
            if matches!(val, Value::Number(_)) {
                let _ = write!(out, "| {text:>width$} ");
            } else {
                let _ = write!(out, "| {text:<width$} ");
            }
        }
        out.push_str("|\n");
    }
    out.push_str(&sep);
    push_status(&mut out, sheet, row_start..row_end, col_start..col_end);
    out
}

fn measure_col_width(sheet: &Sheet, window: &[Vec<Value>], col: usize, offset: usize) -> usize {
    let mut width = MIN_COL_WIDTH
        .max(index_to_col(col).chars().count())
        .max(sheet.headers()[col].chars().count());
    for row in window {
        let len = format_value(&row[offset]).chars().count();
        width = width.max(len);
    }
    width.min(MAX_COL_WIDTH)
}

fn build_separator(row_num_w: usize, widths: &[usize]) -> String {
    let mut sep = format!("+{}", "-".repeat(row_num_w + 2));
    for &w in widths {
        sep.push('+');
        sep.push_str(&"-".repeat(w + 2));
    }
    sep.push_str("+\n");
    sep
}

fn push_letter_row(out: &mut String, row_num_w: usize, col_start: usize, widths: &[usize]) {
    let _ = write!(out, "| {:row_num_w$} ", "");
    for (offset, &w) in widths.iter().enumerate() {
        let label = index_to_col(col_start + offset);
        let _ = write!(out, "| {label:^w$} ");
    }
    out.push_str("|\n");
}

fn push_header_row(
    out: &mut String,
    sheet: &Sheet,
    row_num_w: usize,
    col_start: usize,
    widths: &[usize],
) {
    let _ = write!(out, "| {:>row_num_w$} ", "#");
    for (offset, &w) in widths.iter().enumerate() {
        let name = truncate(&sheet.headers()[col_start + offset], w);
        let _ = write!(out, "| {name:<w$} ");
    }
    out.push_str("|\n");
}

fn push_status(out: &mut String, sheet: &Sheet, rows: Range<usize>, cols: Range<usize>) {
    let shown_rows = if sheet.nrows() == 0 {
        "0 of 0".to_owned()
    } else {
        format!("{}-{} of {}", rows.start + 1, rows.end, sheet.nrows())
    };
    let shown_cols = if sheet.ncols() == 0 {
        "none".to_owned()
    } else {
        format!(
            "{}-{} of {}",
            index_to_col(cols.start),
            index_to_col(cols.end.saturating_sub(1)),
            sheet.ncols()
        )
    };
    let _ = writeln!(out, "Rows {shown_rows} | Cols {shown_cols}");
}

fn truncate(text: &str, max_chars: usize) -> String {
    let clean = text.replace(['\n', '\r'], " ");
    let count = clean.chars().count();
    if count <= max_chars {
        return clean;
    }
    if max_chars <= 1 {
        return clean.chars().take(max_chars).collect();
    }
    let mut out: String = clean.chars().take(max_chars - 1).collect();
    out.push('~');
    out
}

#[cfg(test)]
mod tests {
    use super::{GridView, render_grid};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn renders_excel_letters_headers_and_formula_values() -> AppResult<()> {
        let mut sheet = Sheet::new(
            vec!["item".to_owned(), "qty".to_owned(), "total".to_owned()],
            vec![],
        );
        sheet.set_input("A1", "apple")?;
        sheet.set_input("B1", "3")?;
        sheet.set_input("C1", "=B1 * 10")?;
        let rendered = render_grid(&sheet, &GridView::default());
        assert!(rendered.contains('A'));
        assert!(rendered.contains("total"));
        assert!(rendered.contains("30"));
        assert!(rendered.contains("Rows 1-1 of 1"));
        Ok(())
    }

    #[test]
    fn handles_empty_sheet() {
        let sheet = Sheet::new(vec![], vec![]);
        assert_eq!(render_grid(&sheet, &GridView::default()), "(empty sheet)\n");
    }
}
