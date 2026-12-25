//! The fonts a document needs are found before it is laid out (`kition_doc_layout::want_fonts`):
//! those its layout would ask for, so the pages are not laid out a second time. A test binary of its
//! own, in one test: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;

use kition_doc_engine::doc::Document;
use kition_doc_engine::{Session, io, layout};
use kition_doc_fonts::FontDb;

/// A numbered and a bulleted paragraph, a table whose style sets its header row in a bold font, a
/// field, a note, an equation, small capitals, hidden and deleted text, a header and Chinese text,
/// each in a font of its own.
fn document() -> Document {
    let run = |font: &str, format: &str, text: &str| {
        format!(r#"<w:r><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}" w:eastAsia="{font}"/>{format}</w:rPr><w:t>{text}</w:t></w:r>"#)
    };
    let para = |inside: &str| format!("<w:p>{inside}</w:p>");
    let listed =
        |list: u8, inside: &str| format!(r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="{list}"/></w:numPr></w:pPr>{inside}</w:p>"#);
    let body = [
        listed(1, &run("Source Serif 4", "", "numbered")),
        listed(2, &run("Source Serif 4", "<w:i/>", "bulleted")),
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="Report"/><w:tblW w:w="5000" w:type="dxa"/><w:tblLook w:val="0020" w:firstRow="1"/></w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Region</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>North</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#.to_owned(),
        para(r#"<w:r><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:rPr><w:rFonts w:ascii="Courier New" w:hAnsi="Courier New"/></w:rPr><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#),
        para(r#"<m:oMath><m:r><m:t>x≤√2</m:t></m:r></m:oMath>"#),
        para(&run("Cambria", "<w:smallCaps/>", "small capitals")),
        para(&run("Georgia", "<w:vanish/>", "hidden")),
        para(&(run("Times New Roman", "", "Report 报告") + &run("Arial", "<w:b/>", "bold"))),
    ]
    .concat();
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let level = |format: &str, text: &str, font: &str| {
        format!(
            r#"<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="{format}"/><w:lvlText w:val="{text}"/><w:rPr><w:rFonts w:ascii="{font}" w:hAnsi="{font}"/></w:rPr></w:lvl>"#
        )
    };
    let part = |root: &str, inside: &str| format!("<w:{root} {ns}>{inside}</w:{root}>");
    let kind = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relation = |id: u8, name: &str| format!(r#"<Relationship Id="rId{id}" Type="{kind}/{name}" Target="{name}.xml"/>"#);
    let files = [
        (
            "word/document.xml",
            part(
                "document",
                &format!(
                    r#"<w:body>{body}<w:sectPr><w:headerReference w:type="default" r:id="rId3"/><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:body>"#
                ),
            ),
        ),
        ("word/header.xml", part("hdr", &para(&run("Inter", "", "header")))),
        (
            "word/styles.xml",
            part(
                "styles",
                r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/></w:rPr></w:rPrDefault></w:docDefaults><w:style w:type="table" w:styleId="Report"><w:name w:val="Report"/><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr></w:tblStylePr></w:style>"#,
            ),
        ),
        (
            "word/numbering.xml",
            part(
                "numbering",
                &format!(
                    r#"<w:abstractNum w:abstractNumId="1">{}</w:abstractNum><w:abstractNum w:abstractNumId="2">{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="1"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="2"/></w:num>"#,
                    level("decimal", "%1.", "Source Sans 3 Semibold"),
                    level("bullet", "\u{F0B7}", "Symbol"),
                ),
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}{}{}</Relationships>"#,
                relation(1, "styles"),
                relation(2, "numbering"),
                relation(3, "header")
            ),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(data.as_bytes()).unwrap();
    }
    io::open_bytes("fonts.docx", &zip.finish().unwrap().into_inner()).unwrap()
}

#[test]
fn the_text_is_gone_through_for_the_fonts_its_layout_would_ask_for() {
    kition_doc_fonts::fonts_from_package();
    let db = FontDb::global();
    let doc = document();
    let options = layout::LayoutOptions::default();
    layout::want_fonts(&doc, &options);
    let sought = db.package_wants();
    for file in [
        "source-sans-3/SourceSans3-Semibold.ttf",
        "source-serif-4/SourceSerif4-Regular.ttf",
        "source-serif-4/SourceSerif4-It.ttf",
        "carlito/Carlito-Regular.ttf",
        "carlito/Carlito-Bold.ttf",
        "caladea/Caladea-Regular.ttf",
        "inter-static/Inter-Regular.ttf",
        "tinos/Tinos-Regular.ttf",
        "arimo/Arimo-Variable.ttf",
        "droid-sans-fallback/DroidSansFallbackFull.ttf",
    ] {
        assert!(sought.contains(&file), "{file} of {sought:?}");
    }
    assert!(!sought.contains(&"caladea/Caladea-Bold.ttf") && !sought.contains(&"nanum-gothic/NanumGothic-Regular.ttf"), "{sought:?}");
    layout::layout(&doc, &mut layout::LayoutCache::new(), &options);
    assert_eq!(db.package_wants(), sought, "the layout asks for nothing else");

    // A session asks for the same, the first time and when it is asked again.
    let mut session = Session::new(doc);
    session.want_fonts();
    session.want_fonts();
    assert_eq!(db.package_wants(), sought);
}
