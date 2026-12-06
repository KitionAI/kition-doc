//! The whole `content.json` of a document using every feature follows the value rules (Kition
//! platform rule M28, plan `2026-12-05-office-shared-types` step 4): every member name is lower
//! camel case and no value holds `null`. Drawing objects store the shared `kition-office-core`
//! types, written here by hand as the replica holds them.

mod common;

use std::sync::Arc;

use common::{SharedBlobs, append_object, body_para, new_replica, para, rich};
use kition_doc_doc::drawing::{DrawingKind, Effects, Fill, Geom, Gradient, GradientStop, InkTool, Line, solid_line};
use kition_doc_doc::graphic::{Connection, Graphic, GraphicItem, GraphicKind, PathSeg, TextAlign, TextAnchor, TextFrame};
use kition_doc_doc::numbering::Level;
use kition_doc_doc::para::{Anchor, CodeField, Float, GroupChild, NoteKind, RelSize, Wrap, WrapPolygon};
use kition_doc_doc::props::{Border, Borders, EastAsianLayout, FitText, Highlight, LineSpacing, TabAlign, TabLeader, TabStop, TableFloat, Underline};
use kition_doc_doc::section::{Columns, DocumentGrid, LineNumbering};
use kition_doc_doc::{Block, CharProps, Document, InlineObject, PartKind, Rgb, Run, StoryRef, Watermark};
use serde_json::Value;

/// Members kept as they are for now, `(what, member)`: none.
const NOT_YET: &[(&str, &str)] = &[];

/// Members whose whole value is left out of the scan: an equation's structure (`office.Math`), a
/// shared type whose nodes are tagged by `t` and whose members are its own (KitDrawing section 10
/// names this departure), scanned by `kition-office-core`'s own tests.
const NOT_YET_VALUES: &[&str] = &["math"];

/// Maps whose keys are data (style ids, list UUIDs, package part names, custom property names,
/// font names), not member names.
const DATA_KEYS: &[&str] =
    &["Document.styles", "Document.lists", "Document.passthrough", "Document.properties.custom", "Document.settings.fontCharsets"];

fn shape(kind: DrawingKind, preset: &str, uid: u32) -> InlineObject {
    let mut o = InlineObject::new_shape(kind, Geom::preset(preset), 80.0, 40.0);
    if let InlineObject::Shape { fill, stroke, uid: u, .. } = &mut o {
        *fill = Fill::Solid(Rgb(0xFF, 0xFF, 0).into());
        *stroke = solid_line(Rgb(0, 0, 0).into(), 1.0);
        *u = uid;
    }
    o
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
        p.props.shading = Some(Rgb(1, 2, 3).into());
        p.format(0, 4, &|c| {
            c.scale = Some(80.0);
            c.fit_text = Some(FitText { width: 40.0, id: Some(1) });
            c.east_asian_layout = Some(EastAsianLayout { combine: Some(true), ..Default::default() });
            c.border = Some(Border::single(1.0));
            c.underline = Some(Underline::Double);
            c.highlight = Some(Highlight::Yellow);
            c.vert_align = Some(kition_doc_doc::props::VertAlign::Superscript);
            c.strike = kition_doc_doc::props::Strike { single: Some(true), double: Some(false) };
            c.link = Some("#intro".into());
            c.color = Some(kition_doc_doc::color::theme_color(kition_doc_doc::color::SchemeSlot::Accent1, Some(0x99), None));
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
        cell.shading = Some(Rgb(0xEE, 0xEE, 0xEE).into());
        cell.margins = Some([1.0, 2.0, 1.0, 2.0]);
        cell.borders = Some(Borders { bottom: Some(Border::single(2.0)), ..Default::default() });
    }

    d.last_section.grid = Some(DocumentGrid { kind: Some("linesAndChars".into()), line_pitch: Some(312), char_space: Some(-12) });
    d.last_section.line_numbers = Some(LineNumbering::default());
    d.last_section.page_borders = Some(Borders::box_(Border::single(1.0)));
    d.last_section.columns = Columns { count: 2, space: 18.0, separator: true, widths: vec![(200.0, 18.0), (250.0, 0.0)] };
    d.last_section.page_num_start = Some(3);
    d.settings.watermark = Some(Watermark::default());
    d.settings.page_color = Some(Rgb(0xFA, 0xFA, 0xF0).into());
    d.settings.protection = Some("readOnly".into());
    if let Some(num) = d.numbering.nums.last_mut() {
        num.start_overrides.push((0, 5));
        num.level_overrides.push((2, Level::default()));
    }

    // Drawings: a floating shape with a wrap polygon, a text frame and a shadow; a connector; a
    // group; a diagram.
    let story = d.add_part(PartKind::TextBox, vec![para("Boxed")]);
    let mut boxed = shape(DrawingKind::TextBox, "rect", 11);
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
        *body = Some(TextFrame { anchor: TextAnchor::Middle, insets: TextFrame::DEFAULT_INSETS, wrap: false, resize: true });
        effects.shadow = Some(kition_doc_doc::effects::default_shadow());
    }
    append_object(&mut d, StoryRef::Body, 1, boxed);
    append_object(&mut d, StoryRef::Body, 1, shape(DrawingKind::Shape, "ellipse", 12));
    let mut connector = shape(DrawingKind::Shape, "line", 13);
    if let InlineObject::Shape { connection, .. } = &mut connector {
        *connection = Some(Connection { start: Some((11, 1)), end: Some((12, 3)) });
    }
    append_object(&mut d, StoryRef::Body, 1, connector);
    let mut member = shape(DrawingKind::Shape, "rect", 0);
    if let InlineObject::Shape { fill, stroke, .. } = &mut member {
        (*fill, *stroke) = (Fill::None, Line::none());
    }
    let group = InlineObject::Group {
        w: 160.0,
        h: 80.0,
        float: Float::default(),
        ch_w: 320.0,
        ch_h: 160.0,
        children: vec![GroupChild { x: 0.0, y: 0.0, obj: member }, GroupChild { x: 160.0, y: 0.0, obj: shape(DrawingKind::Shape, "star5", 0) }],
        uid: 14,
    };
    append_object(&mut d, StoryRef::Body, 2, group);
    let picture = d.add_media(common::PNG.to_vec(), "png");
    let diagram = Graphic {
        kind: GraphicKind::Diagram,
        items: vec![
            GraphicItem::shape([0.0, 0.0, 40.0, 20.0], "roundRect", Some(Rgb(0x44, 0x72, 0xC4)), None, 0.0),
            GraphicItem::path(
                vec![PathSeg::Move(0.0, 0.0), PathSeg::Line(10.0, 0.0), PathSeg::Cubic(1.0, 2.0, 3.0, 4.0, 5.0, 6.0), PathSeg::Close],
                None,
                Some(Rgb(0, 0, 0)),
                1.0,
            ),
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

    // The drawing objects whose stored JSON is written out by hand below.
    for o in drawings(&mut d) {
        append_object(&mut d, StoryRef::Body, 2, o);
    }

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

/// A chart (25): the shared stored chart, with a series' paint and pen, its own kind (a stacked
/// line, stacked to 100%), two sets of error bars, the axes in full, the bar gaps and the part as
/// made.
fn chart() -> InlineObject {
    use kition_office_core::chart::{ChartKind, LegendPos};
    use kition_office_core::stored::{Axis, AxisKind, AxisPos, BarType, Chart, ChartKept, ErrorBars, Series};
    let series = Series {
        fill: Some(Fill::Solid(kition_doc_doc::Color::theme(kition_doc_doc::color::SchemeSlot::Accent1))),
        line: Line { width: Some(1.5), ..Line::default() },
        kind: Some(ChartKind::StackedLine),
        error_bars: Some(ErrorBars { kind: "fixedVal".into(), value: Some(0.5), ..ErrorBars::default() }),
        more_error_bars: vec![ErrorBars { kind: "percentage".into(), value: Some(5.0), bar_type: BarType::Plus, ..ErrorBars::default() }],
        index: Some(0),
        axes: vec![1, 2],
        ..Series::inline("North", vec![Some(1.0), Some(2.5)])
    };
    let chart = Chart {
        kind: ChartKind::Column,
        title: Some("Sales".into()),
        categories: vec!["Q1".into(), "Q2".into()],
        series: vec![series],
        legend: Some(LegendPos::Bottom),
        data_labels: true,
        gridlines: true,
        percent_stacked: true,
        gap_width: Some(1.5),
        overlap: Some(-0.1),
        axes: vec![
            Axis { id: 1, kind: AxisKind::Category, position: AxisPos::Bottom, cross_axis: 2, ..Axis::default() },
            Axis {
                id: 2,
                kind: AxisKind::Value,
                position: AxisPos::Left,
                max: Some(10.0),
                major_gridlines: Some(Line::default()),
                cross_axis: 1,
                ..Axis::default()
            },
        ],
        kept: ChartKept { xml: Some("<c:chartSpace/>".into()), rels: Vec::new() },
        ..Chart::default()
    };
    let graphic = Graphic { kind: GraphicKind::Chart, w: 300.0, h: 200.0, uid: 25, chart: Some(Box::new(chart)), ..Default::default() };
    InlineObject::Graphic { w: 300.0, h: 200.0, alt: String::new(), float: Float::default(), graphic: Arc::new(graphic) }
}

/// A shape with a gradient and a shadow (21), a turned text box (22), a cropped picture with an
/// outline (23), an ink stroke (24) and a chart (25).
fn drawings(d: &mut Document) -> Vec<InlineObject> {
    let mut gradient = shape(DrawingKind::Shape, "ellipse", 21);
    if let InlineObject::Shape { w, h, fill, stroke, effects, .. } = &mut gradient {
        (*w, *h) = (120.0, 60.0);
        let stops = vec![
            GradientStop { pos: 0.0, color: Rgb(0xFF, 0xFF, 0xFF).into() },
            GradientStop { pos: 1.0, color: kition_doc_doc::Color::theme(kition_doc_doc::color::SchemeSlot::Accent1) },
        ];
        *fill = Fill::Gradient(Gradient::linear(stops, 90.0));
        *stroke = solid_line(Rgb(0x1F, 0x4E, 0x79).into(), 1.5);
        *effects = Effects { shadow: Some(kition_doc_doc::effects::default_shadow()), ..Default::default() };
    }
    let story = d.add_part(PartKind::TextBox, vec![para("Turned")]);
    let mut text_box = shape(DrawingKind::TextBox, "rect", 22);
    if let InlineObject::Shape { fill, stroke, float, story: s, .. } = &mut text_box {
        *fill = Fill::Solid(Rgb(0xFF, 0xFF, 0xFF).into());
        *stroke = solid_line(Rgb(0, 0, 0).into(), 0.75);
        *float = Float { rot: 30.0, flip_h: true, ..Float::default() };
        *s = Some(story);
    }
    let media = d.add_media(common::PNG.to_vec(), "png");
    let mut picture = InlineObject::new_image(&media, 60.0, 40.0);
    if let InlineObject::Image { crop, stroke, alt, uid, .. } = &mut picture {
        *crop = [0.1, 0.0, 0.25, 0.05];
        *stroke = solid_line(Rgb(0xFF, 0, 0).into(), 2.0);
        *alt = "chart".into();
        *uid = 23;
    }
    let mut ink = InlineObject::new_shape(DrawingKind::Ink, Geom::preset("rect"), 50.0, 10.0);
    if let InlineObject::Shape { ink: strokes, stroke, uid, .. } = &mut ink {
        let color = kition_office_core::model::Color::rgb(kition_office_core::model::Rgb(0xFF, 0xFF, 0));
        *strokes = vec![kition_doc_doc::drawing::ink_stroke(InkTool::Highlighter, Some(color), 12.0, vec![[1.0, 5.0, 0.5], [49.0, 5.0, 0.5]])];
        *stroke = Line::default();
        *uid = 24;
    }
    vec![gradient, text_box, picture, ink, chart()]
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
    // The document reached every kind of object the schema has.
    for ty in ["Document", "Block", "Inline", "Chart", "Table", "Col", "Row", "Cell", "Part", "CommentThread", "Comment", "Revision", "Media"] {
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
    // The marks that mean what a shared run mark means, under its name and in its value
    // (KitDrawing 10.8.1); the strike toggles the word does not give back beside it.
    let shared: serde_json::Map<String, Value> = ["underline", "underlineStyle", "strike", "strikeKept", "highlight", "baseline", "link", "lang"]
        .into_iter()
        .filter_map(|k| runs[0].attributes.get(k).map(|v| (k.to_owned(), v.clone())))
        .collect();
    assert_eq!(
        whole(Value::Object(shared)),
        parsed(
            r##"{
                "underline": true,
                "underlineStyle": "dbl",
                "strike": "single",
                "strikeKept": {"strike": true, "doubleStrike": false},
                "highlight": {"rgb": "#FFFF00"},
                "baseline": 0.3,
                "link": {"kind": "url", "url": "#intro"},
                "lang": "en-US"
            }"##
        )
    );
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

/// `value` with every whole number written as an integer, as the content encoding writes it, so
/// a value is compared with the JSON written by hand whatever form its numbers took.
fn whole(value: Value) -> Value {
    match value {
        Value::Number(n) if n.as_f64().is_some_and(|f| f.fract() == 0.0 && f.abs() < 1e15) && !n.is_i64() && !n.is_u64() => {
            Value::from(n.as_f64().unwrap_or(0.0) as i64)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(whole).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, whole(v))).collect()),
        other => other,
    }
}

fn parsed(json: &str) -> Value {
    whole(serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}")))
}

const FLOAT: &str = r#"{"wrap":"inline","hRel":"column","vRel":"column","x":0,"y":0,"dist":0,"distTop":0,"distBottom":0,"effect":[0,0,0,0]}"#;

/// The stored registers of drawing object `uid`: its `value`, `frame` and `look` entries.
fn registers(replica: &kition_kit::kdm::Replica, uid: u64) -> (Value, Value, Value) {
    let object = replica
        .objects_of_type("Inline")
        .into_iter()
        .find(|o| replica.get(o, "uid").ok().and_then(|v| v.as_u64()) == Some(uid))
        .unwrap_or_else(|| panic!("no drawing object {uid}"));
    let value = replica.get(&object, "value").unwrap_or(Value::Null);
    let frame = replica.get(&object, "frame").unwrap_or(Value::Null);
    let look: serde_json::Map<String, Value> = replica.map_entries(&object, "look").unwrap_or_default().into_iter().collect();
    (whole(value), whole(frame), whole(Value::Object(look)))
}

/// A shape, a text box, a picture and an ink stroke as the replica holds them: the shared types'
/// JSON (KitDrawing section 10), the frame's size and turn in the shared frame's members.
#[test]
fn drawing_objects_store_the_shared_types() {
    let doc = everything();
    let blobs = SharedBlobs::default();
    let (replica, _) = new_replica(&doc, &blobs);

    // A shape with a gradient and a shadow: its kind in `value`, its frame, its look.
    let (value, frame, look) = registers(&replica, 21);
    assert_eq!(value, parsed(r#"{"kind":"shape"}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"w":120,"h":60,"float":{FLOAT}}}"#)));
    assert_eq!(
        look,
        parsed(
            r##"{
                "geometry": {"preset":"ellipse","adjust":{}},
                "fill": {"gradient":{"stops":[{"pos":0,"color":{"rgb":"#FFFFFF"}},{"pos":1,"color":{"theme":"accent1"}}],"angle":90}},
                "stroke": {"color":{"rgb":"#1F4E79"},"width":1.5},
                "effects": {"shadow":{"color":{"rgb":"#000000","alpha":0.4},"blur":4,"distance":3,"angle":45,"rotateWithShape":false}},
                "uid": 21
            }"##
        )
    );

    // A text box, turned and flipped: the turn is the frame's (`rot`, `flipH`), not the float's.
    let (value, frame, mut look) = registers(&replica, 22);
    assert_eq!(value, parsed(r#"{"kind":"textBox"}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"w":80,"h":40,"rot":30,"flipH":true,"float":{FLOAT}}}"#)));
    assert!(look.as_object_mut().and_then(|m| m.remove("story")).is_some_and(|s| s.is_string()), "the story is an object id: {look}");
    assert_eq!(
        look,
        parsed(
            r##"{
                "geometry": {"preset":"rect","adjust":{}},
                "fill": {"color":{"rgb":"#FFFFFF"}},
                "stroke": {"color":{"rgb":"#000000"},"width":0.75},
                "uid": 22
            }"##
        )
    );

    // A text box's frame: the shared text body's frame members (KitDrawing 10.8), its story apart.
    let (_, _, look) = registers(&replica, 11);
    assert_eq!(look.get("text").cloned(), Some(parsed(r#"{"paragraphs":[],"anchor":"middle","wrap":false,"autofit":"resize"}"#)), "{look}");

    // A cropped picture with an outline: one `value`, its crop fractions and its line.
    let (mut value, frame, _) = registers(&replica, 23);
    assert!(value.as_object_mut().and_then(|m| m.remove("media")).is_some_and(|m| m.is_string()), "{value}");
    assert_eq!(frame, Value::Null);
    assert_eq!(
        value,
        parsed(&format!(
            r##"{{"kind":"image","w":60,"h":40,"alt":"chart","float":{FLOAT},"crop":[0.1,0,0.25,0.05],"stroke":{{"color":{{"rgb":"#FF0000"}},"width":2}},"uid":23}}"##
        ))
    );

    // An ink stroke: KitDrawing's ink, its points in the frame's own points.
    let (value, frame, look) = registers(&replica, 24);
    assert_eq!(value, parsed(r#"{"kind":"ink"}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"w":50,"h":10,"float":{FLOAT}}}"#)));
    assert_eq!(
        look,
        parsed(
            r##"{
                "geometry": {"preset":"rect","adjust":{}},
                "fill": {"none":true},
                "stroke": {},
                "ink": [{"tool":"highlighter","color":{"rgb":"#FFFF00"},"width":12,"points":[[1,5,0.5],[49,5,0.5]]}],
                "uid": 24
            }"##
        )
    );
}

/// A chart as the replica holds it: one entry of its `Chart` object's `parts` per member of the
/// shared stored chart (KitDrawing 10.9), its frame in the inline's `frame`, nothing else in `value`.
#[test]
fn a_chart_stores_the_shared_chart_member_by_member() {
    let doc = everything();
    let blobs = SharedBlobs::default();
    let (replica, _) = new_replica(&doc, &blobs);
    let object = replica
        .objects_of_type("Inline")
        .into_iter()
        .find(|o| replica.get(o, "uid").ok().and_then(|v| v.as_u64()) == Some(25))
        .unwrap_or_else(|| panic!("no chart 25"));
    let (value, frame, _) = registers(&replica, 25);
    assert_eq!(value, parsed(r#"{"kind":"graphic","alt":"","graphic":{"kind":"chart","w":300,"h":200,"uid":25}}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"w":300,"h":200,"float":{FLOAT}}}"#)));
    let chart = replica.get(&object, "chart").ok().and_then(|v| v.as_str().map(kition_kit::kdm::ObjectId::from_string));
    let chart = chart.unwrap_or_else(|| panic!("the chart object"));
    let parts: serde_json::Map<String, Value> = replica.map_entries(&chart, "parts").unwrap_or_default().into_iter().collect();
    assert_eq!(
        whole(Value::Object(parts)),
        parsed(
            r##"{
                "kind": "column",
                "title": "Sales",
                "categories": ["Q1", "Q2"],
                "series": [{
                    "name":"North","values":[1,2.5],"color":{"theme":"accent1"},"lineWidth":1.5,"kind":"stackedLine",
                    "errorBars":{"kind":"fixedVal","value":0.5},"moreErrorBars":[{"kind":"percentage","value":5,"barType":"plus"}],
                    "axes":[1,2],"index":0
                }],
                "legend": "bottom",
                "dataLabels": true,
                "gridlines": true,
                "percentStacked": true,
                "gapWidth": 1.5,
                "overlap": -0.1,
                "axes": [
                    {"id":1,"kind":"category","position":"bottom","crossAxis":2},
                    {"id":2,"kind":"value","position":"left","max":10,"majorGridlines":{},"crossAxis":1}
                ],
                "kept": {"xml":"<c:chartSpace/>"}
            }"##
        )
    );
}
