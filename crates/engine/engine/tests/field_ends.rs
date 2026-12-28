//! The ends of a field whose result is text of the document (a link, a cross-reference over two
//! paragraphs) show nothing: a phrase is found across one, and what is deleted or replaced across it
//! leaves the field around the rest of its result (`regressions/issue-text-across-a-field-end`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_doc::{CharProps, Document, InlineObject, Path, Pos, StoryRef};
use kition_doc_engine::{Selection, Session};
use serde_json::{Value, json};

const LINK: &str = "HYPERLINK \"https://example.com\"";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A document of `text`, where `[` and `]` are the ends of a link and `{` and `}` those of a
/// cross-reference.
fn session(text: &str) -> Session {
    let plain: String = text.chars().filter(|c| !"[]{}".contains(*c)).collect();
    let mut doc = Document::from_text(&plain);
    for (block, line) in text.split('\n').enumerate() {
        let mut off = 0;
        for c in line.chars() {
            let start = |instr: &str| InlineObject::FieldStart { instr: instr.into(), locked: false };
            let end = match c {
                '[' => start(LINK),
                '{' => start("REF two"),
                ']' | '}' => InlineObject::FieldEnd,
                _ => {
                    off += c.len_utf8();
                    continue;
                }
            };
            let p = doc.para_mut(StoryRef::Body, &Path::top(block)).unwrap();
            off = p.insert_object(off, end, &CharProps::default()).map(|()| off + '\u{FFFC}'.len_utf8()).unwrap();
        }
    }
    let mut s = Session::new(doc);
    s.doc.ensure_para_ids();
    s
}

/// The text with the ends of its whole fields, as [`session`] takes it.
fn marked(s: &Session) -> String {
    let ranges = s.doc.field_ranges(StoryRef::Body);
    let mut lines = Vec::new();
    for (block, b) in s.doc.body.iter().enumerate() {
        let p = b.as_para().unwrap();
        let line = p.text.char_indices().map(|(off, c)| {
            let at = Pos::body(block, off);
            let field = ranges.iter().find(|r| r.start == at || r.end == at);
            match field {
                Some(r) => match (r.instr == LINK, r.start == at) {
                    (true, true) => '[',
                    (true, false) => ']',
                    (false, true) => '{',
                    (false, false) => '}',
                },
                None if c == '\u{FFFC}' => '?',
                None => c,
            }
        });
        lines.push(line.collect::<String>());
    }
    lines.join("\n")
}

#[test]
fn a_phrase_is_found_across_the_end_of_a_field() {
    let mut s = session("Read [the works] now\nSee {one\nbeta}!");
    assert_eq!(marked(&s), "Read [the works] now\nSee {one\nbeta}!");
    for (text, options) in [
        ("works now", json!({})),
        ("Read the", json!({ "wholeWord": true })),
        ("beta!", json!({ "wholeWord": false })),
        ("See o.e", json!({ "regex": true })),
    ] {
        let mut params = options;
        params["text"] = json!(text);
        assert_eq!(run(&mut s, "edit.find", params)["count"], json!(1), "{text}");
    }
}

#[test]
fn a_replacement_across_the_end_of_a_field_leaves_the_field_around_the_rest() {
    for tracking in [false, true] {
        for (text, with, want) in [("works now", "plans", "Read [the plans]"), ("Read the", "See the", "See the[ works] now")] {
            let mut s = session("Read [the works] now");
            run(&mut s, "change.track", json!({ "value": tracking }));
            assert_eq!(run(&mut s, "edit.replace", json!({ "text": text, "replacement": with, "all": true }))["replaced"], json!(1));
            run(&mut s, "change.acceptAll", json!({}));
            assert_eq!(marked(&s), want, "tracking {tracking}: {text}");
        }
    }
}

/// The end of the field inside goes with nothing of the one around it: a link over three paragraphs
/// stays one when the paragraph where a cross-reference in it ends is deleted.
#[test]
fn a_field_around_another_one_stays_when_the_end_of_that_one_is_deleted() {
    for command in ["text.delete", "paragraph.delete"] {
        for tracking in [false, true] {
            let mut s = session("[{one\nbeta}\nlast]\nafter");
            run(&mut s, "change.track", json!({ "value": tracking }));
            let len = s.doc.para(StoryRef::Body, &Path::top(1)).unwrap().len();
            let focus = if command == "text.delete" { Pos::body(2, 0) } else { Pos::body(1, len) };
            s.sel = Selection { anchor: Pos::body(1, 0), focus };
            run(&mut s, command, json!({}));
            run(&mut s, "change.acceptAll", json!({}));
            let fields: Vec<(String, u32, u32)> =
                s.doc.field_ranges(StoryRef::Body).into_iter().map(|f| (f.instr, f.start.path.0[0], f.end.path.0[0])).collect();
            assert_eq!(fields.first(), Some(&(LINK.to_owned(), 0, 1)), "{command}, tracking {tracking}: {}", marked(&s));
            assert_eq!(s.doc.plain_text(StoryRef::Body), "one\nlast\nafter", "{command}, tracking {tracking}");
            assert!(!s.doc.has_unbalanced_field_ranges(), "{command}, tracking {tracking}: {}", marked(&s));
        }
    }
}

/// Where one field ends and the next one starts, both stay, and neither takes the other's end.
#[test]
fn a_deletion_from_one_field_into_the_next_keeps_both() {
    let mut s = session("[one] and {two}.");
    // From after "o" to before "wo".
    s.sel = Selection { anchor: Pos::body(0, 4), focus: Pos::body(0, 18) };
    assert_eq!(s.selected_text().replace('\u{FFFC}', ""), "ne and t");
    run(&mut s, "text.delete", json!({}));
    assert_eq!(marked(&s), "[o]{wo}.");
    run(&mut s, "text.insert", json!({ "text": "x" }));
    assert_eq!(marked(&s), "[ox]{wo}.");
}

/// A field with nothing left of its result goes, as before.
#[test]
fn a_field_goes_with_the_whole_of_its_result() {
    let mut s = session("Read [the works] now");
    s.sel = Selection { anchor: Pos::body(0, 8), focus: Pos::body(0, 20) };
    run(&mut s, "text.delete", json!({}));
    assert_eq!(s.doc.balance_field_ranges(), 1);
    assert_eq!(marked(&s), "Read  now");
}

#[test]
fn backspace_after_a_link_deletes_its_last_character() {
    for tracking in [false, true] {
        let mut s = session("See [link字]");
        run(&mut s, "change.track", json!({ "value": tracking }));
        let end = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().len();
        s.sel = Selection::caret(Pos::body(0, end));
        run(&mut s, "text.backspace", json!({}));
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!(marked(&s), "See [link]");
    }
}
