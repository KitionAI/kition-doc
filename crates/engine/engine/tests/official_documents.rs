//! Layout rules official documents depend on: characters on a character grid, exact lines, headers
//! off the document grid, rows that skip columns, and settings left out or turned off.
use std::io::Write;

use kition_doc_engine::{
    Session,
    doc::{
        Block, Document, Table,
        para::{Anchor, InlineObject},
        props::BorderStyle,
    },
    io,
    layout::{self, DocLayout, Placed},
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
    // List 1 numbers "（一）" and list 2 "(一)", with nothing between the number and the text.
    let list = |id: u32, text: &str| {
        format!(
            r#"<w:abstractNum w:abstractNumId="{id}"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="chineseCounting"/><w:suff w:val="nothing"/><w:lvlText w:val="{text}"/><w:pPr><w:ind w:left="0" w:firstLine="0"/></w:pPr><w:rPr><w:rFonts w:hint="eastAsia"/></w:rPr></w:lvl></w:abstractNum>"#
        )
    };
    let numbering = format!(
        r#"<w:numbering {NS}>{}{}<w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num></w:numbering>"#,
        list(1, "（%1）"),
        list(2, "(%1)")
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
    io::open_bytes("official.docx", &zip.finish().unwrap().into_inner()).unwrap()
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
    let plain = advances("汉字Ab", "", "");
    let gridded = advances("汉字Ab", GRID, "");
    for (k, (a, b)) in plain.iter().zip(&gridded).enumerate() {
        assert!(near(b - a, 1.0), "character {k}: {a} and {b}");
    }
}

#[test]
fn grid_widths_and_spacing_are_shared_by_width_when_balanced() {
    // A double-byte character takes the grid's 1 pt and its own -0.3 pt twice, a single-byte one
    // half the grid's; a space beside a double-byte character is half an em and both.
    let plain = advances("汉字Ab", "", "");
    let balanced = advances("汉字Ab", GRID, BALANCED);
    let gained: Vec<f32> = plain.iter().zip(&balanced).map(|(a, b)| b - a).collect();
    assert!(near(gained[0], 0.7) && near(gained[1], 0.7) && near(gained[2], 0.5) && near(gained[3], 0.5), "{gained:?}");
    let off_grid = advances("汉字Ab", "", BALANCED);
    assert!(near(off_grid[0] - plain[0], -0.3) && near(off_grid[2], plain[2]), "{off_grid:?} and {plain:?}");
    let space = advances("× 1", GRID, BALANCED)[1];
    assert!(near(space, 8.0 + 0.5 - 0.6), "{space}");
}

#[test]
fn grid_widths_of_snap_to_chars_stay_whole_cells() {
    let grid = r#"<w:docGrid w:type="snapToChars" w:linePitch="592" w:charSpace="4096"/>"#;
    let (plain, cells) = (advances("汉A", "", ""), advances("汉A", grid, ""));
    assert!(near(cells[0], 17.0) && near(cells[1], plain[1]), "{cells:?} and {plain:?}");
}

#[test]
fn exact_line_stands_on_four_fifths_of_its_height() {
    let line = |size: u32, twips: u32| {
        format!(
            r#"<w:p><w:pPr><w:spacing w:line="{twips}" w:lineRule="exact"/></w:pPr><w:r><w:rPr><w:sz w:val="{size}"/></w:rPr><w:t>汉字</w:t></w:r></w:p>"#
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
    let headers = [paragraph("", "页眉"), paragraph("", "页眉")].concat();
    let header = |section: &str| -> Vec<(f32, f32)> {
        let laid = lay(&open(&paragraph("", "正文"), section, "", [&headers, ""]));
        let items = laid.pages[0].header.iter();
        items
            .filter_map(|item| if let Placed::Lines { para, y, .. } = item { Some((*y, para.clusters.first().map_or(0.0, |c| c.adv))) } else { None })
            .collect()
    };
    assert_eq!(header(GRID), header(""));
}

#[test]
fn header_off_grid_even_pages_start_below_their_own() {
    let body = [paragraph("", "一"), paragraph("<w:pageBreakBefore/>", "二"), paragraph("<w:pageBreakBefore/>", "三")].concat();
    let tall = paragraph(r#"<w:spacing w:line="1200" w:lineRule="exact"/>"#, "页眉").repeat(2);
    let laid = lay(&open(&body, "", "<w:evenAndOddHeaders/>", ["", &tall]));
    let first: Vec<f32> = (0..3).map(|page| tops(&laid, page)[0].0).collect();
    assert!(near(first[0], first[2]) && first[1] > 36.0 + 120.0, "{first:?}");
}

#[test]
fn line_units_count_grid_rows_off_the_grid_too() {
    let gap = |after: &str| {
        let first = paragraph(&format!(r#"<w:snapToGrid w:val="0"/><w:spacing {after} w:line="900" w:lineRule="exact"/>"#), "一");
        let laid = lay(&open(&[first, paragraph("", "二")].concat(), GRID, "", [""; 2]));
        let lines = tops(&laid, 0);
        lines[1].0 - lines[0].0
    };
    assert!(near(gap(r#"w:after="0" w:afterLines="50""#) - gap(r#"w:after="0""#), 14.8), "{}", gap(r#"w:afterLines="50""#));
}

#[test]
fn line_marks_opening_one_gives_up_its_left_half_at_the_start() {
    let start = |properties: &str| {
        let laid = lay(&open(&paragraph(properties, "（甲）乙"), "", "", [""; 2]));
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
    assert!(open(&paragraph("", "一"), r#"<w:lnNumType w:countBy="0"/>"#, "", [""; 2]).last_section.line_numbers.is_none());
    assert!(open(&paragraph("", "一"), r#"<w:lnNumType w:countBy="1"/>"#, "", [""; 2]).last_section.line_numbers.is_some());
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
        r#"<w:p><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="margin"><wp:align>outside</wp:align></wp:positionV><wp:extent cx="1828800" cy="1828800"/><wp:wrapNone/><wp:docPr id="1" name="Number"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="1828800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>一二三</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr {body} wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:spAutoFit/></wps:bodyPr></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#
    )
}

/// The top, width and height of a header's text box on each of two pages.
fn boxes(body: &str) -> Vec<(f32, f32, f32)> {
    let shape = text_box(body);
    let laid = lay(&open(&[paragraph("", "一"), paragraph("<w:pageBreakBefore/>", "二")].concat(), "", "", [&shape, ""]));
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

#[test]
fn blank_line_is_as_tall_as_its_paragraph_mark() {
    let height = |mark: u32, size: u32, content: &str| {
        let run = format!(r#"<w:r><w:rPr><w:rFonts w:hint="eastAsia"/><w:sz w:val="{size}"/></w:rPr>{content}</w:r>"#);
        let first = format!(r#"<w:p><w:pPr><w:rPr><w:sz w:val="{mark}"/></w:rPr></w:pPr>{run}</w:p>"#);
        let laid = lay(&open(&[first, paragraph("", "二")].concat(), "", "", [""; 2]));
        let lines = tops(&laid, 0);
        lines[1].0 - lines[0].0
    };
    for (mark, size) in [(64, 18), (18, 64)] {
        let empty = height(mark, size, "");
        for content in ["<w:tab/>", r#"<w:t xml:space="preserve"> </w:t>"#, "<w:t>\u{3000}</w:t>", "<w:tab/><w:tab/>"] {
            assert!(near(height(mark, size, content), empty), "{content}: {} and {empty}", height(mark, size, content));
        }
    }
    assert!(!near(height(18, 64, "<w:t>字</w:t>"), height(18, 64, "")));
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
    s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": [{ "runs": [{ "text": "四" }] }], "verticalAlign": "center" } })).unwrap();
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
        let laid = lay(&open(&paragraph(&numbered, "汉字"), "", "", [""; 2]));
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
        (para.label.as_ref().unwrap().x, para.lines[0].xs[0])
    };
    let (plain, compressed) = (start(1, ""), start(1, "<w:topLinePunct/>"));
    assert!(near(plain.0, compressed.0) && near(plain.1 - compressed.1, 8.0), "{plain:?} and {compressed:?}");
    let (plain, compressed) = (start(2, ""), start(2, "<w:topLinePunct/>"));
    assert!(near(plain.1, compressed.1), "{plain:?} and {compressed:?}");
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
        right_end(&lay(&open(&paragraph(&format!(r#"{properties}<w:jc w:val="right"/>"#), "汉字"), section, "", [""; 2])))
    };
    assert!(near(end("", GRID), 442.0), "{}", end("", GRID));
    assert!(near(end(r#"<w:adjustRightInd w:val="0"/>"#, GRID), 451.3), "{}", end(r#"<w:adjustRightInd w:val="0"/>"#, GRID));
    assert!(near(end("", ""), 451.3), "{}", end("", ""));
    assert!(near(end("", r#"<w:docGrid w:type="lines" w:linePitch="592"/>"#), 451.3));
}

#[test]
fn whole_cells_do_not_narrow_a_table_cell() {
    let end = |properties: &str| {
        let text = paragraph(&format!(r#"{properties}<w:jc w:val="right"/>"#), "汉字");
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
