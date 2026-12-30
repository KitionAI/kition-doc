//! What an agent's edit leaves alone: the text it writes stays as it wrote it, and what it did not
//! name stays as it was.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Origin;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit::tools::{KitTools, ToolMods};
use serde_json::{Value, json};

fn agent(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute_as(command, params.clone(), &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// The body's blocks as `doc_inspect` lists them.
fn blocks(doc: &DocDocument) -> Vec<Value> {
    doc.inspect().unwrap()["blocks"].as_array().unwrap().clone()
}

fn ids(doc: &DocDocument) -> Vec<String> {
    blocks(doc).iter().map(|block| block["id"].as_str().unwrap().to_owned()).collect()
}

fn texts(doc: &DocDocument) -> Vec<String> {
    blocks(doc).iter().map(|block| block["text"].as_str().unwrap_or_default().to_owned()).collect()
}

/// The body's paragraphs with the text of the fields in them, which [`texts`] leaves out.
fn texts_with_fields(doc: &mut DocDocument) -> Vec<String> {
    let inspect = doc.execute("file.inspect", json!({})).unwrap();
    inspect["blocks"].as_array().unwrap().iter().map(|block| block["text"].as_str().unwrap_or_default().to_owned()).collect()
}

/// Everything the file keeps of the body block at `index`: its text, formats and properties.
fn whole(doc: &mut DocDocument, index: usize) -> Value {
    doc.execute("file.paragraph", json!({ "path": [index] })).unwrap()
}

/// A document whose paragraphs an agent wrote one after another.
fn written(paragraphs: &[&str]) -> DocDocument {
    let mut doc = DocDocument::create("Agent.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": paragraphs[0] })).unwrap();
    for text in &paragraphs[1..] {
        let last = ids(&doc).pop().unwrap();
        agent(&mut doc, "paragraph.insert", json!({ "after": last, "text": text }));
    }
    doc
}

fn caret(id: &str, off: usize) -> Value {
    json!({ "anchor": { "para": id, "off": off }, "focus": { "para": id, "off": off } })
}

/// AutoCorrect finishes the word a person typed before Enter. `paragraph.insert` is not typing:
/// the paragraph it goes after, and the text it is given, stay as they are.
#[test]
fn an_inserted_paragraph_leaves_the_last_word_before_it() {
    let words = ["npm", "see teh", "Copyright (c)", "wait...", "www.example.org", "the 1st"];
    let mut doc = written(&words);
    assert_eq!(texts(&doc), words);
    for (index, id) in ids(&doc).into_iter().enumerate().collect::<Vec<_>>().into_iter().rev() {
        let before = whole(&mut doc, index);
        agent(&mut doc, "paragraph.insert", json!({ "after": id, "text": "\"" }));
        assert_eq!(whole(&mut doc, index), before, "{} changed", words[index]);
        assert_eq!(texts(&doc)[index + 1], "\"", "the text given is written as it is");
    }
    doc.execute("paragraph.text", json!({ "index": 0, "text": "'" })).unwrap();
    assert_eq!(texts(&doc)[0], "'");
}

/// Nor is an agent's text at a caret: a space, a mark or a new paragraph after a word corrects
/// nothing. A person's does.
#[test]
fn an_agents_text_at_a_caret_is_written_as_it_is() {
    for mark in [" ", ".", "\"", "'"] {
        let mut doc = written(&["see teh"]);
        let id = ids(&doc)[0].clone();
        agent(&mut doc, "select.range", caret(&id, 7));
        agent(&mut doc, "text.insert", json!({ "text": mark }));
        assert_eq!(texts(&doc)[0], format!("see teh{mark}"));
    }
    let mut doc = written(&["wait..."]);
    let id = ids(&doc)[0].clone();
    agent(&mut doc, "select.range", caret(&id, 7));
    agent(&mut doc, "text.newParagraph", json!({}));
    assert_eq!(texts(&doc), ["wait...", ""]);

    let mut doc = DocDocument::create("Person.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "see teh" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    assert_eq!(texts(&doc)[0], "see the", "a person's Enter finishes the word");
}

/// The text of the document's header or footer, a line for each paragraph (a page number is 1).
fn part(doc: &mut DocDocument, kind: &str) -> Vec<String> {
    let inspect = doc.execute("file.inspect", json!({})).unwrap();
    let parts: Vec<&Value> = inspect["parts"].as_array().unwrap().iter().filter(|part| part["kind"] == json!(kind)).collect();
    assert_eq!(parts.len(), 1, "one {kind}: {inspect}");
    parts[0]["text"].as_str().unwrap().lines().map(str::to_owned).collect()
}

/// A page number at the top or bottom of the page keeps what the header or footer says: it goes on
/// a line of its own, aligned as asked, and a second one takes the first one's place. An agent's
/// call and the editor's button run the same command.
#[test]
fn a_page_number_keeps_the_text_of_the_header_or_footer() {
    for (kind, insert, position) in [("footer", "footer.insert", "bottom"), ("header", "header.insert", "top")] {
        for by_agent in [true, false] {
            let run = |doc: &mut DocDocument, command: &str, params: Value| {
                if by_agent { agent(doc, command, params) } else { doc.execute(command, params).unwrap() }
            };
            let number = |align: &str| json!({ "position": position, "align": align });
            let mut doc = written(&["Body text"]);
            run(&mut doc, insert, json!({ "text": "Internal draft" }));
            let story = json!({ "part": run(&mut doc, "pageNumber.insert", number("right"))["story"] });
            assert_eq!(part(&mut doc, kind), ["Internal draft", "1"], "{kind}: the text stays, the number after it");
            let align = |doc: &mut DocDocument, line: usize| {
                doc.execute("file.paragraph", json!({ "path": [line], "story": story })).unwrap()["paragraph"]["props"]["align"].clone()
            };
            assert_eq!(align(&mut doc, 1), "right");
            assert_ne!(align(&mut doc, 0), "right", "the text keeps its alignment");
            // A number there already is replaced, not added to.
            run(&mut doc, "pageNumber.insert", number("center"));
            assert_eq!(part(&mut doc, kind), ["Internal draft", "1"], "{kind}: one number");
            assert_eq!(align(&mut doc, 1), "center");
            run(&mut doc, "pageNumber.insert", json!({ "position": position, "format": "x of y" }));
            assert_eq!(part(&mut doc, kind), ["Internal draft", "Page 1 of 1"]);
            run(&mut doc, "pageNumber.insert", number("center"));
            assert_eq!(part(&mut doc, kind), ["Internal draft", "1"], "the words of Page X of Y go with it");

            // In an empty header or footer the number is all there is, also the second time.
            let mut doc = written(&["Body text"]);
            run(&mut doc, "pageNumber.insert", number("center"));
            run(&mut doc, "pageNumber.insert", number("center"));
            assert_eq!(part(&mut doc, kind), ["1"], "{kind}: number after number");
        }
    }
}

/// A number written among other words is replaced where it is, and the words stay.
#[test]
fn a_page_number_among_words_is_replaced_in_place() {
    let mut doc = written(&["Body text"]);
    doc.execute("footer.insert", json!({ "text": "Draft, page " })).unwrap();
    doc.execute("caret.docEnd", json!({})).unwrap();
    doc.execute("pageNumber.insert", json!({ "position": "current" })).unwrap();
    doc.execute("text.insert", json!({ "text": " (confidential)" })).unwrap();
    assert_eq!(part(&mut doc, "footer"), ["Draft, page 1 (confidential)"]);
    doc.execute("header.close", json!({})).unwrap();
    agent(&mut doc, "pageNumber.insert", json!({ "position": "bottom", "align": "right" }));
    assert_eq!(part(&mut doc, "footer"), ["Draft, page 1 (confidential)"]);
}

/// The selection from `a` in the first paragraph to `b` in the paragraph at `last`.
fn range(doc: &DocDocument, a: usize, last: usize, b: usize) -> Value {
    let ids = ids(doc);
    json!({ "anchor": { "para": ids[0], "off": a }, "focus": { "para": ids[last], "off": b } })
}

/// A citation says where the selected text is from: it goes after the text and takes none of it,
/// within a paragraph and across two, for an agent's call and for the editor's button.
#[test]
fn a_citation_keeps_the_text_it_cites() {
    let source = json!({ "author": "Chen, Mei", "title": "Shared Spaces", "year": "2021" });
    for by_agent in [true, false] {
        for (last, off, expected) in
            [(0, 15, ["first: original(Chen, 2021) must stay.", "Second line."]), (1, 6, ["first: original must stay.", "Second(Chen, 2021) line."])]
        {
            let mut doc = written(&["first: original must stay.", "Second line."]);
            let selection = range(&doc, 7, last, off);
            for (command, params) in [("select.range", selection), ("citation.insert", json!({ "source": source }))] {
                if by_agent {
                    agent(&mut doc, command, params);
                } else {
                    doc.execute(command, params).unwrap();
                }
            }
            assert_eq!(texts_with_fields(&mut doc), expected, "the citation stands after the text");
            assert_eq!(texts(&doc), ["first: original must stay.", "Second line."], "the text stays");
        }
    }
}

/// A note says something about the selected text: its reference goes after the text and takes none
/// of it, within a paragraph, across two and over whole paragraphs, for an agent's call and for the
/// editor's button.
#[test]
fn a_note_keeps_the_text_it_is_about() {
    // In the text, a reference is one character of its own.
    const REFERENCE: char = '\u{FFFC}';
    let words = ["first: original must stay.", "Second line."];
    for command in ["footnote.insert", "endnote.insert"] {
        for by_agent in [true, false] {
            for (first, last, off, reference_after) in [
                // A word, and a passage that ends in the next paragraph.
                (7, 0, 15, (0, "first: original")),
                (7, 1, 6, (1, "Second")),
                // A whole paragraph, as `select.paragraph` selects it: up to the next one's start.
                (0, 1, 0, (0, "first: original must stay.")),
            ] {
                let mut doc = written(&words);
                let selection = range(&doc, first, last, off);
                for (command, params) in [("select.range", selection), (command, json!({ "text": "note" }))] {
                    if by_agent {
                        agent(&mut doc, command, params);
                    } else {
                        doc.execute(command, params).unwrap();
                    }
                }
                assert_eq!(texts(&doc), words, "{command}: the text stays");
                let (paragraph, before) = reference_after;
                let text = whole(&mut doc, paragraph)["paragraph"]["text"].as_str().unwrap().to_owned();
                assert_eq!(text.split_once(REFERENCE).map(|(left, _)| left), Some(before), "{command}: {text}");
            }
        }
    }
}

/// The number of the list the body block at `index` is in, 0 without one.
fn list(doc: &mut DocDocument, index: usize) -> u64 {
    whole(doc, index)["paragraph"]["props"]["numbering"]["list"].as_u64().unwrap_or(0)
}

/// The first two levels' formats and texts of the list `id`.
fn looks(doc: &mut DocDocument, id: u64) -> Vec<(String, String)> {
    let answer = doc.execute("list.get", json!({ "list": id })).unwrap();
    let text = |level: &Value, member: &str| level[member].as_str().unwrap().to_owned();
    answer["levels"].as_array().unwrap()[..2].iter().map(|level| (text(level, "format"), text(level, "text"))).collect()
}

/// A paragraph inserted after a list item is in its list already: asking for the list again keeps
/// it, and only `off: true` takes it off.
#[test]
fn a_list_made_one_paragraph_at_a_time_keeps_every_item() {
    for command in ["paragraph.bullets", "paragraph.numbering", "paragraph.multilevel"] {
        for params in [json!({}), json!({ "off": false })] {
            let mut doc = written(&["Intro"]);
            for text in ["one", "two", "three", "four"] {
                let last = ids(&doc).pop().unwrap();
                agent(&mut doc, "paragraph.insert", json!({ "after": last, "text": text }));
                let new = ids(&doc).pop().unwrap();
                agent(&mut doc, "select.range", caret(&new, 0));
                agent(&mut doc, command, params.clone());
            }
            assert_eq!(texts(&doc), ["Intro", "one", "two", "three", "four"]);
            let first = list(&mut doc, 1);
            assert_ne!(first, 0, "{command}");
            let lists: Vec<u64> = (0..5).map(|index| list(&mut doc, index)).collect();
            assert_eq!(lists, [0, first, first, first, first], "{command} {params}");
            // Again changes nothing; `off: true` takes it off that paragraph alone.
            let before = whole(&mut doc, 4);
            agent(&mut doc, command, params.clone());
            assert_eq!(whole(&mut doc, 4), before, "{command} {params}");
            agent(&mut doc, command, json!({ "off": true }));
            assert_eq!([list(&mut doc, 3), list(&mut doc, 4)], [first, 0], "{command}");
        }
    }
}

/// Another kind of list is made, not taken for the one there, though the text of its number is the
/// same (`1.` and `i.` are both `%1.`) or its first level is (`1.` and `1.1.`).
#[test]
fn a_list_takes_the_kind_it_is_given() {
    let mut doc = written(&["one"]);
    let id = ids(&doc).pop().unwrap();
    agent(&mut doc, "select.range", caret(&id, 0));
    for (command, params, expected) in [
        ("paragraph.numbering", json!({}), [("decimal", "%1."), ("lowerLetter", "%2.")]),
        ("paragraph.numbering", json!({ "kind": "lowerRoman" }), [("lowerRoman", "%1."), ("lowerLetter", "%2.")]),
        ("paragraph.numbering", json!({ "kind": "numbered" }), [("decimal", "%1."), ("lowerLetter", "%2.")]),
        ("paragraph.multilevel", json!({ "kind": "legal" }), [("decimal", "%1."), ("decimal", "%1.%2.")]),
        ("paragraph.bullets", json!({ "kind": "\u{25aa}" }), [("bullet", "\u{25aa}"), ("bullet", "\u{25cb}")]),
        ("paragraph.bullets", json!({ "kind": "bullet" }), [("bullet", "\u{2022}"), ("bullet", "\u{25cb}")]),
    ] {
        agent(&mut doc, command, params.clone());
        let id = list(&mut doc, 0);
        assert_ne!(id, 0, "{command} {params}");
        let found = looks(&mut doc, id);
        assert_eq!(found, expected.map(|(format, text)| (format.to_owned(), text.to_owned())), "{command} {params}");
    }
}

/// A kind the command does not make is refused with the ones it makes, for a person as for an agent,
/// and nothing changes: the default list was made, and answered as done. So is a number format Doc
/// does not draw, which became 1, 2, 3.
#[test]
fn a_list_kind_or_number_format_there_is_not_is_refused() {
    let numbers = "numbered, numberedParen, upperLetter, lowerLetter, lowerRoman, outline";
    for (command, params, takes) in [
        ("paragraph.bullets", json!({ "kind": "square" }), "bullet, or a single bullet character"),
        ("paragraph.bullets", json!({ "kind": "numbered" }), "bullet, or a single bullet character"),
        ("paragraph.numbering", json!({ "kind": "decimal" }), numbers),
        ("paragraph.numbering", json!({ "kind": "\u{2022}" }), numbers),
        ("paragraph.multilevel", json!({ "kind": "numbered" }), "legal, outline"),
        ("paragraph.multilevel", json!({ "kind": "bullets", "off": true }), "legal, outline"),
        ("paragraph.defineBullet", json!({ "char": "->" }), "one character"),
        ("paragraph.defineNumber", json!({ "format": "hebrew2" }), "decimal, upperRoman"),
        ("footnote.options", json!({ "footnoteFormat": "lowerRoman", "endnoteFormat": "hebrew2" }), "decimal, upperRoman"),
    ] {
        let mut doc = written(&["one"]);
        let id = ids(&doc).pop().unwrap();
        agent(&mut doc, "select.range", caret(&id, 0));
        let state = |doc: &mut DocDocument| (whole(doc, 0), doc.execute("footnote.options", json!({})).unwrap());
        let before = state(&mut doc);
        let given = params.as_object().unwrap().values().find_map(|value| value.as_str().filter(|value| *value != "lowerRoman")).unwrap();
        let answers =
            [doc.execute(command, params.clone()), doc.execute_as(command, params.clone(), &Origin::agent("agent:test"))].map(Result::unwrap_err);
        for refused in answers {
            let named = takes.split(", ").all(|word| refused.contains(word));
            assert!(refused.contains(given) && named, "{command} {params}: {refused}");
        }
        assert_eq!(state(&mut doc), before, "{command} {params}");
    }
}

/// The editor's Bullets stays a switch: its key takes off the list the paragraphs are in, and the
/// ribbon and the menus ask the same question before they run the command.
#[test]
fn the_editors_list_buttons_are_switches() {
    let mut doc = written(&["one"]);
    let key = |doc: &mut DocDocument| doc.key("l", ToolMods { command: true, shift: true, ..ToolMods::default() }, 1.0).unwrap();
    assert!(!doc.list_chosen_again("paragraph.bullets", &json!({})));
    key(&mut doc);
    assert_ne!(list(&mut doc, 0), 0, "Cmd+Shift+L makes the list");
    for (command, params, again) in [
        ("paragraph.bullets", json!({}), true),
        ("paragraph.bullets", json!({ "kind": "\u{2022}" }), true),
        ("paragraph.bullets", json!({ "kind": "\u{25c6}" }), false),
        ("paragraph.bullets", json!({ "off": true }), false),
        ("paragraph.numbering", json!({}), false),
        ("format.bold", json!({}), false),
    ] {
        assert_eq!(doc.list_chosen_again(command, &params), again, "{command} {params}");
    }
    key(&mut doc);
    assert_eq!(list(&mut doc, 0), 0, "and takes it off");
}

/// Where the caret is, in the text or in a header or footer, is not the document's: the selection
/// put back after a step that wrote a header or footer is no edit.
#[test]
fn the_selection_put_back_from_a_header_or_footer_is_no_edit() {
    for (command, params) in [
        ("footer.insert", json!({ "text": "Internal draft" })),
        ("header.insert", json!({ "text": "Internal draft" })),
        ("pageNumber.insert", json!({ "position": "bottom" })),
        ("pageNumber.insert", json!({ "position": "top" })),
    ] {
        let mut doc = written(&["Body text"]);
        let person = doc.editor_state();
        agent(&mut doc, command, params);
        let now = (doc.revision(), doc.dirty(), doc.editor_state()["positions"] != person["positions"]);
        assert_eq!(now.2, command != "pageNumber.insert", "{command} goes into the part it writes");
        doc.restore_editor_state(&person).unwrap();
        assert_eq!((doc.revision(), doc.dirty()), (now.0, now.1), "{command}");
        assert_eq!(doc.editor_state()["positions"], person["positions"], "{command}");
    }
}

/// All that takes a place in a paragraph is in `objects`, a bookmark's ends too, so a position is
/// counted from what is read; a comment takes none, and a range in `on` is counted the same way.
#[test]
fn the_blocks_give_every_place_a_position_counts() {
    let mut doc = written(&["ABCDEFGHI"]);
    let id = ids(&doc)[0].clone();
    let select = |from: usize, to: usize| json!({ "anchor": { "para": id, "off": from }, "focus": { "para": id, "off": to } });
    agent(&mut doc, "comment.add", json!({ "anchor": { "ids": [id], "range": { "start": 0, "end": 3 } }, "body": "Which?" }));
    assert!(blocks(&doc)[0].get("objects").is_none(), "{}", blocks(&doc)[0]);
    doc.execute("select.range", select(3, 6)).unwrap();
    doc.execute("bookmark.insert", json!({ "name": "mark" })).unwrap();
    assert_eq!(blocks(&doc)[0]["objects"], json!([{ "off": 3, "kind": "bookmarkStart" }, { "off": 7, "kind": "bookmarkEnd" }]));
    agent(&mut doc, "select.range", select(8, 11));
    agent(&mut doc, "text.insert", json!({ "text": "xyz" }));
    assert_eq!(texts(&doc)[0], "ABCDEFxyz");
    agent(&mut doc, "select.range", select(4, 7));
    agent(&mut doc, "text.insert", json!({ "text": "-" }));
    assert_eq!(texts(&doc)[0], "ABC-xyz");
}

/// Each drawing and picture in `objects` has the id `drawing.describe` gives it, so of several in one
/// paragraph the one that is meant is cut and pasted elsewhere, and the others stay.
#[test]
fn the_objects_of_a_paragraph_are_told_apart_by_their_ids() {
    use base64::Engine as _;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(1, 1, image::Rgba([10, 0, 0, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    for moved in 0..4 {
        let mut doc = written(&["Four objects", "Elsewhere"]);
        let paragraphs = ids(&doc);
        let mut made = Vec::new();
        for width in [40, 50] {
            agent(&mut doc, "select.range", caret(&paragraphs[0], 0));
            let shape = json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "width": width, "height": 20 } });
            made.push(agent(&mut doc, "drawing.insert", shape)["id"].clone());
        }
        for width in [60, 70] {
            doc.execute("select.range", caret(&paragraphs[0], 0)).unwrap();
            made.push(doc.execute("image.insert", json!({ "data": png, "width": width })).unwrap()["id"].clone());
        }
        let listed = |doc: &DocDocument, block: usize| blocks(doc)[block]["objects"].as_array().cloned().unwrap_or_default();
        let ids_of = |objects: &[Value]| objects.iter().map(|object| object["id"].clone()).collect::<Vec<_>>();
        let described = |doc: &mut DocDocument, id: &Value| {
            let answer = agent(doc, "drawing.describe", json!({ "ids": [id] }));
            (answer["objects"][0]["kind"].clone(), answer["objects"][0]["frame"]["width"].clone())
        };
        let before = listed(&doc, 0);
        assert_eq!(before.len(), 4, "{before:?}");
        for id in &made {
            let of_id = before.iter().find(|object| object["id"] == *id).unwrap_or_else(|| panic!("{id}: {before:?}"));
            let kind = if of_id["kind"] == "image" { "picture" } else { "shape" };
            assert_eq!(described(&mut doc, id).0, kind);
        }

        let what = described(&mut doc, &made[moved]);
        let off = before.iter().find(|object| object["id"] == made[moved]).unwrap()["off"].as_u64().unwrap();
        let on_it = json!({ "anchor": { "para": paragraphs[0], "off": off }, "focus": { "para": paragraphs[0], "off": off + 1 } });
        agent(&mut doc, "select.range", on_it);
        agent(&mut doc, "edit.cut", json!({}));
        agent(&mut doc, "select.range", caret(&paragraphs[1], 0));
        agent(&mut doc, "edit.paste", json!({}));
        let stay: Vec<Value> = ids_of(&before).into_iter().filter(|id| *id != made[moved]).collect();
        assert_eq!(ids_of(&listed(&doc, 0)), stay);
        let there = ids_of(&listed(&doc, 1));
        assert_eq!(there.len(), 1);
        assert_eq!(described(&mut doc, &there[0]), what);
        assert_eq!(texts(&doc), ["Four objects", "Elsewhere"]);
    }
}

/// The blocks' `text` is a paragraph's own characters. What a reader sees besides is in `objects`,
/// each with the place it takes in the text, as a position counts it.
#[test]
fn the_blocks_say_what_the_fields_in_them_show() {
    let mut doc = written(&["Said before.", "Page  and a formula.", "plain"]);
    let ids = ids(&doc);
    let last = json!({ "anchor": { "para": ids[2], "off": 5 }, "focus": { "para": ids[2], "off": 5 } });
    for (place, command, params) in [
        (range(&doc, 5, 0, 11), "citation.insert", json!({ "source": { "author": "Chen, Mei", "title": "Shared Spaces", "year": "2021" } })),
        (caret(&ids[1], 5), "field.insert", json!({ "code": "PAGE", "result": "7" })),
        (caret(&ids[1], 20), "equation.insert", json!({ "linear": "a+b", "edit": false })),
        (last, "table.insert", json!({ "cells": [["Total ", "x"]] })),
    ] {
        agent(&mut doc, "select.range", place);
        agent(&mut doc, command, params);
    }
    assert_eq!(texts(&doc)[..3], ["Said before.", "Page  and a formula.", "plain"]);
    let cell = blocks(&doc)[3]["cells"][0][0]["id"].as_str().unwrap().to_owned();
    agent(&mut doc, "select.range", caret(&cell, 6));
    agent(&mut doc, "field.insert", json!({ "code": "NUMPAGES", "result": "9" }));

    let blocks = blocks(&doc);
    assert_eq!(blocks[0]["objects"], json!([{ "off": 11, "kind": "field", "text": "(Chen, 2021)" }]));
    assert_eq!(blocks[1]["objects"], json!([{ "off": 5, "kind": "field", "text": "7" }, { "off": 20, "kind": "equation", "text": "a+b" }]));
    assert!(blocks[2].get("objects").is_none(), "{}", blocks[2]);
    assert_eq!(blocks[3]["cells"][0][0]["objects"], json!([{ "off": 6, "kind": "field", "text": "9" }]));
    assert!(blocks[3]["cells"][0][1].get("objects").is_none(), "{}", blocks[3]);
    // The places are positions: the text written at the one after the page number is after it.
    agent(&mut doc, "select.range", caret(&ids[1], 6));
    agent(&mut doc, "text.insert", json!({ "text": "of 9" }));
    assert_eq!(texts_with_fields(&mut doc)[1], "Page 7of 9 and a formulaa+b.");
}

/// A style the document has not is refused by every command that takes a style's name, naming the
/// command that lists the ones it has, and nothing changes. `paragraph.set` and `format.set` wrote
/// it, and `style.add` took Normal for it.
#[test]
fn a_style_the_document_has_not_is_refused() {
    let mut doc = written(&["Body."]);
    // In a table's cell, where the commands of a table run too.
    doc.execute("table.insert", json!({ "rows": 2, "columns": 2, "style": "Table Grid" })).unwrap();
    let state = |doc: &mut DocDocument| {
        let blocks = doc.execute("file.inspect", json!({ "text": true })).unwrap()["blocks"].clone();
        (blocks, doc.execute("style.list", json!({})).unwrap(), doc.execute("table.properties", json!({})).unwrap())
    };
    let before = state(&mut doc);
    for (command, params) in [
        ("paragraph.set", json!({ "props": { "style": "Nope", "align": "center" } })),
        ("format.set", json!({ "props": { "style": "Nope", "bold": true } })),
        ("paragraph.style", json!({ "style": "Nope" })),
        ("style.apply", json!({ "style": "Nope" })),
        ("format.charStyle", json!({ "style": "Nope" })),
        ("style.add", json!({ "name": "Mine", "basedOn": "Nope" })),
        ("style.set", json!({ "style": "Nope", "name": "Mine" })),
        ("style.set", json!({ "style": "Heading1", "name": "Mine", "next": "Nope" })),
        ("style.set", json!({ "style": "Heading1", "name": "Mine", "paragraph": { "style": "Nope" } })),
        ("style.updateToMatch", json!({ "style": "Nope" })),
        ("style.delete", json!({ "style": "Nope" })),
        ("style.setVisibility", json!({ "style": "Nope", "hidden": true })),
        ("style.addToGallery", json!({ "style": "Nope" })),
        ("list.define", json!({ "levels": [{}, { "style": "Nope" }] })),
        ("table.insert", json!({ "rows": 1, "columns": 1, "style": "Nope" })),
        // A style of another kind is no table style.
        ("table.insert", json!({ "rows": 1, "columns": 1, "style": "Heading1" })),
        ("table.style", json!({ "style": "Nope" })),
        ("table.newStyle", json!({ "name": "Mine", "basedOn": "Nope" })),
        ("table.setStyle", json!({ "style": "Nope", "name": "Mine" })),
        ("table.setStyle", json!({ "style": "TableGrid", "name": "Mine", "basedOn": "Nope" })),
        ("table.deleteStyle", json!({ "style": "Nope" })),
    ] {
        let Err(refused) = doc.execute(command, params.clone()) else { panic!("{command} {params} ran") };
        let named = refused.contains("style `Nope`") || refused.contains("style `Heading1`");
        assert!(named && refused.contains("style.manage"), "{command} {params}: {refused}");
        assert_eq!(state(&mut doc), before, "{command} {params}");
    }
    // An agent is told the same.
    let paragraph = ids(&doc).into_iter().find(|id| id.starts_with("para:")).unwrap();
    agent(&mut doc, "select.range", caret(&paragraph, 0));
    let refused = doc.execute_as("paragraph.set", json!({ "props": { "style": "Nope" } }), &Origin::agent("agent:test")).unwrap_err();
    assert!(refused.contains("no style `Nope`; style.manage lists the document's styles"), "{refused}");
}

/// A comment given an `anchor` has named where it goes, as one with `on` has: the thread is on the
/// anchored text, not on what a person has selected. It was refused, although the parameters offer
/// it. A comment that names no place still is.
#[test]
fn a_comments_anchor_names_where_it_goes() {
    let mut doc = written(&["Alpha beta.", "Gamma beta."]);
    let me = Origin::agent("agent:test");
    doc.execute("select.range", range(&doc, 0, 0, 5)).unwrap();
    // The state each of the agent's calls starts from: a person's.
    let person = doc.editor_state();
    let second = ids(&doc)[1].clone();
    agent(&mut doc, "select.range", json!({ "anchor": { "para": second, "off": 6 }, "focus": { "para": second, "off": 10 } }));
    let anchor = agent(&mut doc, "comment.anchor", json!({}));
    assert_eq!(anchor["quote"], "beta", "{anchor}");
    doc.restore_editor_state(&person).unwrap();
    let before = [whole(&mut doc, 0), whole(&mut doc, 1)];

    for nowhere in [json!({ "body": "Why?" }), json!({ "body": "Why?", "anchor": null })] {
        let refused = doc.execute_as("comment.add", nowhere.clone(), &me).unwrap_err();
        assert!(refused.contains("has not named where it acts") && refused.contains("`anchor`"), "{nowhere}: {refused}");
    }
    let on_the_anchor = json!({ "body": "Why?", "anchor": anchor });
    // It rests on the text the anchor is found in, every paragraph's.
    let under = doc.under("comment.add", &on_the_anchor).unwrap().unwrap_or_default();
    for id in ids(&doc) {
        let held = |premise: &kition_kit::Premise| premise.id == json!(id) && premise.fields == Some(vec!["text".to_owned()]);
        assert!(under.premises.iter().any(held), "{id}: {under:?}");
    }
    let made = agent(&mut doc, "comment.add", on_the_anchor);
    let threads = doc.execute("comment.list", json!({})).unwrap();
    assert_eq!(threads.as_array().map(Vec::len), Some(1), "{threads}");
    assert_eq!((&threads[0]["id"], &threads[0]["anchor"]["quote"]), (&made["id"], &json!("beta")), "{threads}");
    assert_eq!(whole(&mut doc, 0), before[0], "the first `beta` and the selected `Alpha` have no comment");
    assert_ne!(whole(&mut doc, 1), before[1], "the second `beta` has it");

    // An anchor's ids are not a paragraph's: it would be the first `beta`.
    let by_paragraph = json!({ "ids": [second], "quote": "beta" });
    for (command, params) in
        [("comment.add", json!({ "body": "Here", "anchor": by_paragraph })), ("comment.move", json!({ "id": made["id"], "anchor": by_paragraph }))]
    {
        let refused = doc.execute_as(command, params.clone(), &me).unwrap_err();
        assert!(refused.contains(&second) && refused.contains("comment.list") && refused.contains("`on`"), "{command} {params}: {refused}");
    }
    assert_eq!(doc.execute("comment.list", json!({})).unwrap(), threads);
}

/// Once the document has a KDM state, a reply names an anchor's paragraphs by the ids an agent reads.
/// The anchor given back so is the place it came from. It was refused, or its quote was found at its
/// first occurrence.
#[test]
fn an_anchor_given_back_is_the_place_it_came_from() {
    let mut doc = written(&["Alpha beta.", "Gamma beta.", "Delta beta."]);
    // A person's comment makes the document's KDM state.
    doc.execute("select.range", range(&doc, 0, 0, 5)).unwrap();
    doc.execute("comment.add", json!({ "body": "First" })).unwrap();
    doc.execute("select.range", range(&doc, 0, 0, 0)).unwrap();
    let person = doc.editor_state();
    let as_read = |doc: &DocDocument, reply: &Value| -> Value { serde_json::from_str(&doc.model_reply(&reply.to_string()).unwrap()).unwrap() };
    let beta_of = |doc: &mut DocDocument, index: usize| {
        let id = ids(doc)[index].clone();
        agent(doc, "select.range", json!({ "anchor": { "para": id, "off": 6 }, "focus": { "para": id, "off": 10 } }));
        let anchor = agent(doc, "comment.anchor", json!({}));
        doc.restore_editor_state(&person).unwrap();
        let anchor = as_read(doc, &anchor);
        assert_eq!((&anchor["ids"], &anchor["quote"]), (&json!([id]), &json!("beta")), "{anchor}");
        anchor
    };
    let second = beta_of(&mut doc, 1);
    let third = beta_of(&mut doc, 2);
    let at = |doc: &mut DocDocument, id: &Value| {
        let threads = agent(doc, "comment.list", json!({}));
        let thread =
            threads["threads"].as_array().unwrap().iter().find(|thread| thread["id"] == *id).unwrap_or_else(|| panic!("{id}: {threads}")).clone();
        as_read(doc, &thread)["anchor"].clone()
    };

    let made = agent(&mut doc, "comment.add", json!({ "body": "Why?", "anchor": second }));
    let listed = at(&mut doc, &made["id"]);
    assert_eq!((&listed["ids"], &listed["range"], &listed["quote"]), (&second["ids"], &second["range"], &json!("beta")), "{listed}");
    agent(&mut doc, "comment.move", json!({ "id": made["id"], "anchor": third }));
    assert_eq!(at(&mut doc, &made["id"])["ids"], third["ids"], "moved to the third paragraph's");
    agent(&mut doc, "comment.move", json!({ "id": made["id"], "anchor": listed }));
    assert_eq!(at(&mut doc, &made["id"])["ids"], second["ids"], "and back, as comment.list answered it");
}

/// A table is text of the document. Asked for as a drawing object, with a frame or without one and with
/// its cells or without them, it is refused, an agent told the call that makes one; nothing is put in.
#[test]
fn a_table_asked_for_as_a_drawing_is_refused() {
    let mut doc = written(&["Alpha beta."]);
    let id = ids(&doc)[0].clone();
    agent(&mut doc, "select.range", caret(&id, 5));
    let before = doc.save(None).unwrap();
    let (cells, frame) = (json!({ "cells": [["Region", "Sales"], ["North", "1.2M"]] }), json!({ "x": 72, "y": 300, "width": 200, "height": 60 }));
    for params in [
        json!({ "kind": "table" }),
        json!({ "kind": "table", "frame": frame }),
        json!({ "kind": "table", "table": cells }),
        json!({ "kind": "table", "table": cells, "frame": frame }),
    ] {
        let refused = doc.execute_as("drawing.insert", params.clone(), &Origin::agent("agent:test")).unwrap_err();
        assert!(refused.contains(r#"table.insert {"cells": "#), "{params}: {refused}");
        assert!(doc.execute_as("drawing.insert", params.clone(), &Origin::person("person:local")).is_err(), "{params}");
        assert!(doc.save(None).unwrap() == before, "{params}: the file changed");
    }
}

/// The place of a comment that is written, not read, is the text it says and no other: one with a
/// member an anchor does not have, half a range, or a range the paragraphs do not have is refused
/// with the form to write, by comment.add and comment.move, an agent's call and a person's.
#[test]
fn a_comments_place_written_wrong_is_refused() {
    let mut doc = written(&["Alpha beta.", "Gamma.", "Delta."]);
    let [first, second, third] = ids(&doc).try_into().unwrap();
    let thread =
        agent(&mut doc, "comment.add", json!({ "anchor": { "ids": [first], "range": { "start": 0, "end": 5 } }, "body": "Kept" }))["id"].clone();
    let threads = doc.execute("comment.list", json!({})).unwrap();
    for (anchor, why) in [
        (json!({ "ids": [first], "start": 0, "end": 2 }), "no `end`"),
        (json!({ "para": first, "start": 0, "end": 2 }), "no `end`"),
        (json!({ "ids": [first], "range": { "start": 24, "end": 30 } }), "has 11 characters"),
        (json!({ "ids": [first], "range": { "start": 0, "end": 12 } }), "has 11 characters"),
        (json!({ "ids": [first, second], "range": { "start": 0, "end": 19 } }), "has 18 characters"),
        (json!({ "ids": [first], "range": { "start": 5, "end": 5 } }), "the end is after the start"),
        (json!({ "ids": [first], "range": { "start": 5, "end": 2 } }), "the end is after the start"),
        (json!({ "ids": [first], "range": { "end": 2 } }), "`start`"),
        (json!({ "ids": [first], "range": { "start": 0 } }), "`end`"),
        (json!({ "ids": [second, first] }), "not the paragraph after"),
        (json!({ "ids": [first, third] }), "not the paragraph after"),
        (json!({ "ids": [] }), "names no paragraph"),
        (json!({ "ids": ["para:00000001"] }), "`para:00000001` is no paragraph"),
        (json!({ "range": { "start": 0, "end": 5 } }), "names no paragraph"),
    ] {
        for (command, params) in
            [("comment.add", json!({ "anchor": anchor, "body": "Where?" })), ("comment.move", json!({ "anchor": anchor, "id": thread }))]
        {
            for who in [Origin::agent("agent:test"), Origin::person("person:local")] {
                let Err(refused) = doc.execute_as(command, params.clone(), &who) else { panic!("{command} {anchor} ran") };
                assert!(refused.contains(why) && refused.contains(r#""range": {"start": 0, "end": 3}"#), "{command} {anchor}: {refused}");
                assert_eq!(doc.execute("comment.list", json!({})).unwrap(), threads, "{command} {anchor}");
            }
        }
    }
    // Written right, it is there: whole paragraphs, or characters of them, each end between two counted.
    let two = json!([first, second]);
    for (anchor, quote) in [
        (json!({ "ids": [first] }), "Alpha beta."),
        (json!({ "ids": [first], "range": { "start": 0, "end": 11 } }), "Alpha beta."),
        (json!({ "ids": [first], "range": { "start": 6, "end": 10 } }), "beta"),
        (json!({ "ids": two }), "Alpha beta.\nGamma."),
        (json!({ "ids": two, "range": { "start": 6, "end": 18 } }), "beta.\nGamma."),
        (json!({ "ids": two, "range": { "start": 12, "end": 17 } }), "Gamma"),
    ] {
        agent(&mut doc, "comment.move", json!({ "anchor": anchor, "id": thread }));
        assert_eq!(doc.execute("comment.list", json!({})).unwrap()[0]["anchor"]["quote"], quote, "{anchor}");
    }
}

/// An anchor comment.list or comment.anchor answered goes back whole after the text before its words
/// changed: they are found where they are now, though its range is past the end of the paragraph. Its
/// words gone as well, there is no such place.
#[test]
fn a_comments_place_given_back_later_is_found_by_its_words() {
    let mut doc = written(&["Alpha beta."]);
    let id = ids(&doc)[0].clone();
    let range = |from: usize, to: usize| json!({ "anchor": { "para": id, "off": from }, "focus": { "para": id, "off": to } });
    agent(&mut doc, "select.range", range(6, 10));
    let mut anchor = agent(&mut doc, "comment.anchor", json!({}));
    assert!(anchor["at"].is_object() && anchor["page"] == "page:1", "{anchor}");
    anchor["label"] = json!("Page 1");
    agent(&mut doc, "select.range", range(0, 6));
    agent(&mut doc, "text.delete", json!({}));
    let made = agent(&mut doc, "comment.add", json!({ "anchor": anchor, "body": "Why?" }));
    let listed = agent(&mut doc, "comment.list", json!({}))["threads"][0]["anchor"].clone();
    assert_eq!((&listed["quote"], &listed["range"]), (&json!("beta"), &json!({ "start": 0, "end": 4 })), "{listed}");
    agent(&mut doc, "comment.move", json!({ "anchor": listed, "id": made["id"] }));
    assert_eq!(agent(&mut doc, "comment.list", json!({}))["threads"][0]["anchor"], listed);
    // On an empty paragraph a comment has no words, and its anchor goes back too.
    agent(&mut doc, "paragraph.insert", json!({ "after": id, "text": "" }));
    let empty = ids(&doc)[1].clone();
    agent(&mut doc, "comment.move", json!({ "anchor": { "ids": [empty] }, "id": made["id"] }));
    let nowhere = agent(&mut doc, "comment.list", json!({}))["threads"][0]["anchor"].clone();
    assert!(nowhere.get("quote").is_none(), "{nowhere}");
    agent(&mut doc, "comment.move", json!({ "anchor": nowhere, "id": made["id"] }));
    assert_eq!(agent(&mut doc, "comment.list", json!({}))["threads"][0]["anchor"], nowhere);

    agent(&mut doc, "select.range", range(0, 5));
    agent(&mut doc, "text.insert", json!({ "text": "One." }));
    let refused = doc.execute_as("comment.move", json!({ "anchor": anchor, "id": made["id"] }), &Origin::agent("agent:test")).unwrap_err();
    assert!(refused.contains("does not have its `quote`") && refused.contains("has 4 characters"), "{refused}");
}

/// The page a new object goes to is its placement's. `page` beside it, which the command does not
/// read, is refused, and nothing is put in.
#[test]
fn a_new_object_takes_its_page_from_its_placement() {
    let mut doc = written(&["Alpha beta."]);
    let id = ids(&doc)[0].clone();
    agent(&mut doc, "select.range", caret(&id, 5));
    let kept = doc.execute("drawing.describe", json!({})).unwrap();
    for who in [Origin::agent("agent:test"), Origin::person("person:local")] {
        let refused = doc.execute_as("drawing.insert", json!({ "kind": "shape", "page": 2 }), &who).unwrap_err();
        assert!(refused.contains("no parameter `page`") && refused.contains("placement"), "{refused}");
        assert_eq!(doc.execute("drawing.describe", json!({})).unwrap(), kept);
    }
}

/// A document of two pages: "One." on the first and "Two." on the second.
fn two_pages() -> DocDocument {
    let mut doc = written(&["One."]);
    doc.execute("page.break", json!({})).unwrap();
    doc.execute("text.insert", json!({ "text": "Two." })).unwrap();
    doc
}

/// Ink is drawn and erased on a page the document has. Another is refused as `drawing.insert` refuses it,
/// by the id the call gave, and nothing is drawn or erased.
#[test]
fn ink_goes_on_a_page_the_document_has() {
    let mut doc = two_pages();
    let stroke = json!({ "tool": "pen", "color": { "rgb": "#C00000" }, "width": 2, "points": [[100, 100], [200, 100]] });
    let ink = |page: Value| json!({ "placement": { "page": page }, "strokes": [stroke] });
    let erase = |page: Value| json!({ "placement": { "page": page }, "path": [[150, 80], [150, 120]] });
    let point = |page: Value| json!({ "placement": { "page": page }, "x": 150, "y": 100 });
    agent(&mut doc, "drawing.ink", ink(json!("page:2")));
    let kept = doc.execute("drawing.describe", json!({})).unwrap();
    for who in [Origin::agent("agent:test"), Origin::person("person:local")] {
        for (page, why) in [
            (json!("page:99"), "`placement.page` is page:99, and the document's last page is page:2"),
            (json!("page:3"), "`placement.page` is page:3, and the document's last page is page:2"),
            (json!("page:0"), "page:<n>"),
        ] {
            let insert = json!({ "kind": "shape", "placement": { "page": page } });
            for (command, params) in [
                ("drawing.insert", insert),
                ("drawing.ink", ink(page.clone())),
                ("drawing.erase", erase(page.clone())),
                ("drawing.erase", point(page.clone())),
            ] {
                let refused = doc.execute_as(command, params.clone(), &who).map_or_else(|error| error, |made| panic!("{command} {params}: {made}"));
                assert!(refused.contains(command) && refused.contains(why), "{command} {params}: {refused}");
                assert_eq!(doc.execute("drawing.describe", json!({})).unwrap(), kept, "{command} {params}");
            }
        }
    }
    // The editor names the page it draws on by its place, from 0.
    let person = Origin::person("person:local");
    let refused = doc.execute_as("drawing.erase", json!({ "page": 2, "x": 150, "y": 100 }), &person).unwrap_err();
    assert!(refused.contains("no page 2"), "{refused}");
    assert_eq!(agent(&mut doc, "drawing.erase", erase(json!("page:1")))["erased"], 0);
    assert_eq!(agent(&mut doc, "drawing.erase", erase(json!("page:2")))["erased"], 1);
}

/// The page of an object in the document is that of its character in the text: a placement with another
/// page is refused with the way to take it there, and changes nothing, its wrap neither. One that names
/// the page the object is on, or none, is for the wrap alone.
#[test]
fn an_object_is_not_sent_to_another_page_by_its_placement() {
    for kind in ["shape", "textBox", "chart"] {
        let mut doc = two_pages();
        let frame = json!({ "x": 150, "y": 200, "width": 120, "height": 60 });
        let made = agent(&mut doc, "drawing.insert", json!({ "kind": kind, "frame": frame, "placement": { "page": "page:1", "wrap": "square" } }));
        let describe = |doc: &mut DocDocument| doc.execute("drawing.describe", json!({ "ids": [made["id"]] })).unwrap()["objects"][0].clone();
        let before = describe(&mut doc);
        assert_eq!((&before["placement"]["page"], &before["placement"]["wrap"]), (&json!("page:1"), &json!("square")), "{before}");
        for placement in
            [json!({ "page": "page:2" }), json!({ "page": "page:2", "wrap": "square" }), json!({ "page": "page:2", "wrap": "topAndBottom" })]
        {
            let params = json!({ "ids": [made["id"]], "placement": placement });
            let refused = doc.execute_as("drawing.format", params, &Origin::agent("agent:test"));
            let refused = refused.map_or_else(|error| error, |done| panic!("{kind} {placement}: {done}"));
            for word in ["placement.page", "edit.cut", "edit.paste", "doc_inspect"] {
                assert!(refused.contains(word), "{kind} {placement}: {refused}");
            }
            assert_eq!(describe(&mut doc), before, "{kind} {placement}");
        }
        for placement in [json!({ "wrap": "square" }), json!({ "page": "page:1", "wrap": "square" })] {
            agent(&mut doc, "drawing.format", json!({ "ids": [made["id"]], "placement": placement }));
            assert_eq!(describe(&mut doc), before, "{kind} {placement}");
        }
    }
}

/// A page that is none (a negative one, or one counted from 0 past the last), and a `page` beside another
/// `placement.page`, are refused, and no ink of the caret's page is drawn or erased. The same page
/// named both ways is that page.
#[test]
fn ink_stays_when_the_page_named_is_none_or_two() {
    let mut doc = two_pages();
    let person = Origin::person("person:local");
    let stroke = json!({ "tool": "pen", "color": { "rgb": "#C00000" }, "width": 2, "points": [[100, 100], [200, 100]] });
    for page in ["page:1", "page:2"] {
        agent(&mut doc, "drawing.ink", json!({ "placement": { "page": page }, "strokes": [stroke] }));
    }
    let kept = doc.execute("drawing.describe", json!({})).unwrap();
    for (page, placement) in [
        (json!(-1), Value::Null),
        (json!(99), Value::Null),
        (json!(-1), json!({ "page": "page:1" })),
        (json!(99), json!({ "page": "page:1" })),
        (json!(0), json!({ "page": "page:2" })),
        (json!(1), json!({ "page": "page:1" })),
    ] {
        for (command, mut params) in [
            ("drawing.ink", json!({ "strokes": [stroke] })),
            ("drawing.erase", json!({ "x": 150, "y": 100 })),
            ("drawing.erase", json!({ "path": [[150, 80], [150, 120]] })),
        ] {
            params["page"] = page.clone();
            if !placement.is_null() {
                params["placement"] = placement.clone();
            }
            let refused = doc.execute_as(command, params.clone(), &person).map_or_else(|error| error, |made| panic!("{command} {params}: {made}"));
            assert!(refused.contains("page"), "{command} {params}: {refused}");
            assert_eq!(doc.execute("drawing.describe", json!({})).unwrap(), kept, "{command} {params}");
        }
    }
    let both = json!({ "page": 0, "placement": { "page": "page:1" }, "x": 150, "y": 100 });
    assert_eq!(doc.execute_as("drawing.erase", both, &person).unwrap()["erased"], 1);
}

/// The words of an anchor do not mend what is wrong beside them: `ids` that name nothing, or not one
/// paragraph after the other, and a range the paragraphs do not have. The text itself, a comment's text
/// and a caret in the middle of words are no place for a comment either. An anchor given back whole still
/// finds its words where they went, though its paragraph is gone.
#[test]
fn a_comments_place_is_checked_before_its_words() {
    let mut doc = written(&["Say abc.", "Then abc again.", "Last."]);
    let [first, second, last] = [0, 1, 2].map(|i| ids(&doc)[i].clone());
    let who = [Origin::agent("agent:test"), Origin::person("person:local")];
    let thread = agent(&mut doc, "comment.add", json!({ "anchor": { "ids": [last] }, "body": "Why not?" }))["id"].clone();
    let threads = doc.execute("comment.list", json!({})).unwrap();
    let range = |start: usize, end: usize| json!({ "start": start, "end": end });
    // The comment's own text: its story is the document's first part.
    let in_comment = json!({ "story": { "part": 1 }, "path": [0], "off": 0 });
    let in_comment_end = json!({ "story": { "part": 1 }, "path": [0], "off": 3 });
    doc.execute("select.range", json!({ "anchor": in_comment, "focus": in_comment_end })).unwrap();
    let comments_words = doc.execute("comment.anchor", json!({})).unwrap();
    assert_eq!(comments_words["quote"], "Why", "{comments_words}");
    let refused = doc.execute("comment.add", json!({ "body": "On the selection" })).unwrap_err();
    assert!(refused.contains("not on a comment's"), "{refused}");
    for (anchor, why) in [
        (json!({ "ids": [], "range": range(0, 3), "quote": "abc" }), "names no paragraph"),
        (json!({ "ids": [], "range": range(0, 3), "quote": "abc", "page": "page:1" }), "names no paragraph"),
        (json!({ "range": range(0, 3), "quote": "abc" }), "names no paragraph"),
        (json!({ "ids": ["para:00000001"], "range": range(0, 3), "quote": "abc" }), "no paragraph of the document"),
        (json!({ "ids": [second, first], "range": range(5, 8), "quote": "abc" }), "not the paragraph after"),
        (json!({ "ids": [first], "range": range(4, 70), "quote": "abc" }), "has 8 characters"),
        (json!({ "ids": [first], "range": range(4, 7), "quote": "abc", "page": "garbage" }), "a page's id"),
        (json!({ "ids": ["doc:body"] }), "no paragraph of the document"),
        (json!({ "ids": ["doc:body"], "range": range(0, 3) }), "no paragraph of the document"),
        (json!({ "ids": ["doc:part:1"], "range": range(0, 1) }), "no paragraph of the document"),
        (json!({ "ids": ["doc:part:1"], "range": range(0, 1), "page": "page:1" }), "not on a comment's"),
        (comments_words, "not on a comment's"),
        (json!({ "ids": [first], "range": range(5, 5), "page": "garbage" }), "a page's id"),
        (json!({ "ids": [first], "range": range(5, 5), "page": "page:1" }), "the end is after the start"),
        (json!({ "ids": [first], "range": range(5, 5), "page": "page:1", "quote": "abc" }), "the end is after the start"),
    ] {
        for who in &who {
            for (command, params) in
                [("comment.add", json!({ "anchor": anchor, "body": "Here" })), ("comment.move", json!({ "anchor": anchor, "id": thread }))]
            {
                let refused = doc.execute_as(command, params, who).map_or_else(|error| error, |made| panic!("{command} {anchor}: {made}"));
                assert!(refused.contains(why), "{command} {anchor}: {refused}");
                assert_eq!(doc.execute("comment.list", json!({})).unwrap(), threads, "{command} {anchor}");
            }
        }
    }
    let to = |id: &str, from: usize, to: usize| json!({ "anchor": { "para": id, "off": from }, "focus": { "para": id, "off": to } });
    agent(&mut doc, "select.range", to(&second, 5, 14));
    let whole = agent(&mut doc, "comment.anchor", json!({}));
    assert_eq!(whole["quote"], "abc again", "{whole}");
    agent(&mut doc, "paragraph.insert", json!({ "after": last, "text": "Now abc again." }));
    agent(&mut doc, "select.range", to(&second, 0, 15));
    agent(&mut doc, "paragraph.delete", json!({}));
    let made = agent(&mut doc, "comment.add", json!({ "anchor": whole, "body": "Here" }));
    let listed = agent(&mut doc, "comment.list", json!({}))["threads"].clone();
    let listed = listed.as_array().unwrap().iter().find(|thread| thread["id"] == made["id"]).unwrap()["anchor"].clone();
    assert_eq!((&listed["range"], &listed["quote"]), (&range(4, 13), &json!("abc again")), "{listed}");
    assert_ne!(listed["ids"], whole["ids"], "{listed}");
}

/// Text goes where `text.move` says as `select.range` says a position: a paragraph by its id. An agent
/// names it no other way; a person's editor counts blocks too.
#[test]
fn text_goes_to_a_paragraph_named_by_its_id() {
    let mut doc = written(&["Alpha beta.", "Gamma.", "Delta."]);
    let [first, second] = [0, 1].map(|i| ids(&doc)[i].clone());
    let select = |doc: &mut DocDocument| {
        agent(doc, "select.range", json!({ "anchor": { "para": first, "off": 5 }, "focus": { "para": first, "off": 10 } }));
    };
    let before = texts(&doc);
    for to in [json!({ "block": 1, "off": 5 }), json!({ "story": "body", "path": [1], "off": 5 }), json!({ "para": second, "block": 1, "off": 5 })] {
        select(&mut doc);
        let refused = doc.execute_as("text.move", json!({ "to": to }), &Origin::agent("agent:test"));
        let refused = refused.map_or_else(|error| error, |done| panic!("{to}: {done}"));
        assert!(refused.contains("names its paragraph by id"), "{to}: {refused}");
        assert_eq!(texts(&doc), before, "{to}");
    }
    select(&mut doc);
    let refused = doc.execute_as("text.move", json!({ "to": { "para": "para:00000001", "off": 0 } }), &Origin::agent("agent:test")).unwrap_err();
    assert!(refused.contains("which the document does not have"), "{refused}");
    agent(&mut doc, "text.move", json!({ "to": { "para": second, "off": 5 } }));
    assert_eq!(texts(&doc), ["Alpha.", "Gamma beta.", "Delta."]);
    doc.execute("text.move", json!({ "to": { "block": 2, "off": 5 } })).unwrap();
    assert_eq!(texts(&doc), ["Alpha.", "Gamma.", "Delta beta."]);
    doc.execute("text.move", json!({ "to": { "para": first, "off": 5 }, "copy": true })).unwrap();
    assert_eq!(texts(&doc), ["Alpha beta.", "Gamma.", "Delta beta."]);
}
