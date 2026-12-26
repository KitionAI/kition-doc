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

/// The comments of a file, as its part of them has them.
fn remarks_of(file: &[u8]) -> String {
    let part = text(file, REMARKS);
    let (from, to) = (part.find("<w:comment ").unwrap(), part.find("</w:comments>").unwrap());
    part[from..to].to_owned()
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
    let remarks = text(&saved, REMARKS);
    assert!(remarks.contains("Too low") && remarks.contains(&remarks_of(&file)), "{remarks}");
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
    let remarks = text(&saved, REMARKS);
    assert!(remarks.contains(&remarks_of(&file)) && remarks.contains("Too low"), "{remarks}");
    let main = text(&saved, MAIN);
    assert!(main.contains(ASKED) && main.contains(TITLE) && main.contains(PICTURE) && main.contains(CLOSE), "{main}");
    assert_eq!(["4", "9"].map(|id| remarks.matches(&format!("<w:comment w:id=\"{id}\"")).count()), [1, 1], "{remarks}");
    let read = run(&mut open(&saved), "comment.list", json!({})).to_string();
    assert!(read.contains("Which wall?") && read.contains("Too low"), "{read}");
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
