//! A saved Word file keeps what nobody changed as it was (`doc.file.docx`, kition-sdk
//! `kition_office_core::original`): the very file when nothing was changed; the very bytes of the
//! other parts, and in the changed one of the other paragraphs, when something was. The file here is
//! one another program wrote: its parts, relationships, notes and comments have names and numbers of
//! their own, and it holds things in every part that this kit does not read.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use base64::Engine;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const NAME: &str = "Letter.docx";
const RED: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
const MAIN: &str = "word/letter.xml";
const REMARKS: &str = "word/remarks.xml";
const NOTES: &str = "word/notes.xml";
const LOOKS: &str = "word/looks.xml";
const TOP: &str = "word/top.xml";

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const SPACES: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
    xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
    xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:own=\"urn:example:own\" mc:Ignorable=\"own\"";

/// The paragraphs of the letter, one each line.
const TITLE: &str = "<w:p w:rsidR=\"00A1\"><w:pPr><w:pStyle w:val=\"Kop\"/><w:ind w:leftChars=\"0\" w:left=\"840\"/></w:pPr><w:proofErr w:type=\"spellStart\"/>\
    <w:r w:rsidRPr=\"00A2\"><w:t>Harbour works</w:t></w:r><w:proofErr w:type=\"spellEnd\"/></w:p>";
const ASKED: &str = "<w:p w:rsidR=\"00A3\" own:by=\"hand\"><w:commentRangeStart w:id=\"4\"/><w:r><w:t>The quay wall is to be repaired</w:t></w:r>\
    <w:commentRangeEnd w:id=\"4\"/><w:r><w:commentReference w:id=\"4\"/></w:r><w:r><w:t xml:space=\"preserve\"> by May</w:t></w:r>\
    <w:r><w:footnoteReference w:id=\"7\"/></w:r><w:r><w:t>.</w:t></w:r></w:p>";
const PICTURE: &str = "<w:p><w:r><w:rPr><w:noProof/></w:rPr><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
    <wp:extent cx=\"952500\" cy=\"952500\"/><wp:docPr id=\"21\" name=\"Harbour\" descr=\"A red square\"/><wp:cNvGraphicFramePr/>\
    <a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
    <pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"21\" name=\"harbour.png\"/><pic:cNvPicPr/></pic:nvPicPr>\
    <pic:blipFill><a:blip r:embed=\"photo\" cstate=\"print\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
    <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"952500\" cy=\"952500\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
    </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>";
const CLOSE: &str = "<w:p w:rsidR=\"00A5\"><w:commentRangeStart w:id=\"9\"/><w:r><w:lastRenderedPageBreak/><w:t>Yours truly</w:t></w:r>\
    <w:commentRangeEnd w:id=\"9\"/><w:r><w:commentReference w:id=\"9\"/></w:r></w:p>";

fn row(id: &str, item: &str, cost: &str) -> String {
    let cell = |text: &str| {
        format!("<w:tc><w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/></w:tcPr><w:p w:rsidR=\"{id}\"><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>")
    };
    format!("<w:tr w:rsidR=\"{id}\" own:row=\"{id}\">{}{}</w:tr>", cell(item), cell(cost))
}

fn letter() -> String {
    let table = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"8000\" w:type=\"dxa\"/><w:tblLook w:val=\"04A0\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/><w:gridCol w:w=\"4000\"/></w:tblGrid>{}{}</w:tbl>",
        row("00B1", "Stone", "1200"),
        row("00B2", "Labour", "450")
    );
    let section = "<w:sectPr w:rsidR=\"00A6\"><w:headerReference w:type=\"default\" r:id=\"top\"/><w:pgSz w:w=\"11906\" w:h=\"16838\" w:code=\"9\"/>\
        <w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\
        <w:cols w:space=\"708\"/><w:printerSettings r:id=\"printer\"/></w:sectPr>";
    let body = [TITLE, ASKED, &table, PICTURE, CLOSE, section].join("\n");
    format!("{HEAD}<w:document {SPACES}>\n<!-- by hand -->\n<w:body>\n{body}\n</w:body>\n</w:document>")
}

type Parts = BTreeMap<String, Vec<u8>>;

/// The letter as another program wrote it.
fn file() -> Vec<u8> {
    let relationships = |list: &[(&str, &str, &str)]| {
        let one = |(id, kind, target): &(&str, &str, &str)| {
            let kind = if kind.contains(':') {
                (*kind).to_owned()
            } else {
                format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}")
            };
            format!("<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>")
        };
        format!(
            "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
            list.iter().map(one).collect::<String>()
        )
    };
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let types: String = [
        (MAIN, format!("{word}.document.main+xml")),
        (LOOKS, format!("{word}.styles+xml")),
        ("word/options.xml", format!("{word}.settings+xml")),
        (NOTES, format!("{word}.footnotes+xml")),
        (REMARKS, format!("{word}.comments+xml")),
        (TOP, format!("{word}.header+xml")),
        ("docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml".to_owned()),
        ("docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml".to_owned()),
    ]
    .iter()
    .map(|(name, kind)| format!("<Override PartName=\"/{name}\" ContentType=\"{kind}\"/>"))
    .collect();
    let types = format!(
        "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"bin\" ContentType=\"application/octet-stream\"/>{types}</Types>"
    );
    let in_file = [
        ("looks", "styles", "looks.xml"),
        ("options", "settings", "options.xml"),
        ("notes", "footnotes", "notes.xml"),
        ("remarks", "comments", "remarks.xml"),
        ("top", "header", "top.xml"),
        ("photo", "image", "pictures/harbour.png"),
        ("printer", "printerSettings", "printer.bin"),
        ("state", "http://example.com/relationships/state", "own/state.xml"),
    ];
    let looks = format!(
        "{HEAD}<w:styles {SPACES}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>\
         <w:latentStyles w:defLockedState=\"0\" w:count=\"376\"><w:lsdException w:name=\"Normal\" w:qFormat=\"1\"/></w:latentStyles>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Standaard\"><w:name w:val=\"Normal\"/><w:qFormat/><w:rsid w:val=\"00A1\"/></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Kop\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Standaard\"/><w:next w:val=\"Standaard\"/><w:qFormat/>\
         <w:rsid w:val=\"00A2\"/><w:pPr><w:ind w:leftChars=\"200\" w:left=\"420\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"32\"/></w:rPr></w:style></w:styles>"
    );
    let note =
        |id: &str, kind: &str, inside: &str| format!("<w:footnote{kind} w:id=\"{id}\"><w:p w:rsidR=\"00C1\"><w:r>{inside}</w:r></w:p></w:footnote>");
    let notes = [
        note("-1", " w:type=\"separator\"", "<w:separator/>"),
        note("0", " w:type=\"continuationSeparator\"", "<w:continuationSeparator/>"),
        note("7", "", "<w:t>Weather permitting</w:t>"),
    ]
    .concat();
    // The second in the text is the older one.
    let remark = |id: &str, date: &str, text: &str| {
        format!(
            "<w:comment w:id=\"{id}\" w:author=\"R. Lee\" w:initials=\"RL\" w:date=\"{date}\"><w:p w:rsidR=\"00D1\"><w:r><w:t>{text}</w:t></w:r></w:p></w:comment>"
        )
    };
    let remarks = remark("4", "2026-03-02T09:30:00Z", "Which wall?") + &remark("9", "2026-03-01T08:00:00Z", "Too formal");
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("[Content_Types].xml", types.into_bytes()),
        ("_rels/.rels", {
            let core = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
            relationships(&[("doc", "officeDocument", MAIN), ("core", core, "docProps/core.xml"), ("app", "extended-properties", "docProps/app.xml")]).into_bytes()
        }),
        (MAIN, letter().into_bytes()),
        ("word/_rels/letter.xml.rels", relationships(&in_file).into_bytes()),
        (LOOKS, looks.into_bytes()),
        ("word/options.xml", format!("{HEAD}<w:settings {SPACES}><w:zoom w:percent=\"130\"/><w:defaultTabStop w:val=\"708\"/><w:rsids><w:rsidRoot w:val=\"00A1\"/><w:rsid w:val=\"00A2\"/></w:rsids><own:setting/></w:settings>").into_bytes()),
        (NOTES, format!("{HEAD}<w:footnotes {SPACES}>{notes}</w:footnotes>").into_bytes()),
        (
            REMARKS,
            format!("{HEAD}<w:comments {SPACES}>{remarks}</w:comments>").into_bytes(),
        ),
        (TOP, format!("{HEAD}<w:hdr {SPACES}><w:p w:rsidR=\"00E1\"><w:r><w:t>Port office</w:t></w:r></w:p></w:hdr>").into_bytes()),
        ("word/pictures/harbour.png", base64::engine::general_purpose::STANDARD.decode(RED).unwrap()),
        ("word/printer.bin", b"tray 2".to_vec()),
        ("word/own/state.xml", b"<state xmlns=\"urn:example\">kept</state>".to_vec()),
        (
            "docProps/core.xml",
            format!("{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:creator>R. Lee</dc:creator><cp:contentStatus>Draft</cp:contentStatus></cp:coreProperties>").into_bytes(),
        ),
        (
            "docProps/app.xml",
            format!("{HEAD}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Manager>R. Lee</Manager><Company>Port office</Company></Properties>").into_bytes(),
        ),
    ];
    package(files)
}

fn package(files: Vec<(&str, Vec<u8>)>) -> Vec<u8> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn parts(bytes: &[u8]) -> Parts {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().to_string(), data)
        })
        .collect()
}

fn text(bytes: &[u8], name: &str) -> String {
    let parts = parts(bytes);
    String::from_utf8(parts.get(name).unwrap_or_else(|| panic!("no {name} in {:?}", parts.keys())).clone()).unwrap()
}

/// The parts of a package that are others in the next one, but for what the file says of its last save
/// (who, when, and how many words it has). None goes.
fn differ(before: &[u8], after: &[u8]) -> Vec<String> {
    let (before, after) = (parts(before), parts(after));
    assert_eq!(before.keys().filter(|name| !after.contains_key(*name)).collect::<Vec<_>>(), Vec::<&String>::new());
    before.iter().filter(|(name, data)| !name.starts_with("docProps/") && after.get(*name) != Some(data)).map(|(name, _)| name.clone()).collect()
}

/// [`differ`], where no part comes.
fn changed(before: &[u8], after: &[u8]) -> Vec<String> {
    assert_eq!(parts(after).len(), parts(before).len());
    differ(before, after)
}

/// The parts a new comment writes into: the text, the comments, and the lists that lead to what
/// belongs to it.
fn comment_added(before: &[u8], after: &[u8]) {
    let into = ["[Content_Types].xml", "word/_rels/letter.xml.rels", MAIN, REMARKS];
    let list = differ(before, after);
    assert!(list.iter().all(|name| into.contains(&name.as_str())), "{list:?}");
}

fn open(bytes: &[u8]) -> DocDocument {
    DocDocument::open(NAME, bytes).unwrap()
}

fn save(doc: &DocDocument) -> Vec<u8> {
    doc.save(Some(NAME)).unwrap()
}

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn replace(doc: &mut DocDocument, find: &str, with: &str) {
    run(doc, "edit.replace", json!({"text": find, "replacement": with, "all": true}));
}

/// A text without the ids of its paragraphs and rows, which are said once the place of a paragraph no
/// longer gives them, and without the namespace they are of.
fn without_ids(text: &str) -> String {
    let mut out = text.replace(" w14:textId=\"77777777\"", "").replace(" w14\"", "\"");
    out = out.replace(" xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"", "");
    while let Some(at) = out.find(" w14:paraId=\"") {
        out.replace_range(at..at + " w14:paraId=\"00000000\"".len(), "");
    }
    out
}

/// The text of the document with one paragraph changed, which has a number now: where the file gives
/// none, this kit's go by the words, and the next one to open it is to find the same.
fn one_changed(saved: &[u8]) -> String {
    let main = text(saved, MAIN);
    assert_eq!(main.matches("w14:paraId=").count(), 1, "{main}");
    without_ids(&main)
}

/// The comments of the file `before` are in the part of the comments of `after` as they were, but for
/// the ids of their paragraphs, by which what stands beside the comments names them. That part.
fn remarks_beside(before: &[u8], after: &[u8]) -> String {
    let part = text(before, REMARKS);
    let (from, to) = (part.find("<w:comment ").unwrap(), part.find("</w:comments>").unwrap());
    let remarks = text(after, REMARKS);
    let is = without_ids(&remarks);
    for one in part[from..to].split_inclusive("</w:comment>") {
        assert_eq!(is.matches(one).count(), 1, "{one}: {remarks}");
    }
    remarks
}

/// The letter's text with each of `pieces` in place of the paragraph it stands for.
fn with(pieces: &[(&str, &str)]) -> String {
    pieces.iter().fold(letter(), |text, (was, is)| {
        assert_eq!(text.matches(was).count(), 1, "{was}");
        text.replacen(was, is, 1)
    })
}

#[test]
fn a_file_nobody_changed_is_saved_as_it_is() {
    let file = file();
    let mut doc = open(&file);
    assert!(save(&doc) == file, "opened and saved: {:?}", changed(&file, &save(&doc)));
    // Reading changes nothing, and what was undone is not there.
    run(&mut doc, "comment.list", json!({}));
    assert!(save(&doc) == file, "read");
    replace(&mut doc, "truly", "sincerely");
    assert!(save(&doc) != file);
    run(&mut doc, "edit.undo", json!({}));
    assert!(save(&doc) == file, "changed and undone: {:?}", changed(&file, &save(&doc)));
}

/// The file opened with the state of the document a host kept beside it, which numbers the comments by
/// their dates: it is the file still, and so is what a change leaves of it.
#[test]
fn with_its_stored_state_it_is_the_file_too() {
    let file = file();
    let mut first = open(&file);
    let (snapshot, blobs) = (first.snapshot().unwrap(), first.blobs().unwrap());
    for unchanged in [true, false] {
        let mut doc = DocDocument::open_with_kdm_state_keeping(NAME, &file, &snapshot, &blobs, unchanged).unwrap();
        assert!(save(&doc) == file, "opened and saved ({unchanged}): {:?}", changed(&file, &save(&doc)));
        replace(&mut doc, "450", "475");
        let saved = save(&doc);
        assert_eq!(changed(&file, &saved), [MAIN]);
        assert_eq!(one_changed(&saved), with(&[(&row("00B2", "Labour", "450"), &row("00B2", "Labour", "475"))]));
    }
    // A comment the state holds and the file does not is added to those of the file.
    run(&mut first, "select.text", json!({"text": "Labour"}));
    run(&mut first, "comment.add", json!({"body": "Too low", "name": "Ada"}));
    let doc = DocDocument::open_with_kdm_state_keeping(NAME, &file, &first.snapshot().unwrap(), &first.blobs().unwrap(), true).unwrap();
    let saved = save(&doc);
    comment_added(&file, &saved);
    let remarks = remarks_beside(&file, &saved);
    assert!(remarks.contains("Too low"), "{remarks}");
}

#[test]
fn a_word_changed_leaves_the_rest_of_the_text_and_every_other_part_as_it_was() {
    let file = file();
    let mut doc = open(&file);
    replace(&mut doc, "Harbour", "Dock");
    let saved = save(&doc);
    assert_eq!(changed(&file, &saved), [MAIN]);
    let main = one_changed(&saved);
    let title = main.split_inclusive("</w:p>").next().unwrap();
    let title = title.split_once("<w:body>\n").unwrap().1.to_owned();
    assert!(title.contains("Dock works") && title.starts_with("<w:p w:rsidR=\"00A1\">"), "{title}");
    assert_eq!(main, with(&[(TITLE, &title)]), "nothing but the title");
    let (core, app) = (text(&saved, "docProps/core.xml"), text(&saved, "docProps/app.xml"));
    assert!(core.contains("<cp:contentStatus>Draft</cp:contentStatus>") && core.contains("dcterms:modified"), "{core}");
    assert!(app.contains("<Manager>R. Lee</Manager>"), "{app}");

    // The same in the table: the other row, and the other cell of this one.
    let mut doc = open(&file);
    replace(&mut doc, "450", "475");
    let saved = save(&doc);
    assert_eq!(changed(&file, &saved), [MAIN]);
    assert_eq!(one_changed(&saved), with(&[(&row("00B2", "Labour", "450"), &row("00B2", "Labour", "475"))]));
}

#[test]
fn a_file_saved_and_changed_again_keeps_the_rest_each_time() {
    let file = file();
    let mut doc = open(&file);
    replace(&mut doc, "450", "475");
    let first = save(&doc);
    doc.mark_saved();
    assert!(save(&doc) == first, "saved again");
    assert!(save(&open(&first)) == first, "opened and saved");
    replace(&mut doc, "1200", "1300");
    let second = save(&doc);
    assert_eq!(changed(&first, &second), [MAIN]);
    let rows = [(row("00B1", "Stone", "1200"), row("00B1", "Stone", "1300")), (row("00B2", "Labour", "450"), row("00B2", "Labour", "475"))];
    assert_eq!(without_ids(&text(&second, MAIN)), with(&rows.each_ref().map(|(was, is)| (was.as_str(), is.as_str()))));
}

#[test]
fn a_paragraph_put_in_and_one_taken_out_leave_the_others() {
    let file = file();
    let mut doc = open(&file);
    run(&mut doc, "paragraph.insert", json!({"before": 1, "text": "To the council"}));
    let saved = save(&doc);
    assert_eq!(changed(&file, &saved), [MAIN]);
    let main = without_ids(&text(&saved, MAIN));
    let (before, after) = letter().split_once(ASKED).map(|(a, b)| (a.to_owned(), format!("{ASKED}{b}"))).unwrap();
    assert!(main.starts_with(before.trim_end()) && main.ends_with(&after), "{main}");
    let new = main.get(before.trim_end().len()..main.len() - after.len()).unwrap();
    assert!(new.contains("To the council") && new.matches("<w:p>").count() + new.matches("<w:p ").count() == 1, "{new}");

    let mut doc = open(&saved);
    run(&mut doc, "select.text", json!({"text": "To the council"}));
    run(&mut doc, "paragraph.delete", json!({}));
    assert_eq!(without_ids(&text(&save(&doc), MAIN)), letter());
}

#[test]
fn a_new_comment_takes_a_number_of_its_own_and_the_other_stays() {
    let file = file();
    let mut doc = open(&file);
    run(&mut doc, "select.text", json!({"text": "Labour"}));
    run(&mut doc, "comment.add", json!({"body": "Too low", "name": "Ada"}));
    let saved = save(&doc);
    comment_added(&file, &saved);
    let remarks = remarks_beside(&file, &saved);
    assert!(remarks.contains("Too low"), "{remarks}");
    let main = text(&saved, MAIN);
    assert!(main.contains(ASKED) && main.contains(TITLE) && main.contains(PICTURE) && main.contains(CLOSE), "{main}");
    assert_eq!(["4", "9"].map(|id| remarks.matches(&format!("<w:comment w:id=\"{id}\"")).count()), [1, 1], "{remarks}");
    let read = run(&mut open(&saved), "comment.list", json!({})).to_string();
    assert!(read.contains("Which wall?") && read.contains("Too low"), "{read}");
    // When it was written stands beside the comments, by the id of its paragraph.
    let (ids, times) = (text(&saved, "word/commentsIds.xml"), text(&saved, "word/commentsExtensible.xml"));
    let paragraph = remarks.split("w14:paraId=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap();
    assert!(ids.contains(paragraph) && times.contains("w16cex:dateUtc=\""), "{ids} {times}");
}

#[test]
fn a_style_changed_leaves_the_text_and_the_other_styles() {
    let file = file();
    let mut doc = open(&file);
    run(&mut doc, "style.set", json!({"style": "Kop", "marks": {"italic": true}}));
    let saved = save(&doc);
    assert_eq!(changed(&file, &saved), [LOOKS]);
    let (was, is) = (text(&file, LOOKS), text(&saved, LOOKS));
    assert_eq!(
        is,
        was.replacen("<w:rPr><w:b/><w:sz w:val=\"32\"/>", "<w:rPr><w:b/><w:i/><w:iCs/><w:sz w:val=\"32\"/>", 1),
        "nothing but the italics"
    );
}

#[test]
fn as_a_file_of_another_kind_it_keeps_the_same_parts() {
    let file = file();
    let doc = open(&file);
    let saved = doc.save(Some("Letter.dotx")).unwrap();
    assert_eq!(changed(&file, &saved), ["[Content_Types].xml"]);
    assert!(text(&saved, "[Content_Types].xml").contains("wordprocessingml.template.main+xml"));
}

/// A small file with `body` as its text and `parts` beside it, each by what it is (`styles`) and with
/// what is in its root, or as a whole. A link leads out for each of `links`, by its id.
fn small(body: &str, parts: &[(&str, &str)], links: &[(&str, &str)]) -> Vec<u8> {
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let types: String =
        parts.iter().map(|(kind, _)| format!("<Override PartName=\"/word/{kind}.xml\" ContentType=\"{word}.{kind}+xml\"/>")).collect();
    let own =
        |kind: &str| if kind == "commentsExtended" { "http://schemas.microsoft.com/office/2011/relationships".to_owned() } else { office.to_owned() };
    let to_parts = parts
        .iter()
        .map(|(kind, _)| format!("<Relationship Id=\"{kind}\" Type=\"{}/{kind}\" Target=\"{kind}.xml\"/>", own(kind)))
        .collect::<String>();
    let to_links = links
        .iter()
        .map(|(id, to)| format!("<Relationship Id=\"{id}\" Type=\"{office}/hyperlink\" Target=\"{to}\" TargetMode=\"External\"/>"))
        .collect::<String>();
    let relationships = |all: &str| {
        format!("{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{all}</Relationships>").into_bytes()
    };
    let types = format!(
        "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"{word}.document.main+xml\"/>{types}</Types>"
    );
    let main = format!("{HEAD}<w:document {SPACES}><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>");
    let names: Vec<String> = parts.iter().map(|(kind, _)| format!("word/{kind}.xml")).collect();
    let mut files = vec![
        ("[Content_Types].xml", types.into_bytes()),
        ("_rels/.rels", relationships(&format!("<Relationship Id=\"doc\" Type=\"{office}/officeDocument\" Target=\"word/document.xml\"/>"))),
        ("word/document.xml", main.into_bytes()),
        ("word/_rels/document.xml.rels", relationships(&(to_parts + &to_links))),
    ];
    for (name, (kind, inside)) in names.iter().zip(parts) {
        let whole = if inside.starts_with("<?xml") { (*inside).to_owned() } else { format!("{HEAD}<w:{kind} {SPACES}>{inside}</w:{kind}>") };
        files.push((name, whole.into_bytes()));
    }
    package(files)
}

fn paragraph(properties: &str, text: &str) -> String {
    format!("<w:p>{properties}<w:r><w:t>{text}</w:t></w:r></w:p>")
}

const TEXT: &str = "word/document.xml";
const PARAGRAPHS: &str = "xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"";

#[test]
fn a_file_without_styles_gets_them_with_the_first_that_is_used() {
    let file = small(&(paragraph("", "One") + &paragraph("", "Two")), &[], &[]);
    let mut doc = open(&file);
    replace(&mut doc, "Two", "Three");
    assert!(!parts(&save(&doc)).contains_key("word/styles.xml"), "none is named");
    run(&mut doc, "style.apply", json!({"style": "Heading 1"}));
    let saved = save(&doc);
    assert!(text(&saved, TEXT).contains("<w:pStyle w:val=\"Heading1\"/>"));
    assert!(text(&saved, "word/styles.xml").contains("w:styleId=\"Heading1\""));
    assert!(text(&saved, "word/_rels/document.xml.rels").contains("/styles\"") && text(&saved, "[Content_Types].xml").contains("styles+xml"));
}

/// The lines above the notes have numbers too, not everywhere the same ones, and the settings name
/// them.
#[test]
fn a_first_footnote_leaves_the_lines_above_the_notes() {
    let line = |id: &str, kind: &str, prefix: &str| {
        format!(
            "<{prefix}:footnote {prefix}:id=\"{id}\" {prefix}:type=\"{kind}\"><{prefix}:p><{prefix}:r><{prefix}:{kind}/></{prefix}:r></{prefix}:p></{prefix}:footnote>"
        )
    };
    let lines = |prefix: &str| line("0", "separator", prefix) + &line("1", "continuationSeparator", prefix);
    let settings = ("settings", "<w:footnotePr><w:footnote w:id=\"0\"/><w:footnote w:id=\"1\"/></w:footnotePr>");
    let body = paragraph("", "One") + &paragraph("", "Two");
    let file = small(&body, &[("footnotes", &lines("w")), settings], &[]);
    let mut doc = open(&file);
    run(&mut doc, "footnote.insert", json!({"text": "Seen in May"}));
    let saved = save(&doc);
    let notes = text(&saved, "word/footnotes.xml");
    assert!(notes.contains(&lines("w")) && notes.contains("<w:footnote w:id=\"2\">") && notes.contains("Seen in May"), "{notes}");
    assert!(text(&saved, TEXT).contains("<w:footnoteReference w:id=\"2\"/>"));

    // The part is this kit's alone where the file calls its elements otherwise: the lines are there.
    let other = format!("{HEAD}<x:footnotes xmlns:x=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{}</x:footnotes>", lines("x"));
    let file = small(&body, &[("footnotes", &other), settings], &[]);
    let mut doc = open(&file);
    assert!(save(&doc) == file);
    run(&mut doc, "footnote.insert", json!({"text": "Seen in May"}));
    let notes = text(&save(&doc), "word/footnotes.xml");
    for id in ["0", "1", "2"] {
        assert_eq!(notes.matches(&format!("w:id=\"{id}\"")).count(), 1, "{notes}");
    }
}

/// A list started anew is one more of the same definition, by the numbers the file has for them; also
/// where the document was opened with its stored state, which numbers lists from one.
#[test]
fn a_list_started_anew_is_made_by_a_definition_of_the_file() {
    let item = |text: &str| paragraph("<w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"7\"/></w:numPr></w:pPr>", text);
    let numbering = "<w:abstractNum w:abstractNumId=\"9\" own:from=\"hand\"><w:multiLevelType w:val=\"singleLevel\"/><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/>\
        <w:numFmt w:val=\"decimal\"/><w:lvlText w:val=\"%1.\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"720\" w:hanging=\"360\"/></w:pPr></w:lvl></w:abstractNum>\
        <w:num w:numId=\"7\"><w:abstractNumId w:val=\"9\"/></w:num>";
    let file = small(&(item("One") + &item("Two") + &item("Three")), &[("numbering", numbering)], &[]);
    let mut first = open(&file);
    let stored = DocDocument::open_with_kdm_state_keeping(NAME, &file, &first.snapshot().unwrap(), &first.blobs().unwrap(), true).unwrap();
    for mut doc in [first, stored] {
        assert!(save(&doc) == file);
        run(&mut doc, "select.text", json!({"text": "Two"}));
        run(&mut doc, "paragraph.restartNumbering", json!({}));
        let saved = save(&doc);
        let lists = text(&saved, "word/numbering.xml");
        assert!(lists.contains(numbering), "{lists}");
        assert_eq!(lists.matches("<w:abstractNumId w:val=\"9\"/>").count(), 2, "{lists}");
        let ids: Vec<&str> = lists.split("<w:num w:numId=\"").skip(1).filter_map(|rest| rest.split('"').next()).collect();
        assert!(ids.len() == 2 && ids[0] == "7" && ids[1] != "7", "{lists}");
        let main = text(&saved, TEXT);
        assert_eq!([ids[0], ids[1]].map(|id| main.matches(&format!("<w:numId w:val=\"{id}\"/>")).count()), [1, 2], "{main}");
    }
}

/// Another program may have a second word for what this kit writes. Where that changed, the file's
/// word goes: it would be read after the new one, or before it.
#[test]
fn what_the_file_says_in_other_words_does_not_stay_beside_the_new() {
    let red = "<w:start w:val=\"single\" w:sz=\"4\" w:color=\"FF0000\"/>";
    let table = format!(
        "<w:tbl><w:tblPr><w:tblBorders>{red}</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/></w:tcPr>{}</w:tc></w:tr></w:tbl>",
        paragraph("", "Cell")
    );
    let link = "<w:p><w:hyperlink r:id=\"site\" w:anchor=\"old\" w:tooltip=\"Here\"><w:r><w:t>Site</w:t></w:r></w:hyperlink></w:p>";
    let styles = "<w:style w:type=\"paragraph\" w:styleId=\"Quiet\"><w:name w:val=\"Quiet\"/><w:hidden/><w:own/></w:style>\
        <w:style w:styleId=\"Plain\"><w:name w:val=\"Plain\"/><w:rPr><w:b/></w:rPr></w:style>";
    let file = small(&(table + link + &paragraph("", "End")), &[("styles", styles)], &[("site", "https://example.org/a")]);

    let mut doc = open(&file);
    run(&mut doc, "select.text", json!({"text": "Cell"}));
    run(&mut doc, "table.borders", json!({"kind": "left", "color": {"rgb": "#0000FF"}}));
    let main = text(&save(&doc), TEXT);
    assert!(main.contains("<w:left ") && main.contains("0000FF") && !main.contains("<w:start "), "{main}");

    let mut doc = open(&file);
    run(&mut doc, "select.text", json!({"text": "Site"}));
    run(&mut doc, "link.insert", json!({"url": "https://example.org/b"}));
    let saved = save(&doc);
    assert!(!text(&saved, TEXT).contains("w:anchor"), "{}", text(&saved, TEXT));
    assert!(text(&saved, "word/_rels/document.xml.rels").contains("https://example.org/b"));

    let mut doc = open(&file);
    run(&mut doc, "style.setVisibility", json!({"style": "Quiet", "hidden": false}));
    run(&mut doc, "style.set", json!({"style": "Plain", "marks": {"italic": true}}));
    let looks = text(&save(&doc), "word/styles.xml");
    assert!(!looks.contains("idden") && looks.contains("<w:own/>"), "{looks}");
    assert_eq!(looks.matches("w:styleId=\"Plain\"").count(), 1, "{looks}");
    assert!(looks.contains("<w:i/>"), "{looks}");
}

/// A space given in points is the space there is: what the file says of an automatic one, or of one
/// in lines, goes with it, and stays in the paragraphs nobody changed.
#[test]
fn a_space_given_takes_the_place_of_an_automatic_one() {
    let spaced = |text: &str| {
        let spacing = "<w:pPr><w:spacing w:before=\"100\" w:beforeLines=\"50\" w:beforeAutospacing=\"1\" w:after=\"100\" w:afterLines=\"50\" w:afterAutospacing=\"1\" w:line=\"300\"/></w:pPr>";
        paragraph(spacing, text)
    };
    let file = small(&[spaced("Stone"), spaced("Labour"), spaced("Paint")].concat(), &[], &[]);
    for (command, params) in [
        ("paragraph.set", json!({"props": {"spaceBefore": 12}})),
        ("paragraph.spacing", json!({"before": 12})),
        ("paragraph.set", json!({"props": {"spaceAfter": 12}})),
    ] {
        let mut doc = open(&file);
        run(&mut doc, "select.text", json!({"text": "Labour"}));
        run(&mut doc, command, params.clone());
        let main = text(&save(&doc), "word/document.xml");
        // What it says of the space on the other side stays, in whatever order.
        let (given, other) = if params["props"]["spaceAfter"].is_null() { ("before", "after") } else { ("after", "before") };
        let said = main.split("<w:spacing ").nth(2).unwrap().split("/>").next().unwrap();
        let has = |what: &str| format!(" {said} ").contains(&format!(" w:{what}\" "));
        assert!(has(&format!("{given}=\"240")) && has("line=\"300"), "{command}: {said}");
        assert!(!said.contains(&format!("{given}Lines")) && !said.contains(&format!("{given}Autospacing")), "{command}: {said}");
        for left in ["=\"100", "Lines=\"50", "Autospacing=\"1"] {
            assert!(has(&format!("{other}{left}")), "{command}, {left}: {said}");
        }
        for other in ["Stone", "Paint"] {
            assert!(main.contains(&spaced(other)), "{command}, {other}: {main}");
        }
    }
}

/// What the document has no place for, in a paragraph, a cell, a section and the settings: it stays
/// when something else changed, and when the words beside it did.
#[test]
fn what_the_document_has_no_place_for_stays_beside_what_changed() {
    let tab = "<w:ptab w:relativeTo=\"margin\" w:alignment=\"center\" w:leader=\"none\"/>";
    let dots = "<w:em w:val=\"dot\"/>";
    let frame = "<w:framePr w:wrap=\"around\" w:vAnchor=\"text\" w:hAnchor=\"margin\" w:xAlign=\"right\" w:y=\"1\"/>";
    let low = "<w:hideMark/>";
    let inserted = "<w:trPr><w:ins w:id=\"31\" w:author=\"R. Lee\" w:date=\"2026-03-02T09:30:00Z\"/></w:trPr>";
    let control = "<w:sdt><w:sdtPr><w:alias w:val=\"Cost\"/><w:tag w:val=\"cost\"/><w:id w:val=\"77\"/>";
    let notes = "<w:footnotePr><w:pos w:val=\"beneathText\"/><w:numFmt w:val=\"upperLetter\"/><w:numRestart w:val=\"eachSect\"/></w:footnotePr>\
        <w:endnotePr><w:numFmt w:val=\"lowerRoman\"/></w:endnotePr>";
    let edge = "<w:pgBorders w:offsetFrom=\"page\"><w:top w:val=\"single\" w:sz=\"4\" w:space=\"24\" w:color=\"auto\"/></w:pgBorders>";
    let chapters = "w:chapStyle=\"1\" w:chapSep=\"colon\"";
    let formats = "<w:documentProtection w:formatting=\"1\" w:enforcement=\"1\"/>";

    let cell = |text: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{low}</w:tcPr>{}</w:tc>", paragraph("", text));
    let table = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"4000\" w:type=\"dxa\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid>\
         <w:tr>{inserted}{}{control}<w:showingPlcHdr/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt></w:tr></w:tbl>",
        cell("Stone"),
        cell("Price")
    );
    let section = format!(
        "<w:sectPr>{notes}<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/>\
         {edge}<w:pgNumType {chapters}/></w:sectPr>"
    );
    let body = [
        paragraph("", "Quay"),
        format!("<w:p><w:r><w:t>Left</w:t></w:r><w:r>{tab}</w:r><w:r><w:t>Middle</w:t></w:r></w:p>"),
        format!("<w:p><w:r><w:rPr>{dots}</w:rPr><w:t>Marked</w:t></w:r></w:p>"),
        paragraph(&format!("<w:pPr>{frame}</w:pPr>"), "Framed"),
        table,
        paragraph(&format!("<w:pPr>{section}</w:pPr>"), "Over"),
        paragraph("", "End"),
    ];
    let file = small(&body.concat(), &[("settings", formats)], &[]);
    let all = [tab, dots, frame, low, inserted, control, notes, edge, chapters, formats];
    let stay = |doc: &DocDocument, what: &str| {
        let saved = save(doc);
        let said = text(&saved, TEXT) + &text(&saved, "word/settings.xml");
        for one in all {
            assert!(said.contains(one), "{what}: {one} is gone: {said}");
        }
        said
    };
    for word in ["Quay", "Marked", "Framed", "Stone", "Price", "Over", "End"] {
        let mut doc = open(&file);
        replace(&mut doc, word, "Other");
        let said = stay(&doc, word);
        assert!(said.contains("<w:t>Other</w:t>") && !said.contains(&format!("<w:t>{word}</w:t>")), "{said}");
        // The hint goes with the first word that is filled in.
        assert_eq!(said.contains("<w:showingPlcHdr/>"), word != "Price", "{said}");
        assert_eq!(said.matches(low).count(), 2, "{said}");
    }
    let mut doc = open(&file);
    run(&mut doc, "caret.docStart", json!({}));
    run(&mut doc, "page.pageNumberFormat", json!({"format": "upperRoman"}));
    assert!(stay(&doc, "the numbers of the pages").contains("w:fmt=\"upperRoman\""));
}

/// A chart of the newer kinds (a treemap, a waterfall: `cx:chart`), of which this kit shows the
/// picture the file has for it, stays the chart it is when its own paragraph is written again.
#[test]
fn a_chart_of_a_newer_kind_stays_a_chart() {
    let kind = "http://schemas.microsoft.com/office/drawing/2014/chartex";
    let frame = |what: &str| {
        format!(
            "<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"952500\" cy=\"952500\"/><wp:docPr id=\"7\" name=\"Chart 7\"/>\
             <wp:cNvGraphicFramePr/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\">{what}</a:graphic></wp:inline></w:drawing>"
        )
    };
    let chart = frame(&format!("<a:graphicData uri=\"{kind}\"><cx:chart xmlns:cx=\"{kind}\" r:id=\"tree\"/></a:graphicData>"));
    let picture = frame(
        "<a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
         <pic:nvPicPr><pic:cNvPr id=\"7\" name=\"Chart 7\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"shown\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData>",
    );
    let both = format!(
        "<mc:AlternateContent><mc:Choice xmlns:cx1=\"http://schemas.microsoft.com/office/drawing/2015/9/8/chartex\" Requires=\"cx1\">{chart}</mc:Choice>\
         <mc:Fallback>{picture}</mc:Fallback></mc:AlternateContent>"
    );
    let plain = small(&format!("<w:p><w:r><w:t>Before</w:t></w:r><w:r>{both}</w:r></w:p>{}", paragraph("", "After")), &[], &[]);
    // The chart's part and the picture's, with the relationships to them.
    let mut files = parts(&plain);
    let links = text(&plain, "word/_rels/document.xml.rels").replace(
        "</Relationships>",
        "<Relationship Id=\"tree\" Type=\"http://schemas.microsoft.com/office/2014/relationships/chartEx\" Target=\"charts/chartEx1.xml\"/>\
         <Relationship Id=\"shown\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"media/image1.png\"/></Relationships>",
    );
    let types = text(&plain, "[Content_Types].xml")
        .replace("</Types>", "<Default Extension=\"png\" ContentType=\"image/png\"/><Override PartName=\"/word/charts/chartEx1.xml\" ContentType=\"application/vnd.ms-office.chartex+xml\"/></Types>");
    let space = format!(
        "{HEAD}<cx:chartSpace xmlns:cx=\"{kind}\"><cx:chart><cx:plotArea><cx:plotAreaRegion><cx:series layoutId=\"treemap\"/></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"
    );
    files.insert("word/_rels/document.xml.rels".into(), links.into_bytes());
    files.insert("[Content_Types].xml".into(), types.into_bytes());
    files.insert("word/charts/chartEx1.xml".into(), space.clone().into_bytes());
    files.insert("word/media/image1.png".into(), base64::engine::general_purpose::STANDARD.decode(RED).unwrap());
    let file = package(files.iter().map(|(name, bytes)| (name.as_str(), bytes.clone())).collect());
    for word in ["Before", "After"] {
        let mut doc = open(&file);
        replace(&mut doc, word, "Other");
        let saved = save(&doc);
        let said = text(&saved, TEXT);
        assert!(said.contains("Other") && said.contains(&chart), "{word}: {said}");
        assert_eq!(text(&saved, "word/charts/chartEx1.xml"), space);
        assert!(text(&saved, "word/_rels/document.xml.rels").contains("Id=\"tree\""));
    }
}

/// So does what stands in a header, in a text box and around a table of contents, and an old control
/// that has no picture: beside a change elsewhere, and beside one in the very words next to it.
#[test]
fn what_stands_in_a_header_a_box_and_a_contents_list_stays_too() {
    let tab = |to: &str| format!("<w:ptab w:relativeTo=\"margin\" w:alignment=\"{to}\" w:leader=\"none\"/>");
    let alone = |to: &str| format!("<w:r>{}</w:r>", tab(to));
    let word = |text: &str| format!("<w:r><w:t>{text}</w:t></w:r>");
    let line = format!("<w:p>{}{}{}{}{}</w:p>", word("West"), alone("center"), word("Harbour"), alone("right"), word("East"));
    let header = format!("{HEAD}<w:hdr {SPACES}>{line}</w:hdr>");
    let control =
        "<w:r><w:object w:dxaOrig=\"225\" w:dyaOrig=\"225\"><w:control w:name=\"DefaultOcxName\" w:shapeid=\"_x0000_i1030\"/></w:object></w:r>";
    let named = |id: u32, name: &str| {
        format!("<w:sdt><w:sdtPr><w:alias w:val=\"{name}\"/><w:tag w:val=\"{name}\"/><w:id w:val=\"{id}\"/></w:sdtPr><w:sdtContent>")
    };
    let boxed = format!(
        "<w:p><w:r><w:pict><v:shape xmlns:v=\"urn:schemas-microsoft-com:vml\" id=\"box\" style=\"position:absolute;width:200pt;height:60pt\">\
         <v:textbox><w:txbxContent>{}{}</w:sdtContent></w:sdt></w:txbxContent></v:textbox></v:shape></w:pict></w:r>{}</w:p>",
        named(41, "Addressee"),
        paragraph("", "Name"),
        word("Beside")
    );
    let list = |id: u32, of: &str| {
        let start = "<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> TOC \\o \"1-3\" </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>";
        format!(
            "<w:sdt><w:sdtPr><w:id w:val=\"{id}\"/><w:docPartObj><w:docPartGallery w:val=\"Table of Contents\"/><w:docPartUnique/></w:docPartObj></w:sdtPr>\
             <w:sdtContent><w:p>{start}{}<w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p></w:sdtContent></w:sdt>",
            word(of)
        )
    };
    let section = "<w:p><w:pPr><w:sectPr><w:headerReference w:type=\"default\" r:id=\"header\"/><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:pPr><w:r><w:t>Over</w:t></w:r></w:p>";
    let body = [
        paragraph("", "Quay"),
        format!("<w:p>{}{control}{}</w:p>", word("Before"), word("After")),
        boxed,
        list(51, "Chapters"),
        list(52, "Figures"),
        section.to_owned(),
        paragraph("", "End"),
    ];
    let file = small(&body.concat(), &[("header", &header)], &[]);
    let contents = "<w:docPartGallery w:val=\"Table of Contents\"/>";
    for word in ["Quay", "Before", "After", "Name", "Beside", "West", "Harbour", "East", "End"] {
        let mut doc = open(&file);
        replace(&mut doc, word, "Other");
        let saved = save(&doc);
        let (main, top) = (text(&saved, TEXT), text(&saved, "word/header.xml"));
        assert_eq!((main.clone() + &top).matches("<w:t>Other</w:t>").count(), 1, "{word}: {main} {top}");
        assert!(main.contains(control), "{word}, the old control: {main}");
        assert!(main.contains(&named(41, "Addressee")), "{word}, the control in the box: {main}");
        assert_eq!(main.matches(contents).count(), 2, "{word}, the lists: {main}");
        for to in ["center", "right"] {
            assert_eq!(top.matches(&tab(to)).count(), 1, "{word}, the tab: {top}");
        }
        assert!(!top.contains("<w:tab/>"), "{word}: {top}");
    }
}

/// A tab that says where it goes and a break under its other name are a tab and a break to the
/// document: each is there once, whatever becomes of the words beside it.
#[test]
fn a_tab_and_a_break_of_another_kind_are_there_once() {
    let line = |sign: &str| format!("<w:p><w:r><w:t>Left</w:t></w:r><w:r>{sign}</w:r><w:r><w:rPr><w:i/></w:rPr><w:t>Middle</w:t></w:r></w:p>");
    for (sign, names) in [
        ("<w:ptab w:relativeTo=\"margin\" w:alignment=\"center\" w:leader=\"none\"/>", ["<w:ptab ", "<w:tab/>"]),
        ("<w:cr/>", ["<w:cr/>", "<w:br/>"]),
    ] {
        let file = small(&(line(sign) + &paragraph("", "End")), &[], &[]);
        let count = |text: &str| names.iter().map(|name| text.matches(name).count()).sum::<usize>();
        let mut doc = open(&file);
        run(&mut doc, "select.text", json!({"text": "Left"}));
        run(&mut doc, "format.bold", json!({}));
        let main = text(&save(&doc), TEXT);
        assert!(main.contains("<w:b/>") && count(&main) == 1, "{main}");
        // Other words before it or after it leave it where it is.
        for word in ["Left", "Middle"] {
            let mut doc = open(&file);
            replace(&mut doc, word, "Other");
            let main = text(&save(&doc), TEXT);
            assert!(main.contains(sign) && main.contains("<w:t>Other</w:t>") && count(&main) == 1, "{word}: {main}");
        }
    }
}

/// A symbol names its own font. It stays as the file has it until it gets another.
#[test]
fn a_symbol_takes_another_font() {
    let sign = "<w:sym w:font=\"Arial\" w:char=\"0041\"/>";
    let line = format!("<w:p><w:r><w:rPr><w:rFonts w:ascii=\"Arial\" w:hAnsi=\"Arial\"/></w:rPr>{sign}</w:r></w:p>");
    let file = small(&(line + &paragraph("", "End")), &[], &[]);
    for (command, params, stays) in [("format.bold", json!({}), true), ("format.fontName", json!({"fontFamily": "Georgia"}), false)] {
        let mut doc = open(&file);
        run(&mut doc, "select.text", json!({"text": "A"}));
        run(&mut doc, command, params);
        let main = text(&save(&doc), TEXT);
        assert_eq!((main.contains(sign), main.contains("Georgia")), (stays, !stays), "{main}");
    }
}

/// A row in which the first cell stands across two, with one that only continues it, and rows with
/// something around their cells: the words of a cell that is filled in are in that cell, and there
/// again when the file is opened.
#[test]
fn a_cell_among_empty_ones_is_filled_in_where_it_stands() {
    let cell = |properties: &str, words: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{properties}</w:tcPr>{words}</w:tc>");
    let control = |tag: &str, cell: &str| format!("<w:sdt><w:sdtPr><w:tag w:val=\"{tag}\"/></w:sdtPr><w:sdtContent>{cell}</w:sdtContent></w:sdt>");
    let named =
        |cell: &str| format!("<w:customXml w:element=\"cost\"><w:customXmlPr><w:attr w:name=\"a\" w:val=\"b\"/></w:customXmlPr>{cell}</w:customXml>");
    let table = |cells: &str| {
        let grid = "<w:gridCol w:w=\"2000\"/>".repeat(cells.matches("<w:tc>").count());
        format!("<w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid><w:tr>{cells}</w:tr></w:tbl>")
    };
    let (none, under) = ("<w:p/>", "<w:p><w:r><w:cr/></w:r></w:p>");
    let first = cell("<w:hMerge w:val=\"restart\"/>", &paragraph("", "Rent"));
    let joined = |around: &dyn Fn(&str, &str) -> String, words: &str| {
        first.clone() + &around("first", &cell("<w:hMerge/>", words)) + &around("second", &cell("", words))
    };
    let rent = cell("", &paragraph("", "Rent"));
    let bare = |_: &str, cell: &str| cell.to_owned();
    let list = |more: &str| {
        format!(
            "<w:sdt{more}><w:sdtPr><w:dropDownList><w:listItem w:displayText=\"Yes\" w:value=\"Y\"/></w:dropDownList></w:sdtPr>\
             <w:sdtContent>{}</w:sdtContent></w:sdt>",
            cell("", &paragraph("", "Yes"))
        )
    };
    let own = " xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let around = ["w:val=\"first\"", "w:val=\"second\"", "<w:hMerge/>"];
    let rows: [(String, usize, &[&str]); 7] = [
        // The rest of the cell before it is a cell of the file's, and none of the kit's.
        (joined(&control, none), 3, &around),
        (joined(&bare, none), 3, &around[2..]),
        (joined(&bare, under), 3, &around[2..]),
        (first.clone() + &cell("<w:hMerge/>", none) + &list("") + &cell("", none), 4, &["<w:hMerge/>", "w:value=\"Y\""]),
        (rent.clone() + &list(own) + &cell("", none), 3, &["w:value=\"Y\""]),
        (rent.clone() + &control("first", &cell("", none)) + &control("second", &cell("", none)), 3, &around[..2]),
        (rent.clone() + &named(&cell("", none)) + &named(&cell("", none)), 3, &["w:element=\"cost\""]),
    ];
    for (cells, count, stays) in rows {
        let file = small(&(table(&cells) + &paragraph("", "End")), &[], &[]);
        let mut doc = open(&file);
        // Into the last cell, which stands before the last paragraph.
        run(&mut doc, "caret.docEnd", json!({}));
        for _ in 0.."End".len() + 1 {
            run(&mut doc, "caret.left", json!({}));
        }
        run(&mut doc, "text.insert", json!({"text": "1200"}));
        let saved = save(&doc);
        let main = text(&saved, TEXT);
        assert_eq!((main.matches("1200").count(), main.matches("<w:tc>").count()), (1, count), "{main}");
        assert!(main.rfind("<w:tc>") < main.find("1200"), "{main}");
        assert!(stays.iter().all(|one| main.contains(one)), "{main}");
        let read = run(&mut open(&saved), "file.inspect", json!({"text": true})).to_string();
        assert!(read.contains("1200"), "{main}");
    }
}

/// What a control around a cell says of its value beside the words goes with them; it stays the control
/// it is. A cell across two columns that another program wrote as two keeps what is in both when it
/// gets another colour.
#[test]
fn a_control_around_a_cell_says_no_old_value() {
    let cell = |properties: &str, inside: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{properties}</w:tcPr>{inside}</w:tc>");
    let control = |kind: &str, words: &str| {
        let cell = cell("", &paragraph("", words));
        format!("<w:sdt><w:sdtPr><w:tag w:val=\"signed\"/>{kind}</w:sdtPr><w:sdtContent>{cell}</w:sdtContent></w:sdt>")
    };
    let table = |cells: &str| {
        format!("<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr>{cells}</w:tr></w:tbl>")
    };
    let end = paragraph("", "End");
    let form = "<w:dateFormat w:val=\"yyyy-MM-dd\"/>";
    let list = |last: &str| format!("<w:dropDownList{last}><w:listItem w:displayText=\"Yes\" w:value=\"Y\"/></w:dropDownList>");
    for (kind, stays) in [
        (format!("<w:date w:fullDate=\"2026-12-18T00:00:00Z\">{form}</w:date>"), format!("<w:date>{form}</w:date>")),
        (list(" w:lastValue=\"Y\""), list("")),
        (
            "<w14:checkbox xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\"><w14:checked w14:val=\"0\"/></w14:checkbox>".to_owned(),
            String::new(),
        ),
    ] {
        let file = small(&(table(&(control(&kind, "Before") + &cell("", &paragraph("", "Rent")))) + &end), &[], &[]);
        let after = |from: &str, to: &str| {
            let mut doc = open(&file);
            replace(&mut doc, from, to);
            text(&save(&doc), TEXT)
        };
        let filled = after("Before", "After");
        let said = format!("<w:sdtPr><w:tag w:val=\"signed\"/>{stays}</w:sdtPr><w:sdtContent><w:tc>");
        assert!(filled.contains(&said) && filled.contains("<w:t>After</w:t>"), "{filled}");
        let beside = after("Rent", "Food");
        assert!(beside.contains(&control(&kind, "Before")), "{beside}");
    }
    // In a table that stands in such a cell.
    let inside = paragraph("", "Rent") + &table(&control(&list(" w:lastValue=\"Y\""), "Yes")) + "<w:p/>";
    let joined = cell("<w:hMerge w:val=\"restart\"/><w:tcFitText/>", &inside) + &cell("<w:hMerge/>", &paragraph("", "Tax"));
    let mut doc = open(&small(&(table(&joined) + &end), &[], &[]));
    run(&mut doc, "select.text", json!({"text": "Rent"}));
    run(&mut doc, "table.shading", json!({"color": {"rgb": "#FF0000"}}));
    let saved = save(&doc);
    let main = text(&saved, TEXT);
    assert!(main.contains("FF0000") && main.contains(&control(&list(" w:lastValue=\"Y\""), "Yes")), "{main}");
    assert!(main.contains("<w:tcFitText/>") && main.contains(&cell("<w:hMerge/>", &paragraph("", "Tax"))), "{main}");
    assert!(run(&mut open(&saved), "file.inspect", json!({"text": true})).to_string().contains("Rent"));
}

/// A cell across two columns that another program wrote as two stays two when a column gets another
/// width or a new one comes between, with what is in both.
#[test]
fn a_cell_written_as_two_stays_two_when_the_columns_change() {
    let width = |width: u32, kind: &str| format!("<w:tcW w:w=\"{width}\" w:type=\"{kind}\"/>");
    let cell = |properties: &str, words: &str| format!("<w:tc><w:tcPr>{properties}</w:tcPr>{}</w:tc>", paragraph("", words));
    let edge = "<w:hMerge/><w:tcBorders><w:right w:val=\"single\" w:sz=\"8\" w:space=\"0\" w:color=\"FF0000\"/></w:tcBorders>";
    let first = |more: &str| cell(&format!("{more}<w:hMerge w:val=\"restart\"/><w:tcFitText/>"), "Rent");
    let second = |more: &str| cell(&format!("{more}{edge}"), "Tax");
    let own = width(2000, "dxa");
    let file = |joined: &str| {
        let (grid, rest) = ("<w:gridCol w:w=\"2000\"/>".repeat(3), ["Food", "Fuel", "Fees"].map(|words| cell(&own, words)).concat());
        let rows = format!("<w:tr>{joined}{}</w:tr><w:tr>{rest}</w:tr>", cell(&own, "Total"));
        small(&(format!("<w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid>{rows}</w:tbl>") + &paragraph("", "End")), &[], &[])
    };
    let after = |file: &[u8], at: &str, command: &str, params: &Value| {
        let mut doc = open(file);
        run(&mut doc, "select.text", json!({"text": at}));
        run(&mut doc, command, params.clone());
        save(&doc)
    };
    let to = |points: u32| json!({"width": points});
    let (half, whole) = (width(3500, "dxa"), width(4000, "dxa"));
    for (at, command, params, was, is) in [
        ("Total", "table.columnWidth", to(120), [&*own, &own], [&*own, &own]),
        ("Rent", "table.columnWidth", to(250), [&own, &own], [&half, &half]),
        // One that says no width at all, as other programs write them.
        ("Total", "table.columnWidth", to(120), ["", ""], [&whole, ""]),
        ("Rent", "table.properties", json!({"cell": {"width": null}}), [&own, &own], [&width(0, "auto"), &width(0, "auto")]),
    ] {
        let saved = after(&file(&(first(was[0]) + &second(was[1]))), at, command, &params);
        let joined = first(is[0]) + &second(is[1]);
        assert!(text(&saved, TEXT).contains(&joined), "{command} at {at}: {}", text(&saved, TEXT));
        // It is as wide when the file is opened again: the same once more leaves all as it is.
        assert!(text(&after(&saved, at, command, &params), TEXT).contains(&joined), "{command} at {at}, twice");
    }
    let saved = after(&file(&(first(&own) + &second(&own))), "Food", "table.insertColumnRight", &json!({}));
    let main = text(&saved, TEXT);
    assert_eq!((main.matches("<w:gridCol ").count(), main.matches("<w:gridSpan w:val=\"2\"/>").count()), (4, 1), "{main}");
    assert!(main.contains("<w:tcFitText/>") && main.contains(edge) && main.contains(">Tax<"), "{main}");
    let read = run(&mut open(&saved), "file.inspect", json!({"text": true})).to_string();
    assert!(read.contains("Rent") && read.contains("Total"), "{read}");
}

/// A drop cap is a paragraph of its own in a file, and the first letter of one in this kit. What the
/// file says of that paragraph (how high its line is) goes with the drop cap, and never to the other.
#[test]
fn what_a_file_says_of_a_drop_cap_goes_with_it() {
    for ids in [true, false] {
        let start = |id: &str| if ids { format!("<w:p {PARAGRAPHS} w14:paraId=\"{id}\">") } else { "<w:p>".to_owned() };
        let frame = start("00000011")
            + "<w:pPr><w:keepNext/><w:framePr w:dropCap=\"drop\" w:lines=\"3\" w:wrap=\"around\" w:vAnchor=\"text\" w:hAnchor=\"text\"/>\
               <w:spacing w:line=\"3049\" w:lineRule=\"exact\"/><w:textAlignment w:val=\"baseline\"/></w:pPr><w:r><w:t>L</w:t></w:r></w:p>";
        let properties = "<w:pPr><w:ind w:right=\"100\"/><w:textAlignment w:val=\"top\"/></w:pPr>";
        let rest = start("00000012") + properties + "<w:r><w:t>ong ago</w:t></w:r></w:p>";
        let file = small(&(frame.clone() + &rest + &paragraph("", "End")), &[], &[]);
        let after = |at: &str, command: &str, params: Value| {
            let mut doc = open(&file);
            run(&mut doc, "select.text", json!({"text": at}));
            run(&mut doc, command, params);
            text(&save(&doc), TEXT)
        };
        // A short one takes no more than its own words: the next paragraph is another.
        let main = after("End", "text.insert", json!({"text": "Other"}));
        assert!(main.contains(&(frame.clone() + &rest)) && main.contains("<w:t>Other</w:t>"), "{main}");
        let main = after("ago", "format.bold", json!({}));
        assert!(main.contains(&(frame.clone() + &start("00000012") + properties)) && main.contains("<w:b/>"), "{main}");
        // Without it the letter is one of the paragraph's, and so is what takes its place.
        for (at, command, params) in [("ago", "dropCap.set", json!({"lines": 0})), ("Long", "text.tab", json!({}))] {
            let main = after(at, command, params);
            assert!(main.contains(properties) && !main.contains("w:framePr") && !main.contains("3049"), "{command}: {main}");
            assert_eq!(main.contains("w14:paraId=\"00000012\""), ids, "{command}: {main}");
        }
    }
}

/// An answer has the range of what it answers. The file has the answer's marks first, this kit the
/// others: with the answer deleted nothing names it any more.
#[test]
fn a_deleted_answer_is_named_nowhere() {
    let mark = |what: &str, id: &str| format!("<w:{what} w:id=\"{id}\"/>");
    let sign = |id: &str| format!("<w:r>{}</w:r>", mark("commentReference", id));
    let body = [
        "<w:p>".to_owned(),
        mark("commentRangeStart", "2"),
        mark("commentRangeStart", "1"),
        "<w:r><w:t>Quay</w:t></w:r>".to_owned(),
        mark("commentRangeEnd", "2"),
        sign("2"),
        mark("commentRangeEnd", "1"),
        sign("1"),
        "</w:p>".to_owned(),
    ]
    .concat();
    let comment = |id: &str, text: &str| {
        format!(
            "<w:comment w:id=\"{id}\" w:author=\"Ada\" w:initials=\"A\" w:date=\"2026-03-0{id}T08:00:00Z\"><w:p {PARAGRAPHS} w14:paraId=\"0000000{id}\"><w:r><w:t>{text}</w:t></w:r></w:p></w:comment>"
        )
    };
    let threads = format!(
        "{HEAD}<w15:commentsEx xmlns:w15=\"http://schemas.microsoft.com/office/word/2012/wordml\"><w15:commentEx w15:paraId=\"00000001\" w15:done=\"0\"/>\
         <w15:commentEx w15:paraId=\"00000002\" w15:paraIdParent=\"00000001\" w15:done=\"0\"/></w15:commentsEx>"
    );
    let remarks = comment("1", "Which one?") + &comment("2", "The north one");
    let file = small(&(body + &paragraph("", "End")), &[("comments", &remarks), ("commentsExtended", &threads)], &[]);
    let mut doc = open(&file);
    assert!(save(&doc) == file);
    let all = run(&mut doc, "comment.list", json!({}));
    let answer = &all[0]["comments"][1]["id"];
    run(&mut doc, "comment.delete", json!({"id": answer}));
    let saved = save(&doc);
    let main = text(&saved, TEXT);
    assert!(!main.contains("w:id=\"2\"") && main.contains(&mark("commentReference", "1")), "{main}");
    assert!(!text(&saved, "word/comments.xml").contains("The north one"));
}

#[test]
fn macros_left_out_of_one_file_are_in_the_next() {
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    let mut all = parts(&small(&paragraph("", "One"), &[], &[]));
    let mut put = |name: &str, was: &str, is: &str| {
        let text = String::from_utf8(all.get(name).unwrap().clone()).unwrap();
        assert!(text.contains(was), "{text}");
        all.insert(name.to_owned(), text.replace(was, is).into_bytes());
    };
    put("[Content_Types].xml", word, "application/vnd.ms-word.document.macroEnabled.main+xml");
    put("[Content_Types].xml", "</Types>", "<Default Extension=\"bin\" ContentType=\"application/vnd.ms-office.vbaProject\"/></Types>");
    put(
        "word/_rels/document.xml.rels",
        "</Relationships>",
        "<Relationship Id=\"macros\" Type=\"http://schemas.microsoft.com/office/2006/relationships/vbaProject\" Target=\"vbaProject.bin\"/></Relationships>",
    );
    all.insert("word/vbaProject.bin".to_owned(), b"a project".to_vec());
    let file = package(all.iter().map(|(name, data)| (name.as_str(), data.clone())).collect());

    let mut doc = DocDocument::open("Letter.docm", &file).unwrap();
    replace(&mut doc, "One", "Two");
    let plain = doc.save(Some("Letter.docx")).unwrap();
    doc.mark_saved();
    assert!(!parts(&plain).contains_key("word/vbaProject.bin"));
    let saved = doc.save(Some("Letter.docm")).unwrap();
    assert_eq!(parts(&saved).get("word/vbaProject.bin").map(Vec::as_slice), Some(&b"a project"[..]));
    assert!(text(&saved, "[Content_Types].xml").contains("macroEnabled.main+xml"));
    assert!(text(&saved, "word/_rels/document.xml.rels").contains("vbaProject.bin"));
    // The one it is exported as has none either, and the answer says so.
    let answer = run(&mut doc, "file.export", json!({"format": "docx"}));
    let exported = base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap();
    assert!(!parts(&exported).contains_key("word/vbaProject.bin"));
    assert_eq!(answer["note"], "The .docx does not hold the document's macros.");
}

/// A signature is of the file as it was: exported with nothing changed it is that file, and signed; changed,
/// the Word document is not signed, and the answer says so.
#[test]
fn an_export_says_that_a_changed_document_is_signed_no_more() {
    let mut all = parts(&small(&paragraph("", "One"), &[], &[]));
    let origin = "<Relationship Id=\"signed\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/digital-signature/origin\" Target=\"_xmlsignatures/origin.sigs\"/></Relationships>";
    let kind = "<Default Extension=\"sigs\" ContentType=\"application/vnd.openxmlformats-package.digital-signature-origin\"/></Types>";
    for (name, was, is) in [("_rels/.rels", "</Relationships>", origin), ("[Content_Types].xml", "</Types>", kind)] {
        let text = String::from_utf8(all.get(name).unwrap().clone()).unwrap();
        assert!(text.contains(was), "{text}");
        all.insert(name.to_owned(), text.replace(was, is).into_bytes());
    }
    all.insert("_xmlsignatures/origin.sigs".to_owned(), Vec::new());
    let file = package(all.iter().map(|(name, data)| (name.as_str(), data.clone())).collect());

    let mut doc = open(&file);
    let export = |doc: &mut DocDocument| {
        let answer = run(doc, "file.export", json!({"format": "docx"}));
        (base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap(), answer["note"].clone())
    };
    let (exported, note) = export(&mut doc);
    assert!(exported == file && note.is_null(), "{note}");
    replace(&mut doc, "One", "Two");
    let (exported, note) = export(&mut doc);
    assert!(!text(&exported, "_rels/.rels").contains("digital-signature"));
    assert_eq!(note, "The .docx does not hold the digital signature of the file it was opened from, which was of that file as it was.");
}

/// Opened by the command an editor has for it, the file is the file as well.
#[test]
fn a_file_opened_by_command_is_saved_as_it_was() {
    let file = file();
    let mut doc = open(&small(&paragraph("", "Another"), &[], &[]));
    run(&mut doc, "file.open", json!({"path": NAME, "data": base64::engine::general_purpose::STANDARD.encode(&file)}));
    assert!(save(&doc) == file, "{:?}", differ(&file, &save(&doc)));
}

/// What a file says of itself stays out once it was taken out, and is back when that is undone.
#[test]
fn what_the_file_says_of_itself_comes_back_with_an_undo_alone() {
    let file = file();
    let mut doc = open(&file);
    run(&mut doc, "file.removeHiddenContent", json!({"remove": ["properties"]}));
    replace(&mut doc, "truly", "sincerely");
    let own = |bytes: &[u8]| {
        ["docProps/core.xml", "docProps/app.xml"]
            .map(|name| parts(bytes).get(name).map(|data| String::from_utf8_lossy(data).into_owned()).unwrap_or_default())
            .concat()
    };
    let taken = own(&save(&doc));
    assert!(!taken.contains("R. Lee") && !taken.contains("Port office"), "{taken}");
    run(&mut doc, "edit.undo", json!({}));
    run(&mut doc, "edit.undo", json!({}));
    assert!(save(&doc) == file, "{:?}", differ(&file, &save(&doc)));
    replace(&mut doc, "truly", "sincerely");
    let back = own(&save(&doc));
    assert!(back.contains("<Manager>R. Lee</Manager>") && back.contains("Draft"), "{back}");
}

/// A paragraph with a dropped letter, or word, as a file has it: `letter` in a frame of its own, in the
/// text or in the margin, with a line as high as that, and the `rest` after it.
fn dropped(place: &str, letter: &str, rest: &str) -> String {
    format!(
        "<w:p><w:pPr><w:keepNext/><w:framePr w:dropCap=\"{place}\" w:lines=\"3\" w:wrap=\"around\" w:vAnchor=\"text\" w:hAnchor=\"text\"/>\
         <w:spacing w:line=\"3049\" w:lineRule=\"exact\"/><w:textAlignment w:val=\"baseline\"/></w:pPr><w:r><w:t>{letter}</w:t></w:r></w:p>\
         <w:p><w:pPr><w:ind w:right=\"100\"/></w:pPr>{rest}</w:p>"
    )
}

/// `words` as a run of a paragraph.
fn words(words: &str) -> String {
    format!("<w:r><w:t xml:space=\"preserve\">{words}</w:t></w:r>")
}

/// That no paragraph of a saved text has the high line of a dropped letter, or what goes with it,
/// without being one.
fn framed_alone(main: &str) {
    for one in main.split("<w:p>").flat_map(|part| part.split("<w:p ")).skip(1) {
        let of_the_letter = ["3049", "w:val=\"baseline\"", "<w:keepNext/>"].iter().any(|said| one.contains(said));
        assert!(one.contains("w:framePr") || !of_the_letter, "{one}\nin {main}");
    }
}

/// The texts of a document's paragraphs.
fn read(doc: &mut DocDocument) -> Vec<String> {
    let blocks = run(doc, "file.inspect", json!({}))["blocks"].as_array().unwrap().len();
    (0..blocks).map(|at| run(doc, "file.paragraph", json!({"path": [at]}))["paragraph"]["text"].as_str().unwrap().to_owned()).collect()
}

fn select(doc: &mut DocDocument, from: usize, to: usize) {
    let at = |off: usize| json!({"story": "body", "path": [0], "off": off});
    run(doc, "select.range", json!({"anchor": at(from), "focus": at(to)}));
}

/// A paragraph parted where its letter is dropped: only the paragraph of the letter has a line as high
/// as that, and the saved text has the paragraphs there were.
#[test]
fn a_paragraph_parted_at_a_drop_cap_has_lines_of_its_own() {
    // From the letter to the ones after it, and right after the letter.
    for (from, to) in [(0, 3), (0, 1), (1, 1), (2, 4)] {
        let file = small(&(dropped("drop", "L", &words("ong ago")) + &paragraph("", "End")), &[], &[]);
        let mut doc = open(&file);
        select(&mut doc, from, to);
        run(&mut doc, "text.newParagraph", json!({}));
        let texts = read(&mut doc);
        let saved = save(&doc);
        framed_alone(&text(&saved, TEXT));
        assert_eq!(read(&mut open(&saved)), texts, "{from} to {to}: {}", text(&saved, TEXT));
    }
}

/// A whole word dropped, and something else in the place of it and of the next one: what is left is
/// not dropped, and the paragraph after it is another.
#[test]
fn what_takes_the_place_of_a_dropped_word_is_not_dropped() {
    let file = small(&(dropped("drop", "THE", &words(" quick brown fox")) + &paragraph("", "End")), &[], &[]);
    for (command, params) in [("text.tab", json!({})), ("text.insert", json!({"text": "\t"})), ("text.delete", json!({}))] {
        let mut doc = open(&file);
        select(&mut doc, 0, 9);
        run(&mut doc, command, params);
        let texts = read(&mut doc);
        let saved = save(&doc);
        framed_alone(&text(&saved, TEXT));
        assert_eq!(read(&mut open(&saved)), texts, "{command}: {}", text(&saved, TEXT));
    }
}

/// Two paragraphs with the same letter dropped, one in the margin and one in the text: with the first
/// deleted, the second stays as it is.
#[test]
fn a_drop_cap_stays_where_it_is_when_the_one_before_it_goes() {
    for (first, second) in [("margin", "drop"), ("drop", "margin")] {
        let kept = dropped(second, "L", &words("ater on"));
        let file = small(&(dropped(first, "L", &words("ong ago")) + &kept + &paragraph("", "End")), &[], &[]);
        let mut doc = open(&file);
        select(&mut doc, 0, 1);
        run(&mut doc, "paragraph.delete", json!({}));
        let main = text(&save(&doc), TEXT);
        // The saved file numbers its paragraphs.
        let plain: String =
            main.split(" w14:paraId=").enumerate().map(|(nth, part)| if nth == 0 { part } else { &part[part.find('>').unwrap()..] }).collect();
        assert!(plain.contains(&kept), "{second}: {main}");
        assert!(!main.contains("ong ago") && !main.contains(&format!("w:dropCap=\"{first}\"")), "{second}: {main}");
    }
}

/// A tab to a place of the page's own is read as a tab: it stays what it is in a paragraph parted before
/// it, after a dropped letter as anywhere.
#[test]
fn a_tab_of_the_page_stays_one_in_a_parted_paragraph() {
    const PAGE: &str = "<w:r><w:ptab w:relativeTo=\"margin\" w:alignment=\"center\" w:leader=\"none\"/></w:r>";
    let rest = PAGE.to_owned() + &words("ong ago");
    let plain = format!("<w:p>{}{PAGE}{}</w:p>", words("Long"), words(" ago"));
    for (body, at) in [(dropped("drop", "L", &rest), 1), (plain.clone(), 4), (plain, 7)] {
        let mut doc = open(&small(&(body + &paragraph("", "End")), &[], &[]));
        select(&mut doc, at, at);
        run(&mut doc, "text.newParagraph", json!({}));
        let texts = read(&mut doc);
        let saved = save(&doc);
        let main = text(&saved, TEXT);
        framed_alone(&main);
        assert!(
            main.contains("<w:ptab w:relativeTo=\"margin\" w:alignment=\"center\" w:leader=\"none\"/>") && !main.contains("<w:tab/>"),
            "{at}: {main}"
        );
        assert_eq!(read(&mut open(&saved)), texts, "{at}: {main}");
    }
}

#[test]
fn editing_after_a_dropped_word_keeps_the_word_in_its_frame() {
    let file = small(&(dropped("drop", "THE", &words(" quick fox")) + &paragraph("", "End")), &[], &[]);
    let mut doc = open(&file);
    replace(&mut doc, "fox", "owl");
    let saved = save(&doc);
    let xml = text(&saved, TEXT);
    let frame = xml.split_once("w:framePr").unwrap().1.split_once("</w:p>").unwrap().0;
    assert!(frame.contains(">THE<"), "{xml}");
    assert_eq!(read(&mut open(&saved)), ["THE quick owl", "End"]);
}

/// A row deleted or put in while changes are tracked is marked so in the file it is saved over, after what else the file
/// says of the row, in whatever order. The rows beside it stay as they were, and what the next one to open the file rejects
/// is gone.
#[test]
fn a_row_changed_while_tracking_is_marked_among_the_others() {
    let line = |item: &str, looks: &str| {
        let cell = "<w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/><w:hideMark/></w:tcPr>";
        format!("<w:tr><w:trPr>{looks}</w:trPr><w:tc>{cell}{}</w:tc></w:tr>", paragraph("", item))
    };
    let (keeps, apart, centred) = ("<w:cantSplit/>", "<w:tblCellSpacing w:w=\"20\" w:type=\"dxa\"/>", "<w:jc w:val=\"center\"/><w:hidden/>");
    let before = "<w:trPrChange w:id=\"7\" w:author=\"Ann\" w:date=\"2026-01-02T03:04:05Z\"><w:trPr><w:cantSplit/></w:trPr></w:trPrChange>";
    for (looks, changed) in
        [keeps.to_owned(), [keeps, apart, centred].concat(), [centred, keeps, apart].concat()].iter().flat_map(|looks| [(looks, ""), (looks, before)])
    {
        let labour = line("Labour", &[looks, changed].concat());
        let rows = [line("Stone", looks), labour.clone(), line("Paint", looks)];
        let grid = "<w:tblPr><w:tblW w:w=\"4000\" w:type=\"dxa\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid>";
        let file = small(&format!("<w:tbl>{grid}{}</w:tbl>{}", rows.concat(), paragraph("", "End")), &[], &[]);
        for (command, kind, element, left, stays) in
            [("table.deleteRow", "delete", "del", 3, changed), ("table.insertRowBelow", "insert", "ins", 4, "")]
        {
            let mut doc = open(&file);
            run(&mut doc, "file.setAuthor", json!({"name": "R. Lee & Son"}));
            run(&mut doc, "change.track", json!({"value": true}));
            run(&mut doc, "select.text", json!({"text": "Labour"}));
            run(&mut doc, command, json!({}));
            let saved = save(&doc);
            let main = without_ids(&text(&saved, TEXT));
            let marked: Vec<&str> = main.split(&format!("<w:trPr>{looks}<w:{element} ")).skip(1).collect();
            assert!(marked.len() == 1 && !main.contains(&format!("<{element} ")), "{command}: {main}");
            let (mark, after) = marked[0].split_once("/>").unwrap();
            assert!(mark.contains("w:author=\"R. Lee &amp; Son\" w:date=\"2"), "{command}: {main}");
            assert!(after.starts_with(&format!("{stays}</w:trPr>")), "{command}: {main}");
            assert_eq!(main.matches("</w:tr>").count(), left, "{command}: {main}");
            for beside in rows.iter().filter(|row| kind == "insert" || **row != labour) {
                assert!(main.contains(beside), "{command}, {beside}: {main}");
            }
            let mut doc = open(&saved);
            let list = run(&mut doc, "change.list", json!({}));
            let list: Vec<&Value> = list.as_array().unwrap().iter().filter(|change| change["kind"] != "format").collect();
            assert_eq!((list.len(), &list[0]["kind"], &list[0]["author"]), (1, &json!(kind), &json!("R. Lee & Son")), "{command}");
            run(&mut doc, "change.rejectAll", json!({}));
            let main = text(&save(&doc), TEXT);
            assert!(!main.contains(&format!("<w:{element} ")) && main.contains("Labour"), "{command}: {main}");
            assert_eq!(main.matches("</w:tr>").count(), 3, "{command}: {main}");
        }
    }
}
