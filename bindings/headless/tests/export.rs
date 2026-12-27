//! The agent's `doc_export` (KHP A41, kit.json `agent.export`) on the headless kit: Kition runs
//! the manifest's export command as the agent on the document it opened, the command answers the
//! file as base64 in the field the manifest names, and Kition writes the new file. The kit writes
//! no file of its own.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

mod given_fonts;

use std::path::Path;

use kition_doc_kit::DocDocument;
use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use serde_json::{Map, Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn decode(text: &str) -> Vec<u8> {
    let (mut out, mut buffer, mut bits) = (Vec::new(), 0u32, 0u32);
    for byte in text.trim_end_matches('=').bytes() {
        let value = BASE64.iter().position(|known| *known == byte).unwrap();
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    out
}

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn guide_hands_the_exported_pdf_to_deepseek_harness() {
    let mut lines = include_str!("../../../agent/guide.md").lines();
    let export: Value = serde_json::from_str(lines.find_map(|line| line.strip_prefix("mcp__kition__kit_export ")).unwrap()).unwrap();
    let present: Value = serde_json::from_str(lines.find_map(|line| line.strip_prefix("present ")).unwrap()).unwrap();
    assert!(export["path"].as_str().unwrap().ends_with(".docx"));
    assert_eq!(export["format"], "pdf");
    assert!(export["to"].as_str().unwrap().ends_with(".pdf"));
    assert_eq!(present["files"][0]["path"], export["to"]);
}

/// An agent hands on a `.kdoc` as a Word document: the bytes are a file that opens with the same text, and
/// the answer says what it does not hold.
#[test]
fn an_agent_turns_a_kdoc_into_a_word_document() {
    let root = std::env::temp_dir().join(format!("kition-doc-agent-word-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let mut made = DocDocument::create("Plan.kdoc", 0, 0).unwrap();
    made.execute("text.insert", json!({ "text": "The quay wall is to be repaired" })).unwrap();
    made.execute(
        "select.range",
        json!({ "anchor": { "story": "body", "path": [0], "off": 4 }, "focus": { "story": "body", "path": [0], "off": 8 } }),
    )
    .unwrap();
    made.execute("comment.add", json!({ "body": "Which one?", "author": "person:ada", "name": "Ada" })).unwrap();
    let kdoc = made.save(Some("Plan.kdoc")).unwrap();
    assert!(kition_doc_kit::kdm_model::kdoc::KDOC.read(&kdoc).is_ok(), "a .kdoc, not a Word document of that name");
    std::fs::write(root.join("Plan.kdoc"), kdoc).unwrap();

    let mut kit = Headless::<DocDocument>::new(KitInfo::from_manifest(MANIFEST, &[], kition_doc_kit::context::EDITOR_STATE).unwrap());
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("Plan.kdoc").unwrap(), read_only: false, create: None }).unwrap().id;
    let answer = kit.execute(&id, "file.export", params(json!({ "format": "docx" })), Origin::Agent).unwrap().result.unwrap();
    assert_eq!(answer["note"], "The .docx does not hold the account of who wrote 1 comment: the name is there.");
    let mut word = DocDocument::open("Plan.docx", &decode(answer["data"].as_str().unwrap())).unwrap();
    assert!(word.execute("file.inspect", json!({})).unwrap().to_string().contains("The quay wall is to be repaired"));
    let threads = word.execute("comment.list", json!({})).unwrap().to_string();
    assert!(threads.contains("Which one?") && threads.contains("Ada"), "{threads}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_agent_exports_every_declared_format_and_the_kit_writes_no_file() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let export = &manifest["agent"]["export"];
    let (command, data) = (export["command"].as_str().unwrap(), export["data"].as_str().unwrap());
    let root = std::env::temp_dir().join(format!("kition-doc-agent-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::copy(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/basic.docx")), root.join("basic.docx")).unwrap();
    given_fonts::give();
    let mut kit = Headless::<DocDocument>::new(KitInfo::from_manifest(MANIFEST, &[], kition_doc_kit::context::EDITOR_STATE).unwrap());
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("basic.docx").unwrap(), read_only: false, create: None }).unwrap().id;
    let heads = [("pdf", b"%PDF-".as_slice()), ("png", b"\x89PNG".as_slice()), ("docx", b"PK".as_slice())];
    let declared: Vec<&str> = manifest["exports"].as_array().unwrap().iter().map(|entry| entry["extension"].as_str().unwrap()).collect();
    assert_eq!(declared, heads.iter().map(|(extension, _)| *extension).collect::<Vec<_>>());
    for (extension, head) in heads {
        let answer = kit.execute(&id, command, params(json!({ "format": extension })), Origin::Agent).unwrap().result.unwrap();
        let bytes = decode(answer[data].as_str().unwrap());
        assert!(!bytes.is_empty() && bytes.starts_with(head), "{extension}: {:?}", &bytes[..bytes.len().min(8)]);
    }
    let target = root.join("out.pdf");
    assert!(kit.execute(&id, command, params(json!({ "format": "pdf", "path": target.to_string_lossy() })), Origin::Agent).is_err());
    assert!(!target.exists());
    let _ = std::fs::remove_dir_all(root);
}
