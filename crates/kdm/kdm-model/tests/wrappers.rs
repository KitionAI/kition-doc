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
    let control = Wrapper { id: 1, xml: CONTROL.into() };
    let mut p = Paragraph::with_text("Inside", CharProps::default());
    p.wrap = vec![control.clone()];
    let mut table = Table::new(1, 1, 200.0);
    table.wrap = vec![control.clone()];
    let mut run = Paragraph::new();
    run.text = "Dear Ada".into();
    let inner = CharProps { sdt: vec![Wrapper { id: 2, xml: CONTROL.replace("Client", "Name") }], ..Default::default() };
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
