//! What an exported page draws: its paths, where they are and with what they are painted.

use hayro_interpret::font::Glyph;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask, interpret_page,
};
use kition_doc_doc::drawing::{DrawingKind, Fill, Geom, solid_line};
use kition_doc_doc::para::{Anchor, Float, InlineObject, Wrap};
use kition_doc_doc::{CharProps, Document, Paragraph, PartKind, Pos, Rgb, StoryRef, para_block};
use kurbo::{Affine, BezPath, Point, Shape as _};

use crate::{PdfOptions, export};

/// A path the first page draws, in page points from the top left corner.
struct Drawn {
    path: BezPath,
    stroked: bool,
    /// What it is painted with; `None` for a gradient.
    color: Option<[u8; 4]>,
}

/// What the first page of a PDF draws: its paths in order, and its text with what each piece of it
/// is painted with.
#[derive(Default)]
struct Seen {
    paths: Vec<Drawn>,
    text: Vec<(String, Option<[u8; 4]>)>,
}

impl Seen {
    fn words(&self) -> String {
        self.text.iter().map(|(t, _)| t.as_str()).collect()
    }
}

fn color(paint: &Paint<'_>) -> Option<[u8; 4]> {
    match paint {
        Paint::Color(c) => Some(c.to_rgba().to_rgba8()),
        Paint::Pattern(_) => None,
    }
}

impl Device<'_> for Seen {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, path: &BezPath, at: Affine, paint: &Paint<'_>, mode: &PathDrawMode) {
        self.paths.push(Drawn { path: at * path.clone(), stroked: matches!(mode, PathDrawMode::Stroke(_)), color: color(paint) });
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn draw_glyph(&mut self, g: &Glyph<'_>, _: Affine, _: Affine, paint: &Paint<'_>, _: &GlyphDrawMode) {
        let text = match g.as_unicode() {
            Some(hayro_cmap::BfString::Char(c)) => c.to_string(),
            Some(hayro_cmap::BfString::String(s)) => s,
            None => '\u{FFFD}'.to_string(),
        };
        self.text.push((text, color(paint)));
    }
    fn draw_image(&mut self, _: Image<'_, '_>, _: Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn seen(d: &Document) -> Seen {
    let pdf = hayro_syntax::Pdf::new(export(d, &PdfOptions::default()).expect("exported")).expect("a PDF");
    let cache = InterpreterCache::new();
    // A PDF page counts up from its bottom left corner.
    let down = Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, f64::from(d.last_section.page_height)]);
    let mut ctx = Context::new(down, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
    let mut found = Seen::default();
    interpret_page(&pdf.pages()[0], &mut ctx, &mut found);
    found
}

/// A document whose first paragraph holds a shape of preset `preset`, 60 × 40 pt, over the text at
/// the start of it (72, 72), its line black and a point wide, as `change` leaves it.
fn with_shape(preset: &str, change: impl FnOnce(&mut InlineObject)) -> Document {
    let mut d = Document::from_text("");
    let mut o = InlineObject::new_shape(DrawingKind::Shape, Geom::preset(preset), 60.0, 40.0);
    if let InlineObject::Shape { fill, stroke, float, .. } = &mut o {
        *fill = Fill::None;
        *stroke = solid_line(Rgb::BLACK.into(), 1.0);
        *float = Float { wrap: Wrap::InFrontOfText, ..Default::default() };
    }
    change(&mut o);
    let at = Pos { story: StoryRef::Body, path: kition_doc_doc::Path::top(0), off: 0 };
    d.insert_object(&at, o, &Default::default()).expect("inserted");
    d
}

/// Where a path starts and ends.
fn ends(path: &BezPath) -> (Point, Point) {
    let points: Vec<Point> = path.elements().iter().filter_map(|e| e.end_point()).collect();
    (points[0], points[points.len() - 1])
}

#[test]
fn a_line_is_exported_from_the_top_left_corner_of_its_box() {
    let line = |preset: &str, height: f32, flipped: bool| {
        let d = with_shape(preset, |o| {
            if let InlineObject::Shape { h, float, .. } = o {
                *h = height;
                float.flip_v = flipped;
            }
        });
        let paths = seen(&d).paths;
        assert_eq!(paths.iter().filter(|p| p.stroked).count(), 1, "{preset}: one line");
        let (a, b) = ends(&paths[paths.len() - 1].path);
        [a.x, a.y, b.x, b.y].map(|v| (v * 10.0).round() / 10.0)
    };
    for preset in ["line", "straightConnector1"] {
        assert_eq!(line(preset, 40.0, false), [72.0, 72.0, 132.0, 112.0], "{preset} runs down");
        assert_eq!(line(preset, 40.0, true), [72.0, 112.0, 132.0, 72.0], "{preset} flipped runs up");
        assert_eq!(line(preset, 0.0, false), [72.0, 72.0, 132.0, 72.0], "{preset} of no height is level");
    }
}

/// A line's arrowheads are filled shapes with their points on its ends, in its colour, and the line
/// stops inside them.
#[test]
fn a_line_has_its_arrowheads_in_a_file() {
    use kition_doc_doc::drawing::{LineEnd, LineEndKind};
    let d = with_shape("straightConnector1", |o| {
        if let InlineObject::Shape { h, stroke, .. } = o {
            *h = 0.0;
            stroke.head = Some(LineEnd { kind: LineEndKind::Oval, ..Default::default() });
            stroke.tail = Some(LineEnd { kind: LineEndKind::Triangle, ..Default::default() });
        }
    });
    let paths = seen(&d).paths;
    let boxes = |stroked: bool| -> Vec<[f64; 4]> {
        let one = |p: &Drawn| {
            let b = p.path.bounding_box();
            [b.x0, b.y0, b.x1, b.y1].map(|v| (v * 10.0).round() / 10.0)
        };
        paths.iter().filter(|p| p.stroked == stroked && p.color == Some([0, 0, 0, 255])).map(one).collect()
    };
    assert_eq!(boxes(false), [[69.0, 69.0, 75.0, 75.0], [126.0, 69.0, 132.0, 75.0]], "a dot at the start, an arrow at the end");
    assert_eq!(boxes(true), [[72.0, 72.0, 126.6, 72.0]], "the line itself");
}

/// The faces of a cube are lighter and darker than its fill, and a path of its own geometry is
/// shaded as the file says.
#[test]
fn the_faces_of_a_solid_are_shaded_in_a_file() {
    use kition_doc_doc::drawing::CustomPath;
    let fills = |d: &Document| -> Vec<[u8; 4]> { seen(d).paths.iter().filter(|p| !p.stroked).filter_map(|p| p.color).collect() };
    let gray = |o: &mut InlineObject| {
        if let InlineObject::Shape { fill, .. } = o {
            *fill = Fill::Solid(Rgb(100, 100, 100).into());
        }
    };
    let mut cube = fills(&with_shape("cube", gray));
    cube.sort();
    assert_eq!(cube, [[80, 80, 80, 255], [100, 100, 100, 255], [131, 131, 131, 255]]);
    let own = with_shape("rect", |o| {
        gray(o);
        if let InlineObject::Shape { geometry, .. } = o {
            let path = CustomPath::with_fill_mode(60.0, 40.0, "M 0 0 L 60 0 L 60 40 Z", crate::FillMode::Darken, false);
            *geometry = Geom::Custom { paths: vec![path], source: None };
        }
    });
    assert_eq!(fills(&own), [[60, 60, 60, 255]]);
}

/// Art text is stretched over its shape and turned with it, in the body and in a header, as the
/// screen has it; what it says can still be found and copied, though none of that text is seen.
#[test]
fn art_text_fills_its_shape_in_a_file_and_can_be_found() {
    let watermark = |turn: f32| {
        let mut story = Paragraph::with_text("HOLD", CharProps { size: Some(12.0), color: Some(Rgb(255, 192, 0).into()), ..Default::default() });
        story.props.align = Some(kition_doc_doc::props::Align::Center);
        let mut d = Document::from_text("Body");
        let id = d.add_part(PartKind::TextBox, vec![para_block(story)]);
        let mut o = InlineObject::new_shape(DrawingKind::TextBox, Geom::preset("rect"), 200.0, 100.0);
        if let InlineObject::Shape { story, warp, text, fill, stroke, float, .. } = &mut o {
            (*story, *warp, *fill) = (Some(id), Some(Geom::preset("textPlain")), Fill::None);
            *stroke = kition_doc_doc::drawing::no_line(0.0);
            *text = Some(kition_doc_doc::graphic::TextFrame { insets: [0.0; 4], ..Default::default() });
            *float = Float { wrap: Wrap::BehindText, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 100.0, y: 300.0, rot: turn, ..Default::default() };
        }
        (d, o)
    };
    for in_header in [false, true] {
        for (turn, wanted) in [(0.0, [100.0, 300.0, 300.0, 400.0]), (90.0, [150.0, 250.0, 250.0, 450.0])] {
            let (mut d, o) = watermark(turn);
            let mut p = Paragraph::new();
            p.insert_object(0, o, &Default::default()).expect("inserted");
            if in_header {
                d.last_section.headers.default = Some(d.add_part(PartKind::Header, vec![para_block(p)]));
            } else {
                d.body.push(para_block(p));
            }
            let page = seen(&d);
            let letters = page.paths.iter().filter(|p| p.color == Some([255, 192, 0, 255])).map(|p| p.path.bounding_box()).reduce(|a, b| a.union(b));
            let b = letters.expect("the letters are drawn");
            let inside: [f64; 4] = [b.x0 - wanted[0], b.y0 - wanted[1], wanted[2] - b.x1, wanted[3] - b.y1];
            // Across the text its letters fill the box. Along it the blank sides of the first and the last are in
            // the box too.
            let [left, top, right, bottom] = inside;
            let (across, along) = if turn == 0.0 { ([top, bottom], [left, right]) } else { ([left, right], [top, bottom]) };
            assert!(
                across.iter().all(|room| room.abs() < 1.0) && along.iter().all(|room| (1.0..8.0).contains(room)),
                "in a header {in_header}, turned {turn}: {b:?} in {wanted:?}"
            );
            let words = page.words();
            assert!(words.contains("HOLD") && words.contains("Body"), "{words}");
            let hidden: Vec<_> = page.text.iter().filter(|(t, _)| "HOLD".contains(t.as_str())).filter_map(|(_, c)| c.map(|c| c[3])).collect();
            assert_eq!(hidden, [0; 4], "the text under the letters is not seen");
        }
    }
}

/// Text in the automatic colour is white on dark shading in a PDF too, as on the screen.
#[test]
fn automatic_text_on_dark_shading_is_white_in_a_file() {
    let mut p = Paragraph::with_text("dark", CharProps::default());
    p.props.shading = Some(Rgb(0x1F, 0x38, 0x64).into());
    let mut d = Document::from_text("plain");
    d.body.push(para_block(p));
    let color = |word: &str, seen: &Seen| {
        let at = seen.words().find(word).expect("the word is there");
        seen.text[at].1
    };
    let page = seen(&d);
    assert_eq!(color("plain", &page), Some([0, 0, 0, 255]));
    assert_eq!(color("dark", &page), Some([255, 255, 255, 255]));
}

/// Letters painted with a gradient, or not filled at all, are still found and copied in a file.
#[test]
fn letters_with_a_gradient_or_no_fill_are_text_in_a_file() {
    let page = |fill: &str| {
        let effects = Some(format!("<w14:textFill>{fill}</w14:textFill>"));
        let mut d = Document::from_text("Body");
        d.body.push(para_block(Paragraph::with_text("HOLD", CharProps { text_effects: effects, size: Some(40.0), ..Default::default() })));
        seen(&d)
    };
    let stop = |pos: u32, rgb: &str| format!(r#"<w14:gs w14:pos="{pos}"><w14:srgbClr w14:val="{rgb}"/></w14:gs>"#);
    let gradient = format!(
        r#"<w14:gradFill><w14:gsLst>{}{}</w14:gsLst><w14:lin w14:ang="5400000"/></w14:gradFill>"#,
        stop(0, "FF0000"),
        stop(100_000, "0000FF")
    );
    for (fill, painted) in [(gradient.as_str(), 1), ("<w14:noFill/>", 0)] {
        let page = page(fill);
        assert_eq!(page.paths.iter().filter(|p| p.color.is_none() && !p.stroked).count(), painted, "{fill}: letters painted with a gradient");
        let words = page.words();
        assert!(words.contains("HOLD"), "{fill}: {words}");
        let alphas: Vec<_> = page.text.iter().filter(|(t, _)| "HOLD".contains(t.as_str())).filter_map(|(_, c)| c.map(|c| c[3])).collect();
        assert_eq!(alphas, [0; 4], "{fill}");
    }
}

/// An EMF of 100 by 50 device units, 25 by 12.5 mm, that writes `text` from the left on its baseline at
/// device point (5, 40).
fn label(text: &str) -> Vec<u8> {
    let words = |values: &[i32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let record = |typ: u32, payload: &[u8]| {
        let mut p = payload.to_vec();
        p.resize(p.len().next_multiple_of(4), 0);
        [typ.to_le_bytes().to_vec(), (8 + p.len() as u32).to_le_bytes().to_vec(), p].concat()
    };
    let chars: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = words(&[0, 0, 0, 0, 1, 0, 0]);
    out.extend(words(&[5, 40, (chars.len() / 2) as i32, 76, 0, 0, 0, 0, 0, 0]));
    out.extend(chars);
    let records = [record(22, &words(&[0x18])), record(84, &out), record(14, &[0; 12])].concat();
    let mut header = words(&[1, 88, 0, 0, 100, 50, 0, 0, 2500, 1250, 0x464D_4520, 0x0001_0000]);
    header.extend(words(&[(88 + records.len()) as i32, 4, 1, 0, 0, 0, 1000, 500, 250, 125]));
    [header, records].concat()
}

/// A picture in perspective is drawn in pieces; its text can be found, and copied, once.
#[test]
fn the_text_of_a_picture_in_perspective_is_in_a_file_once() {
    let page = |camera: &str| {
        let mut d = Document::from_text("");
        d.media.insert("label.emf".into(), std::sync::Arc::new(label("Sales by month")));
        let raw3d = Some(format!(r#"<a:scene3d><a:camera prst="{camera}"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#));
        let image = InlineObject::Image {
            stroke: Default::default(),
            effects: kition_doc_doc::drawing::Effects { raw3d, ..Default::default() },
            geometry: Geom::preset("rect"),
            media: "label.emf".into(),
            w: 300.0,
            h: 150.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        };
        d.insert_object(&Pos::body(0, 0), image, &Default::default()).expect("inserted");
        seen(&d)
    };
    let (flat, turned) = (page("orthographicFront"), page("perspectiveRelaxed"));
    assert_eq!(flat.words(), "Sales by month");
    assert_eq!(turned.words(), "Sales by month");
    // The other pieces draw it as outlines.
    assert!(turned.paths.len() > flat.paths.len(), "{} {}", turned.paths.len(), flat.paths.len());
}
