//! The kit as the agent tools serve it (kition-kits), with a separate writer
//! that really opens and rewrites the file between the agent's observation and its write.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions, Guard};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

#[path = "concurrent_writes/holds.rs"]
mod holds;
#[path = "concurrent_writes/ids.rs"]
mod ids;
#[path = "concurrent_writes/independent.rs"]
mod independent;
#[path = "concurrent_writes/matrix.rs"]
mod matrix;
#[path = "concurrent_writes/merged.rs"]
mod merged;
#[path = "concurrent_writes/outside.rs"]
mod outside;
#[path = "concurrent_writes/read_set_back.rs"]
mod read_set_back;
#[path = "concurrent_writes/saved.rs"]
mod saved;
#[path = "concurrent_writes/sdk_adoption.rs"]
mod sdk_adoption;
#[path = "concurrent_writes/sdk_precision.rs"]
mod sdk_precision;
#[path = "concurrent_writes/split.rs"]
mod split;
#[path = "concurrent_writes/tables.rs"]
mod tables;
#[path = "concurrent_writes/typed_ids.rs"]
mod typed_ids;

const FILE: &str = "Outside.docx";
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// The body texts every fixture starts with.
pub const TEXTS: [&str; 5] = ["Alpha one two", "Beta three four", "Gamma five six", "Delta seven eight", "Epsilon nine ten"];

pub struct Fixture {
    pub kits: KitManager,
    pub root: PathBuf,
    pub options: CallOptions,
    /// The ids of the file's paragraphs when the agent last read it ([`Fixture::basis`]), by
    /// their place: what the agent names a paragraph by ([`Fixture::run`]).
    seen: std::sync::Mutex<Option<Places>>,
}

/// Each paragraph's id by its place (a body index, or a path of indexes into a table's cell),
/// and its length in characters (a body paragraph's).
type Places = Vec<(Vec<usize>, String, usize)>;

/// The paragraphs of `doc` by their place in the body, as its inspection lists them (a table's
/// cells by their first paragraph).
fn places(doc: &mut DocDocument) -> Places {
    let mut out = Vec::new();
    // A header's, footer's, note's or text box's paragraphs: `[PART, part number, index]`.
    let parts = doc.execute("file.inspect", json!({ "text": false })).unwrap()["parts"].clone();
    for part in parts.as_array().into_iter().flatten().filter_map(|part| part["id"].as_u64()) {
        for i in 0..50u64 {
            let Ok(answer) = doc.execute("file.paragraph", json!({ "path": [i], "story": { "part": part } })) else { break };
            let Some(id) = answer["paragraph"]["props"]["paragraphId"].as_u64() else { break };
            let len = answer["paragraph"]["text"].as_str().unwrap_or_default().chars().count();
            out.push((vec![PART, part as usize, i as usize], format!("para:{id:08X}"), len));
        }
    }
    for block in doc.inspect().unwrap()["blocks"].as_array().into_iter().flatten() {
        let index = block["index"].as_u64().unwrap() as usize;
        if let Some(id) = block["id"].as_str().filter(|_| block["kind"] == "paragraph") {
            out.push((vec![index], id.to_owned(), block["text"].as_str().unwrap_or_default().chars().count()));
        }
        for (r, row) in block["cells"].as_array().into_iter().flatten().enumerate() {
            for (c, cell) in row.as_array().into_iter().flatten().enumerate() {
                if let Some(id) = cell["id"].as_str() {
                    out.push((vec![index, r, c, 0], id.to_owned(), cell["text"].as_str().unwrap_or_default().chars().count()));
                }
            }
        }
    }
    out
}

/// The first index of a place in a part (header, footer, note, text box).
const PART: usize = usize::MAX;

/// `steps` (`[{command, params, …}]`) as an agent writes them (`kition_doc_kit::agent`): the
/// editor's commands the tests use as their kept forms, objects by their ids as strings, comments
/// by their tool ids ([`comment_ids`]), then each position by id ([`by_id`]).
pub fn agent_steps(steps: &mut Value, seen: &Places, comments: &[(String, String)], styles: &[(String, String)]) {
    let Some(list) = steps.as_array_mut() else { return };
    let mut out: Vec<Value> = Vec::new();
    for mut step in list.drain(..) {
        let command = step["command"].as_str().unwrap_or_default().to_owned();
        let params = step.get("params").cloned().unwrap_or(json!({}));
        let switch = |name: &str| json!({ "props": { name: params.get("value").cloned().unwrap_or(json!(true)) } });
        let kept = match command.as_str() {
            "format.bold" => Some(("format.set", switch("bold"))),
            "format.italic" => Some(("format.set", switch("italic"))),
            "format.hidden" => Some(("format.set", switch("hidden"))),
            "format.charStyle" => Some(("format.set", json!({ "props": { "style": params["style"] } }))),
            "format.highlight" => {
                let rgb = match params["color"].as_str().unwrap_or("yellow") {
                    "green" => "#00FF00",
                    "cyan" => "#00FFFF",
                    "red" => "#FF0000",
                    _ => "#FFFF00",
                };
                Some(("format.set", json!({ "props": { "highlight": { "rgb": rgb } } })))
            }
            "ink.stroke" => {
                let mut stroke = params.clone();
                // The editor's page counts from 0; `placement.page` is the page's id, from 1.
                let page = stroke.as_object_mut().and_then(|members| members.remove("page")).and_then(|page| page.as_u64()).unwrap_or(0);
                Some(("drawing.ink", json!({ "placement": { "page": format!("page:{}", page + 1) }, "strokes": [stroke] })))
            }
            "arrange.group" => Some(("drawing.group", json!({ "ids": params.get("ids").cloned().unwrap_or(json!([])) }))),
            "edit.pasteText" => Some(("text.insert", json!({ "text": params["text"] }))),
            "format.alignCenter" => Some(("paragraph.set", json!({ "props": { "align": "center" } }))),
            "format.alignRight" => Some(("paragraph.set", json!({ "props": { "align": "right" } }))),
            "format.alignLeft" => Some(("paragraph.set", json!({ "props": { "align": "left" } }))),
            "page.orientation" => Some((
                "page.pageSetup",
                json!({ "section": { "orientation": if params.get("value") == Some(&json!("landscape")) { "landscape" } else { "portrait" } } }),
            )),
            "format.underline" => {
                let on = params.get("value").and_then(Value::as_bool).unwrap_or(true);
                let word = if on { params.get("style").cloned().unwrap_or(json!("single")) } else { json!("none") };
                Some(("format.set", json!({ "props": { "underline": word } })))
            }
            "format.fontName" => Some(("format.set", json!({ "props": { "fontFamily": params["fontFamily"] } }))),
            "format.fontSize" => Some(("format.set", json!({ "props": { "fontSize": params["fontSize"] } }))),
            "format.color" => Some(("format.set", json!({ "props": { "color": params["color"] } }))),
            "paragraph.align" => Some(("paragraph.set", json!({ "props": { "align": params["value"] } }))),
            "paragraph.style" => Some(("paragraph.set", json!({ "props": { "style": params["style"] } }))),
            "page.margins" => {
                let mut margins = serde_json::Map::new();
                for side in ["top", "bottom", "left", "right"] {
                    if let Some(value) = params.get(side) {
                        margins.insert(side.into(), value.clone());
                    }
                }
                Some(("page.pageSetup", json!({ "section": { "margins": margins } })))
            }
            "caret.set" if params.get("pos").is_some() => Some(("select.range", json!({ "anchor": params["pos"], "focus": params["pos"] }))),
            "caret.set" => Some(("select.range", json!({ "anchor": params["start"], "focus": params["end"] }))),
            _ => None,
        };
        if let Some((kept, params)) = kept {
            step["command"] = json!(kept);
            step["params"] = params;
        }
        if command == "text.backspace"
            && let Some(last) = out.last_mut().filter(|last| last["command"] == "select.range" && last["params"]["anchor"] == last["params"]["focus"])
        {
            // Backspace at a caret: the character before it, or the paragraph mark before it.
            let at = last["params"]["anchor"].clone();
            let (block, off) = (at["block"].as_u64().unwrap_or(0) as usize, at["off"].as_u64().unwrap_or(0) as usize);
            let before = if off > 0 {
                json!({ "block": block, "off": off - 1 })
            } else {
                let len = seen.iter().find(|(place, _, _)| *place == [block.saturating_sub(1)]).map_or(0, |(_, _, len)| *len);
                json!({ "block": block.saturating_sub(1), "off": len })
            };
            last["params"]["anchor"] = before;
            out.push(json!({ "command": "text.delete", "params": {} }));
            continue;
        }
        if command == "paragraph.text" {
            let index = params["index"].as_u64().unwrap_or(0) as usize;
            let len = seen.iter().find(|(at, _, _)| *at == [index]).map_or(0, |(_, _, len)| *len);
            let text = params["text"].clone();
            out.push(
                json!({ "command": "select.range", "params": { "anchor": { "block": index, "off": 0 }, "focus": { "block": index, "off": len } } }),
            );
            let edit = if text.as_str().is_some_and(str::is_empty) {
                json!({ "command": "text.delete", "params": {} })
            } else {
                json!({ "command": "text.insert", "params": { "text": text } })
            };
            out.push(edit);
            continue;
        }
        if let Some(params) = step.get_mut("params").and_then(Value::as_object_mut) {
            for key in ["ids", "id", "from", "to"] {
                let object = command.starts_with("drawing.") || command.starts_with("arrange.") || command.starts_with("image.");
                match params.get_mut(key) {
                    Some(Value::Array(items)) if object => {
                        items.iter_mut().filter(|item| item.is_number()).for_each(|item| *item = json!(format!("shape:{item}")))
                    }
                    Some(item) if object && item.is_number() => *item = json!(format!("shape:{item}")),
                    _ => {}
                }
            }
            if command == "paragraph.insert" {
                for key in ["after", "before"] {
                    if let Some(index) = params.get(key).and_then(Value::as_u64)
                        && let Some((_, id, _)) = seen.iter().find(|(place, _, _)| *place == [index as usize])
                    {
                        params.insert(key.into(), json!(id));
                    }
                }
            }
            if command.starts_with("comment.")
                && let Some(id) =
                    params.get("id").map(|id| id.as_u64().map_or_else(|| id.as_str().unwrap_or_default().to_owned(), |n| format!("t{n}")))
                && let Some((_, tool)) = comments.iter().find(|(session, _)| *session == id)
            {
                params.insert("id".into(), json!(tool));
            }
            if command.starts_with("comment.") {
                // Who writes is who calls, and a comment is named by its own id alone.
                ["name", "author", "created"].iter().for_each(|key| drop(params.remove(*key)));
                if let Some(comment) = params.remove("comment") {
                    params.insert("id".into(), comment);
                }
            }
            // A new thread's place is its `anchor`: here the text selected in the step before.
            if command == "comment.add"
                && !params.contains_key("anchor")
                && let Some(chosen) = out.last().filter(|last| last["command"] == "select.range").map(|last| last["params"].clone())
                && let Some((_, id, _)) = seen.iter().find(|(place, _, _)| json!(place) == json!([chosen["anchor"]["block"]]))
            {
                params.insert("anchor".into(), json!({ "ids": [id], "range": { "start": chosen["anchor"]["off"], "end": chosen["focus"]["off"] } }));
            }
        }
        out.push(step);
    }
    // A call that names no place acted at the start of the document, where the agent's caret was.
    let named = |step: &Value| step.get("on").is_some() || kition_doc_kit::agent::selects(step["command"].as_str().unwrap_or_default());
    let first =
        out.iter().position(|step| named(step) || kition_doc_kit::agent::needs_place(step["command"].as_str().unwrap_or_default(), &step["params"]));
    if let Some(first) = first.filter(|first| !named(&out[*first]) && !["ids", "id"].iter().any(|key| out[*first]["params"].get(*key).is_some())) {
        // A paragraph command on the caret's paragraph names it whole; another, the caret.
        let command = out[first]["command"].as_str().unwrap_or_default().to_owned();
        if ["paragraph.", "list."].iter().any(|family| command.starts_with(family)) {
            out[first]["on"] = json!([{ "block": 0, "off": 0 }]);
        } else {
            out.insert(
                first,
                json!({ "command": "select.range", "params": { "anchor": { "block": 0, "off": 0 }, "focus": { "block": 0, "off": 0 } } }),
            );
        }
    }
    for step in &mut out {
        let Some(params) = step.get_mut("params") else { continue };
        let named =
            params.get("style").or_else(|| params.get("props").and_then(|props| props.get("style"))).and_then(Value::as_str).map(str::to_owned);
        let Some((_, id)) = named.and_then(|name| styles.iter().find(|(given, _)| *given == name)) else { continue };
        if params.get("style").is_some() {
            params["style"] = json!(id);
        } else {
            params["props"]["style"] = json!(id);
        }
    }
    *list = out;
    by_id(steps, seen);
    // `on` names whole paragraphs by their ids.
    for step in steps.as_array_mut().into_iter().flatten() {
        for item in step.get_mut("on").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(id) = item.get("para").cloned() {
                *item = id;
            }
        }
    }
}

/// The document's styles' names and ids, from `style.manage`.
pub fn style_ids(doc: &mut DocDocument) -> Vec<(String, String)> {
    let listed = doc.execute("style.manage", json!({})).unwrap_or_default();
    let items = listed.as_array().cloned().or_else(|| listed["styles"].as_array().cloned()).unwrap_or_default();
    items.iter().filter_map(|style| Some((style["name"].as_str()?.to_owned(), style["id"].as_str()?.to_owned()))).collect()
}

/// The document's comment threads by the names the tests give them, `t<n>` the `n`-th thread
/// comment.list lists, with the ids the comment commands take (`thread:<object id>`).
pub fn comment_ids(doc: &mut DocDocument) -> Vec<(String, String)> {
    let listed = doc.execute("comment.list", json!({})).unwrap_or_default();
    listed.as_array().into_iter().flatten().enumerate().filter_map(|(n, thread)| Some((format!("t{n}"), thread["id"].as_str()?.to_owned()))).collect()
}

/// `params` of a comment command with the thread a test names `t<n>` named by its id ([`comment_ids`]).
pub fn named_thread(params: &Value, comments: &[(String, String)]) -> Value {
    let mut params = params.clone();
    if let Some((_, id)) = params.get("id").and_then(Value::as_str).and_then(|named| comments.iter().find(|(name, _)| name == named)) {
        params["id"] = json!(id);
    }
    params
}

/// `steps` as an agent writes them: each position the test gives by the paragraph's place in the
/// body (`{"block", "off"}`, `{"story": "body", "path", "off"}`) names that paragraph by the id it
/// had when the agent read the file, `{"para", "off"}`.
fn by_id(steps: &mut Value, seen: &Places) {
    match steps {
        Value::Object(members) => {
            let place = match (members.get("block").and_then(Value::as_u64), members.get("path").and_then(Value::as_array)) {
                (Some(block), _) => Some(vec![block as usize]),
                (None, Some(path)) if members.get("story") == Some(&json!("body")) => path.iter().map(|n| n.as_u64().map(|n| n as usize)).collect(),
                (None, Some(path)) if path.len() == 1 && members.get("story").and_then(|story| story.get("part")).is_some_and(Value::is_u64) => {
                    let part = members.get("story").and_then(|story| story.get("part")).and_then(Value::as_u64).unwrap_or(0);
                    Some(vec![PART, part as usize, path[0].as_u64().unwrap_or(0) as usize])
                }
                _ => None,
            };
            if let Some(place) = place
                && let Some((_, id, _)) = seen.iter().find(|(at, _, _)| *at == place)
            {
                let off = members.get("off").cloned().unwrap_or(json!(0));
                *steps = json!({ "para": id, "off": off });
                return;
            }
            members.values_mut().for_each(|member| by_id(member, seen));
        }
        Value::Array(items) => items.iter_mut().for_each(|item| by_id(item, seen)),
        _ => {}
    }
}

/// A document of [`TEXTS`], one paragraph each, as the kit makes and saves it.
pub fn document() -> DocDocument {
    let mut doc = DocDocument::create(FILE, 612, 792).unwrap();
    for (n, text) in TEXTS.iter().enumerate() {
        if n > 0 {
            doc.execute("text.newParagraph", json!({})).unwrap();
        }
        doc.execute("text.insert", json!({ "text": text })).unwrap();
    }
    doc
}

impl Fixture {
    pub fn new(guard: Guard) -> Self {
        Self::with(guard, &document().save(None).unwrap())
    }

    pub fn with(guard: Guard, bytes: &[u8]) -> Self {
        let root = std::env::temp_dir().join(format!("kition-doc-concurrent-writes-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&root).unwrap();
        let root = std::fs::canonicalize(root).unwrap();
        std::fs::write(root.join(FILE), bytes).unwrap();
        let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
        let kits = KitManager::new(Some(root.clone()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-doc"))))]);
        Self { kits, root, options: CallOptions { guard, ..Default::default() }, seen: std::sync::Mutex::new(None) }
    }

    /// The file as another program reads it.
    pub fn disk(&self) -> DocDocument {
        DocDocument::open(FILE, &std::fs::read(self.root.join(FILE)).unwrap()).unwrap()
    }

    /// The body texts of the file.
    pub fn texts(&self) -> Vec<String> {
        body_texts(&mut self.disk())
    }

    /// Another program opens the file, runs `steps` and saves it over the file.
    pub fn colleague(&self, steps: &[(&str, Value)]) {
        let mut doc = self.disk();
        let comments = comment_ids(&mut doc);
        for (command, params) in steps {
            let params = if command.starts_with("comment.") { named_thread(params, &comments) } else { params.clone() };
            doc.execute(command, params).unwrap_or_else(|error| panic!("colleague {command}: {error}"));
        }
        self.rewrite(&doc.save(None).unwrap());
    }

    /// Writes `bytes` over the file, as another program's save.
    pub fn rewrite(&self, bytes: &[u8]) {
        let path = self.root.join(FILE);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, bytes).unwrap();
        std::fs::File::options().write(true).open(path).unwrap().set_modified(modified - std::time::Duration::from_secs(3600)).unwrap();
    }

    pub async fn call(&self, action: &str, mut input: Value) -> Result<Value, Value> {
        input["path"] = json!(FILE);
        match tools::call_as(&self.kits, &format!("doc_{action}"), &input, self.options, "test-agent").await {
            Some(Ok(answer)) => Ok(answer.output),
            Some(Err(error)) => Err(error.structured()),
            None => panic!("missing doc_{action}"),
        }
    }

    /// `doc_batch`, which the kit does not offer an agent (its manifest has no `agent.batch`): the
    /// route of the environment (kition-env), which replays object-model operations through it,
    /// with the same guard ([`tools::call_as_environment`]).
    pub async fn batch(&self, mut input: Value) -> Result<Value, Value> {
        input["path"] = json!(FILE);
        match tools::call_as_environment(&self.kits, "doc_batch", &input, self.options, "test-agent").await {
            Some(Ok(answer)) => Ok(answer.output),
            Some(Err(error)) => Err(error.structured()),
            None => panic!("missing doc_batch"),
        }
    }

    pub async fn basis(&self) -> Value {
        let revision = self.call("inspect", json!({})).await.unwrap()["revision"].clone();
        *self.seen.lock().unwrap() = Some(places(&mut self.disk()));
        revision
    }

    /// The body's blocks as `doc_query` answers them: `(id, kind)`.
    pub async fn blocks(&self) -> Vec<(Value, Value)> {
        let answer = self.call("query", json!({ "follow": "body", "fields": ["id", "kind"] })).await.unwrap();
        answer["objects"].as_array().unwrap().iter().map(|o| (o["id"].clone(), o["fields"]["kind"].clone())).collect()
    }

    pub async fn run(&self, basis: Option<Value>, mut steps: Value) -> Result<Value, Value> {
        self.as_agent(&mut steps);
        let mut input = json!({ "steps": steps });
        if let Some(basis) = basis {
            input["basis"] = basis;
        }
        self.call("run", input).await
    }

    /// Runs `write`, in which the agent writes the comment `body`: its thread and the comment, by their
    /// ids. An agent changes the words of its own comments alone.
    pub async fn own_comment(&self, write: Value, body: &str) -> (Value, Value) {
        let steps = json!([write, { "command": "comment.list", "params": {} }]);
        let answer = self.call("run", json!({ "steps": steps })).await.unwrap();
        for thread in answer["completed"][1]["result"]["threads"].as_array().into_iter().flatten() {
            if let Some(comment) = thread["comments"].as_array().into_iter().flatten().find(|comment| comment["body"] == body) {
                return (thread["id"].clone(), comment["id"].clone());
            }
        }
        panic!("the agent's comment is in the list: {answer}");
    }

    /// The step of a new comment `body` on the first five characters of body paragraph `block`.
    pub fn comment_on(&self, block: usize, body: &str) -> Value {
        let seen = places(&mut self.disk());
        let (_, para, _) = seen.iter().find(|(place, _, _)| *place == [block]).unwrap();
        json!({ "command": "comment.add", "params": { "anchor": { "ids": [para], "range": { "start": 0, "end": 5 } }, "body": body } })
    }

    /// `steps` as the agent writes them ([`agent_steps`]), against the file it last read.
    pub fn as_agent(&self, steps: &mut Value) {
        let mut disk = self.disk();
        let seen = self.seen.lock().unwrap().clone().unwrap_or_else(|| places(&mut disk));
        let styles = style_ids(&mut disk);
        agent_steps(steps, &seen, &comment_ids(&mut disk), &styles);
    }

    /// `steps` as another agent on the same server writes them: against the file as it is now.
    pub fn as_colleague(&self, steps: &mut Value) {
        let mut disk = self.disk();
        let styles = style_ids(&mut disk);
        let here = places(&mut disk);
        agent_steps(steps, &here, &comment_ids(&mut disk), &styles);
    }

    pub async fn close(self) {
        self.kits.shutdown().await;
        std::fs::remove_dir_all(self.root).unwrap();
    }
}

/// The body paragraphs' texts of `doc`.
pub fn body_texts(doc: &mut DocDocument) -> Vec<String> {
    let text = doc.execute("file.text", json!({})).unwrap();
    text["text"].as_str().unwrap().split('\n').map(str::to_owned).collect()
}

pub fn conflict(error: &Value, reason: &str) {
    assert_eq!(error["error"]["code"], "conflict", "{error}");
    assert!(error["conflicts"].as_array().unwrap().iter().any(|conflict| conflict["reason"] == reason), "{error}");
}
