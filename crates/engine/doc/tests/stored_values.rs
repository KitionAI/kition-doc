//! The JSON every value a document stores takes (Kition platform rules M28 and M29, plan
//! `2026-12-05-office-shared-types` step 4): lower camel case members, a `kind` member naming the
//! shape of a value that has several, no `null` for a member that is not set, lengths in points,
//! ratios as fractions. Each test writes a representative value, compares it with the JSON
//! written here by hand, and reads that JSON back into the same value.

use std::fmt::Debug;

use kition_doc_doc::drawing::{DrawingKind, Fill, Geom, solid_line};
use kition_doc_doc::graphic::{Connection, GraphicItem, PathSeg, TextAlign, TextFrame, VerticalAlign};
use kition_doc_doc::numbering::{AbstractNum, Level, Num};
use kition_doc_doc::para::{Anchor, CodeField, Float, FloatAlign, InlineObject, NoteKind, WrapPolygon};
use kition_doc_doc::props::{Border, BorderStyle, Borders, Caps, CellProps, HeightRule, LineSpacing, RowProps, TableFloat, TableProps};
use kition_doc_doc::section::{DocumentGrid, HeaderSet, SectionProps};
use kition_doc_doc::styles::{Style, StyleKind, TableStyleParts};
use kition_doc_doc::{Align, CharProps, Comment, ParaProps, Rgb, Run, Settings};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// `value` is written as `expected` exactly, and `expected` reads back as `value`.
fn stored<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, expected: &str) {
    assert_eq!(serde_json::to_string(value).unwrap(), expected);
    let back: T = serde_json::from_str(expected).unwrap();
    assert_eq!(&back, value, "{expected} reads back");
}

/// As [`stored`], for values too long for one string: the written JSON is `expected`.
fn stored_value<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, expected: Value) {
    assert_eq!(serde_json::to_value(value).unwrap(), expected);
    let back: T = serde_json::from_value(expected).unwrap();
    assert_eq!(&back, value);
}

const FLOAT: &str = r#"{"wrap":"inline","horizontalFrom":"column","verticalFrom":"column","x":0.0,"y":0.0,"wrapDistance":{"left":0.0,"top":0.0,"right":0.0,"bottom":0.0},"effectExtent":{"left":0.0,"top":0.0,"right":0.0,"bottom":0.0}}"#;

#[test]
fn borders_leave_out_unset_sides_and_colours() {
    let borders = Borders {
        top: Some(Border { style: BorderStyle::Single, width: 0.5, color: None, space: 0.0, color_kept: None }),
        inside_v: Some(Border { style: BorderStyle::Double, width: 1.5, color: Some(Rgb(255, 0, 0).into()), space: 1.0, color_kept: None }),
        ..Default::default()
    };
    stored(
        &borders,
        r##"{"top":{"style":"single","width":0.5,"space":0.0},"insideV":{"style":"double","width":1.5,"color":{"rgb":"#FF0000"},"space":1.0}}"##,
    );
    stored(&Borders::default(), "{}");
}

/// The styles of two and three lines and of a raised or sunk edge are stored under their own names.
#[test]
fn a_border_of_several_lines_is_stored_by_its_name() {
    for (style, name) in [
        (BorderStyle::ThinThick, "thinThick"),
        (BorderStyle::ThickThin, "thickThin"),
        (BorderStyle::ThinThickThin, "thinThickThin"),
        (BorderStyle::ThinThickMediumGap, "thinThickMediumGap"),
        (BorderStyle::ThickThinMediumGap, "thickThinMediumGap"),
        (BorderStyle::ThinThickThinMediumGap, "thinThickThinMediumGap"),
        (BorderStyle::ThinThickLargeGap, "thinThickLargeGap"),
        (BorderStyle::ThickThinLargeGap, "thickThinLargeGap"),
        (BorderStyle::ThinThickThinLargeGap, "thinThickThinLargeGap"),
        (BorderStyle::Emboss, "emboss"),
        (BorderStyle::Engrave, "engrave"),
    ] {
        let border = Border { style, width: 3.0, color: None, space: 0.0, color_kept: None };
        stored(&border, &format!(r#"{{"style":"{name}","width":3.0,"space":0.0}}"#));
    }
}

#[test]
fn table_row_and_cell_properties_leave_out_what_is_unset_and_store_shares_as_fractions() {
    let table = TableProps { width_pct: Some(50.0), align: Some(Align::Center), ..Default::default() };
    stored(
        &table,
        r#"{"width":{"share":0.5},"align":"center","fixed":false,"headerRow":true,"totalRow":false,"bandedRows":true,"firstColumn":true,"lastColumn":false,"bandedColumns":false}"#,
    );
    let row = RowProps { height: Some(14.0), height_rule: HeightRule::AtLeast, ..Default::default() };
    stored(&row, r#"{"height":{"atLeast":14.0}}"#);
    stored(&RowProps::default(), "{}");
    let cell = CellProps { width_pct: Some(25.0), span: 2, ..Default::default() };
    stored(&cell, r#"{"width":{"share":0.25},"columnSpan":2,"vmerge":"none","verticalAlign":"top","textDirection":"horizontal"}"#);
    let float = TableFloat {
        h_rel: Anchor::Margin,
        v_rel: Anchor::Paragraph,
        x: 0.0,
        y: 6.0,
        h_align: Some(FloatAlign::Center),
        v_align: None,
        dist: [9.0, 0.0, 9.0, 0.0],
        overlap: true,
    };
    stored(
        &float,
        r#"{"horizontalFrom":"margin","verticalFrom":"paragraph","x":0.0,"y":6.0,"horizontalAlign":"center","wrapDistance":{"left":9.0,"top":0.0,"right":9.0,"bottom":0.0},"overlap":true}"#,
    );
}

#[test]
fn line_spacing_names_its_kind() {
    stored(&LineSpacing::Exactly(14.0), r#"{"points":14.0}"#);
    stored(&LineSpacing::Multiple(1.5), r#"1.5"#);
    stored(&LineSpacing::AtLeast(12.0), r#"{"atLeast":12.0}"#);
}

/// A paragraph's first-line indent is `indentFirstLine` (points; negative hangs), as the shared
/// paragraph properties name it, and reads back.
#[test]
fn a_first_line_indent_is_indent_first_line() {
    stored(&ParaProps { indent_first: Some(-18.0), ..Default::default() }, r#"{"indentFirstLine":-18.0}"#);
    stored(&ParaProps { indent_left: Some(36.0), indent_first: Some(24.0), ..Default::default() }, r#"{"indentLeft":36.0,"indentFirstLine":24.0}"#);
}

/// A picture's and a chart's alternative text is `altText`, and reads back.
#[test]
fn alternative_text_is_alt_text() {
    let picture = serde_json::to_value(InlineObject::Image {
        media: "image1.png".into(),
        w: 60.0,
        h: 40.0,
        alt: "A red box".into(),
        float: Float::default(),
        crop: Default::default(),
        adjust: Default::default(),
        geometry: kition_doc_doc::drawing::rect(),
        stroke: Default::default(),
        effects: Default::default(),
        ole: None,
        uid: 0,
    })
    .unwrap();
    assert_eq!(picture.get("altText"), Some(&json!("A red box")), "{picture}");
    assert_eq!(picture.get("alt"), None, "{picture}");
    let back: InlineObject = serde_json::from_value(picture.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), picture);
}

#[test]
fn character_scale_is_a_fraction_and_spacing_in_lines_is_lines() {
    stored(&CharProps { scale: Some(90.0), ..Default::default() }, r#"{"scale":0.9}"#);
    stored(&CharProps { scale: Some(150.0), bold: Some(true), ..Default::default() }, r#"{"bold":true,"scale":1.5}"#);
    let para =
        ParaProps { space_before_lines: Some(150), space_after_lines: Some(0), line_spacing: Some(LineSpacing::Multiple(1.5)), ..Default::default() };
    stored(&para, r#"{"spaceBeforeLines":1.5,"spaceAfterLines":0.0,"lineSpacing":1.5}"#);
}

#[test]
fn a_document_grid_is_in_points() {
    let grid = DocumentGrid { kind: Some("lines".into()), line_pitch: Some(312), char_space: None };
    stored(&grid, r#"{"kind":"lines","lineHeight":15.6}"#);
    let chars = DocumentGrid { kind: Some("linesAndChars".into()), line_pitch: Some(480), char_space: Some(2048) };
    stored(&chars, r#"{"kind":"linesAndCharacters","lineHeight":24.0,"characterSpacing":0.5}"#);
    stored(&DocumentGrid::default(), "{}");
}

#[test]
fn a_section_leaves_out_what_is_unset() {
    stored(&HeaderSet { default: Some(3), first: None, even: None }, r#"{"default":3}"#);
    let section = SectionProps { headers: HeaderSet { default: Some(1), first: None, even: None }, ..Default::default() };
    stored_value(
        &section,
        json!({
            "start": "nextPage", "pageSize": { "width": 612.0, "height": 792.0 }, "orientation": "portrait",
            "margins": { "left": 72.0, "top": 72.0, "right": 72.0, "bottom": 72.0 },
            "headerDistance": 36.0, "footerDistance": 36.0, "gutter": 0.0,
            "columns": { "count": 1, "space": 36.0, "separator": false, "widths": [] },
            "headers": { "default": 1 }, "footers": {},
            "pageNumberFormat": "decimal", "verticalAlign": "top"
        }),
    );
}

#[test]
fn shapes_name_their_kind_and_store_their_text_frame_and_connection_in_camel_case() {
    let mut shape = InlineObject::new_shape(DrawingKind::TextBox, Geom::preset("rect"), 100.0, 50.0);
    if let InlineObject::Shape { fill, stroke, story, connection, text: body, .. } = &mut shape {
        *fill = Fill::Solid(Rgb(255, 255, 0).into());
        *stroke = solid_line(Rgb(0, 0, 0).into(), 1.0);
        *story = Some(3);
        *connection = Some(Connection { start: Some((5, 2)), end: None });
        *body = Some(TextFrame {
            vertical_align: VerticalAlign::Center,
            insets: TextFrame::DEFAULT_INSETS,
            wrap: false,
            resize: true,
            direction: None,
            upright: false,
        });
    }
    stored(
        &shape,
        &format!(
            r##"{{"kind":"textBox","width":100.0,"height":50.0,"float":{FLOAT},"story":3,"geometry":{{"preset":"rect","adjust":{{}}}},"fill":{{"color":{{"rgb":"#FFFF00"}}}},"stroke":{{"color":{{"rgb":"#000000"}},"width":1.0}},"connection":{{"start":{{"id":"shape:5","site":2}}}},"text":{{"paragraphs":[],"verticalAlign":"center","wrap":false,"autofit":{{"kind":"resize"}}}}}}"##
        ),
    );
    stored(&Connection { start: None, end: Some((7, 0)) }, r#"{"end":{"id":"shape:7","site":0}}"#);
}

/// Text that stays level in a turned box says so, and a box whose text turns with it says nothing.
#[test]
fn text_that_stays_level_is_stored_upright() {
    stored(&TextFrame { upright: true, ..TextFrame::default() }, r#"{"paragraphs":[],"upright":true}"#);
    stored(&TextFrame::default(), r#"{"paragraphs":[]}"#);
}

#[test]
fn groups_fields_and_note_references_name_their_kind() {
    let group = InlineObject::Group { w: 200.0, h: 100.0, float: Float::default(), ch_w: 400.0, ch_h: 200.0, children: Vec::new(), uid: 7 };
    stored(
        &group,
        &format!(
            r#"{{"kind":"group","width":200.0,"height":100.0,"float":{FLOAT},"childWidth":400.0,"childHeight":200.0,"children":[],"uid":"shape:7"}}"#
        ),
    );
    let field = InlineObject::Field {
        instr: "PAGE".into(),
        result: "1".into(),
        locked: false,
        code_runs: vec![Run { len: 4, props: CharProps { bold: Some(true), ..Default::default() } }],
        code_fields: vec![CodeField { start: 0, len: 1, instr: "X".into() }],
    };
    stored(
        &field,
        r#"{"kind":"field","code":"PAGE","result":"1","locked":false,"codeRuns":[{"len":4,"props":{"bold":true}}],"codeFields":[{"start":0,"len":1,"code":"X"}]}"#,
    );
    stored(
        &InlineObject::NoteRef { kind: NoteKind::Endnote, id: 2, custom: String::new() },
        r#"{"kind":"noteRef","note":"endnote","id":2,"custom":""}"#,
    );
    stored(&InlineObject::BookmarkStart { name: "intro".into() }, r#"{"kind":"bookmarkStart","name":"intro"}"#);
}

#[test]
fn a_wrap_polygon_is_its_points() {
    let polygon = WrapPolygon::new(&[(0.0, 0.0), (1.0, 0.0), (0.5, 1.0)]).unwrap();
    stored(&polygon, "[[0.0,0.0],[1.0,0.0],[0.5,1.0]]");
    let float = Float { wrap_polygon: Some(polygon), ..Float::default() };
    let json = serde_json::to_value(float).unwrap();
    assert_eq!(json["wrapPolygon"], json!([[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]));
}

#[test]
fn graphic_items_and_path_segments_name_their_kind() {
    let shape = GraphicItem::shape([0.0, 0.0, 10.0, 5.0], "ellipse", Some(Rgb(1, 2, 3)), None, 0.75);
    stored(
        &shape,
        r##"{"kind":"shape","frame":{"x":0.0,"y":0.0,"width":10.0,"height":5.0},"geometry":{"preset":"ellipse","adjust":{}},"fill":{"color":{"rgb":"#010203"}}}"##,
    );
    let path = GraphicItem::path(
        vec![PathSeg::Move(0.0, 0.0), PathSeg::Line(10.0, 0.0), PathSeg::Cubic(1.0, 2.0, 3.0, 4.0, 5.0, 6.0), PathSeg::Close],
        None,
        Some(Rgb(0, 0, 0)),
        1.0,
    );
    stored(
        &path,
        r##"{"kind":"path","segments":[{"kind":"move","x":0.0,"y":0.0},{"kind":"line","x":10.0,"y":0.0},{"kind":"cubic","x1":1.0,"y1":2.0,"x2":3.0,"y2":4.0,"x":5.0,"y":6.0},{"kind":"close"}],"stroke":{"color":{"rgb":"#000000"},"width":1.0}}"##,
    );
    let text = GraphicItem::Text {
        rect: [0.0, 0.0, 50.0, 12.0],
        text: "A".into(),
        size: 10.0,
        color: Rgb(0, 0, 0),
        bold: false,
        align: TextAlign::Center,
        font: None,
        prompt: false,
        runs: Vec::new(),
    };
    stored(
        &text,
        r##"{"kind":"text","frame":{"x":0.0,"y":0.0,"width":50.0,"height":12.0},"text":"A","fontSize":10.0,"color":{"rgb":"#000000"},"bold":false,"align":"center"}"##,
    );
}

/// A line of a drawing whose parts are marked differently stores them as the shared runs.
#[test]
fn a_line_of_a_graphic_stores_the_parts_that_are_marked() {
    use kition_office_core::stored::{Run, RunProps};
    let text = GraphicItem::Text {
        rect: [0.0, 0.0, 50.0, 12.0],
        text: "A bold word".into(),
        size: 10.0,
        color: Rgb(0, 0, 0),
        bold: false,
        align: TextAlign::Center,
        font: None,
        prompt: false,
        runs: vec![
            Run::new("A "),
            Run::with("bold", RunProps { bold: Some(true), ..Default::default() }),
            Run::with(" word", RunProps { italic: Some(true), ..Default::default() }),
        ],
    };
    stored(
        &text,
        r##"{"kind":"text","frame":{"x":0.0,"y":0.0,"width":50.0,"height":12.0},"text":"A bold word","fontSize":10.0,"color":{"rgb":"#000000"},"bold":false,"align":"center","runs":[{"text":"A "},{"text":"bold","bold":true},{"text":" word","italic":true}]}"##,
    );
}

#[test]
fn lists_store_their_overrides_as_objects() {
    let num = Num { id: 1, abstract_id: 2, start_overrides: vec![(0, 3)], level_overrides: vec![(1, Level::default())] };
    stored(
        &num,
        r#"{"id":1,"definition":2,"startOverrides":[{"level":0,"start":3}],"levelOverrides":[{"level":1,"definition":{"start":1,"format":"decimal","text":"%1.","align":"left","indent":36.0,"hanging":18.0,"suffix":"tab","marks":{},"restart":true,"legalNumbering":false}}]}"#,
    );
    stored(&AbstractNum { id: 4, name: None, levels: Vec::new() }, r#"{"id":4,"levels":[]}"#);
}

#[test]
fn styles_leave_out_what_is_unset() {
    let style = Style { id: "Quote".into(), name: "Quote".into(), kind: StyleKind::Paragraph, based_on: Some("Normal".into()), ..Default::default() };
    stored(
        &style,
        r#"{"id":"Quote","name":"Quote","kind":"paragraph","basedOn":"Normal","paragraph":{},"marks":{},"gallery":false,"hidden":false,"builtIn":false}"#,
    );
    let parts = TableStyleParts { header_fill: Some(Rgb(0, 0, 255).into()), band_size: Some(2), ..Default::default() };
    stored(
        &parts,
        r##"{"headerFill":{"rgb":"#0000FF"},"headerMarks":{},"bandMarks":{},"bandSize":2,"firstColumnMarks":{},"totalMarks":{},"lastColumnMarks":{},"columnBandMarks":{}}"##,
    );
}

#[test]
fn settings_and_comments_leave_out_what_is_unset() {
    let settings = Settings { page_color: Some(Rgb(1, 2, 3).into()), ..Default::default() };
    let json = serde_json::to_value(&settings).unwrap();
    assert_eq!(json["pageColor"], json!({"rgb": "#010203"}));
    for unset in ["watermark", "protection", "math", "punctuationCompression", "themeFontLanguages", "fontCharsets"] {
        assert!(json.get(unset).is_none(), "{unset}: {json}");
    }
    assert_eq!(serde_json::from_value::<Settings>(json).unwrap(), settings);
    let comment = Comment { author: "Ann".into(), date: "2026-12-05T09:30:00Z".into(), part: 4, ..Default::default() };
    stored(&comment, r#"{"author":"Ann","initials":"","date":"2026-12-05T09:30:00Z","resolved":false,"part":4}"#);
}

/// A run coloured with a theme colour (accent 1 darker by the `.docx` shade BF), with the value
/// the file cached beside it that the theme does not give back.
#[test]
fn a_run_with_a_theme_colour_is_the_shared_colour() {
    use kition_doc_doc::color::{ColorKept, SchemeSlot, theme_color};
    let run = CharProps {
        bold: Some(true),
        color: Some(theme_color(SchemeSlot::Accent1, None, Some(0xBF))),
        color_kept: Some(ColorKept { val: "2F5496".into(), resolved: kition_kdm::color::Rgb(0x10, 0x48, 0x61) }),
        underline_color: Some(kition_doc_doc::Color::auto()),
        ..Default::default()
    };
    stored(
        &run,
        r##"{"bold":true,"underlineColor":{"auto":true},"color":{"theme":"accent1","mods":[{"kind":"luminanceMultiply","amount":0.74902}]},"colorKept":{"value":"2F5496","resolved":"#104861"}}"##,
    );
    let tinted = CharProps { color: Some(theme_color(SchemeSlot::Text2, Some(0x99), None)), ..Default::default() };
    stored(&tinted, r#"{"color":{"theme":"text2","mods":[{"kind":"luminanceMultiply","amount":0.6},{"kind":"luminanceOffset","amount":0.4}]}}"#);
}

/// A table cell with a border and theme shading.
#[test]
fn a_bordered_shaded_cell_stores_shared_colours() {
    use kition_doc_doc::color::{SchemeSlot, theme_color};
    let cell = CellProps {
        span: 1,
        shading: Some(theme_color(SchemeSlot::Accent4, Some(0x33), None)),
        borders: Some(Borders {
            bottom: Some(Border { style: BorderStyle::Single, width: 1.0, color: Some(Rgb(0xC0, 0, 0).into()), space: 0.0, color_kept: None }),
            ..Default::default()
        }),
        ..Default::default()
    };
    stored(
        &cell,
        r##"{"columnSpan":1,"vmerge":"none","fill":{"theme":"accent4","mods":[{"kind":"luminanceMultiply","amount":0.2},{"kind":"luminanceOffset","amount":0.8}]},"borders":{"bottom":{"style":"single","width":1.0,"color":{"rgb":"#C00000"},"space":0.0}},"verticalAlign":"top","textDirection":"horizontal"}"##,
    );
}

/// Capitals are the shared `caps` word (`none`, `small`, `all`); both toggles on is `all`, as Word
/// draws them, with the small capitals kept beside it (`capsKept`), and a toggle combination the
/// word does not give back is kept the same way. An edit of `caps` drops what was kept.
#[test]
fn capitals_are_the_shared_caps_word() {
    let caps = |all, small| CharProps { caps: Caps { all, small }, ..Default::default() };
    stored(&caps(None, None), "{}");
    stored(&caps(Some(true), None), r#"{"caps":"all"}"#);
    stored(&caps(None, Some(true)), r#"{"caps":"small"}"#);
    stored(&caps(Some(false), None), r#"{"caps":"none"}"#);
    stored(&caps(Some(true), Some(true)), r#"{"caps":"all","capsKept":{"caps":true,"smallCaps":true}}"#);
    stored(&caps(Some(false), Some(false)), r#"{"caps":"none","capsKept":{"caps":false,"smallCaps":false}}"#);
    stored(&caps(None, Some(false)), r#"{"caps":"none","capsKept":{"smallCaps":false}}"#);
    let edited: CharProps = serde_json::from_str(r#"{"caps":"small","capsKept":{"caps":true,"smallCaps":true}}"#).unwrap();
    assert_eq!(edited, caps(None, Some(true)));
}

/// Four sides are stored by name (`office.Sides`), never as an array whose order a reader must
/// know: a table's and a cell's insets, a floating table's distance from the text.
#[test]
fn four_sides_are_stored_by_name() {
    let table = TableProps { cell_insets: Some([1.0, 2.0, 3.0, 4.0]), ..Default::default() };
    let written = serde_json::to_value(&table).unwrap();
    assert_eq!(written["cellInsets"], serde_json::json!({"left": 2.0, "top": 1.0, "right": 4.0, "bottom": 3.0}));
    let back: TableProps = serde_json::from_value(written).unwrap();
    assert_eq!(back.cell_insets, Some([1.0, 2.0, 3.0, 4.0]));
    let cell = CellProps { insets: Some([1.0, 2.0, 3.0, 4.0]), ..Default::default() };
    assert_eq!(serde_json::to_value(&cell).unwrap()["insets"], serde_json::json!({"left": 2.0, "top": 1.0, "right": 4.0, "bottom": 3.0}));
    // The array is no stored form.
    assert!(serde_json::from_str::<TableProps>(r#"{"cellInsets": [1, 2, 3, 4]}"#).is_err());
    assert!(serde_json::from_str::<CellProps>(r#"{"insets": [1, 2, 3, 4]}"#).is_err());
}
