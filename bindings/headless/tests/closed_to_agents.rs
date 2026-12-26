//! Every command and parameter `kit.json` keeps for the person (`agent.editorOnly`) is refused to an
//! agent through the kits' MCP server's tools, and the refusal names the way an agent does it, the
//! entry's text (agent-interface standard section 4, "closed commands"); the file is as it was. A
//! command the engine does not have is refused too.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Map, Value, json};

const NAME: &str = "Closed.docx";

/// `agent.editorOnly`: each key with what an agent uses instead.
fn closed() -> Vec<(String, String)> {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"].as_object().unwrap().iter().map(|(key, instead)| (key.clone(), instead.as_str().unwrap().to_owned())).collect()
}

/// One `doc_run` of one step as the agent: the refusal's code and message; the step must not run.
async fn refused(kits: &KitManager, command: &str, params: Value) -> (String, String) {
    let input = json!({ "path": NAME, "steps": [{ "command": command, "params": params }] });
    match tools::call_as(kits, "doc_run", &input, CallOptions::default(), "closed-agent").await.unwrap() {
        Ok(output) => panic!("{command} ran for an agent: {}", output.output),
        Err(error) => {
            let structured = error.structured();
            (structured["error"]["code"].as_str().unwrap_or_default().to_owned(), error.message)
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn each_command_and_parameter_kept_for_a_person_is_refused_naming_the_kept_way() {
    let root = std::env::temp_dir().join(format!("kition-doc-closed-to-agents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let file = root.join(NAME);
    let mut doc = DocDocument::create(NAME, 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "Kept" })).unwrap();
    std::fs::write(&file, doc.save(None).unwrap()).unwrap();
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(root.clone()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))]);
    let before = std::fs::read(&file).unwrap();
    let closed = closed();
    assert!(closed.len() > 150, "the person's commands and parameters: {}", closed.len());
    let mut wrong = Vec::new();
    for (key, instead) in &closed {
        let (command, params) = match key.split_once('#') {
            Some((command, parameter)) => (command, Value::Object(Map::from_iter([(parameter.to_owned(), json!(1))]))),
            None => (key.as_str(), json!({})),
        };
        let (code, message) = refused(&kits, command, params).await;
        if !message.contains(instead.as_str()) {
            wrong.push(format!("{key}: {code} {message:?} does not name {instead:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} entries:\n{}", wrong.len(), wrong.join("\n"));
    // A command the engine does not have is not offered either.
    let (code, message) = refused(&kits, "doc.notInTheEngine", json!({})).await;
    assert_eq!(code, "unknown-command", "{message}");
    assert_eq!(std::fs::read(&file).unwrap(), before, "a refused call leaves the file as it was");
    kits.shutdown().await;
    std::fs::remove_dir_all(root).unwrap();
}

/// The Office clipboard's history and its pane are the person's (agent-interface standard R5): an
/// agent neither reads what was copied, nor pastes, removes or shows it. Copying and pasting within
/// one call stays an agent's (`concurrent_writes::independent::an_agent_pastes_only_what_its_own_call_copied`).
#[test]
fn the_clipboard_history_is_closed_to_agents() {
    let closed = closed();
    for command in [
        "edit.clipboardItems",
        "edit.clipboardPane",
        "edit.pasteClipboardItem",
        "edit.pasteAllClipboard",
        "edit.deleteClipboardItem",
        "edit.clearClipboard",
    ] {
        assert!(closed.iter().any(|(key, _)| key == command), "{command} is in agent.editorOnly");
        assert!(!kition_doc_kit::agent::allowed(command), "{command} is not offered to an agent");
    }
}

/// A command that answers a whole file, as base64 text, is the person's: an agent's copy is made by
/// `doc_create` with `from`, and a PDF by `doc_export`. Its answer took hundreds of thousands of
/// characters of what the agent can read.
#[test]
fn a_whole_file_is_never_answered_to_an_agent() {
    let closed = closed();
    for command in ["file.saveCopy", "file.print"] {
        assert!(closed.iter().any(|(key, _)| key == command), "{command} is in agent.editorOnly");
        assert!(!kition_doc_kit::agent::allowed(command), "{command} is not offered to an agent");
    }
}
