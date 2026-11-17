//! A sheet part's `<dimension ref>` is kept as the file wrote it, for readers that follow it
//! (`gridcraft-cli cells`), whatever the cells themselves span.

use super::minimal;
use crate::read_xlsx;

fn dimension_of(sheet_body: &str) -> Option<String> {
    let (wb, _) = read_xlsx(&minimal(sheet_body, &[], "", "")).unwrap();
    wb.sheet(0).unwrap().file_dimension.get().map(str::to_owned)
}

const ONE_ROW: &str = r#"<sheetData><row r="2"><c r="B2"><v>1</v></c></row></sheetData>"#;

#[test]
fn the_files_dimension_is_kept_as_written() {
    // Wider than the cells, as many writers declare it.
    assert_eq!(dimension_of(&format!(r#"<dimension ref="A1:H20"/>{ONE_ROW}"#)).as_deref(), Some("A1:H20"));
    // A single cell, as some writers declare any sheet: kept, not widened to the data.
    assert_eq!(dimension_of(&format!(r#"<dimension ref="A1"/>{ONE_ROW}"#)).as_deref(), Some("A1"));
    // No element, or one without a reference: none.
    assert_eq!(dimension_of(ONE_ROW), None);
    assert_eq!(dimension_of(&format!(r#"<dimension/>{ONE_ROW}"#)), None);
    // Not a reference at all: longer than any reference could be, so not kept.
    assert_eq!(dimension_of(&format!(r#"<dimension ref="{}"/>{ONE_ROW}"#, "A".repeat(65))), None);
}

#[test]
fn the_dimension_does_not_change_what_a_sheet_is() {
    let (with, _) = read_xlsx(&minimal(&format!(r#"<dimension ref="A1:H20"/>{ONE_ROW}"#), &[], "", "")).unwrap();
    let (without, _) = read_xlsx(&minimal(ONE_ROW, &[], "", "")).unwrap();
    assert_eq!(with.sheet(0), without.sheet(0));
}
