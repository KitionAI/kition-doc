//! Every kept write family holds what it reads, by the typed id the guard sees (agent-interface
//! standard section 4, "concurrency protection still works"). For each family, through the real
//! tools with `basis`: (a) another writer changes what the write reads on the same object, and the
//! agent's write is refused as a conflict naming that object by its typed id (`para:…`, `table:…`,
//! `shape:…`, `equation:…`, `thread:…`, `comment:…`), the file unchanged; (b) another writer
//! changes an unrelated paragraph, and the write applies, the file holding both. It guards against
//! premises that name objects by another id than the one the guard reads changes by.
use super::*;

/// The ids of [`rich`]'s objects, as the file names them.
#[derive(Clone)]
struct Seen {
    /// `Beta three four`: the paragraph the text, character and paragraph writes act on.
    beta: String,
    /// The paragraph after the table, which starts with an equation.
    /// `Gamma five six`, where the comment's range starts.
    gamma: String,
    epsilon: String,
    table: String,
    /// The first paragraph of the table's second row's first cell.
    cell: String,
    shape: String,
    text_box: String,
    equation: String,
    thread: String,
    comment: String,
}

/// [`TEXTS`] with `Beta` bold, a rectangle and a text box (the editor anchors them in `Alpha`), a
/// comment on `Gamma`, a 2x2 table before `Epsilon` with text in every cell, an equation at the
/// start of `Epsilon` and a header. `Delta` is the paragraph the unrelated change types into.
fn rich() -> (Vec<u8>, Seen) {
    let mut doc = document();
    doc.execute("select.range", json!({ "anchor": { "block": 1, "off": 0 }, "focus": { "block": 1, "off": 4 } })).unwrap();
    doc.execute("format.set", json!({ "props": { "bold": true } })).unwrap();
    let caret = |block: usize, off: usize| json!({ "anchor": { "block": block, "off": off }, "focus": { "block": block, "off": off } });
    doc.execute("select.range", caret(3, 0)).unwrap();
    let shape = doc.execute("drawing.insert", json!({ "geometry": { "preset": "rect" }, "frame": { "width": 50, "height": 20 } })).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    doc.execute("select.range", caret(3, 0)).unwrap();
    let text_box = doc
        .execute(
            "drawing.insert",
            json!({ "kind": "textBox", "frame": { "width": 120, "height": 40 }, "text": { "paragraphs": [{ "runs": [{ "text": "Boxed" }] }] } }),
        )
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    doc.execute("select.range", json!({ "anchor": { "block": 2, "off": 0 }, "focus": { "block": 2, "off": 5 } })).unwrap();
    doc.execute("comment.add", json!({ "body": "Look", "name": "Ann" })).unwrap();
    doc.execute("select.range", caret(4, 0)).unwrap();
    doc.execute("equation.insert", json!({ "linear": "x^2", "edit": false })).unwrap();
    doc.execute("select.range", caret(4, 0)).unwrap();
    doc.execute("table.insert", json!({ "rows": 2, "columns": 2 })).unwrap();
    for (r, c) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let at = json!({ "story": "body", "path": [4, r, c, 0], "off": 0 });
        doc.execute("select.range", json!({ "anchor": at, "focus": at })).unwrap();
        doc.execute("text.insert", json!({ "text": format!("Cell {r}{c}") })).unwrap();
    }
    doc.execute("header.insert", json!({ "text": "Header note." })).unwrap();
    let bytes = doc.save(None).unwrap();

    let mut doc = DocDocument::open(FILE, &bytes).unwrap();
    let blocks = doc.inspect().unwrap()["blocks"].clone();
    let blocks = blocks.as_array().unwrap();
    let paragraph = |text: &str| {
        let block = blocks.iter().find(|block| block["kind"] == "paragraph" && block["text"].as_str().is_some_and(|t| t.contains(text)));
        block.unwrap_or_else(|| panic!("no paragraph {text}: {blocks:?}"))["id"].as_str().unwrap().to_owned()
    };
    let table = blocks.iter().find(|block| block["kind"] == "table").unwrap_or_else(|| panic!("no table: {blocks:?}"));
    let threads = doc.execute("comment.list", json!({})).unwrap();
    let equation = doc.execute("file.paragraph", json!({ "path": [5] })).unwrap();
    let equation = equation.to_string();
    let equation = equation.split("\"equation:").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_else(|| panic!("no equation: {equation}"));
    let seen = Seen {
        beta: paragraph("Beta"),
        gamma: paragraph("Gamma"),
        epsilon: paragraph("Epsilon"),
        table: table["id"].as_str().unwrap().to_owned(),
        cell: table["cells"][1][0]["id"].as_str().unwrap().to_owned(),
        shape,
        text_box,
        equation: format!("equation:{equation}"),
        thread: threads[0]["id"].as_str().unwrap().to_owned(),
        comment: threads[0]["comments"][0]["id"].as_str().unwrap().to_owned(),
    };
    (bytes, seen)
}

/// Who the other writer is.
#[derive(Clone, Copy, PartialEq)]
enum Via {
    /// Another program: a person's steps on the file, saved over it.
    Outside,
    /// Another agent on the same server: its `doc_run` of the steps, in an agent's forms.
    Server,
}

/// One kept write family: the agent's steps (with `basis` added), the other writer's change of what
/// that write reads on the same object, and the typed id the refusal must name.
struct Held {
    family: &'static str,
    via: Via,
    write: fn(&Seen) -> Value,
    same: fn(&Seen) -> Vec<(&'static str, Value)>,
    names: fn(&Seen) -> String,
}

fn step(command: &str, on: Value, params: Value) -> Value {
    if on.is_null() { json!([{ "command": command, "params": params }]) } else { json!([{ "command": command, "on": on, "params": params }]) }
}

/// The range `[start, end)` of paragraph `id`, as `on` names it.
fn range(id: &str, start: usize, end: usize) -> Value {
    json!([{ "para": id, "start": start, "end": end }])
}

/// A person's selection of `[from, to)` of body block `block`.
fn select(block: usize, from: usize, to: usize) -> (&'static str, Value) {
    ("select.range", json!({ "anchor": { "block": block, "off": from }, "focus": { "block": block, "off": to } }))
}

/// Another program types into `Beta` (block 1), inside its first word.
fn their_beta_text(_: &Seen) -> Vec<(&'static str, Value)> {
    vec![select(1, 2, 2), ("text.insert", json!({ "text": "X" }))]
}

/// Another program's paragraph formatting of `Beta`.
fn their_beta_paragraph(_: &Seen) -> Vec<(&'static str, Value)> {
    vec![select(1, 0, 0), ("paragraph.set", json!({ "props": { "align": "right" } }))]
}

/// Another program turns the rectangle.
fn their_shape_turn(s: &Seen) -> Vec<(&'static str, Value)> {
    vec![("drawing.transform", json!({ "ids": [s.shape], "rotateBy": 45 }))]
}

/// Another program fills the rectangle.
fn their_shape_fill(s: &Seen) -> Vec<(&'static str, Value)> {
    vec![("drawing.format", json!({ "ids": [s.shape], "fill": { "color": { "rgb": "#00C000" } } }))]
}

/// Another program replies to the comment thread.
fn their_reply(s: &Seen) -> Vec<(&'static str, Value)> {
    vec![("comment.reply", json!({ "id": s.thread, "body": "Not yet", "name": "Bo" }))]
}

/// Another agent on the server replies to the comment thread, by its id.
fn their_agents_reply(s: &Seen) -> Vec<(&'static str, Value)> {
    vec![("comment.reply", json!({ "id": s.thread, "body": "Not yet" }))]
}

/// Another agent on the server resolves the comment thread, by its id.
fn their_agents_resolve(s: &Seen) -> Vec<(&'static str, Value)> {
    vec![("comment.resolve", json!({ "id": s.thread }))]
}

fn beta(s: &Seen) -> String {
    s.beta.clone()
}

fn shape(s: &Seen) -> String {
    s.shape.clone()
}

fn thread(s: &Seen) -> String {
    s.thread.clone()
}

/// Whether body paragraph `Delta` of the file has the unrelated change.
fn unrelated_kept(f: &Fixture) -> bool {
    f.texts().iter().any(|text| text.starts_with("Unrelated Delta"))
}

/// The family that acts on a comment the agent wrote itself.
const OWN: &str = "comment.edit";

#[tokio::test]
async fn every_kept_write_family_holds_what_it_reads_by_the_typed_id() {
    let families = [
        Held {
            via: Via::Outside,
            family: "text.insert",
            write: |s| step("text.insert", range(&s.beta, 0, 4), json!({ "text": "Mine" })),
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "text.delete",
            write: |s| step("text.delete", range(&s.beta, 0, 4), json!({})),
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "format.set",
            write: |s| step("format.set", range(&s.beta, 0, 4), json!({ "props": { "italic": true } })),
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "format.clear",
            write: |s| step("format.clear", range(&s.beta, 0, 4), json!({})),
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "paragraph.set",
            write: |s| step("paragraph.set", json!([s.beta]), json!({ "props": { "align": "center" } })),
            same: their_beta_paragraph,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "paragraph.bullets",
            write: |s| step("paragraph.bullets", json!([s.beta]), json!({})),
            same: their_beta_paragraph,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "paragraph.insert",
            write: |s| step("paragraph.insert", Value::Null, json!({ "after": s.beta, "text": "Added" })),
            same: |_| vec![select(1, 0, 0), ("paragraph.set", json!({ "props": { "style": "Heading1" } }))],
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "link.insert",
            write: |s| step("link.insert", range(&s.beta, 0, 4), json!({ "url": "https://example.com/" })),
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "bookmark.insert",
            write: |s| step("bookmark.insert", range(&s.beta, 0, 4), json!({ "name": "Mine" })),
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Outside,
            family: "comment.add",
            write: |s| {
                let anchor = json!({ "ids": [s.beta], "range": { "start": 0, "end": 4 } });
                step("comment.add", Value::Null, json!({ "anchor": anchor, "body": "Mine" }))
            },
            same: their_beta_text,
            names: beta,
        },
        Held {
            via: Via::Server,
            family: "comment.reply",
            write: |s| step("comment.reply", Value::Null, json!({ "id": s.thread, "body": "Mine" })),
            // A reply reads the thread's comments, which the kit holds through the paragraph the
            // thread's range starts in (its `~comments`).
            same: their_agents_reply,
            names: |s| s.gamma.clone(),
        },
        Held {
            via: Via::Outside,
            // A comment of the agent's own, whose words are its to change.
            family: OWN,
            write: |s| step("comment.edit", Value::Null, json!({ "id": s.comment, "body": "Mine" })),
            same: |s| vec![("comment.edit", json!({ "id": s.thread, "body": "Theirs" }))],
            names: |s| s.comment.clone(),
        },
        Held {
            via: Via::Outside,
            // A comment by its own id: this one is Ann's.
            family: "comment.delete, one comment",
            write: |s| step("comment.delete", Value::Null, json!({ "id": s.comment })),
            same: |s| vec![("comment.edit", json!({ "id": s.thread, "body": "Theirs" }))],
            names: |s| s.comment.clone(),
        },
        Held {
            via: Via::Server,
            family: "comment.resolve",
            write: |s| step("comment.resolve", Value::Null, json!({ "id": s.thread })),
            same: their_agents_resolve,
            names: thread,
        },
        Held {
            via: Via::Outside,
            family: "comment.delete",
            write: |s| step("comment.delete", Value::Null, json!({ "id": s.thread })),
            same: their_reply,
            names: thread,
        },
        Held {
            via: Via::Outside,
            family: "equation.set",
            write: |s| step("equation.set", range(&s.epsilon, 0, 1), json!({ "linear": "y^3" })),
            same: |_| vec![select(5, 0, 1), ("equation.set", json!({ "linear": "z^4" }))],
            names: |s| s.equation.clone(),
        },
        Held {
            via: Via::Outside,
            family: "table.insertRowBelow",
            write: |s| step("table.insertRowBelow", range(&s.cell, 0, 0), json!({})),
            same: |_| {
                let at = json!({ "story": "body", "path": [4, 0, 0, 0], "off": 0 });
                vec![("select.range", json!({ "anchor": at, "focus": at })), ("table.insertColumnLeft", json!({}))]
            },
            names: |s| s.table.clone(),
        },
        Held {
            via: Via::Outside,
            family: "table.shading",
            write: |s| step("table.shading", range(&s.cell, 0, 0), json!({ "color": { "rgb": "#FFEECC" } })),
            same: |_| {
                let at = json!({ "story": "body", "path": [4, 1, 0, 0], "off": 0 });
                vec![("select.range", json!({ "anchor": at, "focus": at })), ("table.shading", json!({ "color": { "rgb": "#CCEEFF" } }))]
            },
            names: |s| s.table.clone(),
        },
        Held {
            via: Via::Outside,
            family: "drawing.transform",
            write: |s| step("drawing.transform", Value::Null, json!({ "ids": [s.shape], "frame": { "width": 100 } })),
            same: their_shape_turn,
            names: shape,
        },
        Held {
            via: Via::Outside,
            family: "drawing.format",
            write: |s| step("drawing.format", Value::Null, json!({ "ids": [s.shape], "fill": { "color": { "rgb": "#C00000" } } })),
            same: their_shape_fill,
            names: shape,
        },
        Held {
            via: Via::Outside,
            family: "drawing.delete",
            write: |s| step("drawing.delete", Value::Null, json!({ "ids": [s.shape] })),
            same: their_shape_fill,
            names: shape,
        },
        Held {
            via: Via::Outside,
            family: "drawing.arrange",
            write: |s| step("drawing.arrange", Value::Null, json!({ "ids": [s.shape], "order": "front" })),
            same: their_shape_fill,
            names: shape,
        },
        Held {
            via: Via::Outside,
            family: "drawing.group",
            write: |s| step("drawing.group", Value::Null, json!({ "ids": [s.shape, s.text_box] })),
            same: their_shape_fill,
            names: shape,
        },
        Held {
            via: Via::Outside,
            family: "drawing.text",
            write: |s| {
                step("drawing.text", Value::Null, json!({ "ids": [s.text_box], "text": { "paragraphs": [{ "runs": [{ "text": "Mine" }] }] } }))
            },
            same: |s| vec![("drawing.format", json!({ "ids": [s.text_box], "fill": { "color": { "rgb": "#00C000" } } }))],
            names: |s| s.text_box.clone(),
        },
    ];
    let (bytes, seen) = rich();
    let mut wrong = Vec::new();
    for held in &families {
        for same in [true, false] {
            let f = Fixture::with(Guard::Premise, &bytes);
            let mut seen = seen.clone();
            if held.family == OWN {
                let (thread, comment) = f.own_comment(f.comment_on(2, "Own"), "Own").await;
                (seen.thread, seen.comment) = (thread.as_str().unwrap().to_owned(), comment.as_str().unwrap().to_owned());
            }
            let basis = f.basis().await;
            if same {
                let theirs = (held.same)(&seen);
                if held.via == Via::Outside {
                    f.colleague(&theirs);
                } else {
                    let steps: Vec<Value> = theirs.iter().map(|(command, params)| json!({ "command": command, "params": params })).collect();
                    let answer = tools::call_as(&f.kits, "doc_run", &json!({ "path": FILE, "steps": steps }), f.options, "test-colleague").await;
                    assert!(matches!(answer, Some(Ok(_))), "{}: the other agent's change: {answer:?}", held.family);
                }
                let before = std::fs::read(f.root.join(FILE)).unwrap();
                let named = (held.names)(&seen);
                match f.call("run", json!({ "steps": (held.write)(&seen), "basis": basis })).await {
                    Err(refused) if refused["error"]["code"] == "conflict" => {
                        let ids: Vec<&Value> = refused["conflicts"].as_array().unwrap().iter().map(|conflict| &conflict["id"]).collect();
                        if !ids.iter().any(|id| *id == named.as_str()) {
                            wrong.push(format!("{}: the conflict names {ids:?}, not {named}: {refused}", held.family));
                        }
                    }
                    other => wrong.push(format!("{}: not refused as a conflict: {other:?}", held.family)),
                }
                if std::fs::read(f.root.join(FILE)).unwrap() != before {
                    wrong.push(format!("{}: a refused write saved the file", held.family));
                }
            } else {
                f.colleague(&[select(3, 0, 0), ("text.insert", json!({ "text": "Unrelated " }))]);
                let before = std::fs::read(f.root.join(FILE)).unwrap();
                match f.call("run", json!({ "steps": (held.write)(&seen), "basis": basis })).await {
                    Ok(_) => {
                        if std::fs::read(f.root.join(FILE)).unwrap() == before {
                            wrong.push(format!("{}: the write did not save", held.family));
                        }
                        if !unrelated_kept(&f) {
                            wrong.push(format!("{}: the other writer's change is lost: {:?}", held.family, f.texts()));
                        }
                    }
                    Err(refused) => wrong.push(format!("{}: refused after an unrelated change: {refused}", held.family)),
                }
            }
            f.close().await;
        }
    }
    assert!(wrong.is_empty(), "{} of {} families:\n{}", wrong.len(), families.len() * 2, wrong.join("\n"));
}
