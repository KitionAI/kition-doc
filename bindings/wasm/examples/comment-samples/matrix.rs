//! The comment scenarios of `comment-samples` (and of `tests/comment_samples.rs`, which runs them
//! in-process): each makes a document through the engine's commands as a person or an agent
//! would (typing, selecting, comment.add/reply/edit/resolve/delete/move, copy, cut and paste,
//! notes, headers, tables), and Kition Doc saves it as a `.docx`. Every sample is opened again
//! and must list the same threads it listed before it was saved.

#![allow(dead_code)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// The name the documents are made and saved under.
pub const NAME: &str = "Document.docx";

/// One scenario: its file is `<name>.docx`; `threads` and `comments` are what it must hold.
pub struct Scenario {
    pub name: &'static str,
    pub threads: usize,
    pub comments: usize,
    pub make: fn() -> Result<DocDocument, String>,
}

/// Who writes: principal id and display name.
type Who = (&'static str, &'static str);

const ANN: Who = ("user:ann", "Ann Lee");
const BO: Who = ("user:bo", "Bo Chen");
const CY: Who = ("user:cy", "Cy Park");
const DEE: Who = ("user:dee", "Dee Ortiz");
const WANG: Who = ("user:wang", "王小明");
const SATO: Who = ("user:sato", "佐藤 花子");
const KIM: Who = ("user:kim", "김민지");
const EMOJI: Who = ("user:ana", "Ana 🎉");
const HEBREW: Who = ("user:dana", "דנה כהן");
const ARABIC: Who = ("user:sara", "سارة");
const SPECIAL: Who = ("user:obrien", "O'Brien & <Partners> \"Legal\"");
/// Who adds the reply to each round-tripped file.
const SAMPLES: Who = ("user:kition-samples", "Kition Samples");

pub const SCENARIOS: &[Scenario] = &[
    Scenario { name: "single-comment", threads: 1, comments: 1, make: single_comment },
    Scenario { name: "reply-chain", threads: 1, comments: 4, make: reply_chain },
    Scenario { name: "resolved-thread", threads: 1, comments: 2, make: resolved_thread },
    Scenario { name: "reopened-thread", threads: 1, comments: 2, make: reopened_thread },
    Scenario { name: "edited-rich-body", threads: 1, comments: 1, make: edited_rich_body },
    Scenario { name: "deleted-reply", threads: 1, comments: 2, make: deleted_reply },
    Scenario { name: "deleted-thread", threads: 1, comments: 1, make: deleted_thread },
    Scenario { name: "across-paragraphs", threads: 1, comments: 1, make: across_paragraphs },
    Scenario { name: "across-table", threads: 1, comments: 1, make: across_table },
    Scenario { name: "in-footnote", threads: 1, comments: 1, make: in_footnote },
    Scenario { name: "in-endnote", threads: 1, comments: 1, make: in_endnote },
    Scenario { name: "in-header", threads: 1, comments: 1, make: in_header },
    Scenario { name: "in-footer", threads: 1, comments: 1, make: in_footer },
    Scenario { name: "text-deleted-whole", threads: 1, comments: 1, make: text_deleted_whole },
    Scenario { name: "text-deleted-part", threads: 1, comments: 2, make: text_deleted_part },
    Scenario { name: "copy-paste", threads: 2, comments: 4, make: copy_paste },
    Scenario { name: "cut-paste", threads: 1, comments: 2, make: cut_paste },
    Scenario { name: "moved-thread", threads: 1, comments: 1, make: moved_thread },
    Scenario { name: "author-cjk", threads: 1, comments: 3, make: author_cjk },
    Scenario { name: "author-emoji", threads: 1, comments: 2, make: author_emoji },
    Scenario { name: "author-rtl", threads: 1, comments: 2, make: author_rtl },
    Scenario { name: "xml-special-characters", threads: 1, comments: 2, make: xml_special },
    Scenario { name: "long-body-10000", threads: 1, comments: 1, make: long_body },
    Scenario { name: "threads-2000", threads: 2000, comments: 2667, make: threads_2000 },
    Scenario { name: "commenter-session", threads: 2, comments: 3, make: commenter_session },
    Scenario { name: "mentions", threads: 1, comments: 2, make: mentions },
    Scenario { name: "suggestion-made", threads: 1, comments: 1, make: suggestion_made },
    Scenario { name: "suggestion-accepted", threads: 1, comments: 1, make: suggestion_accepted },
    Scenario { name: "suggestion-rejected", threads: 1, comments: 1, make: suggestion_rejected },
    Scenario { name: "editor-session", threads: 2, comments: 3, make: editor_session },
];

// --- Driving the engine -------------------------------------------------------------------------

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute(command, params).map_err(|error| format!("{command}: {error}"))
}

/// A new document with these paragraphs, typed.
fn written(paragraphs: &[&str]) -> Result<DocDocument, String> {
    let mut doc = DocDocument::create(NAME, 0, 0)?;
    for (i, text) in paragraphs.iter().enumerate() {
        if i > 0 {
            run(&mut doc, "text.newParagraph", json!({}))?;
        }
        run(&mut doc, "text.insert", json!({ "text": text }))?;
    }
    Ok(doc)
}

fn body() -> Value {
    json!("body")
}

fn part(id: &Value) -> Value {
    json!({ "part": id })
}

fn at(story: &Value, path: &[u32], off: usize) -> Value {
    json!({ "story": story, "path": path, "off": off })
}

fn select_between(doc: &mut DocDocument, from: Value, to: Value) -> Result<(), String> {
    run(doc, "caret.set", json!({ "pos": from }))?;
    run(doc, "caret.set", json!({ "pos": to, "extend": true }))?;
    Ok(())
}

/// Selects characters `from..to` (counted as `caret.set` counts them) of a paragraph.
fn select(doc: &mut DocDocument, story: &Value, path: &[u32], from: usize, to: usize) -> Result<(), String> {
    select_between(doc, at(story, path, from), at(story, path, to))
}

/// A new thread on the selection, written by `who`; its id.
fn add(doc: &mut DocDocument, text: &str, who: Who) -> Result<Value, String> {
    let made = run(doc, "comment.add", json!({ "body": text, "author": who.0, "name": who.1 }))?;
    Ok(made["id"].clone())
}

/// A reply to `thread` by `who`; the reply's id.
fn reply(doc: &mut DocDocument, thread: &Value, text: &str, who: Who) -> Result<Value, String> {
    let made = run(doc, "comment.reply", json!({ "id": thread, "body": text, "author": who.0, "name": who.1 }))?;
    Ok(made["comment"].clone())
}

fn threads(doc: &mut DocDocument) -> Result<Vec<Value>, String> {
    Ok(run(doc, "comment.list", json!({}))?.as_array().cloned().unwrap_or_default())
}

/// The id of the thread whose first comment says `first`.
fn thread_saying(doc: &mut DocDocument, first: &str) -> Result<Value, String> {
    threads(doc)?
        .into_iter()
        .find(|t| t["comments"][0]["body"].as_str() == Some(first))
        .map(|t| t["id"].clone())
        .ok_or_else(|| format!("no thread starts with {first:?}"))
}

/// A paragraph as `file.paragraph` answers it.
fn paragraph(doc: &mut DocDocument, story: &Value, path: &[u32]) -> Result<Value, String> {
    Ok(run(doc, "file.paragraph", json!({ "path": path, "story": story }))?["paragraph"].clone())
}

/// Where the `visible`-th character of a paragraph's text is (the comment range markers it holds
/// skipped), counted as `caret.set` counts (markers included).
fn raw(doc: &mut DocDocument, story: &Value, path: &[u32], visible: usize) -> Result<usize, String> {
    let para = paragraph(doc, story, path)?;
    let text = para["text"].as_str().unwrap_or_default().to_owned();
    let objects = para["objects"].as_array().cloned().unwrap_or_default();
    let (mut seen, mut object) = (0, 0);
    for (i, c) in text.chars().enumerate() {
        if c == '\u{FFFC}' {
            let kind = objects.get(object).and_then(|o| o["kind"].as_str()).unwrap_or_default().to_owned();
            object += 1;
            if kind == "commentStart" || kind == "commentEnd" {
                continue;
            }
        }
        if seen == visible {
            return Ok(i);
        }
        seen += 1;
    }
    Ok(text.chars().count())
}

/// The length of a paragraph, as `caret.set` counts.
fn length(doc: &mut DocDocument, story: &Value, path: &[u32]) -> Result<usize, String> {
    Ok(paragraph(doc, story, path)?["text"].as_str().unwrap_or_default().chars().count())
}

fn inspect(doc: &mut DocDocument) -> Result<Value, String> {
    run(doc, "file.inspect", json!({ "text": true }))
}

/// The story the caret is in.
fn caret_story(doc: &mut DocDocument) -> Result<Value, String> {
    Ok(inspect(doc)?["selection"]["focus"]["story"].clone())
}

// --- The scenarios ------------------------------------------------------------------------------

fn single_comment() -> Result<DocDocument, String> {
    let mut doc = written(&["Alpha beta gamma.", "A second paragraph."])?;
    select(&mut doc, &body(), &[0], 6, 10)?;
    add(&mut doc, "Is beta the right word?", ANN)?;
    Ok(doc)
}

fn reply_chain() -> Result<DocDocument, String> {
    let mut doc = written(&["The plan for the next quarter."])?;
    select(&mut doc, &body(), &[0], 4, 8)?;
    let thread = add(&mut doc, "Which plan?", ANN)?;
    reply(&mut doc, &thread, "The draft from Monday.", BO)?;
    reply(&mut doc, &thread, "Let us keep it.", ANN)?;
    reply(&mut doc, &thread, "Agreed.", CY)?;
    Ok(doc)
}

fn resolved_thread() -> Result<DocDocument, String> {
    let mut doc = written(&["Revenue grew by twelve percent."])?;
    select(&mut doc, &body(), &[0], 16, 30)?;
    let thread = add(&mut doc, "Check this figure.", ANN)?;
    reply(&mut doc, &thread, "Checked, it is right.", BO)?;
    run(&mut doc, "comment.resolve", json!({ "id": thread }))?;
    Ok(doc)
}

fn reopened_thread() -> Result<DocDocument, String> {
    let mut doc = written(&["Shipping starts in March."])?;
    select(&mut doc, &body(), &[0], 19, 24)?;
    let thread = add(&mut doc, "Is March firm?", ANN)?;
    run(&mut doc, "comment.resolve", json!({ "id": thread }))?;
    run(&mut doc, "comment.resolve", json!({ "id": thread, "resolved": false }))?;
    reply(&mut doc, &thread, "Reopened: the supplier moved.", BO)?;
    Ok(doc)
}

/// A comment whose text is formatted in its own story (bold, italic, a link) with the formatting
/// commands, then edited with comment.edit, which rewrites only the paragraph it changes.
fn edited_rich_body() -> Result<DocDocument, String> {
    let mut doc = written(&["Review this sentence, please."])?;
    select(&mut doc, &body(), &[0], 0, 6)?;
    let text = "Bold italic link\nSecond line.";
    let thread = add(&mut doc, text, ANN)?;
    let parts = inspect(&mut doc)?["parts"].as_array().cloned().unwrap_or_default();
    let id = parts
        .iter()
        .find(|p| p["kind"] == json!("comment") && p["text"].as_str().is_some_and(|t| t.starts_with("Bold italic link")))
        .map(|p| p["id"].clone())
        .ok_or("the comment's story is not among the parts")?;
    let story = part(&id);
    select(&mut doc, &story, &[0], 0, 4)?;
    run(&mut doc, "format.bold", json!({}))?;
    select(&mut doc, &story, &[0], 5, 11)?;
    run(&mut doc, "format.italic", json!({}))?;
    select(&mut doc, &story, &[0], 12, 16)?;
    run(&mut doc, "link.insert", json!({ "url": "https://example.com/review" }))?;
    run(&mut doc, "caret.set", json!({ "pos": at(&body(), &[0], 0) }))?;
    run(&mut doc, "comment.edit", json!({ "id": thread, "body": "Bold italic link\nSecond line, edited." }))?;
    Ok(doc)
}

fn deleted_reply() -> Result<DocDocument, String> {
    let mut doc = written(&["Costs fell in the second half."])?;
    select(&mut doc, &body(), &[0], 0, 5)?;
    let thread = add(&mut doc, "Which costs?", ANN)?;
    let wrong = reply(&mut doc, &thread, "A reply posted by mistake.", BO)?;
    reply(&mut doc, &thread, "Travel and rent.", BO)?;
    run(&mut doc, "comment.delete", json!({ "id": thread, "comment": wrong }))?;
    Ok(doc)
}

fn deleted_thread() -> Result<DocDocument, String> {
    let mut doc = written(&["First claim here.", "Second claim here."])?;
    select(&mut doc, &body(), &[0], 0, 5)?;
    let gone = add(&mut doc, "Remove this thread.", ANN)?;
    reply(&mut doc, &gone, "Its reply goes too.", BO)?;
    select(&mut doc, &body(), &[1], 0, 6)?;
    add(&mut doc, "This thread stays.", BO)?;
    run(&mut doc, "comment.delete", json!({ "id": gone }))?;
    Ok(doc)
}

fn across_paragraphs() -> Result<DocDocument, String> {
    let mut doc = written(&["First paragraph.", "Middle paragraph.", "Last paragraph."])?;
    select_between(&mut doc, at(&body(), &[0], 6), at(&body(), &[2], 4))?;
    add(&mut doc, "This spans three paragraphs.", ANN)?;
    Ok(doc)
}

fn across_table() -> Result<DocDocument, String> {
    let mut doc = written(&["Before the table.", ""])?;
    run(&mut doc, "table.insert", json!({ "rows": 2, "columns": 2, "cells": [["A1", "B1"], ["A2", "B2"]] }))?;
    run(&mut doc, "caret.docEnd", json!({}))?;
    run(&mut doc, "text.insert", json!({ "text": "After the table." }))?;
    let blocks = inspect(&mut doc)?["blocks"].as_array().cloned().unwrap_or_default();
    let index = |b: &Value| b["index"].as_u64().map(|i| i as u32);
    let before = blocks.iter().find(|b| b["text"] == json!("Before the table.")).and_then(index);
    let table = blocks.iter().find(|b| b["kind"] == json!("table")).and_then(index);
    let after = blocks.iter().find(|b| b["text"] == json!("After the table.")).and_then(index);
    let (Some(before), Some(table), Some(after)) = (before, table, after) else {
        return Err(format!("the body is not text, table, text: {blocks:?}"));
    };
    if !(before < table && table < after) {
        return Err(format!("the table is not between the paragraphs: {blocks:?}"));
    }
    select_between(&mut doc, at(&body(), &[before], 7), at(&body(), &[after], 5))?;
    add(&mut doc, "The table and the text around it.", ANN)?;
    Ok(doc)
}

/// A note at the end of the first paragraph, written, and a comment on a word in it.
fn in_note(command: &str) -> Result<DocDocument, String> {
    let mut doc = written(&["A sentence with a note."])?;
    let end = length(&mut doc, &body(), &[0])?;
    run(&mut doc, "caret.set", json!({ "pos": at(&body(), &[0], end) }))?;
    run(&mut doc, command, json!({}))?;
    run(&mut doc, "text.insert", json!({ "text": "Source: the annual survey." }))?;
    let story = caret_story(&mut doc)?;
    if story == body() {
        return Err(format!("{command} left the caret in the body"));
    }
    // The note's paragraph starts with its reference mark and a space.
    select(&mut doc, &story, &[0], 14, 20)?;
    add(&mut doc, "Which survey?", ANN)?;
    Ok(doc)
}

fn in_footnote() -> Result<DocDocument, String> {
    in_note("footnote.insert")
}

fn in_endnote() -> Result<DocDocument, String> {
    in_note("endnote.insert")
}

fn in_header_or_footer(header: bool) -> Result<DocDocument, String> {
    let mut doc = written(&["Body text of the page."])?;
    let (insert, edit) = if header { ("header.insert", "header.edit") } else { ("footer.insert", "footer.edit") };
    run(&mut doc, insert, json!({ "text": "Quarterly report draft" }))?;
    let story = part(&run(&mut doc, edit, json!({}))?["story"]);
    select(&mut doc, &story, &[0], 10, 16)?;
    add(&mut doc, if header { "Is the header right?" } else { "Is the footer right?" }, ANN)?;
    run(&mut doc, "header.close", json!({}))?;
    Ok(doc)
}

fn in_header() -> Result<DocDocument, String> {
    in_header_or_footer(true)
}

fn in_footer() -> Result<DocDocument, String> {
    in_header_or_footer(false)
}

/// "Alpha beta gamma." with a thread (and a reply) on "beta".
fn commented_beta(more: &[&str]) -> Result<(DocDocument, Value), String> {
    let mut paragraphs = vec!["Alpha beta gamma."];
    paragraphs.extend_from_slice(more);
    let mut doc = written(&paragraphs)?;
    select(&mut doc, &body(), &[0], 6, 10)?;
    let thread = add(&mut doc, "Why beta?", ANN)?;
    reply(&mut doc, &thread, "Because.", BO)?;
    Ok((doc, thread))
}

/// All of a thread's text deleted: the thread goes with it; another thread stays.
fn text_deleted_whole() -> Result<DocDocument, String> {
    let (mut doc, thread) = commented_beta(&["Kept words here."])?;
    select(&mut doc, &body(), &[1], 0, 4)?;
    add(&mut doc, "This one stays.", CY)?;
    run(&mut doc, "comment.goto", json!({ "id": thread }))?;
    run(&mut doc, "text.backspace", json!({}))?;
    Ok(doc)
}

/// Part of a thread's text deleted: its range narrows to "ta".
fn text_deleted_part() -> Result<DocDocument, String> {
    let (mut doc, _) = commented_beta(&[])?;
    let (from, to) = (raw(&mut doc, &body(), &[0], 3)?, raw(&mut doc, &body(), &[0], 8)?);
    select(&mut doc, &body(), &[0], from, to)?;
    run(&mut doc, "text.backspace", json!({}))?;
    Ok(doc)
}

fn copy_paste() -> Result<DocDocument, String> {
    let (mut doc, _) = commented_beta(&[])?;
    let end = length(&mut doc, &body(), &[0])?;
    select(&mut doc, &body(), &[0], 0, end)?;
    run(&mut doc, "edit.copy", json!({}))?;
    run(&mut doc, "caret.docEnd", json!({}))?;
    run(&mut doc, "text.newParagraph", json!({}))?;
    run(&mut doc, "edit.paste", json!({}))?;
    Ok(doc)
}

fn cut_paste() -> Result<DocDocument, String> {
    let (mut doc, _) = commented_beta(&["A paragraph that stays."])?;
    let end = length(&mut doc, &body(), &[0])?;
    select(&mut doc, &body(), &[0], 0, end)?;
    run(&mut doc, "edit.cut", json!({}))?;
    run(&mut doc, "caret.docEnd", json!({}))?;
    run(&mut doc, "text.insert", json!({ "text": " Moved here: " }))?;
    run(&mut doc, "edit.paste", json!({}))?;
    Ok(doc)
}

/// A thread moved from "beta" to "gamma" (comment.move, with comment.anchor's answer).
fn moved_thread() -> Result<DocDocument, String> {
    let mut doc = written(&["Alpha beta gamma."])?;
    select(&mut doc, &body(), &[0], 6, 10)?;
    let thread = add(&mut doc, "This belongs on gamma.", ANN)?;
    let (from, to) = (raw(&mut doc, &body(), &[0], 11)?, raw(&mut doc, &body(), &[0], 16)?);
    select(&mut doc, &body(), &[0], from, to)?;
    let anchor = run(&mut doc, "comment.anchor", json!({}))?;
    run(&mut doc, "comment.move", json!({ "id": thread, "anchor": anchor }))?;
    Ok(doc)
}

fn author_cjk() -> Result<DocDocument, String> {
    let mut doc = written(&["季度报告的数据需要核对。"])?;
    select(&mut doc, &body(), &[0], 0, 4)?;
    let thread = add(&mut doc, "这段需要再核对一下数据。", WANG)?;
    reply(&mut doc, &thread, "承知しました。確認します。", SATO)?;
    reply(&mut doc, &thread, "검토했습니다.", KIM)?;
    Ok(doc)
}

fn author_emoji() -> Result<DocDocument, String> {
    let mut doc = written(&["Launch 🚀 day is Friday."])?;
    select(&mut doc, &body(), &[0], 0, 8)?;
    let thread = add(&mut doc, "Looks good 👍🏽 ship it 🚀", EMOJI)?;
    reply(&mut doc, &thread, "🎉🎉 family: 👨‍👩‍👧", BO)?;
    Ok(doc)
}

fn author_rtl() -> Result<DocDocument, String> {
    let mut doc = written(&["Mixed עברית and العربية text."])?;
    select(&mut doc, &body(), &[0], 6, 11)?;
    let thread = add(&mut doc, "יש לבדוק את המספרים.", HEBREW)?;
    reply(&mut doc, &thread, "تمت المراجعة.", ARABIC)?;
    Ok(doc)
}

fn xml_special() -> Result<DocDocument, String> {
    let mut doc = written(&["Terms & conditions <draft> \"v2\" 'final'."])?;
    select(&mut doc, &body(), &[0], 0, 18)?;
    let thread = add(&mut doc, "Use a < b && c > d, \"quoted\" and 'single'; ]]> <![CDATA[ x ]]>", SPECIAL)?;
    reply(&mut doc, &thread, "&amp; stays as typed: & < > \" '", SPECIAL)?;
    Ok(doc)
}

fn long_body() -> Result<DocDocument, String> {
    let mut doc = written(&["A comment with a very long body."])?;
    select(&mut doc, &body(), &[0], 17, 31)?;
    let sentence = "This sentence repeats to make a long comment body. ";
    let text: String = sentence.chars().cycle().take(10_000).collect();
    add(&mut doc, &text, ANN)?;
    Ok(doc)
}

/// 2,000 threads, one a paragraph: a third with a reply, a quarter resolved.
fn threads_2000() -> Result<DocDocument, String> {
    let paragraphs: Vec<String> = (0..2000).map(|i| format!("Paragraph {i} with some words to comment on.")).collect();
    let refs: Vec<&str> = paragraphs.iter().map(String::as_str).collect();
    let mut doc = written(&refs)?;
    for i in 0..2000u32 {
        let start = paragraphs[i as usize].find(" with").unwrap_or(0) + 1;
        select(&mut doc, &body(), &[i], start, start + 4)?;
        let thread = add(&mut doc, &format!("Comment {i}"), if i % 2 == 0 { ANN } else { BO })?;
        if i % 3 == 0 {
            reply(&mut doc, &thread, "Reply", CY)?;
        }
        if i % 4 == 0 {
            run(&mut doc, "comment.resolve", json!({ "id": thread }))?;
        }
    }
    Ok(doc)
}

/// A saved document with Ann's thread (and Bo's reply on it), opened again.
fn reopened(with_reply: bool) -> Result<DocDocument, String> {
    let mut doc = written(&["Shared draft for review.", "Second paragraph here."])?;
    select(&mut doc, &body(), &[0], 7, 12)?;
    let thread = add(&mut doc, "Ann's question.", ANN)?;
    if with_reply {
        reply(&mut doc, &thread, "Bo's answer.", BO)?;
    }
    let bytes = doc.save(Some(NAME))?;
    DocDocument::open(NAME, &bytes)
}

/// A person who may only comment (Bo): a thread of their own, edited; a reply to Ann. Typing and
/// editing Ann's comment are refused.
fn commenter_session() -> Result<DocDocument, String> {
    let mut doc = reopened(false)?;
    doc.set_comment_identity(BO.0, BO.1);
    doc.set_comment_only(true);
    if doc.execute("text.insert", json!({ "text": "typed" })).is_ok() {
        return Err("a commenter typed in the document".into());
    }
    let ann = thread_saying(&mut doc, "Ann's question.")?;
    select(&mut doc, &body(), &[1], 0, 6)?;
    let own = run(&mut doc, "comment.add", json!({ "body": "Bo's note." }))?["id"].clone();
    run(&mut doc, "comment.edit", json!({ "id": own, "body": "Bo's note, edited." }))?;
    run(&mut doc, "comment.reply", json!({ "id": ann, "body": "Bo answers Ann." }))?;
    if doc.execute("comment.edit", json!({ "id": ann, "body": "Bo rewrote Ann." })).is_ok() {
        return Err("a commenter edited another's comment".into());
    }
    Ok(doc)
}

/// A person who may edit (Dee): a thread of their own; Ann's thread resolved and answered; Bo's
/// reply deleted. Editing Ann's text is refused (a comment's text is its author's).
fn editor_session() -> Result<DocDocument, String> {
    let mut doc = reopened(true)?;
    doc.set_comment_identity(DEE.0, DEE.1);
    let ann = thread_saying(&mut doc, "Ann's question.")?;
    let bo = threads(&mut doc)?
        .into_iter()
        .find(|t| t["id"] == ann)
        .and_then(|t| t["comments"].get(1).map(|c| c["id"].clone()))
        .ok_or("Bo's reply is not there")?;
    select(&mut doc, &body(), &[1], 7, 16)?;
    run(&mut doc, "comment.add", json!({ "body": "Dee's own thread." }))?;
    run(&mut doc, "comment.delete", json!({ "id": ann, "comment": bo }))?;
    run(&mut doc, "comment.reply", json!({ "id": ann, "body": "Dee closes this." }))?;
    run(&mut doc, "comment.resolve", json!({ "id": ann }))?;
    if doc.execute("comment.edit", json!({ "id": ann, "body": "Dee rewrote Ann." })).is_ok() {
        return Err("an editor edited another's comment text".into());
    }
    Ok(doc)
}

/// A mention as the commands take it: `@name` at `start` (UTF-16 units).
fn mention(who: Who, start: usize) -> Value {
    json!({ "person": who.0, "name": who.1, "start": start, "length": who.1.encode_utf16().count() + 1 })
}

/// Comments that mention people (CJK and emoji before them, so UTF-16 units differ from
/// characters), one edited so its mention moves.
fn mentions() -> Result<DocDocument, String> {
    let mut doc = written(&["Please check the totals."])?;
    select(&mut doc, &body(), &[0], 17, 23)?;
    let text = "数字 🎉 @Bo Chen can you check?";
    let made = run(&mut doc, "comment.add", json!({ "body": text, "author": ANN.0, "name": ANN.1, "mentions": [mention(BO, 6)] }))?;
    let thread = made["id"].clone();
    run(
        &mut doc,
        "comment.reply",
        json!({ "id": thread, "body": "Done, @Ann Lee and @王小明.", "author": BO.0, "name": BO.1, "mentions": [mention(ANN, 6), mention(WANG, 19)] }),
    )?;
    // An edit gives its mentions again (KitCommon CM-C13): "Totals: " moved "@Bo Chen" 8 units on.
    run(&mut doc, "comment.edit", json!({ "id": thread, "body": "Totals: 数字 🎉 @Bo Chen can you check them?", "mentions": [mention(BO, 14)] }))?;
    Ok(doc)
}

/// Ann suggests that "beta" in "Alpha beta gamma." become "delta".
fn suggested() -> Result<(DocDocument, Value), String> {
    let mut doc = written(&["Alpha beta gamma."])?;
    select(&mut doc, &body(), &[0], 6, 10)?;
    let made = run(&mut doc, "comment.add", json!({ "body": "A better word?", "author": ANN.0, "name": ANN.1, "suggest": { "text": "delta" } }))?;
    Ok((doc, made["id"].clone()))
}

fn suggestion_made() -> Result<DocDocument, String> {
    Ok(suggested()?.0)
}

/// An editor (Dee) accepts Ann's suggestion: Ann's tracked deletion and insertion.
fn suggestion_accepted() -> Result<DocDocument, String> {
    let (mut doc, thread) = suggested()?;
    doc.set_comment_identity(DEE.0, DEE.1);
    run(&mut doc, "comment.accept", json!({ "id": thread }))?;
    Ok(doc)
}

fn suggestion_rejected() -> Result<DocDocument, String> {
    let (mut doc, thread) = suggested()?;
    doc.set_comment_identity(DEE.0, DEE.1);
    run(&mut doc, "comment.reject", json!({ "id": thread }))?;
    Ok(doc)
}

// --- Samples and their check --------------------------------------------------------------------

/// What a thread list says that a `.docx` keeps: each thread's quote and resolved flag, and its
/// comments' names, texts, mentions and suggestions (a principal id is not kept in a `.docx`, an
/// author's nor a mentioned person's: a mention keeps its name and place; ids are a session's own),
/// sorted.
pub fn summary(doc: &mut DocDocument) -> Result<Vec<Value>, String> {
    let mut list: Vec<Value> = threads(doc)?
        .iter()
        .map(|t| {
            let comments: Vec<Value> = t["comments"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let mentions: Vec<Value> = c["mentions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|m| json!({ "name": m["name"], "start": m["start"], "length": m["length"] }))
                        .collect();
                    json!({ "name": c["name"], "body": c["body"], "mentions": mentions, "suggest": c["suggest"] })
                })
                .collect();
            json!({ "quote": t["anchor"]["quote"], "resolved": t["resolved"], "comments": comments })
        })
        .collect();
    list.sort_by_key(Value::to_string);
    Ok(list)
}

/// A scenario's document saved as a `.docx`, and its threads as they were before the save.
pub fn sample(scenario: &Scenario) -> Result<(Vec<u8>, Vec<Value>), String> {
    let mut doc = (scenario.make)()?;
    let before = summary(&mut doc)?;
    let comments: usize = before.iter().map(|t| t["comments"].as_array().map_or(0, Vec::len)).sum();
    if before.len() != scenario.threads || comments != scenario.comments {
        return Err(format!(
            "{}: {} threads and {comments} comments, not {} and {}",
            scenario.name,
            before.len(),
            scenario.threads,
            scenario.comments
        ));
    }
    let bytes = doc.save(Some(&format!("{}.docx", scenario.name)))?;
    Ok((bytes, before))
}

/// `bytes`, opened again, list the threads `before` says.
pub fn reopens(name: &str, bytes: &[u8], before: &[Value]) -> Result<(), String> {
    let mut doc = DocDocument::open(name, bytes)?;
    let after = summary(&mut doc)?;
    if after != before {
        return Err(format!("{name}: reopened, the threads differ\n  before: {}\n  after:  {}", Value::from(before.to_vec()), Value::from(after)));
    }
    Ok(())
}

/// A file opened, given one new reply on its first thread (none when it has no thread), and
/// saved; the saved bytes and the threads before the save.
pub fn round_trip(name: &str, bytes: &[u8]) -> Result<(Vec<u8>, Vec<Value>), String> {
    let mut doc = DocDocument::open(name, bytes)?;
    doc.set_comment_identity(SAMPLES.0, SAMPLES.1);
    if let Some(first) = threads(&mut doc)?.first() {
        run(&mut doc, "comment.reply", json!({ "id": first["id"], "body": "A reply added by Kition Doc." }))?;
    }
    let before = summary(&mut doc)?;
    Ok((doc.save(Some(name))?, before))
}
