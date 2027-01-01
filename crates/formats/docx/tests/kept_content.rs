//! What a file says of its content that the document model does not hold is written back where it
//! was (files written for these tests from the spec): form fields' data, phonetic guides, linked
//! pictures, links' tips, permission ranges, other files' content, tracked rows and cells,
//! pictures a field shows, note options and embedded fonts.

use std::io::{Read, Write};

use kition_doc_doc::{Block, Document, InlineObject, Paragraph};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math""#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

/// A package with `body`, the document's relationships (id, type, target, external) and more parts.
fn package(body: &str, rels: &[(&str, &str, &str, bool)], extra: &[(&str, &[u8])]) -> Vec<u8> {
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{body}</w:body></w:document>"#);
    let rels: String = rels
        .iter()
        .map(|(id, kind, target, external)| {
            let mode = if *external { r#" TargetMode="External""# } else { "" };
            format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"{mode}/>"#)
        })
        .collect();
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
    );
    let mut entries: Vec<(&str, &[u8])> =
        vec![("_rels/.rels", ROOT_RELS.as_bytes()), ("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", rels.as_bytes())];
    entries.extend(extra);
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn bytes_of(package: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut s = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut s).unwrap();
    Some(s)
}

fn part(package: &[u8], name: &str) -> String {
    String::from_utf8(bytes_of(package, name).unwrap_or_else(|| panic!("no part {name}"))).unwrap()
}

/// `body` read and written: the document, and the written package; what it reads as again is the
/// same document.
fn round_trip(bytes: &[u8]) -> (Document, Vec<u8>) {
    let doc = kition_doc_docx::read(bytes).unwrap();
    let written = kition_doc_docx::write(&doc).unwrap();
    let again = kition_doc_docx::write(&kition_doc_docx::read(&written).unwrap()).unwrap();
    assert_eq!(part(&again, "word/document.xml"), part(&written, "word/document.xml"), "a second save writes the same");
    (doc, written)
}

/// `body` written back.
fn body(body: &str) -> (Document, String) {
    let (doc, written) = round_trip(&package(body, &[], &[]));
    (doc, part(&written, "word/document.xml"))
}

fn has(xml: &str, piece: &str) {
    assert!(xml.contains(piece), "missing {piece}\nin {xml}");
}

/// Where the relationship `id` of the document leads.
fn target(written: &[u8], id: &str) -> String {
    let rels = part(written, "word/_rels/document.xml.rels");
    let at = rels.find(&format!(r#"Id="{id}""#)).unwrap_or_else(|| panic!("no {id} in {rels}"));
    let rest = &rels[at..];
    rest[rest.find(r#"Target=""#).unwrap() + 8..].split('"').next().unwrap().to_string()
}

/// The value of `attr` in the first `element` of `xml`.
fn attr(xml: &str, element: &str, attr: &str) -> String {
    let at = xml.find(&format!("<{element} ")).unwrap_or_else(|| panic!("no {element} in {xml}"));
    let tag = xml[at..].split('>').next().unwrap();
    let from = tag.find(&format!(r#" {attr}=""#)).unwrap_or_else(|| panic!("no {attr} in {tag}")) + attr.len() + 3;
    tag[from..].split('"').next().unwrap().to_string()
}

fn first(doc: &mut Document) -> &mut Paragraph {
    match std::sync::Arc::make_mut(&mut doc.body[0]) {
        Block::Para(p) => p,
        Block::Table(_) => panic!("a table"),
    }
}

fn run(inner: &str) -> String {
    format!("<w:r>{inner}</w:r>")
}

fn field(begin: &str, code: &str, result: &str) -> String {
    [
        run(begin),
        run(&format!(r#"<w:instrText xml:space="preserve"> {code} </w:instrText>"#)),
        run(r#"<w:fldChar w:fldCharType="separate"/>"#),
        result.to_string(),
        run(r#"<w:fldChar w:fldCharType="end"/>"#),
    ]
    .concat()
}

#[test]
fn a_form_field_keeps_what_it_is() {
    let text = r#"<w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="Name"/><w:enabled/><w:calcOnExit w:val="0"/><w:statusText w:type="text" w:val="Your &quot;full&quot; name"/><w:textInput><w:default w:val="Jane"/><w:maxLength w:val="40"/></w:textInput></w:ffData></w:fldChar>"#;
    let check = r#"<w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="Agree"/><w:enabled/><w:checkBox><w:sizeAuto/><w:default w:val="0"/><w:checked/></w:checkBox></w:ffData></w:fldChar>"#;
    let list = r#"<w:fldChar w:fldCharType="begin"><w:ffData><w:name w:val="Size"/><w:enabled/><w:ddList><w:result w:val="1"/><w:listEntry w:val="S"/><w:listEntry w:val="M"/></w:ddList></w:ffData></w:fldChar>"#;
    let bytes = format!(
        "<w:p>{}{}{}{}</w:p>",
        field(text, "FORMTEXT", &run("<w:t>Jane</w:t>")),
        run("<w:t> agrees </w:t>"),
        field(check, "FORMCHECKBOX", ""),
        field(list, "FORMDROPDOWN", "")
    );
    let (mut doc, xml) = body(&bytes);
    for begin in [text, check, list] {
        has(&xml, begin);
    }
    // Text typed after a field is not the field's.
    let p = first(&mut doc);
    let end = p.len();
    let props = p.continuing_props(end);
    assert!(props.sdt.is_empty(), "{props:?}");
    p.insert_text(end, "x", &props).unwrap();
    let xml = part(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml");
    assert_eq!(xml.matches("<w:ffData>").count(), 3, "{xml}");
}

#[test]
fn an_add_ins_field_keeps_its_data() {
    // A citation as reference managers save it: the data in a field nested in the code.
    let data = r#"<w:fldChar w:fldCharType="begin"><w:fldData xml:space="preserve">PEVuZE5vdGU+</w:fldData></w:fldChar>"#;
    let nested =
        [run(data), run(r#"<w:instrText xml:space="preserve"> ADDIN EN.CITE.DATA </w:instrText>"#), run(r#"<w:fldChar w:fldCharType="end"/>"#)]
            .concat();
    let cite = [
        run(data),
        run(r#"<w:instrText xml:space="preserve"> ADDIN EN.CITE </w:instrText>"#),
        nested,
        run(r#"<w:fldChar w:fldCharType="separate"/>"#),
        run("<w:t>(Doe, 2020)</w:t>"),
        run(r#"<w:fldChar w:fldCharType="end"/>"#),
    ]
    .concat();
    let simple = r#"<w:fldSimple w:instr=" AUTHOR "><w:fldData xml:space="preserve">QUJD</w:fldData><w:r><w:t>me</w:t></w:r></w:fldSimple>"#;
    let (_, xml) = body(&format!("<w:p>{cite}{simple}</w:p>"));
    assert_eq!(xml.matches(data).count(), 2, "{xml}");
    has(&xml, "ADDIN EN.CITE.DATA");
    has(&xml, r#"<w:fldData xml:space="preserve">QUJD</w:fldData>"#);
    // The nested field stands in the code, before the outer one's result.
    let order: Vec<usize> = ["ADDIN EN.CITE ", "ADDIN EN.CITE.DATA", "(Doe, 2020)"].iter().map(|s| xml.find(s).unwrap()).collect();
    assert!(order.is_sorted(), "{order:?} {xml}");
    assert_eq!(xml.matches(r#"w:fldCharType="begin""#).count(), xml.matches(r#"w:fldCharType="end""#).count(), "{xml}");
}

const GUIDE: &str = r#"<w:rubyPr><w:rubyAlign w:val="distributeSpace"/><w:hps w:val="10"/><w:hpsRaise w:val="18"/><w:hpsBaseText w:val="21"/><w:lid w:val="ja-JP"/></w:rubyPr><w:rt><w:r><w:rPr><w:sz w:val="10"/></w:rPr><w:t>とう</w:t></w:r></w:rt>"#;

fn guided() -> String {
    format!(
        r#"<w:p><w:r><w:t>a</w:t></w:r><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:ruby>{GUIDE}<w:rubyBase><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:t>東京</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:t>b</w:t></w:r></w:p>"#
    )
}

#[test]
fn a_phonetic_guide_stays_over_its_text() {
    let (doc, xml) = body(&guided());
    let ruby = format!(
        r#"<w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:ruby>{GUIDE}<w:rubyBase><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:t>東京</w:t></w:r></w:rubyBase></w:ruby></w:r>"#
    );
    has(&xml, &ruby);
    assert_eq!(doc.body[0].as_para().unwrap().text, "a東京b");
    // Typed after the base it is beside the guide, inside the base under it.
    let mut edited = doc.clone();
    let p = first(&mut edited);
    let (inside, after) = ("a東".len(), "a東京".len());
    let props = p.continuing_props(after);
    p.insert_text(after, "!", &props).unwrap();
    let props = p.continuing_props(inside);
    p.insert_text(inside, "・", &props).unwrap();
    let xml = part(&kition_doc_docx::write(&edited).unwrap(), "word/document.xml");
    has(&xml, r#"<w:t>東・京</w:t></w:r></w:rubyBase></w:ruby></w:r><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:t>!</w:t></w:r>"#);
    // A deleted base, tracked: the guide goes with it.
    let tracked = guided()
        .replace(
            r#"<w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:ruby>"#,
            r#"<w:del w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:ruby>"#,
        )
        .replace("</w:ruby></w:r>", "</w:ruby></w:r></w:del>")
        .replace("<w:t>東京</w:t>", "<w:delText>東京</w:delText>");
    let (_, xml) = body(&tracked);
    has(&xml, r#"w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:ruby>"#);
    has(&xml, r#"<w:delText>東京</w:delText></w:r></w:rubyBase></w:ruby></w:r></w:del>"#);
    assert_eq!(xml.matches("<w:del ").count(), 1, "{xml}");
}

#[test]
fn an_emphasis_mark_and_other_unmodelled_looks_stay() {
    let props = r#"<w:rPr><w:b/><w:bCs/><w:snapToGrid w:val="0"/><w:vanish/><w:webHidden/><w:u w:val="single"/><w:effect w:val="shimmer"/><w:em w:val="dot"/><w:lang w:val="en-US"/><w:specVanish/><w14:ligatures w14:val="all"/></w:rPr>"#;
    let (doc, xml) = body(&format!("<w:p><w:r>{props}<w:t>marked</w:t></w:r><w:r><w:t> plain</w:t></w:r></w:p>"));
    has(&xml, props);
    // Clearing the formatting clears them too.
    let mut cleared = doc;
    let p = first(&mut cleared);
    p.format(0, 6, &|props| *props = props.cleared()).unwrap();
    let xml = part(&kition_doc_docx::write(&cleared).unwrap(), "word/document.xml");
    assert!(!xml.contains("w:em ") && !xml.contains("w:effect"), "{xml}");
}

fn picture(blip: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:inline><wp:extent cx="914400" cy="457200"/><wp:docPr id="3" name="Picture 3" descr="Chart"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="live.png"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>{blip}<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n stand-in";

#[test]
fn a_linked_picture_keeps_its_place_and_address() {
    let address = "file:///C:/figures/live.png";
    let linked = package(&format!("<w:p>{}</w:p>", picture(r#"<a:blip r:link="rId7"/>"#)), &[("rId7", "image", address, true)], &[]);
    let (doc, written) = round_trip(&linked);
    let xml = part(&written, "word/document.xml");
    assert!(
        matches!(&doc.body[0].as_para().unwrap().objects[0], InlineObject::Image { w, h, alt, media, .. } if (*w, *h) == (72.0, 36.0) && alt == "Chart" && !doc.media.contains_key(media))
    );
    assert_eq!(target(&written, &attr(&xml, "a:blip", "r:link")), address);
    assert!(!xml.contains("r:embed"), "{xml}");

    // Linked and stored in the file: both.
    let both = package(
        &format!("<w:p>{}</w:p>", picture(r#"<a:blip r:embed="rId6" r:link="rId7"/>"#)),
        &[("rId6", "image", "media/image1.png", false), ("rId7", "image", address, true)],
        &[("word/media/image1.png", PNG)],
    );
    let (mut doc, written) = round_trip(&both);
    let xml = part(&written, "word/document.xml");
    assert_eq!(target(&written, &attr(&xml, "a:blip", "r:link")), address);
    assert_eq!(bytes_of(&written, &format!("word/{}", target(&written, &attr(&xml, "a:blip", "r:embed")))).unwrap(), PNG);

    // Without its image, a linked picture is what it was in the other file; one that is not linked is an empty
    // frame.
    let mut without = doc.clone();
    without.media.clear();
    assert_eq!((kition_doc_docx::empty_pictures(&doc), kition_doc_docx::empty_pictures(&without)), (0, 0));
    let stored = package(
        &format!("<w:p>{}</w:p>", picture(r#"<a:blip r:embed="rId6"/>"#)),
        &[("rId6", "image", "media/image1.png", false)],
        &[("word/media/image1.png", PNG)],
    );
    let mut without = kition_doc_docx::read(&stored).unwrap();
    assert_eq!(kition_doc_docx::empty_pictures(&without), 0);
    without.media.clear();
    assert_eq!(kition_doc_docx::empty_pictures(&without), 1);

    // Another picture put in its place is not linked.
    doc.media.insert("other.png".into(), std::sync::Arc::new(PNG.to_vec()));
    if let InlineObject::Image { media, .. } = &mut first(&mut doc).objects[0] {
        *media = "other.png".into();
    }
    assert!(!part(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml").contains("r:link"));
}

#[test]
fn a_link_keeps_its_tip_and_frame() {
    let link = r#"<w:hyperlink r:id="rId4" w:tgtFrame="_blank" w:history="1" w:tooltip="Our &quot;site&quot;" w:docLocation="part-2"><w:r><w:t>here</w:t></w:r></w:hyperlink>"#;
    let to = r#"<w:hyperlink w:anchor="Top" w:tooltip="To the top"><w:r><w:t>top</w:t></w:r></w:hyperlink>"#;
    let bytes = package(&format!("<w:p>{link}{to}</w:p>"), &[("rId4", "hyperlink", "https://example.org/", true)], &[]);
    let (mut doc, written) = round_trip(&bytes);
    let xml = part(&written, "word/document.xml");
    has(&xml, r#"w:tgtFrame="_blank" w:tooltip="Our &quot;site&quot;" w:docLocation="part-2""#);
    assert_eq!(target(&written, &attr(&xml, "w:hyperlink", "r:id")), "https://example.org/");
    has(&xml, r#"<w:hyperlink w:anchor="Top" w:history="1" w:tooltip="To the top">"#);
    // Given another address, it does not say what the old one said.
    first(&mut doc).format(0, 4, &|props| props.link = Some("https://example.com/".into())).unwrap();
    let xml = part(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml");
    assert!(!xml.contains("Our ") && xml.contains("To the top"), "{xml}");
}

#[test]
fn the_ranges_people_may_edit_stay() {
    let (doc, xml) = body(
        r#"<w:p><w:permStart w:id="11" w:edGrp="everyone"/><w:r><w:t>open</w:t></w:r><w:permEnd w:id="11"/></w:p><w:permStart w:id="12" w:ed="a@example.org"/><w:p><w:r><w:t>hers</w:t></w:r></w:p><w:permEnd w:id="12"/><w:p/>"#,
    );
    has(&xml, r#"<w:permStart w:id="11" w:edGrp="everyone"/><w:r><w:t>open</w:t></w:r><w:permEnd w:id="11"/>"#);
    has(&xml, r#"<w:permStart w:id="12" w:ed="a@example.org"/><w:r><w:t>hers</w:t></w:r>"#);
    has(&xml, r#"<w:permEnd w:id="12"/>"#);
    assert!(doc.body[0].as_para().unwrap().objects.iter().all(InlineObject::is_marker));
    // An end that lost its start is not written.
    let mut cut = doc;
    first(&mut cut).delete(0, kition_doc_doc::para::OBJ.len_utf8()).unwrap();
    let xml = part(&kition_doc_docx::write(&cut).unwrap(), "word/document.xml");
    assert!(!xml.contains(r#"w:id="11""#), "{xml}");
}

#[test]
fn another_files_content_stays_where_it_stands() {
    let html: &[u8] = b"<html><body>Imported</body></html>";
    let types: &[u8] = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="html" ContentType="text/html"/></Types>"#;
    let bytes = package(
        r#"<w:p><w:r><w:t>before</w:t></w:r></w:p><w:altChunk r:id="rId5"/><w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:altChunk r:id="rId6"><w:altChunkPr><w:matchSrc/></w:altChunkPr></w:altChunk><w:p/></w:tc></w:tr></w:tbl><w:p><w:subDoc r:id="rId7"/></w:p>"#,
        &[
            ("rId5", "aFChunk", "chunk1.html", false),
            ("rId6", "aFChunk", "chunk2.html", false),
            ("rId7", "subDocument", "file:///C:/chapter.docx", true),
        ],
        &[("[Content_Types].xml", types), ("word/chunk1.html", html), ("word/chunk2.html", b"<p>2</p>")],
    );
    let (mut doc, written) = round_trip(&bytes);
    let xml = part(&written, "word/document.xml");
    has(&xml, r#"before</w:t></w:r></w:p><w:altChunk r:id=""#);
    has(&xml, "<w:altChunkPr><w:matchSrc/></w:altChunkPr></w:altChunk><w:p");
    assert_eq!(bytes_of(&written, &format!("word/{}", target(&written, &attr(&xml, "w:altChunk", "r:id")))).unwrap(), html);
    assert_eq!(target(&written, &attr(&xml, "w:subDoc", "r:id")), "file:///C:/chapter.docx");
    has(&part(&written, "[Content_Types].xml"), "text/html");
    // Text typed beside it is a paragraph of its own.
    let Block::Para(p) = std::sync::Arc::make_mut(&mut doc.body[1]) else { panic!("{:?}", doc.body[1]) };
    p.insert_text(p.len(), "after", &Default::default()).unwrap();
    let xml = part(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml");
    assert!(xml.find("<w:altChunk ").unwrap() < xml.find("after").unwrap(), "{xml}");
    assert!(!xml.contains("<w:p><w:altChunk"), "{xml}");
}

#[test]
fn a_drawing_we_cannot_show_keeps_the_parts_it_uses() {
    let filled =
        r#"<w:pict><v:rect id="b1" style="width:100pt;height:50pt" stroked="f"><v:fill r:id="rId3" o:title="paper" type="tile"/></v:rect></w:pict>"#;
    let bytes = package(&format!("<w:p>{}</w:p>", run(filled)), &[("rId3", "image", "media/image9.png", false)], &[("word/media/image9.png", PNG)]);
    let (doc, written) = round_trip(&bytes);
    assert!(matches!(doc.body[0].as_para().unwrap().objects[0], InlineObject::Opaque { .. }));
    let xml = part(&written, "word/document.xml");
    has(&xml, r#"<w:pict><v:rect id="b1" style="width:100pt;height:50pt" stroked="f"><v:fill "#);
    assert_eq!(bytes_of(&written, &format!("word/{}", target(&written, &attr(&xml, "v:fill", "r:id")))).unwrap(), PNG);
}

#[test]
fn tracked_rows_and_cells_stay_tracked() {
    let cell = |tracked: &str, text: &str| {
        format!(r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/>{tracked}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#)
    };
    let who = r#"w:author="Ann" w:date="2026-02-03T04:05:06Z""#;
    let bytes = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr><w:trPr><w:cantSplit/><w:ins w:id="5" {who}/></w:trPr>{}{}</w:tr><w:tr><w:trPr><w:del w:id="6" {who}/></w:trPr>{}{}</w:tr></w:tbl><w:p/>"#,
        cell("", "a"),
        cell(&format!(r#"<w:cellIns w:id="1" {who}/>"#), "b"),
        cell(&format!(r#"<w:cellDel w:id="2" {who}/>"#), "c"),
        cell(&format!(r#"<w:vAlign w:val="center"/><w:cellMerge w:id="3" {who} w:vMerge="rest"/>"#), "d"),
        cell("", "e"),
        cell("", "f"),
    );
    let (_, xml) = body(&bytes);
    let without_ids = |xml: &str| {
        let mut out = String::new();
        let mut rest = xml;
        while let Some(at) = rest.find(r#" w:id=""#) {
            out.push_str(&rest[..at]);
            rest = &rest[at + 7..];
            rest = &rest[rest.find('"').unwrap() + 1..];
        }
        out + rest
    };
    let xml = without_ids(&xml);
    has(&xml, &format!("<w:trPr><w:cantSplit/><w:ins {who}/></w:trPr>"));
    has(&xml, &format!("<w:trPr><w:del {who}/></w:trPr>"));
    has(&xml, &format!("<w:cellIns {who}/></w:tcPr>"));
    has(&xml, &format!("<w:cellDel {who}/></w:tcPr>"));
    has(&xml, &format!(r#"<w:vAlign w:val="center"/><w:cellMerge {who} w:vMerge="rest"/></w:tcPr>"#));
}

#[test]
fn a_picture_a_field_shows_is_shown_and_kept() {
    let begin = r#"<w:fldChar w:fldCharType="begin"/>"#;
    let include = field(begin, r#"INCLUDEPICTURE "https://example.org/a.png" \* MERGEFORMAT"#, &picture(r#"<a:blip r:embed="rId6"/>"#));
    let equation = field(begin, "REF Eq1 \\h", "<m:oMath><m:r><m:t>x+1</m:t></m:r></m:oMath>");
    let page = field(begin, "PAGE", &run("<w:t>3</w:t>"));
    let bytes =
        package(&format!("<w:p>{include}{equation}{page}</w:p>"), &[("rId6", "image", "media/image1.png", false)], &[("word/media/image1.png", PNG)]);
    let (doc, written) = round_trip(&bytes);
    let p = doc.body[0].as_para().unwrap();
    let kinds: Vec<&str> = p
        .objects
        .iter()
        .map(|o| match o {
            InlineObject::FieldStart { .. } => "start",
            InlineObject::FieldEnd => "end",
            InlineObject::Image { .. } => "picture",
            InlineObject::Equation { .. } => "equation",
            InlineObject::Field { .. } => "field",
            _ => "?",
        })
        .collect();
    assert_eq!(kinds, ["start", "picture", "end", "start", "equation", "end", "field"]);
    let xml = part(&written, "word/document.xml");
    has(&xml, r#"INCLUDEPICTURE "https://example.org/a.png" \* MERGEFORMAT"#.replace('"', "&quot;").as_str());
    assert_eq!(bytes_of(&written, &format!("word/{}", target(&written, &attr(&xml, "a:blip", "r:embed")))).unwrap(), PNG);
    has(&xml, "<m:oMath>");
}

#[test]
fn note_options_stay_in_the_settings_and_the_sections() {
    let settings = format!(
        r#"<?xml version="1.0"?><w:settings {NS}><w:footnotePr><w:pos w:val="beneathText"/><w:numFmt w:val="lowerRoman"/><w:numStart w:val="4"/><w:numRestart w:val="eachPage"/><w:footnote w:id="-1"/><w:footnote w:id="0"/></w:footnotePr><w:endnotePr><w:pos w:val="sectEnd"/><w:numRestart w:val="eachSect"/></w:endnotePr></w:settings>"#
    );
    let section = |options: &str| {
        format!(
            r#"<w:sectPr>{options}<w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#
        )
    };
    let one = r#"<w:footnotePr><w:numRestart w:val="eachSect"/></w:footnotePr>"#;
    let two = r#"<w:endnotePr><w:numFmt w:val="chicago"/><w:numStart w:val="2"/></w:endnotePr>"#;
    let bytes = package(
        &format!("<w:p><w:pPr>{}</w:pPr><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r></w:p>{}", section(one), section(two)),
        &[("rId1", "settings", "settings.xml", false)],
        &[("word/settings.xml", settings.as_bytes())],
    );
    let (mut doc, written) = round_trip(&bytes);
    let settings = part(&written, "word/settings.xml");
    has(
        &settings,
        r#"<w:footnotePr><w:pos w:val="beneathText"/><w:numFmt w:val="lowerRoman"/><w:numStart w:val="4"/><w:numRestart w:val="eachPage"/></w:footnotePr>"#,
    );
    has(&settings, r#"<w:endnotePr><w:pos w:val="sectEnd"/><w:numFmt w:val="lowerRoman"/><w:numRestart w:val="eachSect"/></w:endnotePr>"#);
    let xml = part(&written, "word/document.xml");
    has(&xml, &format!("<w:sectPr>{one}<w:type "));
    has(&xml, &format!("<w:sectPr>{two}<w:type "));
    // A section gone, its options are gone with it; the other's stay.
    doc.body.remove(0);
    let xml = part(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml");
    assert!(!xml.contains(one) && xml.contains(two), "{xml}");
}

#[test]
fn an_equation_has_the_marks_its_text_and_structures_have() {
    use kition_doc_doc::Color;
    use kition_doc_doc::props::{CharProps, Highlight, Rgb, Underline};
    let marks = r#"<w:strike/><w:color w:val="C00000"/><w:highlight w:val="yellow"/><w:u w:val="single"/>"#;
    let equation = |text: &str, more: &str, control: &str| {
        format!(
            r#"<w:p><m:oMath><m:d><m:dPr><m:ctrlPr><w:rPr>{control}</w:rPr></m:ctrlPr></m:dPr><m:e><m:r><w:rPr>{text}</w:rPr><m:t>x</m:t></m:r></m:e></m:d><m:r><w:rPr>{more}</w:rPr><m:t>+1</m:t></m:r></m:oMath></w:p>"#
        )
    };
    let blue = r#"<w:color w:val="0000C0"/>"#;
    let (doc, xml) = body(&[equation(marks, marks, marks), equation(marks, blue, blue), equation("", "", "")].concat());
    let props: Vec<CharProps> =
        doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { p.run_ranges().next().map(|(_, c)| (*c).clone()) } else { None }).collect();
    let [all, brackets, none] = &props[..] else { panic!("{props:?}") };
    assert_eq!(all.color, Some(Color::from(Rgb(0xC0, 0, 0))));
    assert_eq!((all.underline, all.highlight, all.strike.single), (Some(Underline::Single), Some(Highlight::Yellow), Some(true)));
    // The brackets' colour is the equation's; marks on some of its text are not.
    assert_eq!(*brackets, CharProps { color: Some(Color::from(Rgb(0, 0, 0xC0))), ..Default::default() });
    assert_eq!(*none, CharProps::default());
    // The file says what it did.
    assert_eq!(xml.matches(marks).count(), 4, "{xml}");
}

#[test]
fn an_equation_is_written_in_the_colour_it_is_given() {
    use kition_doc_doc::Color;
    use kition_doc_doc::props::Rgb;
    use kition_office_core::math::{Math, parse_linear};
    /// `doc` with its first paragraph in the colour `to`, saved and read: the document, and what the file says.
    fn given(doc: &Document, to: Option<Rgb>) -> (Document, String) {
        let mut doc = doc.clone();
        let Block::Para(p) = std::sync::Arc::make_mut(&mut doc.body[0]) else { panic!("no paragraph") };
        p.runs.iter_mut().for_each(|r| r.props.color = to.map(Color::from));
        let (read, written) = round_trip(&kition_doc_docx::write(&doc).unwrap());
        let Block::Para(p) = &*read.body[0] else { panic!("no paragraph") };
        assert_eq!(p.run_ranges().next().unwrap().1.color, to.map(Color::from), "the colour reads back");
        (read, part(&written, "word/document.xml"))
    }
    let nodes = |doc: &Document| {
        let Block::Para(p) = &*doc.body[0] else { panic!("no paragraph") };
        let Some(InlineObject::Equation { math, .. }) = p.object_at(0) else { panic!("no equation") };
        math.nodes.clone()
    };
    let count = |xml: &str, piece: &str| xml.matches(piece).count();
    let (red, blue) = (Rgb(0xC0, 0, 0), Rgb(0, 0, 0xC0));
    // Made here: its text, its bar, its brackets and its root.
    let mut made = Document::default();
    let math = Math { nodes: parse_linear("(a/b)+\u{221A}(c)"), ..Default::default() };
    let mut p = Paragraph::new();
    p.insert_object(0, InlineObject::Equation { linear: String::new(), display: false, math: math.clone(), uid: 0 }, &Default::default()).unwrap();
    made.body = vec![kition_doc_doc::para_block(p)];
    let (made, xml) = given(&made, Some(red));
    let all = count(&xml, "<m:r>") + count(&xml, "<m:ctrlPr>");
    assert!(all > 5 && count(&xml, r#"<w:color w:val="C00000"/>"#) == all, "{xml}");
    assert_eq!(nodes(&made), math.nodes, "its text has no colour of its own");
    // Another colour, and none, once it came from a file.
    let (_, xml) = given(&made, Some(blue));
    assert_eq!((count(&xml, r#"<w:color w:val="0000C0"/>"#), count(&xml, "C00000")), (all, 0), "{xml}");
    let (_, xml) = given(&made, None);
    assert_eq!(count(&xml, "<w:color"), 0, "{xml}");
    // What has a colour of its own keeps it; all else the file says stays, in its order.
    let (kept, _) = body(
        r#"<w:p><m:oMath><m:d><m:e><m:r><w:rPr><w:color w:val="00C000"/></w:rPr><m:t>x</m:t></m:r></m:e></m:d><m:r><m:rPr><m:sty m:val="b"/></m:rPr><w:rPr><w:b/><w:sz w:val="28"/></w:rPr><m:t>+1</m:t></m:r><m:f><m:fPr><m:type m:val="skw"/><m:ctrlPr><w:ins w:id="7" w:author="Ann"><w:rPr><w:i/></w:rPr></w:ins></m:ctrlPr></m:fPr><m:num/><m:den/></m:f></m:oMath></w:p>"#,
    );
    let (_, xml) = given(&kept, Some(blue));
    let coloured = r#"<w:color w:val="0000C0"/>"#;
    has(&xml, &format!("<m:d><m:dPr><m:ctrlPr><w:rPr>{coloured}</w:rPr></m:ctrlPr></m:dPr><m:e>"));
    has(&xml, r#"<m:r><w:rPr><w:color w:val="00C000"/></w:rPr><m:t>x</m:t></m:r>"#);
    has(&xml, &format!(r#"<m:r><m:rPr><m:sty m:val="b"/></m:rPr><w:rPr><w:b/>{coloured}<w:sz w:val="28"/></w:rPr><m:t>+1</m:t></m:r>"#));
    has(&xml, &format!(r#"<m:type m:val="skw"/><m:ctrlPr><w:ins w:id="7" w:author="Ann"><w:rPr><w:i/>{coloured}</w:rPr></w:ins></m:ctrlPr>"#));
}

#[test]
fn an_equation_has_the_size_its_structures_say_where_all_its_text_says_one() {
    let equation = |text: &str, more: &str, control: &str| {
        let size = |size: &str| if size.is_empty() { String::new() } else { format!(r#"<w:rPr><w:sz w:val="{size}"/></w:rPr>"#) };
        let (text, more, control) = (size(text), size(more), size(control));
        format!(
            r#"<w:p><m:oMath><m:d><m:dPr><m:ctrlPr>{control}</m:ctrlPr></m:dPr><m:e><m:r>{text}<m:t>x</m:t></m:r></m:e></m:d><m:r>{more}<m:t>+1</m:t></m:r></m:oMath></w:p>"#
        )
    };
    // The brackets are 20 pt: with text of sizes of its own the equation is; text without one is the paragraph's.
    let (doc, _) = body(&[equation("48", "24", "40"), equation("48", "", "40"), equation("48", "24", "")].concat());
    let sizes: Vec<Option<f32>> =
        doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { p.run_ranges().next().map(|(_, c)| c.size) } else { None }).collect();
    assert_eq!(sizes, [Some(20.0), None, None]);
}

#[test]
fn where_notes_start_counting_is_read_and_written() {
    use kition_doc_doc::section::{LineNumberRestart, NoteNumbering};
    let settings = format!(
        r#"<?xml version="1.0"?><w:settings {NS}><w:footnotePr><w:pos w:val="beneathText"/><w:numFmt w:val="decimal"/><w:numStart w:val="4"/><w:numRestart w:val="eachPage"/></w:footnotePr><w:endnotePr><w:numRestart w:val="eachSect"/></w:endnotePr></w:settings>"#
    );
    let section = r#"<w:sectPr><w:footnotePr><w:pos w:val="beneathText"/><w:numRestart w:val="continuous"/></w:footnotePr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr>"#;
    let bytes = package(
        &format!("<w:p><w:r><w:t>one</w:t></w:r></w:p>{section}"),
        &[("rId1", "settings", "settings.xml", false)],
        &[("word/settings.xml", settings.as_bytes())],
    );
    let (mut doc, _) = round_trip(&bytes);
    assert_eq!(doc.settings.footnote_numbering, NoteNumbering { start: Some(4), restart: Some(LineNumberRestart::Page) });
    assert_eq!(doc.settings.endnote_numbering, NoteNumbering { start: None, restart: Some(LineNumberRestart::Section) });
    assert_eq!(doc.last_section.footnote_numbering, NoteNumbering { start: None, restart: Some(LineNumberRestart::Continuous) });
    // Set otherwise, that is what the file says, beside what it kept.
    doc.settings.footnote_numbering = NoteNumbering::default();
    doc.last_section.footnote_numbering = NoteNumbering { start: Some(2), restart: None };
    doc.last_section.endnote_numbering = NoteNumbering { start: None, restart: Some(LineNumberRestart::Section) };
    let written = kition_doc_docx::write(&doc).unwrap();
    has(&part(&written, "word/settings.xml"), r#"<w:footnotePr><w:pos w:val="beneathText"/><w:numFmt w:val="decimal"/></w:footnotePr>"#);
    has(
        &part(&written, "word/document.xml"),
        r#"<w:footnotePr><w:pos w:val="beneathText"/><w:numStart w:val="2"/></w:footnotePr><w:endnotePr><w:numRestart w:val="eachSect"/></w:endnotePr><w:type "#,
    );
}

#[test]
fn embedded_fonts_stay_in_the_file() {
    let table = format!(
        r#"<?xml version="1.0"?><w:fonts {NS}><w:font w:name="House Serif"><w:charset w:val="00"/><w:family w:val="roman"/><w:pitch w:val="variable"/><w:embedRegular r:id="rId1" w:fontKey="{{11111111-2222-3333-4444-555555555555}}"/></w:font></w:fonts>"#
    );
    let table_rels = format!(
        r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/font" Target="fonts/font1.odttf"/></Relationships>"#
    );
    let types: &[u8] = br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="odttf" ContentType="application/vnd.openxmlformats-officedocument.obfuscatedFont"/></Types>"#;
    let font: &[u8] = b"\x00\x01obfuscated font";
    let bytes = package(
        "<w:p><w:r><w:t>set in it</w:t></w:r></w:p>",
        &[("rId1", "fontTable", "fontTable.xml", false)],
        &[
            ("[Content_Types].xml", types),
            ("word/fontTable.xml", table.as_bytes()),
            ("word/_rels/fontTable.xml.rels", table_rels.as_bytes()),
            ("word/fonts/font1.odttf", font),
        ],
    );
    let (doc, written) = round_trip(&bytes);
    has(&part(&written, "word/fontTable.xml"), r#"<w:embedRegular r:id="rId1" w:fontKey="{11111111-2222-3333-4444-555555555555}"/>"#);
    has(&part(&written, "word/_rels/fontTable.xml.rels"), r#"Target="fonts/font1.odttf""#);
    assert_eq!(bytes_of(&written, "word/fonts/font1.odttf").unwrap(), font);
    has(&part(&written, "[Content_Types].xml"), "obfuscatedFont");
    assert_eq!(part(&written, "[Content_Types].xml").matches("/word/fontTable.xml").count(), 1);
    // Its fonts are not read as the ones a document names without them.
    assert!(doc.settings.font_charsets.is_none());
}

/// A row and a cell stay however many elements the file has around them.
#[test]
fn a_row_and_a_cell_inside_many_elements_stay() {
    let within = |inner: &str, n: usize| {
        let open = r#"<w:customXml w:uri="urn:example:rows" w:element="part">"#.repeat(n);
        format!("{open}{inner}{}", "</w:customXml>".repeat(n))
    };
    let cell = |text: &str| format!("<w:tc><w:p>{}</w:p></w:tc>", run(&format!("<w:t>{text}</w:t>")));
    let rows =
        format!("<w:tr>{}{}</w:tr>{}", cell("one"), within(&cell("two"), 20), within(&format!("<w:tr>{}{}</w:tr>", cell("three"), cell("four")), 20));
    let (doc, xml) = body(&format!(r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>{rows}</w:tbl><w:p/>"#));
    let Block::Table(table) = &*doc.body[0] else { panic!("no table") };
    assert_eq!(table.rows.iter().map(|row| row.cells.len()).collect::<Vec<_>>(), [2, 2]);
    for text in ["one", "two", "three", "four"] {
        has(&xml, text);
    }
}
