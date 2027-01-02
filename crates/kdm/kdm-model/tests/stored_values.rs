//! The whole `content.json` of a document using every feature follows the value rules (Kition
//! platform rule M28, plan `2026-12-05-office-shared-types` step 4): every member name is lower
//! camel case and no value holds `null`. Drawing objects store the shared `kition-office-core`
//! types, written here by hand as the KDM state holds them.

mod common;

use std::sync::Arc;

use common::{SharedBlobs, append_object, body_para, new_kdm_state, para, rich};
use kition_doc_doc::drawing::{DrawingKind, Effects, Fill, Geom, Gradient, GradientStop, InkTool, Line, solid_line};
use kition_doc_doc::graphic::{Connection, Graphic, GraphicItem, GraphicKind, PathSeg, TextAlign, TextFrame, VerticalAlign};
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
        cell.insets = Some([1.0, 2.0, 1.0, 2.0]);
        cell.borders = Some(Borders { bottom: Some(Border::single(2.0)), ..Default::default() });
    }

    d.last_section.grid = Some(DocumentGrid { kind: Some("linesAndChars".into()), line_pitch: Some(312), char_space: Some(-12) });
    d.last_section.line_numbers = Some(LineNumbering::default());
    d.last_section.page_borders = Some(Borders::box_(Border::single(1.0)));
    d.last_section.columns = Columns { count: 2, space: 18.0, separator: true, widths: vec![(200.0, 18.0), (250.0, 0.0)] };
    d.last_section.page_number_start = Some(3);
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
    if let InlineObject::Shape { float, story: s, text: body, effects, .. } = &mut boxed {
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
        *body = Some(TextFrame {
            vertical_align: VerticalAlign::Center,
            insets: TextFrame::DEFAULT_INSETS,
            wrap: false,
            resize: true,
            direction: None,
            upright: false,
        });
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
    // A shape and a path of the diagram that cast a shadow.
    let mut shadowed = [
        GraphicItem::shape([0.0, 30.0, 40.0, 20.0], "rect", Some(Rgb(0x44, 0x72, 0xC4)), None, 0.0),
        GraphicItem::path(vec![PathSeg::Move(0.0, 0.0), PathSeg::Line(10.0, 0.0), PathSeg::Close], Some(Rgb(0, 0, 0)), None, 0.0),
    ];
    for item in &mut shadowed {
        if let GraphicItem::Shape { effects, .. } | GraphicItem::Path { effects, .. } = item {
            effects.shadow = Some(kition_doc_doc::effects::default_shadow());
        }
    }
    let [shape_shadow, path_shadow] = shadowed;
    let diagram = Graphic {
        kind: GraphicKind::Diagram,
        items: vec![
            shape_shadow,
            path_shadow,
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
                runs: Vec::new(),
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

/// A chart (25): the shared stored chart, with a series' paint and pen, its own kind (a line
/// stacked to 100%), two sets of error bars, the axes in full, the bar gaps and the part as
/// made.
fn chart() -> InlineObject {
    use kition_office_core::chart::{ChartKind, LegendPos};
    use kition_office_core::stored::{Axis, AxisKind, AxisPos, BarType, Chart, ChartKept, ErrorBars, Series};
    let series = Series {
        fill: Some(Fill::Solid(kition_doc_doc::Color::theme(kition_doc_doc::color::SchemeSlot::Accent1))),
        stroke: Line { width: Some(1.5), ..Line::default() },
        kind: Some(ChartKind::Line),
        grouping: Some(kition_office_core::chart::Grouping::PercentStacked),
        error_bars: Some(ErrorBars { kind: "fixedValue".into(), value: Some(0.5), ..ErrorBars::default() }),
        more_error_bars: vec![ErrorBars { kind: "percentage".into(), value: Some(0.05), bar_type: BarType::Plus, ..ErrorBars::default() }],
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
        labels: kition_office_core::stored::DataLabels { value: true, ..Default::default() },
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
        let color = kition_office_core::model::Color::rgb(kition_kdm::color::Rgb(0xFF, 0xFF, 0));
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
    let (kdm_state, _) = new_kdm_state(&doc, &blobs);
    let content = kdm_state.content_snapshot().unwrap_or_else(|e| panic!("content: {e}"));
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
    for ty in ["Document", "Block", "Inline", "Chart", "Table", "Column", "Row", "Cell", "Part", "CommentThread", "Comment", "Revision", "Media"] {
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
    let (kdm_state, ids) = new_kdm_state(&doc, &blobs);
    let para = kdm_state.get(&ids.body[0].object, "paragraph").unwrap_or_else(|e| panic!("para: {e}"));
    // Lines, not hundredths of a line.
    assert_eq!(para["props"]["spaceBeforeLines"].as_f64(), Some(0.5), "{para}");
    assert_eq!(para["props"]["lineSpacing"]["points"].as_f64(), Some(14.0), "{para}");
    assert_eq!(para["props"]["lineSpacing"].as_object().map(|o| o.len()), Some(1), "{para}");
    // A fraction, not a percentage.
    let runs = kdm_state.text_delta(&ids.body[0].object, "text").unwrap_or_else(|e| panic!("text: {e}"));
    assert_eq!(runs[0].attributes.get("scale").and_then(Value::as_f64), Some(0.8), "{runs:?}");
    // The marks that mean what a shared run mark means, under its name and in its value
    // (KitDrawing 10.8.1); the strike toggles the word does not give back beside it.
    let shared: serde_json::Map<String, Value> = ["underline", "strikethrough", "strikethroughKept", "highlight", "baseline", "link", "language"]
        .into_iter()
        .filter_map(|k| runs[0].attributes.get(k).map(|v| (k.to_owned(), v.clone())))
        .collect();
    assert_eq!(
        whole(Value::Object(shared)),
        parsed(
            r##"{
                "underline": "double",
                "strikethrough": "single",
                "strikethroughKept": {"single": true, "double": false},
                "highlight": {"rgb": "#FFFF00"},
                "baseline": 0.3,
                "link": {"kind": "url", "url": "#intro"},
                "language": "en-US"
            }"##
        )
    );
    // Points, not twentieths of a point.
    let section = kdm_state.get(&kdm_model_root(), "lastSection").unwrap_or_else(|e| panic!("lastSection: {e}"));
    assert_eq!(section["grid"]["lineHeight"].as_f64(), Some(15.6), "{section}");
    assert_eq!(section["grid"]["characterSpacing"].as_f64(), Some(-12.0 / 4096.0), "{section}");
    let widths = &section["columns"]["widths"];
    assert_eq!((widths[0]["width"].as_f64(), widths[0]["spaceAfter"].as_f64()), (Some(200.0), Some(18.0)), "{section}");
    assert_eq!((widths[1]["width"].as_f64(), widths[1].get("spaceAfter")), (Some(250.0), None), "{section}");
    // A kept package part is its asset reference (M30).
    let kept = kdm_state.get(&kdm_model_root(), "passthrough").unwrap_or_else(|e| panic!("passthrough: {e}"));
    let part = &kept["word/embeddings/x.bin"];
    assert!(part["asset"].as_str().is_some_and(|a| a.starts_with("kition-asset:")) && part["mime"].is_string(), "{kept}");
    let kinds: Vec<String> = kdm_state
        .objects_of_type("Part")
        .into_iter()
        .filter_map(|o| kdm_state.get(&o, "kind").ok().and_then(|v| v.as_str().map(str::to_owned)))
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

const FLOAT: &str = r#"{"wrap":"inline","horizontalFrom":"column","verticalFrom":"column","x":0,"y":0,"wrapDistance":{"left":0,"top":0,"right":0,"bottom":0},"effectExtent":{"left":0,"top":0,"right":0,"bottom":0}}"#;

/// The stored registers of drawing object `uid`: its `value`, `frame` and its member fields (with
/// its tool id).
fn registers(kdm_state: &kition_kit::kdm::KdmState, uid: u64) -> (Value, Value, Value) {
    let object = kdm_state
        .objects_of_type("Inline")
        .into_iter()
        .find(|o| kdm_state.get(o, "uid").ok().and_then(|v| v.as_str().map(str::to_owned)) == Some(format!("shape:{uid}")))
        .unwrap_or_else(|| panic!("no drawing object {uid}"));
    let value = kdm_state.get(&object, "value").unwrap_or(Value::Null);
    let frame = kdm_state.get(&object, "frame").unwrap_or(Value::Null);
    let members: serde_json::Map<String, Value> =
        ["geometry", "fill", "stroke", "effects", "warp", "text", "story", "ink", "connection", "vml", "uid"]
            .into_iter()
            .filter_map(|name| kdm_state.get(&object, name).ok().filter(|v| !v.is_null()).map(|v| (name.to_owned(), v)))
            .collect();
    (whole(value), whole(frame), whole(Value::Object(members)))
}

/// A shape, a text box, a picture and an ink stroke as the KDM state holds them: the shared types'
/// JSON (KitDrawing section 10), the frame's size and turn in the shared frame's members.
#[test]
fn drawing_objects_store_the_shared_types() {
    let doc = everything();
    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&doc, &blobs);

    // A shape with a gradient and a shadow: its kind in `value`, its frame, its member fields.
    let (value, frame, look) = registers(&kdm_state, 21);
    assert_eq!(value, parsed(r#"{"kind":"shape"}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"width":120,"height":60,"float":{FLOAT}}}"#)));
    assert_eq!(
        look,
        parsed(
            r##"{
                "geometry": {"preset":"ellipse","adjust":{}},
                "fill": {"gradient":{"stops":[{"position":0,"color":{"rgb":"#FFFFFF"}},{"position":1,"color":{"theme":"accent1"}}],"angle":90}},
                "stroke": {"color":{"rgb":"#1F4E79"},"width":1.5},
                "effects": {"shadow":{"color":{"rgb":"#000000","alpha":0.4},"blur":4,"distance":3,"angle":45,"rotateWithShape":false}},
                "uid": "shape:21"
            }"##
        )
    );

    // A text box, turned and flipped: the turn is the frame's (`rotation`, `flipH`), not the float's.
    let (value, frame, mut look) = registers(&kdm_state, 22);
    assert_eq!(value, parsed(r#"{"kind":"textBox"}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"width":80,"height":40,"rotation":30,"flipH":true,"float":{FLOAT}}}"#)));
    assert!(look.as_object_mut().and_then(|m| m.remove("story")).is_some_and(|s| s.is_string()), "the story is an object id: {look}");
    assert_eq!(
        look,
        parsed(
            r##"{
                "geometry": {"preset":"rect","adjust":{}},
                "fill": {"color":{"rgb":"#FFFFFF"}},
                "stroke": {"color":{"rgb":"#000000"},"width":0.75},
                "uid": "shape:22"
            }"##
        )
    );

    // A text box's frame: the shared text body's frame members (KitDrawing 10.8), its story apart.
    let (_, _, look) = registers(&kdm_state, 11);
    assert_eq!(
        look.get("text").cloned(),
        Some(parsed(r#"{"paragraphs":[],"verticalAlign":"center","wrap":false,"autofit":{"kind":"resize"}}"#)),
        "{look}"
    );

    // A cropped picture with an outline: one `value`, its crop fractions and its line.
    let (mut value, frame, _) = registers(&kdm_state, 23);
    assert!(value.as_object_mut().and_then(|m| m.remove("media")).is_some_and(|m| m.is_string()), "{value}");
    assert_eq!(frame, Value::Null);
    assert_eq!(
        value,
        parsed(&format!(
            r##"{{"kind":"image","width":60,"height":40,"altText":"chart","float":{FLOAT},"crop":{{"left":0.1,"right":0.25,"bottom":0.05}},"stroke":{{"color":{{"rgb":"#FF0000"}},"width":2}},"uid":"shape:23"}}"##
        ))
    );

    // An ink stroke: KitDrawing's ink, its points in the frame's own points.
    let (value, frame, look) = registers(&kdm_state, 24);
    assert_eq!(value, parsed(r#"{"kind":"ink"}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"width":50,"height":10,"float":{FLOAT}}}"#)));
    assert_eq!(
        look,
        parsed(
            r##"{
                "geometry": {"preset":"rect","adjust":{}},
                "fill": {"none":true},
                "stroke": {},
                "ink": [{"tool":"highlighter","color":{"rgb":"#FFFF00"},"width":12,"points":[[1,5,0.5],[49,5,0.5]]}],
                "uid": "shape:24"
            }"##
        )
    );
}

/// A chart as the KDM state holds it: one entry of its `Chart` object's `parts` per member of the
/// shared stored chart (KitDrawing 10.9), its frame in the inline's `frame`, nothing else in `value`.
#[test]
fn a_chart_stores_the_shared_chart_member_by_member() {
    let doc = everything();
    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&doc, &blobs);
    let object = kdm_state
        .objects_of_type("Inline")
        .into_iter()
        .find(|o| kdm_state.get(o, "uid").ok().and_then(|v| v.as_str().map(str::to_owned)).as_deref() == Some("shape:25"))
        .unwrap_or_else(|| panic!("no chart 25"));
    let (value, frame, _) = registers(&kdm_state, 25);
    assert_eq!(value, parsed(r#"{"kind":"graphic","altText":"","graphic":{"kind":"chart","width":300,"height":200,"uid":"shape:25"}}"#));
    assert_eq!(frame, parsed(&format!(r#"{{"width":300,"height":200,"float":{FLOAT}}}"#)));
    let chart = kdm_state.get(&object, "chart").ok().and_then(|v| v.as_str().map(kition_kit::kdm::ObjectId::from_string));
    let chart = chart.unwrap_or_else(|| panic!("the chart object"));
    let parts: serde_json::Map<String, Value> = kdm_state.map_entries(&chart, "parts").unwrap_or_default().into_iter().collect();
    assert_eq!(
        whole(Value::Object(parts)),
        parsed(
            r##"{
                "kind": "column",
                "title": "Sales",
                "categories": ["Q1", "Q2"],
                "series": [{
                    "name":"North","values":[1,2.5],"color":{"theme":"accent1"},"lineWidth":1.5,"kind":"line","grouping":"percentStacked",
                    "errorBars":{"kind":"fixedValue","value":0.5},"moreErrorBars":[{"kind":"percentage","value":0.05,"direction":"plus"}],
                    "axes":[1,2],"index":0
                }],
                "legend": "bottom",
                "labels": {"value": true},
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

/// [`everything`] and the values it leaves out: tracked changes of paragraph, table, row, cell and
/// section properties, a section break, wrappers around blocks and runs, every run property,
/// settings, sources and custom properties, a table style, comments with formatted text and with
/// ranges across paragraphs, with one end and with marks, a group holding a chart and a text box,
/// an adjusted picture, kept markup beside a shape and a diagram, and a field across paragraphs.
fn every_stored_value() -> Document {
    use kition_doc_doc::graphic::Embedded;
    use kition_doc_doc::props::{
        CellProps, ControlMarks, NumChange, ParaProps, PropChange, RowProps, TableProps, TextDirection, ThemeFont, ThemeFonts, VMerge,
    };
    use kition_doc_doc::section::SectionProps;
    use kition_doc_doc::styles::TableStyleParts;
    use kition_doc_doc::{
        ColorKept, Comment, ContentControl, ControlKind, ControlOption, CustomProp, Source, Style, StyleKind, ThemeFontLang, Wrapper,
    };

    let mut d = everything();
    let kept = |val: &str| ColorKept { val: val.into(), resolved: kition_kdm::color::Rgb(0x10, 0x48, 0x61) };
    let embedded = || Arc::new(Embedded { xml: "<v:shape/>".into(), refs: Vec::new() });

    // A paragraph: tracked changes of its properties and numbering, its id, a content control's
    // marks, a section break, a wrapper and a paragraph mark; every run property on its text.
    {
        let p = body_para(&mut d, 0);
        p.props.fmt_change = PropChange::boxed(2, ParaProps { keep_next: Some(true), ..Default::default() });
        p.props.num_change = Some(Box::new(NumChange { rev: 2, original: "1.".into() }));
        p.props.para_id = Some(0x1234);
        p.props.text_alignment = Some("center".into());
        p.props.shading_kept = Some(kept("2F5496"));
        p.props.control = Some(ControlMarks { start: Some(0.0), end: None });
        p.section = Some(Box::new(SectionProps { fmt_change: PropChange::boxed(2, SectionProps::default()), ..SectionProps::default() }));
        p.wrap = vec![Wrapper {
            id: 7,
            xml: "<w:sdt/>".into(),
            content_control: Some(Box::new(ContentControl {
                name: Some("signed".into()),
                label: Some("Signed on".into()),
                kind: ControlKind::Date,
                locked: true,
                read_only: true,
                placeholder: Some("DefaultPlaceholder".into()),
                showing_placeholder: true,
                multiline: true,
                options: vec![ControlOption { value: "a".into(), label: "Alpha".into() }],
                date: Some("2026-12-18T00:00:00Z".into()),
                date_format: Some("yyyy-MM-dd".into()),
                checked: true,
            })),
        }];
        p.mark = CharProps { bold: Some(true), ..Default::default() };
        p.format(5, 9, &|c| {
            c.style = Some("Emphasis".into());
            c.font = Some("Aptos".into());
            c.size = Some(11.5);
            c.italic = Some(true);
            c.underline_color = Some(Rgb(1, 2, 3).into());
            c.shading = Some(kition_doc_doc::Color::theme(kition_doc_doc::color::SchemeSlot::Accent2));
            c.shading_kept = Some(kept("auto"));
            c.color_kept = Some(kept("AA1020"));
            c.caps.all = Some(true);
            c.caps.small = Some(false);
            c.hidden = Some(false);
            c.spacing = Some(0.5);
            c.position = Some(-1.5);
            c.kern = Some(14.0);
            c.outline = Some(true);
            c.shadow = Some(true);
            c.emboss = Some(false);
            c.engrave = Some(false);
            c.no_proof = Some(true);
            c.rtl = Some(false);
            c.cs = Some(true);
            c.font_cs = Some("Arial".into());
            c.font_ea = Some("SimSun".into());
            c.font_hint = Some("eastAsia".into());
            c.size_cs = Some(12.0);
            c.bold_cs = Some(true);
            c.italic_cs = Some(true);
            c.lang_bidi = Some("ar-SA".into());
            c.lang_ea = Some("zh-CN".into());
            c.text_effects = Some("<w14:ligatures w14:val=\"standard\"/>".into());
            c.font_theme = Some(Box::new(ThemeFonts { latin: Some(ThemeFont::Minor), font: Some("Aptos".into()), ..Default::default() }));
            c.east_asian_layout = Some(EastAsianLayout { id: Some(3), vertical: Some(true), ..Default::default() });
            c.control = Some(ControlMarks { start: Some(10.0), end: Some(10.0) });
            c.sdt = vec![Wrapper { id: 8, xml: "<w:sdt/>".into(), content_control: Some(Box::default()) }];
        })
        .unwrap_or_else(|e| panic!("{e}"));
        p.format(9, 11, &|c| c.highlight = Some(Highlight::None)).unwrap_or_else(|e| panic!("{e}"));
    }

    // A table, a row and a cell: tracked changes of their properties and their kept values.
    if let Block::Table(t) = Arc::make_mut(&mut d.body[3]) {
        t.props.fmt_change = PropChange::boxed(2, TableProps::default());
        t.props.shading = Some(Rgb(0xF0, 0xF0, 0xF0).into());
        t.props.shading_kept = Some(kept("F0F0F0"));
        t.props.cell_insets = Some([0.0, 5.4, 0.0, 5.4]);
        t.props.cell_spacing = Some(1.0);
        t.wrap = vec![Wrapper::kept(9, "<w:customXml/>")];
        let row = &mut t.rows[1];
        row.props.fmt_change = PropChange::boxed(2, RowProps::default());
        row.props.para_id = Some(0x2345);
        row.props.exceptions = Some("<w:tblPrEx/>".into());
        let cell = &mut row.cells[1].props;
        cell.fmt_change = PropChange::boxed(2, CellProps::default());
        cell.vertical_align_set = true;
        cell.text_direction = TextDirection::Down;
        cell.vmerge = VMerge::Restart;
        cell.shading_kept = Some(kept("D9D9D9"));
    }

    // The last section, the settings, the sources, the custom properties and a table style.
    d.last_section.text_direction = TextDirection::Up;
    d.last_section.fmt_change = PropChange::boxed(2, SectionProps::default());
    d.settings.math = Some(kition_office_core::math::MathProps::default());
    d.settings.compat_flags = vec!["doNotExpandShiftReturn".into()];
    d.settings.char_spacing = Some("compressPunctuation".into());
    d.settings.theme_font_lang = Some(ThemeFontLang { latin: Some("en-US".into()), east_asia: Some("zh-CN".into()), bidi: None });
    d.settings.font_charsets = Some([("SimSun".to_owned(), 134u8)].into_iter().collect());
    d.sources = vec![Source { tag: "Ada1843".into(), kind: "Book".into(), author: "Ada".into(), year: "1843".into(), ..Default::default() }];
    d.custom_props_kept = vec![CustomProp { name: "Client".into(), kind: "lpwstr".into(), value: "Northwind".into() }];
    d.properties.title = "Every stored value".into();
    d.styles.styles.push(Style {
        id: "GridTable".into(),
        name: "Grid Table".into(),
        kind: StyleKind::Table,
        table: Some(TableStyleParts {
            borders: Some(Borders::all(Border::single(0.5))),
            header_fill: Some(Rgb(0x15, 0x60, 0x82).into()),
            header_chr: CharProps { bold: Some(true), ..Default::default() },
            band_size: Some(1),
            cell_insets: Some([0.0, 5.4, 0.0, 5.4]),
            fills_kept: [("headerFill".to_owned(), kept("156082"))].into_iter().collect(),
            ..Default::default()
        }),
        ..Default::default()
    });

    // Comments: formatted text with the file's ids and dates, a range across two paragraphs, one
    // with a start only, two starting at one place, and anchors with run properties.
    let mut bold = para("Bold comment");
    if let Block::Para(p) = Arc::make_mut(&mut bold) {
        p.format(0, 4, &|c| c.bold = Some(true)).unwrap_or_else(|e| panic!("{e}"));
    }
    let comment = |part: u32| Comment {
        author: "Cy".into(),
        initials: "C".into(),
        date: "2026-10-18T09:00:00".into(),
        date_utc: "2026-10-18T08:00:00Z".into(),
        para_id: "1A2B3C4D".into(),
        durable_id: format!("5E6F7{part:03}"),
        part,
        ..Default::default()
    };
    let text = d.add_part(PartKind::Comment, vec![bold]);
    d.comments.insert(3, comment(text));
    let text = d.add_part(PartKind::Comment, vec![para("One end")]);
    d.comments.insert(4, comment(text));
    let text = d.add_part(PartKind::Comment, vec![para("Same place")]);
    d.comments.insert(5, comment(text));
    let text = d.add_part(PartKind::Comment, vec![para("A resolved reply")]);
    d.comments.insert(6, Comment { parent: Some(3), resolved: true, ..comment(text) });
    let marked = CharProps { italic: Some(true), ..Default::default() };
    for (block, object, props) in [
        (4, InlineObject::CommentStart { id: 3 }, &marked),
        (4, InlineObject::CommentStart { id: 5 }, &CharProps::default()),
        (5, InlineObject::CommentEnd { id: 3 }, &marked),
        (6, InlineObject::CommentStart { id: 4 }, &CharProps::default()),
    ] {
        let path = kition_doc_doc::Path::top(block);
        let off = if matches!(object, InlineObject::CommentEnd { .. }) {
            d.para(StoryRef::Body, &path).map_or(0, kition_doc_doc::Paragraph::len)
        } else {
            0
        };
        d.insert_object(&kition_doc_doc::Pos::new(StoryRef::Body, path, off), object, props).unwrap_or_else(|e| panic!("{e}"));
    }
    {
        let p = body_para(&mut d, 4);
        let end = p.len();
        p.insert_object(end, InlineObject::CommentEnd { id: 5 }, &CharProps::default()).unwrap_or_else(|e| panic!("{e}"));
    }

    // A group holding a chart and a text box; an adjusted picture; a warped shape with its VML; a
    // diagram with its source; a field across paragraphs.
    let story = d.add_part(PartKind::TextBox, vec![para("Grouped")]);
    let mut grouped_box = shape(DrawingKind::TextBox, "rect", 0);
    if let InlineObject::Shape { story: s, vml, warp, .. } = &mut grouped_box {
        *s = Some(story);
        *vml = Some(embedded());
        *warp = Some(Geom::preset("textArchUp"));
    }
    let group = InlineObject::Group {
        w: 400.0,
        h: 300.0,
        float: Float { wrap: Wrap::Square, h_align: Some(kition_doc_doc::para::FloatAlign::Center), keep_apart: true, ..Float::default() },
        ch_w: 400.0,
        ch_h: 300.0,
        children: vec![GroupChild { x: 0.0, y: 0.0, obj: chart() }, GroupChild { x: 300.0, y: 200.0, obj: grouped_box }],
        uid: 31,
    };
    append_object(&mut d, StoryRef::Body, 5, group);
    let media = d.add_media(common::PNG.to_vec(), "png");
    let mut picture = InlineObject::new_image(&media, 30.0, 30.0);
    if let InlineObject::Image { adjust, geometry, effects, .. } = &mut picture {
        adjust.brightness = 0.2;
        adjust.grayscale = true;
        *geometry = Geom::preset("ellipse");
        effects.shadow = Some(kition_doc_doc::effects::default_shadow());
    }
    append_object(&mut d, StoryRef::Body, 5, picture);
    let mut warped = shape(DrawingKind::Shape, "rect", 32);
    if let InlineObject::Shape { warp, vml, .. } = &mut warped {
        *warp = Some(Geom::preset("textWave1"));
        *vml = Some(embedded());
    }
    append_object(&mut d, StoryRef::Body, 5, warped);
    let diagram = Graphic { kind: GraphicKind::Diagram, w: 50.0, h: 50.0, uid: 33, source: Some(embedded()), ..Default::default() };
    append_object(
        &mut d,
        StoryRef::Body,
        5,
        InlineObject::Graphic { w: 50.0, h: 50.0, alt: String::new(), float: Float::default(), graphic: Arc::new(diagram) },
    );
    append_object(&mut d, StoryRef::Body, 5, InlineObject::FieldStart { instr: "TOC \\o".into(), locked: true });
    append_object(&mut d, StoryRef::Body, 6, InlineObject::FieldEnd);
    d
}

/// The values the schema leaves undescribed: none.
const UNDESCRIBED: &[&str] = &[];

/// What the conformance check reports of `kdm_state`, and whether it is clean: the schema describes
/// every value but [`UNDESCRIBED`], every type it names resolves, and the content holds what it
/// describes.
fn conforms(kdm_state: &kition_kit::kdm::KdmState) -> (bool, String) {
    let report = kition_kit::kdm::testing::conformance(kdm_state).unwrap_or_else(|e| panic!("conformance: {e}"));
    let clean = report.undescribed == UNDESCRIBED && report.unresolved.is_empty() && report.violations.is_empty();
    (clean, report.to_string())
}

/// A comment anchor's order among the anchors at one place is stored by end, `ranks: {start, end}`,
/// not as a pair whose order is a convention.
#[test]
fn a_comment_anchors_ranks_name_their_ends() {
    let doc = every_stored_value();
    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&doc, &blobs);
    let content: Value = serde_json::from_slice(&kdm_state.content_snapshot().unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    let ranks: Vec<&Value> = content["objects"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, o)| o["$type"] == "CommentThread")
        .filter_map(|(_, o)| o["props"].get("ranks"))
        .collect();
    assert!(!ranks.is_empty(), "a comment thread with `ranks`");
    for r in ranks {
        let members: Vec<&String> = r.as_object().map(|m| m.keys().collect()).unwrap_or_default();
        assert_eq!(members, ["end", "start"], "{r}");
        assert!(r["start"].is_u64() && r["end"].is_u64(), "{r}");
    }
}

/// The schema describes every value a document stores (`KitModel` M31), and a document using every
/// feature conforms to it: each field holds its kind's value and each described value has the
/// described shape, the shared types (`office.Fill`, `office.Chart`, ...) as kition-sdk publishes
/// them. The same document after an edit in a session (written by `write_changes`, comment ranges
/// moved), and as a `.kdoc` read back, conform too.
#[test]
fn a_document_using_every_feature_conforms_to_the_schema() {
    let doc = every_stored_value();
    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&doc, &blobs);
    let (clean, report) = conforms(&kdm_state);
    assert!(clean, "{report}");
    let content: Value = serde_json::from_slice(&kdm_state.content_snapshot().unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    let anchors: Vec<&Value> =
        content["objects"].as_object().into_iter().flatten().filter(|(_, o)| o["$type"] == "CommentThread").map(|(_, o)| &o["props"]).collect();
    for key in ["end", "only", "ranks", "startMarks", "endMarks"] {
        assert!(anchors.iter().any(|a| a.get(key).is_some()), "a comment thread's props with `{key}`: {anchors:?}");
    }

    let mut session = common::first(&doc, &blobs);
    common::edit(&mut session, &blobs, |d| {
        let p = body_para(d, 6);
        p.text.insert_str(0, "Moved ");
        if let Some(run) = p.runs.first_mut() {
            run.len += "Moved ".len();
        }
        let q = body_para(d, 0);
        q.format(0, 4, &|c| c.bold = Some(true)).unwrap_or_else(|e| panic!("{e}"));
    });
    let (clean, report) = conforms(session.kdm_state());
    assert!(clean, "after an edit:\n{report}");

    let bytes = kdm_model::kdoc::write(session.kdm_state(), &[]).unwrap_or_else(|e| panic!("kdoc: {e}"));
    let reread = kdm_model::kdoc::open(&bytes, common::actor(9)).unwrap_or_else(|e| panic!("kdoc: {e}"));
    let (clean, report) = conforms(&reread);
    assert!(clean, "the .kdoc read back:\n{report}");
}

/// Text that stays level in a turned box, the parts of a smart graphic's line that are marked, the place of a
/// drop cap's letter and a border of several lines are stored as the schema describes them, and come back.
#[test]
fn level_text_marked_parts_drop_caps_and_borders_of_several_lines_come_back() {
    use kition_doc_doc::props::BorderStyle;
    use kition_office_core::stored::{Run as SharedRun, RunProps};
    let mut doc = Document::new();
    doc.body = BorderStyle::ALL.iter().map(|_| para("Words")).collect();
    for (at, style) in BorderStyle::ALL.iter().enumerate() {
        let side = Border { style: *style, width: 3.0, color: None, space: 1.0, color_kept: None };
        body_para(&mut doc, at).props.borders = Some(Borders { bottom: Some(side), ..Default::default() });
    }
    let cap = &mut body_para(&mut doc, 0).props;
    (cap.drop_cap, cap.drop_cap_height, cap.drop_cap_space_before, cap.drop_cap_indent) = (Some(3), Some(41.0), Some(2.0), Some(12.0));
    let words = doc.add_part(PartKind::TextBox, vec![para("Level")]);
    let mut boxed = InlineObject::new_shape(DrawingKind::TextBox, Geom::preset("rect"), 80.0, 40.0);
    if let InlineObject::Shape { story, text, float, uid, .. } = &mut boxed {
        (*story, *uid, float.rot) = (Some(words), 31, 90.0);
        *text = Some(TextFrame { upright: true, ..TextFrame::default() });
    }
    append_object(&mut doc, StoryRef::Body, 1, boxed);
    let line = GraphicItem::Text {
        rect: [0.0, 0.0, 60.0, 12.0],
        text: "A bold word".into(),
        size: 10.0,
        color: Rgb(0, 0, 0),
        bold: false,
        align: TextAlign::Center,
        font: None,
        prompt: false,
        runs: vec![
            SharedRun::new("A "),
            SharedRun::with("bold", RunProps { bold: Some(true), ..Default::default() }),
            SharedRun::with(" word", RunProps { italic: Some(true), ..Default::default() }),
        ],
    };
    let drawing = Graphic { kind: GraphicKind::Diagram, items: vec![line], w: 60.0, h: 12.0, ..Default::default() };
    let drawing = InlineObject::Graphic { w: 60.0, h: 12.0, alt: "diagram".into(), float: Float::default(), graphic: Arc::new(drawing) };
    append_object(&mut doc, StoryRef::Body, 2, drawing);

    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&doc, &blobs);
    let (clean, report) = conforms(&kdm_state);
    assert!(clean, "{report}");
    let back = kdm_model::read_document(&kdm_state, &blobs).unwrap_or_else(|e| panic!("read: {e}")).0;
    let paras = |d: &Document| d.body.iter().filter_map(|b| b.as_para()).map(|p| (p.props.clone(), p.objects.clone())).collect::<Vec<_>>();
    assert_eq!(paras(&back), paras(&doc));
}

/// Every committed `.docx` (the conformance files, the sample and the agent cases' inputs), read
/// into a KDM state, conforms to the schema.
#[test]
fn every_committed_docx_conforms_to_the_schema() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = Vec::new();
    let mut folders = vec![root.join("conformance"), root.join("cases"), root.join("web/public/sample")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
            let path = entry.unwrap_or_else(|e| panic!("{e}")).path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "docx") {
                files.push(path);
            }
        }
    }
    assert!(files.len() >= 17, "the committed files: {files:?}");
    let blobs = SharedBlobs::default();
    for file in files {
        let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let doc = kdm_model::decode("file.docx", &bytes).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let (kdm_state, _) = new_kdm_state(&doc, &blobs);
        let (clean, report) = conforms(&kdm_state);
        assert!(clean, "{}:\n{report}", file.display());
    }
}

/// The run marks that mean what a kition-office-core shared run mark means are declared as
/// `RunMark::complete_definition` says, so a mark's value is described as sheet and slide
/// describe it; and a chart's `parts` entries are the members of the shared `office.Chart`.
#[test]
fn the_schema_declares_the_shared_marks_and_chart_members() {
    let schema: Value = serde_json::from_str(include_str!("../model/schema.json")).unwrap_or_else(|e| panic!("{e}"));
    let marks = &schema["types"]["Block"]["fields"]["text"]["marks"];
    let shared = [
        "fontFamily",
        "fontFamilyEastAsian",
        "fontFamilyComplexScript",
        "fontSize",
        "bold",
        "italic",
        "underline",
        "underlineColor",
        "strikethrough",
        "baseline",
        "caps",
        "spacing",
        "kerningFrom",
        "color",
        "highlight",
        "link",
        "language",
        "proofing",
    ];
    for name in shared {
        let mark = kition_office_core::stored::run_mark(name).unwrap_or_else(|| panic!("no shared mark {name}"));
        assert_eq!(marks[name], mark.complete_definition(), "mark {name}");
    }
    let parts = &schema["types"]["Chart"]["fields"]["parts"];
    assert_eq!(parts["entriesType"], "office.Chart", "{parts}");
    assert!(parts.get("entries").is_none() && parts.get("members").is_none(), "{parts}");
}
