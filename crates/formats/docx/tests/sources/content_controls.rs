//! A document with a content control of each kind, built here (no file of another product):
//! around paragraphs, in a paragraph, in a table cell, around a table, and in the header and the
//! footer. Used by `content_controls.rs` and by the engine's layout test of the same document.

#![allow(dead_code, clippy::unwrap_used)]

use std::io::Write;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const W15: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Each control's `w:sdtPr`, as the file has it and as it must be written back.
pub const RICH: &str = r#"<w:sdtPr><w:alias w:val="Intro"/><w:tag w:val="intro"/><w:id w:val="201"/><w:placeholder><w:docPart w:val="DefaultPlaceholder_1081868574"/></w:placeholder><w:showingPlcHdr/></w:sdtPr>"#;
pub const NAME: &str = r#"<w:sdtPr><w:rPr><w:b/></w:rPr><w:alias w:val="Client name"/><w:tag w:val="client"/><w:id w:val="202"/><w:lock w:val="contentLocked"/><w:text/></w:sdtPr>"#;
pub const AGREE: &str = r#"<w:sdtPr><w:tag w:val="agree"/><w:id w:val="203"/><w14:checkbox><w14:checked w14:val="1"/><w14:checkedState w14:val="2612" w14:font="Segoe UI Symbol"/><w14:uncheckedState w14:val="2610" w14:font="Segoe UI Symbol"/></w14:checkbox></w:sdtPr>"#;
pub const SIGNED: &str = r#"<w:sdtPr><w:alias w:val="Signed on"/><w:tag w:val="signed"/><w:id w:val="204"/><w:lock w:val="sdtLocked"/><w:date w:fullDate="2026-12-18T00:00:00Z"><w:dateFormat w:val="yyyy-MM-dd"/><w:lid w:val="en-US"/><w:storeMappedDataAs w:val="dateTime"/><w:calendar w:val="gregorian"/></w:date></w:sdtPr>"#;
pub const CITY: &str = r#"<w:sdtPr><w:tag w:val="city"/><w:id w:val="205"/><w:comboBox w:lastValue="b"><w:listItem w:displayText="Alpha" w:value="a"/><w:listItem w:displayText="Beta" w:value="b"/></w:comboBox></w:sdtPr>"#;
pub const SIZE: &str = r#"<w:sdtPr><w:tag w:val="size"/><w:id w:val="206"/><w:lock w:val="sdtContentLocked"/><w:dropDownList><w:listItem w:displayText="Small" w:value="s"/><w:listItem w:displayText="Large" w:value="l"/></w:dropDownList></w:sdtPr>"#;
pub const CELL: &str = r#"<w:sdtPr><w:tag w:val="amount"/><w:id w:val="207"/><w:text w:multiLine="1"/></w:sdtPr>"#;
pub const TABLE: &str = r#"<w:sdtPr><w:alias w:val="Prices"/><w:id w:val="208"/><w:group/></w:sdtPr>"#;
pub const LOGO: &str = r#"<w:sdtPr><w:tag w:val="logo"/><w:id w:val="209"/><w:picture/></w:sdtPr>"#;
pub const COVER: &str =
    r#"<w:sdtPr><w:id w:val="210"/><w:docPartObj><w:docPartGallery w:val="Cover Pages"/><w:docPartUnique/></w:docPartObj></w:sdtPr>"#;
pub const ROWS: &str = r#"<w:sdtPr><w:tag w:val="items"/><w:id w:val="211"/><w15:appearance w15:val="hidden"/><w15:repeatingSection><w15:sectionTitle w:val="Item"/></w15:repeatingSection></w:sdtPr>"#;
pub const HEADER: &str = r#"<w:sdtPr><w:alias w:val="Reference"/><w:tag w:val="reference"/><w:id w:val="212"/><w:text/></w:sdtPr>"#;
pub const FOOTER: &str =
    r#"<w:sdtPr><w:tag w:val="printed"/><w:id w:val="213"/><w:date><w:dateFormat w:val="d MMMM yyyy"/><w:lid w:val="en-GB"/></w:date></w:sdtPr>"#;

pub const ALL: &[&str] = &[RICH, NAME, AGREE, SIGNED, CITY, SIZE, CELL, TABLE, LOGO, COVER, ROWS, HEADER, FOOTER];

fn p(t: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>")
}

fn inline(pr: &str, t: &str) -> String {
    format!("<w:sdt>{pr}<w:sdtContent><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:sdtContent></w:sdt>")
}

fn block(pr: &str, content: &str) -> String {
    format!("<w:sdt>{pr}<w:sdtContent>{content}</w:sdtContent></w:sdt>")
}

/// A document with a control of each kind: around paragraphs, in a paragraph, in a table cell,
/// around a table, and in the header and the footer.
pub fn source() -> Vec<u8> {
    let fields = [
        inline(NAME, "Ada Lovelace"),
        "<w:r><w:t xml:space=\"preserve\"> agrees </w:t></w:r>".into(),
        inline(AGREE, "\u{2612}"),
        inline(SIGNED, "2026-12-18"),
        inline(CITY, "Beta"),
        inline(SIZE, "Small"),
    ]
    .concat();
    let cell = |c: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"3000\" w:type=\"dxa\"/></w:tcPr>{c}</w:tc>");
    let table = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"3000\"/><w:gridCol w:w=\"3000\"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>",
        cell(&p("Amount")),
        cell(&format!("<w:p>{}</w:p>", inline(CELL, "12.50"))),
    );
    let body = [
        p("Before"),
        block(RICH, &[p("Click or tap here to enter text."), p("Second line.")].concat()),
        format!("<w:p><w:r><w:t xml:space=\"preserve\">Client: </w:t></w:r>{fields}</w:p>"),
        block(TABLE, &table),
        block(LOGO, &p("[logo]")),
        block(COVER, &p("Cover")),
        block(ROWS, &p("Item one")),
        p("After"),
    ]
    .concat();
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:w14="{W14}" xmlns:w15="{W15}"><w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="rId1"/><w:footerReference w:type="default" r:id="rId2"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let header = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr xmlns:w="{W}" xmlns:r="{R}"><w:p>{}</w:p></w:hdr>"#,
        inline(HEADER, "REF-7")
    );
    let footer = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:ftr xmlns:w="{W}" xmlns:r="{R}">{}</w:ftr>"#,
        block(FOOTER, &p("18 December 2026"))
    );
    let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml"/><Override PartName="/word/footer1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>"#;
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#
    );
    let doc_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{RELS}"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/header" Target="header1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer1.xml"/></Relationships>"#
    );
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("[Content_Types].xml", content_types.as_bytes()),
        ("_rels/.rels", root_rels.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", doc_rels.as_bytes()),
        ("word/header1.xml", header.as_bytes()),
        ("word/footer1.xml", footer.as_bytes()),
    ] {
        zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}
