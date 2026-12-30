//! Zero-dependency OOXML `.xlsx` reader for stored ZIP archives (method 0).
//!
//! Round-trips with [`crate::storage::xlsx`] and supports inline strings
//! (`t="inlineStr"`), shared strings (`xl/sharedStrings.xml`, `t="s"`), numbers,
//! booleans (`t="b"`), cached string formulas (`t="str"`), and `<f>` formulas.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::error::{AppError, AppResult};

const MAX_XLSX_BYTES: u64 = 64 * 1024 * 1024;
const LOCAL_SIG: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

/// Read the first worksheet of a stored-ZIP `.xlsx` file into a [`Sheet`].
pub fn read_xlsx_sheet(path: impl AsRef<Path>) -> AppResult<Sheet> {
    let meta = fs::metadata(path.as_ref())?;
    if meta.len() > MAX_XLSX_BYTES {
        return Err(AppError::InvalidInput(format!(
            "xlsx file is {} bytes (exceeds {MAX_XLSX_BYTES}-byte limit)",
            meta.len()
        )));
    }
    let mut reader = BufReader::new(File::open(path.as_ref())?).take(MAX_XLSX_BYTES + 1);
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    read_xlsx_bytes(&bytes)
}

/// Parse the first worksheet from raw stored-ZIP `.xlsx` bytes.
pub fn read_xlsx_bytes(bytes: &[u8]) -> AppResult<Sheet> {
    let entries = extract_stored_zip(bytes)?;
    let shared = entries
        .get("xl/sharedStrings.xml")
        .map(|b| parse_shared_strings(std::str::from_utf8(b).unwrap_or("")))
        .unwrap_or_default();
    let sheet_bytes = entries
        .get("xl/worksheets/sheet1.xml")
        .ok_or_else(|| AppError::Storage("missing xl/worksheets/sheet1.xml".to_owned()))?;
    let xml = std::str::from_utf8(sheet_bytes)
        .map_err(|_| AppError::Storage("worksheet XML is not valid UTF-8".to_owned()))?;
    Ok(parse_worksheet(xml, &shared))
}

fn extract_stored_zip(data: &[u8]) -> AppResult<HashMap<String, Vec<u8>>> {
    let mut files = HashMap::new();
    let mut pos = 0_usize;
    while pos + 30 <= data.len() {
        if data[pos..pos + 4] != LOCAL_SIG {
            break;
        }
        let method = read_u16_le(data, pos + 8)?;
        let comp_size = usize::try_from(read_u32_le(data, pos + 18)?)
            .map_err(|_| AppError::Storage("zip entry size overflow".to_owned()))?;
        let name_len = usize::from(read_u16_le(data, pos + 26)?);
        let extra_len = usize::from(read_u16_le(data, pos + 28)?);
        let name_start = pos + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or_else(|| AppError::Storage("zip entry bounds overflow".to_owned()))?;
        if data_end > data.len() {
            return Err(AppError::Storage("truncated zip entry".to_owned()));
        }
        if method != 0 {
            return Err(AppError::InvalidInput(format!(
                "unsupported ZIP compression method {method} (only stored method 0 is supported without zlib)"
            )));
        }
        let name = std::str::from_utf8(&data[name_start..name_start + name_len])
            .map_err(|_| AppError::Storage("zip entry name is not valid UTF-8".to_owned()))?;
        files.insert(name.to_owned(), data[data_start..data_end].to_vec());
        pos = data_end;
    }
    if files.is_empty() {
        return Err(AppError::Storage("no ZIP local entries found".to_owned()));
    }
    Ok(files)
}

fn parse_shared_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(si_start) = rest.find("<si") {
        let after = &rest[si_start..];
        let Some(si_end) = after.find("</si>") else {
            break;
        };
        let block = &after[..si_end];
        let mut combined = String::new();
        let mut inner = block;
        while let Some(t_body) = between_tag(inner, "t") {
            combined.push_str(&xml_unescape(t_body.0));
            inner = t_body.1;
        }
        out.push(combined);
        rest = &after[si_end + 5..];
    }
    out
}

fn parse_worksheet(xml: &str, shared: &[String]) -> Sheet {
    let mut row_map: Vec<Vec<(usize, CellEntry)>> = Vec::new();
    let mut max_col = 0_usize;
    let mut rest = xml;
    while let Some(row_start) = rest.find("<row ") {
        let after = &rest[row_start..];
        let Some(row_end) = after.find("</row>") else {
            break;
        };
        let block = &after[..row_end];
        let cells = parse_row_cells(block, shared);
        for &(c, _) in &cells {
            max_col = max_col.max(c + 1);
        }
        row_map.push(cells);
        rest = &after[row_end + 6..];
    }
    if row_map.is_empty() || max_col == 0 {
        return Sheet::new(Vec::new(), Vec::new());
    }
    let mut headers = vec![String::new(); max_col];
    for (c, entry) in row_map.remove(0) {
        if c < max_col {
            headers[c] = match entry {
                CellEntry::Value(v) => crate::formula::format_value(&v),
                CellEntry::Formula(f) => f,
                CellEntry::Empty => String::new(),
            };
        }
    }
    let mut rows = Vec::with_capacity(row_map.len());
    for cells in row_map {
        let mut row = vec![CellEntry::Empty; max_col];
        for (c, entry) in cells {
            if c < max_col {
                row[c] = entry;
            }
        }
        rows.push(row);
    }
    Sheet::new(headers, rows)
}

fn parse_row_cells(row_xml: &str, shared: &[String]) -> Vec<(usize, CellEntry)> {
    let mut out = Vec::new();
    let mut rest = row_xml;
    while let Some(pos) = rest.find("<c ") {
        let after = &rest[pos + 3..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let attrs = &after[..gt];
        let col = attr_value(attrs, "r")
            .and_then(|r| {
                let letters: String = r.chars().take_while(char::is_ascii_alphabetic).collect();
                col_to_index(&letters)
            })
            .unwrap_or(out.len());
        if attrs.ends_with('/') {
            rest = &after[gt + 1..];
            continue;
        }
        let body_after = &after[gt + 1..];
        let Some(end_c) = body_after.find("</c>") else {
            break;
        };
        let body = &body_after[..end_c];
        let cell_type = attr_value(attrs, "t").unwrap_or("");
        let entry = decode_cell(cell_type, body, shared);
        out.push((col, entry));
        rest = &body_after[end_c + 4..];
    }
    out
}

fn decode_cell(cell_type: &str, body: &str, shared: &[String]) -> CellEntry {
    if let Some((f_text, _)) = between_tag(body, "f") {
        let decoded = xml_unescape(f_text);
        let stripped = decoded.trim().strip_prefix('=').unwrap_or(decoded.trim());
        return CellEntry::Formula(stripped.to_owned());
    }
    match cell_type {
        "inlineStr" => between_tag(body, "t").map_or(CellEntry::Empty, |(t, _)| {
            CellEntry::Value(Value::Text(xml_unescape(t)))
        }),
        "s" => between_tag(body, "v")
            .and_then(|(v, _)| v.trim().parse::<usize>().ok())
            .and_then(|idx| shared.get(idx))
            .map_or(CellEntry::Empty, |s| {
                CellEntry::Value(Value::Text(s.clone()))
            }),
        "b" => between_tag(body, "v").map_or(CellEntry::Empty, |(v, _)| {
            CellEntry::Value(Value::Bool(v.trim() == "1"))
        }),
        "str" => between_tag(body, "v").map_or(CellEntry::Empty, |(v, _)| {
            CellEntry::Value(Value::Text(xml_unescape(v)))
        }),
        _ => between_tag(body, "v")
            .and_then(|(v, _)| v.trim().parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .map_or(CellEntry::Empty, |n| CellEntry::Value(Value::Number(n))),
    }
}

fn between_tag<'a>(xml: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = xml.find(&open)?;
    let after_open = &xml[start + open.len()..];
    let gt = after_open.find('>')?;
    if !after_open.starts_with('>') && !after_open.starts_with(' ') {
        return None;
    }
    let body = &after_open[gt + 1..];
    let end = body.find(&close)?;
    Some((&body[..end], &body[end + close.len()..]))
}

fn attr_value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let start = attrs.find(&pat)? + pat.len();
    let rest = &attrs[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn xml_unescape(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn read_u16_le(data: &[u8], off: usize) -> AppResult<u16> {
    let slice = data
        .get(off..off + 2)
        .ok_or_else(|| AppError::Storage("unexpected EOF reading u16".to_owned()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> AppResult<u32> {
    let slice = data
        .get(off..off + 4)
        .ok_or_else(|| AppError::Storage("unexpected EOF reading u32".to_owned()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[cfg(test)]
mod tests {
    use super::read_xlsx_bytes;
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::domain::workbook::Workbook;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;
    use crate::storage::xlsx::build_workbook_xlsx_bytes;

    #[test]
    fn round_trips_sheet_through_xlsx_writer_and_reader() -> AppResult<()> {
        let mut s = Sheet::new(vec!["item".to_owned(), "qty".to_owned()], vec![]);
        s.set_input("A1", "Alpha & Beta")?;
        s.set_input("B1", "42")?;
        s.set_input("A2", "Gamma")?;
        s.set_input("B2", "=B1*2")?;
        let wb = Workbook::new("Data".to_owned(), s);
        let bytes = build_workbook_xlsx_bytes(&wb)?;
        let back = read_xlsx_bytes(&bytes)?;
        assert_eq!(back.headers(), &["item", "qty"]);
        let vals = eval_sheet_all(&back);
        assert_eq!(vals[0][0], Value::Text("Alpha & Beta".to_owned()));
        assert_eq!(vals[0][1], Value::Number(42.0));
        assert_eq!(vals[1][1], Value::Number(84.0));
        Ok(())
    }
}
