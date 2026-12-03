//! What a `.docx` has that the writer does not write is written back as the file had it
//! (`doc.file.docx/keeps-unknown-parts`): every package part the writer does not make (custom XML
//! data with its properties part, a glossary of building blocks, web settings, a thumbnail) byte
//! for byte with its content type and relationships, and the content controls (`w:sdt`) and
//! custom XML elements (`w:customXml`) around paragraphs, tables and runs with their properties.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{Read, Write};

use kition_doc_doc::{Block, Document};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

const CUSTOM_XML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
const CUSTOM_XML_PROPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
const GLOSSARY: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument";
const WEB_SETTINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/webSettings";
const STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const THUMBNAIL: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";

const ITEM: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<b:Sources xmlns:b="http://schemas.openxmlformats.org/officeDocument/2006/bibliography" SelectedStyle="/APA.XSL"><b:Source><b:Tag>Ref1</b:Tag></b:Source></b:Sources>"#;
const ITEM_PROPS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<ds:datastoreItem ds:itemID="{3F1A6C2E-0000-4000-8000-000000000001}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs><ds:schemaRef ds:uri="http://schemas.openxmlformats.org/officeDocument/2006/bibliography"/></ds:schemaRefs></ds:datastoreItem>"#;
const WEB: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:webSettings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:optimizeForBrowser/><w:allowPNG/></w:webSettings>"#;
const THUMB: &[u8] = b"\xFF\xD8\xFF\xE0 not really a picture, kept as bytes \x00\x01\x02";

fn glossary() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:glossaryDocument xmlns:w="{W}"><w:docParts><w:docPart><w:docPartPr><w:name w:val="Signature"/><w:category><w:name w:val="General"/><w:gallery w:val="placeholder"/></w:category></w:docPartPr><w:docPartBody><w:p><w:r><w:t>Click to sign.</w:t></w:r></w:p></w:docPartBody></w:docPart></w:docParts></w:glossaryDocument>"#
    )
}

fn glossary_styles() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#
    )
}

/// A block content control around two paragraphs, a custom XML element around one, a content
/// control around a table, and one around a run.
fn body() -> String {
    let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    let table = "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/></w:tcPr><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>";
    format!(
        concat!(
            "{first}",
            r#"<w:sdt><w:sdtPr><w:alias w:val="Client"/><w:tag w:val="client"/><w:id w:val="101"/><w:lock w:val="sdtLocked"/></w:sdtPr><w:sdtContent>{a}{b}</w:sdtContent></w:sdt>"#,
            r#"<w:customXml w:uri="urn:example:letters" w:element="address"><w:customXmlPr><w:attr w:name="kind" w:val="postal"/></w:customXmlPr>{c}</w:customXml>"#,
            r#"<w:sdt><w:sdtPr><w:alias w:val="Prices"/><w:id w:val="102"/></w:sdtPr><w:sdtContent>{table}</w:sdtContent></w:sdt>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">Dear </w:t></w:r><w:sdt><w:sdtPr><w:alias w:val="Name"/><w:tag w:val="name"/><w:id w:val="103"/><w:text/></w:sdtPr><w:sdtContent><w:r><w:t>Ada</w:t></w:r></w:sdtContent></w:sdt><w:r><w:t>,</w:t></w:r></w:p>"#,
            "{last}"
        ),
        first = p("Before"),
        a = p("Inside one"),
        b = p("Inside two"),
        c = p("Street 1"),
        table = table,
        last = p("After"),
    )
}

fn source() -> Vec<u8> {
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R}"><w:body>{}</w:body></w:document>"#,
        body()
    );
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/customXml/itemProps1.xml" ContentType="application/vnd.openxmlformats-officedocument.customXmlProperties+xml"/><Override PartName="/word/glossary/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml"/><Override PartName="/word/glossary/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/webSettings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.webSettings+xml"/></Types>"#;
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="{THUMBNAIL}" Target="docProps/thumbnail.jpeg"/></Relationships>"#
    );
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId7" Type="{CUSTOM_XML}" Target="../customXml/item1.xml"/><Relationship Id="rId8" Type="{GLOSSARY}" Target="glossary/document.xml"/><Relationship Id="rId9" Type="{WEB_SETTINGS}" Target="webSettings.xml"/></Relationships>"#
    );
    let item_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="{CUSTOM_XML_PROPS}" Target="itemProps1.xml"/></Relationships>"#
    );
    let glossary_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId3" Type="{STYLES}" Target="styles.xml"/></Relationships>"#
    );
    let (glossary, glossary_styles) = (glossary(), glossary_styles());
    zip(&[
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("customXml/item1.xml", ITEM.as_bytes()),
        ("customXml/_rels/item1.xml.rels", item_rels.as_bytes()),
        ("customXml/itemProps1.xml", ITEM_PROPS.as_bytes()),
        ("word/glossary/document.xml", glossary.as_bytes()),
        ("word/glossary/_rels/document.xml.rels", glossary_rels.as_bytes()),
        ("word/glossary/styles.xml", glossary_styles.as_bytes()),
        ("word/webSettings.xml", WEB.as_bytes()),
        ("docProps/thumbnail.jpeg", THUMB),
    ])
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

fn part(package: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = Vec::new();
    z.by_name(name).ok()?.read_to_end(&mut out).unwrap();
    Some(out)
}

fn text(package: &[u8], name: &str) -> String {
    String::from_utf8(part(package, name).unwrap_or_else(|| panic!("no {name}"))).unwrap()
}

/// The `(Type, Target)` pairs of a relationships part.
fn rels(package: &[u8], name: &str) -> Vec<(String, String)> {
    let xml = text(package, name);
    xml.split("<Relationship ")
        .skip(1)
        .map(|r| {
            let attr = |a: &str| r.split(&format!("{a}=\"")).nth(1).and_then(|v| v.split('"').next()).unwrap_or("").to_string();
            (attr("Type"), attr("Target"))
        })
        .collect()
}

#[test]
fn parts_the_writer_does_not_write_are_written_back_byte_for_byte() {
    let saved = kition_doc_docx::write(&kition_doc_docx::read(&source()).unwrap()).unwrap();
    for (name, bytes) in [
        ("customXml/item1.xml", ITEM.as_bytes().to_vec()),
        ("customXml/itemProps1.xml", ITEM_PROPS.as_bytes().to_vec()),
        ("word/glossary/document.xml", glossary().into_bytes()),
        ("word/glossary/styles.xml", glossary_styles().into_bytes()),
        ("word/webSettings.xml", WEB.as_bytes().to_vec()),
        ("docProps/thumbnail.jpeg", THUMB.to_vec()),
    ] {
        assert_eq!(part(&saved, name).as_deref(), Some(bytes.as_slice()), "{name} is written back as it was");
    }
    // Each is related from where the file related it, with its own relationships.
    let doc_rels = rels(&saved, "word/_rels/document.xml.rels");
    for (kind, target) in [(CUSTOM_XML, "../customXml/item1.xml"), (GLOSSARY, "glossary/document.xml"), (WEB_SETTINGS, "webSettings.xml")] {
        assert!(doc_rels.contains(&(kind.to_string(), target.to_string())), "{kind} → {target} in {doc_rels:?}");
    }
    assert!(rels(&saved, "_rels/.rels").contains(&(THUMBNAIL.to_string(), "docProps/thumbnail.jpeg".to_string())));
    assert_eq!(rels(&saved, "customXml/_rels/item1.xml.rels"), [(CUSTOM_XML_PROPS.to_string(), "itemProps1.xml".to_string())]);
    assert_eq!(rels(&saved, "word/glossary/_rels/document.xml.rels"), [(STYLES.to_string(), "styles.xml".to_string())]);
    // With their content types.
    let types = text(&saved, "[Content_Types].xml");
    for (name, ct) in [
        ("/customXml/itemProps1.xml", "application/vnd.openxmlformats-officedocument.customXmlProperties+xml"),
        ("/word/glossary/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml"),
        ("/word/webSettings.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.webSettings+xml"),
        ("/docProps/thumbnail.jpeg", "image/jpeg"),
    ] {
        assert!(types.contains(&format!(r#"PartName="{name}" ContentType="{ct}""#)), "{name}: {types}");
    }
    // A second round trip writes the same package parts again.
    let again = kition_doc_docx::write(&kition_doc_docx::read(&saved).unwrap()).unwrap();
    for name in ["customXml/item1.xml", "customXml/itemProps1.xml", "word/glossary/document.xml", "docProps/thumbnail.jpeg", "word/document.xml"] {
        assert_eq!(part(&again, name), part(&saved, name), "{name} is stable");
    }
}

fn wrapped(doc: &Document) -> Vec<(String, usize)> {
    doc.body
        .iter()
        .filter_map(|b| match &**b {
            Block::Para(p) => Some((p.text.clone(), p.wrap.len())),
            Block::Table(t) => Some(("<table>".into(), t.wrap.len())),
        })
        .collect()
}

#[test]
fn content_controls_and_custom_xml_wrappers_are_written_back_around_their_content() {
    let doc = kition_doc_docx::read(&source()).unwrap();
    let blocks = wrapped(&doc);
    assert_eq!(
        blocks.iter().map(|(t, n)| (t.as_str(), *n)).collect::<Vec<_>>(),
        [("Before", 0), ("Inside one", 1), ("Inside two", 1), ("Street 1", 1), ("<table>", 1), ("Dear Ada,", 0), ("After", 0)]
    );
    let saved = kition_doc_docx::write(&doc).unwrap();
    let xml = text(&saved, "word/document.xml");
    // The two paragraphs are inside one control, with its properties as the file had them.
    let client = xml.split("<w:alias w:val=\"Client\"/>").nth(1).expect("the Client control is written");
    assert!(client.starts_with("<w:tag w:val=\"client\"/><w:id w:val=\"101\"/><w:lock w:val=\"sdtLocked\"/></w:sdtPr><w:sdtContent>"), "{client}");
    let inside = client.split("</w:sdtContent></w:sdt>").next().unwrap();
    assert_eq!(inside.matches("</w:p>").count(), 2, "{inside}");
    assert!(inside.contains("Inside one") && inside.contains("Inside two") && !inside.contains("Street 1"));
    // The custom XML element, the table's control and the run's control.
    assert!(xml.contains(r#"<w:customXml w:uri="urn:example:letters" w:element="address"><w:customXmlPr><w:attr w:name="kind" w:val="postal"/></w:customXmlPr><w:p"#), "{xml}");
    let prices = xml.split("<w:alias w:val=\"Prices\"/><w:id w:val=\"102\"/></w:sdtPr><w:sdtContent>").nth(1).expect("the table's control");
    assert!(prices.starts_with("<w:tbl>"), "{prices}");
    let name = xml
        .split("<w:alias w:val=\"Name\"/><w:tag w:val=\"name\"/><w:id w:val=\"103\"/><w:text/></w:sdtPr><w:sdtContent>")
        .nth(1)
        .expect("the run's control");
    let name = name.split("</w:sdtContent></w:sdt>").next().unwrap();
    assert!(name.contains(">Ada<") && !name.contains("Dear") && !name.contains(','), "{name}");
    assert_eq!(xml.matches("<w:sdt>").count(), 3);
    // Read again, the same wrappers are there, and written the same.
    let back = kition_doc_docx::read(&saved).unwrap();
    assert_eq!(wrapped(&back), blocks);
    assert_eq!(text(&kition_doc_docx::write(&back).unwrap(), "word/document.xml"), xml);
}

/// Typing inside a wrapped paragraph keeps the paragraph in its control; a paragraph split there
/// stays in the same control.
#[test]
fn a_paragraph_split_inside_a_control_stays_in_it() {
    let mut doc = kition_doc_docx::read(&source()).unwrap();
    let Block::Para(p) = std::sync::Arc::make_mut(&mut doc.body[1]) else { panic!() };
    let tail = p.split_off(3).unwrap();
    assert_eq!(tail.wrap, p.wrap);
    doc.body.insert(2, kition_doc_doc::para_block(tail));
    let xml = text(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml");
    let client = xml.split("<w:alias w:val=\"Client\"/>").nth(1).unwrap().split("</w:sdtContent></w:sdt>").next().unwrap();
    assert_eq!(client.matches("</w:p>").count(), 3, "{client}");
}
