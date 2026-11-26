# gridcraft-pdf

A small PDF 1.7 writer for shaped Arabic text, vector drawing and RGBA images.

## API migration

The geometry-taking methods now use `Point` and `Rect` values to name their coordinates, and
`image_rgba` groups its pixel dimensions into an array. Update calls to the four changed methods as
follows:

```rust
use gridcraft_pdf::{Font, PdfDoc, Point, Rect};

let mut doc = PdfDoc::new();
let page = doc.add_page(612.0, 792.0);

// Before: page.link_page(20.0, 30.0, 80.0, 16.0, 1, 40.0, 50.0);
page.link_page(Rect::new(20.0, 30.0, 80.0, 16.0), 1, Point::new(40.0, 50.0));

// Before: page.stroke_line_dashed(0.0, 0.0, 100.0, 40.0, 1.0, [0, 0, 0], &[4.0, 2.0]);
page.stroke_line_dashed(Point::new(0.0, 0.0), Point::new(100.0, 40.0), 1.0, [0, 0, 0], &[4.0, 2.0]);

// Before: page.text_rotated(20.0, 40.0, 12.0, Font::Helvetica, [0, 0, 0], "Label", 0.2);
page.text_rotated(Point::new(20.0, 40.0), 12.0, Font::Helvetica, [0, 0, 0], "Label", 0.2);

let rgba = [255, 0, 0, 255];
// Before: page.image_rgba(10.0, 10.0, 24.0, 24.0, &rgba, 1, 1);
page.image_rgba(Rect::new(10.0, 10.0, 24.0, 24.0), &rgba, [1, 1]);
```

`Point::new(x, y)` uses the page's top-left origin, where y increases downward. `Rect::new(x, y,
width, height)` describes the destination or link rectangle in the same coordinate system. The
`image_rgba` pixel-size array is `[width, height]`.

## Installed text faces

`Font::named(family, bold, italic)` gives the font for a workbook's font family. When an installed
face has that family (or a family that starts with it, such as `Dubai W23 Bold` for `Dubai`), or
an installed stand-in of the same kind (Carlito for Calibri, Liberation Sans or Arimo for Arial,
then common faces of that kind), its glyphs are embedded as Type3 outlines with the text as
`ActualText`, measured with the face's own advances. Arabic the face lacks is drawn from the
Arabic face of the same weight; any other character it lacks, from the standard face of the same
kind. With no installed face, the result is the standard face (`Font::styled`), not embedded.

The font folders searched are the ones listed in `GRIDCRAFT_FONT_DIRS` (separated like `PATH`),
then the system folders. They are indexed once per process; at most 32 faces are loaded.

The tests that draw with installed faces read them from the folder `GRIDCRAFT_TEST_FONTS_DIR`
names (for example one holding Inter and Dubai) and return early without it.
