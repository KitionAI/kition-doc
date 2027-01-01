//! The pictures of a `.kdoc` an agent writes without the editor: no host keeps their bytes, so the
//! file carries them itself (`assets/<sha256>`, kition-base's asset standard K3), through the kits' MCP
//! server's tools and this executable.
//!
//! Case: `regressions/issue-kdoc-carries-its-assets`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const NAME: &str = "Report.kdoc";

/// What one agent's process answers to `steps` on [`NAME`] in `workspace`, run and closed again.
async fn agent(workspace: &Path, steps: Value) -> Value {
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(workspace.to_owned()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))]);
    if !workspace.join(NAME).exists() {
        call(&kits, "doc_create", json!({ "path": NAME })).await;
    }
    let ran = call(&kits, "doc_run", json!({ "path": NAME, "steps": steps })).await;
    kits.shutdown().await;
    ran
}

async fn call(kits: &KitManager, tool: &str, input: Value) -> Value {
    let answer = tools::call_as(kits, tool, &input, CallOptions::default(), "assets-agent").await.unwrap_or_else(|| panic!("{tool} is no tool"));
    answer.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
}

fn entries(file: &[u8]) -> Vec<String> {
    let zip = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    zip.file_names().filter(|name| name.starts_with("assets/")).map(str::to_owned).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_picture_is_in_the_kdoc_after_it_is_closed() {
    let root = std::env::temp_dir().join(format!("kition-doc-kdoc-assets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let mut dot = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 30, 30, 255])).write_to(&mut dot, image::ImageFormat::Png).unwrap();
    std::fs::write(root.join("dot.png"), dot.get_ref()).unwrap();

    let insert = json!([{ "command": "drawing.insert", "params": { "kind": "picture", "picture": { "path": "dot.png", "description": "A dot" } } }]);
    let ran = agent(&root, insert).await;
    assert!(!ran.to_string().contains("could not be stored"), "{ran}");
    // The next agent has the picture, and its save keeps it in the file.
    let named = |file: &[u8]| {
        let doc = DocDocument::open(NAME, file).unwrap();
        assert_eq!(doc.wanted_assets(), Vec::<String>::new(), "every picture is here");
        let reference = doc.assets()[0]["ref"].as_str().unwrap().to_owned();
        assert_eq!(entries(file), [reference.replace("kition-asset:", "assets/")]);
        assert_eq!(doc.asset_bytes(&reference), *dot.get_ref());
    };
    named(&std::fs::read(root.join(NAME)).unwrap());
    let ran = agent(&root, json!([{ "command": "file.properties", "params": { "set": { "title": "Harbour works" } } }])).await;
    assert!(!ran.to_string().contains("not loaded here"), "{ran}");
    named(&std::fs::read(root.join(NAME)).unwrap());
    std::fs::remove_dir_all(root).unwrap();
}
