//! One way per thing (the agent interface standard, kition-sdk `docs/standards/agent-interface.md`):
//! what an agent is told is what the kit takes, through the kits' MCP server's tools on the
//! `kition-doc` executable, as an agent calls them.
//!
//! - The guide's start section stays within 3,500 characters (R12), and its example runs as written,
//!   with the id a new document gives for its placeholder (T3).
//! - Written forms (T1), type by type: a drawing's frame, geometry, fill, stroke and effects, its
//!   text object with its paragraphs and runs, a colour, the character properties, the paragraph
//!   properties, the section, and a table with its row and cell. Each member listed is taken written
//!   alone and reads back as written; a member not listed is refused, by its name or with the form
//!   to write, and nothing runs.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use kition_kits::tools::{self, CallOptions, KitToolError, KitToolOutput};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Map, Value, json};

const GUIDE: &str = include_str!("../../../agent/guide.md");
/// The document model's schema: the members of the stored properties the commands write.
const MODEL: &str = include_str!("../../../crates/kdm/kdm-model/model/schema.json");
const AGENT: &str = "one-way-agent";
const FILE: &str = "Forms.docx";
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A workspace served by the kits' MCP server's tools, with the `kition-doc` executable.
struct Workspace {
    kits: KitManager,
    root: PathBuf,
}

fn kits(root: &std::path::Path) -> KitManager {
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    KitManager::new(Some(root.to_owned()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))])
}

impl Workspace {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("kition-doc-one-way-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        Self { kits: kits(&root), root }
    }

    async fn call(&self, tool: &str, input: &Value) -> Result<KitToolOutput, KitToolError> {
        tools::call_as(&self.kits, tool, input, CallOptions::default(), AGENT).await.unwrap_or_else(|| panic!("{tool} is no tool"))
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        self.call(tool, &input).await.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
    }

    /// One step on `on` ([`FILE`]): its answer.
    async fn step(&self, command: &str, params: Value, on: &Value) -> Value {
        let ran = self.ok("doc_run", json!({ "path": FILE, "steps": [step(command, params, on)] })).await;
        ran["completed"][0]["result"].clone()
    }

    /// The refusal of one step, which must not run.
    async fn refused(&self, command: &str, params: Value, on: &Value) -> String {
        let input = json!({ "path": FILE, "steps": [step(command, params, on)] });
        match self.call("doc_run", &input).await {
            Ok(output) => panic!("{input} ran: {}", output.output),
            Err(error) => error.message,
        }
    }

    /// What `doc_commands` answers for `command`: its parameters, and each type it states.
    async fn listed(&self, command: &str) -> (Value, Value) {
        let answer = self.ok("doc_commands", json!({ "path": FILE, "query": command })).await;
        let commands = answer["commands"].as_array().unwrap_or_else(|| panic!("a list: {answer}"));
        let listed = commands.iter().find(|listed| listed["id"] == command).unwrap_or_else(|| panic!("{command} is listed: {answer}"));
        (listed["params"]["properties"].clone(), answer["types"].clone())
    }

    /// A new document with one paragraph of text: the paragraph's id.
    async fn document(&self) -> Value {
        self.ok("doc_create", json!({ "path": FILE })).await;
        let read = self.ok("doc_inspect", json!({ "path": FILE })).await;
        let paragraph = read["content"]["paragraphs"][0]["id"].clone();
        self.step("text.insert", json!({ "text": "Hello wide world" }), &json!([{ "para": paragraph, "start": 0, "end": 0 }])).await;
        paragraph
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.root.join(FILE)).unwrap()
    }

    async fn close(self) {
        self.kits.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// One step; `on` left out when `null`.
fn step(command: &str, params: Value, on: &Value) -> Value {
    let mut step = json!({ "command": command, "params": params });
    if !on.is_null() {
        step["on"] = on.clone();
    }
    step
}

/// `{name: value}`.
fn one(name: &str, value: Value) -> Value {
    Value::Object(Map::from_iter([(name.to_owned(), value)]))
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// `read` holds every member `written` names, with the same value (a number within the file's
/// rounding).
fn holds(read: &Value, written: &Value) -> bool {
    match (read, written) {
        (Value::Object(read), Value::Object(written)) => written.iter().all(|(name, value)| read.get(name).is_some_and(|read| holds(read, value))),
        (Value::Array(read), Value::Array(written)) => read.len() == written.len() && read.iter().zip(written).all(|(a, b)| holds(a, b)),
        (Value::Number(read), Value::Number(written)) => (read.as_f64().unwrap() - written.as_f64().unwrap()).abs() < 0.01,
        _ => read == written,
    }
}

// The guide.

/// The start section, trimmed.
fn start() -> &'static str {
    let from = GUIDE.find("<!-- agent-start -->").unwrap() + "<!-- agent-start -->".len();
    let to = GUIDE.find("<!-- /agent-start -->").unwrap();
    GUIDE[from..to].trim()
}

/// The start section's `doc_run` example: its input.
fn example() -> Value {
    let block = start().split("```json").nth(1).and_then(|rest| rest.split("```").next()).unwrap();
    let input = block.trim().strip_prefix("doc_run").unwrap().trim();
    serde_json::from_str(input).unwrap_or_else(|e| panic!("the example is JSON: {e}\n{input}"))
}

#[test]
fn the_start_section_stays_within_its_budget() {
    let length = start().chars().count();
    assert!(length <= 3_500, "the start section is {length} characters");
}

/// The start section's loop on a new document: `doc_create`, `doc_inspect` for the paragraph's id
/// and the revision, the example with that id for its placeholder, and what it made read back.
#[tokio::test(flavor = "multi_thread")]
async fn the_start_sections_example_runs_as_written() {
    let ws = Workspace::new();
    let written = example();
    let path = written["path"].as_str().unwrap().to_owned();
    ws.ok("doc_create", json!({ "path": path })).await;
    let read = ws.ok("doc_inspect", json!({ "path": path })).await;
    let id = read["content"]["paragraphs"][0]["id"].as_str().unwrap_or_else(|| panic!("the paragraph's id: {read}"));
    assert!(
        written.to_string().contains("para:1F3542F4") && start().contains("`para:1F3542F4` stands for the id"),
        "the placeholder the guide names"
    );
    let mut input: Value = serde_json::from_str(&written.to_string().replace("para:1F3542F4", id)).unwrap();
    input["basis"] = read["revision"].clone();
    let ran = ws.ok("doc_run", input).await;
    assert_eq!(ran["completed"].as_array().map(Vec::len), written["steps"].as_array().map(Vec::len), "every step ran: {ran}");

    let read = ws.ok("doc_inspect", json!({ "path": path })).await;
    let blocks = read["content"]["paragraphs"].as_array().unwrap_or_else(|| panic!("the blocks: {read}"));
    let block =
        |text: &str| blocks.iter().find(|block| block["text"].as_str().is_some_and(|t| t.contains(text))).unwrap_or_else(|| panic!("{text}: {read}"));
    assert_eq!(block("Quarterly report")["style"], "Heading1", "{read}");
    let table = blocks.iter().find(|block| block["rows"].is_array()).unwrap_or_else(|| panic!("the table: {read}"));
    assert_eq!(table["rows"][1]["cells"][1]["paragraphs"][0]["text"], "1.2M", "{table}");
    let intro = json!([{ "para": block("Sales rose")["id"], "start": 0, "end": 10 }]);
    let run = |command: &str, params: Value, on: &Value| ws.ok("doc_run", json!({ "path": path, "steps": [step(command, params, on)] }));
    let state = run("format.state", json!({}), &intro).await["completed"][0]["result"]["props"].clone();
    assert!(holds(&state, &json!({ "bold": true, "color": { "rgb": "#1F6F54" } })), "{state}");
    let drawn = run("drawing.describe", json!({}), &Value::Null).await["completed"][0]["result"]["objects"].clone();
    assert_eq!(drawn[0]["text"]["paragraphs"][0]["runs"][0]["text"], "North leads", "{drawn}");
    let checked = ws.ok("doc_check", json!({ "path": path })).await;
    let errors = checked["diagnostics"].as_array().into_iter().flatten().filter(|found| found["severity"] == "error").count();
    assert_eq!(errors, 0, "{checked}");
    ws.close().await;
}

/// The guide's template example on a template that has its fields and paragraphs: one read and one
/// run make the document, in the template's formatting, with nothing of its sample text left.
#[tokio::test(flavor = "multi_thread")]
async fn the_template_example_runs_as_written() {
    let ws = Workspace::new();
    let section = GUIDE.split("## Fields: fill in a template").nth(1).unwrap();
    let block = section.split("```json").nth(1).and_then(|rest| rest.split("```").next()).unwrap();
    let call = |tool: &str| -> Value {
        let input = block.split(&format!("\n{tool} ")).nth(1).unwrap().split("\ndoc_").next().unwrap();
        serde_json::from_str(input).unwrap_or_else(|e| panic!("the example is JSON: {e}\n{input}"))
    };
    let (create, inspect, written) = (call("doc_create"), call("doc_inspect"), call("doc_run"));

    // The template: three named fields, a line to write over and one to take away.
    let template = create["from"].as_str().unwrap();
    ws.ok("doc_create", json!({ "path": template })).await;
    let read = ws.ok("doc_inspect", json!({ "path": template })).await;
    let title = &read["content"]["paragraphs"][0]["id"];
    let steps = [
        json!({ "command": "text.insert", "on": [title], "params": { "text": "Sample title" } }),
        json!({ "command": "paragraph.insert", "as": "body", "params": { "after": title, "text": "Sample body" } }),
        json!({ "command": "paragraph.insert", "as": "more", "params": { "after": "$body", "text": "Sample body, continued" } }),
        json!({ "command": "paragraph.insert", "as": "urgency", "params": { "after": "$more", "text": "Most urgent" } }),
        json!({ "command": "paragraph.insert", "as": "sender", "params": { "after": "$urgency", "text": "Sample sender" } }),
        json!({ "command": "paragraph.insert", "params": { "after": "$sender", "text": "Sample copies" } }),
        json!({ "command": "format.set", "on": [title], "params": { "props": { "bold": true, "fontSize": 22 } } }),
        json!({ "command": "paragraph.set", "on": ["$sender"], "params": { "props": { "align": "right" } } }),
        json!({ "command": "form.addField", "on": [title], "params": { "kind": "text", "name": "title" } }),
        json!({ "command": "form.addField", "on": ["$body", "$more"], "params": { "kind": "richText", "name": "body" } }),
        json!({ "command": "form.addField", "on": ["$urgency"], "params": { "kind": "text", "name": "urgency" } }),
    ];
    ws.ok("doc_run", json!({ "path": template, "steps": steps })).await;

    ws.ok("doc_create", create).await;
    let read = ws.ok("doc_inspect", inspect.clone()).await;
    let id = |read: &Value, text: &str| {
        let found = read["content"]["paragraphs"].as_array().unwrap().iter().find(|paragraph| paragraph["text"] == text).cloned();
        found.unwrap_or_else(|| panic!("{text}: {read}"))["id"].as_str().unwrap().to_owned()
    };
    let named: BTreeSet<&str> = read["content"]["fields"].as_array().unwrap().iter().map(|field| field["name"].as_str().unwrap()).collect();
    let filled: BTreeSet<&str> = written["steps"][0]["params"]["values"].as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(named, filled, "{read}");
    let run = written.to_string().replace("para:438EC925", &id(&read, "Sample sender")).replace("para:488EBA44", &id(&read, "Sample copies"));
    let ran = ws.ok("doc_run", serde_json::from_str(&run).unwrap()).await;
    assert_eq!(ran["completed"].as_array().map(Vec::len), written["steps"].as_array().map(Vec::len), "every step ran: {ran}");

    let read = ws.ok("doc_inspect", inspect).await;
    let content = &read["content"];
    let texts: Vec<&str> = content["paragraphs"].as_array().unwrap().iter().filter_map(|paragraph| paragraph["text"].as_str()).collect();
    assert!(!read.to_string().contains("Sample") && !read.to_string().contains("Most urgent"), "{read}");
    assert_eq!(texts.first(), Some(&"Notice of a drill"), "{read}");
    assert!(texts.contains(&"First paragraph.") && texts.contains(&"Second paragraph."), "{read}");
    let format = |text: &str| {
        let paragraph = content["paragraphs"].as_array().unwrap().iter().find(|paragraph| paragraph["text"] == text).unwrap();
        content["formats"][paragraph["format"].as_str().unwrap()].clone()
    };
    assert_eq!(format("Notice of a drill")["text"]["fontSize"], json!(22.0), "{read}");
    assert_eq!(format("Office of Records, 25 December 2026")["paragraph"]["align"], "right", "{read}");
    ws.close().await;
}

// Written forms: drawing objects.

/// The members at the first level of a type's line, or of the first object a description writes
/// (`the outline: {color?, width? (pt)} or {none: true}`).
fn line_members(line: &str) -> BTreeSet<String> {
    let mut depth = 0usize;
    let mut found = BTreeSet::new();
    let mut word: Option<String> = None;
    for c in line.chars() {
        match c {
            '{' | '[' | '(' => {
                if depth == 1 && c == '(' {
                    found.extend(word.take().filter(|name| !name.is_empty()));
                }
                depth += 1;
                word = (depth == 1 && c == '{').then(String::new);
            }
            '}' | ']' | ')' => {
                if depth == 1 {
                    found.extend(word.take().filter(|name| !name.is_empty()));
                }
                depth = depth.saturating_sub(1);
                word = None;
            }
            ',' if depth == 1 => {
                found.extend(word.take().filter(|name| !name.is_empty()));
                word = Some(String::new());
            }
            ' ' | '"' if word.as_ref().is_some_and(String::is_empty) => {}
            ':' | '?' if depth == 1 => found.extend(word.take().filter(|name| !name.is_empty())),
            c if c.is_ascii_alphanumeric() => {
                if let Some(name) = word.as_mut() {
                    name.push(c);
                }
            }
            _ => {}
        }
    }
    found
}

fn color() -> Value {
    json!({ "rgb": "#1E3A8A" })
}

/// A value for each member of a drawing object's types, to show it is taken.
fn drawing_sample(ty: &str, member: &str) -> Value {
    let shadow = json!({ "angle": 90, "blur": 6, "color": color(), "distance": 3 });
    match (ty, member) {
        ("frame", "x" | "y" | "width" | "height") => json!(60),
        ("frame", "rotation") => json!(15),
        ("frame", "flipH" | "flipV") => json!(true),
        ("stroke" | "fill", "color") | ("run", "color") => color(),
        ("stroke", "width") => json!(2),
        ("stroke", "dash") => json!("dash"),
        ("stroke", "cap") => json!("round"),
        ("stroke", "join") => json!("bevel"),
        ("stroke", "head") => json!({ "kind": "triangle" }),
        ("stroke", "tail") => json!({ "kind": "arrow", "width": "large" }),
        ("stroke" | "fill", "none") | ("fill", "background") => json!(true),
        ("fill", "gradient") => {
            json!({ "stops": [{ "position": 0, "color": color() }, { "position": 1, "color": { "theme": "accent1" } }], "angle": 45 })
        }
        ("fill", "pattern") => json!({ "preset": "cross", "fg": color(), "bg": { "rgb": "#FFFFFF" } }),
        ("effects", "shadow" | "innerShadow") => shadow,
        ("effects", "glow") => json!({ "color": color(), "size": 4 }),
        ("effects", "reflection") => json!({ "blur": 2, "distance": 2, "endPosition": 0.5 }),
        ("effects", "softEdge") => json!(2),
        ("effects", "bevel" | "raw3d") => json!("x"),
        ("text", "paragraphs") => json!([{ "runs": [{ "text": "b" }] }]),
        ("text", "verticalAlign") => json!("center"),
        ("text", "insets") => json!({ "left": 6, "top": 3, "right": 6, "bottom": 3 }),
        ("text", "wrap") => json!(false),
        ("text", "autofit") => json!({ "kind": "resize" }),
        ("text", "warp") => json!({ "preset": "textArchUp" }),
        ("text", "textDirection") => json!("vertical"),
        ("text", "columns") => json!(2),
        ("text", "columnSpacing") => json!(6),
        ("paragraph", "align") => json!("center"),
        ("paragraph", "alignLast") => json!("center"),
        ("paragraph", "justifyBy") => json!("character"),
        ("paragraph", "indentLeft" | "indentRight") | ("run", "spacing") => json!(6),
        ("paragraph", "indentFirstLine") => json!(-6),
        ("paragraph", "lineSpacing") => json!(1.2),
        ("paragraph", "spaceBefore" | "spaceAfter") => json!({ "points": 6 }),
        ("paragraph", "bullet") => json!({ "kind": "character", "character": "\u{2022}" }),
        ("paragraph", "bulletColor") => color(),
        ("paragraph", "bulletSize") => json!(0.8),
        ("paragraph", "level") => json!(1),
        ("paragraph", "rightToLeft") | ("run", "bold" | "italic") => json!(true),
        ("run", "fontFamily") => json!("Inter"),
        ("run", "fontFamilyEastAsian") => json!("Noto Sans SC"),
        ("run", "fontFamilyComplexScript") => json!("Noto Naskh Arabic"),
        ("run", "themeFont" | "themeFontEastAsian" | "themeFontComplexScript") => json!("minor"),
        ("run", "fontSize") => json!(20),
        ("run", "underline" | "strikethrough") => json!("single"),
        ("run", "baseline") => json!(0.3),
        ("run", "highlight") => json!({ "rgb": "#FFFF00" }),
        ("run", "caps") => json!("small"),
        ("run", "stroke") => json!({ "color": color(), "width": 0.5 }),
        ("run", "effects") => json!({ "glow": { "color": color(), "size": 4 } }),
        ("run", "link") => json!({ "kind": "url", "url": "https://example.com" }),
        other => panic!("no sample for {other:?}: a member newly listed needs one"),
    }
}

/// What the shared types' lines state (`office.TextBody`, `office.Paragraph`, `office.Run`,
/// `office.Effects` are kition-sdk's, one line for every kit) and a document does not take: each is
/// refused with the reason, never dropped. The list only shrinks.
const NOT_IN_A_DOCUMENT: &[(&str, &str)] = &[
    ("text", "textDirection"),
    ("text", "columns"),
    ("text", "columnSpacing"),
    ("run", "stroke"),
    ("run", "effects"),
    ("effects", "bevel"),
    ("effects", "innerShadow"),
    ("effects", "raw3d"),
];

/// A drawing object's frame, geometry, fill, stroke, effects and text: what `doc_commands` lists is
/// taken member by member or refused with the reason ([`NOT_IN_A_DOCUMENT`]), and a member it does
/// not list is refused (a stroke's `cap`, a geometry's stray member and a paragraph's indents were
/// dropped without a word before).
#[tokio::test(flavor = "multi_thread")]
async fn a_drawing_objects_types_take_the_members_they_list_and_no_other() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let caret = json!([{ "para": paragraph, "start": 0, "end": 0 }]);
    let made = ws
        .step(
            "drawing.insert",
            json!({ "kind": "textBox", "frame": { "x": 40, "y": 40, "width": 300, "height": 120 }, "text": { "paragraphs": [{ "runs": [{ "text": "a" }] }] } }),
            &caret,
        )
        .await["id"]
        .clone();
    let ids = json!([made]);
    // Each type: the command that writes it, and how a value of it is written there.
    let written = |ty: &str, value: Value| -> (&'static str, Value) {
        match ty {
            "frame" => ("drawing.transform", json!({ "ids": ids, "frame": value })),
            "fill" | "stroke" | "effects" | "geometry" => {
                ("drawing.format", Value::Object(Map::from_iter([("ids".to_owned(), ids.clone()), (ty.to_owned(), value)])))
            }
            "text" => ("drawing.text", json!({ "ids": ids, "text": value })),
            "paragraph" => {
                let mut paragraph = value;
                if paragraph.get("runs").is_none() {
                    paragraph["runs"] = json!([{ "text": "c" }]);
                }
                // A list's level, colour and size go with its bullet.
                if ["level", "bulletColor", "bulletSize"].iter().any(|member| paragraph.get(member).is_some()) {
                    paragraph["bullet"] = json!({ "kind": "numbered", "scheme": "arabicPeriod" });
                }
                ("drawing.text", json!({ "ids": ids, "text": { "paragraphs": [paragraph] } }))
            }
            _ => {
                let mut run = value;
                if run.get("text").is_none() {
                    run["text"] = json!("d");
                }
                ("drawing.text", json!({ "ids": ids, "text": { "paragraphs": [{ "runs": [run] }] } }))
            }
        }
    };
    let read = |object: &Value, ty: &str| match ty {
        "paragraph" => object["text"]["paragraphs"][0].clone(),
        "run" => object["text"]["paragraphs"][0]["runs"][0].clone(),
        _ => object[ty].clone(),
    };
    // What doc_commands lists: the types' lines, and the forms the parameters' descriptions write.
    let (insert, insert_types) = ws.listed("drawing.insert").await;
    let (format, format_types) = ws.listed("drawing.format").await;
    let (_, text_types) = ws.listed("drawing.text").await;
    let line = |types: &Value, ty: &str| line_members(types[ty]["is"].as_str().unwrap_or_else(|| panic!("{ty} is stated: {types}")));
    let form = |params: &Value, name: &str| -> BTreeSet<String> {
        let said = params[name]["description"].as_str().unwrap_or_else(|| panic!("{name} is described: {params}"));
        forms(said)
    };
    assert_eq!(form(&insert, "stroke"), form(&format, "stroke"), "one stroke");
    assert_eq!(form(&insert, "fill"), form(&format, "fill"), "one fill");
    let listed = [
        ("frame", line(&insert_types, "office.Frame")),
        ("fill", form(&format, "fill")),
        ("stroke", form(&format, "stroke")),
        ("effects", line(&format_types, "office.Effects")),
        ("text", line(&text_types, "office.TextBody")),
        ("paragraph", line(&text_types, "office.Paragraph")),
        ("run", line(&text_types, "office.Run")),
    ];
    assert_eq!(listed[1].1, names(&["background", "color", "gradient", "none", "pattern"]), "a fill's forms");
    assert_eq!(listed[2].1, names(&["cap", "color", "dash", "head", "join", "none", "tail", "width"]), "a stroke's members");
    for (ty, members) in &listed {
        assert!(members.len() >= 4, "{ty}: {members:?}");
        for member in members.iter().filter(|member| !matches!((*ty, member.as_str()), ("paragraph", "runs") | ("run", "text"))) {
            let value = drawing_sample(ty, member);
            let (command, params) = written(ty, one(member, value.clone()));
            if NOT_IN_A_DOCUMENT.contains(&(*ty, member.as_str())) {
                let refused = ws.refused(command, params, &Value::Null).await;
                assert!(
                    refused.contains(member.as_str()) || refused.contains("text box's") || refused.contains("list commands"),
                    "{ty}.{member}: {refused}"
                );
                continue;
            }
            ws.step(command, params, &Value::Null).await;
            let object = ws.step("drawing.describe", json!({ "ids": ids }), &Value::Null).await["objects"][0].clone();
            let back = read(&object, ty);
            assert!(holds(&back[member.as_str()], &value), "{ty}.{member} reads as written ({value}): {back}");
        }
    }
    // A line made with all four of the members that shape it and its ends, together.
    let stroke = json!({ "color": color(), "width": 2, "cap": drawing_sample("stroke", "cap"), "join": drawing_sample("stroke", "join"),
        "head": drawing_sample("stroke", "head"), "tail": drawing_sample("stroke", "tail") });
    let line = json!({ "geometry": { "preset": "line" }, "frame": { "x": 40, "y": 200, "width": 200, "height": 20 }, "stroke": stroke });
    let line = ws.step("drawing.insert", line, &caret).await["id"].clone();
    let object = ws.step("drawing.describe", json!({ "ids": [line] }), &Value::Null).await["objects"][0].clone();
    assert!(holds(&object["stroke"], &stroke), "a line reads as it was made ({stroke}): {object}");

    let before = ws.bytes();
    // A list's level, colour and size without the bullet they go with.
    for member in ["level", "bulletColor", "bulletSize"] {
        let mut paragraph = one(member, drawing_sample("paragraph", member));
        paragraph["runs"] = json!([{ "text": "c" }]);
        let refused = ws.refused("drawing.text", json!({ "ids": ids, "text": { "paragraphs": [paragraph] } }), &Value::Null).await;
        assert!(refused.contains(&format!("`{member}` is a list's")), "a lone {member}: {refused}");
    }
    for ty in ["frame", "fill", "stroke", "effects", "geometry", "text", "paragraph", "run"] {
        let mut value = if ty == "geometry" { json!({ "preset": "rect" }) } else { json!({}) };
        value["zzz"] = json!(1);
        let (command, params) = written(ty, value);
        let refused = ws.refused(command, params, &Value::Null).await;
        assert!(refused.contains("zzz") || refused.contains("a fill is {color}") || refused.contains("`text` is the text object"), "{ty}: {refused}");
    }
    // What a stored stroke holds besides and the command does not write.
    for (member, value) in
        [("compound", json!("double")), ("miterLimit", json!(8)), ("penAlign", json!("inside")), ("fill", json!({ "color": color() }))]
    {
        for command in ["drawing.format", "drawing.insert"] {
            let mut params = json!({ "stroke": one(member, value.clone()) });
            if command == "drawing.format" {
                params["ids"] = ids.clone();
            } else {
                params["geometry"] = json!({ "preset": "rect" });
            }
            let refused = ws.refused(command, params, if command == "drawing.insert" { &caret } else { &Value::Null }).await;
            assert!(refused.contains(member), "{command} stroke.{member}: {refused}");
        }
    }
    assert_eq!(ws.bytes(), before, "a refused member changes nothing");
    ws.close().await;
}

/// The members of every object a parameter's description writes at its first level
/// (`{color?, width? (pt)} or {none: true}`: `color`, `width`, `none`).
fn forms(said: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let (mut depth, mut from) = (0usize, 0usize);
    for (at, c) in said.char_indices() {
        match c {
            '{' => {
                if depth == 0 {
                    from = at;
                }
                depth += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    found.extend(line_members(&said[from..=at]));
                }
            }
            _ => {}
        }
    }
    found
}

// Written forms: a colour.

/// A colour (`kdm.Color`) is written in the two forms the manifest gives agents, each member the
/// type's line lists is taken, and any other form is refused naming the one to write.
#[tokio::test(flavor = "multi_thread")]
async fn a_colour_takes_the_members_it_lists_and_no_other() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let word = json!([{ "para": paragraph, "start": 0, "end": 5 }]);
    let (_, types) = ws.listed("drawing.insert").await;
    let line = types["kdm.Color"]["is"].as_str().unwrap_or_else(|| panic!("kdm.Color is stated: {types}"));
    assert_eq!(forms(line), names(&["alpha", "mods", "rgb", "theme"]), "{line}");
    let made =
        ws.step("drawing.insert", json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "width": 100, "height": 50 } }), &word).await;
    let ids = json!([made["id"]]);
    for color in [
        json!({ "rgb": "#1E3A8A" }),
        json!({ "theme": "accent2" }),
        json!({ "rgb": "#1E3A8A", "alpha": 0.5 }),
        json!({ "theme": "accent1", "mods": [{ "kind": "luminanceMultiply", "amount": 0.75 }] }),
    ] {
        ws.step("drawing.format", json!({ "ids": ids, "fill": { "color": color } }), &Value::Null).await;
        let read = ws.step("drawing.describe", json!({ "ids": ids }), &Value::Null).await["objects"][0]["fill"]["color"].clone();
        assert!(holds(&read, &color), "a fill's colour reads as written ({color}): {read}");
    }
    let before = ws.bytes();
    for color in [json!("#1E3A8A"), json!({ "hex": "#1E3A8A" }), json!({ "auto": true }), json!([30, 58, 138])] {
        let refused = ws.refused("format.set", json!({ "props": { "color": color } }), &word).await;
        assert!(refused.contains("rgb") || (color.is_array() && refused.contains("`props.color`")), "{color}: {refused}");
        let refused = ws.refused("drawing.format", json!({ "ids": ids, "fill": { "color": color } }), &Value::Null).await;
        assert!(refused.contains("rgb"), "{color}: {refused}");
    }
    assert_eq!(ws.bytes(), before, "a refused colour changes nothing");
    ws.close().await;
}

// Written forms: text, paragraph, section and table properties.

/// The members the model stores in `definition`.
fn stored(definition: &str) -> BTreeSet<String> {
    let model: Value = serde_json::from_str(MODEL).unwrap();
    model["definitions"][definition]["members"].as_object().unwrap_or_else(|| panic!("{definition}")).keys().cloned().collect()
}

/// The stored members beside the properties that no agent writes: what a file or a tracked change
/// keeps there (a file's own spelling of a value, the marks of a content control, revisions, the
/// ids of paragraphs and rows).
const KEPT: &[&str] = &[
    "strikethroughKept",
    "highlightKept",
    "capsKept",
    "colorKept",
    "shadingKept",
    "insertedBy",
    "deletedBy",
    "formatChange",
    "numberingChange",
    "control",
    "sdt",
    "textEffects",
    "paragraphId",
];

fn border() -> Value {
    json!({ "style": "single", "width": 1, "color": { "rgb": "#1E3A8A" }, "space": 1 })
}

fn character_sample(member: &str) -> Value {
    match member {
        "style" => json!("Strong"),
        "fontFamily" => json!("Georgia"),
        "fontFamilyEastAsian" => json!("SimSun"),
        "fontFamilyComplexScript" => json!("Arial"),
        "fontSize" => json!(14),
        "fontSizeComplexScript" => json!(12),
        "underline" | "strikethrough" => json!("single"),
        "underlineColor" | "color" | "shading" => color(),
        "highlight" => json!({ "rgb": "#FFFF00" }),
        "border" => border(),
        "baseline" => json!(0.3),
        "caps" => json!("small"),
        "spacing" => json!(1),
        "scale" => json!(1.5),
        "fitText" => json!({ "width": 50, "id": 1 }),
        "eastAsianLayout" => json!({ "combine": true }),
        "position" => json!(3),
        "kerningFrom" => json!(10),
        "language" => json!("en-GB"),
        "languageComplexScript" => json!("ar-SA"),
        "languageEastAsian" => json!("zh-CN"),
        "proofing" => json!(false),
        "fontHint" => json!("eastAsian"),
        "themeFont" | "themeFontEastAsian" | "themeFontComplexScript" => json!("minor"),
        "link" => json!({ "kind": "url", "url": "https://example.com" }),
        "bold"
        | "italic"
        | "hidden"
        | "hollow"
        | "shadow"
        | "emboss"
        | "engrave"
        | "rightToLeft"
        | "complexScript"
        | "boldComplexScript"
        | "italicComplexScript" => json!(true),
        other => panic!("no sample for the character property {other}"),
    }
}

fn paragraph_sample(member: &str) -> Value {
    match member {
        "style" => json!("Heading1"),
        "align" | "textAlignment" => json!("center"),
        "alignLast" => json!("left"),
        "justifyBy" => json!("character"),
        "indentLeft" | "indentRight" => json!(10),
        "indentFirstLine" => json!(-5),
        "spaceBefore" | "spaceAfter" => json!(6),
        "spaceBeforeLines" | "spaceAfterLines" => json!(1),
        "lineSpacing" => json!(1.5),
        "outlineLevel" | "dropCap" => json!(2),
        "dropCapSpace" | "dropCapSpaceBefore" => json!(3),
        "dropCapHeight" => json!(40),
        "dropCapIndent" => json!(12),
        "numbering" => json!({ "list": 0, "level": 0 }),
        "tabs" => json!([{ "position": 72, "align": "right", "leader": "dot" }]),
        "shading" => color(),
        "borders" => json!({ "top": border() }),
        "widowControl"
        | "hyphenate"
        | "lineNumbers"
        | "eastAsianLineBreak"
        | "hangingPunctuation"
        | "spaceEastAsianLatin"
        | "spaceEastAsianDigits"
        | "rightIndentToGrid"
        | "snapToGrid" => json!(false),
        "spaceBeforeAuto"
        | "spaceAfterAuto"
        | "contextualSpacing"
        | "keepWithNext"
        | "keepLinesTogether"
        | "pageBreakBefore"
        | "rightToLeft"
        | "latinLineBreak"
        | "compressLineStartPunctuation"
        | "dropCapInMargin" => json!(true),
        other => panic!("no sample for the paragraph property {other}"),
    }
}

fn section_sample(member: &str) -> Value {
    match member {
        "start" => json!("continuous"),
        "pageSize" => json!({ "width": 500, "height": 700 }),
        "orientation" => json!("landscape"),
        "margins" => json!({ "left": 50, "top": 50, "right": 50, "bottom": 50 }),
        "headerDistance" | "footerDistance" => json!(20),
        "gutter" => json!(5),
        "columns" => json!({ "count": 2 }),
        "headers" | "footers" => json!({}),
        "differentFirstPage" | "rightToLeft" => json!(true),
        "pageNumberStart" => json!(3),
        "pageNumberFormat" => json!("lowerRoman"),
        "lineNumbers" => json!({ "countBy": 5 }),
        "footnoteNumbering" | "endnoteNumbering" => json!({ "start": 3, "restart": "section" }),
        "verticalAlign" => json!("center"),
        "pageBorders" => json!({ "top": border() }),
        "pageBordersRelativeTo" => json!("text"),
        "textDirection" => json!("down"),
        "grid" => json!({}),
        other => panic!("no sample for the section's {other}"),
    }
}

/// The character properties (`format.set`), the paragraph's (`paragraph.set`) and the section's
/// (`page.pageSetup`): every member the model stores under that name is taken alone and read back by
/// the same name (`format.state`, `paragraph.dialog`, `page.section`), except those a file or a
/// tracked change keeps ([`KEPT`]); a member the type does not have is refused by name.
#[tokio::test(flavor = "multi_thread")]
async fn text_paragraph_and_section_properties_take_the_members_they_store_and_no_other() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let on = json!([paragraph]);
    type Sample = fn(&str) -> Value;
    let types: [(&str, &str, &str, &str, Sample); 3] = [
        ("CharProps", "format.set", "props", "format.state", character_sample),
        ("ParaProps", "paragraph.set", "props", "paragraph.dialog", paragraph_sample),
        ("SectionProps", "page.pageSetup", "section", "page.section", section_sample),
    ];
    for (definition, command, parameter, reads, sample) in types {
        for member in stored(definition).iter().filter(|member| !KEPT.contains(&member.as_str())) {
            let value = sample(member);
            let mut written = one(member, value.clone());
            // A theme font is held beside the font it stands for (docs/format.md), so it is written with it.
            if let Some(script) = member.strip_prefix("themeFont") {
                written[format!("fontFamily{script}")] = json!("Inter");
            }
            let steps = json!([step(command, json!({ parameter: written }), &on), step(reads, json!({}), &on)]);
            let ran = ws.ok("doc_run", json!({ "path": FILE, "steps": steps })).await;
            let read = &ran["completed"][1]["result"];
            let read = if definition == "SectionProps" { read } else { &read["props"] };
            assert!(holds(&read[member.as_str()], &value), "{command} {member} reads as written ({value}): {read}");
        }
        let before = ws.bytes();
        let refused = ws.refused(command, json!({ parameter: { "zzz": 1 } }), &on).await;
        assert!(refused.contains("zzz"), "{command}: {refused}");
        assert_eq!(ws.bytes(), before, "{command}: a refused member changes nothing");
    }
    ws.close().await;
}

/// The members `doc_commands` lists with their types for `paragraph.set` and `format.set`: every
/// value of a listed choice, and each listed form, is taken and read back as written.
#[tokio::test(flavor = "multi_thread")]
async fn the_members_listed_with_types_are_taken_in_every_form_they_list() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let on = json!([paragraph]);
    for (command, reads) in [("paragraph.set", "paragraph.dialog"), ("format.set", "format.state")] {
        let (params, _) = ws.listed(command).await;
        let members = params["props"]["properties"].as_object().unwrap_or_else(|| panic!("{command} lists its members: {params}")).clone();
        assert!(members.len() > 10, "{command}: {members:?}");
        for (member, schema) in &members {
            let of = |ty: &Value| match ty.as_str() {
                _ if command == "format.set" && !matches!(member.as_str(), "color" | "highlight") => character_sample(member),
                Some("boolean") => json!(true),
                Some("string") if member == "style" => json!("Heading1"),
                Some("number") => json!(2),
                _ if member == "highlight" => json!({ "rgb": "#FFFF00" }),
                _ => json!({ "rgb": "#1F6F54" }),
            };
            let values = match (&schema["enum"], &schema["oneOf"]) {
                (Value::Array(choices), _) => choices.clone(),
                (_, Value::Array(forms)) => forms
                    .iter()
                    .flat_map(|form| match (&form["enum"], form["properties"].as_object()) {
                        (Value::Array(choices), _) => choices.clone(),
                        (_, Some(inner)) if inner.contains_key("rgb") => vec![json!({ "rgb": "#1F6F54" })],
                        (_, Some(inner)) => inner.keys().map(|key| one(key, json!(28))).collect(),
                        _ => vec![of(&form["type"])],
                    })
                    .collect(),
                _ => vec![of(&schema["type"])],
            };
            for value in values {
                let steps = json!([step(command, json!({ "props": one(member, value.clone()) }), &on), step(reads, json!({}), &on)]);
                let ran = ws.ok("doc_run", json!({ "path": FILE, "steps": steps })).await;
                let read = &ran["completed"][1]["result"]["props"];
                assert!(holds(&read[member.as_str()], &value), "{command} {member} reads as written ({value}): {read}");
            }
        }
    }
    ws.close().await;
}

/// A table, its row and its cell (`table.properties`): each member its description lists is taken
/// alone and read back in the answer; a member none of them has is refused by name.
#[tokio::test(flavor = "multi_thread")]
async fn a_tables_properties_take_the_members_they_list_and_no_other() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let caret = json!([{ "para": paragraph, "start": 16, "end": 16 }]);
    let made = ws.step("table.insert", json!({ "cells": [["a", "b"], ["c", "d"]], "style": "TableGrid" }), &caret).await;
    let cell = json!([made["cells"][0][0]["id"]]);
    let (listed, _) = ws.listed("table.properties").await;
    let named = listed.as_object().unwrap().keys().cloned().collect::<BTreeSet<_>>();
    assert_eq!(named, names(&["align", "cell", "cellInsets", "columnWidth", "indent", "row", "width"]), "{listed}");
    for (member, value) in [
        ("align", json!("center")),
        ("width", json!(300)),
        ("width", json!({ "share": 0.5 })),
        ("indent", json!(12)),
        ("cellInsets", json!({ "left": 4, "top": 3, "right": 4, "bottom": 3 })),
        ("columnWidth", json!(120)),
        ("row", json!({ "height": { "points": 30 } })),
        ("row", json!({ "height": { "atLeast": 24 } })),
        ("row", json!({ "repeatHeader": true })),
        ("row", json!({ "allowSplit": false })),
        ("cell", json!({ "width": 100 })),
        ("cell", json!({ "verticalAlign": "center" })),
        ("cell", json!({ "wrap": false })),
    ] {
        if let Some((inner, _)) = value.as_object().filter(|_| matches!(member, "row" | "cell")).and_then(|inner| inner.iter().next()) {
            let said = listed[member]["description"].as_str().unwrap_or_default();
            assert!(said.contains(inner.as_str()), "{member}.{inner} is listed: {said}");
        }
        ws.step("table.properties", one(member, value.clone()), &cell).await;
        let read = ws.step("table.properties", json!({}), &cell).await;
        assert!(holds(&read[member], &value), "table.properties {member} reads as written ({value}): {read}");
    }
    let before = ws.bytes();
    for params in [json!({ "zzz": 1 }), json!({ "row": { "zzz": 1 } }), json!({ "cell": { "zzz": 1 } }), json!({ "cellInsets": { "zzz": 1 } })] {
        let refused = ws.refused("table.properties", params.clone(), &cell).await;
        assert!(refused.contains("zzz"), "{params}: {refused}");
    }
    assert_eq!(ws.bytes(), before, "a refused member changes nothing");
    ws.close().await;
}

// What a command's own words say is what an agent can do with it.

/// The row `doc_commands` lists for `command`, in full, or `None` when an agent is not offered it.
async fn row(ws: &Workspace, command: &str) -> (Option<Value>, Value) {
    let answer = ws.ok("doc_commands", json!({ "path": FILE, "query": command })).await;
    let row = answer["commands"].as_array().into_iter().flatten().find(|listed| listed["id"] == command).cloned();
    (row, answer)
}

/// An effect of a shape is set one way, `drawing.format {"ids", "effects"}`: `shape.effects` takes
/// the editor's selection, no `ids`, so it is not listed to an agent, and asking for it or running it
/// names the other.
#[tokio::test(flavor = "multi_thread")]
async fn a_shapes_effects_are_set_by_id_and_the_selections_command_points_there() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let caret = json!([{ "para": paragraph, "start": 0, "end": 0 }]);
    let shape = json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "x": 40, "y": 200, "width": 90, "height": 40 } });
    let id = ws.step("drawing.insert", shape, &caret).await["id"].clone();
    let (listed, answer) = row(&ws, "shape.effects").await;
    assert!(listed.is_none(), "not an agent's: {answer}");
    assert!(answer["editorOnly"].to_string().contains("drawing.format"), "asked for, it names the one to use: {answer}");
    let refused = ws.refused("shape.effects", json!({ "glow": 4 }), &json!([paragraph])).await;
    assert!(refused.contains("drawing.format {\"ids\", \"effects\"}"), "{refused}");
    let effects = json!({
        "shadow": { "color": { "rgb": "#000000", "alpha": 0.5 }, "blur": 5, "distance": 4, "angle": 90 },
        "glow": { "color": { "rgb": "#FFC000" }, "size": 6 },
        "softEdge": 2,
    });
    ws.step("drawing.format", json!({ "ids": [id], "effects": effects }), &Value::Null).await;
    let read = ws.step("drawing.describe", json!({ "ids": [id] }), &Value::Null).await["objects"][0]["effects"].clone();
    assert!(holds(&read, &effects), "{read}");
    ws.close().await;
}

/// The parameters an agent is listed are the ones it can give: ink names its page by the page's id
/// alone (`placement.page`), and a paste takes no text of the agent's own, which `text.insert` types.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_is_listed_no_parameter_it_is_refused() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    for (command, rest) in [
        ("drawing.ink", json!({ "strokes": [{ "tool": "pen", "color": { "rgb": "#000000" }, "width": 2, "points": [[100, 100], [150, 120]] }] })),
        ("drawing.erase", json!({ "path": [[90, 90], [160, 130]] })),
    ] {
        let (params, _) = ws.listed(command).await;
        assert!(params.get("page").is_none() && params.get("placement").is_some(), "{command}: {params}");
        let mut with_index = rest.clone();
        with_index["page"] = json!(0);
        let refused = ws.refused(command, with_index, &Value::Null).await;
        assert!(refused.contains("\"placement\": {\"page\": \"page:1\"}"), "{command}: {refused}");
        let mut named = rest;
        named["placement"] = json!({ "page": "page:1" });
        ws.step(command, named, &Value::Null).await;
    }
    let (paste, _) = row(&ws, "edit.paste").await;
    let paste = paste.unwrap();
    assert!(paste["params"]["properties"].get("text").is_none(), "{paste}");
    let said = paste["description"].as_str().unwrap();
    assert!(said.contains("text.insert") && !said.contains("given text"), "{said}");
    let refused = ws.refused("edit.paste", json!({ "text": "mine" }), &json!([{ "para": paragraph, "start": 0, "end": 0 }])).await;
    assert!(refused.contains("text.insert"), "{refused}");
    ws.close().await;
}

/// The commands that are an agent's for some objects only say which, and what the others take: a
/// picture's alternative text and a shape's turn are written as the descriptions say.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_for_some_objects_says_which_and_what_the_others_take() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let caret = json!([{ "para": paragraph, "start": 0, "end": 0 }]);
    let mut picture = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 30, 30, 255])).write_to(&mut picture, image::ImageFormat::Png).unwrap();
    std::fs::write(ws.root.join("dot.png"), picture.into_inner()).unwrap();
    let insert = json!({ "kind": "picture", "picture": { "path": "dot.png", "description": "A dot" }, "frame": { "width": 40, "height": 40 } });
    let picture = ws.step("drawing.insert", insert, &caret).await["id"].clone();
    let chart = json!({ "kind": "chart", "chart": { "kind": "column", "categories": ["A", "B"], "series": [{ "name": "S", "values": [1, 2] }] } });
    let chart = ws.step("drawing.insert", chart, &caret).await["id"].clone();
    let mut shapes = Vec::new();
    for x in [40, 200] {
        let shape = json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "x": x, "y": 300, "width": 90, "height": 40 } });
        shapes.push(ws.step("drawing.insert", shape, &caret).await["id"].clone());
    }
    let describe = async |id: &Value| ws.step("drawing.describe", json!({ "ids": [id] }), &Value::Null).await["objects"][0].clone();

    let (listed, _) = row(&ws, "image.altText").await;
    let said = listed.unwrap()["description"].as_str().unwrap().to_owned();
    assert!(
        said.contains("chart") && said.contains("smart graphic") && said.contains("drawing.format {\"ids\", \"picture\": {\"description\"}}"),
        "{said}"
    );
    ws.step("image.altText", json!({ "ids": [chart], "text": "Two columns" }), &Value::Null).await;
    ws.refused("image.altText", json!({ "ids": [picture], "text": "No" }), &Value::Null).await;
    ws.step("drawing.format", json!({ "ids": [picture], "picture": { "description": "A red dot" } }), &Value::Null).await;
    assert_eq!(describe(&picture).await["picture"]["description"], "A red dot");

    for (command, turned) in [("arrange.rotate", json!({ "direction": "right" })), ("arrange.rotation", json!({ "rotation": 30 }))] {
        let (listed, _) = row(&ws, command).await;
        let said = listed.unwrap()["description"].as_str().unwrap().to_owned();
        assert!(said.contains("picture") && said.contains("drawing.transform") && !said.contains("selected object"), "{command}: {said}");
        let mut on = turned.clone();
        on["ids"] = json!([picture]);
        ws.step(command, on, &Value::Null).await;
        let mut on = turned;
        on["ids"] = json!([shapes[0]]);
        let refused = ws.refused(command, on, &Value::Null).await;
        assert!(refused.contains("drawing.transform"), "{command}: {refused}");
    }
    ws.step("drawing.transform", json!({ "ids": [shapes[0]], "rotateBy": 90 }), &Value::Null).await;
    assert_eq!(describe(&shapes[0]).await["frame"]["rotation"], 90.0);

    // A connector's ends are named as its description writes an id.
    let (params, _) = ws.listed("drawing.connect").await;
    for end in ["from", "to"] {
        let said = params[end]["description"].as_str().unwrap();
        assert!(said.contains("(\"shape:"), "{end}: {said}");
    }
    ws.step("drawing.connect", json!({ "from": shapes[0], "to": shapes[1] }), &Value::Null).await;
    let group = ws.step("drawing.group", json!({ "ids": shapes }), &Value::Null).await["id"].clone();
    ws.step("drawing.transform", json!({ "ids": [group], "frame": { "rotation": 15 } }), &Value::Null).await;
    assert_eq!(describe(&group).await["frame"]["rotation"], 15.0);
    ws.close().await;
}

/// `equation.convert {"all": true}` takes every equation of the document, so the call names no place;
/// for one equation it still does.
#[tokio::test(flavor = "multi_thread")]
async fn converting_every_equation_needs_no_place() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    for linear in ["a/b", "x^2"] {
        ws.step("equation.insert", json!({ "linear": linear }), &json!([{ "para": paragraph, "start": 0, "end": 0 }])).await;
    }
    let refused = ws.refused("equation.convert", json!({ "to": "linear" }), &Value::Null).await;
    assert!(refused.contains("has not named where it acts"), "{refused}");
    assert_eq!(ws.step("equation.convert", json!({ "to": "linear", "all": true }), &Value::Null).await, json!({ "converted": 2 }));
    let (listed, _) = row(&ws, "equation.convert").await;
    assert!(listed.unwrap()["description"].as_str().unwrap().contains("every equation of the document, which needs no place"));
    ws.close().await;
}

/// `doc_create {"size"}` is the new document's page, in points; one out of range makes no file, and
/// the refusal says the range.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_document_is_made_the_size_asked_for() {
    let ws = Workspace::new();
    ws.ok("doc_create", json!({ "path": FILE, "size": { "width": 400, "height": 300 } })).await;
    let section = ws.step("page.section", json!({}), &Value::Null).await;
    let section = section.get("section").unwrap_or(&section);
    assert!(holds(section, &json!({ "pageSize": { "width": 400, "height": 300 }, "orientation": "landscape" })), "{section}");
    ws.ok("doc_create", json!({ "path": "Plain.docx" })).await;
    let plain = ws.ok("doc_run", json!({ "path": "Plain.docx", "steps": [{ "command": "page.section" }] })).await;
    assert!(plain["completed"][0]["result"].to_string().contains("792"), "{plain}");
    let Err(refused) = ws.call("doc_create", &json!({ "path": "Small.docx", "size": { "width": 40, "height": 300 } })).await else {
        panic!("a page 40 points wide was made")
    };
    assert!(refused.message.contains("72 to 1584"), "{}", refused.message);
    assert!(!ws.root.join("Small.docx").exists());
    ws.close().await;
}

/// A Quick Part is saved with the document: after the file is closed, a new process lists it, puts it
/// in and deletes it. Only saving and putting in act at a place.
#[tokio::test(flavor = "multi_thread")]
async fn saved_parts_are_the_documents_and_listing_them_needs_no_place() {
    let ws = Workspace::new();
    let paragraph = ws.document().await;
    let hello = json!([{ "para": paragraph, "start": 0, "end": 5 }]);
    assert_eq!(ws.step("quickPart.insert", json!({ "save": "greeting" }), &hello).await, json!({ "parts": ["greeting"] }));
    ws.kits.shutdown().await;

    let again = Workspace { kits: kits(&ws.root), root: ws.root.clone() };
    let before = again.bytes();
    assert_eq!(again.step("quickPart.insert", json!({}), &Value::Null).await, json!({ "parts": ["greeting"] }));
    assert_eq!(again.bytes(), before, "a list writes nothing");
    let refused = again.refused("quickPart.insert", json!({ "insert": "greeting" }), &Value::Null).await;
    assert!(refused.contains("has not named where it acts"), "{refused}");
    let end = json!([{ "para": paragraph, "start": 16, "end": 16 }]);
    again.step("quickPart.insert", json!({ "insert": "greeting" }), &end).await;
    let read = again.ok("doc_inspect", json!({ "path": FILE })).await;
    assert!(read["content"]["paragraphs"][0].to_string().contains("Hello wide worldHello"), "{read}");
    assert_eq!(again.step("quickPart.insert", json!({ "delete": "greeting" }), &Value::Null).await, json!({ "parts": [] }));
    let (listed, _) = row(&again, "quickPart.insert").await;
    let said = listed.unwrap()["description"].as_str().unwrap().to_owned();
    assert!(said.contains("kept in the document") && said.contains("no place"), "{said}");
    again.close().await;
}

/// An agent without the editor saves a part in a `.kdoc` too: the file carries it, and after the file
/// is closed a new process lists it and puts it in.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_saved_in_a_kdoc_is_there_when_it_is_opened_again() {
    let path = "Parts.kdoc";
    let ws = Workspace::new();
    ws.ok("doc_create", json!({ "path": path })).await;
    let read = ws.ok("doc_inspect", json!({ "path": path })).await;
    let paragraph = read["content"]["paragraphs"][0]["id"].clone();
    let place = |start: usize, end: usize| json!([{ "para": paragraph, "start": start, "end": end }]);
    ws.ok("doc_run", json!({ "path": path, "steps": [step("text.insert", json!({ "text": "Hello wide world" }), &place(0, 0))] })).await;
    let ran = ws.ok("doc_run", json!({ "path": path, "steps": [step("quickPart.insert", json!({ "save": "greeting" }), &place(0, 5))] })).await;
    assert_eq!(ran["completed"][0]["result"], json!({ "parts": ["greeting"] }), "{ran}");
    ws.kits.shutdown().await;

    let again = Workspace { kits: kits(&ws.root), root: ws.root.clone() };
    let ran = again.ok("doc_run", json!({ "path": path, "steps": [step("quickPart.insert", json!({}), &Value::Null)] })).await;
    assert_eq!(ran["completed"][0]["result"], json!({ "parts": ["greeting"] }), "{ran}");
    again.ok("doc_run", json!({ "path": path, "steps": [step("quickPart.insert", json!({ "insert": "greeting" }), &place(16, 16))] })).await;
    let read = again.ok("doc_inspect", json!({ "path": path })).await;
    assert!(read["content"]["paragraphs"][0].to_string().contains("Hello wide worldHello"), "{read}");
    again.close().await;
}
