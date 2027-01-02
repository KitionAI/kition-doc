//! How a page is put together from what a `.docx` file says: its columns and their footnotes, rows and
//! merged cells over pages, the lines of text boxes, drop caps, borders of several lines, and what takes no
//! room. Every document is made here, of placeholder words.
use std::io::Write;

use kition_doc_engine::{
    doc::{Document, Path, Pos, StoryRef, drawing::Geom, para::InlineObject},
    io,
    layout::{
        self, DocLayout, Placed,
        display::{DisplayOptions, Draw, page_display},
    },
};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;

/// A Letter page with margins of 72 pt.
const PAGE: &str = r#"<w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>"#;

/// The bytes of a document of `body`, its last section set by `section`, and its footnotes, 10 pt text
/// without spacing throughout.
fn bytes(body: &str, section: &str, notes: &[&str]) -> Vec<u8> {
    let document = format!(r#"<w:document {NS}><w:body>{body}<w:sectPr>{PAGE}{section}</w:sectPr></w:body></w:document>"#);
    let styles = format!(
        r#"<w:styles {NS}><w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/><w:rPr><w:sz w:val="20"/></w:rPr></w:style></w:styles>"#
    );
    let note = |(k, text): (usize, &&str)| format!(r#"<w:footnote w:id="{}">{}</w:footnote>"#, k + 1, para("", text));
    let notes = format!(r#"<w:footnotes {NS}>{}</w:footnotes>"#, notes.iter().enumerate().map(note).collect::<String>());
    let base = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relations = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{base}/styles" Target="styles.xml"/><Relationship Id="rId2" Type="{base}/footnotes" Target="footnotes.xml"/></Relationships>"#
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in
        [("word/document.xml", &document), ("word/styles.xml", &styles), ("word/footnotes.xml", &notes), ("word/_rels/document.xml.rels", &relations)]
    {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn open(body: &str, section: &str, notes: &[&str]) -> Document {
    io::open_bytes("structure.docx", &bytes(body, section, notes)).unwrap()
}

fn lay(doc: &Document) -> DocLayout {
    layout::layout(doc, &mut layout::LayoutCache::new(), &Default::default())
}

/// A paragraph with properties `ppr` and runs `runs`.
fn runs(ppr: &str, runs: &str) -> String {
    format!("<w:p><w:pPr>{ppr}</w:pPr>{runs}</w:p>")
}

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<w:r><w:rPr>{rpr}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn para(ppr: &str, text: &str) -> String {
    runs(ppr, &run("", text))
}

const COLUMN_BREAK: &str = r#"<w:r><w:br w:type="column"/></w:r>"#;

/// The words of a page: each with where it starts, its baseline and its size.
fn words(doc: &Document, laid: &DocLayout, page: usize) -> Vec<(String, f32, f32, f32)> {
    fn of(draws: Vec<Draw>, out: &mut Vec<(String, f32, f32, f32)>) {
        for draw in draws {
            match draw {
                Draw::Glyphs { text, glyphs, size, .. } => {
                    out.extend(glyphs.first().map(|(_, x, y)| (text.trim().to_string(), *x, *y, size)));
                }
                // A text box whose last line runs past it.
                Draw::Clipped { items, .. } => of(items, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    of(page_display(doc, &laid.pages[page], &DisplayOptions::default()), &mut out);
    out
}

/// The place of the first word of a page that starts with `text`.
#[track_caller]
fn at(words: &[(String, f32, f32, f32)], text: &str) -> (f32, f32) {
    let found = words.iter().find(|(word, ..)| word.starts_with(text));
    found.map(|(_, x, y, _)| (*x, *y)).unwrap_or_else(|| panic!("no {text:?} in {words:?}"))
}

/// The upright lines of a page: where each stands, and from where to where.
fn uprights(laid: &DocLayout, page: usize) -> Vec<(f32, f32, f32)> {
    let items = laid.pages[page].items.iter();
    items
        .filter_map(|it| if let Placed::Rule { x0, x1, y0, y1, .. } = it { (x0 == x1 && y0 != y1).then_some((*x0, *y0, *y1)) } else { None })
        .collect()
}

#[track_caller]
fn near(found: f32, expected: f32, by: f32) {
    assert!((found - expected).abs() <= by, "{found}, not {expected}");
}

#[test]
fn a_section_from_right_to_left_fills_its_right_column_first() {
    let body = runs("", &format!("{}{COLUMN_BREAK}{}", run("", "First"), run("", "Second")));
    let columns = r#"<w:cols w:num="2" w:space="720"/>"#;
    let places = |section: &str| {
        let doc = open(&body, section, &[]);
        let laid = lay(&doc);
        let words = words(&doc, &laid, 0);
        (at(&words, "First").0, at(&words, "Second").0)
    };
    let (first, second) = places(columns);
    assert!(first < second, "{first} and {second}");
    let (first, second) = places(&format!("{columns}<w:bidi/>"));
    near(second, 72.0, 0.5);
    near(first, 72.0 + 216.0 + 36.0, 0.5);
}

#[test]
fn a_line_stands_between_columns_up_to_the_last_that_holds_text() {
    let section = r#"<w:cols w:num="3" w:sep="1" w:space="360"/>"#;
    let text = |columns: usize| (0..columns).map(|k| format!("{}{}", if k > 0 { COLUMN_BREAK } else { "" }, run("", "Text"))).collect::<String>();
    for (columns, lines) in [(1, 0), (2, 1), (3, 2)] {
        let laid = lay(&open(&runs("", &text(columns)), section, &[]));
        assert_eq!(uprights(&laid, 0).len(), lines, "{columns} columns with text");
    }
}

/// A section of `columns` columns with a line for each of `lines`, `height` and `after` its text, and a
/// section that goes on below it with one line, `before` it: how far down that is from the first one, and the
/// words of the page.
fn balanced(columns: u32, lines: &[(f32, f32)], more: &str, before: f32) -> (f32, Vec<(String, f32, f32, f32)>) {
    let ppr = |height: f32, before: f32, after: f32| {
        let [height, before, after] = [height, before, after].map(|points| (points * 20.0).round());
        format!(r#"<w:spacing w:before="{before}" w:after="{after}" w:line="{height}" w:lineRule="exact"/>"#)
    };
    let section = format!(r#"<w:sectPr>{PAGE}<w:cols w:num="{columns}" w:space="360"/></w:sectPr>"#);
    let mut body: String = lines.iter().enumerate().map(|(k, (height, after))| para(&ppr(*height, 0.0, *after), &format!("Line{k}"))).collect();
    body += more;
    // The last paragraph ends the section.
    let end = body.rfind("</w:pPr>").unwrap();
    body.insert_str(end, &section);
    let doc = open(&(body + &para(&ppr(20.0, before, 0.0), "Below")), r#"<w:type w:val="continuous"/>"#, &[]);
    let words = words(&doc, &lay(&doc), 0);
    (at(&words, "Below").1 - at(&words, "Line0").1, words)
}

#[test]
fn a_balanced_section_ends_below_its_lowest_line() {
    let even = |after: &[f32]| after.iter().map(|after| (20.0, *after)).collect::<Vec<_>>();
    // The space after the last paragraph of each column is not part of the section.
    for (after, height) in [(&[0.0, 12.0][..], 20.0), (&[0.0, 12.0, 0.0, 0.0], 40.0), (&[12.0; 4], 52.0), (&[6.0, 6.0, 6.0, 40.0], 46.0)] {
        near(balanced(2, &even(after), "", 0.0).0, height, 0.05);
    }
    // Its first line has the space after it.
    near(balanced(2, &even(&[12.0, 0.0]), "", 0.0).0, 32.0, 0.05);
    near(balanced(2, &even(&[30.0, 0.0, 0.0]), "", 0.0).0, 50.0, 0.05);
    // The space before the text below is what it has more than the space after the last paragraph, also of an
    // empty one that only ends the section.
    near(balanced(2, &even(&[0.0, 12.0]), "", 18.0).0, 26.0, 0.05);
    let mark = r#"<w:p><w:pPr><w:spacing w:before="0" w:after="160"/></w:pPr></w:p>"#;
    near(balanced(2, &even(&[0.0, 0.0, 0.0, 12.0]), mark, 18.0).0, 50.0, 0.05);
    // The line of a column break takes no room.
    let broken = format!(r#"<w:p><w:pPr><w:spacing w:line="400" w:lineRule="exact"/></w:pPr>{COLUMN_BREAK}{}</w:p>"#, run("", "Next"));
    near(balanced(2, &even(&[0.0, 6.0]), &broken, 0.0).0, 40.0, 0.05);
}

#[test]
fn balanced_columns_are_no_lower_than_they_have_to_be() {
    // The second column has room for a second line of 20.25 pt only if it ends a quarter of a point lower.
    let (_, words) = balanced(3, &[(20.0, 0.0), (20.0, 0.0), (20.25, 0.0), (20.25, 0.0), (20.0, 0.0)], "", 0.0);
    let columns: Vec<f32> = (0..5).map(|k| at(&words, &format!("Line{k}")).0).collect();
    assert!(columns[1] == columns[0] && columns[2] > columns[1] && columns[3] > columns[2] && columns[4] == columns[3], "{columns:?}");
}

#[test]
fn line_numbers_stand_beside_their_own_column() {
    let body = runs("", &format!("{}{COLUMN_BREAK}{}", run("", "First"), run("", "Second")));
    let doc = open(&body, r#"<w:lnNumType w:countBy="1"/><w:cols w:num="2" w:space="720"/>"#, &[]);
    let laid = lay(&doc);
    let words = words(&doc, &laid, 0);
    for (number, text) in [("1", "First"), ("2", "Second")] {
        let (number, text) = (at(&words, number), at(&words, text));
        near(number.1, text.1, 0.5);
        assert!(text.0 - number.0 > 9.0 && text.0 - number.0 < 24.0, "{number:?} beside {text:?}");
    }
}

#[test]
fn footnotes_are_at_the_foot_of_the_column_that_refers_to_them() {
    let refer = |id: u32| format!(r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="{id}"/></w:r>"#);
    let body = runs("", &format!("{}{}{COLUMN_BREAK}{}{}", run("", "First"), refer(1), run("", "Second"), refer(2)));
    let doc = open(&body, r#"<w:cols w:num="2" w:space="720"/>"#, &["Alpha", "Beta"]);
    let laid = lay(&doc);
    assert_eq!(laid.pages.len(), 1);
    let words = words(&doc, &laid, 0);
    let (first, second) = (at(&words, "Alpha"), at(&words, "Beta"));
    near(first.1, second.1, 0.5);
    assert!(first.0 < 288.0 && second.0 >= 324.0, "{first:?} and {second:?}");
    // Each has a line above it, no wider than its column.
    let rules = laid.pages[0].items.iter().filter_map(|it| if let Placed::Rule { x0, x1, .. } = it { Some((*x0, *x1)) } else { None });
    assert_eq!(rules.filter(|(x0, x1)| x1 - x0 > 100.0).map(|(x0, _)| x0).collect::<Vec<_>>(), [72.0, 324.0]);
}

#[test]
fn a_footnote_goes_on_as_wide_as_the_column_it_goes_on_in() {
    let reference = r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="1"/></w:r>"#;
    let note = "footnote ".repeat(900);
    let columns = |cols: &str| {
        let first = runs(&format!("<w:sectPr>{PAGE}</w:sectPr>"), &format!("{}{reference}", run("", "First")));
        let body = format!("{first}{}", para("", &"second ".repeat(900)));
        let doc = open(&body, cols, &[&note]);
        let laid = lay(&doc);
        let mut text = String::new();
        for (number, page) in laid.pages.iter().enumerate() {
            for it in page.items.iter() {
                let Placed::Lines { story: story @ StoryRef::Part(_), path, para, l0, l1, x, .. } = it else { continue };
                let Some(source) = doc.para(*story, path) else { continue };
                for line in &para.lines[*l0..*l1] {
                    text.push_str(&source.text[line.start..line.stop]);
                    // On the pages with columns the note is in one, as wide as that.
                    let (from, to) = (x + line.left, x + line.right);
                    let inside = [(72.0, 288.0), (324.0, 540.0)].iter().any(|(left, right)| from >= left - 0.1 && to <= right + 0.1);
                    assert!(number == 0 || inside, "page {number}: {from} to {to}");
                }
            }
        }
        (text.matches("footnote").count(), laid.pages.len())
    };
    // All of it, each word once.
    let (shown, pages) = columns(r#"<w:cols w:num="2" w:space="720"/>"#);
    assert!(shown == 900 && pages > 1, "{shown} on {pages} pages");
}

/// A table of `rows` of `widths` (twentieths of a point).
fn table(widths: &[u32], properties: &str, rows: &str) -> String {
    let grid: String = widths.iter().map(|w| format!(r#"<w:gridCol w:w="{w}"/>"#)).collect();
    format!("<w:tbl><w:tblPr>{properties}</w:tblPr><w:tblGrid>{grid}</w:tblGrid>{rows}</w:tbl>")
}

fn cell(width: u32, properties: &str, content: &str) -> String {
    format!(r#"<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{properties}</w:tcPr>{content}</w:tc>"#)
}

#[test]
fn the_rest_of_a_row_starts_with_the_rows_margins_and_borders() {
    let margins = r#"<w:tcMar><w:top w:w="400" w:type="dxa"/><w:bottom w:w="400" w:type="dxa"/></w:tcMar>"#;
    let text: String = (0..80).map(|k| para("", &format!("L{k}"))).collect();
    let doc = open(&format!("{}{}", table(&[4000], "", &format!("<w:tr>{}</w:tr>", cell(4000, margins, &text))), para("", "After")), "", &[]);
    let laid = lay(&doc);
    let (first, second) = (words(&doc, &laid, 0), words(&doc, &laid, 1));
    near(second[0].2, first[0].2, 0.1);
    // The part on the first page keeps the margin below its last line free of the page's own.
    assert!(720.0 - first.last().unwrap().2 > 20.0, "{:?}", first.last());

    // Each part is closed above and below, by every line its border has.
    let edge = |name: &str, style: &str| format!(r#"<w:{name} w:val="{style}" w:sz="12" w:color="000000"/>"#);
    for (style, count) in [("single", 1), ("double", 1), ("triple", 3), ("thinThickThinSmallGap", 3)] {
        let borders = format!("<w:tblBorders>{}</w:tblBorders>", ["top", "left", "bottom", "right"].map(|name| edge(name, style)).concat());
        let doc = open(&format!("{}{}", table(&[4000], &borders, &format!("<w:tr>{}</w:tr>", cell(4000, "", &text))), para("", "After")), "", &[]);
        let laid = lay(&doc);
        for page in 0..2 {
            let (mut flat, sides): (Vec<_>, Vec<_>) = rules(&laid, page).into_iter().partition(|(from, to, _)| from.1 == to.1);
            flat.sort_by(|a, b| a.0.1.total_cmp(&b.0.1));
            let lines = words(&doc, &laid, page).into_iter().filter(|(word, ..)| word.starts_with('L')).map(|(.., y, _)| y);
            let (top, foot) = (lines.clone().fold(f32::MAX, f32::min), lines.fold(0.0, f32::max));
            let (above, below): (Vec<f32>, Vec<f32>) = flat.iter().map(|(from, ..)| from.1).partition(|y| *y < top);
            assert!(
                above.len() == count && below.len() == count && below[0] > foot,
                "{style}, page {page}: {above:?} and {below:?} about {top} to {foot}"
            );
            assert!(below.windows(2).all(|pair| pair[1] - pair[0] > 1.0), "{style}, page {page}: {below:?}");
            // The sides run from the one to the other.
            let reach = 12.0;
            assert!(
                sides.iter().all(|(from, to, _)| from.1 < top && to.1 > foot && to.1 <= below[count - 1] + 0.01 && to.1 > below[0] - reach),
                "{style}: {sides:?}"
            );
        }
    }
}

/// The lines of borders on a page: from where, to where and how wide.
fn rules(laid: &DocLayout, page: usize) -> Vec<((f32, f32), (f32, f32), f32)> {
    let items = laid.pages[page].items.iter();
    items
        .filter_map(|it| if let Placed::Rule { x0, y0, x1, y1, border } = it { Some(((*x0, *y0), (*x1, *y1), border.width)) } else { None })
        .collect()
}

#[test]
fn a_cells_text_is_aligned_in_the_part_of_its_row_that_holds_it() {
    let lines = |kind: &str, count: usize| -> String {
        (0..count).map(|k| para(r#"<w:spacing w:line="400" w:lineRule="exact"/>"#, &format!("{kind}{k}"))).collect()
    };
    let (middle, foot) = (r#"<w:vAlign w:val="center"/>"#, r#"<w:vAlign w:val="bottom"/>"#);
    let cells =
        [cell(2000, "", &lines("L", 8)), cell(2000, middle, &lines("M", 2)), cell(2000, foot, &lines("B", 2)), cell(2000, middle, &lines("C", 6))];
    let row = table(&[2000; 4], "", &format!("<w:tr>{}</w:tr>", cells.concat()));
    // The page has room for four of the row's eight lines.
    let doc = open(&format!("{}{row}{}", lines("F", 28), para("", "After")), "", &[]);
    let laid = lay(&doc);
    let (first, second) = (words(&doc, &laid, 0), words(&doc, &laid, 1));
    for (page, one, other) in
        [(&first, "L0", "C0"), (&first, "L1", "M0"), (&first, "L2", "B0"), (&first, "L3", "B1"), (&second, "L4", "C4"), (&second, "L5", "C5")]
    {
        near(at(page, one).1, at(page, other).1, 0.05);
    }
}

#[test]
fn chinese_text_down_a_cell_wraps_at_the_height_of_its_row() {
    // A row of two lines of 20 pt beside a cell, `width` twentieths of a point wide, with text that runs down it:
    // the row's height, and how many lines the text takes and how far across and down.
    let row = |width: u32, text: &str| {
        let line = para(r#"<w:spacing w:line="400" w:lineRule="exact"/>"#, "Line");
        let down = cell(width, r#"<w:textDirection w:val="tbRlV"/>"#, &para("", text));
        let doc = open(&table(&[2000, width], "", &format!("<w:tr>{}{down}</w:tr>", cell(2000, "", &line.repeat(2)))), "", &[]);
        let laid = lay(&doc);
        let items = || laid.pages[0].items.iter();
        let cell = items().find_map(|it| if let Placed::Cell { rect, cell: 1, .. } = it { Some(*rect) } else { None }).unwrap();
        let down = items().find(|it| matches!(it, Placed::Lines { path, .. } if path.0[2] == 1)).unwrap();
        let Placed::Lines { l0, l1, .. } = down else { unreachable!() };
        let bounds = down.turned_bounds().unwrap();
        assert!(bounds.x > cell.x && bounds.right() < cell.right() && bounds.bottom() < cell.bottom() + 0.1, "{bounds:?} in {cell:?}");
        (cell.h, l1 - l0)
    };
    let text = "\u{7ad6}\u{6392}\u{6587}\u{5b57}".repeat(2);
    // Four characters of 10 pt to a line of 40.
    for (text, count) in [("\u{5b57}", 1), (text.as_str(), 2)] {
        let (height, lines) = row(4000, text);
        assert_eq!(lines, count);
        near(height, 40.0, 0.01);
    }
    // A cell with room for one line across is as high as all of them.
    let (height, lines) = row(500, &text);
    assert!(lines == 1 && height > 79.0, "{lines} lines in {height}");
}

#[test]
fn a_table_in_a_cell_is_between_the_sides_of_the_cells_text() {
    // How far right of the cell's text that of a table in it starts: the cell 200 pt wide, both with margins
    // of 5 pt and the table with borders of 1 pt, which stand in them.
    let starts = |width: &str, properties: &str| {
        let margins = r#"<w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar>"#;
        let fixed = r#"<w:tblLayout w:type="fixed"/>"#;
        let inner = |text: &str| cell(1000, "", &para("", text));
        let of = format!("<w:tblW {width}/>{properties}{}{fixed}{margins}", grid_borders(8));
        let nested = table(&[1000, 1000], &of, &format!("<w:tr>{}{}</w:tr>", inner("In"), inner("Next")));
        let content = format!("{}{nested}{}", para("", "Out"), para("", "End"));
        let doc = open(&table(&[4000], &format!("{fixed}{margins}"), &format!("<w:tr>{}</w:tr>", cell(4000, "", &content))), "", &[]);
        let words = words(&doc, &lay(&doc), 0);
        (at(&words, "In").0 - at(&words, "Out").0, at(&words, "Next").0 - at(&words, "In").0)
    };
    let points = r#"w:w="2000" w:type="dxa""#;
    let places =
        [("", 5.5), (r#"<w:tblInd w:w="200" w:type="dxa"/>"#, 15.5), (r#"<w:jc w:val="center"/>"#, 50.0), (r#"<w:jc w:val="right"/>"#, 100.0)];
    for (properties, expected) in places {
        let (start, column) = starts(points, properties);
        near(start, expected, 0.01);
        near(column, 50.0, 0.01);
    }
    // All of the width there is between them: 190 pt without the halves of its borders.
    let (start, column) = starts(r#"w:w="5000" w:type="pct""#, "");
    near(start, 5.5, 0.01);
    near(column, 94.5, 0.01);
}

#[test]
fn the_empty_paragraph_after_a_table_that_ends_a_cell_takes_no_room() {
    // How far below the text of the table in a cell that of the next row is, by what the cell ends with.
    let body = |last: &str| {
        let nested = table(&[2000], "", &format!("<w:tr>{}</w:tr>", cell(2000, "", &para("", "In"))));
        let rows = [format!("{nested}{last}"), para("", "Next")].map(|content| format!("<w:tr>{}</w:tr>", cell(4000, "", &content)));
        open(&table(&[4000], "", &rows.concat()), "", &[])
    };
    let down = |last: &str| {
        let doc = body(last);
        let words = words(&doc, &lay(&doc), 0);
        at(&words, "Next").1 - at(&words, "In").1
    };
    let spaced = r#"<w:spacing w:before="400" w:after="400"/><w:rPr><w:sz w:val="72"/></w:rPr>"#;
    let plain = down(&runs("", ""));
    near(down(&runs(spaced, "")), plain, 0.01);
    // One with text, or a second one, has its line.
    assert!(down(&para("", "End")) > plain + 10.0 && down(&runs("", "").repeat(2)) > plain + 20.0, "{plain}");
    // The caret goes through it, as tall as its text.
    let doc = body(&runs("", ""));
    let laid = lay(&doc);
    let pos = |path: &[u32]| Pos { story: StoryRef::Body, path: Path(path.to_vec()), off: 0 };
    let (inner, last, next) = (pos(&[0, 0, 0, 0, 0, 0, 0]), pos(&[0, 0, 0, 1]), pos(&[0, 1, 0, 0]));
    let caret = laid.caret_on(&last, 0).expect("a caret in the empty paragraph");
    assert!(caret.height > 8.0, "{caret:?}");
    for (from, dir, to) in [(&inner, 1, &last), (&last, 1, &next), (&next, -1, &last), (&last, -1, &inner)] {
        assert_eq!(laid.vertical(from, None, dir, 0).map(|(at, _)| at.path), Some(to.path.clone()), "{dir} from {from:?}");
    }
}

#[test]
fn columns_without_a_width_have_room_for_the_space_beside_chinese_text() {
    // A table that says nothing of its columns' widths, in the text and in a cell.
    let text = "\u{7532}\u{4e59}1-1";
    let auto = |grid: u32| {
        let cells = [text, text].map(|text| {
            let content = para("", text);
            format!(r#"<w:tc><w:tcPr><w:tcW w:w="0" w:type="auto"/></w:tcPr>{content}</w:tc>"#)
        });
        table(&[grid; 2], r#"<w:tblW w:w="0" w:type="auto"/>"#, &format!("<w:tr>{}</w:tr>", cells.concat()))
    };
    let lines = |body: &str| {
        let laid = lay(&open(body, "", &[]));
        let texts =
            laid.pages[0].items.iter().filter_map(|it| if let Placed::Lines { para, x, path, .. } = it { Some((para, *x, path)) } else { None });
        texts.filter(|(para, ..)| para.clusters.len() == 5).map(|(para, x, _)| (para.lines.len(), x)).collect::<Vec<_>>()
    };
    let [(1, first), (1, second)] = lines(&auto(300))[..] else { panic!("{:?}", lines(&auto(300))) };
    assert!(second - first > 30.0, "{first} and {second}");
    // In a cell the columns are as wide as the file says.
    let nested = |grid: u32| lines(&table(&[6000], "", &format!("<w:tr>{}</w:tr>", cell(6000, "", &format!("{}{}", auto(grid), para("", "End"))))));
    let [(1, first), (1, second)] = nested(1600)[..] else { panic!("{:?}", nested(1600)) };
    near(second - first, 80.0, 0.01);
}

#[test]
fn a_links_ends_are_no_place_to_end_a_line() {
    // "doc(.docx)" and so on, each name a link or none of them: the same lines in columns of several widths.
    let names = ["doc", "docx", "ppt", "pptx", "xls", "xlsx"];
    let field = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let link = |name: &str| {
        let address = r#"<w:r><w:instrText xml:space="preserve"> HYPERLINK "https://example.com/" </w:instrText></w:r>"#;
        [field("begin"), address.into(), field("separate"), run("", name), field("end")].concat()
    };
    let lines = |right: u32, linked: bool| {
        let name = |name: &str| if linked { link(name) } else { run("", name) };
        let pairs = names.chunks(2).map(|pair| [name(pair[0]), run("", "(."), name(pair[1]), run("", ")\u{3001}.")].concat()).collect::<String>();
        let text = format!("{}{pairs}{}", run("", &"\u{6587}".repeat(32)), run("", "end"));
        let laid = lay(&open(&runs(&format!(r#"<w:ind w:right="{right}"/>"#), &text), "", &[]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
        let letters =
            |line: &kition_doc_engine::layout::para::Line| (line.c0..line.c1).filter(|k| para.clusters[*k].g1 > para.clusters[*k].g0).count();
        para.lines.iter().map(letters).collect::<Vec<_>>()
    };
    for right in (0..3000).step_by(300) {
        let (plain, linked) = (lines(right, false), lines(right, true));
        assert_eq!(linked, plain, "{right}");
        assert_eq!(plain[0], 32, "the names stay together: {plain:?}");
    }
}

#[test]
fn a_mark_between_a_space_and_chinese_text_leaves_them_side_by_side() {
    // With balanced widths the space is half an em, as beside the character itself.
    let place = |mark: &str, balanced: bool| {
        let mut doc = open(&runs("", &[run("", "ab "), mark.to_string(), run("", "\u{4e00}")].concat()), "", &[]);
        if balanced {
            doc.settings.compat_flags.push("balanceSingleByteDoubleByteWidth".into());
        }
        let laid = lay(&doc);
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
        let space = para.clusters.iter().find(|c| c.end - c.start == 1 && para.clusters[0].start + 2 == c.start && c.adv > 0.0).unwrap();
        space.adv / para.styles[space.style as usize].size
    };
    for mark in ["", r#"<w:bookmarkStart w:id="1" w:name="here"/><w:bookmarkEnd w:id="1"/>"#] {
        near(place(mark, true), 0.5, 0.001);
        assert!(place(mark, false) < 0.45);
    }
}

/// The sides of a table's and its cells' borders, each `size` eighths of a point.
fn grid_borders(size: u32) -> String {
    let side = |name: &str| format!(r#"<w:{name} w:val="single" w:sz="{size}" w:space="0" w:color="auto"/>"#);
    format!("<w:tblBorders>{}</w:tblBorders>", ["top", "left", "bottom", "right", "insideH", "insideV"].map(side).concat())
}

/// A floating table of 60 pt set by `position`, its text `text`.
fn floating(position: &str, borders: u32, text: &str) -> String {
    let properties =
        format!(r#"<w:tblpPr w:leftFromText="180" w:rightFromText="180" {position}/><w:tblW w:w="1200" w:type="dxa"/>{}"#, grid_borders(borders));
    table(&[1200], &properties, &format!("<w:tr>{}</w:tr>", cell(1200, "", &para("", text))))
}

#[test]
fn a_floating_table_at_the_right_has_its_text_end_where_the_lines_do() {
    // The left edge of the text in a floating table 60 pt wide with cell margins of 5 pt and `right`, on a
    // page with 468 pt between its margins.
    let start = |place: &str, right: u32| {
        let margins = format!(r#"<w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="{right}" w:type="dxa"/></w:tblCellMar>"#);
        let properties = format!(
            r#"<w:tblpPr w:leftFromText="180" w:rightFromText="180" w:vertAnchor="text" {place} w:tblpY="1"/><w:tblW w:w="1200" w:type="dxa"/><w:tblLayout w:type="fixed"/>{margins}"#
        );
        let floating = table(&[1200], &properties, &format!("<w:tr>{}</w:tr>", cell(1200, "", &para("", "In"))));
        let doc = open(&format!("{floating}{}", para("", "Beside")), "", &[]);
        at(&words(&doc, &lay(&doc), 0), "In").0 - 72.0
    };
    for anchor in ["margin", "text"] {
        let place = |side: &str| format!(r#"w:horzAnchor="{anchor}" w:tblpXSpec="{side}""#);
        for (side, right, expected) in [("left", 100, 0.0), ("right", 100, 418.0), ("right", 300, 428.0), ("center", 100, 209.0)] {
            near(start(&place(side), right), expected, 0.01);
        }
    }
}

#[test]
fn a_floating_table_in_a_cell_stays_inside_it() {
    // How far right and down of the text of its cell, 180 pt wide with margins of 10 pt, the text of the
    // floating table stands, and how far right the text beside it. Its own text is 5.65 pt inside its side.
    let stands = |position: &str, lead: &str| {
        let content = format!("{lead}{}{}", floating(position, 4, "In"), para("", "Beside"));
        let margins = r#"<w:tblCellMar><w:left w:w="200" w:type="dxa"/><w:right w:w="200" w:type="dxa"/></w:tblCellMar>"#;
        let row = format!("<w:tr>{}{}</w:tr>", cell(4000, "", &para("", "Edge")), cell(4000, "", &content));
        let doc = open(&format!("{}{}", table(&[4000, 4000], &format!("{}{margins}", grid_borders(4)), &row), para("", "After")), "", &[]);
        let words = words(&doc, &lay(&doc), 0);
        let (edge, inside, beside) = (at(&words, "Edge"), at(&words, "In"), at(&words, "Beside"));
        (inside.0 - edge.0 - 200.0, inside.1 - edge.1, beside.0 - edge.0 - 200.0)
    };
    let check = |position: &str, lead: &str, expected: (f32, f32)| {
        let (x, y, _) = stands(position, lead);
        near(x, expected.0 + 5.65, 0.05);
        near(y, expected.1 + 0.5, 0.05);
    };
    let text = r#"w:vertAnchor="text" w:horzAnchor="margin""#;
    // Its side stands at the cell's text, and it goes no higher than the cell.
    check(&format!(r#"{text} w:tblpY="1""#), "", (0.0, 0.05));
    check(&format!(r#"{text} w:tblpY="-93""#), "", (0.0, -0.5));
    check(&format!(r#"{text} w:tblpX="200" w:tblpY="100""#), "", (10.0, 5.0));
    // It stays between the cell's sides.
    check(&format!(r#"{text} w:tblpX="-600" w:tblpY="1""#), "", (-10.0, 0.05));
    check(r#"w:vertAnchor="page" w:horzAnchor="page" w:tblpX="5000" w:tblpY="1""#, "", (130.0, 0.05));
    // From the page it is set from the cell's side, and from the top of its text also below a paragraph.
    check(r#"w:vertAnchor="page" w:horzAnchor="page" w:tblpX="300" w:tblpY="300""#, &para("", "Lead"), (5.0, 15.0));
    check(r#"w:vertAnchor="margin" w:horzAnchor="margin" w:tblpX="300" w:tblpY="300""#, "", (15.0, 15.0));
    // The text beside it keeps its distance from the border.
    near(stands(&format!(r#"{text} w:tblpY="1""#), "").2, 69.5, 0.05);
}

#[test]
fn text_beside_a_floating_table_is_clear_of_its_border() {
    let beside = |borders: u32| {
        let doc =
            open(&format!("{}{}", floating(r#"w:vertAnchor="text" w:horzAnchor="margin" w:tblpY="1""#, borders, "In"), para("", "Beside")), "", &[]);
        let words = words(&doc, &lay(&doc), 0);
        at(&words, "Beside").0 - at(&words, "In").0
    };
    near(beside(24) - beside(4), 1.25, 0.05);
}

#[test]
fn a_merged_cells_text_goes_on_over_pages_with_its_rows() {
    // Forty rows of 24 pt: the cell merged over them holds sixty lines of 14 pt, which fill its part of
    // each page.
    let text: String = (0..60).map(|k| para(r#"<w:spacing w:line="280" w:lineRule="exact"/>"#, &format!("M{k}"))).collect();
    let row = |k: usize| {
        let merged = if k == 0 { cell(2000, r#"<w:vMerge w:val="restart"/>"#, &text) } else { cell(2000, "<w:vMerge/>", "<w:p/>") };
        format!(r#"<w:tr><w:trPr><w:trHeight w:val="480" w:hRule="atLeast"/></w:trPr>{merged}{}</w:tr>"#, cell(2000, "", &para("", &format!("R{k}"))))
    };
    let doc = open(&format!("{}{}", table(&[2000, 2000], "", &(0..40).map(row).collect::<String>()), para("", "After")), "", &[]);
    let laid = lay(&doc);
    assert_eq!(laid.pages.len(), 2);
    let pages = [words(&doc, &laid, 0), words(&doc, &laid, 1)];
    let of = |page: usize, kind: &str| pages[page].iter().filter(|(word, ..)| word.starts_with(kind)).count();
    assert_eq!((of(0, "M") + of(1, "M"), of(0, "R") + of(1, "R")), (60, 40));
    assert!(of(0, "M") > 40 && of(1, "M") > 5, "{} and {}", of(0, "M"), of(1, "M"));
    assert!(pages.iter().flatten().all(|(_, _, y, _)| *y < 720.5), "nothing runs off a page");
}

/// A table of two rows, whose first cell is merged over both and holds `merged`; the second cells hold `first`
/// and `second`.
fn two_rows(merged: &str, first: &str, second: &str) -> String {
    let row = |merge: &str, content: &str, beside: &str| format!("<w:tr>{}{}</w:tr>", cell(2000, merge, content), cell(2000, "", beside));
    let rows = [row(r#"<w:vMerge w:val="restart"/>"#, merged, first), row("<w:vMerge/>", &para("", ""), second)].concat();
    table(&[2000, 2000], &grid_borders(4), &rows)
}

#[test]
fn a_merged_cells_text_is_all_there_where_one_of_its_rows_is_parted() {
    let lines = |kind: &str, count: usize| -> String {
        (0..count).map(|k| para(r#"<w:spacing w:line="400" w:lineRule="exact"/>"#, &format!("{kind}{k}"))).collect()
    };
    // A page has room for 32 lines. The row the cell starts in is parted, the one it ends in, and both.
    for (above, merged, first, second) in [(27, 90, 10, 1), (0, 120, 1, 50), (27, 150, 40, 45), (27, 40, 40, 1)] {
        let body = format!("{}{}{}", lines("F", above), two_rows(&lines("A", merged), &lines("B", first), &lines("C", second)), para("", "After"));
        let doc = open(&body, "", &[]);
        let laid = lay(&doc);
        let shown: Vec<_> = (0..laid.pages.len()).flat_map(|page| words(&doc, &laid, page)).collect();
        for (kind, count) in [("A", merged), ("B", first), ("C", second)] {
            let found: Vec<_> = shown.iter().filter(|(word, ..)| word.starts_with(kind) && word != "After").map(|(word, ..)| word.as_str()).collect();
            assert_eq!(found, (0..count).map(|k| format!("{kind}{k}")).collect::<Vec<_>>(), "{above} {merged} {first} {second}");
        }
        assert!(shown.iter().all(|(.., y, _)| *y < 720.0), "{above} {merged} {first} {second}: {shown:?}");
        // No page more than the text needs, and no row of nothing.
        let most = (above + merged.max(first + second)).div_ceil(32) + 1;
        assert!(laid.pages.len() <= most, "{} pages for {above} {merged} {first} {second}", laid.pages.len());
        // Its text starts again at the top of a page, beside that of the cell next to it.
        let next = words(&doc, &laid, 1);
        assert!(next.iter().any(|(word, _, y, _)| word.starts_with('A') && *y < 72.0 + 25.0), "{next:?}");
    }
}

#[test]
fn a_picture_taller_than_the_page_in_a_merged_cell_takes_no_empty_pages() {
    let tall = inline_shape(40.0, 700.0, "", r#"<a:prstGeom prst="rect"/>"#, "", &para("", "Inside"));
    let text = para("", "Under");
    for merged in [format!("{}{text}", runs("", &tall)), format!("{text}{}", runs("", &tall)), runs("", &tall)] {
        let doc = open(&format!("{}{}", two_rows(&merged, &para("", "First"), &para("", "Second")), para("", "After")), "", &[]);
        let laid = lay(&doc);
        let pages: Vec<_> = (0..laid.pages.len()).map(|page| words(&doc, &laid, page)).collect();
        assert!(laid.pages.len() <= 4, "{} pages", laid.pages.len());
        for word in ["First", "Second", "Inside", "After"] {
            assert_eq!(pages.iter().flatten().filter(|(shown, ..)| shown == word).count(), 1, "{word} in {pages:?}");
        }
    }
}

/// `count` lines of 20 pt, `kind` and a number each.
fn lines(kind: &str, count: usize) -> String {
    (0..count).map(|k| line(&format!("{kind}{k}"), "")).collect()
}

/// A line of 20 pt with the run `more` before its text.
fn line(text: &str, more: &str) -> String {
    runs(r#"<w:spacing w:line="400" w:lineRule="exact"/>"#, &format!("{more}{}", run("", text)))
}

/// [`inline_shape`] standing `x` and `y` points from its line's column and top, `behind` the text or before it, the
/// text beside it or not.
fn floating_shape(at: (f32, f32), size: (f32, f32), behind: bool, wrap: &str, content: &str) -> String {
    let emu = |v: f32| (v * 12_700.0).round() as i64;
    let (x, y, w, h, behind) = (emu(at.0), emu(at.1), emu(size.0), emu(size.1), u8::from(behind));
    format!(
        r#"<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="{behind}" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>{x}</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>{y}</wp:posOffset></wp:positionV><wp:extent cx="{w}" cy="{h}"/>{wrap}<wp:docPr id="1" name="Shape"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="C0C0C0"/></a:solidFill></wps:spPr><wps:txbx><w:txbxContent>{content}</w:txbxContent></wps:txbx><wps:bodyPr {INSIDE}/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
    )
}

/// The words of every page of `doc`, each once and above the foot of the page's text, page by page.
#[track_caller]
fn all_there(doc: &Document, laid: &DocLayout, expected: &[String]) -> Vec<Vec<(String, f32, f32, f32)>> {
    let pages: Vec<_> = (0..laid.pages.len()).map(|page| words(doc, laid, page)).collect();
    for word in expected {
        let found: Vec<_> = pages.iter().flatten().filter(|(shown, ..)| shown == word).collect();
        assert!(matches!(found[..], [(.., y, _)] if *y < 720.0), "{word}: {found:?} on {} pages", pages.len());
    }
    pages
}

fn named(kind: &str, count: usize) -> Vec<String> {
    (0..count).map(|k| format!("{kind}{k}")).collect()
}

#[test]
fn a_row_is_parted_above_a_table_or_a_box_further_down_in_its_cell() {
    let inner =
        table(&[1500, 1500], &grid_borders(4), &format!("<w:tr>{}{}</w:tr>", cell(1500, "", &line("Left", "")), cell(1500, "", &line("Right", ""))));
    let boxed = line("Anchor", &floating_shape((36.0, 0.0), (90.0, 30.0), false, "<wp:wrapNone/>", &para("", "Boxed")));
    for (more, name) in [(format!("{inner}{}", line("End", "")), ["Left", "Right"]), (boxed, ["Anchor", "Boxed"])] {
        let row = table(&[6000], "", &format!("<w:tr>{}</w:tr>", cell(6000, "", &format!("{}{more}{}", lines("A", 40), lines("B", 5)))));
        let doc = open(&format!("{row}{}", para("", "After")), "", &[]);
        let laid = lay(&doc);
        let expected = [named("A", 40), named("B", 5), name.map(String::from).to_vec()].concat();
        let pages = all_there(&doc, &laid, &expected);
        assert_eq!(pages.len(), 2);
        assert!(pages[1].iter().any(|(word, ..)| word == name[1]));
    }
}

#[test]
fn a_box_with_a_table_goes_on_without_the_lines_above_it() {
    let inner = table(&[1500], &grid_borders(4), &format!("<w:tr>{}</w:tr>", cell(1500, "", &para("", "Within"))));
    let boxed = floating_shape((36.0, 0.0), (90.0, 80.0), false, "<wp:wrapNone/>", &format!("{inner}{}", para("", "Lower")));
    let text: String = (0..30).map(|k| line(&format!("B{k}"), if k == 25 { &boxed } else { "" })).collect();
    let row = table(&[6000], "", &format!("<w:tr>{}</w:tr>", cell(6000, "", &text)));
    let doc = open(&format!("{}{row}{}", lines("A", 12), para("", "After")), "", &[]);
    let pages = all_there(&doc, &lay(&doc), &[named("A", 12), named("B", 30), ["Within", "Lower"].map(String::from).to_vec()].concat());
    let page = |name: &str| pages.iter().position(|words| words.iter().any(|(word, ..)| word == name));
    assert_eq!(["B0", "B25", "Within", "Lower"].map(page), [Some(0), Some(1), Some(1), Some(1)]);
}

#[test]
fn an_object_goes_on_with_all_that_belongs_to_it() {
    // A box behind the text, where the text of a merged cell goes on on the next page.
    let text = |count: usize, more: &str, behind: bool| {
        let boxed = floating_shape((0.0, 0.0), (90.0, 30.0), behind, "<wp:wrapNone/>", &para("", "Boxed"));
        (0..count).map(|k| line(&format!("A{k}"), if k == 50 { &boxed } else { more })).collect::<String>()
    };
    for behind in [true, false] {
        let doc = open(&format!("{}{}", two_rows(&text(60, "", behind), &para("", "First"), &para("", "Second")), para("", "After")), "", &[]);
        let laid = lay(&doc);
        let pages = all_there(&doc, &laid, &[named("A", 60), vec!["Boxed".into(), "First".into(), "Second".into()]].concat());
        let page = pages.iter().position(|words| words.iter().any(|(word, ..)| word == "Boxed")).unwrap();
        near(at(&pages[page], "Boxed").1, at(&pages[page], "A50").1, 12.0);
        let shapes: Vec<_> = laid.pages.iter().map(|page| page.items.iter().filter(|it| matches!(it, Placed::Shape { .. })).count()).collect();
        assert_eq!((shapes[page], shapes.iter().sum::<usize>()), (1, 1), "{behind}");
    }
    // One with a shaded line, a table and a line that ends above the foot of the page, of which the rest does not.
    let shaded = para(r#"<w:shd w:val="clear" w:color="auto" w:fill="00FF00"/>"#, "Upper");
    let inner = table(&[1500], &grid_borders(4), &format!("<w:tr>{}</w:tr>", cell(1500, "", &para("", "Within"))));
    let boxed = floating_shape((36.0, 0.0), (90.0, 80.0), false, "<wp:wrapNone/>", &format!("{shaded}{inner}{}", para("", "Lower")));
    let text: String = (0..40).map(|k| line(&format!("A{k}"), if k == 30 { &boxed } else { "" })).collect();
    let row = table(&[6000], "", &format!("<w:tr>{}</w:tr>", cell(6000, "", &text)));
    let doc = open(&format!("{row}{}", para("", "After")), "", &[]);
    let laid = lay(&doc);
    let pages = all_there(&doc, &laid, &[named("A", 40), ["Upper", "Within", "Lower"].map(String::from).to_vec()].concat());
    for word in ["Upper", "Within", "Lower"] {
        assert!(pages[1].iter().any(|(shown, ..)| shown == word), "{word}");
    }
    let of_box = |page: usize| {
        let cells = laid.pages[page].items.iter().filter(|it| matches!(it, Placed::Cell { story: StoryRef::Part(_), .. })).count();
        (cells, laid.pages[page].items.iter().filter(|it| matches!(it, Placed::Fill { .. } | Placed::Shape { .. })).count())
    };
    assert_eq!((of_box(0), of_box(1)), ((0, 0), (1, 2)));
}

#[test]
fn a_shape_taller_than_the_page_stays_beside_the_text_of_its_cell() {
    let beside = r#"<wp:wrapSquare wrapText="bothSides"/>"#;
    let tall = floating_shape((0.0, 0.0), (80.0, 760.0), false, beside, &para("", "Inside"));
    let text: String = (0..50).map(|k| line(&format!("A{k}"), if k == 0 { &tall } else { "" })).collect();
    let one = table(&[6000], "", &format!("<w:tr>{}</w:tr>", cell(6000, "", &text)));
    for body in [one, two_rows(&text, &para("", "First"), &para("", "Second"))] {
        let doc = open(&format!("{body}{}", para("", "After")), "", &[]);
        let laid = lay(&doc);
        let pages = all_there(&doc, &laid, &named("A", 50));
        assert!(pages.len() <= 3, "{} pages", pages.len());
        assert!(pages[0].iter().any(|(word, ..)| word == "Inside"));
    }
}

#[test]
fn a_row_that_may_not_be_parted_is_where_no_page_has_room_for_it() {
    let row = |count: usize| {
        let whole = format!("<w:tr><w:trPr><w:cantSplit/></w:trPr>{}</w:tr>", cell(6000, "", &lines("B", count)));
        let rows = format!("<w:tr>{}</w:tr>{whole}<w:tr>{}</w:tr>", cell(6000, "", &line("First", "")), cell(6000, "", &line("Last", "")));
        let doc = open(&format!("{}{}{}", lines("A", 20), table(&[6000], "", &rows), para("", "After")), "", &[]);
        let laid = lay(&doc);
        all_there(&doc, &laid, &[named("A", 20), named("B", count), vec!["First".into(), "Last".into()]].concat())
    };
    let starts = |pages: &[Vec<(String, f32, f32, f32)>]| pages.iter().position(|words| words.iter().any(|(word, ..)| word == "B0"));
    assert_eq!(starts(&row(25)), Some(1));
    assert_eq!(starts(&row(50)), Some(0));
}

#[test]
fn a_row_that_may_not_be_parted_goes_on_where_a_page_has_room_for_it() {
    let row = |name: &str, count: usize| format!("<w:tr><w:trPr><w:cantSplit/></w:trPr>{}</w:tr>", cell(4000, "", &lines(name, count)));
    let ends = |columns: &str| runs(&format!("<w:sectPr>{PAGE}{columns}</w:sectPr>"), "");
    // Below a section that ends far down the page.
    let body = format!("{}{}{}{}", lines("A", 24), ends(""), table(&[4000], "", &row("B", 10)), para("", "After"));
    let doc = open(&body, r#"<w:type w:val="continuous"/>"#, &[]);
    let pages = all_there(&doc, &lay(&doc), &[named("A", 24), named("B", 10)].concat());
    let shows = |words: &[(String, f32, f32, f32)]| words.iter().filter(|(word, ..)| word.starts_with('B')).count();
    assert_eq!(pages.iter().map(|words| shows(words)).collect::<Vec<_>>(), [0, 10]);
    // In columns that end level.
    let rows = ["B", "C", "D"].map(|name| row(name, 5)).concat();
    let body = format!("{}{}{}", table(&[4000], "", &rows), ends(r#"<w:cols w:num="2" w:space="720"/>"#), para("", "After"));
    let doc = open(&body, r#"<w:type w:val="continuous"/>"#, &[]);
    let pages = all_there(&doc, &lay(&doc), &[named("B", 5), named("C", 5), named("D", 5)].concat());
    for name in ["B", "C", "D"] {
        let (first, last) = (at(&pages[0], &format!("{name}0")), at(&pages[0], &format!("{name}4")));
        near(last.0, first.0, 0.1);
        near(last.1 - first.1, 80.0, 0.1);
    }
}

#[test]
fn text_down_a_merged_cell_is_whole_on_the_page_it_starts_on() {
    // Fourteen rows of 30 pt, of which the page has room for eight.
    let down = |turn: &str, align: &str, text: &str| {
        let rows: String = (0..14)
            .map(|k| {
                let merge = if k == 0 { r#"<w:vMerge w:val="restart"/>"# } else { "<w:vMerge/>" };
                let text = if k == 0 { text } else { "" };
                let side = cell(1000, &format!(r#"{merge}<w:textDirection w:val="{turn}"/>"#), &para(&format!(r#"<w:jc w:val="{align}"/>"#), text));
                format!(
                    r#"<w:tr><w:trPr><w:trHeight w:val="600" w:hRule="exact"/></w:trPr>{side}{}</w:tr>"#,
                    cell(5000, "", &para("", &format!("R{k}")))
                )
            })
            .collect();
        let doc = open(&format!("{}{}{}", lines("A", 20), table(&[1000, 5000], "", &rows), para("", "After")), "", &[]);
        let laid = lay(&doc);
        let bounds = |page: usize| {
            let items = laid.pages[page].items.iter();
            items.filter_map(Placed::turned_bounds).filter(|r| r.h > 0.0).map(|r| (r.y, r.bottom())).collect::<Vec<_>>()
        };
        assert_eq!(laid.pages.len(), 2);
        (bounds(0), bounds(1).iter().filter(|(top, bottom)| bottom - top > 1.0).count(), laid)
    };
    // Its part there is from 472 to 712.
    for turn in ["tbRlV", "btLr"] {
        let (here, there, _) = down(turn, "center", "A label");
        assert!(there == 0 && here.len() == 1, "{turn}: {here:?} and {there}");
        assert!(here[0].0 >= 471.0 && here[0].1 < 713.0, "{turn}: {here:?}");
        // Its lines are as long as that part is high, so that the text is in the middle of it.
        let (.., laid) = down(turn, "center", "A label");
        let middle = laid.pages[0].items.iter().find_map(|it| match it {
            Placed::Lines { para, l0, turn, .. } if turn.is_turned() => para.lines.get(*l0).map(|line| (line.left + line.right) / 2.0),
            _ => None,
        });
        near(middle.unwrap(), 120.0, 6.0);
        // Text longer than it goes on in the next line across the cell.
        let (here, there, _) = down(turn, "left", &"label ".repeat(20));
        assert!(there == 0 && here.iter().all(|(top, bottom)| *top >= 471.0 && *bottom < 713.0), "{turn}: {here:?} and {there}");
    }
}

#[test]
fn text_down_a_merged_cell_is_in_the_part_where_it_fits_between_its_sides() {
    // A cell 28 pt wide merged over ten rows of 20 pt, one or two of which have room on the first page.
    let label = |above: usize, words: &[&str], section: &str| {
        let rows: String = (0..10)
            .map(|k| {
                let merge = if k == 0 { r#"<w:vMerge w:val="restart"/>"# } else { "<w:vMerge/>" };
                let side = cell(
                    560,
                    &format!(r#"{merge}<w:textDirection w:val="tbRlV"/><w:vAlign w:val="center"/>"#),
                    &if k == 0 { words.iter().map(|word| para("", word)).collect() } else { para("", "") },
                );
                format!(
                    r#"<w:tr><w:trPr><w:trHeight w:val="400" w:hRule="atLeast"/></w:trPr>{side}{}</w:tr>"#,
                    cell(5000, "", &para("", &format!("R{k}")))
                )
            })
            .collect();
        let doc = open(&format!("{}{}{}", lines("A", above), table(&[560, 5000], "", &rows), para("", "After")), section, &[]);
        let laid = lay(&doc);
        assert_eq!(laid.pages.len(), 2);
        let bounds = |page: usize| -> Vec<(f32, f32)> {
            let items = laid.pages[page].items.iter();
            items.filter_map(Placed::turned_bounds).filter(|r| r.h > 1.0).map(|r| (r.x, r.right())).collect()
        };
        let sides = |page: usize| bounds(page).into_iter().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        (sides(0), sides(1))
    };
    // The lines of a table are not on the page's line grid, and neither are those of a part of a cell.
    for section in ["", r#"<w:docGrid w:type="lines" w:linePitch="360"/>"#] {
        // Two lines beside each other, in the middle of the cell.
        let (here, there) = label(30, &["ab cd ef gh"], section);
        let (left, right) = here.unwrap();
        assert!(there.is_none() && right - left > 20.0 && right - left < 28.1, "{left} to {right}, {there:?}");
        near((left + right) / 2.0, 72.0 - 5.4 + 14.0, 0.5);
        // One row has no room for its four, and it is one line further down.
        let (here, there) = label(31, &["ab cd ef gh"], section);
        let (left, right) = there.unwrap();
        assert!(here.is_none() && right - left < 14.0, "{here:?}, {left} to {right}");
        near((left + right) / 2.0, 72.0 - 5.4 + 14.0, 0.5);
    }
    // Lines that have no room beside each other in any part of it do not wait.
    let (here, there) = label(30, &["ab", "cd", "ef"], "");
    assert!(here.is_some_and(|(left, right)| right - left > 28.1) && there.is_none(), "{here:?}, {there:?}");
}

#[test]
fn the_merged_cells_of_a_floating_table_go_on_with_their_rows() {
    let position = r#"w:leftFromText="0" w:rightFromText="0" w:vertAnchor="text" w:horzAnchor="margin" w:tblpX="0" w:tblpY="0""#;
    let rows: String = (0..10)
        .map(|k| {
            let merge = if k == 0 { r#"<w:vMerge w:val="restart"/>"# } else { "<w:vMerge/>" };
            let side = cell(
                1500,
                &format!(r#"{merge}<w:shd w:val="clear" w:color="auto" w:fill="00FF00"/>"#),
                &if k == 0 { lines("M", 18) } else { line("", "") },
            );
            format!(
                r#"<w:tr><w:trPr><w:trHeight w:val="800" w:hRule="atLeast"/></w:trPr>{side}{}</w:tr>"#,
                cell(3000, "", &line(&format!("R{k}"), ""))
            )
        })
        .collect();
    let floats = table(&[1500, 3000], &format!("<w:tblpPr {position}/>{}", grid_borders(4)), &rows);
    let doc = open(&format!("{}{floats}{}", lines("A", 26), lines("B", 4)), "", &[]);
    let laid = lay(&doc);
    assert!(doc.body.iter().any(|block| block.as_table().is_some_and(|t| t.props.float.is_some())));
    let pages = all_there(&doc, &laid, &[named("A", 26), named("M", 18), named("R", 10), named("B", 4)].concat());
    assert_eq!(pages.len(), 2);
    for (page, words) in pages.iter().enumerate() {
        let shows = |kind: char| words.iter().filter(|(word, ..)| word.starts_with(kind)).count();
        assert!(shows('M') > 0 && shows('R') > 0, "page {page}: {words:?}");
        // Its shading ends with its rows there.
        let fills = laid.pages[page].items.iter().filter_map(|it| if let Placed::Fill { rect, .. } = it { Some(rect.bottom()) } else { None });
        let rows = laid.pages[page].items.iter().filter_map(|it| if let Placed::Cell { rect, .. } = it { Some(rect.bottom()) } else { None });
        near(fills.fold(0.0, f32::max), rows.fold(0.0, f32::max), 1.0);
    }
}

#[test]
fn a_floating_table_goes_on_in_the_next_column() {
    let position = r#"w:leftFromText="0" w:rightFromText="0" w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="0""#;
    let rows: String = (0..8).map(|k| format!("<w:tr>{}</w:tr>", cell(3000, "", &lines(&format!("R{k}x"), 2)))).collect();
    let floats = table(&[3000], &format!("<w:tblpPr {position}/>{}", grid_borders(4)), &rows);
    let doc = open(&format!("{}{floats}{}", lines("A", 26), lines("B", 4)), r#"<w:cols w:num="2" w:space="720"/>"#, &[]);
    assert!(doc.body.iter().any(|block| block.as_table().is_some_and(|t| t.props.float.is_some())));
    let laid = lay(&doc);
    let words = words(&doc, &laid, 0);
    let (first, last) = (at(&words, "R0x0"), at(&words, "R7x1"));
    near(last.0 - first.0, 216.0 + 36.0, 0.5);
    assert!(last.1 < first.1, "{first:?} and {last:?}");
}

/// The run of a shape `width` by `height` points in a line of text, turned by the attributes `turn`, with the
/// outline `geometry` and the text frame `body`, that holds `content`.
fn inline_shape(width: f32, height: f32, turn: &str, geometry: &str, body: &str, content: &str) -> String {
    let (w, h) = ((width * 12_700.0).round() as i64, (height * 12_700.0).round() as i64);
    format!(
        r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{w}" cy="{h}"/><wp:docPr id="1" name="Shape"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:xfrm {turn}><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>{geometry}<a:ln><a:noFill/></a:ln></wps:spPr><wps:txbx><w:txbxContent>{content}</w:txbxContent></wps:txbx><wps:bodyPr {INSIDE}>{body}</wps:bodyPr></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

#[test]
fn a_text_box_shows_the_lines_that_have_room_in_it() {
    // Three lines of 20 pt in a box without margins: one that starts at its foot does not show.
    let shown = |height: f32, rule: &str| {
        let text = |t: &str| para(&format!(r#"<w:spacing w:line="400" w:lineRule="{rule}"/>"#), t);
        let doc = open(&shape(200.0, height, "", r#"<a:prstGeom prst="rect"/>"#, INSIDE, &[text("One"), text("Two"), text("Six")].concat()), "", &[]);
        let laid = lay(&doc);
        words(&doc, &laid, 0).into_iter().map(|(word, ..)| word).filter(|word| word != "Anchor").collect::<Vec<_>>()
    };
    assert_eq!(shown(40.0, "atLeast"), ["One", "Two"]);
    assert_eq!(shown(40.3, "atLeast"), ["One", "Two", "Six"]);
    assert_eq!(shown(40.0, "exact"), ["One", "Two", "Six"]);
}

/// Margins of none, the text at the top.
const INSIDE: &str = r#"lIns="0" tIns="0" rIns="0" bIns="0""#;

/// A paragraph with a shape over the text that holds `content`: `width` by `height` points, 100 points from
/// the left and the top of the page, turned as `turn` says, its outline `geometry` and its text set by `body`.
fn shape(width: f32, height: f32, turn: &str, geometry: &str, body: &str, content: &str) -> String {
    let emu = |v: f32| (v * 12_700.0).round() as i64;
    let (w, h, at) = (emu(width), emu(height), emu(100.0));
    format!(
        r#"<w:p><w:r><w:t>Anchor</w:t></w:r><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>{at}</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>{at}</wp:posOffset></wp:positionV><wp:extent cx="{w}" cy="{h}"/><wp:wrapNone/><wp:docPr id="1" name="Shape"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:xfrm {turn}><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>{geometry}<a:ln><a:noFill/></a:ln></wps:spPr><wps:txbx><w:txbxContent>{content}</w:txbxContent></wps:txbx><wps:bodyPr {body}/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#
    )
}

#[test]
fn a_shapes_text_is_in_the_area_its_outline_has_for_text() {
    let start = |preset: &str| {
        let doc = open(&shape(200.0, 100.0, "", &format!(r#"<a:prstGeom prst="{preset}"/>"#), INSIDE, &para("", "Inside")), "", &[]);
        let laid = lay(&doc);
        at(&words(&doc, &laid, 0), "Inside")
    };
    let (whole, inside) = (start("rect"), start("ellipse"));
    // The box in an ellipse, whose corners are on it at 45 degrees.
    let part = 0.5 - std::f32::consts::FRAC_1_SQRT_2 / 2.0;
    near(whole.0, 100.0, 1.0);
    near(inside.0 - whole.0, 200.0 * part, 0.1);
    near(inside.1 - whole.1, 100.0 * part, 0.1);
}

/// How far, in degrees, the texts of a page are turned with their text boxes.
fn turned(laid: &DocLayout) -> Vec<f32> {
    laid.pages[0].items.iter().filter_map(|it| if let Placed::Spun { spin, .. } = it { Some(spin.deg) } else { None }).collect()
}

#[test]
fn a_text_boxs_text_turns_with_the_box() {
    let laid = |turn: &str, body: &str| {
        lay(&open(&shape(200.0, 100.0, turn, r#"<a:prstGeom prst="rect"/>"#, &format!("{INSIDE} {body}"), &para("", "Inside")), "", &[]))
    };
    assert!(turned(&laid("", "")).is_empty());
    let by = |turn: &str, body: &str| turned(&laid(turn, body)).first().copied().unwrap_or(0.0);
    assert!((by(r#"rot="1800000""#, "") - 30.0).abs() < 0.01);
    // Upside down where the box is mirrored from top to bottom; its other mirror does not turn it.
    assert!((by(r#"flipV="1""#, "") - 180.0).abs() < 0.01);
    assert!(by(r#"flipH="1""#, "") < 0.01);
    // Text that stays upright is level whatever the box does.
    assert!(by(r#"rot="1800000""#, r#"upright="1""#) < 0.01);
}

#[test]
fn a_click_on_turned_text_finds_it() {
    let doc = open(&shape(200.0, 100.0, r#"rot="5400000""#, r#"<a:prstGeom prst="rect"/>"#, INSIDE, &para("", "Inside")), "", &[]);
    let laid = lay(&doc);
    // The box lies 200 by 100 about (200, 150) and is turned a quarter: its text starts at its top right
    // and runs down.
    let (x, y) = (200.0 + 50.0 - 6.0, 150.0 - 100.0 + 0.5);
    let story = laid.story_at(0, x, y).expect("the box's text");
    let start = laid.hit(0, x, y, story).expect("a place in it");
    assert_eq!(start.off, 0);
    let end = laid.hit(0, x, 150.0 + 90.0, story).expect("a place in it");
    assert_eq!(end.off, "Inside".len());
}

/// A rectangle of 200 by 100 points about (200, 150), turned a quarter, that holds `content`.
fn on_its_side(content: &str) -> DocLayout {
    lay(&open(&shape(200.0, 100.0, r#"rot="5400000""#, r#"<a:prstGeom prst="rect"/>"#, INSIDE, content), "", &[]))
}

#[test]
fn what_is_in_a_turned_text_box_is_found_where_it_shows() {
    let cells = [cell(1200, "", &para("", "One")), cell(1200, "", &para("", "Two"))].concat();
    let laid = on_its_side(&format!("{}{}", table(&[1200, 1200], &grid_borders(4), &format!("<w:tr>{cells}</w:tr>")), para("", "End")));
    // Its first line is down its right side, which is at 250.
    let (one, two) = (laid.cell_at(0, 240.0, 60.0).expect("a cell"), laid.cell_at(0, 240.0, 150.0).expect("a cell"));
    assert_eq!((one.3, two.3), (0, 1));
    assert!(laid.cell_at(0, 110.0, 80.0).is_none());
    let areas = laid.cell_areas(one.0, &one.1, 0..=0);
    for (_, _, k, area) in &areas {
        assert!(area.h > 55.0 && area.w < 30.0 && area.x > 200.0, "cell {k}: {area:?}");
    }
    assert!(areas[0].3.y < areas[1].3.y, "{areas:?}");
    // Its borders are not dragged on the page's own axes.
    assert!(laid.table_zone(0, 240.0, 110.0, 4.0, one.0).is_none());

    // A shape in the text, and a box in the box.
    let inner = inline_shape(60.0, 20.0, "", r#"<a:prstGeom prst="rect"/>"#, "", &para("", "Deep"));
    let laid = on_its_side(&runs("", &inner));
    let frame = laid.find_object(0, |it| it.text_box.is_some() && !it.floating()).expect("the inner shape");
    let bounds = frame.bounds();
    near(bounds.w, 20.0, 0.1);
    near(bounds.h, 60.0, 0.1);
    near(bounds.right(), 250.0, 8.0);
    let (x, y) = (bounds.right() - 6.0, bounds.y + 1.0);
    let story = laid.story_at(0, x, y).expect("the inner text");
    assert_eq!(story, StoryRef::Part(frame.text_box.unwrap()));
    assert_eq!(laid.hit(0, x, y, story).expect("a place in it").off, 0);
    assert_eq!(laid.hit(0, x, bounds.bottom() - 1.0, story).expect("a place in it").off, "Deep".len());
    let caret = laid.caret_on(&Pos { story, path: Path::top(0), off: 0 }, 0).expect("a caret");
    assert!(caret.height == 0.0 && caret.width > 5.0 && (caret.top - bounds.y).abs() < 1.0, "{caret:?} in {bounds:?}");
}

#[test]
fn a_turned_box_in_a_text_box_keeps_its_text_turned() {
    let inner = inline_shape(60.0, 20.0, r#"rot="5400000""#, r#"<a:prstGeom prst="rect"/>"#, "", &para("", "Deep"));
    let doc = open(&shape(200.0, 150.0, "", r#"<a:prstGeom prst="rect"/>"#, INSIDE, &format!("{}{}", runs("", &inner), para("", "Under"))), "", &[]);
    let laid = lay(&doc);
    let items = &laid.pages[0].items;
    let (at, spun) = items.iter().enumerate().find(|(_, it)| matches!(it, Placed::Spun { .. })).expect("turned text");
    let Placed::Spun { text_box, items: count, .. } = spun else { panic!() };
    assert!(matches!(&items[at + 1..at + 1 + count], [Placed::Lines { story: StoryRef::Part(id), .. }] if id == text_box));
    // It is found where it is drawn: from top to bottom.
    let frame = laid.find_object(0, |it| it.text_box == Some(*text_box)).expect("the inner box");
    let (bounds, story) = (frame.bounds(), StoryRef::Part(*text_box));
    near(bounds.h, 60.0, 0.1);
    let x = bounds.right() - 6.0;
    assert_eq!(laid.hit(0, x, bounds.y + 1.0, story).expect("a place in it").off, 0);
    assert_eq!(laid.hit(0, x, bounds.bottom() - 1.0, story).expect("a place in it").off, "Deep".len());
}

#[test]
fn a_turned_text_box_goes_on_whole_with_the_row_it_is_in() {
    let lines = |count: usize| (0..count).map(|k| para(r#"<w:spacing w:line="400" w:lineRule="exact"/>"#, &format!("L{k}"))).collect::<String>();
    let turn = r#"rot="5400000""#;
    let mut at_foot = 0;
    for above in 26..33 {
        let boxed = shape(100.0, 60.0, turn, r#"<a:prstGeom prst="rect"/>"#, INSIDE, &[para("", "Upper"), para("", "Lower")].concat())
            .replace(r#"relativeFrom="page""#, r#"relativeFrom="paragraph""#)
            .replace(r#"positionH relativeFrom="paragraph""#, r#"positionH relativeFrom="column""#)
            .replace("<wp:posOffset>1270000</wp:posOffset>", "<wp:posOffset>0</wp:posOffset>");
        let row = table(&[6000], "", &format!("<w:tr>{}</w:tr>", cell(6000, "", &format!("{}{boxed}{}", lines(above), lines(20)))));
        let doc = open(&format!("{row}{}", para("", "After")), "", &[]);
        let laid = lay(&doc);
        for page in &laid.pages {
            for (k, it) in page.items.iter().enumerate() {
                let Placed::Spun { rect, text_box, items, .. } = it else { continue };
                // The turned text with its box, and nothing else.
                let inside = &page.items[k + 1..k + 1 + items];
                assert!(inside.iter().all(|it| matches!(it, Placed::Lines { story: StoryRef::Part(id), .. } if id == text_box)));
                assert_eq!(inside.len(), 2);
                assert!(page.items.iter().any(|it| matches!(it, Placed::Shape { rect: shape, .. } if shape == rect)), "{above}");
                at_foot += usize::from(rect.y > 600.0);
            }
        }
        let boxes = laid.pages.iter().flat_map(|page| &page.items).filter(|it| matches!(it, Placed::Spun { .. })).count();
        assert_eq!(boxes, 1, "{above}");
    }
    assert!(at_foot > 0);
}

#[test]
fn a_box_that_fits_its_text_has_room_for_it_in_any_outline_and_turned() {
    let text: String = (0..14).map(|k| para("", &format!("T{k}"))).collect();
    for outline in ["rect", "diamond", "ellipse", "roundRect"] {
        let boxed = shape(300.0, 60.0, "", &format!(r#"<a:prstGeom prst="{outline}"/>"#), INSIDE, &text)
            .replace(&format!("<wps:bodyPr {INSIDE}/>"), &format!("<wps:bodyPr {INSIDE}><a:spAutoFit/></wps:bodyPr>"));
        let doc = open(&boxed, "", &[]);
        let laid = lay(&doc);
        let shown = words(&doc, &laid, 0).iter().filter(|(word, ..)| word.starts_with('T')).count();
        assert_eq!(shown, 14, "{outline}");
    }
    // In a line of text and turned, its frame is as large as the line has room for.
    let object = |turn: &str| {
        let doc = open(&runs("", &inline_shape(100.0, 20.0, turn, r#"<a:prstGeom prst="rect"/>"#, "<a:spAutoFit/>", &text)), "", &[]);
        lay(&doc).find_object(0, |it| it.text_box.is_some()).expect("the box").rect
    };
    let (level, turned) = (object(""), object(r#"rot="5400000""#));
    assert!(level.h > 100.0, "{level:?}");
    near(turned.w, level.w, 0.1);
    near(turned.h, level.h, 0.1);
}

#[test]
fn a_box_that_fits_its_text_leaves_no_line_out_where_its_outline_takes_more_room() {
    let text: String = (0..220).map(|k| format!("word{k} ")).collect();
    for outline in ["rect", "roundRect", "ellipse", "octagon", "plaque"] {
        let boxed = shape(300.0, 60.0, "", &format!(r#"<a:prstGeom prst="{outline}"/>"#), INSIDE, &para("", &text))
            .replace(&format!("<wps:bodyPr {INSIDE}/>"), &format!("<wps:bodyPr {INSIDE}><a:spAutoFit/></wps:bodyPr>"));
        let doc = open(&boxed, "", &[]);
        let laid = lay(&doc);
        let shown: String = words(&doc, &laid, 0).into_iter().map(|(word, ..)| word + " ").collect();
        for k in 0..220 {
            assert!(shown.split_whitespace().any(|word| word == format!("word{k}")), "{outline}: word{k}");
        }
    }
}

#[test]
fn a_box_that_fits_its_text_has_the_room_its_outline_had() {
    // The top of a cube takes a quarter of its height, 25 pt of the 100 it has in the file.
    let height = |outline: &str| {
        let text = line("One", "");
        let boxed = shape(120.0, 100.0, "", &format!(r#"<a:prstGeom prst="{outline}"/>"#), INSIDE, &text)
            .replace(&format!("<wps:bodyPr {INSIDE}/>"), &format!("<wps:bodyPr {INSIDE}><a:spAutoFit/></wps:bodyPr>"));
        lay(&open(&boxed, "", &[])).find_object(0, |it| it.text_box.is_some()).expect("the box").rect.h
    };
    near(height("rect"), 20.0, 0.1);
    near(height("cube"), 45.0, 0.1);
}

#[test]
fn line_numbers_pass_over_a_paragraph_that_does_not_show() {
    let hidden = runs("<w:rPr><w:vanish/></w:rPr>", &run("<w:vanish/>", "Hidden"));
    let numbers = |between: &str| {
        let doc = open(&format!("{}{between}{}", para("", "First"), para("", "Second")), r#"<w:lnNumType w:countBy="1"/>"#, &[]);
        let laid = lay(&doc);
        words(&doc, &laid, 0).into_iter().filter(|(word, ..)| word.parse::<u32>().is_ok()).map(|(word, _, y, _)| (word, y)).collect::<Vec<_>>()
    };
    let plain = numbers("");
    assert_eq!(plain.len(), 2);
    assert_eq!(numbers(&hidden), plain);
}

#[test]
fn a_soft_hyphen_in_the_text_shows_and_ends_no_line() {
    let word = "abcdefghij\u{AD}".repeat(16) + "end";
    let doc = open(&para("", &word), "", &[]);
    let laid = lay(&doc);
    let shown: String = words(&doc, &laid, 0).into_iter().map(|(word, ..)| word).collect();
    assert_eq!(shown.matches(['-', '\u{2011}']).count(), 16, "{shown}");
    let Some(Placed::Lines { para: laid, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
    let text = &doc.para(StoryRef::Body, &Path::top(0)).unwrap().text;
    let ends: Vec<char> = laid.lines.iter().filter_map(|line| text[..line.stop].chars().last()).collect();
    assert!(ends.len() > 1 && !ends.contains(&'\u{2011}'), "{ends:?}");
    // One that shows where a line ends is an element of its own.
    let doc = open(&runs("", &format!("{}<w:r><w:softHyphen/></w:r>{}", run("", "ab"), run("", "cd"))), "", &[]);
    let laid = lay(&doc);
    let shown: String = words(&doc, &laid, 0).into_iter().map(|(word, ..)| word).collect();
    assert!(!shown.contains(['-', '\u{2011}']), "{shown}");
}

#[test]
fn a_hidden_paragraph_takes_no_room() {
    let hidden = r#"<w:rPr><w:vanish/></w:rPr>"#;
    let space = r#"<w:spacing w:before="240" w:after="240"/>"#;
    let second = |between: &str| {
        let doc = open(&format!("{}{between}{}", para("", "First"), para("", "Second")), "", &[]);
        let laid = lay(&doc);
        at(&words(&doc, &laid, 0), "Second").1
    };
    let plain = second("");
    near(second(&runs(&format!("{space}{hidden}"), &run("<w:vanish/>", "Hidden"))), plain, 0.01);
    near(second(&runs(&format!("{space}{hidden}"), "")), plain, 0.01);
    // With a mark that shows it has a line, and before a table too.
    assert!(second(&runs("", &run("<w:vanish/>", "Hidden"))) > plain + 5.0);
    let after = |between: &str| {
        let table = table(&[2000], "", &format!("<w:tr>{}</w:tr>", cell(2000, "", &para("", "Cell"))));
        let doc = open(&format!("{}{between}{table}{}", para("", "First"), para("", "Second")), "", &[]);
        let laid = lay(&doc);
        at(&words(&doc, &laid, 0), "Cell").1
    };
    assert!(after(&runs(hidden, &run("<w:vanish/>", "Hidden"))) > after("") + 5.0);
}

#[test]
fn a_line_makes_room_for_a_reflection_that_does_not_fade_out() {
    let height = |end: u32| {
        let effect = format!(
            r#"<w14:reflection w14:blurRad="0" w14:stA="50000" w14:stPos="0" w14:endA="{end}" w14:endPos="30000" w14:dist="0" w14:dir="5400000" w14:fadeDir="5400000" w14:sx="100000" w14:sy="-100000" w14:kx="0" w14:ky="0" w14:algn="bl"/>"#
        );
        let doc = open(&format!("{}{}", runs("", &run(&format!(r#"<w:sz w:val="40"/>{effect}"#), "First")), para("", "Second")), "", &[]);
        let laid = lay(&doc);
        let words = words(&doc, &laid, 0);
        at(&words, "Second").1
    };
    // Faded out at 30% of its height it ends there; still to be seen there, it goes on.
    assert!(height(5_000) > height(0) + 5.0, "{} and {}", height(5_000), height(0));
}

#[test]
fn a_drop_caps_frame_says_how_high_its_letter_is_and_where_it_starts() {
    let cap = |ppr: &str| {
        let frame = r#"<w:framePr w:dropCap="drop" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/>"#;
        let body = format!(
            "{}{}",
            runs(&format!("{frame}{ppr}"), &run(r#"<w:sz w:val="60"/>"#, "C")),
            para("", &"apital letters begin a text. ".repeat(20))
        );
        let doc = open(&body, "", &[]);
        let laid = lay(&doc);
        let words = words(&doc, &laid, 0);
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
        let beside = para.lines.iter().filter(|line| line.left > 10.0).count();
        (at(&words, "C"), beside)
    };
    let (start, _) = cap(r#"<w:spacing w:before="0" w:line="800" w:lineRule="exact"/>"#);
    // Its baseline is four fifths down a line of 40 pt at the top of the page, 72 pt down.
    near(start.1, 72.0 + 32.0, 0.1);
    let (moved, _) = cap(r#"<w:spacing w:before="0" w:line="800" w:lineRule="exact"/><w:ind w:firstLine="200"/>"#);
    near(moved.0 - start.0, 10.0, 0.1);
    // As many lines are beside it as start above its foot.
    let beside = |height: u32| cap(&format!(r#"<w:spacing w:before="0" w:line="{height}" w:lineRule="exact"/>"#)).1;
    assert!(beside(1600) >= beside(800) + 2, "{} and {}", beside(1600), beside(800));
}

#[test]
fn a_drop_caps_frame_comes_back_as_it_was() {
    let frame = r#"<w:framePr w:dropCap="drop" w:lines="2" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/><w:spacing w:before="60" w:line="800" w:lineRule="exact"/><w:ind w:firstLine="200"/>"#;
    let doc = open(&format!("{}{}", runs(frame, &run(r#"<w:sz w:val="60"/>"#, "C")), para("", "apital")), "", &[]);
    let place = |doc: &Document| {
        let props = &doc.para_at(&kition_doc_engine::doc::Pos::body(0, 0)).unwrap().props;
        (props.drop_cap_height, props.drop_cap_space_before, props.drop_cap_indent)
    };
    assert_eq!(place(&doc), (Some(40.0), Some(3.0), Some(10.0)));
    let mut edited = doc.clone();
    edited.insert_text(&kition_doc_engine::doc::Pos::body(0, 7), "s", &Default::default()).unwrap();
    let saved = io::save_bytes("structure.docx", &edited).unwrap();
    assert_eq!(place(&io::open_bytes("structure.docx", &saved).unwrap()), place(&doc));
}

#[test]
fn a_drop_cap_without_a_height_of_its_own_gets_none_from_its_paragraph() {
    use kition_doc_engine::doc::props::{LineSpacing, ParaProps};
    let cap = |change: &dyn Fn(&mut ParaProps)| {
        let mut doc = open(&para("", "Capital letters begin a text."), "", &[]);
        let props = &mut doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        props.drop_cap = Some(3);
        change(props);
        let before = props.clone();
        let saved = io::save_bytes("structure.docx", &doc).unwrap();
        let after = io::open_bytes("structure.docx", &saved).unwrap().para(StoryRef::Body, &Path::top(0)).unwrap().props.clone();
        let of = |props: &ParaProps| {
            (
                props.drop_cap,
                props.drop_cap_height,
                props.drop_cap_space_before,
                props.drop_cap_indent,
                props.line_spacing,
                props.indent_left,
                props.indent_first,
            )
        };
        assert_eq!(of(&after), of(&before));
    };
    cap(&|_| {});
    cap(&|props| props.line_spacing = Some(LineSpacing::Exactly(20.0)));
    cap(&|props| (props.indent_left, props.indent_first) = (Some(18.0), Some(9.0)));
    cap(&|props| (props.indent_left, props.drop_cap_in_margin) = (Some(18.0), Some(true)));
    cap(&|props| (props.indent_left, props.drop_cap_indent) = (Some(18.0), Some(0.0)));
    cap(&|props| (props.line_spacing, props.drop_cap_height) = (Some(LineSpacing::Exactly(20.0)), Some(50.0)));
}

/// A space of `above` points, then a large C in a frame set by `frame` with a line of 80 pt indented by `indent`
/// twentieths of a point, the text that goes on beside it, and a paragraph after it.
fn capital(above: u32, frame: &str, indent: u32, text: &str) -> Document {
    let space = format!(r#"<w:spacing w:before="0" w:after="0" w:line="{}" w:lineRule="exact"/>"#, above * 20);
    let frame = format!(
        r#"<w:framePr {frame} w:lines="5" w:wrap="around" w:vAnchor="text"/><w:spacing w:before="0" w:line="1600" w:lineRule="exact"/><w:ind w:firstLine="{indent}"/>"#
    );
    let letter = runs(&frame, &run(r#"<w:sz w:val="100"/>"#, "C"));
    open(&format!("{}{letter}{}{}", para(&space, "Space"), para("", text), para("", &"Following words. ".repeat(40))), "", &[])
}

const DROPPED: &str = r#"w:dropCap="drop" w:hAnchor="text""#;

#[test]
fn a_drop_cap_as_far_out_as_the_paper_goes_keeps_its_indent() {
    let place = |space: u32, indent: u32| {
        let doc =
            capital(20, &format!(r#"w:dropCap="margin" w:hAnchor="page" w:hSpace="{space}""#), indent, &"apital letters begin a text. ".repeat(12));
        let words = words(&doc, &lay(&doc), 0);
        (at(&words, "C").0, at(&words, "apital").0)
    };
    // With room in the margin the letter ends at the text, whatever its indent.
    let (near_text, text) = place(0, 0);
    near(text, 72.0, 0.1);
    near(place(0, 200).0, near_text, 0.1);
    // Without, it starts at the paper's edge, or as far from it as its line is indented, and the text beside it.
    let (edge, beside) = place(2000, 0);
    assert!(edge < 5.0 && beside > 100.0, "{edge} and {beside}");
    let (indented, moved) = place(2000, 200);
    near(indented - edge, 10.0, 0.1);
    near(moved - beside, 10.0, 0.1);
}

#[test]
fn the_text_after_a_short_paragraph_goes_on_beside_its_drop_cap() {
    let doc = capital(20, DROPPED, 0, "apital");
    let laid = lay(&doc);
    let words = words(&doc, &laid, 0);
    let (beside, first) = at(&words, "apital");
    assert!(beside > 90.0);
    // The lines that start above the letter's foot, 20 and 80 pt down the page, are beside it, those below at the edge.
    let after: Vec<_> = words.iter().filter(|(_, _, y, size)| *size < 20.0 && *y > first + 1.0).collect();
    let starts = |from: f32, to: f32| after.iter().filter(|(_, _, y, _)| *y > from && *y < to).map(|(_, x, ..)| *x).fold(f32::MAX, f32::min);
    near(starts(first, 172.0), beside, 0.1);
    near(starts(184.0, 700.0), 72.0, 0.1);
}

#[test]
fn a_drop_cap_is_whole_on_the_page_its_text_starts_on() {
    // 648 pt of the page hold text, the letter 80 of them.
    let pages = |above: u32| {
        let doc = capital(above, DROPPED, 0, &"apital letters begin a text. ".repeat(20));
        let laid = lay(&doc);
        ["C", "apital"].map(|word| (0..2).find(|page| words(&doc, &laid, *page).iter().any(|(text, ..)| text.starts_with(word))))
    };
    assert_eq!(pages(560), [Some(0), Some(0)]);
    assert_eq!(pages(580), [Some(1), Some(1)]);
}

#[test]
fn a_drop_cap_above_its_text_can_end_a_page() {
    let frame = r#"w:dropCap="drop" w:hAnchor="text" w:hSpace="31680""#;
    let places = |above: u32| {
        let doc = capital(above, frame, 0, &"apital letters begin a text. ".repeat(20));
        let laid = lay(&doc);
        let page = |off: usize| laid.caret(&kition_doc_engine::doc::Pos::body(1, off)).unwrap().page;
        let first = at(&words(&doc, &laid, page(1)), "apital").1;
        ([page(0), page(1)], first)
    };
    // The letter has room on the page and two lines below it; the letter alone; not the letter either.
    let (pages, _) = places(500);
    assert_eq!(pages, [0, 0]);
    let (pages, top) = places(560);
    assert_eq!(pages, [0, 1]);
    assert!(top > 72.0 && top < 90.0, "the text starts its page: {top}");
    let (pages, below) = places(580);
    assert_eq!(pages, [1, 1]);
    near(below - top, 80.0, 0.1);
}

#[test]
fn a_spacing_below_one_line_leaves_a_fifth_of_what_it_takes_below_the_text() {
    let baselines = |line: u32| {
        let spacing = format!(r#"<w:spacing w:before="0" w:after="0" w:line="{line}" w:lineRule="auto"/>"#);
        let doc = open(&["One", "Two", "Six"].map(|text| para(&spacing, text)).concat(), "", &[]);
        let words = words(&doc, &lay(&doc), 0);
        ["One", "Two", "Six"].map(|text| at(&words, text).1)
    };
    let [single, next, _] = baselines(240);
    let height = next - single;
    for (line, share) in [(120, 0.5), (192, 0.8)] {
        let [first, second, third] = baselines(line);
        near(second - first, height * share, 0.05);
        near(third - second, height * share, 0.05);
        near(single - first, height * (1.0 - share) * 0.8, 0.05);
    }
}

/// The lines across the page of a cell with `style` as its top border, 3 pt wide: where each is below the
/// first one's top, how wide it is and its colour; and how far the cell's text is moved down.
fn top_border(style: &str) -> (Vec<(f32, f32, String)>, f32) {
    let laid = |borders: &str| {
        let doc = open(
            &format!("{}{}", table(&[2000], "", &format!("<w:tr>{}</w:tr>", cell(2000, borders, &para("", "Cell")))), para("", "After")),
            "",
            &[],
        );
        let laid = lay(&doc);
        let top = at(&words(&doc, &laid, 0), "Cell").1;
        let lines: Vec<_> = page_display(&doc, &laid.pages[0], &DisplayOptions::default())
            .into_iter()
            .filter_map(
                |draw| if let Draw::Line { y0, y1, width, color, .. } = draw { (y0 == y1).then(|| (y0 - 72.0, width, color.hex())) } else { None },
            )
            .collect();
        (lines, top)
    };
    let border = format!(r#"<w:tcBorders><w:top w:val="{style}" w:sz="24" w:color="808080"/></w:tcBorders>"#);
    let ((lines, text), (_, plain)) = (laid(&border), laid(""));
    (lines, text - plain)
}

#[test]
fn a_border_of_several_lines_shows_each_and_takes_the_room_of_all() {
    // Where each line starts, and how wide it is.
    let cases: [(&str, &[(f32, f32)], f32); 10] = [
        ("triple", &[(0.0, 3.0), (6.0, 3.0), (12.0, 3.0)], 15.0),
        ("thinThickSmallGap", &[(0.0, 3.0), (3.75, 0.75)], 4.5),
        ("thinThickThinSmallGap", &[(0.0, 0.75), (1.5, 3.0), (5.25, 0.75)], 6.0),
        ("thinThickMediumGap", &[(0.0, 3.0), (4.5, 1.5)], 6.0),
        ("thickThinMediumGap", &[(0.0, 1.5), (3.0, 3.0)], 6.0),
        ("thinThickThinMediumGap", &[(0.0, 1.5), (3.0, 3.0), (7.5, 1.5)], 9.0),
        ("thinThickLargeGap", &[(0.0, 1.5), (4.5, 0.75)], 5.25),
        ("thickThinLargeGap", &[(0.0, 0.75), (3.75, 1.5)], 5.25),
        ("thinThickThinLargeGap", &[(0.0, 0.75), (3.75, 1.5), (8.25, 0.75)], 9.0),
        ("threeDEmboss", &[(0.0, 1.5), (1.5, 3.0), (4.5, 1.5)], 6.0),
    ];
    for (style, expected, room) in cases {
        let (lines, taken) = top_border(style);
        assert_eq!(lines.len(), expected.len(), "{style}: {lines:?}");
        for ((middle, width, _), (from, wide)) in lines.iter().zip(expected) {
            assert!((middle - width / 2.0 - from).abs() < 0.02 && (width - wide).abs() < 0.02, "{style}: {lines:?}");
        }
        near(taken, room, 0.02);
    }
    // A raised edge is lit from above, a sunk one from below.
    let light = |style: &str| top_border(style).0.into_iter().map(|(.., color)| color).collect::<Vec<_>>();
    let (raised, sunk) = (light("threeDEmboss"), light("threeDEngrave"));
    assert!(raised[0] > raised[1] && raised[1] > raised[2], "{raised:?}");
    assert_eq!(sunk.into_iter().rev().collect::<Vec<_>>(), raised);
}

#[test]
fn a_paragraphs_border_of_several_lines_is_outside_its_space_with_closed_corners() {
    let edge = |name: &str| format!(r#"<w:{name} w:val="thinThickThinSmallGap" w:sz="24" w:space="4" w:color="000000"/>"#);
    let borders = format!("<w:pBdr>{}</w:pBdr>", ["top", "left", "bottom", "right"].map(edge).concat());
    let doc = open(&format!("{}{}{}", para("", "Before"), para(&borders, "Boxed"), para("", "After")), "", &[]);
    let laid = lay(&doc);
    let lines: Vec<_> = laid.pages[0]
        .items
        .iter()
        .filter_map(|it| if let Placed::Rule { x0, y0, x1, y1, border } = it { Some((*x0, *y0, *x1, *y1, border.width)) } else { None })
        .collect();
    assert_eq!(lines.len(), 12);
    // Three boxes in each other, each closed: an upright line starts and ends where the flat ones of its
    // box do.
    let (flat, upright): (Vec<_>, Vec<_>) = lines.iter().partition(|line| line.1 == line.3);
    for (x0, y, x1, _, width) in &flat {
        let meets = |x: f32, edge: f32| {
            upright.iter().any(|(at, from, to, bottom, wide)| {
                let _ = to;
                (at - edge * wide / 2.0 - x).abs() < 0.02 && ((from - (y - width / 2.0)).abs() < 0.02 || (bottom - (y + width / 2.0)).abs() < 0.02)
            })
        };
        assert!(meets(*x0, 1.0) && meets(*x1, -1.0), "{:?} among {upright:?}", (x0, y, x1, width));
    }
    // The inner lines are 4 pt from the text: 72 pt from the page's edge, less 4, is their inner side.
    let inner = upright.iter().filter(|line| line.0 < 72.0).map(|line| line.0 + line.4 / 2.0).fold(f32::MIN, f32::max);
    near(inner, 68.0, 0.02);
}

/// A paragraph of `text` that holds an object its text goes around, `left` points from the margin and as
/// wide and as tall as `size` says.
fn around(left: f32, size: (f32, f32), text: &str) -> String {
    let emu = |v: f32| (v * 12_700.0).round() as i64;
    let (left, width, height) = (emu(left), emu(size.0), emu(size.1));
    let object = format!(
        r#"<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>{left}</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="{width}" cy="{height}"/><wp:wrapSquare wrapText="bothSides"/><wp:docPr id="1" name="Shape"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:prstGeom prst="rect"/></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
    );
    runs(r#"<w:spacing w:line="400" w:lineRule="exact"/>"#, &format!("{object}{}", run("", text)))
}

#[test]
fn a_word_with_no_room_before_an_object_goes_behind_it() {
    // An object 100 pt wide, 26 pt from the left margin, on the first line: a word wider than that goes to
    // its right, on the same line.
    let doc = open(&around(26.0, (100.0, 20.0), "Extraordinarily long words"), "", &[]);
    let laid = lay(&doc);
    let (x, y) = at(&words(&doc, &laid, 0), "Extraordinarily");
    near(x, 72.0 + 126.0, 1.0);
    assert!(y < 72.0 + 20.0, "{y}");
}

#[test]
fn an_object_that_touches_a_line_is_in_its_way() {
    let lefts = |width: f32, height: f32| {
        let doc = open(&around(0.0, (width, height), &"word ".repeat(60)), "", &[]);
        let laid = lay(&doc);
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
        (para.lines[0].left, para.lines[1].left)
    };
    // Lines of 20 pt: the second starts where an object of 20 pt ends, and below one a little lower.
    assert_eq!(lefts(100.0, 20.0), (100.0, 100.0));
    assert_eq!(lefts(100.0, 19.9), (100.0, 0.0));
    // A line an object leaves no room beside goes below it, clear of it.
    assert_eq!(lefts(468.0, 20.5), (0.0, 0.0));
}

#[test]
fn superscript_text_stands_as_high_as_the_text_beside_it() {
    let doc = open(
        &runs(
            "",
            &[
                run(r#"<w:sz w:val="40"/>"#, "Base"),
                run(r#"<w:sz w:val="40"/><w:vertAlign w:val="superscript"/>"#, "Up"),
                run(r#"<w:sz w:val="40"/><w:vertAlign w:val="subscript"/>"#, "Dn"),
            ]
            .concat(),
        ),
        "",
        &[],
    );
    let laid = lay(&doc);
    let words = words(&doc, &laid, 0);
    let of = |text: &str| words.iter().find(|(word, ..)| word == text).map(|(_, _, y, size)| (*y, *size)).unwrap();
    let (base, up, down) = (of("Base"), of("Up"), of("Dn"));
    assert!(base.1 == 20.0 && up.1 == down.1 && up.1 >= 10.0 && up.1 < 20.0, "{base:?} {up:?} {down:?}");
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
    // The tops of the two are level, and so are the bottoms of subscript text and the text beside it.
    let style = para.styles.iter().find(|style| style.size == 20.0).unwrap();
    near(base.0 - up.0, style.ascent * (1.0 - up.1 / 20.0), 0.05);
    near(down.0 - base.0, style.descent * (1.0 - down.1 / 20.0), 0.05);
    // How large it is, is its font's own, whatever stands in for it, not one share of the text's size
    // in every font.
    let share = |font: &str| {
        let set = format!(r#"<w:rFonts w:ascii="{font}" w:hAnsi="{font}"/><w:sz w:val="200"/>"#);
        let doc = open(&runs("", &format!("{}{}", run(&set, "Base"), run(&format!(r#"{set}<w:vertAlign w:val="superscript"/>"#), "Up"))), "", &[]);
        at_size(&doc, "Up") / 100.0
    };
    for (font, expected) in [("Times New Roman", 1331.0 / 2048.0), ("Arial", 1331.0 / 2048.0), ("Source Sans 3", 0.6)] {
        near(share(font), expected, 0.001);
    }
}

/// The size of the first word of a document that is `text`.
fn at_size(doc: &Document, text: &str) -> f32 {
    words(doc, &lay(doc), 0).into_iter().find(|(word, ..)| word == text).map(|(.., size)| size).unwrap()
}

/// A paragraph with a VML shape `tag` of `attributes`, 100 by 50 points, that holds "Inside".
fn vml(tag: &str, attributes: &str, text: &str) -> String {
    format!(
        r#"<w:p><w:r><w:pict><v:{tag} id="s" style="position:absolute;margin-left:20pt;margin-top:20pt;width:100pt;height:50pt;z-index:1" {attributes}><v:textbox {text}><w:txbxContent>{}</w:txbxContent></v:textbox></v:{tag}></w:pict></w:r></w:p>"#,
        para("", "Inside")
    )
}

/// The outline and the text frame of the document's first shape.
fn first_shape(doc: &Document) -> (Geom, Option<kition_doc_engine::doc::graphic::TextFrame>) {
    let para = doc.para_at(&kition_doc_engine::doc::Pos::body(0, 0)).unwrap();
    let found =
        para.objects.iter().find_map(|o| if let InlineObject::Shape { geometry, text, .. } = o { Some((geometry.clone(), *text)) } else { None });
    found.expect("a shape")
}

#[test]
fn an_old_drawings_outline_and_text_margins_are_read_and_come_back() {
    let name = |tag: &str, attributes: &str| first_shape(&open(&vml(tag, attributes, ""), "", &[])).0.preset_name().map(str::to_string);
    assert_eq!(name("rect", "").as_deref(), Some("rect"));
    assert_eq!(name("oval", "").as_deref(), Some("ellipse"));
    assert_eq!(name("roundrect", r#"arcsize="10923f""#).as_deref(), Some("roundRect"));
    assert_eq!(name("shape", r#"o:spt="4""#).as_deref(), Some("diamond"));
    // A path of its own.
    let own = vml("shape", r#"coordsize="100,100" path="m0,0l100,0,50,100xe""#, r#"inset="10pt,5pt,2pt,1pt""#);
    let doc = open(&own, "", &[]);
    let (geometry, frame) = first_shape(&doc);
    assert!(matches!(&geometry, Geom::Custom { paths, .. } if paths.len() == 1 && paths[0].d == "M 0 0 L 100 0 L 50 100 Z"), "{geometry:?}");
    assert_eq!(frame.map(|frame| frame.insets), Some([10.0, 5.0, 2.0, 1.0]));
    // With other text in it the shape is still the one it was.
    let mut edited = doc.clone();
    edited.insert_text(&kition_doc_engine::doc::Pos::body(0, 0), "x", &Default::default()).unwrap();
    let saved = io::save_bytes("structure.docx", &edited).unwrap();
    assert_eq!(first_shape(&io::open_bytes("structure.docx", &saved).unwrap()), (geometry, frame));
}

#[test]
fn an_old_drawing_turned_in_the_document_keeps_its_text_turned_with_it() {
    let upright = |doc: &Document| first_shape(doc).1.is_some_and(|frame| frame.upright);
    let turned = |doc: &Document| {
        let mut doc = doc.clone();
        let paragraph = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        let Some(InlineObject::Shape { float, .. }) = paragraph.objects.first_mut() else { panic!("a shape") };
        let mut spin = float.spin();
        spin.deg += 30.0;
        float.set_spin(spin);
        io::open_bytes("structure.docx", &io::save_bytes("structure.docx", &doc).unwrap()).unwrap()
    };
    // One the file turns has level text, and keeps it.
    let level = open(&vml("rect", "", "").replace("z-index:1", "z-index:1;rotation:30"), "", &[]);
    assert!(upright(&level) && upright(&turned(&level)));
    // In one that was not turned the text turns with the shape, in the saved file too.
    let plain = open(&vml("rect", "", ""), "", &[]);
    let (before, after) = (upright(&plain), turned(&plain));
    assert!(!before && !upright(&after));
    let laid = lay(&after);
    assert!((crate::turned(&laid).first().copied().unwrap_or(0.0) - 30.0).abs() < 0.1);
}

#[test]
fn an_old_drawing_has_no_more_outlines_and_no_wider_values_than_a_drawing_can_show() {
    let outline = format!("m0,0l100,0,50,100x{}", "em0,0l100,0,50,100x".repeat(5_000));
    let doc = open(&vml("shape", &format!(r#"coordsize="100,100" path="{outline}e""#), ""), "", &[]);
    assert!(matches!(first_shape(&doc).0, Geom::Custom { ref paths, .. } if (2..=1_000).contains(&paths.len())));
    let empty = open(&vml("shape", &format!(r#"coordsize="100,100" path="m0,0l100,0,50,100x{}""#, "e".repeat(5_000)), ""), "", &[]);
    assert!(matches!(first_shape(&empty).0, Geom::Custom { ref paths, .. } if paths.len() == 1));
    let wide = open(&vml("shape", r#"o:spt="5" adj="1e300""#, ""), "", &[]);
    assert!(first_shape(&wide).0.adjust_values().iter().all(|value| value.abs() <= 1e8));
}

#[test]
fn a_text_box_in_a_line_is_as_tall_as_its_text() {
    let second = |resize: &str| {
        let text: String = (0..6).map(|k| para("", &format!("T{k}"))).collect();
        let picture = format!(
            r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="1270000" cy="254000"/><wp:docPr id="1" name="Shape"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="254000"/></a:xfrm><a:prstGeom prst="rect"/><a:ln><a:noFill/></a:ln></wps:spPr><wps:txbx><w:txbxContent>{text}</w:txbxContent></wps:txbx><wps:bodyPr {INSIDE}>{resize}</wps:bodyPr></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
        );
        let doc = open(&format!("{}{}", runs("", &picture), para("", "Second")), "", &[]);
        let laid = lay(&doc);
        let words = words(&doc, &laid, 0);
        (words.iter().filter(|(word, ..)| word.starts_with('T')).count(), at(&words, "Second").1)
    };
    let (kept, fitted) = (second(""), second("<a:spAutoFit/>"));
    assert_eq!(fitted.0, 6);
    assert!(kept.0 < 6 && fitted.1 > kept.1 + 20.0, "{kept:?} and {fitted:?}");
}

#[test]
fn a_line_does_not_end_between_a_slash_and_an_at_sign() {
    // Columns of several widths: at the end of a line the word goes on the next one whole.
    let text = "position/@relative ".repeat(20);
    for right in (0..1600).step_by(200) {
        let doc = open(&para(&format!(r#"<w:ind w:right="{right}"/>"#), &text), "", &[]);
        let laid = lay(&doc);
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { .. })) else { panic!() };
        let starts: Vec<&str> = para.lines.iter().map(|line| &text[para.clusters[line.c0].start..]).collect();
        assert!(starts.len() > 3 && starts.iter().all(|start| start.starts_with("position")), "{starts:?}");
    }
}
