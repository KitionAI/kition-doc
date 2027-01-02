//! An equation the person works in (`equation_tool`): typed text, the keys and presses go into it, and
//! nothing typed after Insert › Equation takes its place (regressions/issue-typing-goes-into-the-equation).

use kition_doc_engine::doc::para::OBJ;
use kition_doc_engine::doc::{Path, StoryRef};
use kition_kit::tools::{PointerAction, PointerButton};

use super::*;

fn document() -> DocDocument {
    let mut doc = DocDocument::create("Equation.docx", 0, 0).unwrap();
    doc.set_editing(true);
    doc
}

/// What was typed, key by key, as the editor sends it.
fn typed(doc: &mut DocDocument, text: &str) {
    for c in text.chars() {
        KitTools::text(doc, &c.to_string(), 1.0).unwrap();
    }
}

fn key(doc: &mut DocDocument, name: &str) {
    doc.key(name, ToolMods::default(), 1.0).unwrap();
}

/// The body's equations in linear format.
fn equations(doc: &DocDocument) -> Vec<String> {
    doc.session
        .borrow()
        .doc
        .numbered()
        .into_iter()
        .filter_map(
            |(_, object)| if let kition_doc_engine::doc::InlineObject::Equation { linear, .. } = object { Some(linear.clone()) } else { None },
        )
        .collect()
}

/// How many nodes the body's first equation has at its top: a power typed is three (`x`, `^`, `2`) until
/// it is built up.
fn structures(doc: &DocDocument) -> usize {
    let session = doc.session.borrow();
    let objects = session.doc.numbered();
    let nodes = objects
        .iter()
        .find_map(|(_, object)| if let kition_doc_engine::doc::InlineObject::Equation { math, .. } = object { Some(math.nodes.len()) } else { None });
    nodes.unwrap_or_default()
}

/// The body's text, each equation as `#`.
fn text(doc: &DocDocument) -> String {
    let session = doc.session.borrow();
    let blocks = session.doc.body.iter();
    let lines: Vec<String> = blocks
        .filter_map(|block| if let kition_doc_engine::doc::Block::Para(para) = &**block { Some(para.text.replace(OBJ, "#")) } else { None })
        .collect();
    lines.join("\n")
}

fn caret(doc: &DocDocument) -> (f64, f64, f64) {
    let caret = doc.inspect().unwrap()["caret"].clone();
    (caret["x"].as_f64().unwrap(), caret["top"].as_f64().unwrap(), caret["height"].as_f64().unwrap())
}

fn pointer(doc: &mut DocDocument, action: PointerAction, (x, y): (f64, f64), clicks: u8, mods: ToolMods) {
    doc.pointer(&ToolPointer { action, x, y, mods, pressure: 1.0, zoom: 1.0, button: PointerButton::default(), clicks }).unwrap();
}

fn click(doc: &mut DocDocument, at: (f64, f64)) {
    pointer(doc, PointerAction::Down, at, 1, ToolMods::default());
    pointer(doc, PointerAction::Up, at, 1, ToolMods::default());
}

/// Typing an equation after Insert › Equation.
#[test]
fn what_is_typed_after_inserting_an_equation_is_the_equation() {
    let mut doc = document();
    typed(&mut doc, "Area ");
    doc.execute("equation.insert", json!({})).unwrap();
    typed(&mut doc, "x^2");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("Area #", vec!["x^2".to_owned()]));
    // A space builds it up, and is not typed.
    typed(&mut doc, " ");
    assert_eq!(equations(&doc), ["x^2"]);
    assert_eq!(structures(&doc), 1, "one built-up structure");
    typed(&mut doc, "+1");
    assert_eq!(equations(&doc), ["x^2+1"]);
    // Right at its end leaves it, and typing goes on as text after it.
    key(&mut doc, "ArrowRight");
    assert_eq!(doc.inspect().unwrap()["equation"], json!(false));
    typed(&mut doc, " units");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("Area # units", vec!["x^2+1".to_owned()]));
}

/// The editing keys and the caret's keys stay in the equation.
#[test]
fn the_keys_edit_the_equation_the_caret_is_in() {
    let mut doc = document();
    doc.execute("equation.insert", json!({})).unwrap();
    typed(&mut doc, "ab+12");
    key(&mut doc, "Backspace");
    key(&mut doc, "Home");
    key(&mut doc, "Delete");
    typed(&mut doc, "y");
    key(&mut doc, "End");
    typed(&mut doc, "3");
    key(&mut doc, "ArrowLeft");
    typed(&mut doc, "5");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("#", vec!["yb+153".to_owned()]));
    // By the word too: an equation is not deleted whole while the caret is in it.
    doc.key("Backspace", ToolMods { alt: true, ..ToolMods::default() }, 1.0).unwrap();
    assert_eq!(equations(&doc), ["yb+13"]);
    // Enter with nothing to build ends it and starts a paragraph.
    key(&mut doc, "Enter");
    typed(&mut doc, "next");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("#\nnext", vec!["yb+13".to_owned()]));
    // Left at its start leaves it before it.
    doc.execute("caret.docStart", json!({})).unwrap();
    key(&mut doc, "ArrowRight");
    assert_eq!(doc.inspect().unwrap()["equation"], json!(true), "the arrow goes into the equation it comes to");
    typed(&mut doc, "2");
    key(&mut doc, "Home");
    key(&mut doc, "ArrowLeft");
    typed(&mut doc, "So ");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("So #\nnext", vec!["2yb+13".to_owned()]));
}

/// The empty slots of a structure are filled one after another with Tab; the last Tab leaves it.
#[test]
fn tab_goes_from_slot_to_slot_of_a_structure() {
    let mut doc = document();
    doc.execute("equation.insertStructure", json!({ "id": "frac.stacked" })).unwrap();
    typed(&mut doc, "a");
    key(&mut doc, "Tab");
    typed(&mut doc, "b");
    key(&mut doc, "Tab");
    typed(&mut doc, " ok");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("# ok", vec!["a/b".to_owned()]));
    // Up and Down between the parts, and on to the next line where there is none.
    // It stands on a line of its own, and the arrow goes into it all the same.
    doc.execute("caret.docStart", json!({})).unwrap();
    key(&mut doc, "ArrowRight");
    assert_eq!(doc.inspect().unwrap()["equation"], json!(true));
    key(&mut doc, "ArrowRight");
    typed(&mut doc, "1");
    key(&mut doc, "ArrowDown");
    typed(&mut doc, "2");
    assert_eq!(equations(&doc), ["1a/b2"]);
    // And from the line after it, at its end.
    doc.execute("caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 1 } })).unwrap();
    key(&mut doc, "ArrowLeft");
    typed(&mut doc, "+c");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("# ok", vec!["1a/b2+c".to_owned()]));
}

/// Undo takes the typing back, then the equation; redo brings them again.
#[test]
fn undo_takes_back_the_typing_then_the_equation() {
    let mut doc = document();
    typed(&mut doc, "See ");
    doc.execute("equation.insert", json!({})).unwrap();
    typed(&mut doc, "x^2 ");
    key(&mut doc, "Backspace");
    let undo = |doc: &mut DocDocument| {
        doc.key("z", ToolMods { command: true, ..ToolMods::default() }, 1.0).unwrap();
    };
    undo(&mut doc);
    assert_eq!(equations(&doc), ["x^2"], "the Backspace");
    undo(&mut doc);
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("See #", vec![String::new()]), "what was typed in it");
    typed(&mut doc, "y");
    assert_eq!(equations(&doc), ["y"], "typing goes on in it");
    undo(&mut doc);
    undo(&mut doc);
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("See ", vec![]), "the equation itself");
}

/// A name or a power still in linear form is built up when the caret moves on, as one edit with the
/// typing: the document knows of it.
#[test]
fn moving_on_finishes_what_was_typed_as_an_edit() {
    let mut doc = document();
    doc.execute("equation.insert", json!({})).unwrap();
    typed(&mut doc, "x^2");
    let (revision, version) = (doc.revision(), doc.version().unwrap());
    key(&mut doc, "ArrowRight");
    assert!(doc.revision() > revision, "the pages are drawn again");
    assert_ne!(doc.version().unwrap(), version, "and it is in the document's state");
    let revision = doc.revision();
    key(&mut doc, "ArrowLeft");
    assert_eq!(doc.revision(), revision, "moving itself is no edit");
}

/// A click on an equation goes into it, at the place clicked; a click beside it is in the text.
#[test]
fn a_click_on_an_equation_goes_into_it() {
    let mut doc = document();
    typed(&mut doc, "Value ");
    doc.execute("equation.insert", json!({ "linear": "a+b", "edit": false })).unwrap();
    typed(&mut doc, " here");
    assert_eq!(doc.inspect().unwrap()["equation"], json!(false));
    // Where the equation's end is: one arrow into it from behind.
    doc.execute("caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 7 } })).unwrap();
    key(&mut doc, "ArrowLeft");
    let end = caret(&doc);
    key(&mut doc, "Home");
    let start = caret(&doc);
    assert!(end.0 > start.0 + 10.0, "the caret moves inside the equation: {start:?} {end:?}");
    doc.execute("caret.docStart", json!({})).unwrap();
    click(&mut doc, (end.0 - 0.5, end.1 + end.2 / 2.0));
    let seen = doc.inspect().unwrap();
    assert_eq!(seen["equation"], json!(true));
    assert!((seen["caret"]["x"].as_f64().unwrap() - end.0).abs() < 0.1, "{seen}");
    typed(&mut doc, "c");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("Value # here", vec!["a+bc".to_owned()]));
    // A second click (a double click, and the browser's event of it) stays in it.
    for action in [PointerAction::Down, PointerAction::Up, PointerAction::DoubleClick] {
        pointer(&mut doc, action, (start.0 + 0.5, end.1 + end.2 / 2.0), 2, ToolMods::default());
    }
    typed(&mut doc, "2");
    assert_eq!(equations(&doc), ["2a+bc"]);
    // A drag out of it takes it whole.
    let at = (start.0 + 0.5, end.1 + end.2 / 2.0);
    pointer(&mut doc, PointerAction::Down, at, 1, ToolMods::default());
    pointer(&mut doc, PointerAction::Drag, (at.0 + 2.0, at.1), 1, ToolMods::default());
    assert_eq!(doc.inspect().unwrap()["equation"], json!(true), "a small drag in it selects nothing");
    pointer(&mut doc, PointerAction::Drag, (at.0 - 20.0, at.1), 1, ToolMods::default());
    pointer(&mut doc, PointerAction::Up, (at.0 - 20.0, at.1), 1, ToolMods::default());
    let selected = doc.session.borrow().selected_text();
    assert!(selected.ends_with("2a+bc") && selected.len() > 5, "{selected:?}");
}

/// An input method's text goes into the equation; while it composes, the document stays as it was.
#[test]
fn an_input_methods_text_goes_into_the_equation() {
    let mut doc = document();
    doc.execute("equation.insert", json!({})).unwrap();
    KitTools::preedit(&mut doc, "ni", 2, 1.0).unwrap().unwrap();
    assert_eq!(equations(&doc), [""]);
    assert!(doc.inspect().unwrap()["inputAt"]["x"].as_f64().is_some());
    KitTools::text(&mut doc, "\u{4f60}", 1.0).unwrap();
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("#", vec!["\u{4f60}".to_owned()]));
}

/// What a person pastes with the caret in an equation is typed into it; a clipboard without text is
/// refused and the equation stays.
#[test]
fn what_is_pasted_goes_into_the_equation_or_is_refused() {
    let mut doc = document();
    doc.execute("equation.insert", json!({})).unwrap();
    typed(&mut doc, "y=");
    doc.execute("edit.paste", json!({ "text": "a+b\nc" })).unwrap();
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("#", vec!["y=a+b c".to_owned()]));
    doc.execute("edit.pasteSpecial", json!({ "as": "html", "html": "<b>+1</b>", "text": "+1" })).unwrap();
    doc.execute("symbol.insert", json!({ "char": "\u{3c0}" })).unwrap();
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("#", vec!["y=a+b c+1\u{3c0}".to_owned()]));
    let refused = doc.execute("edit.pasteSpecial", json!({ "as": "html", "html": "<img src='x.png'>" })).unwrap_err();
    assert!(refused.contains("only text can be pasted into an equation"), "{refused}");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("#", vec!["y=a+b c+1\u{3c0}".to_owned()]));
    assert_eq!(doc.inspect().unwrap()["equation"], json!(true));
}

/// While a person types in an equation, an agent's text goes where its call says, and what another
/// editor writes before the equation moves it; the person's typing goes on in the equation.
#[test]
fn edits_from_elsewhere_leave_the_person_in_the_equation() {
    let mut doc = document();
    typed(&mut doc, "See ");
    let paragraph = doc.session.borrow().doc.para(StoryRef::Body, &Path::top(0)).and_then(|para| para.props.para_id).unwrap();
    doc.execute("equation.insert", json!({})).unwrap();
    typed(&mut doc, "a+");
    // An agent's call, run in its own state with the person's put back after it.
    let agent = kition_doc_engine::Origin::agent("user:agent-1");
    let person = doc.editor_state();
    let start = json!({ "para": format!("para:{paragraph:08X}"), "off": 0 });
    doc.execute_as("select.range", json!({ "anchor": start, "focus": start }), &agent).unwrap();
    doc.execute_as("text.insert", json!({ "text": "To do: " }), &agent).unwrap();
    doc.restore_editor_state(&person).unwrap();
    typed(&mut doc, "b");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("To do: See #", vec!["a+b".to_owned()]));
    // Another editor's paragraph before it, then an equation and text in the same paragraph, one of
    // them right before it.
    let (bytes, blobs) = (doc.save(Some("Equation.docx")).unwrap(), doc.blobs().unwrap());
    let snapshot = doc.snapshot().unwrap();
    let mut other = DocDocument::open_with_kdm_state("Equation.docx", &bytes, &snapshot, &blobs).unwrap();
    let since = other.version().unwrap();
    other.execute("caret.docStart", json!({})).unwrap();
    other.execute("text.newParagraph", json!({})).unwrap();
    other.execute("caret.docStart", json!({})).unwrap();
    other.execute("text.insert", json!({ "text": "Title" })).unwrap();
    doc.import_changes(&other.export_changes(&since).unwrap()).unwrap();
    typed(&mut doc, "+c");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("Title\nTo do: See #", vec!["a+b+c".to_owned()]));
    other.import_changes(&doc.export_changes(&since).unwrap()).unwrap();
    let since = other.version().unwrap();
    for off in ["To do: See ".len(), 0] {
        let mut at = kition_doc_engine::doc::Pos::new(StoryRef::Body, Path::top(1), 0);
        at.off = off;
        let at = other.pos_value(&at);
        other.execute("caret.set", json!({ "pos": at })).unwrap();
        other
            .execute(
                if off == 0 { "equation.insert" } else { "text.insert" },
                if off == 0 { json!({ "linear": "z" }) } else { json!({ "text": "now " }) },
            )
            .unwrap();
    }
    doc.import_changes(&other.export_changes(&since).unwrap()).unwrap();
    typed(&mut doc, "+d");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("Title\n#To do: See now #", vec!["z".to_owned(), "a+b+c+d".to_owned()]));
    // The other editor deletes the equation: the caret is in the text, where it stood.
    other.import_changes(&doc.export_changes(&since).unwrap()).unwrap();
    let since = other.version().unwrap();
    other.execute("caret.docEnd", json!({})).unwrap();
    other.execute("text.backspace", json!({})).unwrap();
    other.execute("text.backspace", json!({})).unwrap();
    doc.import_changes(&other.export_changes(&since).unwrap()).unwrap();
    typed(&mut doc, "!");
    assert_eq!((text(&doc).as_str(), equations(&doc)), ("Title\n#To do: See now!", vec!["z".to_owned()]));
}

/// The place an empty equation waits for typing at shows while editing, and only then: a printed page
/// and a saved file have none of it.
#[test]
fn an_empty_equation_shows_its_place_on_screen_only() {
    let ink = |doc: &DocDocument| doc.render(40.0, 40.0, 1.0, 612, 300).unwrap().as_chunks::<4>().0.iter().filter(|px| px[0] < 200).count();
    let mut doc = DocDocument::create("Equation.docx", 0, 0).unwrap();
    let blank = ink(&doc);
    doc.execute("equation.insert", json!({})).unwrap();
    assert_eq!(ink(&doc), blank, "nothing as printed");
    doc.set_editing(true);
    assert!(ink(&doc) > blank + 20, "a box to type in: {} {blank}", ink(&doc));
    let (x, _, height) = caret(&doc);
    assert!(x > 40.0 && height > 6.0, "the caret stands in it");
}

/// The screen is drawn again where an equation changed, even when its width stays the same.
#[test]
fn a_changed_equation_is_drawn_again() {
    let mut doc = document();
    doc.execute("equation.insert", json!({ "linear": "1" })).unwrap();
    key(&mut doc, "Backspace");
    KitTools::text(&mut doc, "1", 1.0).unwrap();
    key(&mut doc, "Home");
    key(&mut doc, "Delete");
    doc.take_damage();
    KitTools::text(&mut doc, "2", 1.0).unwrap();
    let damage = doc.take_damage().unwrap();
    assert!(damage.y1 > damage.y0 + 5.0, "{damage:?}");
    // One digit for another, in one step of the tool's keys.
    let before = doc.layout();
    doc.session.borrow_mut().run("equation.set", &json!({ "linear": "3" })).unwrap();
    let damage = damage::between(&before, &doc.layout()).unwrap();
    assert!(damage.y1 > damage.y0 + 5.0, "the same width, another digit: {damage:?}");
}

/// Typed, saved and opened again, in both formats, the equation is there.
#[test]
fn an_equation_typed_by_hand_survives_save_and_reopen() {
    for name in ["Equation.docx", "Equation.kdoc"] {
        let mut doc = document();
        typed(&mut doc, "So ");
        doc.execute("equation.insert", json!({})).unwrap();
        typed(&mut doc, "a/b =c");
        key(&mut doc, "ArrowRight");
        typed(&mut doc, ".");
        let bytes = doc.save(Some(name)).unwrap();
        let reopened = DocDocument::open(name, &bytes).unwrap();
        assert_eq!((text(&reopened).as_str(), equations(&reopened)), ("So #.", vec!["a/b=c".to_owned()]), "{name}");
    }
}
