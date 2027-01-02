//! Typing behaviour: keystrokes go through the same commands as the keyboard (one `text.insert`
//! per character, Enter, Tab, Backspace), and the expected results are those
//! `docs/parity/typing-parity.md` gives for the same keys.

use kition_doc_doc::props::{BorderStyle, VertAlign};
use kition_doc_doc::{Pos, StoryRef};
use serde_json::json;

use crate::Session;

fn s() -> Session {
    Session::new(kition_doc_doc::Document::new())
}

fn run(s: &mut Session, id: &str, v: serde_json::Value) {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"));
}

/// Type like a person: `\n` is Enter, `\t` is Tab, `\u{8}` is Backspace, everything else one
/// character at a time.
fn typ(s: &mut Session, keys: &str) {
    for c in keys.chars() {
        match c {
            '\n' => run(s, "text.newParagraph", json!({})),
            '\t' => run(s, "text.tab", json!({})),
            '\u{8}' => run(s, "text.backspace", json!({})),
            c => run(s, "text.insert", json!({"text": c.to_string()})),
        }
    }
}

/// Body paragraphs as (text, list level if in a list, in "List Paragraph").
fn paras(s: &Session) -> Vec<(String, Option<u8>, bool)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| (p.text.clone(), p.props.numbering.filter(|n| n.num != 0).map(|n| n.level), p.props.style.as_deref() == Some("ListParagraph")))
        .collect()
}

fn para(text: &str, level: Option<u8>) -> (String, Option<u8>, bool) {
    (text.to_string(), level, level.is_some())
}

fn typed(keys: &str) -> Session {
    let mut s = s();
    typ(&mut s, keys);
    s
}

#[test]
fn enter_twice_after_a_list_item_ends_the_list() {
    let s = typed("* item\n\ntext");
    assert_eq!(paras(&s), vec![para("Item", Some(0)), para("text", None)]);
}

#[test]
fn more_enters_after_a_list_make_blank_paragraphs() {
    // The "stuck Enter" bug: after the list ended, further Enters did nothing.
    let s = typed("* item\n\n\ntext");
    assert_eq!(paras(&s), vec![para("Item", Some(0)), para("", None), para("text", None)]);
    let s = typed("1. item\n\n\n\nafter");
    assert_eq!(paras(&s), vec![para("Item", Some(0)), para("", None), para("", None), para("after", None)]);
}

#[test]
fn the_paragraph_after_a_list_is_normal_text() {
    let mut s = typed("* Apple\nBanana\n\nAfter list");
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!(p.props.style, None, "back to Normal, not an indented List Paragraph");
    assert_eq!(p.props.numbering, None);
    // And the next paragraph too.
    typ(&mut s, "\nMore");
    assert_eq!(paras(&s).last(), Some(&para("More", None)));
}

#[test]
fn enter_on_an_empty_nested_item_moves_it_up_a_level_first() {
    let s = typed("* a\n\tb\n\ntext");
    assert_eq!(paras(&s), vec![para("A", Some(0)), para("B", Some(1)), para("text", Some(0))]);
    let s = typed("* a\n\tb\n\n\ntext");
    assert_eq!(paras(&s), vec![para("A", Some(0)), para("B", Some(1)), para("text", None)]);
    let s = typed("* a\n\tb\n\n\n\ntext");
    assert_eq!(paras(&s), vec![para("A", Some(0)), para("B", Some(1)), para("", None), para("text", None)]);
    let s = typed("* a\n\tb\n\tc\n\n\n\ntext");
    assert_eq!(paras(&s), vec![para("A", Some(0)), para("B", Some(1)), para("C", Some(2)), para("text", None)]);
    let s = typed("1. a\n\tb\n\n\ntext");
    assert_eq!(paras(&s), vec![para("A", Some(0)), para("B", Some(1)), para("text", None)]);
}

#[test]
fn shift_tab_and_tab_change_list_levels() {
    let mut s = typed("1. One\nTwo\n\tSub a\nSub b\n");
    run(&mut s, "text.backTab", json!({}));
    typ(&mut s, "Three\n\nDone");
    assert_eq!(
        paras(&s),
        vec![para("One", Some(0)), para("Two", Some(0)), para("Sub a", Some(1)), para("Sub b", Some(1)), para("Three", Some(0)), para("Done", None)]
    );
}

#[test]
fn backspace_at_the_start_of_an_item_removes_the_number_then_the_indent() {
    let mut s = typed("* One\nTwo");
    run(&mut s, "caret.home", json!({}));
    typ(&mut s, "\u{8}");
    // Number gone, still indented with the list.
    assert_eq!(paras(&s)[1], ("Two".to_string(), None, true));
    typ(&mut s, "\u{8}|");
    // Second Backspace: Normal paragraph, not joined to the one above.
    assert_eq!(paras(&s), vec![para("One", Some(0)), para("|Two", None)]);
}

#[test]
fn backspace_on_an_empty_item_keeps_the_paragraph() {
    let s = typed("* One\n\u{8}Z");
    assert_eq!(paras(&s), vec![para("One", Some(0)), ("Z".to_string(), None, true)]);
}

#[test]
fn enter_in_the_middle_or_at_the_start_of_an_item() {
    let mut s = typed("* Hello world");
    for _ in 0..5 {
        run(&mut s, "caret.left", json!({}));
    }
    typ(&mut s, "\nX");
    assert_eq!(paras(&s), vec![para("Hello ", Some(0)), para("Xworld", Some(0))]);
    let mut s = typed("* first\nsecond");
    run(&mut s, "caret.home", json!({}));
    typ(&mut s, "\nY");
    assert_eq!(paras(&s), vec![para("First", Some(0)), para("", Some(0)), para("Ysecond", Some(0))]);
}

fn label_at(s: &Session, i: usize) -> String {
    let n = s.doc.para_at(&Pos::body(i, 0)).and_then(|p| p.props.numbering).unwrap();
    s.doc.numbering.level(n.num, n.level).map(|l| l.text.clone()).unwrap_or_default()
}

#[test]
fn list_autoformat_triggers() {
    let s = typed("- Item\nNext");
    assert_eq!(label_at(&s, 0), "-");
    assert_eq!(paras(&s), vec![para("Item", Some(0)), para("Next", Some(0))]);
    let s = typed("1) a\nb");
    assert_eq!(label_at(&s, 0), "%1)");
    let s = typed("a. alpha\nbeta");
    assert_eq!(paras(&s), vec![para("Alpha", Some(0)), para("beta", Some(0))]);
    assert_eq!(label_at(&s, 0), "%1.");
    let n = s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.props.numbering).unwrap();
    assert_eq!(s.doc.numbering.level(n.num, 0).map(|l| l.format), Some(kition_doc_doc::section::NumFormat::LowerLetter));
}

#[test]
fn typing_1_dot_starts_numbering_again() {
    let s = typed("1. a\nb\n\nmid\n1. c\nd");
    let num = |i: usize| s.doc.para_at(&Pos::body(i, 0)).and_then(|p| p.props.numbering).map(|n| n.num);
    assert_eq!(num(0), num(1));
    assert_eq!(num(3), num(4));
    assert_ne!(num(0), num(3), "a new list restarts at 1");
}

#[test]
fn undo_right_after_autoformat_undoes_only_the_autoformat() {
    let mut s = typed("* ");
    assert!(paras(&s)[0].1.is_some());
    run(&mut s, "edit.undo", json!({}));
    typ(&mut s, "x");
    assert_eq!(paras(&s), vec![("* x".to_string(), None, false)]);
    // Same for AutoCorrect.
    let mut s = typed("teh ");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "teh ");
}

#[test]
fn autocorrect_as_you_type() {
    let s = typed("teh cat said hello. world (c) \"quoted\" don't -- yes wait... i think so. e.g. this. ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "The cat said hello. World © “quoted” don’t – yes wait… I think so. E.g. this. ");
    // Abbreviations and initials don't end sentences.
    let s = typed("see e.g. the map. Ask J. smith or Dr. jones ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "See e.g. the map. Ask J. smith or Dr. jones ");
    // Fractions; "iPhone" and file names stay as typed.
    let s = typed("1/2 cup. iPhone. see readme.txt ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "½ cup. iPhone. See readme.txt ");
}

#[test]
fn enter_finishes_a_word_for_autocorrect() {
    let s = typed("hello\nteh end\n");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Hello\nThe end\n");
}

#[test]
fn ordinals_become_superscript() {
    let s = typed("the 1st and 22nd and 13th but not 1th ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let sup = |t: &str| {
        let i = p.text.find(t).unwrap() + t.len() - 2;
        p.props_of_char(i).vert_align == Some(VertAlign::Superscript)
    };
    assert!(sup("1st") && sup("22nd") && sup("13th"));
    assert!(!sup("1th"));
}

/// The linked text of body paragraph `block` and where each piece leads.
fn links(s: &Session, block: usize) -> Vec<(String, String)> {
    let Some(p) = s.doc.body.get(block).and_then(|b| b.as_para()) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    for (range, c) in p.run_ranges() {
        let Some(to) = c.link.clone() else { continue };
        match out.last_mut() {
            Some((text, last)) if *last == to => text.push_str(&p.text[range]),
            _ => out.push((p.text[range].to_string(), to)),
        }
    }
    out
}

/// An address is a link once it is finished (regressions/issue-address-is-linked-whole): the full stops,
/// colons and question marks inside it link nothing yet.
#[test]
fn an_address_is_linked_whole_when_it_is_finished() {
    let whole = |address: &str| {
        let to = if address.starts_with("www.") { format!("http://{address}") } else { address.to_string() };
        vec![(address.to_string(), to)]
    };
    for address in ["http://www.example.com/a", "www.example.com", "https://example.org:8080/find?q=1,2;3!4"] {
        let mut s = typed(&format!("See {address}"));
        assert_eq!(links(&s, 0), [], "{address}: not finished yet");
        run(&mut s, "caret.docStart", json!({}));
        assert_eq!(links(&s, 0), [], "{address}: left unfinished, none of it is a link");
        for end in [" ", "\n", "\t", ", ", "? "] {
            assert_eq!(links(&typed(&format!("See {address}{end}")), 0), whole(address), "{address} then {end:?}");
        }
        let mut s = typed(&format!("See {address}"));
        run(&mut s, "text.lineBreak", json!({}));
        typ(&mut s, "x ");
        assert_eq!(links(&s, 0), whole(address), "{address} then a line break");
    }
    // Punctuation still corrects the other words.
    assert_eq!(typed("teh, wait....").doc.plain_text(StoryRef::Body), "The, wait….");
}

/// The link ends where the address does (regressions/issue-address-ends): Chinese punctuation ends it with
/// what follows, which a Chinese sentence writes with no space; a closing bracket is the address's when
/// the address opened it.
#[test]
fn a_link_ends_where_its_address_does() {
    let address = "https://example.org/a";
    for after in [
        "\u{FF0C}",
        "\u{3002}",
        "\u{FF0C}thanks\u{3002}",
        "\u{FF09}\u{3002}",
        "\u{300B}\u{FF1A}next",
        "\u{FF1F}\u{FF01}",
        "\u{201D}\u{FF0C}x",
        "),",
        "].",
    ] {
        for end in [" ", "\n"] {
            let s = typed(&format!("See {address}{after}{end}"));
            assert_eq!(links(&s, 0), [(address.to_string(), address.to_string())], "{address}{after}");
        }
    }
    for own in ["https://example.org/a_(b)", "https://example.org/(a)/[b]", "https://example.org/\u{8BF7}"] {
        for after in ["", ".", "),", "\u{FF0C}"] {
            let s = typed(&format!("See {own}{after} "));
            assert_eq!(links(&s, 0), [(own.to_string(), own.to_string())], "{own}{after}");
        }
    }
    assert_eq!(links(&typed("https://\u{FF0C}next "), 0), [], "no address");
}

/// Where the document's protection keeps the text as it is, Tab after an address only goes to the next cell.
#[test]
fn tab_in_a_protected_cell_goes_on() {
    for mode in ["readOnly", "comments", "forms"] {
        let mut s = s();
        run(&mut s, "table.insert", json!({"rows": 1, "columns": 2}));
        typ(&mut s, "www.example.com");
        run(&mut s, "file.restrictEditing", json!({ "mode": mode }));
        run(&mut s, "text.tab", json!({}));
        assert_eq!(s.sel.focus.path.0, [0, 0, 1, 0], "{mode}");
        assert_eq!(links(&s, 0), [], "{mode}");
    }
}

/// Tab after an address in a table's cell finishes it and goes on; the next cell's text is no link,
/// and where there is nothing to finish Tab is no step to undo.
#[test]
fn tab_in_a_cell_finishes_an_address() {
    let mut s = s();
    run(&mut s, "table.insert", json!({"rows": 1, "columns": 3}));
    typ(&mut s, "www.example.com\tnext");
    let cell = |s: &Session, c: u32| s.doc.para(StoryRef::Body, &kition_doc_doc::Path(vec![0, 0, c, 0])).unwrap().clone();
    assert_eq!(cell(&s, 0).props_of_char(4).link.as_deref(), Some("http://www.example.com"));
    assert_eq!((cell(&s, 1).text.as_str(), cell(&s, 1).props_of_char(0).link.as_deref()), ("next", None));
    run(&mut s, "text.backTab", json!({}));
    let steps = s.undo_step();
    run(&mut s, "text.tab", json!({}));
    assert_eq!(s.undo_step(), steps);
}

#[test]
fn web_addresses_become_links() {
    let mut s = typed("see https://example.org/log, then ");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    let at = p.text.find("https").unwrap();
    assert_eq!(p.props_of_char(at).link.as_deref(), Some("https://example.org/log"));
    assert_eq!(p.props_of_char(p.text.find(',').unwrap()).link, None, "trailing comma stays outside");
    typ(&mut s, "more");
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.props_of_char(p.text.find("more").unwrap()).link, None);
}

#[test]
fn dashes() {
    let s = typed("a -- b and c - d and e--f ");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A – b and c – d and e—f ");
}

#[test]
fn border_line_autoformat() {
    let s = typed("Above\n---\nBelow");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Above\nBelow");
    let b = s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.props.borders.clone()).and_then(|b| b.bottom).unwrap();
    assert_eq!(b.style, BorderStyle::Single);
    assert!(s.doc.para_at(&Pos::body(1, 0)).unwrap().props.borders.is_none());
    for (keys, style) in [("===", BorderStyle::Double), ("***", BorderStyle::Dotted), ("___", BorderStyle::Thick)] {
        let s = typed(&format!("x\n{keys}\n"));
        let b = s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.props.borders.clone()).and_then(|b| b.bottom);
        assert_eq!(b.map(|b| b.style), Some(style), "{keys}");
    }
    // At the top of the document the line goes under that paragraph and typing continues below.
    let s = typed("---\nText");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "\nText");
    assert!(s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.props.borders.clone()).is_some());
    assert!(s.doc.para_at(&Pos::body(1, 0)).unwrap().props.borders.is_none());
}

#[test]
fn a_large_mixed_document_types_like_word() {
    // The corpus typed key by key; the paragraph structure must match.
    let mut s = s();
    let prose = "The keeper's log runs to four hundred pages, and almost every one begins with the weather. ";
    typ(&mut s, &format!("Notes\n{}\n", prose.repeat(20)));
    typ(&mut s, "The supplies were:\n* Lamp oil, 1/2 barrel\nWicks of the 1st quality\n\tSpare chimneys\nSpare springs\n");
    run(&mut s, "text.backTab", json!({}));
    typ(&mut s, "Salt beef\n\nThe schedule:\n1. Signal the boat\nLower the stores\n\tCheck the net\n");
    run(&mut s, "text.backTab", json!({}));
    typ(&mut s, "Sign the manifest\n\n---\nIn March the storm broke -- and he slept.\n");
    typ(&mut s, "a. Inspect the glass\nReplace the seals\n\n");
    typ(&mut s, &format!("Afterword. teh keeper retired. {}\n* one more\nsecond\n\n\nFinal.", prose.repeat(10)));
    let got: Vec<(String, Option<u8>)> = paras(&s).into_iter().map(|(t, l, _)| (t.chars().take(24).collect(), l)).collect();
    let want: Vec<(&str, Option<u8>)> = vec![
        ("Notes", None),
        ("The keeper’s log runs to", None),
        ("The supplies were:", None),
        ("Lamp oil, ½ barrel", Some(0)),
        ("Wicks of the 1st quality", Some(0)),
        ("Spare chimneys", Some(1)),
        ("Spare springs", Some(1)),
        ("Salt beef", Some(0)),
        ("The schedule:", None),
        ("Signal the boat", Some(0)),
        ("Lower the stores", Some(0)),
        ("Check the net", Some(1)),
        ("Sign the manifest", Some(0)),
        ("In March the storm broke", None),
        ("Inspect the glass", Some(0)),
        ("Replace the seals", Some(0)),
        ("Afterword. The keeper re", None),
        ("One more", Some(0)),
        ("Second", Some(0)),
        ("", None),
        ("Final.", None),
    ];
    let want: Vec<(String, Option<u8>)> = want.into_iter().map(|(t, l)| (t.to_string(), l)).collect();
    assert_eq!(got, want);
    // Every non-list paragraph is Normal (no list indent left behind).
    for (t, l, lp) in paras(&s) {
        assert!(l.is_some() || !lp, "{t:?} still a List Paragraph");
    }
}

#[test]
fn enter_right_after_starting_a_list_cancels_it() {
    let s = typed("* \nPlain");
    assert_eq!(paras(&s), vec![para("Plain", None)]);
}

#[test]
fn shift_enter_stays_inside_the_list_item() {
    let mut s = typed("* line one");
    run(&mut s, "text.lineBreak", json!({}));
    typ(&mut s, "cont\ntwo");
    assert_eq!(paras(&s), vec![para("Line one\ncont", Some(0)), para("two", Some(0))]);
}

/// Body paragraph texts, lower-cased (AutoCorrect may capitalise a sentence start).
fn texts(s: &Session) -> Vec<String> {
    paras(s).into_iter().map(|p| p.0.to_lowercase()).collect()
}

#[test]
fn tracked_enter_and_backspace_track_the_paragraph_mark() {
    // With Track Changes on, Enter inserts a tracked paragraph mark that Reject All
    // takes out again; Backspace over your own Enter removes it outright.
    let mut s = typed("one");
    run(&mut s, "change.track", json!({"value": true}));
    typ(&mut s, "\ntwo");
    assert_eq!(texts(&s), ["one", "two"]);
    typ(&mut s, "\u{8}\u{8}\u{8}\u{8}");
    assert_eq!(texts(&s), ["one"]);
    typ(&mut s, "\n");
    assert_eq!(texts(&s), ["one", ""]);
    run(&mut s, "change.rejectAll", json!({}));
    assert_eq!(texts(&s), ["one"]);
    // A break that was already there isn't removed: Backspace marks it deleted and moves before it.
    let mut s = typed("one\ntwo");
    run(&mut s, "change.track", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 0}}));
    typ(&mut s, "\u{8}");
    assert_eq!(texts(&s), ["one", "two"]);
    assert_eq!(s.sel.focus, Pos::body(0, 3));
    assert!(s.doc.para_at(&Pos::body(0, 0)).is_some_and(|p| p.mark.del.is_some()));
}

/// AutoFormat border lines act on typing only: "###" put in whole by an
/// agent's `text.insert`, or typed and then formatted, stays text when Enter follows.
#[test]
fn inserted_border_characters_stay_text() {
    let mut a = s();
    run(&mut a, "text.insert", json!({"text": "###"}));
    run(&mut a, "text.newParagraph", json!({}));
    assert_eq!(a.doc.plain_text(StoryRef::Body), "###\n");
    assert!(a.doc.para_at(&Pos::body(0, 0)).unwrap().props.borders.is_none());

    let mut b = s();
    typ(&mut b, "Above\n###");
    run(&mut b, "edit.selectAll", json!({}));
    run(&mut b, "format.bold", json!({}));
    run(&mut b, "caret.docEnd", json!({}));
    run(&mut b, "text.newParagraph", json!({}));
    assert_eq!(b.doc.plain_text(StoryRef::Body), "Above\n###\n");
    assert!(b.doc.para_at(&Pos::body(0, 0)).unwrap().props.borders.is_none());

    // Typed key by key, the same characters still become a line.
    let mut c = s();
    typ(&mut c, "Above\n###\n");
    assert_eq!(c.doc.plain_text(StoryRef::Body), "Above\n");
    assert!(c.doc.para_at(&Pos::body(0, 0)).unwrap().props.borders.is_some());
}

/// Enter at the end of a drop-cap paragraph: the new paragraph has no drop cap (Word's drop cap
/// is a frame around its own paragraph's letter); Enter before the letter keeps the drop cap on
/// the letter's paragraph.
#[test]
fn enter_after_a_drop_cap_paragraph_starts_a_plain_one() {
    let mut s = s();
    typ(&mut s, "Once upon a time");
    run(&mut s, "dropCap.set", json!({"lines": 3}));
    typ(&mut s, "\nNext");
    let caps: Vec<Option<u8>> = s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.props.drop_cap).collect();
    assert_eq!(caps, [Some(3), None]);
    run(&mut s, "caret.docStart", json!({}));
    typ(&mut s, "\n");
    let caps: Vec<Option<u8>> = s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.props.drop_cap).collect();
    assert_eq!(caps, [None, Some(3), None]);
}

/// What a file says of its drop cap's letter goes with the letter: the other part of a parted paragraph has
/// none of it, and a drop cap set anew is as high as its lines.
#[test]
fn the_place_of_a_drop_cap_goes_with_its_letter() {
    let cap = |s: &Session, at: usize| {
        let p = &s.doc.body[at].as_para().unwrap().props;
        (p.drop_cap, p.drop_cap_height, p.drop_cap_space_before, p.drop_cap_indent, p.drop_cap_space, p.drop_cap_in_margin)
    };
    let measured = || {
        let mut s = s();
        typ(&mut s, "Once upon a time");
        let p = s.doc.para_mut(StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap();
        (p.props.drop_cap, p.props.drop_cap_height, p.props.drop_cap_space_before) = (Some(3), Some(41.0), Some(2.0));
        (p.props.drop_cap_indent, p.props.drop_cap_space, p.props.drop_cap_in_margin) = (Some(12.0), Some(4.0), Some(true));
        s
    };
    let (whole, none) = (cap(&measured(), 0), (None, None, None, None, None, None));
    let mut s = measured();
    run(&mut s, "caret.docEnd", json!({}));
    typ(&mut s, "\n");
    assert_eq!((cap(&s, 0), cap(&s, 1)), (whole, none));
    let mut s = measured();
    run(&mut s, "caret.docStart", json!({}));
    typ(&mut s, "\n");
    assert_eq!((cap(&s, 0), cap(&s, 1)), (none, whole));
    for (id, v) in [("dropCap.set", json!({"lines": 2})), ("paragraph.set", json!({"props": {"dropCap": 2}}))] {
        let mut s = measured();
        run(&mut s, id, v);
        assert_eq!(cap(&s, 0), (Some(2), None, None, None, Some(4.0), Some(true)), "{id}");
    }
}

/// Formatting picked at the caret (Bold on, a size) is typed only where it was picked: after
/// Close Header and Footer the body text has the body's formatting.
#[test]
fn caret_formatting_picked_in_a_footer_stays_there() {
    let mut s = s();
    typ(&mut s, "Body");
    run(&mut s, "footer.edit", json!({}));
    run(&mut s, "format.bold", json!({"value": true}));
    typ(&mut s, "Foot");
    run(&mut s, "header.close", json!({}));
    assert_eq!(s.sel.focus, Pos { story: StoryRef::Body, path: kition_doc_doc::Path::top(0), off: 4 }, "back where the caret was");
    typ(&mut s, "!");
    assert_ne!(s.doc.para(StoryRef::Body, &kition_doc_doc::Path::top(0)).map(|p| p.props_of_char(4).bold), Some(Some(true)));
}

/// Tab and Shift+Tab that only go to another table cell are no undo step:
/// "1 Tab 2 Tab 3" in three cells is three steps, the cells' typing each its own; the last cell's
/// Tab, which adds a row, is one.
#[test]
fn tab_between_table_cells_is_no_undo_step() {
    let mut s = s();
    run(&mut s, "table.insert", json!({"rows": 2, "columns": 2}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    let start = s.undo_depth();
    typ(&mut s, "1\t2\t3");
    assert_eq!(s.undo_depth(), start + 3, "{:?}", s.undo_labels());
    run(&mut s, "text.backTab", json!({}));
    assert_eq!(s.undo_depth(), start + 3, "Shift+Tab back is no step either");
    for _ in 0..3 {
        run(&mut s, "edit.undo", json!({}));
    }
    assert!(!s.doc.plain_text(StoryRef::Body).contains(['1', '2', '3']), "{:?}", s.doc.plain_text(StoryRef::Body));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 1, 1, 0], "off": 0}}));
    let before = s.undo_depth();
    typ(&mut s, "\t");
    assert_eq!(s.undo_depth(), before + 1, "the Tab that adds a row is a step");
}
