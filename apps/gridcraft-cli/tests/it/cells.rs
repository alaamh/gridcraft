//! `gridcraft-cli cells` on workbooks written part by part as Excel writes them: built-in and
//! custom number formats (dates, times, a date and time, a duration, a percentage, currency, text),
//! the 1900 and 1904 date systems, a hidden sheet without a `<dimension>`, and a formula whose
//! saved value is not what it calculates to.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gridcraft-cli")).args(args).output().expect("run gridcraft-cli")
}

/// The JSON lines `cells` printed, as text, after checking it succeeded.
fn lines(args: &[&str]) -> Vec<String> {
    let o = run(args);
    assert!(o.status.success(), "gridcraft-cli {args:?} failed: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap().lines().map(str::to_owned).collect()
}

fn parsed(lines: &[String]) -> Vec<Value> {
    lines.iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn record<'a>(records: &'a [Value], cell: &str) -> &'a Value {
    records.iter().find(|r| r["cell"] == cell).unwrap_or_else(|| panic!("no record for {cell}"))
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The cell formats, by index: General, then built-in ids 14 (date), 21 (time), 22 (date and
/// time), 10 (percentage), 7 (currency), custom 164 (a date with words), 165 (another currency),
/// built-in 46 (a duration) and 49 (text), custom 166 (a date and time with a literal `T`).
const STYLES: &str = r#"<numFmts count="3"><numFmt numFmtId="164" formatCode="&quot;Due &quot;dd mmm yyyy"/><numFmt numFmtId="165" formatCode="[$AED] #,##0.00"/><numFmt numFmtId="166" formatCode="yyyy-mm-dd&quot;T&quot;hh:mm"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="11"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="21" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="22" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="10" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="7" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="46" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="166" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#;

/// Row 2 holds one number per format; K2's formula saved 1, though it calculates to 45307; D3
/// has a format and nothing else.
const INVOICES: &str = r#"<dimension ref="A1:K3"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c></row><row r="2"><c r="A2" s="1"><v>45306</v></c><c r="B2" s="2"><v>0.5625</v></c><c r="C2" s="3"><v>45306.5625</v></c><c r="D2" s="4"><v>0.125</v></c><c r="E2" s="5"><v>-1234.5</v></c><c r="F2" s="6"><v>45306</v></c><c r="G2" s="7"><v>99.5</v></c><c r="H2" s="8"><v>1.1041666666666667</v></c><c r="I2" s="9" t="s"><v>1</v></c><c r="J2" s="10"><v>45306.25</v></c><c r="K2"><f>A2+1</f><v>1</v></c></row><row r="3"><c r="A3" t="b"><v>1</v></c><c r="B3" t="e"><v>#N/A</v></c><c r="C3" t="inlineStr"><is><t>inline</t></is></c><c r="D3" s="1"/></row></sheetData>"#;

const NOTES: &str = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>note</t></is></c></row></sheetData>"#;

/// An .xlsx with the sheets "Invoices" and a hidden "Notes", in the 1904 date system when asked.
fn workbook(name: &str, date1904: bool) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-cli-cells-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let pr = if date1904 { r#"<workbookPr date1904="1"/>"# } else { "<workbookPr/>" };
    let sheet = |body: &str| {
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}">{body}</worksheet>"#)
    };
    let parts: [(&str, String); 8] = [
        (
            "[Content_Types].xml",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>"#.to_string(),
        ),
        (
            "_rels/.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
        ),
        (
            "xl/workbook.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN}" xmlns:r="{REL}">{pr}<sheets><sheet name="Invoices" sheetId="1" r:id="rId1"/><sheet name="Notes" sheetId="2" state="hidden" r:id="rId2"/></sheets></workbook>"#),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId4" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/></Relationships>"#),
        ),
        ("xl/styles.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN}">{STYLES}</styleSheet>"#)),
        (
            "xl/sharedStrings.xml",
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{MAIN}" count="2" uniqueCount="2"><si><t>Invoice date</t></si><si><t>INV-1001</t></si></sst>"#),
        ),
        ("xl/worksheets/sheet1.xml", sheet(INVOICES)),
        ("xl/worksheets/sheet2.xml", sheet(NOTES)),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in &parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
    path
}

#[test]
fn every_cell_comes_with_its_number_format_in_the_documented_form() {
    let path = workbook("book-1900.xlsx", false);
    let out = lines(&["cells", path.to_str().unwrap()]);
    // The lines are the documented ones, field for field and in this order.
    assert_eq!(out[0], r#"{"schema":"gridcraft-cells/1","dateSystem":1900,"sheets":2}"#);
    assert_eq!(out[1], r#"{"sheet":{"index":0,"name":"Invoices","visibility":"visible","dimension":"A1:K3","usedRange":"A1:K3"}}"#);
    assert_eq!(out[2], r#"{"cell":"A1","row":1,"col":1,"type":"text","value":"Invoice date","format":"General","formatKind":"general"}"#);
    assert_eq!(
        out[3],
        r#"{"cell":"A2","row":2,"col":1,"type":"number","value":45306.0,"format":"m/d/yyyy","formatKind":"date","temporal":"date","iso":"2024-01-15","text":"1/15/2024"}"#
    );
    // Every line after the header is a sheet's line or a cell's: Invoices, its cells, then Notes.
    let records: Vec<Value> = parsed(&out[2..]).into_iter().take_while(|r| r.get("sheet").is_none()).collect();
    let order: Vec<&str> = records.iter().map(|r| r["cell"].as_str().unwrap()).collect();
    assert_eq!(order, ["A1", "A2", "B2", "C2", "D2", "E2", "F2", "G2", "H2", "I2", "J2", "K2", "A3", "B3", "C3"], "D3 holds only a format");
    assert_eq!(out.len(), 2 + records.len() + 2, "then the Notes sheet and its one cell");
    let shown = |cell: &str| {
        let r = record(&records, cell);
        (r["format"].clone(), r["formatKind"].clone(), r.get("temporal").cloned(), r.get("iso").cloned(), r.get("text").cloned())
    };
    let some = |v: &str| Some(json!(v));
    // A time (built-in 21), a date and time (22).
    assert_eq!(shown("B2"), (json!("h:mm:ss"), json!("time"), some("time"), some("13:30:00"), some("13:30:00")));
    assert_eq!(shown("C2"), (json!("m/d/yyyy h:mm"), json!("date"), some("datetime"), some("2024-01-15T13:30:00"), some("1/15/2024 13:30")));
    // A percentage (10) and currency (7, and a custom one): numbers, not dates.
    assert_eq!(shown("D2"), (json!("0.00%"), json!("percentage"), None, None, some("12.50%")));
    assert_eq!(shown("E2"), (json!("\"$\"#,##0.00_);\\(\"$\"#,##0.00\\)"), json!("currency"), None, None, some("($1,234.50)")));
    assert_eq!(shown("G2"), (json!("[$AED] #,##0.00"), json!("currency"), None, None, some("AED 99.50")));
    // Custom date codes, and a duration (46).
    assert_eq!(shown("F2"), (json!("\"Due \"dd mmm yyyy"), json!("date"), some("date"), some("2024-01-15"), some("Due 15 Jan 2024")));
    assert_eq!(shown("J2"), (json!("yyyy-mm-dd\"T\"hh:mm"), json!("date"), some("datetime"), some("2024-01-15T06:00:00"), some("2024-01-15T06:00")));
    assert_eq!(shown("H2"), (json!("[h]:mm:ss"), json!("time"), some("duration"), some("PT26H30M0S"), some("26:30:00")));
    // Text in a text format is only its text.
    assert_eq!(
        *record(&records, "I2"),
        json!({"cell": "I2", "row": 2, "col": 9, "type": "text", "value": "INV-1001", "format": "@", "formatKind": "text"})
    );
    // The value the file saved for a formula, not what it calculates to.
    assert_eq!((&record(&records, "K2")["value"], &record(&records, "K2")["formula"]), (&json!(1.0), &json!("=A2+1")));
    assert_eq!((&record(&records, "A3")["type"], &record(&records, "A3")["value"]), (&json!("boolean"), &json!(true)));
    assert_eq!((&record(&records, "B3")["type"], &record(&records, "B3")["value"]), (&json!("error"), &json!({"error": "#N/A"})));
    // The hidden sheet, which declares no dimension.
    assert_eq!(out[out.len() - 2], r#"{"sheet":{"index":1,"name":"Notes","visibility":"hidden","dimension":null,"usedRange":"A1"}}"#);
}

#[test]
fn the_1904_date_system_moves_every_date_and_no_time_of_day() {
    let path = workbook("book-1904.xlsx", true);
    let out = lines(&["cells", path.to_str().unwrap(), "--sheet", "Invoices", "--range", "A2:J2"]);
    assert_eq!(out[0], r#"{"schema":"gridcraft-cells/1","dateSystem":1904,"sheets":2}"#);
    assert_eq!(out.len(), 2 + 10, "the header, one sheet and the ten cells of the range: {out:#?}");
    let records = parsed(&out[2..]);
    let iso = |cell: &str| record(&records, cell)["iso"].clone();
    let text = |cell: &str| record(&records, cell)["text"].clone();
    // The same serial 45306 is 16 January 2028 in the 1904 system.
    assert_eq!((iso("A2"), text("A2")), (json!("2028-01-16"), json!("1/16/2028")));
    assert_eq!((iso("C2"), text("C2")), (json!("2028-01-16T13:30:00"), json!("1/16/2028 13:30")));
    assert_eq!((iso("F2"), text("F2")), (json!("2028-01-16"), json!("Due 16 Jan 2028")));
    assert_eq!(iso("J2"), json!("2028-01-16T06:00:00"));
    // A time of day and a duration do not depend on the date system.
    assert_eq!(iso("B2"), json!("13:30:00"));
    assert_eq!(iso("H2"), json!("PT26H30M0S"));
    // The value itself is the serial the file holds either way.
    assert_eq!(record(&records, "A2")["value"], json!(45306.0));
}

#[test]
fn sheets_ranges_and_recalculation_are_chosen_by_flags() {
    let path = workbook("book-flags.xlsx", false);
    let p = path.to_str().unwrap();
    let notes = lines(&["cells", p, "--sheet", "Notes"]);
    assert_eq!(notes.len(), 3);
    assert_eq!(notes[2], r#"{"cell":"A1","row":1,"col":1,"type":"text","value":"note","format":"General","formatKind":"general"}"#);
    // A sheet by its position, when no sheet has that name.
    assert_eq!(lines(&["cells", p, "--sheet", "1"])[1], notes[1]);
    // --recalculate gives GridCraft's own results.
    let fresh = parsed(&lines(&["cells", p, "--sheet", "Invoices", "--range", "K2", "--recalculate"]));
    assert_eq!((&fresh[2]["value"], &fresh[2]["formula"]), (&json!(45307.0), &json!("=A2+1")));
    // Mistakes are errors.
    for args in [&["cells", p, "--range", "nope"][..], &["cells", p, "--sheet", "Missing"], &["cells", "/no/such/book.xlsx"], &["cells"]] {
        let o = run(args);
        assert!(!o.status.success(), "{args:?} succeeded");
        assert!(o.stdout.is_empty(), "{args:?} printed {}", String::from_utf8_lossy(&o.stdout));
    }
}
