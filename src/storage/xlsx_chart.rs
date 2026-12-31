//! Native OOXML `DrawingML` chart embedding for `.xlsx` exports.
//!
//! Produces clustered column, horizontal bar, line, or pie charts
//! (`xl/charts/chart1.xml`) anchored beside the data table
//! (`xl/drawings/drawing1.xml`) with valid relationships so Microsoft Excel,
//! `LibreOffice` Calc, and Google Sheets render live charts.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::domain::address::index_to_col;
use crate::domain::sheet::Sheet;
use crate::domain::workbook::Workbook;
use crate::error::{AppError, AppResult};
use crate::storage::xlsx::{
    build_stored_zip, root_rels_xml, workbook_rels_xml, workbook_xml, worksheet_xml, xml_escape,
};

/// Supported embedded OOXML `.xlsx` chart types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XlsxChartKind {
    Col,
    Bar,
    Line,
    Pie,
}

impl XlsxChartKind {
    /// Parse a chart kind (`col`/`column`, `bar`, `line`, `pie`), case-insensitive.
    pub fn parse(s: &str) -> AppResult<Self> {
        match s.to_ascii_lowercase().as_str() {
            "col" | "column" => Ok(Self::Col),
            "bar" => Ok(Self::Bar),
            "line" => Ok(Self::Line),
            "pie" => Ok(Self::Pie),
            other => Err(AppError::InvalidInput(format!(
                "unknown xlsx chart kind '{other}' (use col, bar, line, pie)"
            ))),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Col => "col",
            Self::Bar => "bar",
            Self::Line => "line",
            Self::Pie => "pie",
        }
    }
}

/// Parameters describing an embedded `.xlsx` chart.
#[derive(Debug, Clone, Copy)]
pub struct XlsxChartSpec<'a> {
    pub sheet_name: &'a str,
    pub cat_col: &'a str,
    pub val_col: &'a str,
    pub kind: XlsxChartKind,
}

/// Export a single [`Sheet`] as an `.xlsx` file with an embedded chart described by `spec`.
pub fn write_sheet_xlsx_chart(
    path: impl AsRef<Path>,
    sheet: &Sheet,
    spec: &XlsxChartSpec<'_>,
) -> AppResult<()> {
    let bytes = build_sheet_xlsx_chart_bytes(sheet, spec)?;
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(&bytes)?;
    w.flush()?;
    Ok(())
}

/// Build an `.xlsx` ZIP archive containing `sheet` plus an embedded OOXML chart.
pub fn build_sheet_xlsx_chart_bytes(sheet: &Sheet, spec: &XlsxChartSpec<'_>) -> AppResult<Vec<u8>> {
    if sheet.nrows() == 0 {
        return Err(AppError::InvalidInput(
            "cannot embed chart in an empty sheet".to_owned(),
        ));
    }
    let cat_idx = sheet.find_column(spec.cat_col)?;
    let val_idx = sheet.find_column(spec.val_col)?;
    let wb = Workbook::new(spec.sheet_name.to_owned(), sheet.clone());
    let title = format!(
        "{} by {}",
        sheet.headers()[val_idx],
        sheet.headers()[cat_idx]
    );
    let chart_xml = build_chart_xml(
        spec,
        &title,
        &index_to_col(cat_idx),
        &index_to_col(val_idx),
        sheet.nrows() + 1,
    );
    let drawing_xml = build_drawing_xml(sheet.ncols() + 1);
    let sheet_xml = inject_drawing_ref(worksheet_xml(sheet));
    let files = vec![
        ("[Content_Types].xml".to_owned(), chart_content_types_xml()),
        ("_rels/.rels".to_owned(), root_rels_xml()),
        ("xl/workbook.xml".to_owned(), workbook_xml(&wb)),
        (
            "xl/_rels/workbook.xml.rels".to_owned(),
            workbook_rels_xml(1),
        ),
        (
            "xl/styles.xml".to_owned(),
            crate::storage::xlsx_styles::styles_xml(),
        ),
        ("xl/worksheets/sheet1.xml".to_owned(), sheet_xml),
        (
            "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
            sheet_drawing_rels_xml(),
        ),
        ("xl/drawings/drawing1.xml".to_owned(), drawing_xml),
        (
            "xl/drawings/_rels/drawing1.xml.rels".to_owned(),
            drawing_chart_rels_xml(),
        ),
        ("xl/charts/chart1.xml".to_owned(), chart_xml),
    ];
    build_stored_zip(&files)
}

/// Export a single [`Sheet`] as an `.xlsx` file with an embedded column chart.
pub fn write_sheet_xlsx_with_chart(
    path: impl AsRef<Path>,
    sheet: &Sheet,
    sheet_name: &str,
    cat_col: &str,
    val_col: &str,
) -> AppResult<()> {
    let spec = XlsxChartSpec {
        sheet_name,
        cat_col,
        val_col,
        kind: XlsxChartKind::Col,
    };
    write_sheet_xlsx_chart(path, sheet, &spec)
}

/// Build an `.xlsx` ZIP archive containing `sheet` plus an embedded OOXML column chart.
pub fn build_sheet_xlsx_with_chart_bytes(
    sheet: &Sheet,
    sheet_name: &str,
    cat_col: &str,
    val_col: &str,
) -> AppResult<Vec<u8>> {
    let spec = XlsxChartSpec {
        sheet_name,
        cat_col,
        val_col,
        kind: XlsxChartKind::Col,
    };
    build_sheet_xlsx_chart_bytes(sheet, &spec)
}

fn chart_content_types_xml() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
<Override PartName=\"/xl/drawings/drawing1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawing+xml\"/>\
<Override PartName=\"/xl/charts/chart1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>\
</Types>"
        .to_vec()
}

fn inject_drawing_ref(xml_bytes: Vec<u8>) -> Vec<u8> {
    let mut xml = String::from_utf8(xml_bytes).unwrap_or_default();
    if let Some(pos) = xml.find("<worksheet ") {
        let end = pos + "<worksheet ".len();
        xml.insert_str(
            end,
            "xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" ",
        );
    }
    if let Some(pos) = xml.rfind("</worksheet>") {
        xml.insert_str(pos, "<drawing r:id=\"rId1\"/>");
    }
    xml.into_bytes()
}

fn sheet_drawing_rels_xml() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing\" Target=\"../drawings/drawing1.xml\"/>\
</Relationships>"
        .to_vec()
}

fn drawing_chart_rels_xml() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart\" Target=\"../charts/chart1.xml\"/>\
</Relationships>"
        .to_vec()
}

fn build_drawing_xml(from_col: usize) -> Vec<u8> {
    let to_col = from_col + 10;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">\
<xdr:twoCellAnchor>\
<xdr:from><xdr:col>{from_col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
<xdr:to><xdr:col>{to_col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>19</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"Chart 1\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
<xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\">\
<c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" r:id=\"rId1\"/>\
</a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/>\
</xdr:twoCellAnchor></xdr:wsDr>"
    )
    .into_bytes()
}

fn build_chart_xml(
    spec: &XlsxChartSpec<'_>,
    title: &str,
    cat_col: &str,
    val_col: &str,
    last_row: usize,
) -> Vec<u8> {
    let sn = xml_escape(&spec.sheet_name.replace('\'', "''"));
    let ser = format!(
        "<c:ser><c:idx val=\"0\"/><c:order val=\"0\"/>\
<c:tx><c:strRef><c:f>'{sn}'!${val_col}$1</c:f></c:strRef></c:tx>\
<c:cat><c:strRef><c:f>'{sn}'!${cat_col}$2:${cat_col}${last_row}</c:f></c:strRef></c:cat>\
<c:val><c:numRef><c:f>'{sn}'!${val_col}$2:${val_col}${last_row}</c:f></c:numRef></c:val></c:ser>"
    );
    let axes = "<c:catAx><c:axId val=\"1\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"b\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"2\"/><c:crosses val=\"autoZero\"/></c:catAx>\
<c:valAx><c:axId val=\"2\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"l\"/><c:majorGridlines/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"1\"/><c:crosses val=\"autoZero\"/></c:valAx>";
    let plot = match spec.kind {
        XlsxChartKind::Col => format!(
            "<c:barChart><c:barDir val=\"col\"/><c:grouping val=\"clustered\"/>{ser}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart>{axes}"
        ),
        XlsxChartKind::Bar => format!(
            "<c:barChart><c:barDir val=\"bar\"/><c:grouping val=\"clustered\"/>{ser}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:barChart>{axes}"
        ),
        XlsxChartKind::Line => format!(
            "<c:lineChart><c:grouping val=\"standard\"/>{ser}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:lineChart>{axes}"
        ),
        XlsxChartKind::Pie => format!("<c:pieChart><c:varyColors val=\"1\"/>{ser}</c:pieChart>"),
    };
    let mut s = String::new();
    let _ = write!(
        s,
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>\
<c:plotArea><c:layout/>{plot}</c:plotArea><c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend></c:chart></c:chartSpace>",
        xml_escape(title)
    );
    s.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::{XlsxChartKind, XlsxChartSpec, build_sheet_xlsx_chart_bytes};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn embeds_col_bar_line_and_pie_ooxml_charts() -> AppResult<()> {
        let mut s = Sheet::new(vec!["region".to_owned(), "sales".to_owned()], vec![]);
        s.set_input("A1", "North")?;
        s.set_input("B1", "100")?;
        s.set_input("A2", "South")?;
        s.set_input("B2", "150")?;
        let col_spec = XlsxChartSpec {
            sheet_name: "Q1 Sales",
            cat_col: "region",
            val_col: "sales",
            kind: XlsxChartKind::Col,
        };
        let col_bytes = build_sheet_xlsx_chart_bytes(&s, &col_spec)?;
        let col_text = String::from_utf8_lossy(&col_bytes);
        assert!(col_text.contains("<c:barDir val=\"col\"/>"));
        assert!(col_text.contains("xl/charts/chart1.xml"));
        assert!(col_text.contains("'Q1 Sales'!$B$2:$B$3"));
        assert!(col_text.contains("<drawing r:id=\"rId1\"/>"));
        let bar_spec = XlsxChartSpec {
            kind: XlsxChartKind::Bar,
            ..col_spec
        };
        assert!(
            String::from_utf8_lossy(&build_sheet_xlsx_chart_bytes(&s, &bar_spec)?)
                .contains("<c:barDir val=\"bar\"/>")
        );
        let line_spec = XlsxChartSpec {
            kind: XlsxChartKind::Line,
            ..col_spec
        };
        assert!(
            String::from_utf8_lossy(&build_sheet_xlsx_chart_bytes(&s, &line_spec)?)
                .contains("<c:lineChart>")
        );
        let pie_spec = XlsxChartSpec {
            kind: XlsxChartKind::Pie,
            ..col_spec
        };
        let pie_bytes = build_sheet_xlsx_chart_bytes(&s, &pie_spec)?;
        let pie_text = String::from_utf8_lossy(&pie_bytes);
        assert!(pie_text.contains("<c:pieChart>"));
        assert!(!pie_text.contains("<c:catAx>"));
        Ok(())
    }
}
