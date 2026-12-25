//! The files an agent names: by their path in the workspace (KHP A29), whatever folder the document
//! is in, through the kits' MCP server's tools and this executable.
//!
//! Case: `regressions/issue-files-by-workspace-path`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const AGENT: &str = "files-agent";

async fn call(kits: &KitManager, tool: &str, input: Value) -> Result<Value, Value> {
    let answer = tools::call_as(kits, tool, &input, CallOptions::default(), AGENT).await.unwrap_or_else(|| panic!("{tool} is no tool"));
    answer.map(|output| output.output).map_err(|error| error.structured())
}

fn picture(path: &str) -> Value {
    json!({ "command": "drawing.insert", "params": { "kind": "picture", "picture": { "path": path, "description": "A dot" } } })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_named_by_its_workspace_path_whatever_the_documents_folder() {
    let root = std::env::temp_dir().join(format!("kition-doc-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let workspace = root.join("workspace");
    let mut dot = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 30, 30, 255])).write_to(&mut dot, image::ImageFormat::Png).unwrap();
    for file in ["workspace/assets/a.png", "workspace/docs/media/b.png", "outside/secret.png"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), dot.get_ref()).unwrap();
    }
    let workspace = std::fs::canonicalize(workspace).unwrap();
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(workspace.clone()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))]);
    for document in ["top.docx", "docs/in.docx", "docs/2026/deep.docx"] {
        std::fs::create_dir_all(workspace.join(document).parent().unwrap()).unwrap();
        std::fs::write(workspace.join(document), DocDocument::create(document, 612, 792).unwrap().save(Some(document)).unwrap()).unwrap();
        for path in ["assets/a.png", "docs/media/b.png"] {
            call(&kits, "doc_run", json!({ "path": document, "steps": [picture(path)] }))
                .await
                .unwrap_or_else(|refused| panic!("{path} in {document}: {refused}"));
        }
        // One form: a path from the document's folder names nothing, and one through `..` is refused.
        let missing = call(&kits, "doc_run", json!({ "path": document, "steps": [picture("media/b.png")] })).await.unwrap_err();
        let said = missing["error"]["message"].as_str().unwrap();
        assert!(said.contains("media/b.png") && !said.contains("../"), "the file as the agent named it: {said}");
        for path in ["../assets/a.png", "../outside/secret.png", "../../outside/secret.png"] {
            let refused = call(&kits, "doc_run", json!({ "path": document, "steps": [picture(path)] })).await.unwrap_err();
            assert_eq!(refused["error"]["code"], "not-allowed", "{path} in {document}: {refused}");
        }
        let read = call(&kits, "doc_run", json!({ "path": document, "steps": [{ "command": "drawing.describe" }] })).await.unwrap();
        let pictures = read["completed"][0]["result"]["objects"].as_array().unwrap_or_else(|| panic!("{read}"));
        assert_eq!(pictures.iter().filter(|object| object["kind"] == "picture").count(), 2, "{read}");
    }
    kits.shutdown().await;
    std::fs::remove_dir_all(root).unwrap();
}
