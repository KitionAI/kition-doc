//! What a write rests on, each with one colleague change that must
//! refuse it and one unrelated change that must not. Another program really rewrites the file
//! between the agent's observation and its write. The body is [`TEXTS`].
use super::outside::{bold, bold_in, by_index, type_at};
use super::*;

fn insert_after(i: usize) -> Value {
    json!([{ "command": "paragraph.insert", "params": { "after": i, "text": "New" } }])
}

/// `paragraph.insert after` reads its paragraph's last word (Enter's AutoCorrect): another
/// program's `teh` typed at its end would be corrected by the agent's write, unseen.
#[tokio::test]
async fn para_insert_holds_what_autocorrect_reads_at_the_end() {
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&type_at(2, TEXTS[2].len(), " teh"));
    let error = f.run(Some(basis), insert_after(2)).await.unwrap_err();
    conflict(&error, "changed");
    assert_eq!(f.texts()[2], format!("{} teh", TEXTS[2]), "a refused write changes nothing");
    f.close().await;
    // Unrelated: formatting at its start.
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("select.range", json!({ "anchor": { "block": 2, "off": 0 }, "focus": { "block": 2, "off": 2 } })), ("format.italic", json!({}))]);
    f.run(Some(basis), insert_after(2)).await.unwrap();
    assert_eq!(f.texts()[3], "New");
    f.close().await;
}

/// The new paragraph's style is its style's `next`.
#[tokio::test]
async fn para_insert_holds_its_styles_next_and_not_another_style() {
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("style.set", json!({ "style": "Normal", "next": "Heading1" }))]);
    conflict(&f.run(Some(basis), insert_after(2)).await.unwrap_err(), "changed");
    f.close().await;
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("style.set", json!({ "style": "Heading2", "next": "Heading3" }))]);
    f.run(Some(basis), insert_after(2)).await.unwrap();
    f.close().await;
}

/// A caret the call names by the paragraph's id (here the start of the first paragraph) stays
/// on that paragraph when another program puts a paragraph above it; a step that names no
/// place is refused instead of acting on a caret the agent never saw.
#[tokio::test]
async fn a_caret_by_id_follows_its_paragraph_and_an_unnamed_place_is_refused() {
    let f = Fixture::new(Guard::Premise);
    let ids = f.blocks().await;
    let typed = json!([super::outside::by_id(&ids[0].0, 0, 0), { "command": "text.insert", "params": { "text": "X" } }]);
    let basis = f.basis().await;
    f.colleague(&[("paragraph.insert", json!({ "before": 0, "text": "Above" }))]);
    f.run(Some(basis), typed.clone()).await.unwrap();
    assert_eq!(f.texts()[..2], ["Above".to_owned(), format!("X{}", TEXTS[0])], "the paragraph the agent read");
    let input = json!({ "path": FILE, "steps": [{ "command": "text.insert", "params": { "text": "X" } }] });
    let refused = tools::call_as(&f.kits, "doc_run", &input, f.options, "test-agent").await;
    assert!(format!("{refused:?}").contains("has not named where it acts"), "{refused:?}");
    f.close().await;
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&type_at(3, 0, "Q "));
    f.run(Some(basis), typed).await.unwrap();
    assert_eq!(f.texts()[0], format!("X{}", TEXTS[0]));
    f.close().await;
}

/// A step after one that set the selection rests on that one, not on the selection the
/// call started with.
#[tokio::test]
async fn a_step_after_a_selection_rests_on_that_selection() {
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("paragraph.insert", json!({ "before": 0, "text": "Above" }))]);
    let ids = f.blocks().await;
    // Block 3 at basis is `Delta`, block 4 now; by id it is the same paragraph.
    f.run(Some(basis), json!([super::outside::by_id(&ids[4].0, 0, 5), bold()])).await.unwrap();
    assert!(bold_in(&f, 4));
    f.close().await;
}

/// A character command with `on` rests on the formats of the paragraph's characters,
/// not on which characters it has.
#[tokio::test]
async fn on_with_a_character_command_holds_the_formats_not_the_characters() {
    let f = Fixture::new(Guard::Premise);
    let ids = f.blocks().await;
    let basis = f.basis().await;
    f.colleague(&type_at(2, 6, "more "));
    f.run(Some(basis), json!([{ "command": "format.bold", "params": {}, "on": [ids[2].0] }])).await.unwrap();
    assert!(bold_in(&f, 2));
    f.close().await;
    // Related: a word of it bolded; the agent's toggle would now unbold it.
    let f = Fixture::new(Guard::Premise);
    let ids = f.blocks().await;
    let basis = f.basis().await;
    f.colleague(&[("select.range", json!({ "anchor": { "block": 2, "off": 0 }, "focus": { "block": 2, "off": 5 } })), ("format.bold", json!({}))]);
    conflict(&f.run(Some(basis), json!([{ "command": "format.bold", "params": {}, "on": [ids[2].0] }])).await.unwrap_err(), "changed");
    f.close().await;
}

/// A paragraph command with `on` rests on the paragraph's properties.
#[tokio::test]
async fn on_with_a_paragraph_command_holds_its_properties_not_its_text() {
    let centre = |id: &Value| json!([{ "command": "format.alignCenter", "params": {}, "on": [id] }]);
    let f = Fixture::new(Guard::Premise);
    let ids = f.blocks().await;
    let basis = f.basis().await;
    f.colleague(&type_at(2, 6, "more "));
    f.run(Some(basis), centre(&ids[2].0)).await.unwrap();
    f.close().await;
    let f = Fixture::new(Guard::Premise);
    let ids = f.blocks().await;
    let basis = f.basis().await;
    f.colleague(&[
        ("select.range", json!({ "anchor": { "block": 2, "off": 0 }, "focus": { "block": 2, "off": 0 } })),
        ("paragraph.indent", json!({})),
    ]);
    conflict(&f.run(Some(basis), centre(&ids[2].0)).await.unwrap_err(), "changed");
    f.close().await;
}

/// A 2x2 table at block 4 with text in every cell.
pub fn table_document() -> Vec<u8> {
    let mut doc = document();
    doc.execute("select.range", json!({ "anchor": { "block": 4, "off": 0 }, "focus": { "block": 4, "off": 0 } })).unwrap();
    doc.execute("table.insert", json!({ "rows": 2, "columns": 2 })).unwrap();
    for (r, c) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let at = json!({ "story": "body", "path": [4, r, c, 0], "off": 0 });
        doc.execute("select.range", json!({ "anchor": at, "focus": at })).unwrap();
        doc.execute("text.insert", json!({ "text": format!("Cell {r}{c}") })).unwrap();
    }
    doc.save(None).unwrap()
}

/// A write to a cell by its paragraph's id rests on that cell, not on the other cells' content;
/// a column put before it leaves the write on the same cell.
#[tokio::test]
async fn a_cell_by_id_holds_its_cell_not_the_other_cells() {
    let cell = |off: usize| json!({ "story": "body", "path": [4, 0, 1, 0], "off": off });
    let write = json!([{ "command": "select.range", "params": { "anchor": cell(0), "focus": cell(4) } }, bold()]);
    let colleague_cell = |c: usize| {
        let at = json!({ "story": "body", "path": [4, 0, c, 0], "off": 0 });
        vec![("select.range", json!({ "anchor": at, "focus": at })), ("text.insert", json!({ "text": "Z" }))]
    };
    let f = Fixture::with(Guard::Premise, &table_document());
    let basis = f.basis().await;
    f.colleague(&colleague_cell(0));
    f.run(Some(basis), write.clone()).await.unwrap();
    f.close().await;
    // A column put before the cell: the cell is now the third, and the write is on it.
    let f = Fixture::with(Guard::Premise, &table_document());
    let basis = f.basis().await;
    let at = json!({ "story": "body", "path": [4, 0, 0, 0], "off": 0 });
    f.colleague(&[("select.range", json!({ "anchor": at, "focus": at })), ("table.insertColumnLeft", json!({}))]);
    f.run(Some(basis), write).await.unwrap();
    let cell = f.disk().execute("file.paragraph", json!({ "path": [4, 0, 2, 0] })).unwrap();
    assert!(cell.to_string().contains("Cell 01") && cell.to_string().contains("\"bold\":true"), "{cell}");
    f.close().await;
}

/// A write naming a style rests on that style, not on every style.
#[tokio::test]
async fn a_style_by_name_holds_that_style_only() {
    let write = json!([by_index(1, 0, 0), { "command": "paragraph.style", "params": { "style": "Heading1" } }]);
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("style.set", json!({ "style": "Heading2", "next": "Heading3" }))]);
    f.run(Some(basis), write.clone()).await.unwrap();
    f.close().await;
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("style.set", json!({ "style": "Heading1", "next": "Heading3" }))]);
    conflict(&f.run(Some(basis), write).await.unwrap_err(), "changed");
    f.close().await;
}

/// The part number a story's first paragraph reading `text` has in `doc`, as positions name it.
fn part_reading(doc: &mut DocDocument, text: &str) -> Option<u64> {
    (1..20u64).find(|k| {
        doc.execute("file.paragraph", json!({ "path": [0], "story": { "part": k } }))
            .is_ok_and(|answer| answer["paragraph"]["text"].as_str().is_some_and(|t| t.contains(text)))
    })
}

/// The id of the first paragraph of the part whose text contains `text`.
fn part_paragraph(doc: &mut DocDocument, text: &str) -> Option<String> {
    let part = part_reading(doc, text)?;
    let answer = doc.execute("file.paragraph", json!({ "path": [0], "story": { "part": part } })).ok()?;
    answer["paragraph"]["props"]["paragraphId"].as_u64().map(|id| format!("para:{id:08X}"))
}

/// A header's, footer's or note's paragraph is named by its id, which follows it when another
/// program's save renumbers the parts: a text box (anchored in block 0) deleted, the footer
/// takes its number, and the agent's write still lands in the footer. A text box's text is its
/// drawing object's: written by `drawing.text`, which is refused once the text box is gone.
#[tokio::test]
async fn a_part_paragraph_by_id_follows_a_renumbering_and_a_deleted_text_box_refuses() {
    let mut doc = document();
    doc.execute("footer.insert", json!({ "text": "Footer words" })).unwrap();
    doc.execute("select.range", json!({ "anchor": { "block": 0, "off": 0 }, "focus": { "block": 0, "off": 0 } })).unwrap();
    let box_id = doc.execute("textBox.insert", json!({ "text": "Box words" })).unwrap()["id"].clone();
    let bytes = doc.save(None).unwrap();
    let mut opened = DocDocument::open(FILE, &bytes).unwrap();
    let part = part_reading(&mut opened, "Box words").unwrap();
    let footer = part_paragraph(&mut opened, "Footer words").unwrap();
    let in_footer = json!([
        { "command": "select.range", "params": { "anchor": { "para": footer, "off": 0 }, "focus": { "para": footer, "off": 0 } } },
        { "command": "text.insert", "params": { "text": "Mine " } }
    ]);
    let delete_box = [("select.range", json!({ "anchor": { "block": 0, "off": 0 }, "focus": { "block": 0, "off": 3 } })), ("text.delete", json!({}))];
    // The text box deleted: the footer takes its number, the write by id lands in the footer.
    let f = Fixture::with(Guard::Premise, &bytes);
    let basis = f.basis().await;
    f.colleague(&delete_box);
    assert_eq!(part_reading(&mut f.disk(), "Footer words"), Some(part), "the footer took the text box's number");
    f.run(Some(basis), in_footer.clone()).await.unwrap();
    assert!(part_reading(&mut f.disk(), "Mine Footer words").is_some());
    f.close().await;
    // The text box's own text, by its drawing object, after another program deleted it: refused.
    let f = Fixture::with(Guard::Premise, &bytes);
    let basis = f.basis().await;
    f.colleague(&delete_box);
    let text = json!({ "paragraphs": [{ "runs": [{ "text": "Mine" }] }] });
    let result =
        f.run(Some(basis), json!([{ "command": "drawing.text", "params": { "ids": [box_id.to_string().trim_matches('"')], "text": text } }])).await;
    assert!(result.is_err(), "{result:?}");
    assert_eq!(part_reading(&mut f.disk(), "Mine"), None, "a refused write changes nothing");
    f.close().await;
    // Unrelated: typing in the body after the anchor.
    let f = Fixture::with(Guard::Premise, &bytes);
    let basis = f.basis().await;
    f.colleague(&type_at(3, 0, "Q "));
    f.run(Some(basis), in_footer).await.unwrap();
    assert!(part_reading(&mut f.disk(), "Mine Footer words").is_some());
    f.close().await;
}

fn stroke(y: f64) -> Value {
    json!({ "tool": "pen", "color": { "rgb": "#000000" }, "width": 1.0, "points": [[100.0, y], [200.0, y]] })
}

/// An agent's ink names its page and its pen: the caret's page and the editor's current
/// pen are no part of what it observed.
#[tokio::test]
async fn ink_without_its_page_or_pen_is_refused_for_an_agent() {
    let f = Fixture::new(Guard::Premise);
    let no_page = f.run(None, json!([{ "command": "drawing.ink", "params": { "strokes": [stroke(300.0)] } }])).await.unwrap_err();
    assert!(no_page.to_string().contains("placement.page"), "{no_page}");
    let no_pen = f
        .run(
            None,
            json!([{ "command": "drawing.ink", "params": { "placement": { "page": "page:1" }, "strokes": [{ "points": [[1.0, 1.0], [9.0, 9.0]] }] } }]),
        )
        .await
        .unwrap_err();
    assert!(no_pen.to_string().contains("width"), "{no_pen}");
    f.run(None, json!([{ "command": "drawing.ink", "params": { "placement": { "page": "page:1" }, "strokes": [stroke(300.0)] } }])).await.unwrap();
    f.close().await;
}

/// An eraser path on a page rests on where every ink stroke is: another program's stroke
/// drawn under the path refuses it; typing elsewhere does not.
#[tokio::test]
async fn an_eraser_path_holds_the_strokes_it_could_take() {
    let erase = json!([{ "command": "drawing.erase", "params": { "placement": { "page": "page:1" }, "path": [[150.0, 290.0], [150.0, 410.0]] } }]);
    let ink = |y: f64| ("drawing.ink", json!({ "placement": { "page": "page:1" }, "strokes": [stroke(y)] }));
    let mut doc = document();
    doc.execute(ink(300.0).0, ink(300.0).1).unwrap();
    let bytes = doc.save(None).unwrap();
    let f = Fixture::with(Guard::Premise, &bytes);
    let basis = f.basis().await;
    f.colleague(&[ink(400.0)]);
    assert_eq!(f.run(Some(basis), erase.clone()).await.unwrap_err()["error"]["code"], "conflict");
    f.close().await;
    let f = Fixture::with(Guard::Premise, &bytes);
    let basis = f.basis().await;
    f.colleague(&type_at(3, 0, "Q "));
    let receipt = f.run(Some(basis), erase).await.unwrap();
    assert_eq!(receipt["completed"][0]["result"]["erased"], 1, "{receipt}");
    f.close().await;
}

/// An agent's write stamps the document as a save does (modified time, last modified
/// by, revision), and its receipt says so: the saved file holds what the receipt said, and the
/// next call finds nothing the agent was not told.
#[tokio::test]
async fn an_agents_write_carries_the_save_stamp_in_its_receipt() {
    let f = Fixture::new(Guard::Premise);
    let was =
        f.call("query", json!({ "objects": ["document"], "fields": ["properties"] })).await.unwrap()["objects"][0]["fields"]["properties"].clone();
    // The stamp's time is in whole seconds: the write comes in a later second than the fixture's
    // save, as a person's edit does, so its modified time is a new one.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let steps = json!([{ "command": "file.setAuthor", "params": { "name": "Avery" } }, by_index(1, 0, 4), bold()]);
    let receipt = f.run(Some(f.basis().await), steps).await.unwrap();
    let root = receipt["changes"]["changed"].as_array().unwrap().iter().find(|c| c["id"] == "document").cloned().unwrap_or_default();
    let fields: Vec<&str> = root["fields"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    assert!(fields.contains(&"properties.revision") && fields.contains(&"properties.modified"), "{receipt}");
    let reread = Fixture::with(Guard::Premise, &std::fs::read(f.root.join(FILE)).unwrap());
    let core =
        reread.call("query", json!({ "objects": ["document"], "fields": ["properties"] })).await.unwrap()["objects"][0]["fields"]["properties"]
            .clone();
    reread.close().await;
    assert_eq!(core["revision"].as_u64(), was["revision"].as_u64().map(|r| r + 1), "{core} {was}");
    assert!(!core["lastModifiedBy"].as_str().unwrap_or_default().is_empty(), "{core}");
    // The next write sees nothing it was not told.
    let next = f.run(Some(receipt["revision"].clone()), json!([by_index(2, 0, 4), bold()])).await.unwrap();
    assert!(next.get("others").is_none_or(Value::is_null), "{next}");
    f.close().await;
}

/// Every write rests on whether changes are tracked (typing and formatting become
/// revisions); not on another paragraph.
#[tokio::test]
async fn a_write_holds_whether_changes_are_tracked() {
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("change.track", json!({ "value": true }))]);
    conflict(&f.run(Some(basis), json!([by_index(1, 0, 4), bold()])).await.unwrap_err(), "changed");
    f.close().await;
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&type_at(3, 0, "Q "));
    f.run(Some(basis), json!([by_index(1, 0, 4), bold()])).await.unwrap();
    f.close().await;
}

/// A table command rests on the table the selection is in (its grid), not on a body
/// paragraph.
#[tokio::test]
async fn a_table_command_holds_its_table() {
    let cell = json!({ "story": "body", "path": [4, 1, 1, 0], "off": 0 });
    let write =
        json!([{ "command": "select.range", "params": { "anchor": cell, "focus": cell } }, { "command": "table.insertRowBelow", "params": {} }]);
    let f = Fixture::with(Guard::Premise, &table_document());
    let basis = f.basis().await;
    let at = json!({ "story": "body", "path": [4, 0, 0, 0], "off": 0 });
    f.colleague(&[("select.range", json!({ "anchor": at, "focus": at })), ("table.insertColumnLeft", json!({}))]);
    assert_eq!(f.run(Some(basis), write.clone()).await.unwrap_err()["error"]["code"], "conflict");
    f.close().await;
    let f = Fixture::with(Guard::Premise, &table_document());
    let basis = f.basis().await;
    f.colleague(&type_at(1, 0, "Q "));
    f.run(Some(basis), write).await.unwrap();
    f.close().await;
}

/// A theme change rewrites every style and the theme formatting of every run: it rests on
/// the document's content, not on its properties (title, author).
#[tokio::test]
async fn a_theme_change_holds_the_styles() {
    let write = json!([{ "command": "theme.fonts", "params": { "heading": "Georgia" } }]);
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("style.set", json!({ "style": "Heading1", "next": "Heading3" }))]);
    assert_eq!(f.run(Some(basis), write.clone()).await.unwrap_err()["error"]["code"], "conflict");
    f.close().await;
    let f = Fixture::new(Guard::Premise);
    let basis = f.basis().await;
    f.colleague(&[("file.properties", json!({ "set": { "title": "Another title" } }))]);
    f.run(Some(basis), write).await.unwrap();
    f.close().await;
}

/// The editor's commands these tests once ran as the agent are a person's now: an agent's call
/// of each is refused, naming the command an agent uses for that effect, and changes nothing.
#[tokio::test]
async fn the_editors_commands_are_refused_for_an_agent_naming_the_kept_one() {
    let f = Fixture::new(Guard::Premise);
    let before = std::fs::read(f.root.join(FILE)).unwrap();
    for command in [
        "format.bold",
        "format.italic",
        "format.underline",
        "format.strikethrough",
        "format.doubleStrikethrough",
        "format.allCaps",
        "format.smallCaps",
        "format.subscript",
        "format.superscript",
        "format.border",
        "format.fontName",
        "format.fontSize",
        "format.color",
        "format.highlight",
        "format.shading",
        "format.spacing",
        "format.hidden",
        "format.charStyle",
        "format.alignCenter",
        "format.justify",
        "paragraph.align",
        "paragraph.distribute",
        "paragraph.indents",
        "paragraph.indent",
        "paragraph.hangingIndent",
        "paragraph.lineSpacing",
        "paragraph.single",
        "paragraph.borders",
        "paragraph.tabs",
        "paragraph.style",
        "paragraph.text",
        "caret.set",
        "select.word",
        "select.addObject",
        "text.backspace",
        "page.margins",
        "page.size",
        "page.orientation",
        "page.verticalAlign",
        "page.differentFirstPage",
        "page.pageNumberFormat",
        "ink.stroke",
        "table.draw",
        "table.cellInsets",
        "equation.edit",
        "equation.enter",
        "equation.insertStructure",
        "edit.pasteText",
        "edit.pasteMerge",
        "arrange.group",
        "shape.outline",
    ] {
        let kept =
            kition_doc_kit::agent::kept_command(kition_doc_kit::agent::withheld(command).unwrap_or_else(|| panic!("{command} is not withheld")));
        let input = json!({ "path": FILE, "steps": [{ "command": command, "params": {} }] });
        let refused = tools::call_as(&f.kits, "doc_run", &input, f.options, "test-agent").await;
        let message = format!("{refused:?}");
        assert!(matches!(refused, Some(Err(_))) && message.contains(&format!("use {kept}")), "{command}: {message}");
    }
    assert_eq!(std::fs::read(f.root.join(FILE)).unwrap(), before, "a refused call changes nothing");
    f.close().await;
}

/// A range in a paragraph someone commented on is held, and written, where the agent read it: the
/// comment before it moves no offset.
#[tokio::test]
async fn a_range_after_a_comment_is_held_where_it_was_read() {
    for (typed_at, refused) in [(7, true), (14, false)] {
        let f = Fixture::new(Guard::Premise);
        let ids = f.blocks().await;
        f.colleague(&[
            ("select.range", json!({ "anchor": { "block": 3, "off": 0 }, "focus": { "block": 3, "off": 5 } })),
            ("comment.add", json!({ "body": "Which?", "name": "Bo" })),
        ]);
        let basis = f.basis().await;
        f.colleague(&type_at(3, typed_at, "Z"));
        // `seven` of `Delta seven eight`.
        let steps = json!([super::outside::by_id(&ids[3].0, 6, 11), { "command": "text.insert", "params": { "text": "7" } }]);
        match f.run(Some(basis), steps).await {
            Err(error) => {
                assert!(refused, "{error}");
                conflict(&error, "changed");
            }
            Ok(_) => {
                assert!(!refused);
                assert_eq!(f.texts()[3], "Delta 7 eiZght");
            }
        }
        f.close().await;
    }
}
