//! Repeating sections and documents put in a control (`doc.forms.fields/rows-and-letterhead`):
//! a repeating section around table rows (or paragraphs) is a field of value kind `rows`, filled
//! with one item per object; a building block control around paragraphs is a field of value kind
//! `document`, which takes another `.docx` (letterhead insertion). The documents are built here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{Read, Write};
use std::sync::Arc;

use kition_doc_doc::{Block, Document, InlineObject, StoryRef};
use kition_doc_engine::{MemoryBlobs, Session};
use kition_doc_layout::{LayoutCache, LayoutOptions, Placed};
use serde_json::{Value, json};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W15: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn listed(s: &mut Session) -> Vec<Value> {
    run(s, "form.listFields", json!({}))["fields"].as_array().unwrap().clone()
}

fn field(s: &mut Session, name: &str) -> Value {
    listed(s).into_iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("no field {name}"))
}

fn body_text(s: &mut Session) -> String {
    run(s, "file.text", json!({}))["text"].as_str().unwrap().to_owned()
}

fn p(t: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>")
}

/// A plain text control named `tag` showing its placeholder.
fn text_field(tag: &str, id: u32) -> String {
    format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"{tag}\"/><w:id w:val=\"{id}\"/><w:showingPlcHdr/><w:text/></w:sdtPr><w:sdtContent><w:r><w:t>Enter text here.</w:t></w:r></w:sdtContent></w:sdt>"
    )
}

fn cell(content: &str, width: u32) -> String {
    format!("<w:tc><w:tcPr><w:tcW w:w=\"{width}\" w:type=\"dxa\"/></w:tcPr>{content}</w:tc>")
}

/// A package of `parts` (name, bytes).
fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn part(docx: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut out = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

fn document_xml(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:w15="{W15}" xmlns:wp="{WP}" xmlns:a="{A}" xmlns:pic="{PIC}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    )
}

/// A goods list: a header row, a repeating section of one item (a row with the fields `item`
/// and `price`), a total row with the field `total`; then a repeating section around a
/// paragraph with the field `party`.
fn goods_list() -> Vec<u8> {
    let item_row = format!(
        "<w:tr>{}{}</w:tr>",
        cell(&format!("<w:p>{}</w:p>", text_field("item", 302)), 4000),
        cell(&format!("<w:p>{}</w:p>", text_field("price", 303)), 2000)
    );
    let section = format!(
        "<w:sdt><w:sdtPr><w:alias w:val=\"Goods\"/><w:tag w:val=\"goods\"/><w:id w:val=\"300\"/><w15:repeatingSection/></w:sdtPr><w:sdtContent><w:sdt><w:sdtPr><w:id w:val=\"301\"/><w15:repeatingSectionItem/></w:sdtPr><w:sdtContent>{item_row}</w:sdtContent></w:sdt></w:sdtContent></w:sdt>"
    );
    let table = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr>{}{}</w:tr>{section}<w:tr>{}{}</w:tr></w:tbl>",
        cell(&p("Item"), 4000),
        cell(&p("Price"), 2000),
        cell(&p("Total"), 4000),
        cell(&format!("<w:p>{}</w:p>", text_field("total", 304)), 2000),
    );
    let parties = format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"parties\"/><w:id w:val=\"310\"/><w15:repeatingSection/></w:sdtPr><w:sdtContent><w:sdt><w:sdtPr><w:id w:val=\"311\"/><w15:repeatingSectionItem/></w:sdtPr><w:sdtContent><w:p><w:r><w:t xml:space=\"preserve\">Party: </w:t></w:r>{}</w:p></w:sdtContent></w:sdt></w:sdtContent></w:sdt>",
        text_field("party", 312)
    );
    let body = [p("Goods"), table, parties, p("End")].concat();
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    package(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("word/document.xml", document_xml(&body).as_bytes()),
    ])
}

fn goods_session() -> Session {
    Session::new(kition_doc_docx::read(&goods_list()).unwrap())
}

/// The texts of the table's rows, a row's cells joined by `|`.
fn table_rows(doc: &Document) -> Vec<String> {
    let Some(Block::Table(t)) = doc.body.iter().map(|b| &**b).find(|b| matches!(b, Block::Table(_))) else { panic!("no table") };
    t.rows
        .iter()
        .map(|r| {
            r.cells
                .iter()
                .map(|c| c.blocks.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect::<Vec<_>>().join("/"))
                .collect::<Vec<_>>()
                .join("|")
        })
        .collect()
}

fn items(n: usize) -> Value {
    Value::Array((1..=n).map(|k| json!({ "item": format!("Item {k}"), "price": format!("{k}.00") })).collect())
}

#[test]
fn a_repeating_section_is_a_field_of_rows_with_the_fields_of_an_item() {
    let mut s = goods_session();
    let fields = listed(&mut s);
    let names: Vec<&str> = fields.iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["goods", "total", "parties"], "the fields inside an item are the section's");
    let goods = &fields[0];
    assert_eq!(
        (goods["kind"].as_str(), goods["valueKind"].as_str(), goods["label"].as_str()),
        (Some("repeatingSection"), Some("rows"), Some("Goods"))
    );
    assert_eq!(goods["value"], json!([]), "one item with every field empty is no item");
    let inner: Vec<(&str, &str)> =
        goods["fields"].as_array().unwrap().iter().map(|f| (f["name"].as_str().unwrap(), f["valueKind"].as_str().unwrap())).collect();
    assert_eq!(inner, [("item", "text"), ("price", "text")]);
    assert!(goods["fields"][0].get("value").is_none());
    assert_eq!(field(&mut s, "parties")["fields"][0]["name"], "party");
}

#[test]
fn rows_are_made_one_per_item_five_one_and_none() {
    let mut s = goods_session();
    let r = run(&mut s, "form.fill", json!({ "values": { "goods": items(5), "total": "15.00" } }));
    assert_eq!(r["entered"], json!(["goods", "total"]), "{r}");
    assert_eq!(r["omitted"], json!(["parties"]));
    assert_eq!(r["rejected"], json!([]));
    assert_eq!(table_rows(&s.doc), ["Item|Price", "Item 1|1.00", "Item 2|2.00", "Item 3|3.00", "Item 4|4.00", "Item 5|5.00", "Total|15.00"]);
    assert_eq!(field(&mut s, "goods")["value"], items(5));
    // One undo step takes all of it back.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(table_rows(&s.doc), ["Item|Price", "Enter text here.|Enter text here.", "Total|Enter text here."]);
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(table_rows(&s.doc).len(), 7);
    // Filled again with one item: the other rows go.
    run(&mut s, "form.fill", json!({ "values": { "goods": items(1) } }));
    assert_eq!(table_rows(&s.doc), ["Item|Price", "Item 1|1.00", "Total|15.00"]);
    assert_eq!(field(&mut s, "goods")["value"], items(1));
    // No item: one row stays, its fields empty, and the value is an empty list.
    let r = run(&mut s, "form.fill", json!({ "values": { "goods": [] } }));
    assert_eq!(r["entered"], json!(["goods"]));
    assert_eq!(table_rows(&s.doc), ["Item|Price", "Enter text here.|Enter text here.", "Total|15.00"]);
    assert_eq!(field(&mut s, "goods")["value"], json!([]));
    // form.reset does the same.
    run(&mut s, "form.fill", json!({ "values": { "goods": items(3) } }));
    run(&mut s, "form.reset", json!({ "fields": ["goods"] }));
    assert_eq!(field(&mut s, "goods")["value"], json!([]));
    assert_eq!(table_rows(&s.doc).len(), 3);
}

#[test]
fn the_fields_inside_items_answer_in_the_receipt_by_their_place() {
    let mut s = goods_session();
    let r = run(
        &mut s,
        "form.fill",
        json!({ "values": { "goods": [
            { "item": "Chair", "price": "40.00", "colour": "red" },
            { "item": "Desk" },
            { "item": "Lamp", "price": 12 },
        ] } }),
    );
    assert_eq!(r["entered"], json!(["goods"]), "{r}");
    assert_eq!(r["unmatched"], json!(["goods[0].colour"]));
    assert_eq!(r["omitted"], json!(["goods[1].price", "total", "parties"]));
    assert_eq!(r["rejected"], json!([{ "name": "goods[2].price", "reason": "wrongKind" }]));
    assert_eq!(table_rows(&s.doc), ["Item|Price", "Chair|40.00", "Desk|Enter text here.", "Lamp|Enter text here.", "Total|Enter text here."]);
    assert_eq!(
        field(&mut s, "goods")["value"],
        json!([{ "item": "Chair", "price": "40.00" }, { "item": "Desk", "price": null }, { "item": "Lamp", "price": null }])
    );
    // Not a list, or a list of other than objects: the section is not touched.
    for wrong in [json!("Chair"), json!(["Chair"])] {
        let r = run(&mut s, "form.fill", json!({ "values": { "goods": wrong } }));
        assert_eq!(r["rejected"], json!([{ "name": "goods", "reason": "wrongKind" }]));
    }
    assert_eq!(table_rows(&s.doc).len(), 5);
}

#[test]
fn filled_rows_are_saved_and_filled_again() {
    let mut s = goods_session();
    run(&mut s, "form.fill", json!({ "values": { "goods": items(3), "parties": [{ "party": "Ada" }, { "party": "Grace" }] } }));
    let filled = listed(&mut s);
    let bytes = kition_doc_docx::write(&s.doc).unwrap();
    let xml = part(&bytes, "word/document.xml");
    assert_eq!(xml.matches("<w15:repeatingSectionItem").count(), 5, "three rows and two paragraphs, each an item");
    assert_eq!(xml.matches("<w15:repeatingSection/>").count() + xml.matches("<w15:repeatingSection>").count(), 2, "{xml}");
    let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
    assert_eq!(listed(&mut back), filled);
    assert_eq!(table_rows(&back.doc).len(), 5);
    // Opened again, the section is filled again.
    run(&mut back, "form.fill", json!({ "values": { "goods": items(2) } }));
    assert_eq!(table_rows(&back.doc), ["Item|Price", "Item 1|1.00", "Item 2|2.00", "Total|Enter text here."]);
}

#[test]
fn filled_rows_reach_another_session_through_the_document_model() {
    let mut a = goods_session();
    let mut b = Session::new(Document::new());
    b.open_snapshot(&a.snapshot().unwrap(), a.blobs().unwrap()).unwrap();
    assert_eq!(listed(&mut b), listed(&mut a), "the sections are in the KDM state");
    for n in [4, 2] {
        run(&mut a, "form.fill", json!({ "values": { "goods": items(n), "parties": [{ "party": "Ada" }, { "party": "Grace" }] } }));
        let since = b.version().unwrap();
        b.add_blobs(&a.blobs().unwrap()).unwrap();
        b.import_changes(&a.export_changes(&since).unwrap()).unwrap();
        assert_eq!(table_rows(&b.doc), table_rows(&a.doc));
        assert_eq!(listed(&mut b), listed(&mut a));
    }
}

#[test]
fn a_repeating_section_around_paragraphs_repeats_its_paragraphs() {
    let mut s = goods_session();
    run(&mut s, "form.fill", json!({ "values": { "parties": [{ "party": "Ada" }, { "party": "Grace" }, { "party": "Edsger" }] } }));
    let text = body_text(&mut s);
    assert!(text.contains("Party: Ada\nParty: Grace\nParty: Edsger\nEnd"), "{text}");
    assert_eq!(field(&mut s, "parties")["value"], json!([{ "party": "Ada" }, { "party": "Grace" }, { "party": "Edsger" }]));
    run(&mut s, "form.fill", json!({ "values": { "parties": [{ "party": "Ada" }] } }));
    assert!(body_text(&mut s).contains("Party: Ada\nEnd"));
}

#[test]
fn the_rows_made_lay_out_one_below_the_other() {
    let mut s = goods_session();
    run(&mut s, "form.fill", json!({ "values": { "goods": items(5) } }));
    let table = s.doc.body.iter().position(|b| matches!(**b, Block::Table(_))).unwrap() as u32;
    let layout = kition_doc_layout::layout(&s.doc, &mut LayoutCache::new(), &LayoutOptions::default());
    // The first cell's paragraph of each row: its row and where it is.
    let mut rows: Vec<(u32, f32)> = Vec::new();
    for page in &layout.pages {
        for item in &page.items {
            if let Placed::Lines { story: StoryRef::Body, path, y, .. } = item
                && path.0.len() == 4
                && path.0[0] == table
                && path.0[2] == 0
            {
                rows.push((path.0[1], *y));
            }
        }
    }
    rows.sort_by_key(|(r, _)| *r);
    assert_eq!(rows.iter().map(|(r, _)| *r).collect::<Vec<_>>(), (0..7).collect::<Vec<u32>>(), "every row is laid out: {rows:?}");
    assert!(rows.windows(2).all(|w| w[1].1 > w[0].1), "each row below the one before: {rows:?}");
}

/// A PNG of `w` × `h` pixels.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// A letterhead: a paragraph in its own style `RedHeader` (red, large, centred) and a paragraph
/// with a picture.
fn letterhead(picture: &[u8]) -> Vec<u8> {
    let drawing = format!(
        r#"<w:r><w:drawing><wp:inline><wp:extent cx="914400" cy="457200"/><wp:docPr id="1" name="Seal"/><a:graphic><a:graphicData uri="{PIC}"><pic:pic><pic:nvPicPr><pic:cNvPr id="1" name="seal.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    );
    let body = format!(
        "<w:p><w:pPr><w:pStyle w:val=\"RedHeader\"/></w:pPr><w:r><w:t>Office of Example</w:t></w:r></w:p><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>{drawing}</w:p>"
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:customStyle="1" w:styleId="RedHeader"><w:name w:val="Red Header"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/><w:color w:val="FF0000"/><w:sz w:val="44"/></w:rPr></w:style></w:styles>"#
    );
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/></Relationships>"#
    );
    package(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("word/document.xml", document_xml(&body).as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/media/image1.png", picture),
    ])
}

/// An official document: a building block control named `letterhead` around an empty paragraph
/// at the top, then its text.
fn official() -> Vec<u8> {
    let control = "<w:sdt><w:sdtPr><w:alias w:val=\"Letterhead\"/><w:tag w:val=\"letterhead\"/><w:id w:val=\"400\"/><w:docPartObj><w:docPartGallery w:val=\"Custom 1\"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p/></w:sdtContent></w:sdt>";
    let body = [control.to_owned(), p("To all departments"), p("Body text.")].concat();
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    package(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("word/document.xml", document_xml(&body).as_bytes()),
    ])
}

/// A session with `bytes` among its attachments; the reference to them.
fn with_asset(s: &mut Session, bytes: &[u8], mime: &str) -> Value {
    let hash = kdm_model::kition_kit::session::sha256_hex(bytes);
    let mut blobs = MemoryBlobs::default();
    blobs.0.insert(hash.clone(), Arc::from(bytes));
    s.add_blobs(&blobs).unwrap();
    json!({ "asset": format!("kition-asset:{hash}"), "mime": mime, "name": "letterhead.docx" })
}

/// The body's paragraphs: text, style, and whether a picture is in it.
fn paragraphs(doc: &Document) -> Vec<(String, Option<String>, bool)> {
    doc.body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| (p.text.replace('\u{FFFC}', ""), p.props.style.clone(), p.objects.iter().any(|o| matches!(o, InlineObject::Image { .. }))))
        .collect()
}

#[test]
fn a_document_in_a_control_brings_its_nested_stories() {
    use kition_doc_doc::drawing::{DrawingKind, rect};
    use kition_doc_doc::para::NoteKind;
    use kition_doc_doc::{CharProps, Paragraph, PartKind, Path, Pos, para_block};

    fn note(doc: &mut Document, at: Pos, words: &str) {
        let id = doc.add_part(PartKind::Footnote, vec![]);
        let mark = InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() };
        let mut p = Paragraph::with_text(words, CharProps::default());
        p.insert_object(0, mark.clone(), &CharProps::default()).unwrap();
        doc.set_story(StoryRef::Part(id), vec![para_block(p)]).unwrap();
        doc.insert_object(&at, mark, &CharProps::default()).unwrap();
    }

    let mut src = Document::from_text("From file");
    note(&mut src, Pos::body(0, 9), "Imported note");
    src.para_mut(StoryRef::Body, &Path::top(0)).unwrap().wrap.push(kition_doc_doc::Wrapper {
        id: 1,
        xml: format!(r#"<w:sdt xmlns:w="{W}"><w:sdtPr><w:id w:val="400"/></w:sdtPr></w:sdt>"#),
        content_control: Some(Box::new(kition_doc_doc::ContentControl { name: Some("inside".into()), ..Default::default() })),
    });
    let image = png(8, 8);
    let key = src.add_media(image.clone(), "png");
    let mut inside = Paragraph::with_text("Inside", CharProps::default());
    inside.insert_object(0, InlineObject::new_image(&key, 8.0, 8.0), &CharProps::default()).unwrap();
    for _ in 0..2 {
        let id = src.add_part(PartKind::TextBox, vec![para_block(inside)]);
        let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 90.0, 40.0);
        if let InlineObject::Shape { story, .. } = &mut shape {
            *story = Some(id);
        }
        inside = Paragraph::new();
        inside.insert_object(0, shape, &CharProps::default()).unwrap();
    }
    src.body.push(para_block(inside));
    let mut dst = kition_doc_docx::read(&official()).unwrap();
    note(&mut dst, Pos::body(1, 0), "Original note");
    let old = dst.add_media(png(4, 4), "png");
    dst.insert_object(&Pos::body(2, 0), InlineObject::new_image(&old, 4.0, 4.0), &CharProps::default()).unwrap();
    let mut s = Session::new(dst);
    let reference = with_asset(&mut s, &kition_doc_docx::write(&src).unwrap(), DOCX);
    run(&mut s, "form.fill", json!({ "values": { "letterhead": reference } }));
    let reopened = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
    for doc in [&s.doc, &reopened] {
        let wraps = &doc.para(StoryRef::Body, &Path::top(0)).unwrap().wrap;
        assert_eq!(wraps.len(), 2);
        assert_ne!(wraps[0].id, wraps[1].id);
        assert!(wraps[0].xml.contains(r#"<w:id w:val="400""#));
        assert!(!wraps[1].xml.contains(r#"<w:id w:val="400""#));
        let objects = |i| &doc.para(StoryRef::Body, &Path::top(i)).unwrap().objects;
        let mut ids = Vec::new();
        for (i, words) in [(0, "Imported note"), (2, "Original note")] {
            let InlineObject::NoteRef { id, .. } = objects(i)[0] else { panic!() };
            let p = doc.para(StoryRef::Part(id), &Path::top(0)).unwrap();
            assert_eq!(p.plain_text(), words);
            assert_eq!(p.objects[0], objects(i)[0]);
            ids.push(id);
        }
        assert_ne!(ids[0], ids[1]);
        let mut o = &objects(1)[0];
        for _ in 0..2 {
            o = &doc.para(StoryRef::Part(o.text_box().unwrap()), &Path::top(0)).unwrap().objects[0];
        }
        let InlineObject::Image { media, .. } = o else { panic!() };
        assert_eq!(doc.media[media].as_slice(), image);
        let InlineObject::Image { media, .. } = &objects(3)[0] else { panic!() };
        assert_eq!(doc.media[media].as_slice(), png(4, 4));
    }
}

#[test]
fn a_document_goes_in_a_control_with_its_style_and_picture() {
    let picture = png(60, 30);
    let mut s = Session::new(kition_doc_docx::read(&official()).unwrap());
    let f = field(&mut s, "letterhead");
    assert_eq!((f["kind"].as_str(), f["valueKind"].as_str(), f["label"].as_str()), (Some("documentPart"), Some("document"), Some("Letterhead")));
    assert!(f.get("value").is_none(), "a document has no value to read");
    let reference = with_asset(&mut s, &letterhead(&picture), DOCX);
    let r = run(&mut s, "form.fill", json!({ "values": { "letterhead": reference } }));
    assert_eq!(r["entered"], json!(["letterhead"]), "{r}");
    let expected = vec![
        ("Office of Example".to_owned(), Some("RedHeader".to_owned()), false),
        (String::new(), None, true),
        ("To all departments".to_owned(), None, false),
        ("Body text.".to_owned(), None, false),
    ];
    assert_eq!(paragraphs(&s.doc), expected, "the letterhead is at the top, in its style, with its picture");
    assert!(s.doc.styles.get("RedHeader").is_some(), "its style comes with it");
    assert!(s.doc.media.values().any(|m| m.as_slice() == picture.as_slice()), "and its picture");
    // Laid out at the top of the first page, above the text.
    let layout = kition_doc_layout::layout(&s.doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let y = |index: u32| {
        layout.pages[0]
            .items
            .iter()
            .find_map(|i| match i {
                Placed::Lines { story: StoryRef::Body, path, y, .. } if path.0 == [index] => Some(*y),
                _ => None,
            })
            .unwrap_or_else(|| panic!("paragraph {index} is not on the first page"))
    };
    assert!(y(0) < y(1) && y(1) < y(2), "letterhead, picture, then the text");
    // Saved and opened again: the same paragraphs, the style and the picture in the file, the
    // control still there and filled again in place (not twice).
    let bytes = kition_doc_docx::write(&s.doc).unwrap();
    let styles = part(&bytes, "word/styles.xml");
    assert!(styles.contains("w:styleId=\"RedHeader\"") && styles.contains("FF0000"), "{styles}");
    let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
    assert_eq!(paragraphs(&back.doc), expected);
    assert!(back.doc.media.values().any(|m| m.as_slice() == picture.as_slice()));
    assert_eq!(field(&mut back, "letterhead")["valueKind"], "document");
    let reference = with_asset(&mut back, &letterhead(&picture), DOCX);
    run(&mut back, "form.fill", json!({ "values": { "letterhead": reference } }));
    assert_eq!(paragraphs(&back.doc), expected);
    // Undone, the empty control comes back.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(body_text(&mut s), "\nTo all departments\nBody text.");
}

#[test]
fn a_document_field_refuses_other_values() {
    let mut s = Session::new(kition_doc_docx::read(&official()).unwrap());
    let picture = png(4, 4);
    let image = with_asset(&mut s, &picture, "image/png");
    let not_a_docx = with_asset(&mut s, b"not a package", DOCX);
    let missing = json!({ "asset": format!("kition-asset:{}", "0".repeat(64)), "mime": DOCX });
    for (value, reason) in [(json!("letterhead.docx"), "wrongKind"), (image, "wrongKind"), (not_a_docx, "wrongKind"), (missing, "missingAsset")] {
        let r = run(&mut s, "form.fill", json!({ "values": { "letterhead": value } }));
        assert_eq!(r["rejected"], json!([{ "name": "letterhead", "reason": reason }]), "{r}");
    }
    assert_eq!(body_text(&mut s), "\nTo all departments\nBody text.");
}

#[test]
fn a_document_field_is_added_around_paragraphs() {
    let mut s = Session::new(Document::new());
    let r = run(&mut s, "form.addField", json!({ "kind": "documentPart", "name": "letterhead" }));
    assert_eq!(r["field"], "letterhead");
    let f = field(&mut s, "letterhead");
    assert_eq!((f["kind"].as_str(), f["valueKind"].as_str()), (Some("documentPart"), Some("document")));
    let reference = with_asset(&mut s, &letterhead(&png(8, 8)), DOCX);
    run(&mut s, "form.fill", json!({ "values": { "letterhead": reference } }));
    assert!(body_text(&mut s).starts_with("Office of Example"));
    let mut back = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
    assert_eq!(field(&mut back, "letterhead")["kind"], "documentPart");
}

/// A rich text control named `clause` around a paragraph, with the field `party` in it.
fn clause(id: u32) -> String {
    format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"clause\"/><w:id w:val=\"{id}\"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t xml:space=\"preserve\">Between us and </w:t></w:r>{}</w:p></w:sdtContent></w:sdt>",
        text_field("party", id + 1)
    )
}

fn session_of(body: &str) -> Session {
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let docx = package(&[
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("word/document.xml", document_xml(body).as_bytes()),
    ]);
    Session::new(kition_doc_docx::read(&docx).unwrap())
}

/// A field inside another one is filled in alone. A value for both would take the inner one away
/// before it is written: the error names the two, and nothing is written.
#[test]
fn a_field_inside_a_field_is_filled_alone_and_both_at_once_are_refused() {
    let mut s = session_of(&[clause(320), p("End")].concat());
    let names: Vec<Value> = listed(&mut s).iter().map(|f| f["name"].clone()).collect();
    assert_eq!(names, ["clause", "party"]);
    let error = s.run("form.fill", &json!({ "values": { "party": "Ada", "clause": "None" } })).unwrap_err().to_string();
    assert!(error.contains("\"party\" is inside the field \"clause\""), "{error}");
    assert_eq!(body_text(&mut s).lines().next(), Some("Between us and Enter text here."));

    let r = run(&mut s, "form.fill", json!({ "values": { "party": "Ada" } }));
    assert_eq!((&r["entered"], &r["omitted"]), (&json!(["party"]), &json!(["clause"])));
    assert_eq!(body_text(&mut s).lines().next(), Some("Between us and Ada"));
    // Every field back to no value: the inner one, in the text around it.
    run(&mut s, "form.reset", json!({}));
    assert_eq!(field(&mut s, "party")["value"], json!(null));
    assert!(body_text(&mut s).starts_with("Between us and "));
    // The outer one alone: its value takes the place of all in it.
    run(&mut s, "form.fill", json!({ "values": { "clause": "None" } }));
    assert_eq!(body_text(&mut s).lines().next(), Some("None"));
}

/// The same inside a repeating section's items, whose fields without a value are emptied.
#[test]
fn an_item_with_a_field_inside_a_field_is_filled() {
    let section = format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"parties\"/><w:id w:val=\"330\"/><w15:repeatingSection/></w:sdtPr><w:sdtContent><w:sdt><w:sdtPr><w:id w:val=\"331\"/><w15:repeatingSectionItem/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt></w:sdtContent></w:sdt>",
        clause(332)
    );
    let mut s = session_of(&[section, p("End")].concat());
    let r = run(&mut s, "form.fill", json!({ "values": { "parties": [{ "party": "Ada" }, { "clause": "None" }, {}] } }));
    assert_eq!(r["entered"], json!(["parties"]), "{r}");
    assert_eq!(body_text(&mut s).lines().take(3).collect::<Vec<_>>(), ["Between us and Ada", "None", "Between us and Enter text here."]);
    let both = json!({ "values": { "parties": [{ "party": "Ada", "clause": "None" }] } });
    let error = s.run("form.fill", &both).unwrap_err().to_string();
    assert!(error.contains("\"party\"") && error.contains("\"clause\""), "{error}");
}

/// Emptying a field around another one would take the inner one away, so it stays: a read-only one
/// with its value, and one that was not named.
#[test]
fn emptying_a_field_keeps_the_fields_in_it() {
    let mut s = session_of(&[clause(320), p("End")].concat());
    let text = |s: &mut Session| body_text(s).lines().next().unwrap().to_owned();
    run(&mut s, "form.fill", json!({ "values": { "party": "Ada" } }));
    let alone = json!({ "fields": ["clause"] });
    let error = s.run("form.reset", &alone).unwrap_err().to_string();
    assert!(error.contains("\"clause\" holds the field \"party\""), "{error}");
    assert_eq!(text(&mut s), "Between us and Ada");

    run(&mut s, "form.setProps", json!({ "field": "party", "readOnly": true }));
    assert_eq!(run(&mut s, "form.reset", json!({}))["fields"], json!([]));
    assert!(s.run("form.reset", &alone).is_err());
    let r = run(&mut s, "form.fill", json!({ "values": { "clause": "None" } }));
    assert_eq!(r["rejected"], json!([{ "name": "clause", "reason": "locked" }]), "{r}");
    assert_eq!((text(&mut s).as_str(), &field(&mut s, "party")["value"]), ("Between us and Ada", &json!("Ada")));

    run(&mut s, "form.setProps", json!({ "field": "party", "readOnly": false }));
    assert_eq!(run(&mut s, "form.reset", json!({ "fields": ["clause", "party"] }))["fields"], json!(["party"]));
    assert_eq!(text(&mut s), "Between us and Enter text here.");
}

/// The same in a repeating section's items: a read-only field in a field keeps its value.
#[test]
fn an_item_keeps_a_read_only_field_inside_a_field() {
    let open = "<w:tag w:val=\"party\"/>";
    let closed = clause(332)
        .replace(open, &format!("{open}<w:lock w:val=\"contentLocked\"/>"))
        .replace("<w:showingPlcHdr/>", "")
        .replace("Enter text here.", "Ada");
    let section = format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"parties\"/><w:id w:val=\"330\"/><w15:repeatingSection/></w:sdtPr><w:sdtContent><w:sdt><w:sdtPr><w:id w:val=\"331\"/><w15:repeatingSectionItem/></w:sdtPr><w:sdtContent>{closed}</w:sdtContent></w:sdt></w:sdtContent></w:sdt>"
    );
    let mut s = session_of(&[section, p("End")].concat());
    assert_eq!(run(&mut s, "form.reset", json!({}))["fields"], json!(["parties"]));
    assert_eq!(body_text(&mut s).lines().next(), Some("Between us and Ada"));
    let r = run(&mut s, "form.fill", json!({ "values": { "parties": [{}, { "clause": "None" }] } }));
    assert_eq!(r["rejected"], json!([{ "name": "parties[1].clause", "reason": "locked" }]), "{r}");
    assert_eq!(body_text(&mut s).lines().take(2).collect::<Vec<_>>(), ["Between us and Ada", "Between us and Ada"]);
}

/// A repeating section `parties` with these items, from control `id` on: around paragraphs, or
/// around the rows of a table.
fn parties(id: u32, items: &[String], rows: bool) -> String {
    let items = items.iter().enumerate().map(|(k, content)| {
        let content = if rows { format!("<w:tr>{}</w:tr>", cell(content, 6000)) } else { content.clone() };
        let item = id + 1 + k as u32;
        format!("<w:sdt><w:sdtPr><w:id w:val=\"{item}\"/><w15:repeatingSectionItem/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>")
    });
    let section = format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"parties\"/><w:id w:val=\"{id}\"/><w15:repeatingSection/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>",
        items.collect::<String>()
    );
    if rows { format!("<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"6000\"/></w:tblGrid>{section}</w:tbl>") } else { section }
}

/// The items are made anew as copies of the first, so a read-only value only a later one has would
/// go or be written over: the section is refused with the field's name, and stays as it is.
#[test]
fn a_section_keeps_the_items_that_hold_read_only_values_of_their_own() {
    let line = |id: u32, name: &str| {
        let party = text_field("party", id).replace("<w:showingPlcHdr/>", "<w:lock w:val=\"contentLocked\"/>").replace("Enter text here.", name);
        format!("<w:p>{party}{}</w:p>", text_field("note", id + 1).replace("<w:showingPlcHdr/>", "").replace("Enter text here.", ", buyer"))
    };
    for rows in [false, true] {
        let mut s = session_of(&[parties(340, &[line(350, "Ada"), line(360, "Grace")], rows), p("End")].concat());
        let text = body_text(&mut s);
        assert!(text.contains("Ada, buyer") && text.contains("Grace, buyer"), "{text}");
        for given in [json!([{}, {}]), json!([{ "note": ", seller" }]), json!([])] {
            let r = run(&mut s, "form.fill", json!({ "values": { "parties": given } }));
            let refused = json!([{ "name": "parties[1].party", "reason": "locked" }, { "name": "parties", "reason": "locked" }]);
            assert_eq!((&r["entered"], &r["rejected"]), (&json!([]), &refused), "{given}");
        }
        assert_eq!(run(&mut s, "form.reset", json!({}))["fields"], json!([]));
        let error = s.run("form.reset", &json!({ "fields": ["parties"] })).unwrap_err().to_string();
        assert!(error.contains("\"parties[1].party\" is locked"), "{error}");
        assert_eq!(body_text(&mut s), text, "rows {rows}");

        // The first item's value is in every new one: nothing goes.
        let mut s = session_of(&[parties(340, &[line(350, "Ada"), line(360, "Ada")], rows), p("End")].concat());
        let r = run(&mut s, "form.fill", json!({ "values": { "parties": [{ "note": ", seller" }, {}, {}] } }));
        assert_eq!((&r["entered"], &r["rejected"]), (&json!(["parties"]), &json!([])), "{r}");
        let text = body_text(&mut s);
        assert_eq!((text.matches("Ada").count(), text.matches("Ada, seller").count()), (3, 1), "{text}");
        assert_eq!(run(&mut s, "form.reset", json!({}))["fields"], json!(["parties"]));
        assert_eq!(body_text(&mut s).matches("Ada").count(), 1);
    }
}

/// Read-only text around a field is the same in every item, whatever is filled in there.
#[test]
fn items_with_read_only_text_around_a_field_are_filled_again() {
    let open = "<w:tag w:val=\"clause\"/>";
    let closed = clause(350).replace(open, &format!("{open}<w:lock w:val=\"contentLocked\"/>"));
    let mut s = session_of(&[parties(340, &[closed], false), p("End")].concat());
    run(&mut s, "form.fill", json!({ "values": { "parties": [{ "party": "Ada" }, { "party": "Grace" }] } }));
    assert_eq!(body_text(&mut s).lines().take(2).collect::<Vec<_>>(), ["Between us and Ada", "Between us and Grace"]);
    let r = run(&mut s, "form.fill", json!({ "values": { "parties": [{ "party": "Lin" }] } }));
    assert_eq!(r["entered"], json!(["parties"]), "{r}");
    assert_eq!(body_text(&mut s), "Between us and Lin\nEnd");
}

#[test]
fn repeated_stories_belong_to_one_item_or_letter() {
    use std::collections::HashSet;

    use kition_doc_doc::drawing::{DrawingKind, rect};
    use kition_doc_doc::para::NoteKind;
    use kition_doc_doc::{CharProps, Comment, Paragraph, PartKind, Path, para_block};

    for rows in [Some(true), Some(false), None] {
        let content = format!("{}<w:p>{}</w:p>", p("fixed"), text_field("party", 7));
        let mut s = match rows {
            Some(table) => session_of(&parties(100, &[content], table)),
            None => Session::new(Document::from_text("fixed")),
        };
        let doc = &mut s.doc;
        let text = |words| vec![para_block(Paragraph::with_text(words, CharProps::default()))];
        let part = doc.add_part(PartKind::Comment, text("question"));
        doc.comments.insert(4, Comment { part, author: "Ann".into(), ..Default::default() });
        let reply = doc.add_part(PartKind::Comment, text("answer"));
        doc.comments.insert(5, Comment { part: reply, parent: Some(4), author: "Bo".into(), ..Default::default() });
        let mut objects = vec![InlineObject::CommentEnd { id: 4 }, InlineObject::BookmarkStart { name: "Place".into() }];
        for (kind, part) in [(NoteKind::Footnote, PartKind::Footnote), (NoteKind::Endnote, PartKind::Endnote)] {
            let id = doc.add_part(part, text("note"));
            objects.push(InlineObject::NoteRef { kind, id, custom: String::new() });
        }
        let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 90.0, 40.0);
        if let InlineObject::Shape { story, .. } = &mut shape {
            *story = Some(doc.add_part(PartKind::TextBox, text("box")));
        }
        objects.push(shape);
        objects.push(InlineObject::new_image(&doc.add_media(png(8, 8), "png"), 8.0, 8.0));
        objects.push(InlineObject::BookmarkEnd { name: "Place".into() });
        objects.push(InlineObject::Field { instr: "REF Place".into(), result: "link".into(), locked: false, code_runs: vec![], code_fields: vec![] });
        let path = doc.para_paths(StoryRef::Body).into_iter().find(|path| doc.para(StoryRef::Body, path).unwrap().plain_text() == "fixed").unwrap();
        let para = doc.para_mut(StoryRef::Body, &path).unwrap();
        para.insert_object(0, InlineObject::CommentStart { id: 4 }, &CharProps::default()).unwrap();
        for o in objects {
            para.insert_object(para.len(), o, &CharProps::default()).unwrap();
        }
        doc.assign_object_ids();
        let people = json!([{"party":"Ada"},{"party":"Grace"},{"party":"Lin"}]);
        if rows.is_some() {
            run(&mut s, "form.fill", json!({"values":{"parties":people}}));
            let shown = body_text(&mut s);
            assert!(shown.contains("Ada") && shown.contains("Grace") && shown.contains("Lin"), "{shown}");
        } else {
            run(&mut s, "mailMerge.recipients", json!({"rows":people}));
            run(&mut s, "mailMerge.finish", json!({}));
        }
        let mut parts = HashSet::new();
        let mut drawings = HashSet::new();
        let mut names = HashSet::new();
        let mut comments = HashSet::new();
        for path in s.doc.para_paths(StoryRef::Body) {
            let para = s.doc.para(StoryRef::Body, &path).unwrap();
            for o in &para.objects {
                match o {
                    InlineObject::NoteRef { id, .. } | InlineObject::Shape { story: Some(id), .. } => assert!(parts.insert(*id)),
                    InlineObject::CommentStart { id } => {
                        assert!(comments.insert(*id));
                        assert!(parts.insert(s.doc.comments[id].part));
                        let reply = s.doc.comments.values().find(|c| c.parent == Some(*id)).unwrap();
                        assert!(parts.insert(reply.part));
                        assert!(para.objects.contains(&InlineObject::CommentEnd { id: *id }));
                    }
                    InlineObject::BookmarkStart { name } => {
                        assert!(names.insert(name.clone()));
                        assert!(para.objects.contains(&InlineObject::BookmarkEnd { name: name.clone() }));
                        assert!(para.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if instr == &format!("REF {name}"))));
                    }
                    _ => {}
                }
                if let Some(uid) = o.tool_uid() {
                    assert!(uid != 0 && drawings.insert(uid));
                }
            }
        }
        assert_eq!((parts.len(), drawings.len(), names.len(), comments.len()), (15, 6, 3, 3));
        for id in parts {
            let p = s.doc.para_mut(StoryRef::Part(id), &Path::top(0)).unwrap();
            assert!(matches!(p.plain_text().as_str(), "note" | "box" | "question" | "answer"));
            p.insert_text(0, &format!("edited {id} "), &CharProps::default()).unwrap();
        }
        let back = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(back.comments.len(), 6);
        let edited: HashSet<_> = back.parts.keys().map(|&id| back.plain_text(StoryRef::Part(id))).filter(|t| t.contains("edited ")).collect();
        assert_eq!(edited.len(), 15);
    }
}

#[test]
fn repeated_stories_leave_the_letter_in_place_if_the_merge_would_stop_early() {
    let mut s = Session::new(Document::from_text("Hello\nOne\nTwo"));
    s.merge.headers = vec!["Name".into()];
    s.merge.rows = vec![vec!["Ada".into()]; 66_668];
    let before = s.doc.clone();
    let err = s.run("mailMerge.finish", &json!({})).unwrap_err();
    assert!(err.to_string().contains("200000"), "{err}");
    assert_eq!(s.doc, before);
}

#[test]
fn refilling_keeps_only_the_remaining_box_thread() {
    use kition_doc_doc::drawing::{DrawingKind, rect};
    use kition_doc_doc::{Comment, Paragraph, PartKind, Pos, para_block};

    for rows in [false, true] {
        let content = format!("{}<w:p>{}</w:p>", p("fixed"), text_field("party", 7));
        let mut s = session_of(&parties(100, &[content], rows));
        let doc = &mut s.doc;
        for (id, parent, words) in [(4, None, "question"), (5, Some(4), "answer")] {
            let part = doc.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text(words, Default::default()))]);
            doc.comments.insert(id, Comment { part, parent, author: "Ann".into(), ..Default::default() });
        }
        let mut text = Paragraph::with_text("box", Default::default());
        text.insert_object(text.len(), InlineObject::CommentEnd { id: 4 }, &Default::default()).unwrap();
        text.insert_object(0, InlineObject::CommentStart { id: 4 }, &Default::default()).unwrap();
        let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 90.0, 40.0);
        if let InlineObject::Shape { story, .. } = &mut shape {
            *story = Some(doc.add_part(PartKind::TextBox, vec![para_block(text)]));
        }
        let path = doc.para_paths(StoryRef::Body).into_iter().next().unwrap();
        doc.insert_object(&Pos::new(StoryRef::Body, path, 0), shape, &Default::default()).unwrap();
        run(&mut s, "form.fill", json!({"values":{"parties":[{"party":"Ada"},{"party":"Lin"}]}}));
        assert_eq!(s.doc.comments.len(), 4);
        run(&mut s, "form.fill", json!({"values":{"parties":[{"party":"Ada"}]}}));
        assert_eq!(s.doc.comments.len(), 2);
        assert_eq!(s.doc.comments[&5].parent, Some(4));
        assert_eq!(s.doc.parts.values().filter(|part| part.kind == PartKind::TextBox).count(), 1);
        let back = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(back.comments.len(), 2);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.comments.len(), 4);
    }
}
