//! The call context. The editor state the kit lists is all a command reads
//! besides its parameters: setting and restoring it changes nothing in the document; no command
//! depends on the page the caret was last seen on; the commands that declare no `reads` give the
//! same result whatever the selection is.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_doc_kit::DocDocument;
use kition_doc_kit::context::EDITOR_STATE;
use kition_kit::{CallContext, KitDocument};
use serde_json::{Value, json};

/// The clock the page test runs on (`SOURCE_DATE_EPOCH`): a comment's or revision's date, and the
/// durable comment id minted from it, are then the same in runs that fall in different seconds.
const EPOCH: &str = "1700000000";

/// Ten pages of numbered paragraphs, each with a bold word, and a 2×2 table.
fn fixture() -> Vec<u8> {
    let mut doc = DocDocument::create("a.docx", 612, 792).unwrap();
    for n in 0..120 {
        if n > 0 {
            doc.execute("text.newParagraph", json!({})).unwrap();
        }
        doc.execute("text.insert", json!({ "text": format!("Paragraph {n} says something about the matter at hand, at length.") })).unwrap();
    }
    doc.execute("select.range", json!({ "anchor": { "block": 3, "off": 0 }, "focus": { "block": 3, "off": 9 } })).unwrap();
    doc.execute("format.bold", json!({})).unwrap();
    doc.execute("select.range", json!({ "anchor": { "block": 5, "off": 0 }, "focus": { "block": 5, "off": 0 } })).unwrap();
    doc.execute("table.insert", json!({ "rows": 2, "columns": 2 })).unwrap();
    doc.save(None).unwrap()
}

fn open(bytes: &[u8]) -> DocDocument {
    DocDocument::open("a.docx", bytes).unwrap()
}

fn body_ids(doc: &DocDocument) -> Vec<String> {
    doc.inspect().unwrap()["blocks"].as_array().unwrap().iter().filter_map(|b| b["id"].as_str().map(str::to_owned)).collect()
}

/// `bytes` with a thread on the first words of its second paragraph, and an answer in it.
fn commented(bytes: &[u8]) -> Vec<u8> {
    let mut doc = open(bytes);
    doc.execute("select.range", json!({ "anchor": { "block": 1, "off": 0 }, "focus": { "block": 1, "off": 9 } })).unwrap();
    let thread = doc.execute("comment.add", json!({ "body": "Which matter?" })).unwrap()["id"].clone();
    doc.execute("comment.reply", json!({ "id": thread, "body": "The one at hand." })).unwrap();
    doc.save(None).unwrap()
}

/// The full answer, with each session's ids located in its own list. Only the id
/// members can vary. In particular the root and a reply have different places.
fn answer_by_place(doc: &mut DocDocument, command: &str, params: &Value, answer: &str) -> String {
    let listed = doc.execute("comment.list", json!({})).unwrap();
    let mut result: Value = serde_json::from_str(answer).unwrap();
    let threads = listed.as_array().unwrap();
    let i = threads.iter().position(|t| t["id"] == result["id"]).expect("the answered thread is listed");
    assert!(result["id"].as_str().unwrap().starts_with("thread:"));
    if command != "comment.edit" {
        assert_eq!(result["id"], params["id"]);
    }
    result["id"] = json!(["thread", i]);
    if matches!(command, "comment.edit" | "comment.reply") {
        let comments = threads.get(i).unwrap()["comments"].as_array().unwrap();
        let j = comments.iter().position(|c| c["id"] == result["comment"]).expect("the answered comment is in that thread");
        assert!(result["comment"].as_str().unwrap().starts_with("comment:"));
        if command == "comment.edit" {
            assert_eq!(result["comment"], params["id"], "the edit names the requested reply");
            assert_eq!(j, 1);
        } else {
            assert_eq!(j, 2, "the new reply follows the first answer");
        }
        assert_eq!(comments.get(j).unwrap()["body"], params["body"]);
        result["comment"] = json!(["comment", i, j]);
    }
    result.to_string()
}

#[test]
#[should_panic(expected = "the edit names the requested reply")]
fn an_edit_answer_cannot_name_the_root_instead_of_the_reply() {
    let mut doc = open(&commented(&fixture()));
    let threads = doc.execute("comment.list", json!({})).unwrap();
    let comments = &threads[0]["comments"];
    let params = json!({ "id": comments[1]["id"], "body": "Edited" });
    let mut answer = doc.execute("comment.edit", params.clone()).unwrap();
    answer["comment"] = comments[0]["id"].clone();
    answer_by_place(&mut doc, "comment.edit", &params, &answer.to_string());
}

/// The document as data, with whether it opens only with a password, and what the command answered.
fn outcome(doc: &mut DocDocument, command: &str, params: &Value) -> (String, String) {
    let answer = match doc.execute(command, params.clone()) {
        Ok(value) => value.to_string(),
        Err(error) => format!("error: {error}"),
    };
    // The document without its save stamp and dates (a save writes the time).
    fn undated(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.retain(|key, _| !matches!(key.as_str(), "properties" | "date" | "dateUtc" | "created" | "modified"));
                map.values_mut().for_each(undated);
            }
            Value::Array(items) => items.iter_mut().for_each(undated),
            _ => {}
        }
    }
    // Nobody writes a document with a password in a format that has no place for one.
    let encrypted = doc.encrypted();
    if encrypted {
        doc.execute("file.encrypt", json!({ "password": null })).unwrap();
    }
    let mut data: Value = serde_json::from_slice(&doc.save(Some("a.json")).unwrap()).unwrap();
    undated(&mut data);
    data["encrypted"] = json!(encrypted);
    (answer, data.to_string())
}

fn state(selection: Value, page: usize) -> Value {
    json!({ "positions": selection, "also": [], "pending": null, "bodyReturn": null, "goalX": null, "page": page })
}

fn sel(block: u32, from: usize, to: usize) -> Value {
    json!({ "anchor": { "story": "body", "path": [block], "off": from }, "focus": { "story": "body", "path": [block], "off": to } })
}

#[test]
fn setting_and_restoring_the_context_changes_nothing_in_the_document() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    doc.restore_editor_state(&state(sel(7, 2, 9), 3)).unwrap();
    let ids = body_ids(&doc);
    for on in [vec![json!(ids[10])], vec![json!(ids[1]), json!(ids[2])]] {
        kition_kit::testing::check_context(&mut doc, &CallContext { on, part: None, time: None }, EDITOR_STATE).unwrap();
    }
}

#[test]
fn on_selects_the_named_paragraphs_whole() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    doc.set_context(&CallContext { on: vec![json!(ids[2]), json!(ids[4])], part: None, time: None }).unwrap();
    let selection = doc.execute("file.selection", json!({})).unwrap();
    assert_eq!(selection["anchor"]["path"], json!([2]), "{selection}");
    assert_eq!(selection["anchor"]["off"], 0);
    assert_eq!(selection["focus"]["path"], json!([4]));
    assert!(doc.set_context(&CallContext { on: vec![json!("para:FFFFFFF0")], part: None, time: None }).is_err());
    assert!(doc.set_context(&CallContext { on: vec![], part: Some(json!({ "page": 2 })), time: None }).is_err());
}

/// A format of paragraphs with others between them is one step: one Undo takes all of it back.
#[test]
fn a_format_of_paragraphs_apart_is_one_undo_step() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    let styles = |doc: &DocDocument| -> Vec<Value> {
        let read = doc.inspect().unwrap();
        read["blocks"].as_array().unwrap()[6..=10].iter().map(|block| block["style"].clone()).collect()
    };
    let before = styles(&doc);
    let on = vec![json!(ids[6]), json!(ids[8]), json!(ids[10])];
    doc.set_context(&CallContext { on, part: None, time: None }).unwrap();
    doc.execute("paragraph.set", json!({ "props": { "style": "Heading2" } })).unwrap();
    let after = styles(&doc);
    let heading = json!("Heading2");
    for (k, (was, is)) in before.iter().zip(&after).enumerate() {
        assert_eq!(is, if k % 2 == 0 { &heading } else { was }, "paragraph {}: {after:?}", k + 6);
    }
    doc.execute("edit.undo", json!({})).unwrap();
    assert_eq!(styles(&doc), before, "one Undo");
}

/// Replace looks in the paragraphs a step names, and in none between them; in the cells of a table too.
#[test]
fn a_replace_in_paragraphs_apart_leaves_those_between() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    let texts = |doc: &DocDocument| -> Vec<String> {
        doc.inspect().unwrap()["blocks"].as_array().unwrap()[6..=10].iter().map(|b| b["text"].as_str().unwrap_or_default().to_owned()).collect()
    };
    let before = texts(&doc);
    let replace = |doc: &mut DocDocument, on: &[&String], text: &str, with: &str| {
        doc.set_context(&CallContext { on: on.iter().map(|id| json!(id)).collect(), part: None, time: None }).unwrap();
        let params = json!({ "text": text, "replacement": with, "all": true });
        doc.execute_as("edit.replace", params, &kition_doc_engine::Origin::agent("agent:test")).unwrap()["replaced"].clone()
    };
    assert_eq!(replace(&mut doc, &[&ids[6], &ids[8], &ids[10]], "matter", "case"), json!(3));
    for (k, (was, is)) in before.iter().zip(&texts(&doc)).enumerate() {
        assert_eq!(*is, if k % 2 == 0 { was.replace("matter", "case") } else { was.clone() }, "paragraph {}", k + 6);
    }
}

/// A table named is all its cells: Replace looks in each of them, and not in the text around it.
#[test]
fn a_replace_in_a_table_named_looks_in_every_cell() {
    let mut doc = DocDocument::create("a.docx", 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "XX above" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("table.insert", json!({ "rows": 2, "columns": 2 })).unwrap();
    for cell in ["XX one", "two", "XX three", "XX four"] {
        doc.execute("text.insert", json!({ "text": cell })).unwrap();
        if cell != "XX four" {
            doc.execute("text.tab", json!({})).unwrap();
        }
    }
    let table = body_ids(&doc).into_iter().find(|id| id.starts_with("table:")).unwrap();
    doc.set_context(&CallContext { on: vec![json!(table)], part: None, time: None }).unwrap();
    let params = json!({ "text": "XX", "replacement": "YY", "all": true });
    let answer = doc.execute_as("edit.replace", params, &kition_doc_engine::Origin::agent("agent:test")).unwrap();
    assert_eq!(answer["replaced"], json!(3), "{answer}");
    let text = String::from_utf8(doc.save(Some("a.json")).unwrap()).unwrap();
    for words in ["XX above", "YY one", "YY three", "YY four"] {
        assert!(text.contains(words), "{words}: {text}");
    }
}

/// A step refused part-way leaves nothing of itself. The page of the first named paragraph has room
/// for the margins, the page of the last one has not: neither section gets them, and the next Undo
/// takes back the edit before the refused one.
#[test]
fn a_step_refused_part_way_is_taken_back() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    let on = |doc: &mut DocDocument, named: &[usize]| {
        let on = named.iter().map(|k| json!(ids[*k])).collect();
        doc.set_context(&CallContext { on, part: None, time: None }).unwrap();
    };
    let page = |doc: &mut DocDocument, k: usize| {
        on(doc, &[k]);
        doc.execute("page.section", json!({})).unwrap()
    };
    on(&mut doc, &[8]);
    doc.execute("page.break", json!({ "kind": "nextPage" })).unwrap();
    let wide = page(&mut doc, 10)["pageSize"].clone();
    on(&mut doc, &[10]);
    doc.execute("page.size", json!({ "width": 200, "height": 300 })).unwrap();
    assert_ne!(page(&mut doc, 10)["pageSize"], wide, "a small page after the break");
    assert_eq!(page(&mut doc, 6)["pageSize"], wide, "the page before it is as it was");

    let margins = json!({ "left": 100, "right": 100 });
    let old = page(&mut doc, 6)["margins"].clone();
    on(&mut doc, &[6]);
    doc.execute("page.margins", margins.clone()).unwrap();
    assert_ne!(page(&mut doc, 6)["margins"], old, "the first page has room for them");
    doc.execute("edit.undo", json!({})).unwrap();

    on(&mut doc, &[6, 10]);
    let whole = |doc: &mut DocDocument| outcome(doc, "page.section", &json!({})).1;
    let before = whole(&mut doc);
    let error = doc.execute("page.margins", margins).unwrap_err();
    assert!(error.contains("no room for text"), "{error}");
    assert_eq!(whole(&mut doc), before, "the refused step changed the document");
    assert_eq!(page(&mut doc, 6)["margins"], old, "the first section's margins are taken back");
    doc.execute("edit.undo", json!({})).unwrap();
    assert_eq!(page(&mut doc, 10)["pageSize"], wide, "the step before the refused one is undone");
}

/// A part is named by its id alone (`{"id": "page:1"}`, a paragraph's or a table's id as
/// `doc_inspect` lists it): the caret goes to its start. A place, a bare number or an old
/// spelling of an id is refused.
#[test]
fn a_part_is_named_by_its_id_alone() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    doc.set_context(&CallContext { on: vec![], part: Some(json!({ "id": ids[4] })), time: None }).unwrap();
    let selection = doc.execute("file.selection", json!({})).unwrap();
    assert_eq!((&selection["anchor"]["path"], &selection["focus"]["path"]), (&json!([4]), &json!([4])), "{selection}");
    doc.set_context(&CallContext { on: vec![], part: Some(json!({ "id": "page:1" })), time: None }).unwrap();
    let selection = doc.execute("file.selection", json!({})).unwrap();
    assert_eq!(selection["focus"]["path"], json!([0]), "{selection}");
    let hex = ids[4].trim_start_matches("para:").to_owned();
    for refused in [
        json!({ "page": 1 }),
        json!({ "pageId": 1 }),
        json!({ "id": "page:0" }),
        json!({ "id": "page:999" }),
        json!({ "id": format!("p{hex}") }),
        json!({ "id": 1 }),
    ] {
        assert!(doc.set_context(&CallContext { on: vec![], part: Some(refused.clone()), time: None }).is_err(), "{refused}");
    }
    // The old spelling of a paragraph's id names nothing in `on` either.
    assert!(doc.set_context(&CallContext { on: vec![json!(format!("p{hex}"))], part: None, time: None }).is_err());
}

/// `on` naming a range of one paragraph (`{para, start, end}`) acts on that range as a step after
/// `select.range` does: bolding half a paragraph that way leaves the document as selecting the half
/// and bolding it does, and the selection the call started with is put back.
#[test]
fn on_with_a_range_of_a_paragraph_acts_as_after_select_range() {
    let bytes = fixture();
    let ids = body_ids(&open(&bytes));
    // Paragraph 7 is "Paragraph 7 says something …": `start` 12 to `end` 16 is "says".
    let range = json!({ "para": ids[7], "start": 12, "end": 16 });
    let mut by_on = open(&bytes);
    by_on.restore_editor_state(&state(sel(2, 1, 4), 0)).unwrap();
    let before = by_on.editor_state();
    by_on.set_context(&CallContext { on: vec![range.clone()], part: None, time: None }).unwrap();
    assert_eq!(by_on.execute("file.selection", json!({})).unwrap()["anchor"]["off"], 12);
    let on_outcome = outcome(&mut by_on, "format.bold", &json!({}));
    by_on.restore_editor_state(&before).unwrap();
    assert_eq!(by_on.editor_state()["positions"], before["positions"], "the selection is put back");
    let mut by_select = open(&bytes);
    by_select.execute("select.range", json!({ "anchor": { "block": 7, "off": 12 }, "focus": { "block": 7, "off": 16 } })).unwrap();
    assert_eq!(on_outcome, outcome(&mut by_select, "format.bold", &json!({})));
    assert_ne!(on_outcome.1, outcome(&mut open(&bytes), "file.selection", &json!({})).1, "the range was bolded");
    // Setting and putting back a range changes nothing in the document either.
    let mut doc = open(&bytes);
    kition_kit::testing::check_context(&mut doc, &CallContext { on: vec![range], part: None, time: None }, EDITOR_STATE).unwrap();
}

/// What a step with a range in `on` rests on names the range's paragraph, by id: the concurrent
/// write check holds its text before and inside the range, as after `select.range`.
#[test]
fn on_with_a_range_rests_on_its_paragraph() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    doc.set_context(&CallContext { on: vec![json!({ "para": ids[7], "start": 12, "end": 16 })], part: None, time: None }).unwrap();
    let under = doc.under("format.bold", &json!({})).unwrap().expect("a range in `on` is a place the step rests on");
    assert_eq!(under.objects, vec![json!(ids[7])], "{under:?}");
    assert!(under.premises.iter().any(|premise| premise.id == json!(ids[7])), "{under:?}");
    assert_eq!(under.covers.as_ref().map(|covers| covers.fields.clone()), Some(vec!["text".to_owned()]), "{under:?}");
    // Not the formats of the whole paragraph, as a paragraph id in `on` holds them.
    assert!(under.content.is_empty(), "{under:?}");
    // A paragraph command with a range acts on (and rests on) the paragraph's properties.
    let under = doc.under("format.alignCenter", &json!({})).unwrap().unwrap_or_default();
    assert!(under.premises.iter().any(|premise| premise.id == json!(ids[7]) && premise.fields == Some(vec!["paragraph".to_owned()])), "{under:?}");
}

/// A range in `on` that is not one is refused, saying how to write it.
#[test]
fn on_refuses_a_range_that_is_not_one() {
    let bytes = fixture();
    let mut doc = open(&bytes);
    let ids = body_ids(&doc);
    let refused = |doc: &mut DocDocument, on: Vec<Value>| doc.set_context(&CallContext { on, part: None, time: None }).unwrap_err();
    let past_end = refused(&mut doc, vec![json!({ "para": ids[7], "start": 12, "end": 9999 })]);
    assert!(past_end.contains("`end` 9999") && past_end.contains("start <= end"), "{past_end}");
    let backwards = refused(&mut doc, vec![json!({ "para": ids[7], "start": 16, "end": 12 })]);
    assert!(backwards.contains("start <= end"), "{backwards}");
    let unknown = refused(&mut doc, vec![json!({ "para": "para:FFFFFFF0", "start": 0, "end": 1 })]);
    assert!(unknown.contains("names no paragraph"), "{unknown}");
    let member = refused(&mut doc, vec![json!({ "para": ids[7], "from": 0, "end": 1 })]);
    assert!(member.contains("no member `from`") && member.contains("\"start\""), "{member}");
    let mixed = refused(&mut doc, vec![json!({ "para": ids[7], "start": 0, "end": 1 }), json!(ids[8])]);
    assert!(mixed.contains("alone"), "{mixed}");
}

/// Offsets in `on` and in `select.range` count Unicode scalar values, not UTF-8 bytes: a range of
/// CJK text and an emoji selects the same characters either way, and the selection reads back in
/// the same counts.
#[test]
fn on_and_select_range_count_unicode_scalar_values() {
    let mut made = DocDocument::create("a.docx", 612, 792).unwrap();
    // 日本語 (3 bytes each), 😀 (4 bytes), then ASCII.
    made.execute("text.insert", json!({ "text": "日本語😀 and more" })).unwrap();
    let bytes = made.save(None).unwrap();
    let mut doc = open(&bytes);
    let id = body_ids(&doc)[0].clone();
    doc.set_context(&CallContext { on: vec![json!({ "para": id, "start": 2, "end": 4 })], part: None, time: None }).unwrap();
    let selection = doc.execute("file.selection", json!({})).unwrap();
    assert_eq!(selection["text"], json!("語😀"), "{selection}");
    assert_eq!((selection["anchor"]["off"].clone(), selection["focus"]["off"].clone()), (json!(2), json!(4)), "{selection}");
    let mut by_select = open(&bytes);
    let answer = by_select.execute("select.range", json!({ "anchor": { "block": 0, "off": 2 }, "focus": { "block": 0, "off": 4 } })).unwrap();
    assert_eq!((answer["anchor"]["off"].clone(), answer["focus"]["off"].clone()), (json!(2), json!(4)), "{answer}");
    assert_eq!(by_select.execute("file.selection", json!({})).unwrap()["text"], json!("語😀"));
    // The paragraph is 13 characters long: an `end` past them is refused, in characters.
    let refused = doc.set_context(&CallContext { on: vec![json!({ "para": id, "start": 0, "end": 14 })], part: None, time: None }).unwrap_err();
    assert!(refused.contains("ends at 13"), "{refused}");
    doc.set_context(&CallContext { on: vec![json!({ "para": id, "start": 0, "end": 13 })], part: None, time: None }).unwrap();
    assert_eq!(doc.execute("file.selection", json!({})).unwrap()["text"], json!("日本語😀 and more"));
}

/// Runs the test `name` on a pinned clock ([`EPOCH`]) when this process has another: `false` in the one that
/// has it, where the test goes on. A test cannot set an environment variable in its own process (that is
/// `unsafe`), so this runs the test binary again with only that test selected.
fn ran_on_a_pinned_clock(name: &str) -> bool {
    if std::env::var("SOURCE_DATE_EPOCH").as_deref() == Ok(EPOCH) {
        return false;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SOURCE_DATE_EPOCH", EPOCH)
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "the inner test ran: {stdout}");
    println!("{stdout}");
    true
}

#[test]
fn no_command_depends_on_the_page_the_caret_was_last_seen_on() {
    if ran_on_a_pinned_clock("no_command_depends_on_the_page_the_caret_was_last_seen_on") {
        return;
    }
    let bytes = fixture();
    let commands: Vec<String> = open(&bytes).commands().into_iter().map(|c| c.id).collect();
    let mut differ = Vec::new();
    let mut unstable = Vec::new();
    // `file.layout` answers where the caret is drawn (a read, no edit): for a caret at a page
    // break the page it was last seen on picks which page's line it is drawn on.
    let reads_page = ["file.layout"];
    for command in commands
        .iter()
        .filter(|id| kition_doc_engine::cmd::family::family(id) != "file" && !id.starts_with("view.") && !reads_page.contains(&id.as_str()))
    {
        for params in [json!({}), json!({ "text": "x" })] {
            let run = |page: usize| {
                let mut doc = open(&bytes);
                doc.restore_editor_state(&state(sel(60, 3, 3), page)).unwrap();
                outcome(&mut doc, command, &params)
            };
            // A command whose two runs on the same page differ (fresh random list or revision
            // ids) is compared by what it does not mint: skipped here, listed apart.
            let (a, again, b) = (run(0), run(0), run(6));
            if a != again {
                unstable.push(format!("{command} {params}"));
            } else if a != b {
                differ.push(format!("{command} {params}"));
            }
        }
    }
    assert!(differ.is_empty(), "these read the current page:\n{}", differ.join("\n"));
    println!("not deterministic, not compared: {unstable:?}");
}

fn different_selections(a: &mut DocDocument, b: &mut DocDocument) {
    a.restore_editor_state(&state(sel(8, 0, 12), 0)).unwrap();
    // The second run also has pending formatting at the caret (what typing takes).
    let mut other = state(
        json!({ "anchor": { "story": "body", "path": [5, 0, 1, 0], "off": 0 }, "focus": { "story": "body", "path": [5, 0, 1, 0], "off": 0 } }),
        0,
    );
    other["pending"] = json!({ "bold": true });
    b.restore_editor_state(&other).unwrap();
}

#[test]
fn resolving_by_id_resolves_only_the_named_thread_under_both_selections() {
    let mut made = open(&commented(&fixture()));
    made.execute("select.range", json!({ "anchor": { "block": 8, "off": 0 }, "focus": { "block": 8, "off": 12 } })).unwrap();
    made.execute("comment.add", json!({ "body": "Leave this open" })).unwrap();
    let bytes = made.save(None).unwrap();
    let resolve = |doc: &mut DocDocument, target: usize| {
        let before = doc.execute("comment.list", json!({})).unwrap();
        assert_eq!(before.as_array().unwrap().len(), 2);
        assert_eq!(before[0]["comments"][0]["body"], "Which matter?");
        assert_eq!(before[1]["comments"][0]["body"], "Leave this open");
        assert_eq!(before[0]["resolved"], false);
        assert_eq!(before[1]["resolved"], false);
        let params = json!({ "id": before[target]["id"], "resolved": true });
        let (answer, data) = outcome(doc, "comment.resolve", &params);
        let result: Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(result, params);
        let after = doc.execute("comment.list", json!({})).unwrap();
        let mut expected = before;
        expected[target]["resolved"] = json!(true);
        assert_eq!(after, expected);
        (answer_by_place(doc, "comment.resolve", &params, &answer), data)
    };
    for target in [0, 1] {
        let (mut a, mut b) = (open(&bytes), open(&bytes));
        different_selections(&mut a, &mut b);
        assert_eq!(resolve(&mut a, target), resolve(&mut b, target));
    }
}

#[test]
fn the_commands_that_declare_no_reads_give_the_same_result_whatever_the_selection() {
    if ran_on_a_pinned_clock("the_commands_that_declare_no_reads_give_the_same_result_whatever_the_selection") {
        return;
    }
    let plain = fixture();
    let threads = commented(&plain);
    let doc = open(&plain);
    let free: Vec<String> = doc.commands().into_iter().filter(|c| c.reads.is_empty()).map(|c| c.id).collect();
    assert!(!free.is_empty());
    let calls = [
        ("select.range", json!({ "anchor": { "block": 1, "off": 0 }, "focus": { "block": 1, "off": 4 } })),
        ("caret.set", json!({ "pos": { "story": "body", "path": [2], "off": 3 } })),
        ("file.text", json!({})),
        ("file.paragraph", json!({ "path": [3] })),
        ("page.color", json!({ "color": {"rgb": "#FFEECC"} })),
        ("page.watermark", json!({ "text": "DRAFT" })),
        ("theme.effects", json!({})),
        ("theme.paragraphSpacing", json!({ "value": "double" })),
        ("theme.styleSet", json!({ "name": "lines" })),
        ("theme.set", json!({ "name": "Studio" })),
        ("theme.colors", json!({ "name": "Gallery" })),
        ("theme.fonts", json!({ "heading": "Georgia" })),
        ("style.addToGallery", json!({ "style": "Heading1", "value": true })),
        ("style.set", json!({ "style": "Heading1", "name": "Agent heading" })),
        // The commands the independent reading found read no editor state, with the
        // reading's parameters.
        ("comment.reply", json!({"body":"ok"})),
        ("comment.resolve", json!({"resolved":true})),
        ("file.setText", json!({"text":"x\ny"})),
        ("drawing.arrange", json!({"ids":["shape:7"],"order":"front"})),
        ("file.encrypt", json!({"password":"pw"})),
        ("file.new", json!({})),
        ("file.properties", json!({"set": { "title": "T" }})),
        ("file.protect", json!({"mode":"readOnly"})),
        ("page.hyphenation", json!({})),
        ("page.differentOddEven", json!({ "value": true })),
        ("mailMerge.envelopes", json!({"delivery":"Jo\n1 St"})),
        ("mailMerge.findRecipient", json!({"text":"ada"})),
        ("mailMerge.finish", json!({})),
        ("mailMerge.labels", json!({"text":"Hello"})),
        ("mailMerge.next", json!({})),
        ("mailMerge.preview", json!({})),
        ("mailMerge.previous", json!({})),
        ("paragraph.insert", json!({"after":2,"text":"Mid"})),
        ("footnote.options", json!({"footnoteFormat":"lowerRoman"})),
        ("citation.sources", json!({})),
        ("file.compare", json!({"text":"Title\nAlpha beta delta."})),
        ("comment.edit", json!({"body":"a\nb"})),
        ("file.restrictEditing", json!({"mode":"comments"})),
        ("change.track", json!({})),
        ("style.delete", json!({"style":"Mine"})),
        ("style.setVisibility", json!({"style":"Heading 1","gallery":false})),
        ("form.fill", json!({"values":{"name":"Ada"}})),
        ("form.reset", json!({})),
        ("form.setProps", json!({"field":"name","label":"Name"})),
        ("form.deleteField", json!({"field":"name"})),
        ("form.removeField", json!({"field":"name"})),
    ];
    for id in &free {
        let params = calls.iter().find(|(command, _)| command == id).map(|(_, params)| params.clone()).unwrap_or_else(|| panic!("{id}: no call"));
        // A command on comments acts on a thread that is there, or on the answer in it, by the id it has.
        let on_comment = id.starts_with("comment.");
        let bytes = if on_comment { &threads } else { &plain };
        let named = |doc: &mut DocDocument| {
            let mut params = params.clone();
            if on_comment {
                let thread = doc.execute("comment.list", json!({})).unwrap()[0].clone();
                params["id"] = if id == "comment.edit" { thread["comments"][1]["id"].clone() } else { thread["id"].clone() };
            }
            params
        };
        let mut a = open(bytes);
        let mut b = open(bytes);
        let (params_a, params_b) = (named(&mut a), named(&mut b));
        different_selections(&mut a, &mut b);
        let echo = kition_doc_engine::cmd::family::family(id) == "design"
            || matches!(id.as_str(), "style.addToGallery" | "style.set" | "page.differentOddEven");
        let selection_echo = |doc: &mut DocDocument| {
            let selection = doc.execute("file.selection", json!({})).unwrap();
            json!({ "anchor": selection["anchor"], "focus": selection["focus"] }).to_string()
        };
        let (echo_a, echo_b) = (selection_echo(&mut a), selection_echo(&mut b));
        let (answer_a, data_a) = outcome(&mut a, id, &params_a);
        let (answer_b, data_b) = outcome(&mut b, id, &params_b);
        assert_eq!(data_a, data_b, "{id} changed the document differently by the selection");
        let (answer_a, answer_b) = if on_comment {
            assert!(!answer_a.starts_with("error:") && !answer_b.starts_with("error:"), "{id}: {answer_a} {answer_b}");
            let (_, untouched) = outcome(&mut open(bytes), "file.text", &json!({}));
            assert_ne!(data_a, untouched, "{id} changes the comments");
            (answer_by_place(&mut a, id, &params_a, &answer_a), answer_by_place(&mut b, id, &params_b, &answer_b))
        } else {
            (answer_a, answer_b)
        };
        if id == "file.encrypt" {
            assert!(data_a.contains("\"encrypted\":true"), "{id} sets the password: {answer_a}");
        }
        // The selection a command answers is the one it set, not one it read.
        if echo {
            // Metadata writes echo the unchanged selection for the UI. Check
            // both full answers exactly; their document effects read no selection.
            assert_eq!(answer_a, echo_a, "{id} must echo the first selection unchanged");
            assert_eq!(answer_b, echo_b, "{id} must echo the second selection unchanged");
        } else {
            assert_eq!(answer_a, answer_b, "{id} answered differently by the selection");
        }
    }
}

/// The session's mail merge list is the kit's external input `mergeSource`: no stored
/// field holds it, a person sets it (Select Recipients is not the agent's), and the merge commands
/// read it. Its fingerprint follows its rows, and the commands that read it name it in `under`,
/// so the guard refuses an agent's step when a person changed the list since the agent's basis.
#[test]
fn the_mail_merge_list_is_an_external_input_the_merge_commands_rest_on() {
    let mut doc = DocDocument::create("a.docx", 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "Dear " })).unwrap();
    let fingerprint = |doc: &DocDocument| doc.external_inputs().unwrap().into_iter().find(|i| i.name == "mergeSource").and_then(|i| i.fingerprint);
    let empty = fingerprint(&doc);
    assert!(empty.is_some(), "the list is always observable");
    doc.execute("mailMerge.recipients", json!({ "rows": [{ "Name": "Ada" }, { "Name": "Bo" }] })).unwrap();
    let ada = fingerprint(&doc);
    assert_ne!(ada, empty);
    doc.execute("mailMerge.recipients", json!({ "rows": [{ "Name": "Cy" }] })).unwrap();
    assert_ne!(fingerprint(&doc), ada, "another list, another fingerprint");
    for (command, params) in [("mailMerge.next", json!({})), ("mailMerge.finish", json!({})), ("mailMerge.labels", json!({}))] {
        let under = doc.under(command, &params).unwrap().unwrap_or_default();
        assert_eq!(under.inputs, vec!["mergeSource".to_owned()], "{command}");
    }
    // Labels and envelopes given their text read no list.
    let under = doc.under("mailMerge.labels", &json!({ "text": "Hello" })).unwrap().unwrap_or_default();
    assert!(under.inputs.is_empty());
}
