//! The content controls and custom XML elements a `.docx` had around paragraphs, tables and runs
//! are kept in the KDM state (`doc.file.docx/keeps-unknown-parts`): a block's `wrap` field, and the
//! text field's `sdt` mark on the runs inside one.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use kdm_model::{DocSession, read_document};
use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Block, Document, Paragraph, Run, Table, Wrapper, para_block};
use kition_kit::kdm::ObjectId;
use serde_json::json;

const CONTROL: &str =
    r#"<w:sdt xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:sdtPr><w:alias w:val="Client"/></w:sdtPr></w:sdt>"#;

fn wrapped_document() -> Document {
    let control = Wrapper::kept(1, CONTROL);
    let mut p = Paragraph::with_text("Inside", CharProps::default());
    p.wrap = vec![control.clone()];
    let mut table = Table::new(1, 1, 200.0);
    table.wrap = vec![control.clone()];
    let mut run = Paragraph::new();
    run.text = "Dear Ada".into();
    let inner = CharProps { sdt: vec![Wrapper::kept(2, CONTROL.replace("Client", "Name"))], ..Default::default() };
    run.runs = vec![Run { len: 5, props: CharProps::default() }, Run { len: 3, props: inner }];
    let mut doc = Document::new();
    doc.body = vec![para_block(p), Arc::new(Block::Table(table)), para_block(run)];
    doc
}

#[test]
fn wrappers_are_a_block_field_and_a_run_mark_and_read_back() {
    let doc = wrapped_document();
    let session = DocSession::create(&doc).unwrap();
    let kdm_state = session.kdm_state();
    let blocks = kdm_state.list(&ObjectId::from_string("document"), "body").unwrap();
    let wrap = |i: usize| kdm_state.get(&blocks[i], "wrap").unwrap();
    assert_eq!(wrap(0), json!([{ "id": 1, "xml": CONTROL }]));
    assert_eq!(wrap(1), json!([{ "id": 1, "xml": CONTROL }]));
    assert!(wrap(2).is_null());
    assert!(kdm_state.get(&blocks[0], "paragraph").unwrap().get("wrap").is_none(), "not in the paragraph's register");
    let runs = kdm_state.text_delta(&blocks[2], "text").unwrap();
    let inside = runs.iter().find(|r| r.insert == "Ada").expect("the run in the control");
    assert_eq!(inside.attributes.get("sdt").and_then(|v| v[0]["id"].as_u64()), Some(2));
    let (back, _) = read_document(kdm_state, session.blobs()).unwrap();
    assert_eq!(back.body[0].as_para().unwrap().wrap, doc.body[0].as_para().unwrap().wrap);
    assert_eq!(back.body[1].as_table().unwrap().wrap, doc.body[1].as_table().unwrap().wrap);
    assert_eq!(back.body[2].as_para().unwrap().runs, doc.body[2].as_para().unwrap().runs);
}

/// A content control is stored as the wrapper's `contentControl`, beside the markup it does not
/// hold, on a block and on the runs inside one, and read back the same
/// (`doc.file.docx/content-controls`).
#[test]
fn content_controls_are_stored_with_their_properties_and_read_back() {
    use kition_doc_doc::{ContentControl, ControlKind, ControlOption};
    let city = ContentControl {
        name: Some("city".into()),
        label: Some("City".into()),
        kind: ControlKind::ListBox,
        locked: true,
        options: vec![ControlOption { value: "a".into(), label: "Alpha".into() }],
        ..Default::default()
    };
    let signed = ContentControl {
        name: Some("signed".into()),
        kind: ControlKind::Date,
        read_only: true,
        date: Some("2026-12-18T00:00:00Z".into()),
        date_format: Some("yyyy-MM-dd".into()),
        ..Default::default()
    };
    let kept = r#"<w:sdt xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:sdtPr><w:alias/><w:tag/><w:id w:val="5"/></w:sdtPr></w:sdt>"#;
    let mut p = Paragraph::with_text("Alpha", CharProps::default());
    p.wrap = vec![Wrapper { id: 1, xml: kept.into(), content_control: Some(Box::new(city.clone())) }];
    let mut run = Paragraph::new();
    run.text = "On 2026-12-18".into();
    let inner = CharProps { sdt: vec![Wrapper { id: 2, xml: kept.into(), content_control: Some(Box::new(signed.clone())) }], ..Default::default() };
    run.runs = vec![Run { len: 3, props: CharProps::default() }, Run { len: 10, props: inner }];
    let mut doc = Document::new();
    doc.body = vec![para_block(p), para_block(run)];
    let session = DocSession::create(&doc).unwrap();
    let kdm_state = session.kdm_state();
    let blocks = kdm_state.list(&ObjectId::from_string("document"), "body").unwrap();
    assert_eq!(
        kdm_state.get(&blocks[0], "wrap").unwrap(),
        json!([{ "id": 1, "xml": kept, "contentControl": {
            "name": "city", "label": "City", "kind": "listBox", "locked": true, "options": [{ "value": "a", "label": "Alpha" }]
        } }])
    );
    let runs = kdm_state.text_delta(&blocks[1], "text").unwrap();
    let inside = runs.iter().find(|r| r.insert == "2026-12-18").expect("the run in the control");
    assert_eq!(
        inside.attributes.get("sdt").map(|v| v[0]["contentControl"].clone()),
        Some(json!({ "name": "signed", "kind": "date", "readOnly": true, "date": "2026-12-18T00:00:00Z", "dateFormat": "yyyy-MM-dd" }))
    );
    let (back, _) = read_document(kdm_state, session.blobs()).unwrap();
    assert_eq!(back.body[0].as_para().unwrap().wrap, doc.body[0].as_para().unwrap().wrap);
    assert_eq!(back.body[1].as_para().unwrap().runs, doc.body[1].as_para().unwrap().runs);
}
