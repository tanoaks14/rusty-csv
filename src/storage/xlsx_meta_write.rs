//! Lossless OOXML `.xlsx` writer embedding named ranges, merged cells,
//! cell comments, and preserved `xl/styles.xml`.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::domain::workbook::Workbook;
use crate::error::AppResult;
use crate::storage::xlsx::{
    build_stored_zip, root_rels_xml, workbook_rels_xml, worksheet_xml, xml_escape,
};
use crate::storage::xlsx_meta::{CellComment, XlsxMetadata};

/// Write `wb` plus `meta` to `path` as a valid `.xlsx` archive.
pub fn write_workbook_xlsx_with_meta(
    path: impl AsRef<Path>,
    wb: &Workbook,
    meta: &XlsxMetadata,
) -> AppResult<()> {
    let bytes = build_workbook_xlsx_bytes_with_meta(wb, meta)?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&bytes)?;
    w.flush()?;
    Ok(())
}

/// Build `.xlsx` bytes containing sheets plus all metadata in `meta`.
pub fn build_workbook_xlsx_bytes_with_meta(
    wb: &Workbook,
    meta: &XlsxMetadata,
) -> AppResult<Vec<u8>> {
    let comment_sheets: BTreeSet<usize> = meta.comments.iter().map(|c| c.sheet_idx).collect();
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(wb.len() + 6);
    files.push((
        "[Content_Types].xml".to_owned(),
        content_types_meta_xml(wb.len(), &comment_sheets),
    ));
    files.push(("_rels/.rels".to_owned(), root_rels_xml()));
    files.push(("xl/workbook.xml".to_owned(), workbook_meta_xml(wb, meta)));
    files.push((
        "xl/_rels/workbook.xml.rels".to_owned(),
        workbook_rels_xml(wb.len()),
    ));
    let styles = meta
        .styles_xml
        .clone()
        .unwrap_or_else(crate::storage::xlsx_styles::styles_xml);
    files.push(("xl/styles.xml".to_owned(), styles));

    for (idx, (_, sheet)) in wb.sheets().iter().enumerate() {
        let mut xml = worksheet_xml(sheet);
        let merges: Vec<&str> = meta
            .merged_cells
            .iter()
            .filter(|(si, _)| *si == idx)
            .map(|(_, r)| r.as_str())
            .collect();
        if !merges.is_empty() {
            xml = inject_merge_cells(&xml, &merges);
        }
        files.push((format!("xl/worksheets/sheet{}.xml", idx + 1), xml));
        if comment_sheets.contains(&idx) {
            let sheet_comments: Vec<&CellComment> = meta
                .comments
                .iter()
                .filter(|c| c.sheet_idx == idx)
                .collect();
            files.push((
                format!("xl/comments{}.xml", idx + 1),
                comments_xml(&sheet_comments),
            ));
            files.push((
                format!("xl/worksheets/_rels/sheet{}.xml.rels", idx + 1),
                sheet_comment_rels_xml(idx + 1),
            ));
        }
    }
    build_stored_zip(&files)
}

fn content_types_meta_xml(sheet_count: usize, comment_sheets: &BTreeSet<usize>) -> Vec<u8> {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>",
    );
    for i in 1..=sheet_count {
        let _ = write!(
            s,
            "<Override PartName=\"/xl/worksheets/sheet{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        );
    }
    for &si in comment_sheets {
        let i = si + 1;
        let _ = write!(
            s,
            "<Override PartName=\"/xl/comments{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>"
        );
    }
    s.push_str("</Types>");
    s.into_bytes()
}

fn workbook_meta_xml(wb: &Workbook, meta: &XlsxMetadata) -> Vec<u8> {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    for (idx, (name, _)) in wb.sheets().iter().enumerate() {
        let id = idx + 1;
        let _ = write!(
            s,
            "<sheet name=\"{}\" sheetId=\"{id}\" r:id=\"rId{id}\"/>",
            xml_escape(name)
        );
    }
    s.push_str("</sheets>");
    let mut names: Vec<(&str, &str)> = meta.named_ranges.iter().collect();
    names.sort_unstable_by_key(|&(k, _)| k);
    if !names.is_empty() {
        s.push_str("<definedNames>");
        for (name, target) in names {
            let _ = write!(
                s,
                "<definedName name=\"{}\">{}</definedName>",
                xml_escape(name),
                xml_escape(target)
            );
        }
        s.push_str("</definedNames>");
    }
    s.push_str("</workbook>");
    s.into_bytes()
}

fn inject_merge_cells(ws_xml: &[u8], merges: &[&str]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(ws_xml) else {
        return ws_xml.to_vec();
    };
    let mut block = format!("<mergeCells count=\"{}\">", merges.len());
    for m in merges {
        let _ = write!(block, "<mergeCell ref=\"{}\"/>", xml_escape(m));
    }
    block.push_str("</mergeCells>");
    text.replace("</worksheet>", &format!("{block}</worksheet>"))
        .into_bytes()
}

fn comments_xml(comments: &[&CellComment]) -> Vec<u8> {
    let mut authors: Vec<String> = Vec::new();
    for c in comments {
        if !authors.iter().any(|a| a == &c.author) {
            authors.push(c.author.clone());
        }
    }
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<comments xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><authors>",
    );
    for a in &authors {
        let _ = write!(s, "<author>{}</author>", xml_escape(a));
    }
    s.push_str("</authors><commentList>");
    for c in comments {
        let aid = authors.iter().position(|a| a == &c.author).unwrap_or(0);
        let _ = write!(
            s,
            "<comment ref=\"{}\" authorId=\"{aid}\"><text><t>{}</t></text></comment>",
            xml_escape(&c.cell_ref),
            xml_escape(&c.text)
        );
    }
    s.push_str("</commentList></comments>");
    s.into_bytes()
}

fn sheet_comment_rels_xml(sheet_num: usize) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments\" Target=\"../comments{sheet_num}.xml\"/>\
</Relationships>"
    )
    .into_bytes()
}
