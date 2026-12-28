//! What a saved file keeps that Kition Doc does not edit (written for these tests from the
//! spec): row property exceptions, explicit cell alignment, and more, each kept from the file and
//! written back as it was.

use std::io::{Read, Write};

use kition_doc_doc::props::VAlign;
use kition_doc_doc::{Block, Document};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zw.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zw.write_all(bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}

/// A package with `body` as the document body, the document's relationships `rels`
/// (`Relationship` elements) and extra parts.
fn package(body: &str, rels: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let doc = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NS}><w:body>{body}</w:body></w:document>"#);
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>"#
    );
    let mut entries: Vec<(&str, &[u8])> =
        vec![("_rels/.rels", ROOT_RELS.as_bytes()), ("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", rels.as_bytes())];
    for (name, text) in extra {
        entries.push((name, text.as_bytes()));
    }
    zip(&entries)
}

fn part(package: &[u8], name: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut s = String::new();
    z.by_name(name).ok()?.read_to_string(&mut s).unwrap();
    Some(s)
}

fn round_trip(bytes: &[u8]) -> (Document, Vec<u8>) {
    let doc = kition_doc_docx::read(bytes).unwrap();
    let written = kition_doc_docx::write(&doc).unwrap();
    (doc, written)
}

fn table(doc: &mut Document) -> &mut kition_doc_doc::Table {
    doc.body
        .iter_mut()
        .find_map(|b| match std::sync::Arc::make_mut(b) {
            Block::Table(t) => Some(t),
            _ => None,
        })
        .unwrap()
}

const EX: &str = r#"<w:tblPrEx><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="FF0000"/><w:insideV w:val="nil"/></w:tblBorders><w:tblCellMar><w:left w:w="0" w:type="dxa"/></w:tblCellMar></w:tblPrEx>"#;

fn row_table() -> Vec<u8> {
    let cell = |vertical_align: &str, text: &str| {
        format!(r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/>{vertical_align}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#)
    };
    let body = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{EX}<w:trPr><w:cantSplit/></w:trPr>{}{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl><w:p/>"#,
        cell(r#"<w:vAlign w:val="top"/>"#, "a"),
        cell(r#"<w:vAlign w:val="center"/>"#, "b"),
        cell("", "c"),
        cell("", "d"),
        cell("", "e"),
        cell("", "f"),
    );
    package(&body, "", &[])
}

#[test]
fn row_exceptions_are_written_back_before_the_row_properties() {
    let (mut doc, written) = round_trip(&row_table());
    let xml = part(&written, "word/document.xml").unwrap();
    assert!(xml.contains(&format!("<w:tr>{EX}<w:trPr><w:cantSplit/></w:trPr>")), "{xml}");
    assert_eq!(xml.matches("<w:tblPrEx>").count(), 1, "only the row that had them: {xml}");
    // Read again, the same.
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(again.body, doc.body);
    // Only WordprocessingML elements in one `w:tblPrEx` are ever written.
    for hostile in [r#"<w:tblPrEx><x:evil xmlns:x="urn:x"/></w:tblPrEx>"#, "</w:tr><w:p>", r#"<w:tblPrEx/><w:tblPrEx/>"#, r#"<w:jc w:val="center"/>"#]
    {
        table(&mut doc).rows[0].props.exceptions = Some(hostile.into());
        let xml = part(&kition_doc_docx::write(&doc).unwrap(), "word/document.xml").unwrap();
        assert!(!xml.contains("tblPrEx") && !xml.contains("evil"), "{hostile}: {xml}");
        assert!(kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).is_ok());
    }
}

#[test]
fn an_explicit_top_alignment_stays_explicit() {
    let (doc, written) = round_trip(&row_table());
    let xml = part(&written, "word/document.xml").unwrap();
    assert_eq!(xml.matches(r#"<w:vAlign w:val="top"/>"#).count(), 1, "{xml}");
    assert_eq!(xml.matches(r#"<w:vAlign w:val="center"/>"#).count(), 1, "{xml}");
    let mut doc = doc;
    let cells = &table(&mut doc).rows[0].cells;
    assert_eq!((cells[0].props.vertical_align, cells[0].props.vertical_align_set), (VAlign::Top, true));
    assert_eq!((cells[2].props.vertical_align, cells[2].props.vertical_align_set), (VAlign::Top, false));
}

const STYLES: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/><w:qFormat/></w:style>
<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="a"/><w:next w:val="a"/><w:uiPriority w:val="29"/><w:unhideWhenUsed/><w:pPr><w:spacing w:before="200" w:beforeLines="50" w:beforeAutospacing="0"/></w:pPr><w:rPr><w:i/></w:rPr></w:style>
<w:style w:type="table" w:styleId="GridTable4"><w:name w:val="Grid Table 4"/><w:basedOn w:val="TableNormal"/><w:uiPriority w:val="49"/>
 <w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>
 <w:tblPr><w:tblStyleRowBandSize w:val="1"/><w:tblStyleColBandSize w:val="1"/><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="666666"/></w:tblBorders></w:tblPr>
 <w:tblStylePr w:type="firstRow"><w:rPr><w:b/><w:color w:val="FFFFFF"/></w:rPr><w:tblPr/><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="000000"/></w:tcPr></w:tblStylePr>
 <w:tblStylePr w:type="band2Horz"><w:tblPr/><w:tcPr><w:tcBorders><w:insideV w:val="nil"/></w:tcBorders></w:tcPr></w:tblStylePr>
 <w:tblStylePr w:type="nwCell"><w:tblPr/><w:tcPr><w:tcBorders><w:bottom w:val="nil"/></w:tcBorders></w:tcPr></w:tblStylePr>
</w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/></w:tblPr></w:style>"#;

fn styled() -> Vec<u8> {
    let styles = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles {NS}>{STYLES}</w:styles>"#);
    package(
        r#"<w:p><w:pPr><w:pStyle w:val="Quote"/></w:pPr><w:r><w:t>q</w:t></w:r></w:p>"#,
        r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
        &[("word/styles.xml", &styles)],
    )
}

#[test]
fn styles_are_written_back_as_the_file_had_them_until_edited() {
    let (doc, written) = round_trip(&styled());
    let xml = part(&written, "word/styles.xml").unwrap();
    // What the model does not hold: table style regions, column bands, spacing in lines, flags.
    for kept in [
        r#"<w:tblStylePr w:type="band2Horz">"#,
        r#"<w:tblStylePr w:type="nwCell">"#,
        "<w:tblStyleColBandSize",
        r#"w:beforeLines="50""#,
        "<w:unhideWhenUsed/>",
    ] {
        assert!(xml.contains(kept), "{kept}: {xml}");
    }
    // The default paragraph style reads as `Normal`; the styles naming it are kept naming it so.
    assert!(xml.contains(r#"<w:basedOn w:val="Normal"/><w:next w:val="Normal"/>"#), "{xml}");
    assert!(!xml.contains(r#"w:val="a""#) && !xml.contains(r#"w:styleId="a""#), "{xml}");
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(again.styles, doc.styles);
    assert_eq!(part(&kition_doc_docx::write(&again).unwrap(), "word/styles.xml").unwrap(), xml);

    // An edited style is written from the model; the others stay as they were.
    let mut edited = doc.clone();
    let grid = edited.styles.styles.iter_mut().find(|s| s.id == "GridTable4").unwrap();
    grid.table.as_mut().unwrap().header_fill = Some(kition_doc_doc::props::Rgb(0x12, 0x34, 0x56).into());
    let xml = part(&kition_doc_docx::write(&edited).unwrap(), "word/styles.xml").unwrap();
    assert!(xml.contains(r#"w:fill="123456""#) && !xml.contains("band2Horz"), "{xml}");
    assert!(xml.contains(r#"w:beforeLines="50""#), "{xml}");
}

/// Kept markup records (`{digest:016x} {len}\n{xml}` each) and back.
fn records(bytes: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while let Some(nl) = rest.iter().position(|b| *b == b'\n') {
        let head = std::str::from_utf8(&rest[..nl]).unwrap();
        let (digest, len) = head.split_once(' ').unwrap();
        let len: usize = len.parse().unwrap();
        out.push((digest.to_string(), String::from_utf8(rest[nl + 1..nl + 1 + len].to_vec()).unwrap()));
        rest = &rest[nl + 1 + len..];
    }
    out
}

fn to_bytes(records: &[(String, String)]) -> Vec<u8> {
    records.iter().flat_map(|(d, x)| format!("{d} {}\n{x}", x.len()).into_bytes()).collect()
}

#[test]
fn kept_styles_only_ever_write_the_style_they_stand_for() {
    const KEY: &str = "kition-doc:styles.kept";
    let (doc, _) = round_trip(&styled());
    let kept = records(doc.passthrough.get(KEY).unwrap());
    assert_eq!(kept.len(), doc.styles.styles.len());
    let count = |d: &Document| part(&kition_doc_docx::write(d).unwrap(), "word/styles.xml").unwrap();
    // A record standing for another style id, or not a style, is not written.
    for (from, to) in [
        (r#"w:styleId="Quote""#, r#"w:styleId="Other""#),
        (r#"<w:style w:type="paragraph" w:styleId="Quote""#, r#"<w:style w:type="table" w:styleId="Quote""#),
        ("<w:style ", "<w:p "),
        ("</w:style>", "</w:p>"),
    ] {
        let mut d = doc.clone();
        let changed: Vec<(String, String)> = kept.iter().map(|(dg, x)| (dg.clone(), x.replacen(from, to, 1))).collect();
        d.passthrough.insert(KEY.into(), std::sync::Arc::new(to_bytes(&changed)));
        let xml = count(&d);
        assert_eq!(xml.matches("<w:style ").count(), doc.styles.styles.len(), "{to}: {xml}");
        assert!(!xml.contains("Other") && !xml.contains("<w:p ") && xml.matches(r#"w:type="table""#).count() == 2, "{to}: {xml}");
    }
    // Malformed records are ignored.
    for junk in [&b"zz 5\n<w:st"[..], b"0000000000000001 999999\n<w:style/>", b"\n\n\n", &[0xff, 0xfe, b'\n']] {
        let mut d = doc.clone();
        d.passthrough.insert(KEY.into(), std::sync::Arc::new(junk.to_vec()));
        assert_eq!(count(&d).matches("<w:style ").count(), doc.styles.styles.len());
    }
}

const INK_NS: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#;

/// A run of ink: an ink drawing naming its ink part, with a VML picture of
/// the ink as the fallback.
fn ink_run(left: &str) -> String {
    format!(
        r#"<w:r><mc:AlternateContent {INK_NS}><mc:Choice Requires="wps"><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="2" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>12700</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>12700</wp:posOffset></wp:positionV><wp:extent cx="254000" cy="127000"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/><wp:docPr id="7" name="Ink 7"/><wp:cNvGraphicFramePr/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingInk"><mc:AlternateContent xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><mc:Choice Requires="a14"><w14:contentPart bwMode="clr" r:id="rId5"><w14:nvContentPartPr><w14:cNvPr id="7" name="Ink 7"/><w14:cNvContentPartPr/></w14:nvContentPartPr><w14:xfrm><a:off x="0" y="0"/><a:ext cx="254000" cy="127000"/></w14:xfrm></w14:contentPart></mc:Choice></mc:AlternateContent></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape id="s1" o:spt="75" style="position:absolute;margin-left:{left}pt;margin-top:1pt;width:20pt;height:10pt;z-index:2" coordsize="21600,21600"><v:imagedata r:id="rId6" o:title=""/></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r>"#
    )
}

fn ink() -> Vec<u8> {
    let types = r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Override PartName="/word/ink/ink1.xml" ContentType="application/inkml+xml"/></Types>"#;
    let ink = r#"<inkml:ink xmlns:inkml="http://www.w3.org/2003/InkML"><inkml:trace>0 0, 10 10</inkml:trace></inkml:ink>"#;
    package(
        &format!("<w:p>{}</w:p>", ink_run("1")),
        r#"<Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml" Target="ink/ink1.xml"/><Relationship Id="rId6" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/>"#,
        &[("[Content_Types].xml", types), ("word/ink/ink1.xml", ink), ("word/media/image1.png", "\u{89}PNG stand-in")],
    )
}

#[test]
fn ink_is_kept_whole_and_shown_as_its_fallback_picture() {
    use kition_doc_doc::InlineObject;
    let (doc, written) = round_trip(&ink());
    // Shown as its picture.
    let para = doc.body.iter().find_map(|b| b.as_para()).unwrap();
    let image = para.objects.iter().find(|o| matches!(o, InlineObject::Image { .. })).unwrap();
    let InlineObject::Image { w, h, ole, .. } = image else { unreachable!() };
    assert_eq!((*w, *h), (20.0, 10.0));
    assert!(ole.is_some());
    // Written back whole: the ink drawing, its part and content type, and the picture once.
    let xml = part(&written, "word/document.xml").unwrap();
    assert!(xml.contains("wordprocessingInk") && xml.contains("<w14:contentPart") && xml.contains(r#"<mc:Choice Requires="a14">"#), "{xml}");
    assert!(xml.contains(r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main""#), "the prefix it requires is declared: {xml}");
    assert_eq!(
        part(&written, "word/ink/ink1.xml").as_deref(),
        Some(r#"<inkml:ink xmlns:inkml="http://www.w3.org/2003/InkML"><inkml:trace>0 0, 10 10</inkml:trace></inkml:ink>"#)
    );
    assert!(part(&written, "[Content_Types].xml").unwrap().contains(r#"PartName="/word/ink/ink1.xml" ContentType="application/inkml+xml""#));
    let rels = part(&written, "word/_rels/document.xml.rels").unwrap();
    let rel_of = |target: &str| {
        let at = rels.find(&format!(r#"Target="{target}""#)).unwrap_or_else(|| panic!("{target}: {rels}"));
        let start = rels[..at].rfind("Id=\"").unwrap() + 4;
        rels[start..].split('"').next().unwrap().to_string()
    };
    assert!(xml.contains(&format!(r#"<w14:contentPart bwMode="clr" r:id="{}">"#, rel_of("ink/ink1.xml"))), "{xml}\n{rels}");
    let media: Vec<&str> = rels.match_indices("media/").map(|(i, _)| &rels[i..i + 16]).collect();
    assert_eq!(media.len(), 1, "{rels}");
    assert!(xml.contains(&format!(r#"<v:imagedata r:id="{}""#, rel_of(media[0]))), "{xml}\n{rels}");
    // Read again, the same.
    // Saved again, the same (relationship and drawing ids are the writer's own).
    let again = kition_doc_docx::write(&kition_doc_docx::read(&written).unwrap()).unwrap();
    assert_eq!(part(&again, "word/document.xml").unwrap(), xml);
}

#[test]
fn moved_ink_is_written_as_its_picture_where_it_now_is() {
    use kition_doc_doc::InlineObject;
    let (mut doc, _) = round_trip(&ink());
    let block = doc.body.iter_mut().find(|b| b.as_para().is_some()).unwrap();
    let Block::Para(p) = std::sync::Arc::make_mut(block) else { unreachable!() };
    for o in p.objects.iter_mut() {
        if let InlineObject::Image { float, .. } = o {
            float.x += 30.0;
        }
    }
    let written = kition_doc_docx::write(&doc).unwrap();
    let xml = part(&written, "word/document.xml").unwrap();
    assert!(!xml.contains("wordprocessingInk") && !xml.contains("mc:AlternateContent"), "{xml}");
    assert!(xml.contains("<w:pict><v:shape") && xml.contains("margin-left:31pt"), "{xml}");
}

fn notes(body: &str, notes: &str) -> Vec<u8> {
    let footnotes = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes {NS}><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>{notes}</w:footnotes>"#
    );
    package(
        body,
        r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>"#,
        &[("word/footnotes.xml", &footnotes)],
    )
}

fn note_texts(doc: &Document) -> Vec<String> {
    doc.parts
        .values()
        .filter(|p| p.kind == kition_doc_doc::PartKind::Footnote)
        .map(|p| p.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.replace(kition_doc_doc::para::OBJ, "#")).collect::<String>())
        .collect()
}

#[test]
fn notes_nothing_refers_to_are_not_read() {
    let note =
        |id: u32, text: &str| format!(r#"<w:footnote w:id="{id}"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>{text}</w:t></w:r></w:p></w:footnote>"#);
    let body = r#"<w:p><w:r><w:t>a</w:t></w:r><w:r><w:footnoteReference w:id="3"/></w:r><w:r><w:footnoteReference w:id="1"/></w:r><w:r><w:footnoteReference w:id="3"/></w:r></w:p>"#;
    let (doc, written) = round_trip(&notes(body, &[note(1, "one"), note(2, "unseen"), note(3, "three")].concat()));
    assert_eq!(note_texts(&doc), ["#one", "#three"]);
    let xml = part(&written, "word/footnotes.xml").unwrap();
    assert!(!xml.contains("unseen") && xml.matches("<w:footnote w:id=").count() == 2, "{xml}");
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(note_texts(&again).len(), 2);
}

#[test]
fn a_custom_mark_in_the_run_after_its_reference_is_the_mark() {
    use kition_doc_doc::InlineObject;
    // As some writers save it: the mark in its own run after the reference, the note's text
    // starting with the mark rather than the note's number.
    let body = r#"<w:p><w:r><w:t>a</w:t></w:r><w:r><w:footnoteReference w:id="1" w:customMarkFollows="true"/></w:r><w:r><w:t>†</w:t></w:r><w:r><w:t> b</w:t></w:r></w:p><w:p><w:r><w:footnoteReference w:id="1" w:customMarkFollows="1"/></w:r></w:p>"#;
    let note = r#"<w:footnote w:id="1"><w:p><w:r><w:t>† dagger</w:t></w:r></w:p></w:footnote>"#;
    let (doc, written) = round_trip(&notes(body, note));
    let refs: Vec<String> = doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .flat_map(|p| p.objects.iter())
        .filter_map(|o| match o {
            InlineObject::NoteRef { custom, .. } => Some(custom.clone()),
            _ => None,
        })
        .collect();
    // The first has its mark; the second has none to read, so it is numbered.
    assert_eq!(refs, ["†", ""]);
    assert_eq!(
        doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.replace(kition_doc_doc::para::OBJ, "#")).collect::<Vec<_>>(),
        ["a# b", "#"]
    );
    let xml = part(&written, "word/document.xml").unwrap();
    assert!(xml.contains(r#"<w:footnoteReference w:customMarkFollows="1" w:id="1"/><w:t xml:space="preserve">†</w:t>"#), "{xml}");
    // A note referenced with a custom mark is not given its number.
    let notes_xml = part(&written, "word/footnotes.xml").unwrap();
    assert!(!notes_xml.contains("<w:footnoteRef/>"), "{notes_xml}");
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(note_texts(&again), note_texts(&doc));
    assert_eq!(note_texts(&doc), ["† dagger"]);
}

#[test]
fn an_ole_object_writes_its_picture_once() {
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="png" ContentType="image/png"/><Default Extension="bin" ContentType="application/vnd.openxmlformats-officedocument.oleObject"/></Types>"#;
    let body = r##"<w:p><w:r><w:object w:dxaOrig="1440" w:dyaOrig="720"><v:shape xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" id="i1" type="#_x0000_t75" style="width:72pt;height:36pt" o:ole=""><v:imagedata r:id="rId8" o:title=""/></v:shape><o:OLEObject xmlns:o="urn:schemas-microsoft-com:office:office" Type="Embed" ProgID="Package" ShapeID="i1" DrawAspect="Content" ObjectID="_1" r:id="rId9"/></w:object></w:r></w:p>"##;
    let rels = r#"<Relationship Id="rId8" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject" Target="embeddings/oleObject1.bin"/>"#;
    let bytes = package(
        body,
        rels,
        &[("[Content_Types].xml", types), ("word/media/image1.png", "\u{89}PNG stand-in"), ("word/embeddings/oleObject1.bin", "OLE")],
    );
    let (doc, written) = round_trip(&bytes);
    let names: Vec<String> =
        zip::ZipArchive::new(std::io::Cursor::new(&written)).unwrap().file_names().filter(|n| n.contains("media/")).map(str::to_string).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(again.media.len(), doc.media.len());
    assert_eq!(again.passthrough, doc.passthrough, "the kept object's parts, unchanged");
}

#[test]
fn a_shape_without_a_line_keeps_the_line_width() {
    use kition_doc_doc::InlineObject;
    let body = r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="914400" cy="457200"/><wp:docPr id="1" name="Box 1"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="6350"><a:noFill/></a:ln></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let width = |d: &Document| {
        d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| match o {
            InlineObject::Shape { stroke, .. } => {
                Some((kition_doc_doc::drawing::line_rgb(stroke, &kition_doc_doc::Palette::default()), kition_doc_doc::drawing::line_width(stroke)))
            }
            _ => None,
        })
    };
    let (doc, written) = round_trip(&package(body, "", &[]));
    assert_eq!(width(&doc), Some((None, 0.5)));
    assert!(part(&written, "word/document.xml").unwrap().contains(r#"<a:ln w="6350"><a:noFill/></a:ln>"#));
    assert_eq!(width(&kition_doc_docx::read(&written).unwrap()), Some((None, 0.5)));
}

#[test]
fn a_comment_reference_keeps_its_run_formatting() {
    use kition_doc_doc::InlineObject;
    let comments = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:comments {NS}><w:comment w:id="0" w:author="A" w:initials="A"><w:p><w:r><w:t>note</w:t></w:r></w:p></w:comment></w:comments>"#
    );
    let body = r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>text</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/><w:sz w:val="24"/></w:rPr><w:commentReference w:id="0"/></w:r></w:p>"#;
    let bytes = package(
        body,
        r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>"#,
        &[("word/comments.xml", &comments)],
    );
    let end = |d: &Document| {
        let p = d.body.iter().find_map(|b| b.as_para()).unwrap();
        let at = p.text.char_indices().filter(|(_, c)| *c == kition_doc_doc::para::OBJ).map(|(i, _)| i).next_back().unwrap();
        assert!(matches!(p.object_at(at), Some(InlineObject::CommentEnd { .. })));
        p.props_of_char(at).clone()
    };
    let (doc, written) = round_trip(&bytes);
    assert_eq!((end(&doc).font.as_deref(), end(&doc).size), (Some("Arial"), Some(12.0)));
    let again = kition_doc_docx::read(&written).unwrap();
    assert_eq!(end(&again), end(&doc));
    // A comment made without formatting is written without any.
    let mut plain = doc.clone();
    let block = plain.body.iter_mut().find(|b| b.as_para().is_some()).unwrap();
    let Block::Para(p) = std::sync::Arc::make_mut(block) else { unreachable!() };
    for r in p.runs.iter_mut() {
        r.props = Default::default();
    }
    let xml = part(&kition_doc_docx::write(&plain).unwrap(), "word/document.xml").unwrap();
    assert!(xml.contains(r#"<w:r><w:commentReference w:id="0"/></w:r>"#), "{xml}");
}

/// A table of contents as Word's Automatic Table writes it, the field beginning in the first entry
/// and ending in a paragraph of its own, under a "TOC Heading" whose style has the id `heading`.
/// The entries' style has the id `entry` and the name `name`.
fn automatic_toc(heading: &str, entry: &str, name: &str) -> Vec<u8> {
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:styles {NS}><w:style w:type="paragraph" w:default="1" w:styleId="a"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="{heading}"><w:name w:val="TOC Heading"/></w:style><w:style w:type="paragraph" w:styleId="{entry}"><w:name w:val="{name}"/></w:style></w:styles>"#
    );
    let line = |text: &str, begin: &str| format!(r#"<w:p><w:pPr><w:pStyle w:val="{entry}"/></w:pPr>{begin}<w:r><w:t>{text}</w:t></w:r></w:p>"#);
    let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
    let body = format!(
        r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:pPr><w:pStyle w:val="{heading}"/></w:pPr><w:r><w:t>Contents</w:t></w:r></w:p>{}{}{}<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt><w:p><w:r><w:t>Body</w:t></w:r></w:p>"#,
        line("One", begin),
        line("Two", ""),
        line("Three", "")
    );
    package(
        &body,
        r#"<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
        &[("word/styles.xml", &styles)],
    )
}

/// A localized Word gives the TOC's styles other ids; their names stay. Chinese, German, French.
#[test]
fn a_localized_toc_keeps_the_field_around_every_entry() {
    for (heading, entry) in [("TOC", "TOC1"), ("Inhaltsverzeichnisberschrift", "Verzeichnis1"), ("En-ttedetabledesmatires", "TM1")] {
        let (doc, written) = round_trip(&automatic_toc(heading, entry, "toc 1"));
        let xml = part(&written, "word/document.xml").unwrap();
        let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{entry}: {s}: {xml}"));
        let (first, last) = (at(">One<"), at(">Three<"));
        let (begin, end) = (at(r#"fldCharType="begin""#), at(r#"fldCharType="end""#));
        assert!(begin < first && end > last && end < at(">Body<"), "{entry}: the field must span the entries: {xml}");
        assert_eq!(xml.matches(r#"fldCharType="begin""#).count(), 1, "{xml}");
        // The heading holds the field, as for the TOC Kition Doc inserts; and so it stays.
        let holder = doc.body[0].as_para().unwrap();
        assert!(matches!(holder.objects.first(), Some(kition_doc_doc::InlineObject::Field { .. })), "{:?}", holder.objects);
        let (_, again) = round_trip(&written);
        let bare = |x: &str| x.replace("<w:pPr></w:pPr>", "");
        assert_eq!(bare(&part(&again, "word/document.xml").unwrap()), bare(&xml), "{entry}");
    }
}

/// Entries the writer does not know as such keep the field: moved to the heading it would be
/// written empty there, with every entry outside it.
#[test]
fn a_toc_field_stays_on_paragraphs_that_are_no_entries() {
    let (doc, written) = round_trip(&automatic_toc("TOC", "Own", "My Entry"));
    assert!(doc.body[0].as_para().unwrap().objects.is_empty());
    let xml = part(&written, "word/document.xml").unwrap();
    assert!(xml.find(">Contents<").unwrap() < xml.find(r#"fldCharType="begin""#).unwrap(), "{xml}");
    assert!(xml.find(r#"<w:pStyle w:val="Own"/>"#).unwrap() < xml.find(r#"fldCharType="begin""#).unwrap(), "{xml}");
}

/// Words are written as files have them, saying that their space is kept only where they begin or
/// end with some, so that what compares a saved file with its template finds the paragraphs nobody
/// changed as they were.
#[test]
fn words_say_that_their_space_is_kept_only_where_they_have_some() {
    let body = [
        r#"<w:p><w:r><w:t>Harbour works, stage 2</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Harbour </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve"> works</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>One  two</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve"> </w:t></w:r></w:p>"#,
    ];
    let (doc, written) = round_trip(&package(&body.concat(), "", &[]));
    let texts: Vec<String> = doc.body.iter().filter_map(|block| block.as_para()).map(|p| p.text.to_string()).collect();
    assert_eq!(texts, ["Harbour works, stage 2", "Harbour  works", "One  two", " "]);
    let xml = part(&written, "word/document.xml").unwrap();
    for words in [
        "<w:t>Harbour works, stage 2</w:t>",
        r#"<w:t xml:space="preserve">Harbour </w:t>"#,
        "<w:t>One  two</w:t>",
        r#"<w:t xml:space="preserve"> </w:t>"#,
    ] {
        assert!(xml.contains(words), "{words}: {xml}");
    }
    let (again, _) = round_trip(&written);
    let read: Vec<String> = again.body.iter().filter_map(|block| block.as_para()).map(|p| p.text.to_string()).collect();
    assert_eq!(read, texts);
}

/// A text's properties are a sequence (CT_RPr): the fitted width comes after the shading, the two
/// lines in one after the language.
#[test]
fn a_texts_properties_are_written_in_the_order_of_the_standard() {
    let props = r#"<w:sz w:val="24"/><w:szCs w:val="24"/><w:shd w:val="clear" w:color="auto" w:fill="FFFF00"/><w:fitText w:val="960" w:id="7"/><w:vertAlign w:val="superscript"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/><w:eastAsianLayout w:id="2" w:combine="1"/>"#;
    let (_, written) = round_trip(&package(&format!("<w:p><w:r><w:rPr>{props}</w:rPr><w:t>Harbour</w:t></w:r></w:p>"), "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let start = xml.find("<w:r><w:rPr>").unwrap_or_else(|| panic!("{xml}"));
    let names: Vec<&str> = xml[start..].split("<w:").skip(3).map(|e| e.split([' ', '/', '>']).next().unwrap_or_default()).take(7).collect();
    assert_eq!(names, ["sz", "szCs", "shd", "fitText", "vertAlign", "lang", "eastAsianLayout"], "{xml}");
}

/// A cross-reference to a bookmark that runs over a paragraph mark: its result does too.
#[test]
fn a_cross_reference_over_two_paragraphs_keeps_its_field_around_both() {
    let body = r#"<w:p><w:r><w:t xml:space="preserve">See: </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> REF two </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>beta</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let (doc, written) = round_trip(&package(body, "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s}: {xml}"));
    let order = [
        at(r#"fldCharType="begin""#),
        at(" REF two "),
        at(r#"fldCharType="separate""#),
        at(">one<"),
        at("</w:p>"),
        at(">beta<"),
        at(r#"fldCharType="end""#),
    ];
    assert!(order.is_sorted(), "the result stays inside the field: {xml}");
    assert_eq!(xml.matches("fldCharType=").count(), 3, "{xml}");
    assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
}

/// So it does when its code has a field in it, and what its start holds stays with it.
#[test]
fn a_cross_reference_over_two_paragraphs_keeps_its_code_and_its_data() {
    let run = |inner: &str| format!("<w:r>{inner}</w:r>");
    let mark = |kind: &str| run(&format!(r#"<w:fldChar w:fldCharType="{kind}"/>"#));
    let code = |text: &str| run(&format!(r#"<w:instrText xml:space="preserve">{text}</w:instrText>"#));
    let data = r#"<w:fldChar w:fldCharType="begin"><w:fldData xml:space="preserve">QUJD</w:fldData></w:fldChar>"#;
    let nested = [mark("begin"), code(" DOCVARIABLE target "), mark("separate"), run("<w:t>two</w:t>"), mark("end")].concat();
    for (start, inner, ends) in [(run(data), "two".to_owned(), 3), (mark("begin"), String::new(), 6)] {
        let code = if inner.is_empty() { [code(" REF "), nested.clone(), code(" ")].concat() } else { code(&format!(" REF {inner} ")) };
        let body = format!(
            r#"<w:p>{start}{code}{}<w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>beta</w:t></w:r>{}<w:r><w:t>!</w:t></w:r></w:p>"#,
            mark("separate"),
            mark("end")
        );
        let (doc, written) = round_trip(&package(&body, "", &[]));
        let xml = part(&written, "word/document.xml").unwrap();
        assert_eq!(xml.matches("fldCharType=").count(), ends, "{xml}");
        assert_eq!(xml.contains("QUJD"), ends == 3, "{xml}");
        assert_eq!(xml.contains(" DOCVARIABLE target "), ends == 6, "{xml}");
        let at = |s: &str| xml.rfind(s).unwrap_or_else(|| panic!("{s}: {xml}"));
        let order = [at(r#"fldCharType="separate""#), at(">one<"), at(">beta<"), at(r#"fldCharType="end""#), at(">!<")];
        assert!(order.is_sorted(), "the result stays inside the field: {xml}");
        assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
    }
}

/// A cross-reference to a bookmark over several paragraphs, or over the beginning of a table, has a
/// result that begins in one paragraph and ends in another one: the field is still around all of it
/// when the document is saved.
#[test]
fn a_cross_reference_stays_around_a_result_that_ends_in_another_paragraph() {
    let begin = r#"<w:p><w:r><w:t xml:space="preserve">See: </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> REF two \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>one</w:t></w:r></w:p>"#;
    let end = r#"<w:p><w:r><w:t>beta</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t>, and on</w:t></w:r></w:p>"#;
    let grid = r#"<w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>"#;
    let table = format!(r#"<w:tbl>{grid}<w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc><w:tc>{end}</w:tc></w:tr></w:tbl><w:p/>"#);
    for body in [format!("{begin}{end}"), format!("{begin}{table}")] {
        let (doc, written) = round_trip(&package(&body, "", &[]));
        let xml = part(&written, "word/document.xml").unwrap();
        let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s}: {xml}"));
        let order = [
            at(r#"fldCharType="begin""#),
            at("REF two"),
            at(r#"fldCharType="separate""#),
            at(">one<"),
            at("</w:p>"),
            at(">beta<"),
            at(r#"fldCharType="end""#),
            at(">, and on<"),
        ];
        assert!(order.is_sorted(), "the result stays in the field: {xml}");
        assert_eq!(xml.matches("fldCharType=").count(), 3, "{xml}");
        assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
    }
}

/// Two of them that cross at the edge of a table stay the two they are.
#[test]
fn two_cross_references_that_cross_a_table_s_edge_stay() {
    let run = |inside: &str| format!("<w:r>{inside}</w:r>");
    let mark = |kind: &str| run(&format!(r#"<w:fldChar w:fldCharType="{kind}"/>"#));
    let start = |name: &str| format!("{}{}{}", mark("begin"), run(&format!("<w:instrText>REF {name}</w:instrText>")), mark("separate"));
    let text = |text: &str| run(&format!("<w:t>{text}</w:t>"));
    let body = format!(
        r#"<w:p>{}{}</w:p><w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p>{}{}{}{}</w:p></w:tc></w:tr></w:tbl><w:p>{}{}{}</w:p>"#,
        start("a"),
        text("one"),
        text("two"),
        mark("end"),
        start("b"),
        text("three"),
        text("four"),
        mark("end"),
        text("five"),
    );
    let (doc, written) = round_trip(&package(&body, "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let marks: Vec<&str> = xml.split("fldCharType=\"").skip(1).map(|rest| rest.split('"').next().unwrap()).collect();
    assert_eq!(marks, ["begin", "separate", "end", "begin", "separate", "end"], "{xml}");
    let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s}: {xml}"));
    assert!([at("REF a"), at(">one<"), at(">two<"), at("REF b"), at(">three<"), at(">four<"), at(">five<")].is_sorted(), "{xml}");
    assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
}

/// The code of a cross-reference over paragraphs is written in the runs it had.
#[test]
fn the_code_of_a_cross_reference_over_paragraphs_keeps_its_runs() {
    let body = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> REF </w:instrText></w:r><w:r><w:rPr><w:b/><w:color w:val="FF0000"/></w:rPr><w:instrText>two</w:instrText></w:r><w:r><w:instrText xml:space="preserve"> \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let (doc, written) = round_trip(&package(body, "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let runs: Vec<(bool, &str)> = xml
        .split("<w:r>")
        .filter(|run| run.contains("<w:instrText"))
        .map(|run| (run.contains(r#"<w:color w:val="FF0000"/>"#), run.split("</w:instrText>").next().unwrap().rsplit('>').next().unwrap()))
        .collect();
    assert_eq!(runs, [(false, " REF "), (true, "two"), (false, " \\h ")], "{xml}");
    assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
}

/// A field in the code of a cross-reference over paragraphs stays there, and the result around it.
#[test]
fn a_field_in_the_code_of_a_cross_reference_over_paragraphs_stays() {
    let mark = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let code = |text: &str| format!(r#"<w:r><w:instrText xml:space="preserve">{text}</w:instrText></w:r>"#);
    let words = |text: &str| format!("<w:r><w:t>{text}</w:t></w:r>");
    let field = [mark("begin"), code(" REF "), mark("begin"), code(" DOCPROPERTY part "), mark("separate"), words("two"), mark("end")].concat();
    let rest = [code(r" \h "), mark("separate"), words("one")].concat();
    let body = format!("<w:p>{field}{rest}</w:p><w:p>{}{}</w:p>", words("beta"), mark("end"));
    let (doc, written) = round_trip(&package(&body, "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let said = [
        "\"begin\"",
        " REF ",
        "\"begin\"",
        " DOCPROPERTY part ",
        "\"separate\"",
        ">two<",
        "\"end\"",
        r" \h ",
        "\"separate\"",
        ">one<",
        ">beta<",
        "\"end\"",
    ];
    let mut rest = xml.as_str();
    for next in said {
        rest = rest.split_once(next).unwrap_or_else(|| panic!("{next}: {xml}")).1;
    }
    assert_eq!(xml.matches("fldCharType=").count(), 6, "{xml}");
    assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
}

/// A field in a field's code keeps the formatting of its runs, its lock, and its place for a result
/// that is empty, also where the result around it runs over paragraphs. One whose code is too long to be
/// kept beside such a result is there all the same.
#[test]
fn a_field_in_a_code_keeps_its_runs_its_lock_and_its_empty_result() {
    let run = |look: &str, inner: &str| format!("<w:r>{look}{inner}</w:r>");
    let mark = |kind: &str| run("", &format!(r#"<w:fldChar w:fldCharType="{kind}"/>"#));
    let code = |look: &str, text: &str| run(look, &format!(r#"<w:instrText xml:space="preserve">{text}</w:instrText>"#));
    let red = r#"<w:rPr><w:color w:val="FF0000"/></w:rPr>"#;
    let locked = run("", r#"<w:fldChar w:fldCharType="begin" w:fldLock="1"/>"#);
    let inner = [locked, code("", " DOCPROPERTY "), code(red, "part"), code("", " "), mark("separate"), mark("end")].concat();
    let words = |text: &str| run("", &format!("<w:t>{text}</w:t>"));
    let field = |inner: &str, between: &str| {
        let start = [mark("begin"), code("", " REF two"), inner.to_owned(), code("", r" \h "), mark("separate"), words("one")].concat();
        format!("<w:p>{start}{between}{}{}</w:p>", words("beta"), mark("end"))
    };
    for between in ["", "</w:p><w:p>"] {
        let (doc, written) = round_trip(&package(&field(&inner, between), "", &[]));
        let xml = part(&written, "word/document.xml").unwrap();
        assert_eq!(xml.matches("fldCharType=").count(), 6, "{xml}");
        let mut rest = xml.as_str();
        for next in [
            "\"begin\"",
            " REF two",
            "w:fldLock=\"1\"",
            " DOCPROPERTY ",
            "FF0000",
            ">part<",
            "\"separate\"",
            "\"end\"",
            r" \h ",
            "\"separate\"",
            "one",
            "beta",
            "\"end\"",
        ] {
            rest = rest.split_once(next).unwrap_or_else(|| panic!("{next}: {xml}")).1;
        }
        assert_eq!(xml.matches("FF0000").count(), 1, "{xml}");
        assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
    }
    let long = format!("DOCPROPERTY {}", "x".repeat(1_100_000));
    let inner = [mark("begin"), code("", &long), mark("separate"), words("2"), mark("end")].concat();
    let (_, written) = round_trip(&package(&field(&inner, "</w:p><w:p>"), "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    for there in [long.as_str(), "REF two", ">one<", ">beta<"] {
        assert!(xml.contains(there), "{} is there", there.get(..20).unwrap_or(there));
    }
}

/// A field that shows nothing is in the code of the one around it also where it ends that code, or begins
/// it, and the code around it is in spaces alone.
#[test]
fn a_field_that_shows_nothing_stays_at_the_end_of_a_code() {
    let mark = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
    let code = |text: &str| format!(r#"<w:r><w:instrText xml:space="preserve">{text}</w:instrText></w:r>"#);
    let nested = [mark("begin"), code(" DOCPROPERTY part "), mark("separate"), mark("end")].concat();
    let rest = [mark("separate"), "<w:r><w:t>one</w:t></w:r>".to_owned(), mark("end")].concat();
    let ends = [" REF ", "\"begin\"", " DOCPROPERTY part ", "\"separate\"", "\"end\"", "\"separate\"", ">one<", "\"end\""];
    let begins = ["\"begin\"", " DOCPROPERTY part ", "\"separate\"", "\"end\"", r" \h ", "\"separate\"", ">one<", "\"end\""];
    for (inside, said) in [
        ([code(" REF "), nested.clone(), code(" ")].concat(), ends),
        ([code(" REF "), nested.clone()].concat(), ends),
        ([code(" "), nested.clone(), code(r" \h ")].concat(), begins),
    ] {
        let body = format!("<w:p>{}{inside}{rest}</w:p>", mark("begin"));
        let (doc, written) = round_trip(&package(&body, "", &[]));
        let xml = part(&written, "word/document.xml").unwrap();
        let mut left = xml.split_once("\"begin\"").unwrap().1;
        for next in said {
            left = left.split_once(next).unwrap_or_else(|| panic!("{next}: {xml}")).1;
        }
        assert_eq!(xml.matches("fldCharType=").count(), 6, "{xml}");
        assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
    }
}

#[test]
fn ref_keeps_fields_inside_one_paragraph() {
    for inner in ["PAGE", "HYPERLINK place"] {
        let body = format!(
            r#"<w:p><w:fldSimple w:instr=" REF target "><w:r><w:t>before</w:t></w:r><w:fldSimple w:instr=" {inner} "><w:r><w:t>7</w:t></w:r></w:fldSimple><w:r><w:t>after</w:t></w:r></w:fldSimple></w:p>"#
        );
        let (doc, written) = round_trip(&package(&body, "", &[]));
        let xml = part(&written, "word/document.xml").unwrap();
        let mut rest = xml.as_str();
        for next in ["REF target", "\"separate\"", ">before<", inner, "\"separate\"", ">7<", "\"end\"", ">after<", "\"end\""] {
            rest = rest.split_once(next).unwrap_or_else(|| panic!("{next}: {xml}")).1;
        }
        assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
    }
}

#[test]
fn page_and_note_references_keep_both_paragraphs() {
    for name in ["PAGEREF", "noteref"] {
        let body = format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/><w:instrText> {name} two </w:instrText><w:fldChar w:fldCharType="separate"/><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        );
        let (doc, written) = round_trip(&package(&body, "", &[]));
        let xml = part(&written, "word/document.xml").unwrap();
        let at = |s: &str| xml.find(s).unwrap_or_else(|| panic!("{s}: {xml}"));
        assert!([at(name), at("\"separate\""), at(">one<"), at("</w:p>"), at(">two<"), at("\"end\"")].is_sorted(), "{xml}");
        assert_eq!(kition_doc_docx::read(&written).unwrap().body, doc.body);
    }
}

#[test]
fn a_new_file_keeps_the_whole_dropped_word() {
    let body = r#"<w:p><w:pPr><w:framePr w:dropCap="drop" w:lines="3"/></w:pPr><w:r><w:t>THE</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve"> quick fox</w:t></w:r></w:p>"#;
    let (_, written) = round_trip(&package(body, "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let (frame, rest) = xml.split_once("</w:p>").unwrap();
    assert!(frame.contains("w:framePr") && frame.contains(">THE<"), "{xml}");
    assert!(rest.contains("> quick fox<"), "{xml}");
}

#[test]
fn large_nested_code_stays_inside_a_reference_over_paragraphs() {
    let code = format!("DOCPROPERTY {}", "x".repeat(1_100_000));
    let body = format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/><w:instrText xml:space="preserve"> REF </w:instrText><w:fldChar w:fldCharType="begin"/><w:instrText>{code}</w:instrText><w:fldChar w:fldCharType="separate"/><w:t>place</w:t><w:fldChar w:fldCharType="end"/><w:fldChar w:fldCharType="separate"/><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    );
    let (_, written) = round_trip(&package(&body, "", &[]));
    let xml = part(&written, "word/document.xml").unwrap();
    let mut rest = xml.as_str();
    for next in ["REF ", &code, "\"separate\"", ">place<", "\"end\"", "\"separate\"", ">one<", "</w:p>", ">two<", "\"end\""] {
        rest = rest.split_once(next).expect("field and result in order").1;
    }
    let reopened = kition_doc_docx::read(&written).unwrap();
    let ranges = reopened.field_ranges(kition_doc_doc::StoryRef::Body);
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].instr, "REF place");
    assert_eq!(ranges[0].end.path, kition_doc_doc::Path::top(1));
}
