//! A run's Latin font is the one ASCII text is drawn in (`w:ascii`, ECMA-376 Part 1 §17.3.2.26): a
//! run naming only `w:hAnsi` keeps the font its style gives ASCII text.

use std::io::Write;

fn docx(body: &str) -> Vec<u8> {
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{w}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/></w:rPr></w:rPrDefault></w:docDefaults></w:styles>"#
    );
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{w}"><w:body>{body}</w:body></w:document>"#);
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("_rels/.rels", root.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
    ] {
        zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

#[test]
fn a_run_naming_only_its_hansi_font_keeps_the_ascii_font_it_inherits() {
    let body = r#"<w:p><w:r><w:rPr><w:rFonts w:hAnsi="DejaVu Math TeX Gyre" w:cs="DejaVu Math TeX Gyre"/></w:rPr><w:t>Times New Roman</w:t></w:r></w:p>
<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="DejaVu Math TeX Gyre"/></w:rPr><w:t>Arial</w:t></w:r></w:p>"#;
    let d = kition_doc_docx::read(&docx(body)).unwrap();
    let runs: Vec<_> = d.body.iter().filter_map(|b| b.as_para()).map(|p| &p.runs[0].props).collect();
    assert_eq!(runs[0].font, None, "no ASCII font of its own");
    assert_eq!(d.styles.resolve_char(None, runs[0]).font, "Calibri");
    assert_eq!(runs[1].font.as_deref(), Some("Arial"));
}
