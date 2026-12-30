//! A host's steps through the tools (`origin: "system"`) are in the form `doc_commands` lists, as
//! an agent's are, on a closed document and on an open one (agent-interface R16), and the document is
//! summed up by what is in it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Origin;
use kition_doc_kit::DocDocument;
use kition_kit::testing::check_host_steps;
use kition_kit::{CallContext, KitDocument};
use serde_json::{Value, json};

fn document() -> DocDocument {
    DocDocument::create("Report.docx", 0, 0).unwrap()
}

/// `value` with each `para:1F3542F4`, which stands for the id `doc_inspect` gives, replaced by `id`.
fn with_paragraph(value: &Value, id: &str) -> Value {
    serde_json::from_str(&value.to_string().replace("para:1F3542F4", id)).unwrap()
}

/// Runs `step` as the kit's tools do: what it acts on (`on`) is set first.
fn step(doc: &mut DocDocument, step: &Value, origin: &Origin) -> Result<Value, String> {
    let first = doc.inspect().unwrap()["blocks"][0]["id"].as_str().unwrap().to_owned();
    let step = with_paragraph(step, &first);
    let on = step["on"].as_array().cloned().unwrap_or_default();
    doc.set_context(&CallContext { on, ..CallContext::default() })?;
    doc.execute_as(step["command"].as_str().unwrap(), step["params"].clone(), origin)
}

/// The steps of the guide's first `doc_run`.
fn guide() -> Value {
    let guide = include_str!("../../../agent/guide.md").split("\ndoc_run ").nth(1).unwrap();
    serde_json::Deserializer::from_str(guide).into_iter::<Value>().next().unwrap().unwrap()["steps"].clone()
}

// regressions/issue-host-steps-refused
#[test]
fn a_hosts_steps_run_as_an_agents_do() {
    let mut doc = check_host_steps(&guide(), document, step).unwrap();
    let words = doc.inspect().unwrap()["words"].as_u64().unwrap();
    assert_eq!(words, 2 + 9 + 5 + 4, "the heading, two sentences and the table; the shape's text is not the body's");
    assert_eq!(doc.summary(), format!("1 page, {words} words"));
    // The shape's own text is there too.
    let drawn = doc.execute("drawing.describe", json!({})).unwrap();
    let [shape] = &drawn["objects"].as_array().unwrap()[..] else { panic!("one shape: {drawn}") };
    assert_eq!(shape["text"]["paragraphs"][0]["runs"][0]["text"], "North leads", "{shape}");
}

// regressions/issue-host-steps-refused
#[test]
fn a_hosts_comment_names_paragraphs_as_an_agents_does() {
    let steps = json!([
        { "command": "paragraph.insert", "as": "intro", "params": { "after": "para:1F3542F4", "text": "Sales rose in every region." } },
        { "command": "comment.add", "as": "asked", "params": { "anchor": { "ids": ["$intro"] }, "body": "Every one?" } },
        { "command": "comment.reply", "params": { "id": "$asked", "body": "Yes." } },
        { "command": "comment.list", "params": {} },
    ]);
    check_host_steps(&steps, document, step).unwrap();
}

// regressions/issue-summary-is-a-size
#[test]
fn a_document_is_summed_up_by_what_is_in_it() {
    let mut doc = document();
    assert_eq!(doc.summary(), "empty");
    doc.execute("text.insert", json!({ "text": "Hello" })).unwrap();
    assert_eq!(doc.summary(), "1 page, 1 word");
    doc.execute("text.insert", json!({ "text": " there" })).unwrap();
    assert_eq!(doc.summary(), "1 page, 2 words");
}
