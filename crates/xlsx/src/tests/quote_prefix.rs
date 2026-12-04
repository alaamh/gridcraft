//! A cell format's quote prefix (`quotePrefix="1"` on its `xf`) survives a read and a save: text
//! that starts with `=`, `+`, `-` or `@` stays text when someone edits the cell in Excel.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use gridcraft_core::{CellRef, Value};
use gridcraft_model::*;

use crate::{read_xlsx, write_xlsx};

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

/// The file with `xl/styles.xml` changed by `change`.
fn with_styles(bytes: &[u8], change: impl Fn(&str) -> String) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut data = Vec::new();
        file.read_to_end(&mut data).unwrap();
        if name == "xl/styles.xml" {
            data = change(&String::from_utf8(data).unwrap()).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The `xf` of `cellXfs` the cell `at` of the first sheet points at.
fn xf_of(bytes: &[u8], at: &str) -> String {
    let sheet = part(bytes, "xl/worksheets/sheet1.xml");
    let cell = &sheet[sheet.find(&format!("<c r=\"{at}\"")).unwrap()..];
    let cell = &cell[..cell.find('>').unwrap()];
    let index: usize = cell.split(" s=\"").nth(1).map_or(0, |s| s[..s.find('"').unwrap()].parse().unwrap());
    let styles = part(bytes, "xl/styles.xml");
    let xfs = &styles[styles.find("<cellXfs").unwrap()..];
    let xfs = &xfs[..xfs.find("</cellXfs>").unwrap()];
    let xf = xfs.split("<xf ").nth(index + 1).unwrap();
    xf[..xf.find('>').unwrap()].to_owned()
}

#[test]
fn a_quote_prefix_is_kept_through_a_read_and_a_save() {
    let mut wb = Workbook::new();
    let bold = wb.styles.derive(StyleId::DEFAULT, |s| s.font.bold = true);
    let mut sheet = Sheet::new("Data");
    let a1 = CellRef::parse("A1").unwrap();
    let b1 = CellRef::parse("B1").unwrap();
    sheet.set_value(a1, Value::Text("=SUM(1,2) as text".into()));
    sheet.set_style(a1, bold);
    sheet.set_value(b1, Value::Text("plain".into()));
    wb.sheets = vec![Arc::new(sheet)];
    let written = write_xlsx(&wb).unwrap();
    // As another writer (Excel, rust_xlsxwriter) makes it: A1's format carries the prefix.
    let ours = xf_of(&written, "A1");
    let file = with_styles(&written, |styles| styles.replacen(&ours, &format!("{ours} quotePrefix=\"1\""), 1));
    assert!(xf_of(&file, "A1").contains("quotePrefix=\"1\""));
    let (read, _) = read_xlsx(&file).unwrap();
    let saved = write_xlsx(&read).unwrap();
    assert!(xf_of(&saved, "A1").contains("quotePrefix=\"1\""), "{}", xf_of(&saved, "A1"));
    assert!(!xf_of(&saved, "B1").contains("quotePrefix"), "{}", xf_of(&saved, "B1"));
    // And again: a second save keeps it.
    let (again, _) = read_xlsx(&saved).unwrap();
    assert!(xf_of(&write_xlsx(&again).unwrap(), "A1").contains("quotePrefix=\"1\""));
}
