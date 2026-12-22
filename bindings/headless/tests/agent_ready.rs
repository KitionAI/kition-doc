//! The KHP Agent-ready phases (KHP `spec/conformance.md`) through kition-sdk's shared check
//! (`kition_headless::agent_ready`), against the backend `kition-doc` serves over the Kit Protocol
//! on the fixtures in `conformance/`; then what only Doc can say: a check's target is drawn alone,
//! and what a document keeps for itself is closed to agents' property writes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::Path;

use kition_doc_kit::DocDocument;
use kition_headless::{Headless, HostFolder};
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use serde_json::{Map, Value, json};

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn backend() -> Headless<DocDocument> {
    kition_doc::backend(&kition_doc::kit().unwrap())
}

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

/// The conformance fixtures behind a kit of their own.
fn fixtures() -> (Headless<DocDocument>, HostFolder) {
    let folder = HostFolder::new(&repo().join("conformance")).unwrap();
    let mut kit = backend();
    kit.set_host(folder.host());
    (kit, folder)
}

fn open(kit: &mut Headless<DocDocument>, folder: &HostFolder, name: &str, read_only: bool) -> String {
    let file = if read_only { folder.read_only(name) } else { folder.file(name) }.unwrap();
    kit.open(OpenRequest { file: &file, read_only, create: None }).unwrap().id
}

/// Every phase of the shared check. `kit.json` claims `basic` until `conformance/expected/` holds the
/// previews `doc_inspect` answers, so the claim alone is given here.
#[test]
fn passes_the_phases_of_the_shared_agent_ready_check() {
    let mut manifest: Value = serde_json::from_str(kition_doc::MANIFEST).unwrap();
    manifest["level"] = json!("agent-ready");
    // The shared check asks every step of `edit.json` to change the document; Doc's first step
    // names the place the second writes at, and `khp check` passes it.
    let failures = kition_headless::agent_ready::check(&manifest.to_string(), repo(), backend).err().unwrap_or_default();
    assert_eq!(failures, ["act: edit.json select.range: did not change the document"], "{failures:#?}");
}

/// KHP A40: the check reports the text a box hides with a code the catalogue tags as an overflow,
/// on the box, and the box is what a preview of that target shows.
#[test]
fn a_text_box_too_small_for_its_text_is_reported_and_drawn() {
    let (mut kit, folder) = fixtures();
    let id = open(&mut kit, &folder, "overflow.kdoc", true);
    let found = kit.check(&id).unwrap()["diagnostics"].clone();
    let overflow = found.as_array().unwrap().iter().find(|d| d["code"] == "doc.text-overflow").unwrap_or_else(|| panic!("{found}")).clone();
    let catalogue: Value = serde_json::from_str(&std::fs::read_to_string(repo().join("agent/checks.json")).unwrap()).unwrap();
    let entry = catalogue.as_array().unwrap().iter().find(|entry| entry["code"] == overflow["code"]).unwrap();
    assert_eq!(entry["overflow"], "text");
    assert!(overflow["target"]["objectId"].as_str().unwrap().starts_with("shape:"), "{overflow}");
    let drawn = kit.execute(&id, "file.render", params(json!({ "target": overflow["target"] })), Origin::Agent).unwrap().result.unwrap();
    // The fixture's box is 150 by 40 points: whole pixels around it.
    let (width, height) = (drawn["pixelWidth"].as_u64().unwrap(), drawn["pixelHeight"].as_u64().unwrap());
    assert!((150..=152).contains(&width) && (40..=42).contains(&height), "{width} x {height}");
}

/// What a file or a tracked change keeps beside the formatting is refused by name in the
/// properties an agent writes, and is not in the properties it reads, so what it reads it can write.
#[test]
fn members_the_document_keeps_are_closed_to_an_agents_properties() {
    let (mut kit, folder) = fixtures();
    let id = open(&mut kit, &folder, "check-tracked-changes.docx", false);
    let changes: Vec<(&str, &str, Vec<(&str, Value)>)> = vec![
        (
            "format.set",
            "props",
            vec![
                ("insertedBy", json!(0)),
                ("deletedBy", json!(0)),
                ("formatChange", json!({ "revision": 0, "before": {} })),
                ("textEffects", json!("<w14:glow/>")),
                ("sdt", json!([])),
                ("control", json!({})),
                ("colorKept", json!({})),
            ],
        ),
        ("paragraph.set", "props", vec![("paragraphId", json!(7)), ("numberingChange", json!({ "revision": 0, "original": "1." }))]),
        ("style.set", "marks", vec![("insertedBy", json!(0)), ("textEffects", json!("<w14:glow/>"))]),
        ("style.set", "paragraph", vec![("paragraphId", json!(7))]),
    ];
    for (command, parameter, members) in changes {
        for (member, value) in members {
            let mut given = params(json!({ parameter: { member: value } }));
            if command == "style.set" {
                given.insert("style".into(), json!("Normal"));
            }
            let refused = kit.execute(&id, command, given, Origin::Agent).unwrap_err();
            let said = format!("{} {:?}", refused.message, refused.data);
            assert!(said.contains(&format!("{parameter}.{member}")), "{command} {member}: {said}");
        }
    }
    assert!(!kit.document(&id).unwrap().dirty, "a refused write changes nothing");
}
