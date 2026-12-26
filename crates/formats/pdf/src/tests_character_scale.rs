use crate::*;
use hayro_interpret::font::Glyph;
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, GlyphDrawMode, Image, InterpreterCache, InterpreterSettings, Paint, PathDrawMode, SoftMask, interpret_page,
};

/// The glyphs of a PDF file as they are drawn: their transforms from the glyph's own space to the
/// page (points from the bottom left), how much each covers (0 to 255), and the text they are.
#[derive(Default)]
struct Capture {
    transforms: Vec<[f64; 6]>,
    alphas: Vec<u8>,
    text: String,
}

impl Device<'_> for Capture {
    fn set_soft_mask(&mut self, _: Option<SoftMask<'_>>) {}
    fn set_blend_mode(&mut self, _: BlendMode) {}
    fn draw_path(&mut self, _: &kurbo::BezPath, _: kurbo::Affine, _: &Paint<'_>, _: &PathDrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn draw_glyph(&mut self, g: &Glyph<'_>, transform: kurbo::Affine, glyph: kurbo::Affine, paint: &Paint<'_>, mode: &GlyphDrawMode) {
        if !matches!(mode, GlyphDrawMode::Stroke(_)) {
            self.transforms.push((transform * glyph).as_coeffs());
            self.alphas.push(if let Paint::Color(c) = paint { c.to_rgba().to_rgba8()[3] } else { 0 });
            match g.as_unicode() {
                Some(hayro_cmap::BfString::Char(c)) => self.text.push(c),
                Some(hayro_cmap::BfString::String(s)) => self.text.push_str(&s),
                None => {}
            }
        }
    }
    fn draw_image(&mut self, _: Image<'_, '_>, _: kurbo::Affine) {}
    fn pop_clip_path(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

fn drawn(doc: &Document) -> Capture {
    let pdf = hayro_syntax::Pdf::new(export(doc, &Default::default()).unwrap()).unwrap();
    let cache = InterpreterCache::new();
    let mut capture = Capture::default();
    for page in pdf.pages().iter() {
        let mut context =
            Context::new(kurbo::Affine::IDENTITY, kurbo::Rect::new(0.0, 0.0, 1000.0, 1000.0), &cache, pdf.xref(), InterpreterSettings::default());
        interpret_page(page, &mut context, &mut capture);
    }
    capture
}

fn transforms(scale: f32) -> (Vec<[f64; 6]>, Vec<String>) {
    let mut doc = Document::from_text("HH");
    doc.styles.default_chr.font = Some("Source Sans 3".into());
    doc.styles.default_chr.size = Some(48.0);
    doc.styles.default_chr.scale = Some(scale);
    let capture = drawn(&doc);
    (capture.transforms, vec![capture.text])
}

/// A PDF's watermark is where the screen has it, as large and as see-through.
#[test]
fn a_watermark_is_in_a_pdf_as_on_the_screen() {
    for (diagonal, semitransparent, alpha) in [(true, true, 128), (false, false, 255)] {
        let mut doc = Document::new();
        doc.settings.watermark = Some(kition_doc_doc::Watermark { text: "HOLD".into(), diagonal, semitransparent, ..Default::default() });
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let page = &laid.pages[0];
        let screen = kition_doc_layout::display::watermark(&doc, page).unwrap();
        let file = drawn(&doc);
        assert_eq!(file.text, "HOLD");
        assert!(file.alphas.iter().all(|a| a.abs_diff(alpha) <= 1), "{:?}", file.alphas);
        let [a, b, c, d, _, _] = screen.place.as_coeffs();
        let mut x = 0.0;
        for (glyph, at) in screen.parts.iter().flat_map(|(face, _, glyphs)| glyphs.iter().map(move |g| (g, face.upem))).zip(&file.transforms) {
            let pen = screen.place * kurbo::Point::new(x, 0.0);
            assert!((at[4] - pen.x).abs() < 0.5 && (f64::from(page.h) - at[5] - pen.y).abs() < 0.5, "{pen:?} {at:?}");
            // As much higher than wide as the screen's.
            let stretch = c.hypot(d) / a.hypot(b);
            assert!((at[2].hypot(at[3]) / at[0].hypot(at[1]) / stretch - 1.0).abs() < 0.01, "{stretch} {at:?}");
            x += f64::from(glyph.0.x_advance) / glyph.1;
        }
    }
}

#[test]
fn character_scale_pdf_transforms_glyph_width_and_preserves_origins_and_text() {
    let (normal, text) = transforms(100.0);
    assert_eq!(normal.len(), 2);
    for scale in [50.0, 80.0, 200.0] {
        let (scaled, actual_text) = transforms(scale);
        assert_eq!(actual_text, text);
        assert_eq!(scaled.len(), normal.len());
        let ratio = f64::from(scale) / 100.0;
        assert!((scaled[0][0] / normal[0][0] - ratio).abs() < 0.001, "scale={scale}, normal={normal:?}, scaled={scaled:?}");
        assert!((scaled[0][3] - normal[0][3]).abs() < 0.001);
        assert!((scaled[0][4] - normal[0][4]).abs() < 0.001);
        assert!((scaled[0][5] - normal[0][5]).abs() < 0.001);
        assert!((scaled[1][4] - scaled[0][4] - (normal[1][4] - normal[0][4]) * ratio).abs() < 0.01);
    }
}
