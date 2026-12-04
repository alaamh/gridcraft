//! Every cell that holds something, with its value, its number format and what the format makes
//! of it: the records of the `sheet.cells` command and of `gridcraft-cli cells`
//! (`docs/cli.md`, "`cells`"). A date is a number with a date format, so a reader that needs to
//! tell `45306` from `2024-01-15` reads the format and the workbook's date system here.
//!
//! The form is stable: the schema name is [`SCHEMA`], fields keep their meaning, and a change of
//! meaning gets a new schema name. New fields may be added.

use gridcraft_core::{CellRef, DateSystem, RangeRef, Value};
use gridcraft_model::{Sheet, Visibility, Workbook};
use gridcraft_numfmt::MAX_FORMAT_CODE_CHARS;
use serde::Serialize;

use crate::cmd::inspect::value_json;

/// The name and version of the record form.
pub const SCHEMA: &str = "gridcraft-cells/1";

/// The workbook's date system as its first year: 1900 or 1904.
pub fn date_system_year(sys: DateSystem) -> u16 {
    match sys {
        DateSystem::D1900 => 1900,
        DateSystem::D1904 => 1904,
    }
}

/// What the whole workbook says that every cell depends on.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbookRecord {
    pub schema: &'static str,
    /// 1900 or 1904: the day a date serial counts from ([`date_system_year`]).
    pub date_system: u16,
    /// Worksheets, in tab order (a chart sheet holds no cells and is not one).
    pub sheets: usize,
}

/// One worksheet.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetRecord {
    /// Position among the worksheets, from 0.
    pub index: usize,
    pub name: String,
    /// `visible`, `hidden` or `veryHidden`.
    pub visibility: &'static str,
    /// The range the file said the sheet spans (an XLSX `<dimension ref>`), exactly as written,
    /// or `null` when it said none. It can be wider or narrower than the cells.
    pub dimension: Option<String>,
    /// The smallest range holding every stored cell, or `null` for an empty sheet.
    pub used_range: Option<String>,
}

/// A worksheet's line in `gridcraft-cli cells`: `{"sheet": {...}}`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SheetLine {
    pub sheet: SheetRecord,
}

/// One cell that holds a value, a formula or Python code.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellRecord {
    /// `A1`-style address.
    pub cell: String,
    /// Row and column, counted from 1.
    pub row: u32,
    pub col: u32,
    /// `number`, `text`, `boolean`, `error`, `empty` (a formula without a value) or `array`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// As `eval --json` gives values: a number, a string, a boolean, `null`, or
    /// `{"error": "#N/A"}`.
    pub value: serde_json::Value,
    /// The formula, with its `=`, when the cell has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The number format code the cell is shown with, as the file gave it (a built-in format id
    /// is given as its en-US code, id 14 as `m/d/yyyy`). `General` when it has none; a code longer
    /// than Excel's 255 characters is shown as General and given as `General`.
    pub format: String,
    /// The format's category ([`gridcraft_numfmt::FormatKind::name`]).
    pub format_kind: &'static str,
    /// For a number shown by a date or time section: `date`, `time`, `datetime` or `duration`
    /// ([`gridcraft_numfmt::Temporal`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temporal: Option<&'static str>,
    /// With `temporal`: the number as a date, time or duration in the workbook's date system
    /// ([`gridcraft_numfmt::Temporal::iso_text`]); absent when it falls outside the calendar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iso: Option<String>,
    /// The value as its format shows it, whatever the column width (what Save As CSV writes);
    /// absent when that is the stored text itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// The header record of `wb`.
pub fn workbook_record(wb: &Workbook) -> WorkbookRecord {
    WorkbookRecord { schema: SCHEMA, date_system: date_system_year(wb.date_system), sheets: wb.sheets.len() }
}

/// The record of the worksheet at `index`.
pub fn sheet_record(index: usize, sh: &Sheet) -> SheetRecord {
    SheetRecord {
        index,
        name: sh.name.clone(),
        visibility: match sh.visibility {
            Visibility::Visible => "visible",
            Visibility::Hidden => "hidden",
            Visibility::VeryHidden => "veryHidden",
        },
        dimension: sh.file_dimension.get().map(str::to_owned),
        used_range: sh.used_range().map(|r| r.a1()),
    }
}

/// The cells of `range` that hold something (a value, a formula or Python code, stored or spilled
/// from a dynamic array), row by row and left to right. The work is bounded by the cells stored,
/// not by the size of `range`.
pub fn cells_in(sh: &Sheet, range: RangeRef) -> impl Iterator<Item = CellRef> + '_ {
    let mut stored = sh.cells.iter_range(range).filter(|(_, cell)| cell.has_content()).map(|(c, _)| c).peekable();
    let mut spilled = sh.spill.range(range.start..=range.end).filter(move |(c, v)| range.contains(**c) && !v.is_empty()).map(|(c, _)| *c).peekable();
    std::iter::from_fn(move || match (stored.peek().copied(), spilled.peek().copied()) {
        (Some(a), Some(b)) if a == b => {
            spilled.next();
            stored.next()
        }
        (Some(a), Some(b)) if b < a => spilled.next(),
        (Some(_), _) => stored.next(),
        (None, _) => spilled.next(),
    })
}

/// The record of cell `c` of `sh`, or `None` when it holds nothing.
pub fn cell_record(wb: &Workbook, sh: &Sheet, c: CellRef) -> Option<CellRecord> {
    let cell = sh.cell(c);
    let formula = cell.and_then(|x| x.formula.as_ref()).map(|f| format!("={}", f.text));
    let value = sh.value(c);
    if value.is_empty() && formula.is_none() && cell.is_none_or(|x| x.py.is_none()) {
        return None;
    }
    let stored = wb.styles.get(sh.style_id(c)).num_fmt.as_str();
    let code = if stored.chars().nth(MAX_FORMAT_CODE_CHARS).is_some() { "General" } else { stored };
    let fmt = crate::display::number_format(code);
    let (temporal, iso) = match &value {
        Value::Number(n) => match fmt.temporal(*n) {
            Some(t) => (Some(t.name()), t.iso_text(*n, wb.date_system)),
            None => (None, None),
        },
        _ => (None, None),
    };
    let shown = crate::display::value_text_as(wb, &value, code);
    let text = match &value {
        Value::Text(t) if t.as_ref() == shown => None,
        Value::Empty => None,
        _ => Some(shown),
    };
    let kind = match value {
        Value::Empty => "empty",
        Value::Number(_) => "number",
        Value::Text(_) => "text",
        Value::Bool(_) => "boolean",
        Value::Error(_) => "error",
        Value::Array(_) => "array",
    };
    Some(CellRecord {
        cell: c.a1(),
        row: c.row.saturating_add(1),
        col: c.col.saturating_add(1),
        kind,
        value: value_json(&value),
        formula,
        format: code.to_string(),
        format_kind: fmt.kind().name(),
        temporal,
        iso,
        text,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::{Value as Json, json};

    use crate::Session;

    /// A workbook with one cell per kind of format, in row 2 under a header row.
    fn formats_book() -> Session {
        let mut s = Session::new();
        s.new_workbook();
        let cells: [(&str, Json, &str); 10] = [
            ("A2", json!(45306), "yyyy-mm-dd"),
            ("B2", json!(0.5625), "h:mm"),
            ("C2", json!(45306.5625), "m/d/yyyy h:mm"),
            ("D2", json!(0.125), "0.00%"),
            ("E2", json!(1234.5), "\"$\"#,##0.00"),
            ("F2", json!(26.5 / 24.0), "[h]:mm:ss"),
            ("G2", json!(45306), "\"Due \"dd mmm yyyy"),
            ("H2", json!(-3.25), "#,##0.00;[Red]\\(#,##0.00\\)"),
            ("I2", json!(true), "General"),
            ("J2", json!("x"), "\"<\"@\">\""),
        ];
        for (at, value, code) in cells {
            s.execute("range.setValues", json!({"range": at, "values": [[value]]})).unwrap();
            s.execute("home.formatCells", json!({"range": at, "style": {"numFmt": code}})).unwrap();
        }
        s.execute("cell.set", json!({"cell": "A1", "input": "Header"})).unwrap();
        s.execute("cell.set", json!({"cell": "K2", "input": "=1/0"})).unwrap();
        s
    }

    fn records(s: &mut Session, p: Json) -> Vec<Json> {
        s.execute("sheet.cells", p).unwrap()["cells"].as_array().unwrap().clone()
    }

    fn at<'a>(cells: &'a [Json], a: &str) -> &'a Json {
        cells.iter().find(|c| c["cell"] == a).unwrap()
    }

    #[test]
    fn every_cell_comes_with_its_format_and_what_the_format_makes_of_it() {
        let mut s = formats_book();
        let out = s.execute("sheet.cells", json!({})).unwrap();
        assert_eq!(out["schema"], "gridcraft-cells/1");
        assert_eq!(out["dateSystem"], 1900);
        assert_eq!(out["sheet"], json!({"index": 0, "name": "Sheet1", "visibility": "visible", "dimension": null, "usedRange": "A1:K2"}));
        let cells = out["cells"].as_array().unwrap();
        // Row by row, left to right.
        let order: Vec<&str> = cells.iter().map(|c| c["cell"].as_str().unwrap()).collect();
        assert_eq!(order, ["A1", "A2", "B2", "C2", "D2", "E2", "F2", "G2", "H2", "I2", "J2", "K2"]);
        assert_eq!(
            *at(cells, "A1"),
            json!({"cell": "A1", "row": 1, "col": 1, "type": "text", "value": "Header", "format": "General", "formatKind": "general"})
        );
        assert_eq!(
            *at(cells, "A2"),
            json!({"cell": "A2", "row": 2, "col": 1, "type": "number", "value": 45306.0, "format": "yyyy-mm-dd", "formatKind": "date", "temporal": "date", "iso": "2024-01-15", "text": "2024-01-15"})
        );
        let b2 = at(cells, "B2");
        assert_eq!(
            (&b2["formatKind"], &b2["temporal"], &b2["iso"], &b2["text"]),
            (&json!("time"), &json!("time"), &json!("13:30:00"), &json!("13:30"))
        );
        let c2 = at(cells, "C2");
        assert_eq!(
            (&c2["formatKind"], &c2["temporal"], &c2["iso"], &c2["text"]),
            (&json!("date"), &json!("datetime"), &json!("2024-01-15T13:30:00"), &json!("1/15/2024 13:30"))
        );
        let d2 = at(cells, "D2");
        assert_eq!((&d2["value"], &d2["formatKind"], &d2["text"], d2.get("temporal")), (&json!(0.125), &json!("percentage"), &json!("12.50%"), None));
        let e2 = at(cells, "E2");
        assert_eq!((&e2["formatKind"], &e2["text"], e2.get("iso")), (&json!("currency"), &json!("$1,234.50"), None));
        let f2 = at(cells, "F2");
        assert_eq!((&f2["temporal"], &f2["iso"], &f2["text"]), (&json!("duration"), &json!("PT26H30M0S"), &json!("26:30:00")));
        let g2 = at(cells, "G2");
        assert_eq!(
            (&g2["format"], &g2["formatKind"], &g2["temporal"], &g2["text"]),
            (&json!("\"Due \"dd mmm yyyy"), &json!("date"), &json!("date"), &json!("Due 15 Jan 2024"))
        );
        let h2 = at(cells, "H2");
        assert_eq!((&h2["value"], &h2["formatKind"], &h2["text"]), (&json!(-3.25), &json!("number"), &json!("(3.25)")));
        assert_eq!(
            (&at(cells, "I2")["type"], &at(cells, "I2")["value"], &at(cells, "I2")["text"]),
            (&json!("boolean"), &json!(true), &json!("TRUE"))
        );
        // Text keeps `text` only when its format changes how it shows.
        let j2 = at(cells, "J2");
        assert_eq!((&j2["type"], &j2["value"], &j2["formatKind"], &j2["text"]), (&json!("text"), &json!("x"), &json!("text"), &json!("<x>")));
        assert_eq!(at(cells, "A1").get("text"), None);
        let k2 = at(cells, "K2");
        assert_eq!((&k2["type"], &k2["value"], &k2["formula"]), (&json!("error"), &json!({"error": "#DIV/0!"}), &json!("=1/0")));
    }

    #[test]
    fn dates_follow_the_workbooks_date_system() {
        let mut s = formats_book();
        std::sync::Arc::make_mut(&mut s.doc_mut().unwrap().wb).date_system = gridcraft_core::DateSystem::D1904;
        let out = s.execute("sheet.cells", json!({"range": "A2:C2"})).unwrap();
        assert_eq!(out["dateSystem"], 1904);
        assert_eq!(s.execute("document.inspect", json!({})).unwrap()["dateSystem"], 1904);
        let cells = out["cells"].as_array().unwrap();
        // The same serial is four years and a day later in the 1904 system; a time of day is not.
        assert_eq!(at(cells, "A2")["iso"], "2028-01-16");
        assert_eq!(at(cells, "B2")["iso"], "13:30:00");
        assert_eq!(at(cells, "C2")["iso"], "2028-01-16T13:30:00");
        assert_eq!(cells.len(), 3, "only the range asked for");
    }

    #[test]
    fn spilled_values_and_formulas_without_values_are_cells_too() {
        let mut s = Session::new();
        s.new_workbook();
        s.execute("cell.set", json!({"cell": "B1", "input": "=SEQUENCE(3)"})).unwrap();
        s.execute("cell.set", json!({"cell": "A2", "input": "left"})).unwrap();
        s.execute("cell.set", json!({"cell": "C2", "input": "right"})).unwrap();
        // A style alone is not a cell that holds something.
        s.execute("home.formatCells", json!({"range": "D5", "style": {"numFmt": "0.00"}})).unwrap();
        let cells = records(&mut s, json!({}));
        let order: Vec<&str> = cells.iter().map(|c| c["cell"].as_str().unwrap()).collect();
        assert_eq!(order, ["B1", "A2", "B2", "C2", "B3"]);
        assert_eq!(at(&cells, "B1")["formula"], "=SEQUENCE(3)");
        assert_eq!(at(&cells, "B3")["value"], 3.0);
        assert_eq!(at(&cells, "B3").get("formula"), None);
        assert_eq!(records(&mut s, json!({"range": "XFD1048576"})), Vec::<Json>::new());
    }
}
