//! A style made from the selection has the formatting the selection shows, whether the text has it
//! directly or from its own style: a heading stays a heading in the new style, with its look and its
//! outline level, which the document's outline and the bookmarks of its PDF are made from.

use kition_doc_engine::Session;
use kition_doc_engine::doc::resolve::{ResolvedChar, ResolvedPara};
use kition_doc_engine::doc::{Block, Document};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A heading of `style`, the caret in it, and a paragraph of body text below.
fn heading(style: &str) -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Extensions" }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({ "text": "Body text." }));
    select(&mut s, 0);
    run(&mut s, "paragraph.style", json!({ "style": style }));
    s
}

fn select(s: &mut Session, block: usize) {
    run(s, "select.range", json!({ "anchor": { "block": block, "off": 0 }, "focus": { "block": block, "off": 4 } }));
}

/// What paragraph `block` is laid out with, and its first letters, whatever its style is called.
fn shown(s: &Session, block: usize) -> (ResolvedPara, ResolvedChar) {
    let Some(Block::Para(p)) = s.doc.body.get(block).map(|b| &**b) else { panic!("paragraph {block}") };
    let para = ResolvedPara { style: String::new(), ..s.doc.styles.resolve_para(&p.props) };
    (para, s.doc.styles.resolve_char(p.props.style.as_deref(), p.props_at(1)))
}

fn style_of(s: &Session, block: usize) -> Option<String> {
    let Some(Block::Para(p)) = s.doc.body.get(block).map(|b| &**b) else { panic!("paragraph {block}") };
    p.props.style.clone()
}

fn based_on(s: &Session, style: &str) -> Option<String> {
    s.doc.styles.get(style).unwrap_or_else(|| panic!("{style}")).based_on.clone()
}

#[test]
fn a_style_made_from_a_heading_is_a_heading_of_its_level() {
    for (style, level) in [("Heading 1", 0), ("Heading 2", 1)] {
        let mut s = heading(style);
        let before = shown(&s, 0);
        assert_eq!(before.0.outline_level, Some(level));
        let made = run(&mut s, "style.add", json!({ "name": "Mine" }));
        assert_eq!((made["id"].as_str(), style_of(&s, 0).as_deref()), (Some("Mine"), Some("Mine")));
        assert_eq!(shown(&s, 0), before, "{style}: the paragraph looks as it did");
        assert_eq!(based_on(&s, "Mine"), Some(style.replace(' ', "")), "the style of the selection");
        // Another paragraph given the style is one too.
        select(&mut s, 1);
        run(&mut s, "paragraph.style", json!({ "style": "Mine" }));
        assert_eq!(shown(&s, 1), before, "{style}");
        // The same after saving.
        let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap_or_else(|e| panic!("{e}"));
        let doc = kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(shown(&Session::new(doc), 1).0.outline_level, Some(level), "{style}: saved");
    }
}

/// Based on a style the call names, the new one has what the selection's own style sets, and the
/// named one gives the rest.
#[test]
fn a_style_based_on_another_has_the_formatting_of_the_selections_style() {
    let mut s = heading("Heading 1");
    let before = shown(&s, 0);
    run(&mut s, "style.add", json!({ "name": "Plain", "basedOn": "Normal" }));
    assert_eq!(based_on(&s, "Plain").as_deref(), Some("Normal"));
    assert_eq!(shown(&s, 0), before, "the paragraph looks as it did");

    // A selection in Normal, whose look is the named style's to change, adds its direct formatting.
    select(&mut s, 1);
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "style.add", json!({ "name": "Bold heading", "basedOn": "Heading 1" }));
    let (para, chr) = shown(&s, 1);
    assert_eq!((para.outline_level, chr.size, chr.bold), (Some(0), before.1.size, true));
}

/// A heading stays one of its level whatever style the new one is based on: also one that is made
/// of the heading's own and is no heading (TOC Heading), or has another level, or none.
#[test]
fn a_heading_keeps_its_level_and_look_on_any_base() {
    for base in ["TOC Heading", "Heading 3", "Quote", "Normal", "Heading 1"] {
        let mut s = heading("Heading 1");
        let before = shown(&s, 0);
        run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": base }));
        assert_eq!(based_on(&s, "Mine"), Some(base.replace(' ', "")));
        let (para, chr) = shown(&s, 0);
        assert_eq!((para.outline_level, chr.size, chr.color), (Some(0), before.1.size, before.1.color), "{base}");
        // Quote's italic is what it gives: Heading 1 sets none.
        assert_eq!(chr.italic, base == "Quote", "{base}");
    }
    // Space in lines, which wins over points, is the base's alone.
    let mut s = heading("Heading 1");
    let before = shown(&s, 0).0;
    run(&mut s, "style.set", json!({ "style": "Quote", "paragraph": { "spaceBeforeLines": 3, "spaceAfterLines": 2 } }));
    run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": "Quote" }));
    let para = shown(&s, 0).0;
    assert_eq!((para.space_before, para.space_after), (before.space_before, before.space_after));
    assert_eq!((para.space_before_lines, para.space_after_lines), (Some(0), Some(0)), "none, over the base's");
    // A style based on the one the call names has of it what it does not set, without a copy.
    let mut s = heading("TOC Heading");
    let before = shown(&s, 0);
    run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": "Heading 1" }));
    assert_eq!((shown(&s, 0), before.0.outline_level), (before, None));
    assert_eq!(s.doc.styles.get("Mine").map(|mine| mine.chr.clone()), Some(Default::default()));
}

/// The number the paragraph's style gives it is the new style's too, and so is that the paragraph
/// was taken out of that list. A list it was put in directly stays its own.
#[test]
fn a_style_made_from_a_numbered_heading_has_its_number_and_one_without_has_none() {
    let numbered = || {
        let mut s = heading("Heading 1");
        run(&mut s, "list.define", json!({ "levels": [{ "style": "Heading 1" }], "apply": false }));
        assert!(shown(&s, 0).0.numbering.is_some());
        s
    };
    for based_on in [None, Some("Normal"), Some("TOC Heading")] {
        for off in [false, true] {
            let mut s = numbered();
            if off {
                run(&mut s, "paragraph.numbering", json!({ "off": true }));
            }
            let before = shown(&s, 0).0.numbering;
            assert_eq!(before.is_none(), off);
            run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": based_on }));
            select(&mut s, 1);
            run(&mut s, "paragraph.style", json!({ "style": "Mine" }));
            assert_eq!((shown(&s, 0).0.numbering, shown(&s, 1).0.numbering), (before, before), "{based_on:?}, off {off}");
        }
    }
    // Also when the style it is based on is put in a list later.
    let mut s = numbered();
    run(&mut s, "paragraph.numbering", json!({ "off": true }));
    run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": "Quote" }));
    run(&mut s, "list.define", json!({ "levels": [{ "style": "Quote" }], "apply": false }));
    select(&mut s, 1);
    run(&mut s, "paragraph.style", json!({ "style": "Mine" }));
    assert_eq!(shown(&s, 1).0.numbering, None);

    let mut s = heading("Heading 1");
    run(&mut s, "paragraph.numbering", json!({}));
    let list = shown(&s, 0).0.numbering;
    run(&mut s, "style.add", json!({ "name": "Mine" }));
    assert!(list.is_some());
    assert_eq!((shown(&s, 0).0.numbering, s.doc.styles.get("Mine").and_then(|mine| mine.para.numbering)), (list, None));
}

#[test]
fn direct_formatting_is_in_the_style_over_that_of_the_selections_style() {
    for based_on in [None, Some("Normal")] {
        let mut s = heading("Heading 1");
        run(&mut s, "paragraph.set", json!({ "props": { "outlineLevel": 3, "spaceBefore": 30, "tabs": [{ "position": 72 }] } }));
        run(&mut s, "format.set", json!({ "props": { "fontSize": 33 } }));
        let before = shown(&s, 0);
        assert_eq!((before.0.outline_level, before.1.size), (Some(2), 33.0));
        run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": based_on }));
        select(&mut s, 1);
        run(&mut s, "paragraph.style", json!({ "style": "Mine" }));
        assert_eq!(shown(&s, 1), before, "{based_on:?}");
    }
}

/// Without the selection's formatting a new style is based on Normal, as the call says nothing else.
#[test]
fn a_style_made_without_the_selection_has_none_of_it() {
    let mut s = heading("Heading 1");
    run(&mut s, "style.add", json!({ "name": "Mine", "fromSelection": false }));
    assert_eq!(based_on(&s, "Mine").as_deref(), Some("Normal"));
    let mine = s.doc.styles.get("Mine").unwrap_or_else(|| panic!("the style"));
    assert!(mine.para.is_empty(), "{:?}", mine.para);
    assert_eq!(shown(&s, 0).0.outline_level, None);
}
