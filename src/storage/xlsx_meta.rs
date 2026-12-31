//! Lossless OOXML `.xlsx` metadata extraction: defined/named ranges,
//! merged cell regions, cell comments/notes, and raw `xl/styles.xml`.

use std::fmt::Write as _;
use std::path::Path;

use crate::error::AppResult;
use crate::formula::NamedRanges;
use crate::storage::xlsx_read::{attr_value, between_tag, read_capped, xml_unescape};
use crate::storage::zip_read::extract_zip;

pub use crate::storage::xlsx_meta_write::{
    build_workbook_xlsx_bytes_with_meta, write_workbook_xlsx_with_meta,
};

/// Single cell comment/note attached to a worksheet cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellComment {
    pub sheet_idx: usize,
    pub cell_ref: String,
    pub author: String,
    pub text: String,
}

/// Preserved OOXML workbook metadata for lossless `.xlsx` round-trips.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XlsxMetadata {
    pub named_ranges: NamedRanges,
    pub merged_cells: Vec<(usize, String)>,
    pub comments: Vec<CellComment>,
    pub styles_xml: Option<Vec<u8>>,
}

/// Read OOXML metadata from an `.xlsx` file on disk.
pub fn read_xlsx_metadata(path: impl AsRef<Path>) -> AppResult<XlsxMetadata> {
    let bytes = read_capped(path.as_ref())?;
    extract_xlsx_metadata(&bytes)
}

/// Extract named ranges, merged cells, comments, and raw styles from `.xlsx` bytes.
pub fn extract_xlsx_metadata(bytes: &[u8]) -> AppResult<XlsxMetadata> {
    let entries = extract_zip(bytes)?;
    let mut meta = XlsxMetadata {
        styles_xml: entries.get("xl/styles.xml").cloned(),
        ..XlsxMetadata::default()
    };
    if let Some(wb_bytes) = entries.get("xl/workbook.xml")
        && let Ok(xml) = std::str::from_utf8(wb_bytes)
    {
        parse_defined_names(xml, &mut meta.named_ranges);
    }
    for idx in 1..=64_usize {
        let sheet_key = format!("xl/worksheets/sheet{idx}.xml");
        let Some(sheet_bytes) = entries.get(&sheet_key) else {
            break;
        };
        if let Ok(xml) = std::str::from_utf8(sheet_bytes) {
            parse_merge_cells(xml, idx - 1, &mut meta.merged_cells);
        }
        let comment_key = format!("xl/comments{idx}.xml");
        if let Some(cb) = entries.get(&comment_key)
            && let Ok(cxml) = std::str::from_utf8(cb)
        {
            parse_comments(cxml, idx - 1, &mut meta.comments);
        }
    }
    Ok(meta)
}

/// Format a human-readable summary of [`XlsxMetadata`].
pub fn format_xlsx_metadata(meta: &XlsxMetadata) -> String {
    let mut names: Vec<(&str, &str)> = meta.named_ranges.iter().collect();
    names.sort_unstable_by_key(|&(k, _)| k);
    let styles_len = meta.styles_xml.as_ref().map_or(0, Vec::len);
    let mut out = format!(
        "XLSX Metadata: named_ranges={} merged_cells={} comments={} styles_bytes={styles_len}\n",
        names.len(),
        meta.merged_cells.len(),
        meta.comments.len()
    );
    for (k, v) in &names {
        let _ = writeln!(out, "  name {k} = {v}");
    }
    for (si, r) in &meta.merged_cells {
        let _ = writeln!(out, "  merge sheet{} {r}", si + 1);
    }
    for c in &meta.comments {
        let _ = writeln!(
            out,
            "  comment sheet{} {} ({}): {}",
            c.sheet_idx + 1,
            c.cell_ref,
            c.author,
            c.text
        );
    }
    out
}

fn parse_defined_names(xml: &str, out: &mut NamedRanges) {
    let mut rest = xml;
    while let Some(pos) = rest.find("<definedName ") {
        let after = &rest[pos + 13..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let attrs = &after[..gt];
        let body_rest = &after[gt + 1..];
        let Some(end) = body_rest.find("</definedName>") else {
            break;
        };
        if let Some(name) = attr_value(attrs, "name") {
            let raw_target = xml_unescape(body_rest[..end].trim());
            let clean = raw_target
                .rsplit_once('!')
                .map_or(raw_target.as_str(), |(_, rhs)| rhs)
                .replace('$', "");
            let _ = out.define(name, &clean);
        }
        rest = &body_rest[end + 14..];
    }
}

fn parse_merge_cells(xml: &str, sheet_idx: usize, out: &mut Vec<(usize, String)>) {
    let mut rest = xml;
    while let Some(pos) = rest.find("<mergeCell ") {
        let after = &rest[pos + 11..];
        let Some(gt) = after.find('>') else {
            break;
        };
        if let Some(r) = attr_value(&after[..gt], "ref") {
            out.push((sheet_idx, xml_unescape(r)));
        }
        rest = &after[gt + 1..];
    }
}

fn parse_comments(xml: &str, sheet_idx: usize, out: &mut Vec<CellComment>) {
    let mut authors = Vec::new();
    let mut a_rest = xml;
    while let Some((author, tail)) = between_tag(a_rest, "author") {
        authors.push(xml_unescape(author));
        a_rest = tail;
    }
    let mut rest = xml;
    while let Some(pos) = rest.find("<comment ") {
        let after = &rest[pos + 9..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let attrs = &after[..gt];
        let body_rest = &after[gt + 1..];
        let Some(end) = body_rest.find("</comment>") else {
            break;
        };
        let block = &body_rest[..end];
        let cell_ref = attr_value(attrs, "ref").map_or_else(String::new, xml_unescape);
        let author_idx = attr_value(attrs, "authorId")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let author = authors.get(author_idx).cloned().unwrap_or_default();
        let text = between_tag(block, "t").map_or_else(String::new, |(t, _)| xml_unescape(t));
        if !cell_ref.is_empty() {
            out.push(CellComment {
                sheet_idx,
                cell_ref,
                author,
                text,
            });
        }
        rest = &body_rest[end + 10..];
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CellComment, XlsxMetadata, build_workbook_xlsx_bytes_with_meta, extract_xlsx_metadata,
        format_xlsx_metadata,
    };
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::domain::workbook::Workbook;
    use crate::error::AppResult;
    use crate::formula::{NamedRanges, eval_sheet_formula_named};
    use crate::storage::xlsx_read::read_xlsx_bytes;

    #[test]
    fn round_trips_named_ranges_merges_comments_and_styles() -> AppResult<()> {
        let mut s = Sheet::new(vec!["item".into(), "price".into(), "tax".into()], vec![]);
        s.set_input("A1", "Widget")?;
        s.set_input("B1", "100")?;
        s.set_input("C1", "0.15")?;
        let wb = Workbook::new("Sheet1".into(), s);

        let mut names = NamedRanges::new();
        names.define("PRICE_CELL", "B1")?;
        names.define("TAX_RATE", "C1")?;
        let custom_style = b"<?xml version=\"1.0\"?><styleSheet custom=\"1\"/>".to_vec();
        let meta = XlsxMetadata {
            named_ranges: names,
            merged_cells: vec![(0, "A1:C1".into())],
            comments: vec![CellComment {
                sheet_idx: 0,
                cell_ref: "B2".into(),
                author: "Analyst".into(),
                text: "Verified unit price".into(),
            }],
            styles_xml: Some(custom_style.clone()),
        };

        let bytes = build_workbook_xlsx_bytes_with_meta(&wb, &meta)?;
        let got = extract_xlsx_metadata(&bytes)?;
        assert_eq!(got.merged_cells, vec![(0, "A1:C1".into())]);
        assert_eq!(got.comments.len(), 1);
        assert_eq!(got.comments[0].author, "Analyst");
        assert_eq!(got.comments[0].text, "Verified unit price");
        assert_eq!(got.styles_xml.as_deref(), Some(custom_style.as_slice()));
        assert!(format_xlsx_metadata(&got).contains("TAX_RATE"));

        let loaded = read_xlsx_bytes(&bytes)?;
        let val = eval_sheet_formula_named(&loaded, &got.named_ranges, "=PRICE_CELL*(1+TAX_RATE)")?;
        assert!(matches!(val, Value::Number(n) if (n - 115.0).abs() < 1e-9));
        Ok(())
    }
}
