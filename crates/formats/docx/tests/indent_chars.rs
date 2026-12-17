//! Paragraph indents in characters (`w:leftChars`, `w:rightChars`, `w:firstLineChars`,
//! `w:hangingChars`, ECMA-376 Part 1 §17.3.1.12): a side with no indent in twips is indented by
//! its characters, one character being the paragraph's font size; a side with twips keeps them.

use std::io::Write;

use kition_doc_doc::{Document, Paragraph};

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// A package whose body is `body`, with a style sheet whose Normal style is 12 pt and whose
/// `Indented` style is 10 pt and indented by two characters.
fn docx(body: &str) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:rPr><w:sz w:val="24"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Indented"><w:name w:val="Indented"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:firstLineChars="200"/></w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:style></w:styles>"#
    );
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="{W}"><w:body>{body}</w:body></w:document>"#);
    zip(&[
        ("_rels/.rels", root.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
        ("word/document.xml", doc.as_bytes()),
    ])
}

fn paras(d: &Document) -> Vec<&Paragraph> {
    d.body.iter().filter_map(|b| b.as_para()).collect()
}

#[test]
fn indents_in_characters_take_the_paragraph_s_font_size() {
    let body = r#"
<w:p><w:pPr><w:ind w:leftChars="2400"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>
<w:p><w:pPr><w:ind w:leftChars="200" w:left="300" w:rightChars="200" w:hangingChars="150"/><w:rPr><w:sz w:val="21"/></w:rPr></w:pPr><w:r><w:t>b</w:t></w:r></w:p>
<w:p><w:pPr><w:ind w:left="400" w:leftChars="0" w:firstLine="200" w:firstLineChars="0"/></w:pPr><w:r><w:t>c</w:t></w:r></w:p>"#;
    let d = kition_doc_docx::read(&docx(body)).unwrap();
    let ps = paras(&d);
    // 24 characters of the 12 pt Normal style.
    assert_eq!(ps[0].props.indent_left, Some(288.0));
    // The left indent keeps its twips; the right one is two characters and the hanging one one
    // and a half, of the mark's 10.5 pt.
    assert_eq!((ps[1].props.indent_left, ps[1].props.indent_right, ps[1].props.indent_first), (Some(15.0), Some(21.0), Some(-15.75)));
    // Characters of 0 leave the twips.
    assert_eq!((ps[2].props.indent_left, ps[2].props.indent_first), (Some(20.0), Some(10.0)));
}

#[test]
fn a_style_s_indent_in_characters_takes_its_own_font_size() {
    let d = kition_doc_docx::read(&docx(r#"<w:p><w:r><w:t>a</w:t></w:r></w:p>"#)).unwrap();
    let style = d.styles.get("Indented").expect("the style");
    assert_eq!(style.para.indent_first, Some(20.0), "two characters of 10 pt");
}
