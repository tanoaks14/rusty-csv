//! Zero-dependency OOXML `.xlsx` exporter (pure safe Rust CRC32 + stored ZIP).
//!
//! Exports single sheets or multi-sheet [`Workbook`]s with numbers, booleans,
//! inline strings, and cached formula results (`<f>` + `<v>`). Opens directly
//! in Microsoft Excel, `LibreOffice` Calc, and Google Sheets.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::domain::address::index_to_col;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::domain::workbook::Workbook;
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};

/// Export a single [`Sheet`] as an `.xlsx` file.
pub fn write_sheet_xlsx(path: impl AsRef<Path>, sheet: &Sheet, sheet_name: &str) -> AppResult<()> {
    let wb = Workbook::new(sheet_name.to_owned(), sheet.clone());
    write_workbook_xlsx(path, &wb)
}

/// Export a multi-sheet [`Workbook`] as an `.xlsx` file.
pub fn write_workbook_xlsx(path: impl AsRef<Path>, wb: &Workbook) -> AppResult<()> {
    let bytes = build_workbook_xlsx_bytes(wb)?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&bytes)?;
    w.flush()?;
    Ok(())
}

/// Build the complete `.xlsx` ZIP archive bytes in memory.
pub fn build_workbook_xlsx_bytes(wb: &Workbook) -> AppResult<Vec<u8>> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(wb.len() + 4);
    files.push((
        "[Content_Types].xml".to_owned(),
        content_types_xml(wb.len()),
    ));
    files.push(("_rels/.rels".to_owned(), root_rels_xml()));
    files.push(("xl/workbook.xml".to_owned(), workbook_xml(wb)));
    files.push((
        "xl/_rels/workbook.xml.rels".to_owned(),
        workbook_rels_xml(wb.len()),
    ));
    files.push((
        "xl/styles.xml".to_owned(),
        crate::storage::xlsx_styles::styles_xml(),
    ));
    for (idx, (_, sheet)) in wb.sheets().iter().enumerate() {
        let xml = worksheet_xml(sheet);
        files.push((format!("xl/worksheets/sheet{}.xml", idx + 1), xml));
    }
    build_stored_zip(&files)
}

pub(crate) fn content_types_xml(sheet_count: usize) -> Vec<u8> {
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
    s.push_str("</Types>");
    s.into_bytes()
}

pub(crate) fn root_rels_xml() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>"
        .to_vec()
}

pub(crate) fn workbook_xml(wb: &Workbook) -> Vec<u8> {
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
    s.push_str("</sheets></workbook>");
    s.into_bytes()
}

pub(crate) fn workbook_rels_xml(sheet_count: usize) -> Vec<u8> {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for i in 1..=sheet_count {
        let _ = write!(
            s,
            "<Relationship Id=\"rId{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{i}.xml\"/>"
        );
    }
    let styles_id = sheet_count + 1;
    let _ = write!(
        s,
        "<Relationship Id=\"rId{styles_id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>"
    );
    s.push_str("</Relationships>");
    s.into_bytes()
}

pub(crate) fn worksheet_xml(sheet: &Sheet) -> Vec<u8> {
    let matrix = eval_sheet_all(sheet);
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>",
    );
    s.push_str("<cols>");
    for (c, hdr) in sheet.headers().iter().enumerate() {
        let mut w = hdr.chars().count();
        for row in matrix.iter().take(200) {
            w = w.max(format_value(&row[c]).chars().count());
        }
        let col_1 = c + 1;
        let width = (w + 3).clamp(10, 42);
        let _ = write!(
            s,
            "<col min=\"{col_1}\" max=\"{col_1}\" width=\"{width}\" customWidth=\"1\"/>"
        );
    }
    s.push_str("</cols><sheetData>");
    // Header row (Excel row 1, bold dark fill s="1").
    s.push_str("<row r=\"1\">");
    for (c, hdr) in sheet.headers().iter().enumerate() {
        let r_ref = format!("{}1", index_to_col(c));
        let _ = write!(
            s,
            "<c r=\"{r_ref}\" s=\"1\" t=\"inlineStr\"><is><t>{}</t></is></c>",
            xml_escape(hdr)
        );
    }
    s.push_str("</row>");
    // Data rows (Excel row 2+).
    for (r_idx, row) in matrix.iter().enumerate() {
        let excel_r = r_idx + 2;
        let _ = write!(s, "<row r=\"{excel_r}\">");
        for (c_idx, val) in row.iter().enumerate() {
            let cell_ref = format!("{}{excel_r}", index_to_col(c_idx));
            let formula = match sheet.get(c_idx, r_idx) {
                Some(CellEntry::Formula(f)) => Some(f.as_str()),
                _ => None,
            };
            write_cell_xml(&mut s, &cell_ref, val, formula);
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData></worksheet>");
    s.into_bytes()
}

fn write_cell_xml(out: &mut String, cell_ref: &str, val: &Value, formula: Option<&str>) {
    if let Some(f) = formula {
        let shifted = crate::formula::shift_formula(f, 0, 1);
        let _ = write!(out, "<c r=\"{cell_ref}\"><f>{}</f>", xml_escape(&shifted));
        if let Value::Number(n) = val
            && n.is_finite()
        {
            let _ = write!(out, "<v>{n}</v>");
        }
        out.push_str("</c>");
        return;
    }
    match val {
        Value::Number(n) if n.is_finite() => {
            let _ = write!(out, "<c r=\"{cell_ref}\"><v>{n}</v></c>");
        }
        Value::Bool(b) => {
            let flag = u8::from(*b);
            let _ = write!(out, "<c r=\"{cell_ref}\" t=\"b\"><v>{flag}</v></c>");
        }
        _ => {
            let text = xml_escape(&format_value(val));
            let _ = write!(
                out,
                "<c r=\"{cell_ref}\" t=\"inlineStr\"><is><t>{text}</t></is></c>"
            );
        }
    }
}

pub(crate) fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub(crate) fn build_stored_zip(entries: &[(String, Vec<u8>)]) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name_b = name.as_bytes();
        let name_len = u16::try_from(name_b.len())
            .map_err(|_| AppError::Storage("zip entry name too long".to_owned()))?;
        let data_len = u32::try_from(data.len())
            .map_err(|_| AppError::Storage("zip entry exceeds 4 GiB".to_owned()))?;
        let offset = u32::try_from(out.len())
            .map_err(|_| AppError::Storage("zip archive exceeds 4 GiB".to_owned()))?;
        let crc = crc32(data);

        // Local file header (signature PK\x03\x04).
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // compression: stored
        out.extend_from_slice(&0_u32.to_le_bytes()); // mod time/date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);

        // Central directory header (signature PK\x01\x02).
        central.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        central.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes());
        central.extend_from_slice(&0_u32.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&data_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&[0_u8; 8]); // extra/comment/disk/int_attrs
        central.extend_from_slice(&0_u32.to_le_bytes()); // ext attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }
    let cd_offset = u32::try_from(out.len())
        .map_err(|_| AppError::Storage("zip cd offset overflow".to_owned()))?;
    let cd_size = u32::try_from(central.len())
        .map_err(|_| AppError::Storage("zip cd size overflow".to_owned()))?;
    let count = u16::try_from(entries.len())
        .map_err(|_| AppError::Storage("zip entry count overflow".to_owned()))?;
    out.extend_from_slice(&central);
    write_zip_eocd(&mut out, count, cd_size, cd_offset);
    Ok(out)
}

fn write_zip_eocd(out: &mut Vec<u8>, count: u16, cd_size: u32, cd_offset: u32) {
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::{build_workbook_xlsx_bytes, crc32};
    use crate::domain::sheet::Sheet;
    use crate::domain::workbook::Workbook;
    use crate::error::AppResult;

    #[test]
    fn builds_valid_zip_xlsx_with_known_crc32() -> AppResult<()> {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let mut s = Sheet::new(
            vec!["item".to_owned(), "qty".to_owned(), "dbl".to_owned()],
            vec![],
        );
        s.set_input("A1", "apple & pear")?;
        s.set_input("B1", "3")?;
        s.set_input("C1", "=B1*2")?;
        let wb = Workbook::new("Sales".to_owned(), s);
        let bytes = build_workbook_xlsx_bytes(&wb)?;
        assert!(bytes.starts_with(b"PK\x03\x04"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("xl/worksheets/sheet1.xml"));
        assert!(text.contains("apple &amp; pear"));
        assert!(text.contains("<f>B2*2</f>"));
        Ok(())
    }
}
