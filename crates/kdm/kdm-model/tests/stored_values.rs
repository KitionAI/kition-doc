//! The whole `content.json` of a document using every feature follows the value rules (Kition
//! platform rule M28, plan `2026-12-05-office-shared-types` step 4): every member name is lower
//! camel case and no value holds `null`, apart from the members listed in [`NOT_YET`], which the
//! next step replaces with the shared `kition-office-core` types (this list shrinks with it).

mod common;

use std::sync::Arc;

use common::{SharedBlobs, append_object, body_para, new_replica, para, rich};
use kition_doc_doc::effects::{Shadow, ShapeEffects};
use kition_doc_doc::graphic::{Connection, Graphic, GraphicItem, GraphicKind, PathSeg, TextAlign, TextAnchor, TextFrame};
use kition_doc_doc::numbering::Level;
use kition_doc_doc::para::{Anchor, CodeField, Float, GroupChild, NoteKind, RelSize, ShapeKind, Wrap, WrapPolygon};
use kition_doc_doc::props::{Border, Borders, EastAsianLayout, FitText, Highlight, LineSpacing, TabAlign, TabLeader, TabStop, TableFloat, Underline};
use kition_doc_doc::section::{Columns, DocumentGrid, LineNumbering};
use kition_doc_doc::{Block, CharProps, Document, InlineObject, PartKind, Rgb, Run, StoryRef, TextColor, Watermark};
use serde_json::Value;

/// What the next step (the shared `kition-office-core` types) replaces, so restyling it now is
/// wasted work: `(what, member)`, a snake_case `key` or a member that may hold `null`.
const NOT_YET: &[(&str, &str)] = &[
    // A text colour (`TextColor`) is `"Auto"` or `{"Rgb": [r, g, b]}`.
    ("key", "Rgb"),
    // A shape's outline width (`InlineObject::Shape`'s `stroke_width`).
    ("key", "stroke_width"),
    // A shape's fill and outline colours, `null` while it has none (a group's members keep them in
    // the group's `value`).
    ("null", "fill"),
    ("null", "stroke"),
];

/// Members whose whole value the next step replaces (the equation structure and options, types of
/// `kition-office-core` that this kit does not define).
const NOT_YET_VALUES: &[&str] = &["math"];

/// Maps whose keys are data (style ids, list UUIDs, package part names, custom property names,
/// font names), not member names.
const DATA_KEYS: &[&str] =
    &["Document.styles", "Document.lists", "Document.passthrough", "Document.properties.custom", "Document.settings.fontCharsets"];

fn shape(kind: ShapeKind, uid: u32) -> InlineObject {
    InlineObject::Shape {
        kind,
        w: 80.0,
        h: 40.0,
        fill: Some(Rgb(0xFF, 0xFF, 0)),
        stroke: Some(Rgb(0, 0, 0)),
        stroke_width: 1.0,
        float: Float::default(),
        story: None,
        freeform: None,
        effects: ShapeEffects::default(),
        geom: None,
        uid,
        vml: None,
        gradient: None,
        connection: None,
        warp: None,
        body: None,
        dash: None,
    }
}

/// [`rich`] and every other feature whose value is stored.
fn everything() -> Document {
    let mut d = rich();

    {
        let p = body_para(&mut d, 0);
        p.props.space_before_lines = Some(50);
        p.props.space_after_lines = Some(0);
        p.props.line_spacing = Some(LineSpacing::Exactly(14.0));
        p.props.borders = Some(Borders { top: Some(Border::single(0.5)), inside_v: Some(Border::single(0.25)), ..Default::default() });
        p.props.tabs = Some(vec![TabStop { pos: 72.0, align: TabAlign::Decimal, leader: TabLeader::Dot }]);
        p.props.shading = Some(Rgb(1, 2, 3));
        p.format(0, 4, &|c| {
            c.scale = Some(80.0);
            c.fit_text = Some(FitText { width: 40.0, id: Some(1) });
            c.east_asian_layout = Some(EastAsianLayout { combine: Some(true), ..Default::default() });
            c.border = Some(Border::single(1.0));
            c.underline = Some(Underline::Double);
            c.highlight = Some(Highlight::Yellow);
            c.color = Some(TextColor::Rgb(Rgb(9, 9, 9)));
            c.lang = Some("en-US".into());
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }

    if let Block::Table(t) = Arc::make_mut(&mut d.body[3]) {
        t.props.width_pct = Some(100.0);
        t.props.borders = Some(Borders::all(Border::single(0.5)));
        t.props.float = Some(TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Paragraph, y: 6.0, ..Default::default() });
        t.props.caption = Some("Figures".into());
        let row = &mut t.rows[0];
        row.props.height = Some(20.0);
        row.props.header = true;
        let cell = &mut row.cells[0].props;
        cell.width_pct = Some(30.0);
        cell.shading = Some(Rgb(0xEE, 0xEE, 0xEE));
        cell.margins = Some([1.0, 2.0, 1.0, 2.0]);
        cell.borders = Some(Borders { bottom: Some(Border::single(2.0)), ..Default::default() });
    }

    d.last_section.grid = Some(DocumentGrid { kind: Some("linesAndChars".into()), line_pitch: Some(312), char_space: Some(-12) });
    d.last_section.line_numbers = Some(LineNumbering::default());
    d.last_section.page_borders = Some(Borders::box_(Border::single(1.0)));
    d.last_section.columns = Columns { count: 2, space: 18.0, separator: true, widths: vec![(200.0, 18.0), (250.0, 0.0)] };
    d.last_section.page_num_start = Some(3);
    d.settings.watermark = Some(Watermark::default());
    d.settings.page_color = Some(Rgb(0xFA, 0xFA, 0xF0));
    d.settings.protection = Some("readOnly".into());
    if let Some(num) = d.numbering.nums.last_mut() {
        num.start_overrides.push((0, 5));
        num.level_overrides.push((2, Level::default()));
    }

    // Drawings: a floating shape with a wrap polygon, a text frame and a shadow; a connector; a
    // group; a diagram.
    let story = d.add_part(PartKind::TextBox, vec![para("Boxed")]);
    let mut boxed = shape(ShapeKind::TextBox, 11);
    if let InlineObject::Shape { float, story: s, body, effects, .. } = &mut boxed {
        *float = Float {
            wrap: Wrap::Tight,
            wrap_polygon: WrapPolygon::new(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            rel_width: Some(RelSize { from: Anchor::Page, share: 0.5 }),
            rot: 30.0,
            flip_h: true,
            z: Some(5),
            ..Float::default()
        };
        *s = Some(story);
        *body = Some(TextFrame { anchor: TextAnchor::Middle, insets: TextFrame::DEFAULT_INSETS, fit: false, no_wrap: true, fit_height: true });
        effects.shadow = Some(Shadow::default());
    }
    append_object(&mut d, StoryRef::Body, 1, boxed);
    append_object(&mut d, StoryRef::Body, 1, shape(ShapeKind::Ellipse, 12));
    let mut connector = shape(ShapeKind::Line, 13);
    if let InlineObject::Shape { connection, .. } = &mut connector {
        *connection = Some(Connection { start: Some((11, 1)), end: Some((12, 3)) });
    }
    append_object(&mut d, StoryRef::Body, 1, connector);
    let mut member = shape(ShapeKind::Rectangle, 0);
    if let InlineObject::Shape { fill, stroke, .. } = &mut member {
        (*fill, *stroke) = (None, None);
    }
    let group = InlineObject::Group {
        w: 160.0,
        h: 80.0,
        float: Float::default(),
        ch_w: 320.0,
        ch_h: 160.0,
        children: vec![GroupChild { x: 0.0, y: 0.0, obj: member }, GroupChild { x: 160.0, y: 0.0, obj: shape(ShapeKind::Star, 0) }],
        uid: 14,
    };
    append_object(&mut d, StoryRef::Body, 2, group);
    let picture = d.add_media(common::PNG.to_vec(), "png");
    let diagram = Graphic {
        kind: GraphicKind::Diagram,
        items: vec![
            GraphicItem::Shape {
                rect: [0.0, 0.0, 40.0, 20.0],
                kind: ShapeKind::RoundedRectangle,
                fill: Some(Rgb(0x44, 0x72, 0xC4)),
                stroke: None,
                stroke_width: 0.0,
            },
            GraphicItem::Path {
                segs: vec![PathSeg::Move(0.0, 0.0), PathSeg::Line(10.0, 0.0), PathSeg::Cubic(1.0, 2.0, 3.0, 4.0, 5.0, 6.0), PathSeg::Close],
                fill: None,
                stroke: Some(Rgb(0, 0, 0)),
                stroke_width: 1.0,
            },
            GraphicItem::Text {
                rect: [0.0, 0.0, 40.0, 20.0],
                text: "Step".into(),
                size: 10.0,
                color: Rgb(0xFF, 0xFF, 0xFF),
                bold: true,
                align: TextAlign::Center,
                font: None,
                prompt: false,
            },
            GraphicItem::Image { rect: [50.0, 0.0, 20.0, 20.0], media: picture },
        ],
        w: 100.0,
        h: 60.0,
        ..Default::default()
    };
    append_object(
        &mut d,
        StoryRef::Body,
        2,
        InlineObject::Graphic { w: 100.0, h: 60.0, alt: "diagram".into(), float: Float::default(), graphic: Arc::new(diagram) },
    );

    // Fields, an equation, bookmarks, an endnote and markup kept as it was.
    let field = InlineObject::Field {
        instr: "PAGE".into(),
        result: "1".into(),
        locked: false,
        code_runs: vec![Run { len: 4, props: CharProps { bold: Some(true), ..Default::default() } }],
        code_fields: vec![CodeField { start: 0, len: 1, instr: "X".into() }],
    };
    append_object(&mut d, StoryRef::Body, 6, field);
    append_object(&mut d, StoryRef::Body, 6, InlineObject::Equation { linear: "x^2".into(), display: false, math: Default::default(), uid: 0 });
    append_object(&mut d, StoryRef::Body, 6, InlineObject::BookmarkStart { name: "end".into() });
    append_object(&mut d, StoryRef::Body, 6, InlineObject::BookmarkEnd { name: "end".into() });
    let note = d.add_part(PartKind::Endnote, vec![para("An endnote")]);
    append_object(&mut d, StoryRef::Body, 6, InlineObject::NoteRef { kind: NoteKind::Endnote, id: note, custom: String::new() });
    append_object(&mut d, StoryRef::Body, 6, InlineObject::Opaque { format: "docx".into(), xml: "<w:sym/>".into(), text: String::new() });
    d
}

fn camel(key: &str) -> bool {
    key.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && key.chars().all(|c| c.is_ascii_alphanumeric())
}

fn scan(path: &str, value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Null => {
            let member = path.rsplit('.').next().unwrap_or(path);
            if !NOT_YET.contains(&("null", member)) {
                found.push(format!("null at {path}"));
            }
        }
        Value::Array(items) => {
            for item in items {
                scan(&format!("{path}[]"), item, found);
            }
        }
        Value::Object(map) => {
            for (key, child) in map {
                if NOT_YET_VALUES.contains(&key.as_str()) {
                    continue;
                }
                if !DATA_KEYS.contains(&path) && !camel(key) && !NOT_YET.contains(&("key", key.as_str())) {
                    found.push(format!("snake_case or capitalised key `{key}` at {path}"));
                }
                scan(&format!("{path}.{key}"), child, found);
            }
        }
        _ => {}
    }
}

#[test]
fn the_whole_content_has_camel_case_members_and_no_null() {
    let doc = everything();
    let blobs = SharedBlobs::default();
    let (replica, _) = new_replica(&doc, &blobs);
    let content = replica.content_snapshot().unwrap_or_else(|e| panic!("content: {e}"));
    let content: Value = serde_json::from_slice(&content).unwrap_or_else(|e| panic!("content.json: {e}"));
    let objects = content.get("objects").and_then(Value::as_object).unwrap_or_else(|| panic!("objects: {content}"));
    let mut found = Vec::new();
    let mut types = std::collections::BTreeSet::new();
    for object in objects.values() {
        let ty = object.get("$type").and_then(Value::as_str).unwrap_or("?");
        types.insert(ty.to_owned());
        for (field, value) in object.as_object().into_iter().flatten().filter(|(k, _)| k.as_str() != "$type") {
            scan(&format!("{ty}.{field}"), value, &mut found);
        }
    }
    // The document reached every kind of object the schema has (a chart description aside).
    for ty in ["Document", "Block", "Inline", "Table", "Col", "Row", "Cell", "Part", "CommentThread", "Comment", "Revision", "Media"] {
        assert!(types.contains(ty), "no {ty} object: {types:?}");
    }
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "content.json departs from the value rules:\n{}", found.join("\n"));
}

#[test]
fn units_and_kinds_are_stored_as_the_rules_say() {
    let doc = everything();
    let blobs = SharedBlobs::default();
    let (replica, ids) = new_replica(&doc, &blobs);
    let para = replica.get(&ids.body[0].object, "para").unwrap_or_else(|e| panic!("para: {e}"));
    // Lines, not hundredths of a line.
    assert_eq!(para["props"]["spaceBeforeLines"].as_f64(), Some(0.5), "{para}");
    assert_eq!(para["props"]["lineSpacing"]["kind"], "exactly", "{para}");
    assert_eq!(para["props"]["lineSpacing"]["value"].as_f64(), Some(14.0), "{para}");
    // A fraction, not a percentage.
    let runs = replica.text_delta(&ids.body[0].object, "text").unwrap_or_else(|e| panic!("text: {e}"));
    assert_eq!(runs[0].attributes.get("scale").and_then(Value::as_f64), Some(0.8), "{runs:?}");
    // Points, not twentieths of a point.
    let section = replica.get(&kdm_model_root(), "lastSection").unwrap_or_else(|e| panic!("lastSection: {e}"));
    assert_eq!(section["grid"]["linePitch"].as_f64(), Some(15.6), "{section}");
    assert_eq!(section["grid"]["charSpace"].as_f64(), Some(-12.0 / 4096.0), "{section}");
    let widths = &section["columns"]["widths"];
    assert_eq!((widths[0]["width"].as_f64(), widths[0]["spaceAfter"].as_f64()), (Some(200.0), Some(18.0)), "{section}");
    assert_eq!((widths[1]["width"].as_f64(), widths[1].get("spaceAfter")), (Some(250.0), None), "{section}");
    // A kept package part is its asset reference (M30).
    let kept = replica.get(&kdm_model_root(), "passthrough").unwrap_or_else(|e| panic!("passthrough: {e}"));
    let part = &kept["word/embeddings/x.bin"];
    assert!(part["asset"].as_str().is_some_and(|a| a.starts_with("kition-asset:")) && part["mime"].is_string(), "{kept}");
    let kinds: Vec<String> = replica
        .objects_of_type("Part")
        .into_iter()
        .filter_map(|o| replica.get(&o, "kind").ok().and_then(|v| v.as_str().map(str::to_owned)))
        .collect();
    assert!(kinds.iter().any(|k| k == "textBox"), "{kinds:?}");
}

fn kdm_model_root() -> kition_kit::kdm::ObjectId {
    kition_kit::kdm::ObjectId::from_string("document")
}
