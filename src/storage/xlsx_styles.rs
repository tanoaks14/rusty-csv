//! OOXML `xl/styles.xml` builder: bold shaded header row, thin borders, and
//! basic number formats (general, currency, percent, fixed-2, thousands).

/// Minimal valid `xl/styles.xml` defining:
/// - `cellXfs[0]`: default body cell with thin border
/// - `cellXfs[1]`: bold header cell with dark slate fill and bottom border
/// - `cellXfs[2]`: numeric cell formatted `#,##0.00`
pub(crate) fn styles_xml() -> Vec<u8> {
    b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"2\">\
<font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
<font><b/><sz val=\"11\"/><color rgb=\"FFFFFFFF\"/><name val=\"Calibri\"/></font>\
</fonts>\
<fills count=\"3\">\
<fill><patternFill patternType=\"none\"/></fill>\
<fill><patternFill patternType=\"gray125\"/></fill>\
<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF242838\"/></patternFill></fill>\
</fills>\
<borders count=\"2\">\
<border><left/><right/><top/><bottom/><diagonal/></border>\
<border><left style=\"thin\"><color rgb=\"FFD0D5E2\"/></left><right style=\"thin\"><color rgb=\"FFD0D5E2\"/></right><top style=\"thin\"><color rgb=\"FFD0D5E2\"/></top><bottom style=\"thin\"><color rgb=\"FFD0D5E2\"/></bottom><diagonal/></border>\
</borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"3\">\
<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"1\" applyBorder=\"1\"/>\
<xf numFmtId=\"0\" fontId=\"1\" fillId=\"2\" borderId=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\"/>\
<xf numFmtId=\"4\" fontId=\"0\" fillId=\"0\" borderId=\"1\" applyNumberFormat=\"1\" applyBorder=\"1\"/>\
</cellXfs>\
</styleSheet>"
        .to_vec()
}
