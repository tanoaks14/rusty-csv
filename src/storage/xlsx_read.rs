//! Zero-dependency-XML OOXML `.xlsx` reader supporting stored (method 0) and
//! DEFLATE (method 8) ZIP archives via `miniz_oxide`, including multi-sheet
//! workbooks, shared strings, inline strings, numbers, booleans, and formulas.

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::domain::workbook::Workbook;
use crate::error::{AppError, AppResult};
use crate::storage::zip_read::extract_zip;

const MAX_XLSX_BYTES: u64 = 64 * 1024 * 1024;

/// Read the first worksheet of an `.xlsx` file (stored or DEFLATE) into a [`Sheet`].
pub fn read_xlsx_sheet(path: impl AsRef<Path>) -> AppResult<Sheet> {
    let bytes = read_capped(path.as_ref())?;
    read_xlsx_bytes(&bytes)
}

/// Read all worksheets of an `.xlsx` file into a multi-sheet [`Workbook`].
pub fn read_xlsx_workbook(path: impl AsRef<Path>) -> AppResult<Workbook> {
    let bytes = read_capped(path.as_ref())?;
    read_xlsx_workbook_bytes(&bytes)
}

/// Parse the first worksheet from raw `.xlsx` bytes.
pub fn read_xlsx_bytes(bytes: &[u8]) -> AppResult<Sheet> {
    let wb = read_xlsx_workbook_bytes(bytes)?;
    Ok(wb.active().clone())
}

/// Parse all worksheets from raw `.xlsx` bytes into a [`Workbook`].
pub fn read_xlsx_workbook_bytes(bytes: &[u8]) -> AppResult<Workbook> {
    let entries = extract_zip(bytes)?;
    let shared = entries
        .get("xl/sharedStrings.xml")
        .map(|b| parse_shared_strings(std::str::from_utf8(b).unwrap_or("")))
        .unwrap_or_default();
    let names = entries
        .get("xl/workbook.xml")
        .map(|b| parse_sheet_names(std::str::from_utf8(b).unwrap_or("")))
        .unwrap_or_default();

    let mut wb: Option<Workbook> = None;
    for idx in 1..=64_usize {
        let key = format!("xl/worksheets/sheet{idx}.xml");
        let Some(sheet_bytes) = entries.get(&key) else {
            break;
        };
        let xml = std::str::from_utf8(sheet_bytes)
            .map_err(|_| AppError::Storage("worksheet XML is not valid UTF-8".to_owned()))?;
        let name = names
            .get(idx - 1)
            .cloned()
            .unwrap_or_else(|| format!("Sheet{idx}"));
        let sheet = parse_worksheet(xml, &shared);
        if let Some(existing) = wb.as_mut() {
            let _ = existing.add_sheet(&name, sheet);
        } else {
            wb = Some(Workbook::new(name, sheet));
        }
    }
    wb.ok_or_else(|| AppError::Storage("missing xl/worksheets/sheet1.xml".to_owned()))
}

pub(crate) fn read_capped(path: &Path) -> AppResult<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_XLSX_BYTES {
        return Err(AppError::InvalidInput(format!(
            "xlsx file is {} bytes (exceeds {MAX_XLSX_BYTES}-byte limit)",
            meta.len()
        )));
    }
    let mut reader = BufReader::new(File::open(path)?).take(MAX_XLSX_BYTES + 1);
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn parse_sheet_names(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<sheet ") {
        let after = &rest[pos + 7..];
        let Some(gt) = after.find('>') else {
            break;
        };
        if let Some(name) = attr_value(&after[..gt], "name") {
            out.push(xml_unescape(name));
        }
        rest = &after[gt + 1..];
    }
    out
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
        while let Some((t_body, tail)) = between_tag(inner, "t") {
            combined.push_str(&xml_unescape(t_body));
            inner = tail;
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
        let cells = parse_row_cells(&after[..row_end], shared);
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
        let mut row = Vec::with_capacity(max_col);
        row.resize(max_col, CellEntry::Empty);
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
        let cell_type = attr_value(attrs, "t").unwrap_or("");
        out.push((col, decode_cell(cell_type, &body_after[..end_c], shared)));
        rest = &body_after[end_c + 4..];
    }
    out
}

fn decode_cell(cell_type: &str, body: &str, shared: &[String]) -> CellEntry {
    if let Some((f_text, _)) = between_tag(body, "f") {
        let decoded = xml_unescape(f_text);
        let stripped = decoded.trim().strip_prefix('=').unwrap_or(decoded.trim());
        let shifted = crate::formula::shift_formula(stripped, 0, -1);
        return CellEntry::Formula(shifted);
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

pub(crate) fn between_tag<'a>(xml: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut search = xml;
    while let Some(start) = search.find(&open) {
        let after_open = &search[start + open.len()..];
        if !after_open.starts_with('>') && !after_open.starts_with(' ') {
            search = after_open;
            continue;
        }
        let gt = after_open.find('>')?;
        let body = &after_open[gt + 1..];
        let end = body.find(&close)?;
        return Some((&body[..end], &body[end + close.len()..]));
    }
    None
}

pub(crate) fn attr_value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let start = attrs.find(&pat)? + pat.len();
    let rest = &attrs[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

pub(crate) fn xml_unescape(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::{read_xlsx_bytes, read_xlsx_workbook_bytes};
    use crate::domain::formula::Value;
    use crate::domain::sheet::Sheet;
    use crate::domain::workbook::Workbook;
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;
    use crate::storage::xlsx::build_workbook_xlsx_bytes;

    #[test]
    fn round_trips_multisheet_xlsx_and_formulas() -> AppResult<()> {
        let mut s1 = Sheet::new(vec!["item".to_owned(), "qty".to_owned()], vec![]);
        s1.set_input("A1", "Alpha & Beta")?;
        s1.set_input("B1", "42")?;
        s1.set_input("A2", "Gamma")?;
        s1.set_input("B2", "=B1*2")?;
        let mut s2 = Sheet::new(vec!["note".to_owned()], vec![]);
        s2.set_input("A1", "Second")?;
        let mut wb = Workbook::new("Data".to_owned(), s1);
        wb.add_sheet("Notes", s2)?;

        let bytes = build_workbook_xlsx_bytes(&wb)?;
        let back_wb = read_xlsx_workbook_bytes(&bytes)?;
        assert_eq!(back_wb.len(), 2);
        assert_eq!(back_wb.sheets()[1].0, "Notes");

        let back = read_xlsx_bytes(&bytes)?;
        assert_eq!(back.headers(), &["item", "qty"]);
        let vals = eval_sheet_all(&back);
        assert_eq!(vals[0][0], Value::Text("Alpha & Beta".to_owned()));
        assert_eq!(vals[0][1], Value::Number(42.0));
        assert_eq!(vals[1][1], Value::Number(84.0));
        Ok(())
    }
}
