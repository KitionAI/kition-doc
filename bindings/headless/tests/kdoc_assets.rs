//! The pictures of a `.kdoc` an agent writes without the editor: no host keeps their bytes, so the
//! file carries them itself (`assets/<sha256>`, kition-base's asset standard K3), through the kits' MCP
//! server's tools and this executable. So does the file a merged draft is written to, and none carries
//! a picture that was deleted.
//!
//! Cases: `regressions/issue-kdoc-carries-its-assets`, `regressions/issue-kdoc-carries-what-it-shows`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions};
use kition_kits::{Caller, KitDefinition, KitManager, TemplateRequest};
use serde_json::{Value, json};

const NAME: &str = "Report.kdoc";

fn kits(workspace: &Path) -> KitManager {
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    KitManager::new(Some(workspace.to_owned()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))])
}

/// An empty workspace, called `name`.
fn workspace(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("kition-doc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::canonicalize(root).unwrap()
}

/// A picture of one colour in the workspace, as the file `name`: its entry in a `.kdoc`.
fn picture(workspace: &Path, name: &str, red: u8) -> String {
    let mut dot = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([red, 30, 30, 255])).write_to(&mut dot, image::ImageFormat::Png).unwrap();
    std::fs::write(workspace.join(name), dot.get_ref()).unwrap();
    format!("assets/{}", kition_kit::session::sha256_hex(dot.get_ref()))
}

fn insert(name: &str) -> Value {
    json!({ "command": "drawing.insert", "params": { "kind": "picture", "picture": { "path": name, "description": "A dot" } } })
}

/// What one agent's process answers to `steps` on [`NAME`] in `workspace`, run and closed again.
async fn agent(workspace: &Path, steps: Value) -> Value {
    let kits = kits(workspace);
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

/// An agent's draft is a state of the document, and its merge writes the file: the pictures the file
/// carried are in it still, but for one the draft deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_merged_draft_leaves_the_pictures_in_the_kdoc() {
    let root = workspace("kdoc-draft-assets");
    let mut holds = vec![picture(&root, "first.png", 200), picture(&root, "second.png", 90)];
    agent(&root, json!([insert("first.png"), insert("second.png")])).await;
    let here = || {
        let file = std::fs::read(root.join(NAME)).unwrap();
        assert_eq!(DocDocument::open(NAME, &file).unwrap().lacking(&[], false)["pictures"], 0, "the next run has what it shows");
        entries(&file).into_iter().collect::<BTreeSet<_>>()
    };
    assert_eq!(here(), holds.iter().cloned().collect());

    let kits = kits(&root).with_headless_drafts();
    let draft = async |step: Value| {
        let ran = call(&kits, "doc_run", json!({ "path": NAME, "draft": true, "steps": [{ "command": "drawing.describe" }, step] })).await;
        let merged = kition_kits::drafts::merge(&kits, NAME, false, None).await.unwrap_or_else(|error| panic!("{}", error.message));
        assert_eq!(merged["merged"], true, "{merged}");
        ran["completed"][0]["result"]["objects"].clone()
    };
    let objects = draft(json!({ "command": "file.properties", "params": { "set": { "title": "Harbour works" } } })).await;
    assert_eq!(here(), holds.iter().cloned().collect());
    draft(json!({ "command": "drawing.delete", "params": { "ids": [objects[1]["id"]] } })).await;
    holds.pop();
    assert_eq!(here(), holds.iter().cloned().collect());
    kits.shutdown().await;
    std::fs::remove_dir_all(root).unwrap();
}

/// A picture that was deleted is in the file no more, and a document made from the file misses none.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_picture_leaves_the_kdoc() {
    let root = workspace("kdoc-deleted-assets");
    let stays = picture(&root, "stays.png", 200);
    picture(&root, "goes.png", 90);
    agent(&root, json!([insert("stays.png"), insert("goes.png")])).await;
    assert_eq!(entries(&std::fs::read(root.join(NAME)).unwrap()).len(), 2);
    let kits = kits(&root);
    let described = call(&kits, "doc_run", json!({ "path": NAME, "steps": [{ "command": "drawing.describe" }] })).await;
    let id = described["completed"][0]["result"]["objects"][1]["id"].clone();
    assert!(id.is_string(), "{described}");
    call(&kits, "doc_run", json!({ "path": NAME, "steps": [{ "command": "drawing.delete", "params": { "ids": [id] } }] })).await;
    assert_eq!(entries(&std::fs::read(root.join(NAME)).unwrap()), [stays.as_str()]);
    let made = kits.instantiate(Caller::Agent, None, NAME, "Copy.kdoc", TemplateRequest::default()).await.unwrap();
    assert_eq!(made.assets.missing, [], "nothing of it is missing");
    assert_eq!(entries(&std::fs::read(root.join("Copy.kdoc")).unwrap()), [stays]);
    kits.shutdown().await;
    std::fs::remove_dir_all(root).unwrap();
}
