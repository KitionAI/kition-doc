//! Paragraph indents in characters (`w:leftChars`, `w:rightChars`, `w:firstLineChars`,
//! `w:hangingChars`, ECMA-376 Part 1 §17.3.1.12): a side is indented by its characters wherever the
//! paragraph or its style gives them, whatever its twips; 0 turns them off. A character of the left
//! and right indents is the default paragraph style's font size, one of the first line the size of the
//! paragraph's first text, and a hanging indent in characters is beside the left one.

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
    docx_with(
        r#"<w:style w:type="paragraph" w:styleId="Indented"><w:name w:val="Indented"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:firstLineChars="200"/></w:pPr><w:rPr><w:sz w:val="20"/></w:rPr></w:style>"#,
        body,
    )
}

/// A package whose body is `body`, with the paragraph styles `more` beside a 12 pt Normal.
fn docx_with(more: &str, body: &str) -> Vec<u8> {
    let root = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:rPr><w:sz w:val="24"/></w:rPr></w:style>{more}</w:styles>"#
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
    // Two characters right and left, whatever the left one's twips, beside the one and a half the first
    // line hangs: all 12 pt ones, not of the mark's 10.5 pt.
    assert_eq!((ps[1].props.indent_left, ps[1].props.indent_right, ps[1].props.indent_first), (Some(42.0), Some(24.0), Some(-18.0)));
    // Characters of 0 leave the twips.
    assert_eq!((ps[2].props.indent_left, ps[2].props.indent_first), (Some(20.0), Some(10.0)));
}

#[test]
fn a_style_s_indent_in_characters_takes_its_own_font_size() {
    let d = kition_doc_docx::read(&docx(r#"<w:p><w:r><w:t>a</w:t></w:r></w:p>"#)).unwrap();
    let style = d.styles.get("Indented").expect("the style");
    assert_eq!(style.para.indent_first, Some(20.0), "two characters of 10 pt");
}

/// The part `name` of a package.
fn part(package: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

/// The `w:ind` elements of `xml`, in order.
fn inds(xml: &str) -> Vec<&str> {
    xml.split("<w:ind ").skip(1).filter_map(|rest| rest.split("/>").next()).collect()
}

/// A cover line's style as templates have it: seven characters, with the twips they came to; and
/// one based on it.
const COVER: &str = r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="Cover"><w:name w:val="Cover"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="240" w:leftChars="100" w:firstLine="700" w:firstLineChars="700"/></w:pPr><w:rPr><w:sz w:val="28"/></w:rPr></w:style><w:style w:type="paragraph" w:customStyle="1" w:styleId="Below"><w:name w:val="Below"/><w:basedOn w:val="Cover"/><w:pPr><w:jc w:val="center"/></w:pPr></w:style>"#;

/// A style's indent in characters wins over the twips of its paragraphs: a paragraph that turned it
/// off (`w:firstLineChars="0"`) got it back when the document was saved.
#[test]
fn a_paragraph_s_own_indent_still_holds_against_its_style_s_characters_once_saved() {
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Cover"/><w:ind w:left="0" w:leftChars="0" w:firstLine="0" w:firstLineChars="0"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Below"/><w:ind w:hanging="420" w:firstLineChars="0"/></w:pPr><w:r><w:t>b</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Cover"/></w:pPr><w:r><w:t>c</w:t></w:r></w:p><w:p><w:pPr><w:ind w:firstLine="480" w:firstLineChars="200"/></w:pPr><w:r><w:t>d</w:t></w:r></w:p>"#;
    let mut d = kition_doc_docx::read(&docx_with(COVER, body)).unwrap();
    let saved = kition_doc_docx::write(&d).unwrap();
    let styles = part(&saved, "word/styles.xml");
    assert!(styles.contains(r#"w:firstLineChars="700""#), "the style is as the file had it: {styles}");
    let xml = part(&saved, "word/document.xml");
    assert_eq!(
        inds(&xml),
        [
            r#"w:left="0" w:leftChars="0" w:firstLine="0" w:firstLineChars="0""#,
            // The style's one character left is beside the hanging indent.
            r#"w:left="660" w:leftChars="0" w:hanging="420" w:firstLineChars="0""#,
            // Normal indents nothing in characters: there is nothing to turn off.
            r#"w:firstLine="480""#,
        ]
    );
    // An indent given in Kition holds too.
    let kition_doc_doc::Block::Para(third) = std::sync::Arc::make_mut(&mut d.body[2]) else { unreachable!() };
    third.props.indent_first = Some(0.0);
    let xml = part(&kition_doc_docx::write(&d).unwrap(), "word/document.xml");
    assert_eq!(inds(&xml)[2], r#"w:firstLine="0" w:firstLineChars="0""#);
}

#[test]
fn a_changed_style_s_indent_holds_against_the_characters_of_the_one_it_is_based_on() {
    let mut d = kition_doc_docx::read(&docx_with(
        COVER,
        r#"<w:p><w:pPr><w:pStyle w:val="Below"/><w:ind w:firstLine="200"/></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#,
    ))
    .unwrap();
    d.styles.get_mut("Below").unwrap().para.indent_first = Some(12.0);
    let saved = kition_doc_docx::write(&d).unwrap();
    let styles = part(&saved, "word/styles.xml");
    assert_eq!(
        inds(&styles),
        [r#"w:left="240" w:leftChars="100" w:firstLine="700" w:firstLineChars="700""#, r#"w:firstLine="240" w:firstLineChars="0""#]
    );
    // The paragraph was indented by its style's seven characters, not by its own twips, and is as it was:
    // that style gives no first line in characters any more.
    assert_eq!(inds(&part(&saved, "word/document.xml")), [r#"w:firstLine="1960""#]);
}
