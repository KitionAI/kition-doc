//! What an exported page draws: its paths, where they are and with what they are painted.

use kition_doc_doc::drawing::{DrawingKind, Fill, Geom, solid_line};
use kition_doc_doc::para::{Float, InlineObject, Wrap};
use kition_doc_doc::{Document, Pos, Rgb, StoryRef};
use kurbo::{Affine, BezPath, Point};

use crate::{PdfOptions, export};

/// A path the first page draws, in page points from the top left corner.
struct Drawn {
    path: BezPath,
    stroked: bool,
}

/// The paths the first page of `d`'s PDF draws, in order.
fn drawn(d: &Document) -> Vec<Drawn> {
    use hayro_interpret::font::Glyph;
    use hayro_interpret::{
        BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask,
        interpret_page,
    };
    struct Paths(Vec<Drawn>);
    impl Device<'_> for Paths {
        fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
        fn set_blend_mode(&mut self, _: BlendMode) {}
        fn draw_path(&mut self, path: &BezPath, at: Affine, _: &Paint<'_>, mode: &PathDrawMode) {
            self.0.push(Drawn { path: at * path.clone(), stroked: matches!(mode, PathDrawMode::Stroke(_)) });
        }
        fn push_clip_path(&mut self, _: &ClipPath) {}
        fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
        fn draw_glyph(&mut self, _: &Glyph<'_>, _: Affine, _: Affine, _: &Paint<'_>, _: &GlyphDrawMode) {}
        fn draw_image(&mut self, _: Image<'_, '_>, _: Affine) {}
        fn pop_clip_path(&mut self) {}
        fn pop_transparency_group(&mut self) {}
    }
    let pdf = hayro_syntax::Pdf::new(export(d, &PdfOptions::default()).expect("exported")).expect("a PDF");
    let cache = InterpreterCache::new();
    // A PDF page counts up from its bottom left corner.
    let down = Affine::new([1.0, 0.0, 0.0, -1.0, 0.0, f64::from(d.last_section.page_height)]);
    let mut ctx = Context::new(down, kurbo::Rect::new(0.0, 0.0, 1.0, 1.0), &cache, pdf.xref(), InterpreterSettings::default());
    let mut paths = Paths(Vec::new());
    interpret_page(&pdf.pages()[0], &mut ctx, &mut paths);
    paths.0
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
        let paths = drawn(&d);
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
