//! What a `.kdoc` names where no host keeps it: the file carries the bytes itself (`assets/<sha256>`,
//! kition-base's asset standard K3). A document served for agents has no such host, and one process
//! serves for good (`serve_hosted`), so these tests have a file of their own. With the editor, see
//! `file_formats.rs`. And what it carries: what the document shows and keeps, nothing that was deleted.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;

use kition_doc_doc::drawing::{DrawingKind, Fill, no_line, rect};
use kition_doc_doc::para::NoteKind;
use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Comment, Document, InlineObject, Paragraph, PartKind, Revision, RevisionKind, para_block};
use kition_doc_kit::{DocDocument, kdm_model};
use kition_kit::KitDocument;
use kition_kit::session::model::KdmStatePort;
use kition_kit::session::sha256_hex;
use serde_json::{Value, json};

const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn at(off: usize) -> Value {
    json!({ "story": "body", "path": [0], "off": off })
}

#[test]
fn a_word_document_saved_as_a_kdoc_keeps_its_pictures_and_saved_parts() {
    kition_doc_kit::files::serve_hosted();
    let mut word = DocDocument::create("Letter.docx", 0, 0).unwrap();
    run(&mut word, "text.insert", json!({ "text": "Signed here " }));
    run(&mut word, "image.insert", json!({ "data": DOT, "width": 40 }));
    run(&mut word, "select.range", json!({ "anchor": at(0), "focus": at(6) }));
    run(&mut word, "quickPart.insert", json!({ "save": "closing" }));
    let word = word.save(Some("Letter.docx")).unwrap();

    let opened = DocDocument::open("Letter.docx", &word).unwrap();
    let parts = opened.assets().as_array().unwrap().len();
    assert!(parts > 1, "a picture and a kept part");
    let first = opened.save(Some("Letter.kdoc")).unwrap();
    let mut kdoc = DocDocument::open("Letter.kdoc", &first).unwrap();
    assert_eq!(kdoc.wanted_assets(), Vec::<String>::new(), "the file brings them all");
    assert_eq!(kdoc.assets(), opened.assets());
    assert!(kdoc.summary().ends_with("words"), "{}", kdoc.summary());
    assert_eq!(kdoc.save(Some("Letter.kdoc")).unwrap(), first, "the same document, the same bytes");

    // Used and saved again, and made into a new document.
    assert_eq!(run(&mut kdoc, "quickPart.insert", json!({}))["parts"], json!(["closing"]));
    run(&mut kdoc, "caret.set", json!({ "pos": at(0) }));
    run(&mut kdoc, "quickPart.insert", json!({ "insert": "closing" }));
    let again = kdoc.save(Some("Letter.kdoc")).unwrap();
    let forked = DocDocument::fork_file(&again, "kdoc").unwrap();
    let ask = kition_kit::template::InstantiateFormatParams { now: "2027-01-01T00:00:00Z".into(), ..Default::default() };
    let made = DocDocument::instantiate_format(&again, "kdoc", &ask).unwrap().bytes;
    for file in [again, forked, made] {
        let mut doc = DocDocument::open("Letter.kdoc", &file).unwrap();
        assert_eq!(doc.wanted_assets(), Vec::<String>::new());
        assert!(run(&mut doc, "file.inspect", json!({})).to_string().contains("SignedSigned here"));
        assert_eq!(run(&mut doc, "quickPart.insert", json!({}))["parts"], json!(["closing"]));
        let word = doc.save(Some("Copy.docx")).unwrap();
        assert_eq!(DocDocument::open("Copy.docx", &word).unwrap().assets().as_array().unwrap().len(), parts);
    }
}

/// A PNG of `side` by `side` pixels, no two files the same for two seeds.
fn png(seed: u32, side: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let noise = |x: u32, y: u32| (x * 7919 + y * 104_729 + seed * 31).wrapping_mul(2_654_435_761).to_le_bytes();
    let pixels = image::RgbaImage::from_fn(side, side, |x, y| {
        let [_, r, g, b] = noise(x, y);
        image::Rgba([r, g, b, 255])
    });
    pixels.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn insert(doc: &mut DocDocument, picture: &[u8]) {
    use base64::Engine as _;
    run(doc, "caret.docEnd", json!({}));
    run(doc, "image.insert", json!({ "data": base64::engine::general_purpose::STANDARD.encode(picture), "width": 40 }));
}

/// The hashes of the assets `file`, a `.kdoc`, carries.
fn carried(file: &[u8]) -> BTreeSet<String> {
    kdm_model::kdoc::read(file).unwrap().assets.0.into_keys().collect()
}

fn hashes(pictures: &[&[u8]]) -> BTreeSet<String> {
    pictures.iter().map(|picture| sha256_hex(picture)).collect()
}

/// A picture that was deleted or replaced is in the file no more, and Undo after the save brings it
/// back, into the next file too.
#[test]
fn a_kdoc_carries_no_picture_that_was_deleted() {
    kition_doc_kit::files::serve_hosted();
    let pictures = [png(1, 8), png(2, 8), png(3, 60)];
    let [stays, goes, large] = &pictures;
    let mut doc = DocDocument::create("Letter.kdoc", 0, 0).unwrap();
    insert(&mut doc, stays);
    insert(&mut doc, goes);
    assert_eq!(carried(&doc.save(Some("Letter.kdoc")).unwrap()), hashes(&[stays, goes]));
    // The last thing in the document, and selected.
    run(&mut doc, "text.backspace", json!({}));
    let without = doc.save(Some("Letter.kdoc")).unwrap();
    assert_eq!(carried(&without), hashes(&[stays]));
    let mut again = DocDocument::open("Letter.kdoc", &without).unwrap();
    assert!(again.summary().ends_with("words"), "nothing it shows is missing: {}", again.summary());
    again.save(Some("Copy.docx")).unwrap();

    run(&mut doc, "edit.undo", json!({}));
    assert!(doc.summary().ends_with("words"), "{}", doc.summary());
    let back = doc.save(Some("Letter.kdoc")).unwrap();
    assert_eq!(carried(&back), hashes(&[stays, goes]));
    // A document opened from a file that carries it takes it out and back the same way.
    run(&mut again, "caret.docEnd", json!({}));
    insert(&mut again, large);
    let before = again.save(Some("Letter.kdoc")).unwrap();
    assert_eq!(carried(&before), hashes(&[stays, large]));
    run(&mut again, "image.compress", json!({ "maxPixels": 16 }));
    let after = again.save(Some("Letter.kdoc")).unwrap();
    assert!(after.len() < before.len(), "compressing a picture makes the file smaller: {} after {}", after.len(), before.len());
    let small = carried(&after);
    assert!(small.len() == 2 && small.contains(&sha256_hex(stays)) && !small.contains(&sha256_hex(large)), "{small:?}");
    run(&mut again, "edit.undo", json!({}));
    assert_eq!(carried(&again.save(Some("Letter.kdoc")).unwrap()), hashes(&[stays, large]));
}

/// How a document came to be open makes no difference to its file: from a file, or from a state with
/// its bytes (an agent's draft, a shared document), it carries what it shows.
#[test]
fn a_kdoc_written_from_a_state_carries_the_pictures() {
    kition_doc_kit::files::serve_hosted();
    let (picture, other) = (png(4, 8), png(5, 8));
    let mut doc = DocDocument::create("Letter.kdoc", 0, 0).unwrap();
    insert(&mut doc, &picture);
    let (state, blobs) = (doc.model_export(&[]).unwrap(), doc.model_blobs_since(&[]).unwrap());
    let mut draft = DocDocument::model_open_kdm_state("Letter.kdoc", &state, &blobs).unwrap();
    for name in ["Letter.kdoc", "Copy.kdoc"] {
        assert_eq!(carried(&draft.save(Some(name)).unwrap()), hashes(&[&picture]), "{name}");
        assert_eq!(carried(&draft.copy_as(name).unwrap()), hashes(&[&picture]), "{name}");
    }
    insert(&mut draft, &other);
    assert_eq!(carried(&draft.save(Some("Letter.kdoc")).unwrap()), hashes(&[&picture, &other]));
    // What is not here can only be named, and the document says so.
    let bare = DocDocument::model_open_kdm_state("Letter.kdoc", &state, &[]).unwrap();
    assert_eq!(carried(&bare.save(Some("Letter.kdoc")).unwrap()), BTreeSet::new());
    assert!(bare.summary().contains("1 picture on page 1 is not loaded here"), "{}", bare.summary());
}

/// A document with a picture of its own in each place a page or a comment shows one, and one nothing
/// shows any more: a header no section names.
fn pictures_everywhere() -> (Document, Vec<Vec<u8>>, Vec<u8>) {
    let mut doc = Document::new();
    let mut shown = Vec::new();
    let mut holding = |doc: &mut Document, seen: bool| {
        let bytes = png(100 + u32::try_from(doc.media.len()).unwrap(), 6);
        let key = doc.add_media(bytes.clone(), "png");
        if seen {
            shown.push(bytes);
        }
        InlineObject::new_image(&key, 20.0, 20.0)
    };
    let para = |text: &str, objects: Vec<InlineObject>| {
        let mut p = Paragraph::with_text(text, CharProps::default());
        for object in objects {
            let end = p.len();
            p.insert_object(end, object, &CharProps::default()).unwrap();
        }
        p
    };
    let mut named = |doc: &mut Document, kind: PartKind, text: &str| {
        let object = holding(doc, true);
        doc.add_part(kind, vec![para_block(para(text, vec![object]))])
    };
    for (i, kind) in [PartKind::Header, PartKind::Footer].into_iter().enumerate() {
        let (every, first, even) = (named(&mut doc, kind, "Every"), named(&mut doc, kind, "First"), named(&mut doc, kind, "Even"));
        let set = if i == 0 { &mut doc.last_section.headers } else { &mut doc.last_section.footers };
        (set.default, set.first, set.even) = (Some(every), Some(first), Some(even));
    }
    let footnote = named(&mut doc, PartKind::Footnote, "A footnote");
    let endnote = named(&mut doc, PartKind::Endnote, "An endnote");
    let comment = named(&mut doc, PartKind::Comment, "A comment");
    let in_box = named(&mut doc, PartKind::TextBox, "In a box");
    let shape = |story: u32| InlineObject::Shape {
        kind: DrawingKind::TextBox,
        w: 100.0,
        h: 50.0,
        float: Default::default(),
        story: Some(story),
        geometry: rect(),
        fill: Fill::None,
        stroke: no_line(1.0),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    };
    doc.comments.insert(1, Comment { author: "Ann".into(), part: comment, ..Default::default() });
    doc.revisions = vec![Revision { kind: RevisionKind::Delete, author: "Bo".into(), date: "2027-01-01T00:00:00Z".into() }];
    let (body, deleted, cropped) = (holding(&mut doc, true), holding(&mut doc, true), holding(&mut doc, true));
    let mut first = para("Text ", vec![body, InlineObject::CommentStart { id: 1 }, InlineObject::CommentEnd { id: 1 }, shape(in_box)]);
    for (kind, id) in [(NoteKind::Footnote, footnote), (NoteKind::Endnote, endnote)] {
        let end = first.len();
        first.insert_object(end, InlineObject::NoteRef { kind, id, custom: String::new() }, &CharProps::default()).unwrap();
    }
    let mut second = para("Gone ", vec![deleted]);
    second.format(0, second.len(), &|props| props.del = Some(0)).unwrap();
    doc.body = vec![para_block(first), para_block(second), para_block(para("Cut ", vec![cropped]))];
    let object = holding(&mut doc, false);
    let InlineObject::Image { media, .. } = &object else { panic!("a picture") };
    let unseen = doc.media[media].to_vec();
    doc.add_part(PartKind::Header, vec![para_block(para("Nobody's", vec![object]))]);
    (doc, shown, unseen)
}

/// The pictures of the headers and footers (the first and the even pages' too), notes, comments, text
/// boxes and tracked deletions are in the file like those of the text.
#[test]
fn a_kdoc_carries_the_pictures_of_every_place() {
    kition_doc_kit::files::serve_hosted();
    let (document, shown, unseen) = pictures_everywhere();
    let all: BTreeSet<String> = shown.iter().map(|picture| sha256_hex(picture)).collect();
    assert_eq!(all.len(), 13);
    let word = kdm_model::encode("Letter.docx", &document).unwrap();
    let file = DocDocument::open("Letter.docx", &word).unwrap().save(Some("Letter.kdoc")).unwrap();
    assert!(carried(&file).is_superset(&all), "{} of {}", carried(&file).intersection(&all).count(), all.len());
    let back = DocDocument::open("Letter.kdoc", &file).unwrap();
    assert_eq!(back.lacking(&[], false), json!({ "pictures": 0, "pages": [], "parts": 0, "names": [] }));
    let again = kdm_model::decode("Letter.docx", &back.save(Some("Letter.docx")).unwrap()).unwrap();
    assert_eq!(again.media.values().map(|bytes| sha256_hex(bytes)).collect::<BTreeSet<_>>(), all);

    // The state itself, which still has the header no section names.
    let session = kdm_model::DocSession::create(&document).unwrap();
    assert!(session.assets().contains(&sha256_hex(&unseen)));
    assert_eq!(session.assets_in_use().unwrap(), all);

    // A document made from it without its comments has no use for theirs.
    let make = |comments| {
        let ask = kition_kit::template::InstantiateFormatParams { now: "2027-01-01T00:00:00Z".into(), comments, ..Default::default() };
        DocDocument::instantiate_format(&file, "kdoc", &ask).unwrap().bytes
    };
    let of_comment = sha256_hex(&shown[8]);
    let (kept, dropped) = (make(kition_kit::template::TemplateComments::Keep), make(kition_kit::template::TemplateComments::Drop));
    assert_eq!(carried(&kept), carried(&file));
    assert!(carried(&file).contains(&of_comment) && !carried(&dropped).contains(&of_comment));
    assert_eq!(carried(&dropped).len() + 1, carried(&file).len());
    let content = String::from_utf8(kdm_model::kdoc::read(&dropped).unwrap().content).unwrap();
    assert!(!content.contains(&of_comment), "nor is it named");
    assert_eq!(DocDocument::open("Letter.kdoc", &dropped).unwrap().wanted_assets(), Vec::<String>::new());
}
