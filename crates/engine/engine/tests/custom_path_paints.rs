use std::io::Write;

use kition_doc_engine::{Session, io};

fn fixture(paths: &str) -> Session {
    painted(
        paths,
        r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="0000FF"/></a:solidFill></a:ln>"#,
    )
}

/// A 40 pt freeform at (20 pt, 20 pt) on a 100 pt page, painted by `paint` (its fill and line).
fn painted(paths: &str, paint: &str) -> Session {
    let xml = format!(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><w:body><w:p><w:r><w:drawing><wp:anchor>
<wp:positionH relativeFrom="page"><wp:posOffset>254000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>254000</wp:posOffset></wp:positionV><wp:extent cx="508000" cy="508000"/><wp:wrapNone/>
<a:graphic><a:graphicData><wps:wsp><wps:spPr><a:custGeom><a:pathLst>{paths}</a:pathLst></a:custGeom>{paint}</wps:spPr></wps:wsp></a:graphicData></a:graphic>
</wp:anchor></w:drawing></w:r></w:p><w:sectPr><w:pgSz w:w="2000" w:h="2000"/><w:pgMar w:top="200" w:bottom="200" w:left="200" w:right="200"/></w:sectPr></w:body></w:document>"#
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(xml.as_bytes()).unwrap();
    Session::new(io::open_bytes("paths.docx", &zip.finish().unwrap().into_inner()).unwrap())
}

fn check_repeated_saves(paths: &str, pixels: &[(u32, u32, [u8; 4])]) {
    let mut session = fixture(paths);
    for _ in 0..3 {
        let layout = session.export_layout();
        assert_eq!(layout.pages.len(), 1);
        let image = kition_doc_render::render_page(&session.doc, &layout.pages[0], 1.0, &Default::default());
        for &(x, y, expected) in pixels {
            assert_eq!(image.pixel(x, y), expected, "pixel ({x}, {y})");
        }
        let bytes = kition_doc_docx::write(&session.doc).unwrap();
        session = Session::new(io::open_bytes("saved.docx", &bytes).unwrap());
    }
}

const TRIANGLE: &str = r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="40" y="0"/></a:lnTo><a:lnTo><a:pt x="0" y="40"/></a:lnTo>"#;
const OUTER: &str = r#"<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="40" y="0"/></a:lnTo><a:lnTo><a:pt x="40" y="40"/></a:lnTo><a:lnTo><a:pt x="0" y="40"/></a:lnTo><a:close/>"#;
const INNER: &str = r#"<a:moveTo><a:pt x="10" y="10"/></a:moveTo><a:lnTo><a:pt x="10" y="30"/></a:lnTo><a:lnTo><a:pt x="30" y="30"/></a:lnTo><a:lnTo><a:pt x="30" y="10"/></a:lnTo><a:close/>"#;

#[test]
fn custom_path_paints_fill_an_open_contour_without_closing_its_stroke() {
    check_repeated_saves(&format!(r#"<a:path w="40" h="40">{TRIANGLE}</a:path>"#), &[(30, 30, [255, 0, 0, 255]), (19, 40, [255, 255, 255, 255])]);
}

#[test]
fn custom_path_paints_keep_closed_unfilled_outlines_closed() {
    check_repeated_saves(
        &format!(r#"<a:path w="40" h="40" fill="none">{TRIANGLE}<a:close/></a:path>"#),
        &[(30, 30, [255, 255, 255, 255]), (20, 40, [0, 0, 255, 255])],
    );
}

#[test]
fn custom_path_paints_honor_disabled_strokes() {
    check_repeated_saves(
        &format!(r#"<a:path w="40" h="40" fill="none" stroke="0">{TRIANGLE}<a:close/></a:path>"#),
        &[(40, 20, [255, 255, 255, 255])],
    );
}

#[test]
fn custom_path_paints_preserve_opposite_winding_holes_in_one_path() {
    check_repeated_saves(&format!(r#"<a:path w="40" h="40">{OUTER}{INNER}</a:path>"#), &[(25, 25, [255, 0, 0, 255]), (40, 40, [255, 255, 255, 255])]);
}

#[test]
fn custom_path_paints_do_not_merge_independent_path_fills() {
    check_repeated_saves(&format!(r#"<a:path w="40" h="40">{OUTER}</a:path><a:path w="40" h="40">{INNER}</a:path>"#), &[(40, 40, [255, 0, 0, 255])]);
}

#[test]
fn custom_path_paints_keep_transparent_strokes_after_saving() {
    use kition_doc_engine::doc::drawing::{Fill, Geom};
    use kition_doc_engine::doc::{InlineObject, Path, StoryRef};

    let mut session = fixture(&format!(r#"<a:path w="40" h="40" fill="none">{TRIANGLE}<a:close/></a:path>"#));
    let paragraph = session.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    let InlineObject::Shape { geometry: Geom::Custom { .. }, stroke, .. } = &mut paragraph.objects[0] else { panic!("freeform missing") };
    // The outline's opacity is its colour's alpha.
    let Some(Fill::Solid(c)) = &mut stroke.fill else { panic!("a solid outline") };
    *c = c.clone().with_alpha(0.5);
    for _ in 0..3 {
        let layout = session.export_layout();
        let image = kition_doc_render::render_page(&session.doc, &layout.pages[0], 1.0, &Default::default());
        assert_eq!(image.pixel(20, 40), [128, 128, 255, 255]);
        let bytes = kition_doc_docx::write(&session.doc).unwrap();
        session = Session::new(io::open_bytes("saved.docx", &bytes).unwrap());
    }
}

fn near(actual: [u8; 4], expected: [u8; 4]) -> bool {
    actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2)
}

#[test]
fn custom_path_paints_fill_at_their_colour_s_opacity() {
    let paint = r#"<a:solidFill><a:srgbClr val="FF0000"><a:alpha val="40000"/></a:srgbClr></a:solidFill><a:ln><a:noFill/></a:ln>"#;
    let mut session = painted(&format!(r#"<a:path w="40" h="40">{OUTER}</a:path>"#), paint);
    for _ in 0..3 {
        let layout = session.export_layout();
        let image = kition_doc_render::render_page(&session.doc, &layout.pages[0], 1.0, &Default::default());
        assert!(near(image.pixel(40, 40), [255, 153, 153, 255]), "{:?}", image.pixel(40, 40));
        let bytes = kition_doc_docx::write(&session.doc).unwrap();
        session = Session::new(io::open_bytes("saved.docx", &bytes).unwrap());
    }
}

#[test]
fn custom_path_paints_spread_a_gradient_over_the_shape_s_box() {
    // Red at the box's left edge to blue at its right; the path covers only the box's middle half.
    let paint = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="0" scaled="1"/></a:gradFill><a:ln><a:noFill/></a:ln>"#;
    let mut session = painted(&format!(r#"<a:path w="40" h="40">{INNER}</a:path>"#), paint);
    for _ in 0..3 {
        let layout = session.export_layout();
        let image = kition_doc_render::render_page(&session.doc, &layout.pages[0], 1.0, &Default::default());
        // A quarter of the way across the box, three quarters of the way across.
        let [r0, _, b0, _] = image.pixel(30, 40);
        let [r1, _, b1, _] = image.pixel(49, 40);
        assert!((175..=205).contains(&r0) && (50..=80).contains(&b0), "left of the path {:?}", image.pixel(30, 40));
        assert!((50..=80).contains(&r1) && (175..=205).contains(&b1), "right of the path {:?}", image.pixel(49, 40));
        let bytes = kition_doc_docx::write(&session.doc).unwrap();
        session = Session::new(io::open_bytes("saved.docx", &bytes).unwrap());
    }
}
