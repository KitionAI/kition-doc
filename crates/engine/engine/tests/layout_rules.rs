//! One layout rule a test: characters on a character grid, exact lines, headers off the document
//! grid, rows that skip columns, borders of two lines, and settings left out or turned off. The text is
//! a placeholder ideograph, full-width marks and Latin letters.
use std::io::Write;

use kition_doc_engine::{
    Session,
    doc::{
        Block, Document, Table,
        para::{Anchor, InlineObject},
        props::BorderStyle,
    },
    io,
    layout::{
        self, DocLayout, Placed,
        display::{DisplayOptions, Draw, page_display},
    },
};
use kition_office_core::stored::TextDirection;
use serde_json::json;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;
const BALANCED: &str = "<w:compat><w:balanceSingleByteDoubleByteWidth/></w:compat>";
/// 1 pt more a character, lines 29.6 pt apart.
const GRID: &str = r#"<w:docGrid w:type="linesAndChars" w:linePitch="592" w:charSpace="4096"/>"#;

/// A document of `body` whose last section ends in `section` (after its page size), with
/// `settings` and its default and even headers' paragraphs.
fn open(body: &str, section: &str, settings: &str, headers: [&str; 2]) -> Document {
    let references = r#"<w:headerReference w:type="default" r:id="rIdD"/><w:headerReference w:type="even" r:id="rIdE"/>"#;
    let document = format!(
        r#"<w:document {NS}><w:body>{body}<w:sectPr>{references}<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>{section}</w:sectPr></w:body></w:document>"#
    );
    let styles = format!(
        r#"<w:styles {NS}><w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/><w:rPr><w:sz w:val="32"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/></w:rPr></w:style></w:styles>"#
    );
    let settings = format!(r#"<w:settings {NS}>{settings}</w:settings>"#);
    let [default, even] = headers.map(|paragraphs| format!(r#"<w:hdr {NS}>{paragraphs}<w:p/></w:hdr>"#));
    let base = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relations = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdS" Type="{base}/styles" Target="styles.xml"/><Relationship Id="rIdT" Type="{base}/settings" Target="settings.xml"/><Relationship Id="rIdD" Type="{base}/header" Target="header1.xml"/><Relationship Id="rIdE" Type="{base}/header" Target="header2.xml"/><Relationship Id="rIdN" Type="{base}/numbering" Target="numbering.xml"/></Relationships>"#
    );
    // List 1 numbers in full-width brackets and list 2 in ASCII ones, with nothing between the number
    // and the text; list 3 puts an ideographic comma and a space after its numbers, and list 4, in a
    // Latin font, a full stop and a space.
    let list = |id: u32, text: &str, suffix: &str| {
        format!(
            r#"<w:abstractNum w:abstractNumId="{id}"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="chineseCounting"/><w:suff w:val="{suffix}"/><w:lvlText w:val="{text}"/><w:pPr><w:ind w:left="0" w:firstLine="0"/></w:pPr><w:rPr><w:rFonts w:hint="eastAsia"/></w:rPr></w:lvl></w:abstractNum>"#
        )
    };
    let numbering = format!(
        r#"<w:numbering {NS}>{}{}{}{}<w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num><w:num w:numId="3"><w:abstractNumId w:val="3"/></w:num><w:num w:numId="4"><w:abstractNumId w:val="4"/></w:num></w:numbering>"#,
        list(1, "（%1）", "nothing"),
        list(2, "(%1)", "nothing"),
        list(3, "%1、", "space"),
        list(4, "%1.", "space")
            .replace("chineseCounting", "decimal")
            .replace(r#" w:hint="eastAsia""#, r#" w:ascii="Courier New" w:hAnsi="Courier New""#)
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in [
        ("word/document.xml", &document),
        ("word/styles.xml", &styles),
        ("word/settings.xml", &settings),
        ("word/header1.xml", &default),
        ("word/header2.xml", &even),
        ("word/numbering.xml", &numbering),
        ("word/_rels/document.xml.rels", &relations),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    io::open_bytes("rules.docx", &zip.finish().unwrap().into_inner()).unwrap()
}

fn lay(doc: &Document) -> DocLayout {
    layout::layout(doc, &mut layout::LayoutCache::new(), &Default::default())
}

/// A paragraph of one 16 pt run, 0.3 pt tighter, with East Asian fonts preferred.
fn paragraph(properties: &str, text: &str) -> String {
    format!(
        r#"<w:p><w:pPr>{properties}</w:pPr><w:r><w:rPr><w:rFonts w:hint="eastAsia"/><w:spacing w:val="-6"/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    )
}

/// The advance of each character of `text` set alone.
fn advances(text: &str, section: &str, settings: &str) -> Vec<f32> {
    let laid = lay(&open(&paragraph("", text), section, settings, [""; 2]));
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    para.clusters.iter().map(|cluster| cluster.adv).collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

/// The top of each placed piece of text on `page`, and its first line's height and baseline from
/// that top.
fn tops(laid: &DocLayout, page: usize) -> Vec<(f32, f32, f32)> {
    let items = laid.pages[page].items.iter();
    items
        .filter_map(|item| match item {
            Placed::Lines { para, l0, y, .. } => para.lines.get(*l0).map(|line| (*y, line.height, line.baseline - line.top)),
            _ => None,
        })
        .collect()
}

#[test]
fn grid_widths_grow_for_every_character_of_lines_and_chars() {
    let plain = advances("\u{4e00}\u{4e00}Ab", "", "");
    let gridded = advances("\u{4e00}\u{4e00}Ab", GRID, "");
    for (k, (a, b)) in plain.iter().zip(&gridded).enumerate() {
        assert!(near(b - a, 1.0), "character {k}: {a} and {b}");
    }
}

#[test]
fn grid_widths_and_spacing_are_shared_by_width_when_balanced() {
    // A double-byte character takes the grid's 1 pt and its own -0.3 pt twice, a single-byte one
    // half the grid's; a space beside a double-byte character is half an em and both.
    let plain = advances("\u{4e00}\u{4e00}Ab", "", "");
    let balanced = advances("\u{4e00}\u{4e00}Ab", GRID, BALANCED);
    let gained: Vec<f32> = plain.iter().zip(&balanced).map(|(a, b)| b - a).collect();
    assert!(near(gained[0], 0.7) && near(gained[1], 0.7) && near(gained[2], 0.5) && near(gained[3], 0.5), "{gained:?}");
    let off_grid = advances("\u{4e00}\u{4e00}Ab", "", BALANCED);
    assert!(near(off_grid[0] - plain[0], -0.3) && near(off_grid[2], plain[2]), "{off_grid:?} and {plain:?}");
    let space = advances("× 1", GRID, BALANCED)[1];
    assert!(near(space, 8.0 + 0.5 - 0.6), "{space}");
}

#[test]
fn grid_widths_of_snap_to_chars_stay_whole_cells() {
    let grid = r#"<w:docGrid w:type="snapToChars" w:linePitch="592" w:charSpace="4096"/>"#;
    let (plain, cells) = (advances("\u{4e00}A", "", ""), advances("\u{4e00}A", grid, ""));
    assert!(near(cells[0], 17.0) && near(cells[1], plain[1]), "{cells:?} and {plain:?}");
}

#[test]
fn full_width_space_is_as_wide_as_a_character_when_balanced() {
    for section in ["", GRID] {
        let widths = advances("\u{4e00}　\u{4e00}　　\u{4e00} \u{4e00}", section, BALANCED);
        for k in [1, 3, 4] {
            assert!(near(widths[k], widths[0]), "space {k} of {widths:?}");
        }
        assert!(widths[6] < widths[0] * 0.6, "{widths:?}");
    }
}

/// The advances of `text` in 16 pt runs kerned from `half_points` on, in ems.
fn kerned(text: &str, half_points: u32, settings: &str) -> Vec<f32> {
    let run = paragraph("", text).replace(r#"<w:spacing w:val="-6"/>"#, &format!(r#"<w:kern w:val="{half_points}"/>"#));
    let laid = lay(&open(&run, "", settings, [""; 2]));
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    para.clusters.iter().map(|cluster| cluster.adv / 16.0).collect()
}

#[test]
fn neighbouring_marks_close_up_where_they_are_kerned() {
    let same = |a: &[f32], b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(*a, *b));
    // Closing marks, a closing and an opening one, opening marks: the blank half between them goes.
    let close = [0.5, 0.5, 0.5, 1.0, 1.0, 0.5, 1.0];
    assert!(same(&kerned("》，（《\u{4e00}。）", 2, ""), &close), "{:?}", kerned("》，（《\u{4e00}。）", 2, ""));
    // From the size on, and not below it or without kerning.
    assert!(same(&kerned("》，（《\u{4e00}。）", 32, ""), &close));
    for from in [0, 33] {
        assert!(same(&kerned("》，（《\u{4e00}。）", from, ""), &[1.0; 7]));
    }
    // A pair of brackets, a question mark and a character on its own keep their places.
    assert!(same(&kerned("（）？，？\u{4e00}、\u{4e00}", 2, ""), &[1.0; 8]));
    // Only Latin text is kerned when the settings say so.
    assert!(same(&kerned("》，（《\u{4e00}。）", 2, "<w:noPunctuationKerning/>"), &[1.0; 7]));
    assert!(same(&kerned("》，（《\u{4e00}。）", 2, r#"<w:noPunctuationKerning w:val="0"/>"#), &close));
}

#[test]
fn quotes_of_a_missing_font_are_a_character_wide() {
    let quoted =
        paragraph("", "“\u{4e00}”…").replace(r#"<w:rFonts w:hint="eastAsia"/>"#, r#"<w:rFonts w:hint="eastAsia" w:eastAsia="Missing Face"/>"#);
    let laid = lay(&open(&quoted, "", "", [""; 2]));
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let widths: Vec<f32> = para.clusters.iter().map(|cluster| cluster.adv).collect();
    assert!(widths.iter().all(|width| near(*width, widths[1])), "{widths:?}");
}

#[test]
fn symbols_of_an_unnamed_east_asian_font_are_a_character_wide() {
    let widths = |fonts: &str| -> Vec<f32> {
        let text = paragraph("", "“\u{4e00}”—…").replace(r#"<w:rFonts w:hint="eastAsia"/>"#, fonts);
        let laid = lay(&open(&text, "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        para.clusters.iter().map(|cluster| cluster.adv).collect()
    };
    // The run asks for its East Asian font, and only its Latin one is named.
    let hinted = widths(r#"<w:rFonts w:hint="eastAsia" w:ascii="Courier New" w:hAnsi="Courier New"/>"#);
    assert!(hinted.iter().all(|width| near(*width, hinted[1])), "{hinted:?}");
    // Without the hint they are the Latin font's, 0.6 em wide (and the run's -0.3 pt).
    let latin = widths(r#"<w:rFonts w:ascii="Courier New" w:hAnsi="Courier New"/>"#);
    assert!([0, 2, 3, 4].iter().all(|k| (latin[*k] - 9.3).abs() < 0.05), "{latin:?}");
}

#[test]
fn closing_marks_hang_where_they_are_kerned() {
    // The column is 451.3 pt wide: 28 characters of 16 pt and 3.3 pt.
    let first = |mark: &str, half_points: u32, properties: &str| {
        let text = format!("{}{mark}{}", "\u{4e00}".repeat(28), "\u{4e00}".repeat(5));
        let run = paragraph(properties, &text).replace(r#"<w:spacing w:val="-6"/>"#, &format!(r#"<w:kern w:val="{half_points}"/>"#));
        let laid = lay(&open(&run, "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        para.lines[0].c1
    };
    for mark in ["）", "》", "”", "："] {
        assert_eq!((first(mark, 2, ""), first(mark, 0, "")), (29, 27), "{mark}");
        assert_eq!(first(mark, 2, r#"<w:overflowPunct w:val="0"/>"#), 27, "{mark}");
    }
    // A comma hangs kerned or not; a question mark, whose ink fills it, never does.
    assert_eq!((first("，", 2, ""), first("，", 0, "")), (29, 29));
    assert_eq!((first("？", 2, ""), first("？", 0, "")), (27, 27));
}

#[test]
fn latin_text_of_a_missing_font_keeps_its_widths() {
    let _fonts = kition_doc_fonts::repository_fonts_only();
    // The widths of "W", "2", "i" and a space, in em, of two fonts whose widths are known.
    for (family, widths) in [("FangSong", [0.471, 0.495, 0.389, 0.449, 0.389]), ("SimHei", [0.92, 0.58, 0.25, 0.5, 0.25])] {
        let named = format!(r#"<w:rFonts w:hint="eastAsia" w:ascii="{family}" w:hAnsi="{family}" w:eastAsia="{family}"/>"#);
        let text = paragraph("", "W2i i").replace(r#"<w:rFonts w:hint="eastAsia"/>"#, &named);
        let laid = lay(&open(&text, "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        let laid: Vec<f32> = para.clusters.iter().map(|cluster| cluster.adv).collect();
        // The run is 16 pt with 0.3 pt less after each character.
        assert!(laid.iter().zip(widths).all(|(laid, width)| (laid - (width * 16.0 - 0.3)).abs() < 0.03), "{family}: {laid:?}");
    }
}

#[test]
fn spaces_that_open_a_paragraph_are_half_a_character_when_balanced() {
    let balanced = advances("  ab c", "", BALANCED);
    let plain = advances("  ab c", "", "");
    // Half of 16 pt, and the run's -0.3 pt twice.
    assert!(near(balanced[0], 7.4) && near(balanced[1], 7.4), "{balanced:?}");
    assert!(near(balanced[4], plain[4]) || near(balanced[4] + 0.3, plain[4] + 0.6), "{balanced:?} and {plain:?}");
    let one = advances(" ab", "", BALANCED);
    assert!(near(one[0], 7.4), "{one:?}");
}

#[test]
fn table_line_ends_close_the_corners_they_meet() {
    // The horizontal lines of a table with a left border and no right one.
    let table = r#"<w:tbl><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="8" w:space="0" w:color="000000"/><w:left w:val="single" w:sz="48" w:space="0" w:color="000000"/></w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="2400"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    let laid = lay(&open(table, "", "", [""; 2]));
    let rules: Vec<[f32; 4]> = laid.pages[0]
        .items
        .iter()
        .filter_map(|item| if let Placed::Rule { x0, y0, x1, y1, .. } = item { Some([*x0, *y0, *x1, *y1]) } else { None })
        .collect();
    let [top, left] = rules[..] else { panic!("{rules:?}") };
    assert!(near(top[1], top[3]) && near(left[0], left[2]), "{rules:?}");
    assert!(near(top[0], left[0] - 3.0), "{rules:?}");
    assert!(near(top[2], left[0] + 120.0), "{rules:?}");
}

#[test]
fn exact_line_stands_on_four_fifths_of_its_height() {
    let line = |size: u32, twips: u32| {
        format!(
            r#"<w:p><w:pPr><w:spacing w:line="{twips}" w:lineRule="exact"/></w:pPr><w:r><w:rPr><w:sz w:val="{size}"/></w:rPr><w:t>&#x4E00;&#x4E00;</w:t></w:r></w:p>"#
        )
    };
    let laid = lay(&open(&[line(44, 590), line(110, 1180), line(32, 320)].concat(), GRID, "", [""; 2]));
    let lines = tops(&laid, 0);
    assert_eq!(lines.len(), 3);
    for (_, height, baseline) in lines {
        assert!(near(baseline, height * 0.8), "{baseline} of {height}");
    }
}

#[test]
fn header_off_grid_keeps_its_lines_and_widths() {
    let headers = [paragraph("", "\u{4e00}\u{4e00}"), paragraph("", "\u{4e00}\u{4e00}")].concat();
    let header = |section: &str| -> Vec<(f32, f32)> {
        let laid = lay(&open(&paragraph("", "\u{4e00}\u{4e00}"), section, "", [&headers, ""]));
        let items = laid.pages[0].header.iter();
        items
            .filter_map(|item| if let Placed::Lines { para, y, .. } = item { Some((*y, para.clusters.first().map_or(0.0, |c| c.adv))) } else { None })
            .collect()
    };
    assert_eq!(header(GRID), header(""));
}

#[test]
fn header_off_grid_even_pages_start_below_their_own() {
    let body = [paragraph("", "\u{4e00}"), paragraph("<w:pageBreakBefore/>", "\u{4e00}"), paragraph("<w:pageBreakBefore/>", "\u{4e00}")].concat();
    let tall = paragraph(r#"<w:spacing w:line="1200" w:lineRule="exact"/>"#, "\u{4e00}\u{4e00}").repeat(2);
    let laid = lay(&open(&body, "", "<w:evenAndOddHeaders/>", ["", &tall]));
    let first: Vec<f32> = (0..3).map(|page| tops(&laid, page)[0].0).collect();
    assert!(near(first[0], first[2]) && first[1] > 36.0 + 120.0, "{first:?}");
}

#[test]
fn line_units_count_grid_rows_off_the_grid_too() {
    let gap = |after: &str| {
        let first = paragraph(&format!(r#"<w:snapToGrid w:val="0"/><w:spacing {after} w:line="900" w:lineRule="exact"/>"#), "\u{4e00}");
        let laid = lay(&open(&[first, paragraph("", "\u{4e00}")].concat(), GRID, "", [""; 2]));
        let lines = tops(&laid, 0);
        lines[1].0 - lines[0].0
    };
    assert!(near(gap(r#"w:after="0" w:afterLines="50""#) - gap(r#"w:after="0""#), 14.8), "{}", gap(r#"w:afterLines="50""#));
}

#[test]
fn line_marks_opening_one_gives_up_its_left_half_at_the_start() {
    let start = |properties: &str| {
        let laid = lay(&open(&paragraph(properties, "（\u{4e00}）\u{4e00}"), "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        (para.lines[0].xs[0], para.clusters[0].adv)
    };
    let (plain, width) = start("");
    assert!(near(start("<w:topLinePunct/>").0, plain - width / 2.0), "{:?} and {plain}", start("<w:topLinePunct/>"));
}

#[test]
fn line_marks_double_byte_symbols_spread_when_justified() {
    let laid = lay(&open(&paragraph(r#"<w:jc w:val="both"/>"#, &"×".repeat(60)), "", "", [""; 2]));
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let line = &para.lines[0];
    assert!(para.lines.len() > 1);
    assert!((line.cl_right(line.c1 - 1).unwrap() - line.right).abs() < 0.05, "{:?} of {}", line.cl_right(line.c1 - 1), line.right);
}

/// The left edge and width of each cell of a fixed table with `grid` columns (twips), by row.
fn cells(grid: &[u32], rows: &[(&str, usize)]) -> Vec<Vec<(f32, f32)>> {
    let columns: String = grid.iter().map(|width| format!(r#"<w:gridCol w:w="{width}"/>"#)).collect();
    let rows: String = rows
        .iter()
        .map(|(properties, count)| format!("<w:tr><w:trPr>{properties}</w:trPr>{}</w:tr>", "<w:tc><w:p/></w:tc>".repeat(*count)))
        .collect();
    let table = format!(r#"<w:tbl><w:tblPr><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid>{columns}</w:tblGrid>{rows}</w:tbl><w:p/>"#);
    let laid = lay(&open(&table, "", "", [""; 2]));
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    for item in &laid.pages[0].items {
        if let Placed::Cell { rect, row, .. } = item {
            out.resize_with(out.len().max(row + 1), Vec::new);
            out[*row].push((rect.x, rect.w));
        }
    }
    out
}

#[test]
fn row_columns_skipped_push_the_row_along() {
    let rows = cells(&[400, 2000, 3000, 400], &[("", 4), (r#"<w:gridBefore w:val="1"/><w:gridAfter w:val="1"/>"#, 2)]);
    assert_eq!(rows[1].len(), 2);
    for (k, (x, w)) in rows[1].iter().enumerate() {
        assert!(near(*x, rows[0][k + 1].0) && near(*w, rows[0][k + 1].1), "{rows:?}");
    }
}

#[test]
fn row_columns_narrow_ones_keep_their_width() {
    let rows = cells(&[2000, 5, 2000], &[("", 3)]);
    assert!(near(rows[0][1].1, 0.25) && near(rows[0][2].0 - rows[0][0].0, 100.25), "{rows:?}");
}

#[test]
fn left_out_line_numbers_counted_by_none_are_not_shown() {
    assert!(open(&paragraph("", "\u{4e00}"), r#"<w:lnNumType w:countBy="0"/>"#, "", [""; 2]).last_section.line_numbers.is_none());
    assert!(open(&paragraph("", "\u{4e00}"), r#"<w:lnNumType w:countBy="1"/>"#, "", [""; 2]).last_section.line_numbers.is_some());
}

#[test]
fn left_out_table_anchor_is_the_margin() {
    let anchor = |attribute: &str| {
        let table = format!(
            r#"<w:tbl><w:tblPr><w:tblpPr w:horzAnchor="margin" {attribute} w:tblpYSpec="bottom"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
        );
        let doc = open(&table, "", "", [""; 2]);
        let Block::Table(table) = doc.body[0].as_ref() else { panic!() };
        table.props.float.unwrap().v_rel
    };
    assert_eq!(anchor(""), Anchor::Margin);
    assert_eq!(anchor(r#"w:vertAnchor="text""#), Anchor::Paragraph);
    assert_eq!(anchor(r#"w:vertAnchor="page""#), Anchor::Page);
}

/// A paragraph holding a text box of three characters that fits its text, aligned `outside` up and
/// down in the margins; `body` is its text body's attributes.
fn text_box(body: &str) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="margin"><wp:align>outside</wp:align></wp:positionV><wp:extent cx="1828800" cy="1828800"/><wp:wrapNone/><wp:docPr id="1" name="Number"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="1828800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>&#x4E00;&#x4E00;&#x4E00;</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr {body} wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:spAutoFit/></wps:bodyPr></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#
    )
}

/// The top, width and height of a header's text box on each of two pages.
fn boxes(body: &str) -> Vec<(f32, f32, f32)> {
    let shape = text_box(body);
    let laid = lay(&open(&[paragraph("", "\u{4e00}"), paragraph("<w:pageBreakBefore/>", "\u{4e00}")].concat(), "", "", [&shape, ""]));
    let rect = |page: usize| {
        let mut items = laid.pages[page].header.iter();
        items.find_map(|item| if let Placed::Object { rect, .. } = item { Some((rect.y, rect.w, rect.h)) } else { None }).unwrap()
    };
    vec![rect(0), rect(1)]
}

#[test]
fn text_box_direction_makes_it_as_tall_as_its_line() {
    let (flat, turned) = (boxes("")[0], boxes(r#"vert="eaVert""#)[0]);
    assert!(near(turned.1, flat.2) && near(turned.2, flat.1), "{flat:?} and {turned:?}");
}

#[test]
fn text_box_direction_outside_is_the_top_of_even_pages() {
    let placed = boxes("");
    assert!(near(placed[0].0 + placed[0].2, 841.9 - 72.0) && near(placed[1].0, 72.0), "{placed:?}");
}

/// The characters of a text box's `text` in `font` that stand upright on the page.
fn standing(body: &str, font: &str, text: &str) -> String {
    let fonts = format!(r#"<w:rPr><w:rFonts w:hint="eastAsia" w:ascii="{font}" w:hAnsi="{font}" w:eastAsia="MS Mincho"/></w:rPr>"#);
    let doc = open(&text_box(body).replace("<w:t>&#x4E00;&#x4E00;&#x4E00;</w:t>", &format!("{fonts}<w:t>{text}</w:t>")), "", "", [""; 2]);
    let laid = lay(&doc);
    let mut standing = String::new();
    for draw in page_display(&doc, &laid.pages[0], &DisplayOptions::default()) {
        let Draw::Turned { items, .. } = draw else { continue };
        for item in items {
            let Draw::Rotated { items, .. } = item else { continue };
            standing.extend(items.iter().filter_map(|item| if let Draw::Glyphs { text, .. } = item { Some(text.trim()) } else { None }));
        }
    }
    standing
}

#[test]
fn text_box_upright_characters_are_east_asian_or_alone() {
    let vertical = r#"vert="eaVert""#;
    assert_eq!(standing(vertical, "MS Mincho", "—　3　—"), "—3—");
    // Numbers of several digits, and a dash joined to text, lie along the line.
    assert_eq!(standing(vertical, "MS Mincho", "\u{4e00}12\u{4e00}—\u{4e00}3\u{4e00}"), "\u{4e00}\u{4e00}\u{4e00}3\u{4e00}");
    assert_eq!(standing(vertical, "Times New Roman", "\u{4e00}3\u{4e00}"), "\u{4e00}\u{4e00}");
    // Plain vertical text is turned as a whole.
    assert_eq!(standing(r#"vert="vert""#, "MS Mincho", "—　3　—\u{4e00}"), "");
}

#[test]
fn two_line_border_draws_a_thick_and_a_thin_line() {
    let rules = |style: &str| -> Vec<(f32, f32)> {
        let table = format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcBorders><w:bottom w:val="{style}" w:sz="18" w:color="FF0000"/></w:tcBorders></w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
        );
        let laid = lay(&open(&table, "", "", [""; 2]));
        let items = laid.pages[0].items.iter();
        items.filter_map(|item| if let Placed::Rule { y0, border, .. } = item { Some((*y0, border.width)) } else { None }).collect()
    };
    let [thick, thin] = rules("thinThickSmallGap")[..] else { panic!("{:?}", rules("thinThickSmallGap")) };
    assert!(near(thick.1, 2.25) && near(thin.1, 0.75) && near(thin.0 - thick.0, 2.25), "{thick:?} {thin:?}");
    let [thin, thick] = rules("thickThinSmallGap")[..] else { panic!("{:?}", rules("thickThinSmallGap")) };
    assert!(near(thick.1, 2.25) && near(thin.1, 0.75) && near(thick.0 - thin.0, 2.25), "{thin:?} {thick:?}");
}

/// The lines of a table of one cell bordered by `borders`, in points: (upright, place across, width,
/// from, to), and the top of the cell's text.
fn bordered(borders: &str) -> (Vec<(bool, f32, f32, f32, f32)>, f32) {
    let table = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcBorders>{borders}</w:tcBorders></w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
    );
    let laid = lay(&open(&table, "", "", [""; 2]));
    let lines = laid.pages[0].items.iter().filter_map(|item| {
        let Placed::Rule { x0, y0, x1, y1, border } = item else { return None };
        Some(if y0 == y1 { (false, *y0, border.width, *x0, *x1) } else { (true, *x0, border.width, *y0, *y1) })
    });
    (lines.collect(), tops(&laid, 0)[0].0)
}

#[test]
fn two_line_border_room_is_shared_in_one_order_on_every_edge() {
    let border = |edge: &str| format!(r#"<w:{edge} w:val="thinThickSmallGap" w:sz="24" w:color="000000"/>"#);
    for edge in ["top", "left", "bottom", "right"] {
        let (lines, _) = bordered(&border(edge));
        let [thick, thin] = lines[..] else { panic!("{edge}: {lines:?}") };
        assert!(near(thick.2, 3.0) && near(thin.2, 0.75) && near(thin.1 - thick.1, 2.625), "{edge}: {lines:?}");
    }
}

#[test]
fn two_line_border_room_holds_both_and_their_gap() {
    let border = |edge: &str| format!(r#"<w:{edge} w:val="thinThickSmallGap" w:sz="24" w:color="000000"/>"#);
    let (_, plain) = bordered("");
    let (_, text) = bordered(&border("top"));
    assert!(near(text - plain, 4.5), "{text} and {plain}");
    // The upright lines run from the inner side of the one above to that of the one below.
    let (lines, text) = bordered(&["top", "left", "bottom"].map(border).concat());
    let upright: Vec<_> = lines.iter().filter(|line| line.0).collect();
    let below = lines.iter().filter(|line| !line.0 && line.1 > text).map(|line| line.1 - line.2 / 2.0).fold(f32::MAX, f32::min);
    assert_eq!(upright.len(), 2);
    for line in upright {
        assert!(near(line.3, text) && near(line.4, below), "{lines:?}");
    }
}

#[test]
fn row_height_of_an_exact_last_row_leaves_out_its_bottom_border() {
    let after = |borders: &str| {
        let row = |cell: &str| {
            format!(r#"<w:tr><w:trPr><w:trHeight w:val="600" w:hRule="exact"/></w:trPr><w:tc><w:tcPr>{cell}</w:tcPr><w:p/></w:tc></w:tr>"#)
        };
        let table = format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid>{}{}</w:tbl>{}"#,
            row(borders),
            row(borders),
            paragraph("", "\u{4e00}")
        );
        tops(&lay(&open(&table, "", "", [""; 2])), 0).last().unwrap().0
    };
    let border = r#"<w:tcBorders><w:bottom w:val="single" w:sz="48" w:color="000000"/></w:tcBorders>"#;
    assert!(near(after(border) - after(""), 6.0), "{} and {}", after(border), after(""));
}

#[test]
fn row_top_margin_is_the_tallest_of_its_cells() {
    let cell = |top: u32| format!(r#"<w:tc><w:tcPr><w:tcMar><w:top w:w="{top}" w:type="dxa"/></w:tcMar></w:tcPr><w:p/></w:tc>"#);
    let row = |tops: [u32; 2]| format!("<w:tr>{}{}</w:tr>", cell(tops[0]), cell(tops[1]));
    let table = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>{}{}</w:tbl><w:p/>"#,
        row([0, 200]),
        row([40, 0])
    );
    let laid = lay(&open(&table, "", "", [""; 2]));
    let text: Vec<f32> = tops(&laid, 0).iter().map(|line| line.0).collect();
    let items = laid.pages[0].items.iter();
    let rows: Vec<f32> = items.filter_map(|item| if let Placed::Cell { rect, .. } = item { Some(rect.y) } else { None }).collect();
    for (k, top) in [10.0, 10.0, 2.0, 2.0].into_iter().enumerate() {
        assert!(near(text[k] - rows[k], top), "cell {k}: {text:?} in {rows:?}");
    }
}

#[test]
fn blank_line_is_as_tall_as_its_paragraph_mark() {
    let height = |mark: u32, size: u32, content: &str| {
        let run = format!(r#"<w:r><w:rPr><w:rFonts w:hint="eastAsia"/><w:sz w:val="{size}"/></w:rPr>{content}</w:r>"#);
        let first = format!(r#"<w:p><w:pPr><w:rPr><w:sz w:val="{mark}"/></w:rPr></w:pPr>{run}</w:p>"#);
        let laid = lay(&open(&[first, paragraph("", "\u{4e00}")].concat(), "", "", [""; 2]));
        let lines = tops(&laid, 0);
        lines[1].0 - lines[0].0
    };
    for (mark, size) in [(64, 18), (18, 64)] {
        let empty = height(mark, size, "");
        for content in ["<w:tab/>", r#"<w:t xml:space="preserve"> </w:t>"#, "<w:t>\u{3000}</w:t>", "<w:tab/><w:tab/>"] {
            assert!(near(height(mark, size, content), empty), "{content}: {} and {empty}", height(mark, size, content));
        }
    }
    assert!(!near(height(18, 64, "<w:t>\u{4e00}</w:t>"), height(18, 64, "")));
}

/// `doc` saved as `.docx` and read back.
fn saved(doc: &Document) -> Document {
    io::open_bytes("saved.docx", &io::save_bytes("saved.docx", doc).unwrap()).unwrap()
}

/// The table that starts the body.
fn first_table(doc: &Document) -> &Table {
    let Block::Table(table) = doc.body[0].as_ref() else { panic!() };
    table
}

#[test]
fn row_columns_skipped_are_saved() {
    let grid = r#"<w:tblGrid><w:gridCol w:w="500"/><w:gridCol w:w="2000"/><w:gridCol w:w="500"/><w:gridCol w:w="500"/></w:tblGrid>"#;
    let row = r#"<w:tr><w:trPr><w:gridBefore w:val="1"/><w:gridAfter w:val="2"/></w:trPr><w:tc><w:p/></w:tc></w:tr>"#;
    let doc = saved(&open(&format!("<w:tbl><w:tblPr/>{grid}{row}</w:tbl><w:p/>"), "", "", [""; 2]));
    let row = &first_table(&doc).rows[0].props;
    assert_eq!((row.columns_before, row.columns_after), (1, 2));
}

/// The way the lines of the first body paragraph's text box run.
fn direction(doc: &Document) -> Option<TextDirection> {
    let Block::Para(paragraph) = doc.body[0].as_ref() else { panic!() };
    let Some(InlineObject::Shape { text, .. }) = paragraph.objects.first() else { panic!() };
    text.unwrap().direction
}

#[test]
fn text_box_direction_stays_when_its_text_changes_and_when_saved() {
    let mut s = Session::new(open(&text_box(r#"vert="eaVert""#), "", "", [""; 2]));
    assert_eq!(direction(&s.doc), Some(TextDirection::EastAsianVertical));
    let id = s.run("drawing.describe", &json!({})).unwrap()["objects"][0]["id"].clone();
    s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": [{ "runs": [{ "text": "\u{4e00}" }] }], "verticalAlign": "center" } }))
        .unwrap();
    assert_eq!(direction(&s.doc), Some(TextDirection::EastAsianVertical));
    assert_eq!(direction(&saved(&s.doc)), Some(TextDirection::EastAsianVertical));
}

#[test]
fn two_line_border_is_saved() {
    let borders = r#"<w:tcBorders><w:top w:val="thinThickSmallGap" w:sz="18"/><w:bottom w:val="thickThinSmallGap" w:sz="18"/></w:tcBorders>"#;
    let table = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr>{borders}</w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
    );
    let doc = saved(&open(&table, "", "", [""; 2]));
    let borders = first_table(&doc).rows[0].cells[0].props.borders.clone().unwrap();
    assert_eq!((borders.top.unwrap().style, borders.bottom.unwrap().style), (BorderStyle::ThinThick, BorderStyle::ThickThin));
}

#[test]
fn label_opening_mark_brings_the_text_half_a_character_nearer() {
    let start = |list: u32, properties: &str| {
        let numbered = format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{list}"/></w:numPr>{properties}"#);
        let laid = lay(&open(&paragraph(&numbered, "\u{4e00}\u{4e00}"), "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        (para.label.as_ref().unwrap().x, para.lines[0].xs[0])
    };
    let (plain, compressed) = (start(1, ""), start(1, "<w:topLinePunct/>"));
    assert!(near(plain.0, compressed.0) && near(plain.1 - compressed.1, 8.0), "{plain:?} and {compressed:?}");
    let (plain, compressed) = (start(2, ""), start(2, "<w:topLinePunct/>"));
    assert!(near(plain.1, compressed.1), "{plain:?} and {compressed:?}");
}

#[test]
fn line_marks_at_the_start_include_quotes_of_the_east_asian_font() {
    let start = |hint: &str| {
        let quoted = paragraph("<w:topLinePunct/>", "“\u{4e00}\u{4e00}”").replace(r#" w:hint="eastAsia""#, hint);
        let laid = lay(&open(&quoted, "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        (para.lines[0].xs[0], para.clusters[0].adv)
    };
    let (east_asian, width) = start(r#" w:hint="eastAsia""#);
    assert!(near(east_asian, -width / 2.0), "{east_asian} and {width}");
    assert!(near(start("").0, 0.0), "a quote of the Latin font has no blank half: {:?}", start(""));
}

/// The first line of a paragraph of list `list`, aligned `align`.
fn numbered(list: u32, align: &str, settings: &str) -> std::sync::Arc<layout::ParaLayout> {
    let properties = format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{list}"/></w:numPr><w:jc w:val="{align}"/>"#);
    let laid = lay(&open(&paragraph(&properties, "\u{4e00}\u{4e00}"), "", settings, [""; 2]));
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    para.clone()
}

#[test]
fn aligned_number_goes_with_its_text() {
    let places = |align: &str| {
        let para = numbered(1, align, "");
        (para.label.as_ref().unwrap().x, para.lines[0].xs[0])
    };
    let (left, center, right) = (places("left"), places("center"), places("right"));
    assert!(center.1 > left.1 + 100.0 && right.1 > center.1 + 100.0, "{left:?}, {center:?}, {right:?}");
    for aligned in [center, right] {
        assert!(near(aligned.1 - aligned.0, left.1 - left.0), "{left:?} and {aligned:?}");
    }
}

#[test]
fn aligned_number_is_followed_by_its_fonts_space() {
    let space = |settings: &str| {
        let para = numbered(3, "left", settings);
        let label = para.label.as_ref().unwrap();
        let face = para.styles[label.style as usize].face;
        let own = face.advance(face.glyph_for(' ')) as f32 / face.upem as f32 * 16.0;
        (para.lines[0].xs[0] - label.x - label.width, own)
    };
    let (plain, own) = space("");
    assert!(near(plain, own), "{plain} and {own}");
    // Half an em with single-byte and double-byte widths balanced.
    assert!(near(space(BALANCED).0, 8.0), "{:?}", space(BALANCED));
}

#[test]
fn aligned_number_in_a_latin_font_is_followed_by_half_an_em_when_balanced() {
    let space = |settings: &str| {
        let para = numbered(4, "left", settings);
        let label = para.label.as_ref().unwrap();
        para.lines[0].xs[0] - label.x - label.width
    };
    // A space of the fixed-width font is 0.6 em.
    assert!((space("") - 9.6).abs() < 0.05, "{}", space(""));
    assert!(near(space(BALANCED), 8.0), "{}", space(BALANCED));
}

#[test]
fn row_height_of_an_exact_row_has_no_minimum() {
    let row = |height: u32| format!(r#"<w:tr><w:trPr><w:trHeight w:val="{height}" w:hRule="exact"/></w:trPr><w:tc><w:p/></w:tc></w:tr>"#);
    let table = format!("<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2000\"/></w:tblGrid>{}{}{}</w:tbl><w:p/>", row(23), row(96), row(600));
    let laid = lay(&open(&table, "", "", [""; 2]));
    let items = laid.pages[0].items.iter();
    let rows: Vec<f32> = items.filter_map(|item| if let Placed::Cell { rect, .. } = item { Some(rect.y) } else { None }).collect();
    assert!(near(rows[1] - rows[0], 1.15) && near(rows[2] - rows[1], 4.8), "{rows:?}");
}

/// The right end of a right-aligned paragraph's line, from its column's left edge.
fn right_end(laid: &DocLayout) -> f32 {
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let line = &para.lines[0];
    line.cl_right(line.c1 - 1).unwrap()
}

#[test]
fn whole_cells_end_the_lines_of_a_character_grid() {
    // The text is 451.3 pt wide: 26 whole cells of 16 pt and the grid's 1 pt.
    let end = |properties: &str, section: &str| {
        right_end(&lay(&open(&paragraph(&format!(r#"{properties}<w:jc w:val="right"/>"#), "\u{4e00}\u{4e00}"), section, "", [""; 2])))
    };
    assert!(near(end("", GRID), 442.0), "{}", end("", GRID));
    assert!(near(end(r#"<w:adjustRightInd w:val="0"/>"#, GRID), 451.3), "{}", end(r#"<w:adjustRightInd w:val="0"/>"#, GRID));
    assert!(near(end("", ""), 451.3), "{}", end("", ""));
    assert!(near(end("", r#"<w:docGrid w:type="lines" w:linePitch="592"/>"#), 451.3));
}

#[test]
fn whole_cells_do_not_narrow_a_table_cell() {
    let end = |properties: &str| {
        let text = paragraph(&format!(r#"{properties}<w:jc w:val="right"/>"#), "\u{4e00}\u{4e00}");
        let table = format!(r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{text}</w:tc></w:tr></w:tbl><w:p/>"#);
        right_end(&lay(&open(&table, GRID, "", [""; 2])))
    };
    assert!(near(end(""), end(r#"<w:adjustRightInd w:val="0"/>"#)), "{}", end(""));
}

#[test]
fn cell_margins_left_out_are_the_tables() {
    let margins = |table: &str, cell: &str| {
        let table = format!(
            r#"<w:tbl><w:tblPr>{table}</w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcMar>{cell}</w:tcMar></w:tcPr><w:p/></w:tc></w:tr></w:tbl><w:p/>"#
        );
        first_table(&open(&table, "", "", [""; 2])).rows[0].cells[0].props.insets.unwrap()
    };
    let right = r#"<w:right w:w="100" w:type="dxa"/>"#;
    assert_eq!(margins("", right), [0.0, 5.4, 0.0, 5.0]);
    let table = r#"<w:tblCellMar><w:top w:w="40" w:type="dxa"/><w:left w:w="200" w:type="dxa"/></w:tblCellMar>"#;
    assert_eq!(margins(table, right), [2.0, 10.0, 0.0, 5.0]);
    assert_eq!(margins(table, r#"<w:left w:w="0" w:type="dxa"/>"#)[1], 0.0);
}
