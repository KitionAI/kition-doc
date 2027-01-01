//! A picture is put in as wide as there is room for it: in the text, a column of it, or a table cell.

use kition_doc_engine::Session;
use kition_doc_engine::cmd::insert::base64_encode;
use kition_doc_engine::doc::section::Columns;
use kition_doc_engine::doc::{Block, Document, InlineObject, Path, Pos, StoryRef, Table};
use serde_json::json;

/// A white picture, 1200 by 600 pixels: 900 by 450 points.
fn wide() -> String {
    let mut bytes = Vec::new();
    image::GrayImage::new(1200, 600).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    base64_encode(&bytes)
}

fn size(doc: &Document, path: &Path) -> (f32, f32) {
    let p = doc.para(StoryRef::Body, path).unwrap();
    p.objects.iter().find_map(|o| if let InlineObject::Image { w, h, .. } = o { Some((*w, *h)) } else { None }).expect("a picture")
}

fn inserted(doc: Document, path: Path) -> (f32, f32) {
    let mut s = Session::new(doc);
    s.sel = kition_doc_engine::Selection::caret(Pos::new(StoryRef::Body, path.clone(), 0));
    s.run("image.insert", &json!({ "data": wide() })).unwrap();
    let (w, h) = size(&s.doc, &path);
    ((w * 100.0).round() / 100.0, (h * 100.0).round() / 100.0)
}

#[test]
fn an_inserted_picture_fits_its_cell_or_column() {
    let text = Document::from_text("One");
    let room = text.last_section.text_width();
    assert_eq!(inserted(text.clone(), Path::top(0)), (room, room / 2.0));
    let mut columns = text.clone();
    columns.last_section.columns = Columns { count: 2, space: 20.0, ..Columns::default() };
    let column = (room - 20.0) / 2.0;
    assert_eq!(inserted(columns, Path::top(0)), (column, column / 2.0));
    // The second cell spans the last two columns of 60 and 70 points, and has margins of 5 and 7 points.
    let mut table = Table::new(1, 2, 200.0);
    table.grid = vec![70.0, 60.0, 70.0];
    table.rows[0].cells[1].props.span = 2;
    table.rows[0].cells[1].props.insets = Some([0.0, 5.0, 0.0, 7.0]);
    let mut cells = text;
    cells.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
    assert_eq!(inserted(cells, Path(vec![0, 0, 1, 0])), (118.0, 59.0));
}

#[test]
fn a_picture_of_a_web_page_fits_its_cell() {
    let html = format!(
        r#"<p><img src="data:image/png;base64,{0}"></p><table><tr><td>One</td><td><img src="data:image/png;base64,{0}"></td></tr></table>"#,
        wide()
    );
    let doc = kition_doc_engine::io::open_file("page.html", html.as_bytes(), None).unwrap().doc;
    let room = doc.last_section.text_width();
    assert!((size(&doc, &Path::top(0)).0 - room.min(468.0)).abs() < 0.01, "{room}");
    let (at, t) = doc.body.iter().enumerate().find_map(|(i, b)| b.as_table().map(|t| (i, t))).expect("a table");
    let (w, h) = size(&doc, &Path(vec![u32::try_from(at).unwrap(), 0, 1, 0]));
    assert!(w <= t.grid[1] - 10.8 + 0.01 && w > 100.0 && (h * 2.0 - w).abs() < 0.01, "{w} {h} in {:?}", t.grid);
}
