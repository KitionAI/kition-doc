//! `kition-doc` draws with the fonts the kit brings (KHP A39), as its editor does, with no environment
//! variable naming a font folder. They are files the kit's lock lists, beside the executable or in the
//! machine's folder for all kits; the executable holds the one face every engine has compiled in and
//! no other.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_kition-doc");

/// The face compiled in: what text is drawn with before a file came.
const COMPILED_IN: &str = "fonts/source-sans-3/SourceSans3-Regular.ttf";

async fn call(kits: &KitManager, tool: &str, input: Value) -> Value {
    let answer = tools::call_as(kits, tool, &input, CallOptions::default(), "agent-fonts").await.unwrap_or_else(|| panic!("{tool} is no tool"));
    answer.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
}

/// The PNG `kition-doc` exports of a document that says `text`; a kit's process is started with an
/// empty environment.
async fn exported(kits: &KitManager, dir: &Path, name: &str, text: &str) -> Vec<u8> {
    let (document, picture) = (format!("{name}.docx"), format!("{name}.png"));
    call(kits, "doc_create", json!({ "path": document })).await;
    let first = call(kits, "doc_inspect", json!({ "path": document })).await["content"]["paragraphs"][0]["id"].clone();
    let step = json!({ "command": "text.insert", "params": { "text": text }, "on": [{ "para": first, "start": 0, "end": 0 }] });
    call(kits, "doc_run", json!({ "path": document, "steps": [step] })).await;
    call(kits, "doc_export", json!({ "path": document, "to": picture })).await;
    std::fs::read(dir.join(picture)).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn text_is_drawn_with_the_kits_fonts_without_an_environment_variable() {
    let root = std::env::temp_dir().join(format!("kition-doc-fonts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(root.clone()), vec![(kit, Some(PathBuf::from(PROGRAM)))]);
    // Two words of as many characters in each script the face compiled in has none of.
    for (script, one, other) in [("Chinese", "中文", "字体"), ("Korean", "한국", "문서")] {
        let one = exported(&kits, &root, &format!("{script}-1"), one).await;
        let other = exported(&kits, &root, &format!("{script}-2"), other).await;
        assert!(one != other, "two {script} words draw alike: neither has glyphs");
    }
    kits.shutdown().await;
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_executable_holds_no_font_but_the_one_compiled_in() {
    let program = std::fs::read(PROGRAM).unwrap();
    let files = kition_resources::RepositoryFiles::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    for path in files.paths() {
        let font = files.read(path).unwrap();
        // A stretch from its middle, where outlines are: no other file has the same.
        let part = &font[font.len() / 2..font.len() / 2 + 64];
        let held = program.windows(part.len()).any(|window| window == part);
        assert_eq!(held, path == COMPILED_IN, "{path}");
    }
}
