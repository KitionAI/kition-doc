//! What a step does to the paragraphs its `on` names, through the kits' MCP server's tools on the
//! `kition-doc` executable, as an agent calls them.
//!
//! - A step acts on the paragraphs `on` names and on no other: one between two named paragraphs
//!   stays as it is, or the step is refused with the reason.
//! - A command that puts something new in the document puts it after the paragraphs `on` names:
//!   their text stays.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const AGENT: &str = "on-paragraphs-agent";
const TEXTS: [&str; 4] = ["Alpha one", "Beta two", "Gamma three", "Delta four"];
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A workspace served by the kits' MCP server's tools, with a document of the paragraphs [`TEXTS`].
struct Workspace {
    kits: KitManager,
    root: PathBuf,
    /// The documents made so far, each a file of its own ([`Self::file`]).
    made: AtomicUsize,
}

impl Workspace {
    async fn new() -> Self {
        let root = std::env::temp_dir().join(format!("kition-doc-on-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
        let kits = KitManager::new(Some(root.clone()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))]);
        let ws = Self { kits, root, made: AtomicUsize::new(0) };
        ws.create().await;
        ws
    }

    /// The document in hand: the last one made.
    fn file(&self) -> String {
        format!("On-{}.docx", self.made.load(Ordering::Relaxed))
    }

    /// The document as every test starts from it, in a new file: the kit holds the one before open
    /// and writes it back when it likes, so its name is not free again by removing it.
    async fn create(&self) {
        self.made.fetch_add(1, Ordering::Relaxed);
        self.ok("doc_create", json!({ "path": self.file() })).await;
        let first = self.blocks().await[0]["id"].clone();
        self.run("text.insert", json!({ "text": TEXTS[0] }), json!([{ "para": first, "start": 0, "end": 0 }])).await.unwrap();
        for text in TEXTS.iter().skip(1) {
            let last = self.blocks().await.last().unwrap()["id"].clone();
            self.run("paragraph.insert", json!({ "after": last, "text": text }), Value::Null).await.unwrap();
        }
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        let answer = tools::call_as(&self.kits, tool, &input, CallOptions::default(), AGENT).await;
        answer
            .unwrap_or_else(|| panic!("{tool} is no tool"))
            .map(|output| output.output)
            .unwrap_or_else(|e| panic!("{tool} {input}: {}", e.structured()))
    }

    /// One step on `on` (left out when `null`): its answer, or why it was refused.
    async fn run(&self, command: &str, params: Value, on: Value) -> Result<Value, String> {
        let mut step = json!({ "command": command, "params": params });
        if !on.is_null() {
            step["on"] = on;
        }
        let input = json!({ "path": self.file(), "steps": [step] });
        let answer = tools::call_as(&self.kits, "doc_run", &input, CallOptions::default(), AGENT).await.expect("doc_run is a tool");
        answer.map(|output| output.output["completed"][0]["result"].clone()).map_err(|error| error.message)
    }

    /// The body's paragraphs and tables, as `doc_inspect` lists them.
    async fn blocks(&self) -> Vec<Value> {
        let read = self.ok("doc_inspect", json!({ "path": self.file() })).await;
        read["content"]["paragraphs"].as_array().unwrap_or_else(|| panic!("the blocks: {read}")).clone()
    }

    async fn close(self) {
        self.kits.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn texts(blocks: &[Value]) -> Vec<&str> {
    blocks.iter().map(|block| block["text"].as_str().unwrap_or("")).collect()
}

/// A style and a paragraph property set on paragraphs 0 and 2 are theirs alone: paragraph 1,
/// between them, keeps its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_paragraph_format_leaves_the_paragraphs_between_the_named_ones() {
    let ws = Workspace::new().await;
    let blocks = ws.blocks().await;
    let on = json!([blocks[0]["id"], blocks[2]["id"]]);
    ws.run("paragraph.set", json!({ "props": { "style": "Heading1", "align": "center" } }), on).await.unwrap();
    let mut found = Vec::new();
    for block in ws.blocks().await {
        let props = ws.run("paragraph.dialog", json!({}), json!([block["id"]])).await.unwrap()["props"].clone();
        found.push((block["style"].as_str().unwrap_or("Normal").to_owned(), props["align"] == "center"));
    }
    let heading = ("Heading1".to_owned(), true);
    let plain = ("Normal".to_owned(), false);
    assert_eq!(found, [heading.clone(), plain.clone(), heading, plain]);
    ws.close().await;
}

/// So is a character format.
#[tokio::test(flavor = "multi_thread")]
async fn a_character_format_leaves_the_paragraphs_between_the_named_ones() {
    let ws = Workspace::new().await;
    let blocks = ws.blocks().await;
    // In any order, one of them twice.
    let on = json!([blocks[3]["id"], blocks[0]["id"], blocks[3]["id"]]);
    ws.run("format.set", json!({ "props": { "bold": true } }), on).await.unwrap();
    let mut bold = Vec::new();
    for block in &blocks {
        let state = ws.run("format.state", json!({}), json!([block["id"]])).await.unwrap();
        bold.push(state["props"]["bold"] == true);
    }
    assert_eq!(bold, [true, false, false, true]);
    ws.close().await;
}

/// A section's page is set for the sections the named paragraphs are in, one between them keeps its
/// own; a range of paragraphs named whole sets every one of their sections, as one step each.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_setting_leaves_the_sections_between_the_named_ones() {
    let ws = Workspace::new().await;
    for text in [TEXTS[1], TEXTS[0]] {
        let blocks = ws.blocks().await;
        let on = blocks.iter().find(|block| block["text"] == text).unwrap()["id"].clone();
        ws.run("page.break", json!({ "kind": "nextPage" }), json!([on])).await.unwrap();
    }
    // Alpha | "", Beta | "", Gamma, Delta.
    let blocks = ws.blocks().await;
    assert_eq!(texts(&blocks), [TEXTS[0], "", TEXTS[1], "", TEXTS[2], TEXTS[3]]);
    let id = |k: usize| blocks[k]["id"].clone();
    let every = json!(blocks.iter().map(|block| block["id"].clone()).collect::<Vec<_>>());
    let apart = json!([id(0), id(5)]);
    let read = async |member: &str| {
        let mut found = Vec::new();
        for k in [0, 2, 4] {
            found.push(ws.run("page.section", json!({}), json!([id(k)])).await.unwrap()[member].clone());
        }
        found
    };
    for (command, params, member) in [
        ("page.pageSetup", json!({ "section": { "orientation": "landscape" } }), "orientation"),
        ("page.pageSetup", json!({ "section": { "margins": { "left": 100 } } }), "margins"),
        ("page.columns", json!({ "count": 2 }), "columns"),
        ("page.lineNumbers", json!({ "value": "continuous" }), "lineNumbers"),
        ("page.borders", json!({ "kind": "box" }), "pageBorders"),
    ] {
        let before = read(member).await;
        ws.run(command, params.clone(), apart.clone()).await.unwrap_or_else(|e| panic!("{command}: {e}"));
        let after = read(member).await;
        assert!(after[0] != before[0] && after[2] != before[2], "{command} {params}: {after:?}");
        assert_eq!(after[0], after[2], "{command} {params}");
        assert_eq!(after[1], before[1], "{command} {params}: the section between");
        ws.run(command, params.clone(), every.clone()).await.unwrap_or_else(|e| panic!("{command}: {e}"));
        let after = read(member).await;
        assert!(after.iter().all(|section| *section == after[0]) && after[1] != before[1], "{command} {params}: {after:?}");
    }
    ws.close().await;
}

/// The cells of a table are named by their paragraphs: two cells one row apart are those two, not
/// the block of cells whose corners they are.
#[tokio::test(flavor = "multi_thread")]
async fn a_format_on_two_cells_leaves_the_other_cells() {
    let ws = Workspace::new().await;
    let last = ws.blocks().await[3]["id"].clone();
    let table = ws
        .run("table.insert", json!({ "cells": [["a", "b"], ["c", "d"]] }), json!([{ "para": last, "start": 10, "end": 10 }]))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let blocks = ws.blocks().await;
    let rows = &blocks.iter().find(|block| block["id"] == table["id"]).unwrap()["rows"];
    let id = |r: usize, c: usize| rows[r]["cells"][c]["paragraphs"][0]["id"].clone();
    ws.run("format.set", json!({ "props": { "italic": true } }), json!([id(0, 1), id(1, 0)])).await.unwrap();
    for (r, c, italic) in [(0, 0, false), (0, 1, true), (1, 0, true), (1, 1, false)] {
        let state = ws.run("format.state", json!({}), json!([id(r, c)])).await.unwrap();
        assert_eq!(state["props"]["italic"] == true, italic, "cell {r}, {c}: {state}");
    }
    // A whole row named is a block of cells, as it was: its cells are merged.
    ws.run("table.merge", json!({}), json!([id(0, 0), id(0, 1)])).await.unwrap();
    ws.close().await;
}

/// A command that acts on one stretch of text (it replaces it, copies it, numbers it as one list)
/// is refused when unnamed paragraphs are between the named ones, saying which; nothing runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_would_take_the_paragraphs_between_is_refused() {
    let ws = Workspace::new().await;
    let before = ws.blocks().await;
    let on = json!([before[0]["id"], before[2]["id"]]);
    let between = before[1]["id"].as_str().unwrap();
    for (command, params) in [
        ("text.insert", json!({ "text": "New" })),
        ("text.delete", json!({})),
        ("edit.cut", json!({})),
        ("edit.copy", json!({})),
        ("paragraph.numbering", json!({})),
        ("paragraph.sort", json!({})),
        ("table.fromText", json!({})),
        ("link.insert", json!({ "url": "https://example.com" })),
        ("format.state", json!({})),
    ] {
        let refused = match ws.run(command, params, on.clone()).await {
            Ok(answer) => panic!("{command} ran: {answer}"),
            Err(refused) => refused,
        };
        assert!(refused.contains(command) && refused.contains(between) && refused.contains("`on`"), "{command}: {refused}");
    }
    assert_eq!(ws.blocks().await, before);
    // Neighbours are one stretch, whatever their order in `on`.
    ws.run("text.insert", json!({ "text": "New" }), json!([before[1]["id"], before[0]["id"]])).await.unwrap();
    assert_eq!(texts(&ws.blocks().await), ["New", TEXTS[2], TEXTS[3]]);
    ws.close().await;
}

/// `paragraph.delete` takes the paragraphs `on` names away whole, one between them stays, and the
/// ids of the others are as they were.
#[tokio::test(flavor = "multi_thread")]
async fn the_named_paragraphs_are_deleted_whole_and_no_other() {
    let ws = Workspace::new().await;
    let before = ws.blocks().await;
    ws.run("paragraph.delete", json!({}), json!([before[2]["id"], before[0]["id"]])).await.unwrap();
    let after = ws.blocks().await;
    assert_eq!(texts(&after), [TEXTS[1], TEXTS[3]]);
    assert_eq!([&after[0]["id"], &after[1]["id"]], [&before[1]["id"], &before[3]["id"]]);
    // Part of a paragraph is `text.delete`'s.
    let refused = ws.run("paragraph.delete", json!({}), json!([{ "para": after[0]["id"], "start": 0, "end": 2 }])).await.unwrap_err();
    assert!(refused.contains("text.delete"), "{refused}");
    assert_eq!(ws.blocks().await, after);
    ws.close().await;
}

/// A table named in `on` stands for the paragraphs of all its cells to a command that formats
/// them, and for itself to one that acts on a table; a command that acts on paragraphs otherwise
/// refuses it, saying how its paragraphs are found.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_named_is_all_its_cells() {
    let ws = Workspace::new().await;
    let last = ws.blocks().await[3]["id"].clone();
    let cells = json!([["a", "b"], ["c", "d"]]);
    let table = ws.run("table.insert", json!({ "cells": cells }), json!([{ "para": last, "start": 10, "end": 10 }])).await.unwrap()["id"].clone();
    ws.run("format.set", json!({ "props": { "italic": true } }), json!([table])).await.unwrap();
    ws.run("paragraph.set", json!({ "props": { "align": "center" } }), json!([table])).await.unwrap();
    let blocks = ws.blocks().await;
    let rows = blocks.iter().find(|block| block["id"] == table).unwrap()["rows"].clone();
    for (r, c) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let on = json!([rows[r]["cells"][c]["paragraphs"][0]["id"]]);
        let state = ws.run("format.state", json!({}), on.clone()).await.unwrap();
        assert_eq!(state["props"]["italic"], true, "cell {r}, {c}: {state}");
        let props = ws.run("paragraph.dialog", json!({}), on).await.unwrap()["props"].clone();
        assert_eq!(props["align"], "center", "cell {r}, {c}: {props}");
    }
    let state = ws.run("format.state", json!({}), json!([blocks[0]["id"]])).await.unwrap();
    assert_ne!(state["props"]["italic"], true, "a paragraph outside the table: {state}");
    for command in ["text.insert", "paragraph.delete"] {
        let params = if command == "text.insert" { json!({ "text": "x" }) } else { json!({}) };
        let refused = ws.run(command, params, json!([table])).await.unwrap_err();
        assert!(refused.contains("names a table") && refused.contains("doc_inspect"), "{command}: {refused}");
    }
    ws.run("table.deleteTable", json!({}), json!([table])).await.unwrap();
    assert_eq!(texts(&ws.blocks().await)[..4], TEXTS);
    ws.close().await;
}

/// `table.insert` on a paragraph with text puts the table after it; the text stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_goes_after_the_paragraph_it_is_inserted_on() {
    let ws = Workspace::new().await;
    let named = ws.blocks().await[1]["id"].clone();
    let answer = ws.run("table.insert", json!({ "cells": [["Region", "Sales"], ["North", "1.2M"]] }), json!([named])).await.unwrap();
    let blocks = ws.blocks().await;
    assert_eq!((&blocks[1]["id"], &blocks[1]["text"]), (&named, &json!(TEXTS[1])), "{blocks:?}");
    assert_eq!(blocks[2]["id"], answer["id"], "the table is next: {blocks:?}");
    assert_eq!(blocks[2]["rows"][1]["cells"][1]["paragraphs"][0]["text"], "1.2M");
    let kept: Vec<&str> = texts(&blocks).into_iter().filter(|text| TEXTS.contains(text)).collect();
    assert_eq!(kept, TEXTS, "no paragraph lost its text: {blocks:?}");
    ws.close().await;
}

/// It is not drawn: `drawing.insert` of kind table names `table.insert`, and the file stays as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_table_is_not_drawn_on_the_paragraph_it_is_asked_for_on() {
    let ws = Workspace::new().await;
    let (named, before) = (ws.blocks().await[1]["id"].clone(), std::fs::read(ws.root.join(ws.file())).unwrap());
    let (cells, frame) = (json!({ "cells": [["Region", "Sales"], ["North", "1.2M"]] }), json!({ "x": 72, "y": 300, "width": 200, "height": 60 }));
    for params in [
        json!({ "kind": "table" }),
        json!({ "kind": "table", "frame": frame }),
        json!({ "kind": "table", "table": cells }),
        json!({ "kind": "table", "table": cells, "frame": frame }),
    ] {
        let refused = ws.run("drawing.insert", params.clone(), json!([named])).await.unwrap_err();
        assert!(refused.contains(r#"table.insert {"cells": "#), "{params}: {refused}");
        assert!(std::fs::read(ws.root.join(ws.file())).unwrap() == before, "{params}: the file changed");
    }
    ws.close().await;
}

/// An object goes to another page with the character that anchors it in the text, cut and pasted in one
/// call as the refusal of `drawing.format` with another page says: it is the same object, on that page.
#[tokio::test(flavor = "multi_thread")]
async fn an_object_goes_to_another_page_with_its_character() {
    let ws = Workspace::new().await;
    for (kind, listed_as) in [("shape", "shape"), ("textBox", "textBox"), ("chart", "graphic")] {
        ws.create().await;
        let ids: Vec<Value> = ws.blocks().await.iter().map(|block| block["id"].clone()).collect();
        ws.run("page.break", json!({}), json!([{ "para": ids[3], "start": 0, "end": 0 }])).await.unwrap();
        let frame = json!({ "x": 150, "y": 200, "width": 120, "height": 60 });
        let params = json!({ "kind": kind, "frame": frame, "placement": { "page": "page:1", "wrap": "square" } });
        let id = ws.run("drawing.insert", params, json!([{ "para": ids[1], "start": 0, "end": 0 }])).await.unwrap()["id"].clone();
        let described = async || ws.run("drawing.describe", json!({ "ids": [id] }), Value::Null).await.unwrap()["objects"][0].clone();
        let before = described().await;
        assert_eq!(before["placement"]["page"], "page:1", "{before}");
        let refused = ws.run("drawing.format", json!({ "ids": [id], "placement": { "page": "page:2" } }), Value::Null).await.unwrap_err();
        assert!(refused.contains("edit.cut `on` that character") && refused.contains("edit.paste `on`"), "{kind}: {refused}");

        let blocks = ws.blocks().await;
        let character = blocks.iter().find_map(|block| {
            let object = block["objects"].as_array()?.iter().find(|object| object["kind"] == listed_as)?;
            Some((block["id"].clone(), object["off"].as_u64()?))
        });
        let (holder, off) = character.unwrap_or_else(|| panic!("{kind}: {blocks:?}"));
        let last = blocks.last().unwrap();
        assert!(last["text"].as_str().unwrap().ends_with(TEXTS[3]), "{blocks:?}");
        let end = last["text"].as_str().unwrap().chars().count();
        let steps = json!([
            { "command": "edit.cut", "on": [{ "para": holder, "start": off, "end": off + 1 }] },
            { "command": "edit.paste", "on": [{ "para": last["id"], "start": end, "end": end }] },
        ]);
        ws.ok("doc_run", json!({ "path": ws.file(), "steps": steps })).await;
        let after = described().await;
        assert_eq!((&after["id"], &after["placement"]["page"]), (&id, &json!("page:2")), "{kind}: {after}");
        for member in ["width", "height"] {
            assert_eq!(after["frame"][member], before["frame"][member], "{kind}: {after}");
        }
        // Its place there is then set as on any page.
        ws.run("drawing.transform", json!({ "ids": [id], "frame": { "x": 90, "y": 400 } }), Value::Null).await.unwrap();
        let placed = described().await;
        assert_eq!((placed["frame"]["x"].as_f64(), placed["frame"]["y"].as_f64()), (Some(90.0), Some(400.0)), "{kind}: {placed}");
        assert_eq!(placed["placement"]["page"], "page:2", "{kind}: {placed}");
    }
    ws.close().await;
}

/// So does every other command that puts something new in the document: the text of the paragraph
/// (or paragraphs) `on` names stays, and what is new comes after it.
#[tokio::test(flavor = "multi_thread")]
async fn an_inserting_command_keeps_the_text_of_the_paragraphs_it_names() {
    let ws = Workspace::new().await;
    let frame = json!({ "width": 120, "height": 60 });
    let chart = json!({ "kind": "column", "categories": ["a", "b"], "series": [{ "name": "s", "values": [1, 2] }] });
    let mut tried = 0;
    for (command, params) in [
        ("drawing.insert", json!({ "kind": "shape", "geometry": { "preset": "ellipse" }, "frame": frame })),
        ("drawing.insert", json!({ "kind": "textBox", "frame": frame, "text": { "paragraphs": [{ "runs": [{ "text": "box" }] }] } })),
        ("drawing.insert", json!({ "kind": "chart", "frame": frame, "chart": chart })),
        ("drawing.insert", json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "x": 100, "y": 100, "width": 50, "height": 50 } })),
        ("toc.insert", json!({})),
        ("tableOfFigures.insert", json!({})),
        ("index.insert", json!({})),
        ("tableOfAuthorities.insert", json!({})),
        ("bibliography.insert", json!({})),
        ("pageNumber.insert", json!({ "position": "current" })),
        ("pageNumber.insert", json!({ "position": "bottom" })),
        ("caption.insert", json!({ "label": "Figure", "text": "A caption" })),
        ("footnote.insert", json!({ "text": "A note" })),
        ("endnote.insert", json!({ "text": "A note" })),
        ("field.insert", json!({ "code": "PAGE" })),
        ("field.insertDateTime", json!({ "format": "yyyy-MM-dd" })),
        ("field.insertDateTime", json!({ "format": "yyyy-MM-dd", "update": true })),
        ("field.insertDocProperty", json!({ "name": "title" })),
        ("symbol.insert", json!({ "char": "\u{2665}" })),
        ("equation.insert", json!({ "linear": "E=mc^2", "edit": false })),
        ("signatureLine.insert", json!({ "signer": "Ann Lee" })),
        ("horizontalLine.insert", json!({})),
        ("page.insertBlank", json!({})),
        ("page.break", json!({ "kind": "page" })),
        ("page.break", json!({ "kind": "column" })),
        ("page.break", json!({ "kind": "textWrapping" })),
        ("page.break", json!({ "kind": "nextPage" })),
        ("text.newParagraph", json!({})),
        ("text.tab", json!({})),
        ("text.nbsp", json!({})),
        ("text.nbHyphen", json!({})),
        ("text.optionalHyphen", json!({})),
        ("mailMerge.insertField", json!({ "field": "City" })),
        ("mailMerge.addressBlock", json!({})),
        ("mailMerge.greetingLine", json!({})),
    ] {
        ws.create().await;
        let blocks = ws.blocks().await;
        // Two neighbours: what is new goes after the second.
        let on = json!([blocks[1]["id"], blocks[2]["id"]]);
        ws.run(command, params.clone(), on).await.unwrap_or_else(|e| panic!("{command} {params}: {e}"));
        let after = ws.blocks().await;
        let found = texts(&after);
        let mut from = 0;
        for text in TEXTS {
            let at = found[from..].iter().position(|found| found.starts_with(text));
            from += at.unwrap_or_else(|| panic!("{command} {params}: `{text}` is lost: {found:?}")) + 1;
        }
        tried += 1;
    }
    assert_eq!(tried, 35);
    ws.close().await;
}

/// A step that writes a header or footer leaves the caret in it, and the selection goes back to the
/// text after the call: that is no edit, and the answer does not say it failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_that_writes_a_header_or_footer_puts_the_selection_back() {
    let ws = Workspace::new().await;
    for (command, params) in [
        ("footer.insert", json!({ "text": "Internal draft" })),
        ("header.insert", json!({ "text": "Internal draft" })),
        ("pageNumber.insert", json!({ "position": "bottom" })),
        ("pageNumber.insert", json!({ "position": "top" })),
    ] {
        ws.create().await;
        let input = json!({ "path": ws.file(), "steps": [{ "command": command, "params": params }] });
        let answer = tools::call_as(&ws.kits, "doc_run", &input, CallOptions::default(), AGENT).await.expect("doc_run is a tool");
        let summary = answer.unwrap_or_else(|error| panic!("{command}: {}", error.structured())).summary;
        assert!(!summary.contains("could not be put back"), "{command}: {summary}");
    }
    ws.close().await;
}
