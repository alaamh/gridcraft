//! `gridcraft-cli convert` of a workbook whose writer stored its formulas with no result (an
//! empty `<v></v>`, as a writer with no formula engine leaves them): the workbook it writes
//! stores what each formula calculates to, so a reader that shows the stored result without
//! calculating (a phone's quick view, a mail preview, a values-only library) shows the total,
//! not a blank cell.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::Command;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Five amounts in B2:B6 and their total in B7, a formula stored with an empty result, and a
/// text formula in C7 stored with none at all.
const SHEET: &str = r#"<sheetData><row r="2"><c r="B2"><v>12500</v></c></row><row r="3"><c r="B3"><v>18400</v></c></row><row r="4"><c r="B4"><v>9600</v></c></row><row r="5"><c r="B5"><v>22100</v></c></row><row r="6"><c r="B6"><v>15750</v></c></row><row r="7"><c r="B7"><f>SUM(B2:B6)</f><v></v></c><c r="C7"><f>"Total "&amp;TEXT(B7,"0")</f></c></row></sheetData>"#;

fn workbook(dir: &std::path::Path) -> PathBuf {
    let path = dir.join("made.xlsx");
    let parts: [(&str, String); 5] = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Berths" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
        ),
        ("xl/worksheets/sheet1.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}">{SHEET}</worksheet>"#)),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in &parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    path
}

/// The first worksheet part of a written workbook.
fn first_sheet(path: &std::path::Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut part = zip.by_name("xl/worksheets/sheet1.xml").unwrap();
    let mut xml = String::new();
    part.read_to_string(&mut xml).unwrap();
    xml
}

/// The `<c …>…</c>` element of `cell` in a worksheet part.
fn cell<'a>(xml: &'a str, cell: &str) -> &'a str {
    let start = xml.find(&format!(r#"<c r="{cell}""#)).unwrap_or_else(|| panic!("no {cell} in {xml}"));
    let end = xml[start..].find("</c>").map_or(xml.len(), |e| start + e + 4);
    &xml[start..end]
}

#[test]
fn a_converted_workbook_stores_what_its_formulas_calculate_to() {
    let dir = std::env::temp_dir().join(format!("gridcraft-cli-formula-results-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = workbook(&dir);
    assert!(cell(&first_sheet(&input), "B7").contains("<v></v>"), "the input stores no result");
    let output = dir.join("recalculated.xlsx");
    let o = Command::new(env!("CARGO_BIN_EXE_gridcraft-cli"))
        .args(["convert", input.to_str().unwrap(), output.to_str().unwrap()])
        .output()
        .expect("run gridcraft-cli");
    assert!(o.status.success(), "convert failed: {}", String::from_utf8_lossy(&o.stderr));
    let xml = first_sheet(&output);
    let total = cell(&xml, "B7");
    assert!(total.contains("<f>SUM(B2:B6)</f>"), "the formula is kept: {total}");
    assert!(total.contains("<v>78350</v>"), "and its result is stored: {total}");
    let label = cell(&xml, "C7");
    assert!(label.contains("t=\"str\"") && label.contains("<v>Total 78350</v>"), "a text result is stored as text: {label}");
    std::fs::remove_dir_all(dir).unwrap();
}
