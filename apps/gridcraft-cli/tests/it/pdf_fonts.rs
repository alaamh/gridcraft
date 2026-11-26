//! UPS-03: a sheet exported to PDF draws its text in the workbook's own font family, or an
//! installed stand-in, embedded; Arabic and Latin in one cell both drawn, neither left to a
//! non-embedded standard font.
//!
//! The faces come from the folder `GRIDCRAFT_TEST_FONTS_DIR` names (Inter and Dubai, for
//! example); without it there is nothing to draw with and the tests return early.
use std::path::PathBuf;
use std::process::Command;

fn fonts() -> Option<PathBuf> {
    std::env::var_os("GRIDCRAFT_TEST_FONTS_DIR").map(PathBuf::from)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gridcraft-cli-pdf-fonts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("home")).unwrap();
    dir
}

/// Runs the CLI with only `fonts` added to the font folders (and an empty home folder, so a
/// developer's own fonts do not decide the result).
fn cli(dir: &std::path::Path, fonts: &std::path::Path, args: &[&str]) {
    let o = Command::new(env!("CARGO_BIN_EXE_gridcraft-cli"))
        .args(args)
        .env("HOME", dir.join("home"))
        .env("GRIDCRAFT_FONT_DIRS", fonts)
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn find(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Every `/ActualText` string in the PDF, decoded.
fn actual_texts(pdf: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(pdf);
    text.split("/ActualText <FEFF")
        .skip(1)
        .filter_map(|rest| {
            let hex = rest.get(..rest.find('>')?)?;
            let units: Vec<u16> = (0..hex.len()).step_by(4).filter_map(|i| u16::from_str_radix(hex.get(i..i + 4)?, 16).ok()).collect();
            String::from_utf16(&units).ok()
        })
        .collect()
}

#[test]
fn a_mixed_arabic_and_latin_sheet_prints_in_its_own_embedded_fonts() {
    let Some(fonts) = fonts() else { return };
    let dir = scratch("mixed");
    let (xlsx, pdf) = (dir.join("mixed.xlsx"), dir.join("mixed.pdf"));
    let values = r#"range.setValues={"range":"A1","values":[["Invoice 42 فاتورة","المجموع: 1,250.00 AED"],["Quarterly revenue","Q3 الربع الثالث"]]}"#;
    cli(
        &dir,
        &fonts,
        &[
            "run",
            "--cmd",
            values,
            "--cmd",
            r#"home.fontName={"range":"A1:B1","name":"Dubai"}"#,
            "--cmd",
            r#"home.fontName={"range":"A2:B2","name":"Inter"}"#,
            "--out",
            xlsx.to_str().unwrap(),
            "--quiet",
        ],
    );
    cli(&dir, &fonts, &["convert", xlsx.to_str().unwrap(), pdf.to_str().unwrap()]);
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(find(&bytes, b"/Subtype /Type3"), "the glyphs are embedded outlines");
    assert!(!find(&bytes, b"/BaseFont /Helvetica"), "no cell is left to non-embedded Helvetica");
    let texts = actual_texts(&bytes);
    for cell in ["Invoice 42 فاتورة", "المجموع: 1,250.00 AED", "Quarterly revenue", "Q3 الربع الثالث"] {
        assert!(texts.iter().any(|t| t == cell), "{cell} extracts as written: {texts:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_family_nobody_installed_prints_in_an_installed_face_of_its_kind() {
    let Some(fonts) = fonts() else { return };
    let dir = scratch("stand-in");
    let (xlsx, pdf) = (dir.join("calibri.xlsx"), dir.join("calibri.pdf"));
    cli(
        &dir,
        &fonts,
        &[
            "run",
            "--cmd",
            r#"range.setValues={"range":"A1","values":[["Plain Latin text in the default font"]]}"#,
            "--out",
            xlsx.to_str().unwrap(),
            "--quiet",
        ],
    );
    cli(&dir, &fonts, &["convert", xlsx.to_str().unwrap(), pdf.to_str().unwrap()]);
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(find(&bytes, b"/Subtype /Type3") && !find(&bytes, b"/BaseFont /Helvetica"), "Calibri, not installed, is drawn in an installed sans face");
    let _ = std::fs::remove_dir_all(dir);
}
