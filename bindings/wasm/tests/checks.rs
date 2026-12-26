//! `doc_check` against its catalogue (`agent/checks.json`, KHP A38): every fixture in
//! `conformance/` (written by `examples/checks.rs`) reports its code after the DOCX round trip, every
//! code it reports is catalogued, and `basic.docx` reports nothing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::Path;

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::Value;

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn check(fixture: &str) -> Vec<kition_kit::diagnostics::Diagnostic> {
    let bytes = std::fs::read(repo().join("conformance").join(fixture)).unwrap_or_else(|error| panic!("{fixture}: {error}"));
    DocDocument::open(fixture, &bytes).unwrap_or_else(|error| panic!("{fixture}: {error}")).check()
}

#[test]
fn every_fixture_reports_its_code() {
    let catalogue: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(repo().join("agent/checks.json")).unwrap()).unwrap();
    let codes: Vec<&str> = catalogue.iter().map(|entry| entry["code"].as_str().unwrap()).collect();
    let mut failures = Vec::new();
    for entry in &catalogue {
        let (code, fixture) = (entry["code"].as_str().unwrap(), entry["fixture"].as_str().unwrap());
        let found = check(fixture);
        if !found.iter().any(|d| d.code == code && serde_json::to_value(d.severity).unwrap() == entry["severity"]) {
            failures.push(format!("{fixture} does not report {code}: {:?}", found.iter().map(|d| &d.code).collect::<Vec<_>>()));
        }
        for d in &found {
            if !codes.contains(&d.code.as_str()) {
                failures.push(format!("{fixture} reports {} outside the catalogue", d.code));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_basic_fixture_is_clean() {
    let found: Vec<String> = check("basic.docx").into_iter().map(|d| d.code).collect();
    assert_eq!(found, Vec::<String>::new());
}

/// A blank last page is reported with the empty paragraphs that make it, and deleting those, as the
/// message and the fix say, takes the page away. The ones that fit under the text are not among them.
#[test]
fn a_blank_last_page_names_the_paragraphs_to_delete() {
    let bytes = std::fs::read(repo().join("conformance/check-blank-page.docx")).unwrap();
    let mut doc = DocDocument::open("check-blank-page.docx", &bytes).unwrap();
    let pages = |doc: &mut DocDocument| doc.execute("file.inspect", serde_json::json!({})).unwrap()["pages"].as_u64().unwrap();
    assert_eq!(pages(&mut doc), 2);
    let ids: Vec<String> =
        doc.inspect().unwrap()["blocks"].as_array().unwrap().iter().map(|block| block["id"].as_str().unwrap().to_owned()).collect();
    let found = doc.check();
    let blank = found.iter().find(|d| d.code == "doc.blank-page").unwrap_or_else(|| panic!("{found:?}"));
    let named: Vec<&String> = ids.iter().filter(|id| blank.message.contains(id.as_str())).collect();
    assert!(!named.is_empty() && named.len() < ids.len() - 1, "{}", blank.message);
    assert_eq!(named, ids[ids.len() - named.len()..].iter().collect::<Vec<_>>(), "the last ones");
    assert_eq!(blank.target.object_id.as_ref().unwrap().text(), *named[0]);
    assert_eq!(blank.target.part.as_deref(), Some("page:2"));
    let fix = blank.fix.as_ref().unwrap();
    doc.execute(
        "select.range",
        serde_json::json!({ "anchor": { "para": named[0], "off": 0 }, "focus": { "para": named[named.len() - 1], "off": 0 } }),
    )
    .unwrap();
    doc.execute(&fix.command, serde_json::json!({})).unwrap();
    assert_eq!(pages(&mut doc), 1);
    assert!(doc.check().iter().all(|d| d.code != "doc.blank-page"));
}

/// Every target `doc_check` reports on a fixture, as it gives it.
fn targets(fixture: &str) -> (DocDocument, Vec<(String, Value)>) {
    let bytes = std::fs::read(repo().join("conformance").join(fixture)).unwrap();
    let doc = DocDocument::open(fixture, &bytes).unwrap();
    let found = doc.check();
    let targets = found
        .iter()
        .map(|d| (d.code.clone(), serde_json::to_value(&d.target).unwrap()))
        .filter(|(_, target)| target.as_object().is_some_and(|members| !members.is_empty()))
        .collect();
    (doc, targets)
}

/// The declared parameters of `file.render`, as the headless gate checks a call against them.
fn render_schema(doc: &DocDocument) -> Value {
    doc.commands().into_iter().find(|c| c.id == "file.render").and_then(|c| c.schema).unwrap()
}

#[test]
fn a_checks_target_draws_as_the_check_gives_it() {
    let catalogue: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(repo().join("agent/checks.json")).unwrap()).unwrap();
    let mut drawn = 0;
    let mut failures = Vec::new();
    for fixture in catalogue.iter().map(|entry| entry["fixture"].as_str().unwrap()) {
        let (mut doc, targets) = targets(fixture);
        let schema = render_schema(&doc);
        for (code, target) in targets {
            let params = serde_json::json!({ "target": target, "maxSize": 64 });
            let errors = kition_kit::schema::param_errors(&schema, params.as_object().unwrap());
            if !errors.is_empty() {
                failures.push(format!("{fixture} {code} {target}: the declared target refuses it: {errors:?}"));
                continue;
            }
            match doc.execute("file.render", params) {
                Ok(answer) if answer["png"].as_str().is_some_and(|png| !png.is_empty()) => drawn += 1,
                Ok(answer) => failures.push(format!("{fixture} {code} {target}: no picture: {answer}")),
                Err(error) => failures.push(format!("{fixture} {code} {target}: {error}")),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(drawn >= 8, "the fixtures' targets drew {drawn} pages");
}

#[test]
fn a_checks_target_draws_the_page_its_part_names() {
    let (mut doc, targets) = targets("check-empty-heading.docx");
    let (_, target) = targets.into_iter().find(|(_, target)| target.get("objectId").is_some() && target.get("part").is_some()).unwrap();
    let page = target["part"].as_str().unwrap().strip_prefix("page:").unwrap().parse::<u64>().unwrap();
    let by_target = doc.execute("file.render", serde_json::json!({ "target": target, "maxSize": 64 })).unwrap();
    let by_id = doc.execute("file.render", serde_json::json!({ "target": { "id": format!("page:{page}") }, "maxSize": 64 })).unwrap();
    assert_eq!(by_target["page"], page);
    assert_eq!(by_target["png"], by_id["png"], "the check's target draws the page its part names");
    // The object alone draws the page it starts on.
    let alone = doc.execute("file.render", serde_json::json!({ "target": { "objectId": target["objectId"] }, "maxSize": 64 })).unwrap();
    assert_eq!(alone["page"], page);
}

#[test]
fn a_target_that_names_nothing_drawable_is_refused_naming_the_member() {
    let (mut doc, targets) = targets("check-empty-heading.docx");
    let (_, target) = targets.into_iter().find(|(_, target)| target.get("objectId").is_some() && target.get("part").is_some()).unwrap();
    let object = target["objectId"].clone();
    for (bad, member) in [
        (serde_json::json!({ "objectId": "para:0000ABCD", "part": "page:1" }), "`target.objectId`"),
        (serde_json::json!({ "objectId": "shape:999999" }), "`target.objectId`"),
        (serde_json::json!({ "objectId": object, "part": "page:99" }), "`target.part`"),
        (serde_json::json!({ "objectId": object, "part": 1 }), "`target.part`"),
        (serde_json::json!({ "id": "page:1", "part": "page:1" }), "`target`"),
        (serde_json::json!({}), "`target`"),
    ] {
        let error = doc.execute("file.render", serde_json::json!({ "target": bad })).unwrap_err();
        assert!(error.contains(member), "{bad}: {error}");
    }
}

/// A target that shows on its page is drawn alone, cut out of the page: smaller than the page, and
/// not the page's picture.
#[test]
fn a_checks_target_draws_its_object_alone() {
    for (fixture, code) in [("check-broken-link.docx", "doc.broken-link"), ("check-text-overflow.docx", "doc.text-overflow")] {
        let (mut doc, targets) = targets(fixture);
        let (_, target) = targets.into_iter().find(|(found, _)| found == code).unwrap();
        let alone = doc.execute("file.render", serde_json::json!({ "target": target })).unwrap();
        let page = doc.execute("file.render", serde_json::json!({ "target": { "id": target["part"] } })).unwrap();
        assert_eq!(alone["page"], page["page"], "{fixture}");
        let size = |answer: &Value| (answer["pixelWidth"].as_u64().unwrap(), answer["pixelHeight"].as_u64().unwrap());
        assert!(size(&alone).0 < size(&page).0 && size(&alone).1 < size(&page).1 / 4, "{fixture}: {:?} of {:?}", size(&alone), size(&page));
    }
}
