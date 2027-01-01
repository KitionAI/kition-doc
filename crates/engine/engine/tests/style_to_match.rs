//! Update Style to Match Selection: the style comes to show text as the selected paragraph does,
//! whether the paragraph has its look directly or from its own style, and the paragraph takes the
//! style and looks as it did.

use kition_doc_engine::Session;
use kition_doc_engine::doc::resolve::{ResolvedChar, ResolvedPara};
use kition_doc_engine::doc::{Block, Color, Document, Paragraph, Path, StoryRef};
use kition_doc_engine::layout::{self, Placed};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn select(s: &mut Session, block: usize, from: u32, to: u32) {
    run(s, "select.range", json!({ "anchor": { "block": block, "off": from }, "focus": { "block": block, "off": to } }));
}

/// Three paragraphs of nine letters in `styles`, the first selected.
fn document(styles: [&str; 3]) -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "file.setText", json!({ "text": "Paragraph\nParagraph\nParagraph" }));
    for (block, style) in styles.iter().enumerate().rev() {
        select(&mut s, block, 0, 9);
        run(&mut s, "paragraph.style", json!({ "style": style }));
    }
    s
}

fn para(s: &Session, block: usize) -> &Paragraph {
    let Some(Block::Para(p)) = s.doc.body.get(block).map(|b| &**b) else { panic!("paragraph {block}") };
    p
}

/// What the letter at `off` of paragraph `block` is drawn with, and the paragraph, whatever its
/// style is called.
fn shown_at(s: &Session, block: usize, off: usize) -> (ResolvedPara, ResolvedChar) {
    let p = para(s, block);
    let shown = ResolvedPara { style: String::new(), ..s.doc.styles.resolve_para(&p.props) };
    (shown, s.doc.styles.resolve_char(p.props.style.as_deref(), &p.props_of_text(off)))
}

fn shown(s: &Session, block: usize) -> (ResolvedPara, ResolvedChar) {
    shown_at(s, block, 0)
}

/// As the same look is written in one way: lines and automatic colours of none are as none.
fn plain((para, chr): (ResolvedPara, ResolvedChar)) -> (ResolvedPara, ResolvedChar) {
    let lines = |lines: Option<u32>| lines.filter(|lines| *lines > 0);
    let color = |color: Option<Color>| color.filter(|color| *color != Color::auto());
    let para = ResolvedPara {
        space_before_lines: lines(para.space_before_lines),
        space_after_lines: lines(para.space_after_lines),
        shading: color(para.shading),
        ..para
    };
    look((para, ResolvedChar { shading: color(chr.shading), underline_color: color(chr.underline_color), ..chr }))
}

/// Without what is not the look: the outline level and the list.
fn look((para, chr): (ResolvedPara, ResolvedChar)) -> (ResolvedPara, ResolvedChar) {
    (ResolvedPara { outline_level: None, numbering: None, ..para }, chr)
}

/// Formatted body text made a heading, as the command is most used: the heading style takes its
/// look, the text becomes a heading, and the headings there are follow.
#[test]
fn a_heading_style_takes_the_look_of_formatted_body_text() {
    let mut s = document(["Normal", "Heading 1", "Normal"]);
    run(&mut s, "format.set", json!({ "props": { "fontSize": 30, "bold": true, "color": { "rgb": "#AA0000" } } }));
    run(&mut s, "paragraph.set", json!({ "props": { "align": "center", "spaceBefore": 21 } }));
    let before = shown(&s, 0);
    let body = shown(&s, 2);
    run(&mut s, "style.updateToMatch", json!({ "style": "Heading 1" }));
    assert_eq!(look(shown(&s, 0)), look(before), "the paragraph looks as it did");
    assert_eq!(para(&s, 0).props.style.as_deref(), Some("Heading1"));
    assert_eq!(shown(&s, 0).0.outline_level, Some(0), "and is a heading");
    assert_eq!(shown(&s, 1), shown(&s, 0), "as the heading there was");
    assert_eq!(shown(&s, 2), body, "body text stays as it was");
    // All of it is the style's: nothing is left on the paragraph.
    let first = para(&s, 0);
    assert!(first.runs.iter().all(|run| run.props.is_empty()), "{:?}", first.runs);
    let style = first.props.style.clone();
    assert_eq!(first.props, kition_doc_engine::doc::ParaProps { style, para_id: first.props.para_id, ..Default::default() });
}

/// Whatever the two styles are, and whatever each is based on.
#[test]
fn a_style_shows_text_as_the_selected_paragraph_does() {
    let targets = ["Normal", "Heading 1", "Heading 3", "Quote", "TOC Heading", "List Paragraph", "Title", "Mine", "Spaced"];
    for own in ["Normal", "Heading 1", "Heading 2", "Quote", "TOC Heading", "Mine"] {
        for target in targets {
            let mut s = document(["Normal"; 3]);
            run(&mut s, "style.add", json!({ "name": "Mine", "basedOn": "Heading 2", "fromSelection": false }));
            let mine = json!({ "style": "Mine", "marks": { "italic": true, "strikethrough": "single", "underline": "single",
                    "underlineColor": { "rgb": "#CC0000" }, "highlight": { "rgb": "#FFFF00" }, "shading": { "rgb": "#DDEEFF" } },
                "paragraph": { "shading": { "rgb": "#FFEEDD" }, "align": "justify", "justifyBy": "character", "indentLeft": 12, "pageBreakBefore": true, "tabs": [{ "position": 50 }, { "position": 90 }] } });
            run(&mut s, "style.set", mine);
            run(&mut s, "style.add", json!({ "name": "Spaced", "basedOn": "Mine", "fromSelection": false }));
            run(
                &mut s,
                "style.set",
                json!({ "style": "Spaced", "paragraph": { "spaceBeforeLines": 3, "spaceAfterLines": 2, "tabs": [{ "position": 30 }] } }),
            );
            select(&mut s, 0, 0, 9);
            run(&mut s, "paragraph.style", json!({ "style": own }));
            run(
                &mut s,
                "paragraph.set",
                json!({ "props": { "align": "right", "spaceAfter": 7, "tabs": [{ "position": 90 }, { "position": 120 }] } }),
            );
            run(&mut s, "format.set", json!({ "props": { "fontSize": 17 } }));
            select(&mut s, 1, 0, 9);
            run(&mut s, "paragraph.style", json!({ "style": target }));
            select(&mut s, 0, 0, 9);
            let (before, there) = (shown(&s, 0), shown(&s, 1));
            run(&mut s, "style.updateToMatch", json!({ "style": target }));
            let (now, follows) = (shown(&s, 0), shown(&s, 1));
            assert_eq!(plain(now.clone()), plain(before.clone()), "{own}, {target} made to match: the paragraph");
            assert_eq!(plain(follows.clone()), plain(before.clone()), "{own}, {target} made to match: another in the style");
            assert_eq!(
                (follows.0.outline_level, follows.0.numbering),
                (there.0.outline_level, there.0.numbering),
                "{own}, {target}: what the style is for"
            );
            // A heading stays in the outline, at the style's level, or its own when the style sets none.
            // The heading of a contents table is set to be in no outline.
            let kept = before.0.outline_level.filter(|_| target != "TOC Heading");
            assert_eq!(now.0.outline_level, there.0.outline_level.or(kept), "{own}, {target}");
        }
    }
}

/// The selection's own style, which the command takes when none is named.
#[test]
fn the_selections_own_style_takes_its_direct_formatting() {
    let mut s = document(["Heading 1", "Heading 1", "Normal"]);
    run(&mut s, "paragraph.set", json!({ "props": { "align": "center", "tabs": [{ "position": 60 }] } }));
    run(&mut s, "format.set", json!({ "props": { "fontSize": 25 } }));
    let before = shown(&s, 0);
    run(&mut s, "style.updateToMatch", json!({}));
    assert_eq!((shown(&s, 0), shown(&s, 1)), (before.clone(), before));
    // A tab stop more is added to those the style has.
    run(&mut s, "paragraph.set", json!({ "props": { "tabs": [{ "position": 99 }] } }));
    let before = shown(&s, 0);
    assert_eq!(before.0.tabs.len(), 2);
    run(&mut s, "style.updateToMatch", json!({}));
    assert_eq!((shown(&s, 0), shown(&s, 1)), (before.clone(), before));
}

/// Text in the paragraph that is formatted otherwise than the selection keeps that, and its
/// character style.
#[test]
fn text_formatted_otherwise_keeps_its_formatting() {
    for target in ["Normal", "Heading 1"] {
        let mut s = document(["Normal"; 3]);
        run(&mut s, "format.set", json!({ "props": { "fontSize": 20 } }));
        select(&mut s, 0, 3, 5);
        run(&mut s, "format.set", json!({ "props": { "color": { "rgb": "#0000CC" } } }));
        select(&mut s, 0, 6, 8);
        run(&mut s, "format.charStyle", json!({ "style": "Strong" }));
        let before = [0, 3, 6].map(|off| shown_at(&s, 0, off).1);
        assert!(before[2].bold && before[1].color != before[0].color);
        select(&mut s, 0, 0, 2);
        run(&mut s, "style.updateToMatch", json!({ "style": target }));
        assert_eq!([0, 3, 6].map(|off| shown_at(&s, 0, off).1), before, "{target}");
        assert_eq!(para(&s, 0).props_of_text(6).style.as_deref(), Some("Strong"), "{target}");
    }
}

/// The number of a heading, which its own style gives it, and a list it was put in.
#[test]
fn the_paragraph_keeps_its_number() {
    for direct in [false, true] {
        let mut s = document(["Heading 1", "Quote", "Normal"]);
        if direct {
            run(&mut s, "paragraph.numbering", json!({}));
        } else {
            run(&mut s, "list.define", json!({ "levels": [{ "style": "Heading 1" }], "apply": false }));
        }
        let number = shown(&s, 0).0.numbering;
        assert!(number.is_some());
        run(&mut s, "style.updateToMatch", json!({ "style": "Quote" }));
        assert_eq!((shown(&s, 0).0.numbering, shown(&s, 1).0.numbering), (number, None), "direct {direct}");
    }
}

/// A character style takes the formatting of the letters, and the text keeps it.
#[test]
fn a_character_style_takes_the_formatting_of_the_text_alone() {
    let mut s = document(["Heading 1", "Normal", "Normal"]);
    run(&mut s, "paragraph.set", json!({ "props": { "align": "center" } }));
    run(&mut s, "format.set", json!({ "props": { "italic": true } }));
    let before = shown(&s, 0);
    run(&mut s, "style.updateToMatch", json!({ "style": "Strong" }));
    assert_eq!(shown(&s, 0), before);
    assert_eq!(para(&s, 0).props.style.as_deref(), Some("Heading1"));
    let strong = s.doc.styles.get("Strong").unwrap_or_else(|| panic!("the style"));
    assert_eq!((strong.chr.italic, strong.chr.bold, strong.para.is_empty()), (Some(true), Some(true), true));
    // A table style shows tables.
    let refused = s.run("style.updateToMatch", &json!({ "style": "Table Grid" })).expect_err("no style of text").to_string();
    assert!(refused.contains("table.setStyle"), "{refused}");
    assert_eq!(shown(&s, 0), before);
}

/// The same after saving and opening again.
#[test]
fn what_matches_is_in_the_saved_file() {
    let mut s = document(["Normal", "Mine", "Normal"].map(|name| if name == "Mine" { "Heading 1" } else { name }));
    run(&mut s, "format.set", json!({ "props": { "fontSize": 30, "italic": true } }));
    run(&mut s, "style.updateToMatch", json!({ "style": "Heading 1" }));
    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap_or_else(|e| panic!("{e}"));
    let opened = Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap_or_else(|e| panic!("{e}")));
    for block in 0..2 {
        let (para, chr) = shown(&opened, block);
        assert_eq!((para.outline_level, chr.size, chr.italic, chr.bold), (Some(0), 30.0, true, false), "{block}");
    }
}

/// The turned off formatting of the style it is based on among it.
#[test]
fn what_the_style_turns_off_is_in_the_saved_file() {
    let mut s = document(["Normal"; 3]);
    run(&mut s, "style.add", json!({ "name": "Loud", "basedOn": "Normal", "fromSelection": false }));
    let loud = json!({ "style": "Loud", "marks": { "bold": true, "italic": true, "underline": "single", "strikethrough": "single", "caps": "all",
            "spacing": 2, "color": { "rgb": "#AA0000" }, "highlight": { "rgb": "#FFFF00" } },
        "paragraph": { "align": "center", "indentLeft": 20, "keepWithNext": true, "pageBreakBefore": true, "tabs": [{ "position": 50 }] } });
    run(&mut s, "style.set", loud);
    run(&mut s, "style.add", json!({ "name": "Quiet", "basedOn": "Loud", "fromSelection": false }));
    // A new style is given to the selected paragraph.
    run(&mut s, "paragraph.style", json!({ "style": "Normal" }));
    select(&mut s, 1, 0, 9);
    run(&mut s, "paragraph.style", json!({ "style": "Quiet" }));
    let before = shown(&s, 0);
    assert_ne!(plain(shown(&s, 1)), plain(before.clone()));
    select(&mut s, 0, 0, 9);
    run(&mut s, "style.updateToMatch", json!({ "style": "Quiet" }));
    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap_or_else(|e| panic!("{e}"));
    let opened = Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap_or_else(|e| panic!("{e}")));
    for block in 0..2 {
        let ((para, chr), (was, had)) = (plain(shown(&opened, block)), plain(before.clone()));
        assert_eq!((chr.bold, chr.italic, chr.underline, chr.strike, chr.caps), (had.bold, had.italic, had.underline, had.strike, had.caps));
        assert_eq!((chr.spacing, chr.color, chr.highlight, chr.size), (had.spacing, had.color, had.highlight, had.size));
        assert_eq!((para.align, para.indent_left, para.keep_next), (was.align, was.indent_left, was.keep_next));
        assert_eq!((para.page_break_before, para.tabs, para.space_after), (was.page_break_before, was.tabs, was.space_after));
    }
}

/// Text with nothing set on it follows its style, in this paragraph as in the others.
#[test]
fn text_with_no_formatting_of_its_own_follows_the_style() {
    for target in ["Normal", "Heading 1"] {
        let mut s = document(["Normal"; 3]);
        select(&mut s, 0, 6, 9);
        run(&mut s, "format.set", json!({ "props": { "italic": true } }));
        select(&mut s, 0, 0, 4);
        run(&mut s, "format.set", json!({ "props": { "bold": true, "fontSize": 20 } }));
        run(&mut s, "style.updateToMatch", json!({ "style": target }));
        let letters = [0, 4, 6].map(|off| shown_at(&s, 0, off).1);
        assert_eq!(letters[1], letters[0], "{target}");
        assert_eq!(letters[2], ResolvedChar { italic: true, italic_cs: true, ..letters[0].clone() }, "{target}: what is set on it stays");
        assert!(letters[0].bold && letters[0].size == 20.0);
    }
}

/// A character style wins over a paragraph style: text that has its colour over that of its
/// character style keeps it.
#[test]
fn a_link_keeps_the_colour_it_was_given() {
    for target in ["Normal", "Heading 1"] {
        let mut s = document(["Normal"; 3]);
        select(&mut s, 0, 4, 9);
        run(&mut s, "link.insert", json!({ "url": "https://example.com/" }));
        select(&mut s, 0, 0, 9);
        run(&mut s, "format.set", json!({ "props": { "color": { "rgb": "#AA0000" } } }));
        let before = [0, 6].map(|off| shown_at(&s, 0, off).1);
        assert_eq!(before[1].color, before[0].color);
        assert!(para(&s, 0).props_of_text(6).style.is_some(), "the link has its character style");
        select(&mut s, 0, 0, 2);
        run(&mut s, "style.updateToMatch", json!({ "style": target }));
        assert_eq!([0, 6].map(|off| shown_at(&s, 0, off).1), before, "{target}");
    }
}

/// Where the first line of paragraph `block` starts on the page.
fn start(s: &Session, block: usize) -> f32 {
    let pages = layout::layout(&s.doc, &mut layout::LayoutCache::new(), &Default::default()).pages;
    let lines = pages[0].items.iter().filter_map(|item| match item {
        Placed::Lines { para, x, .. } => Some(x + para.lines[0].xs[0]),
        _ => None,
    });
    lines.clone().nth(block).unwrap_or_else(|| panic!("paragraph {block}"))
}

/// In a list the indents of the level win over those of the style.
#[test]
fn a_list_paragraph_stays_where_it_is() {
    for target in ["Normal", "Quote", "Heading 1"] {
        for indent in [None, Some(72)] {
            let mut s = document(["Normal"; 3]);
            run(&mut s, "paragraph.numbering", json!({}));
            if let Some(indent) = indent {
                run(&mut s, "paragraph.set", json!({ "props": { "indentLeft": indent } }));
            }
            let before = start(&s, 0);
            run(&mut s, "style.updateToMatch", json!({ "style": target }));
            assert!((start(&s, 0) - before).abs() < 0.01, "{target}, {indent:?}: {} was {before}", start(&s, 0));
        }
    }
}

/// A paragraph of a style the document does not define takes the style that is made to match.
#[test]
fn a_style_the_document_does_not_define() {
    for params in [json!({}), json!({ "style": "Quote" })] {
        let mut s = document(["Normal"; 3]);
        run(&mut s, "format.set", json!({ "props": { "fontSize": 20 } }));
        let first = s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap_or_else(|e| panic!("{e}"));
        first.props.style = Some("Gone".into());
        let before = shown(&s, 0);
        assert_eq!(before.1.size, 20.0);
        run(&mut s, "style.updateToMatch", params.clone());
        assert_eq!(plain(shown(&s, 0)), plain(before), "{params}");
        assert!(para(&s, 0).props.style.as_deref().is_some_and(|id| s.doc.styles.get(id).is_some()), "{params}");
    }
}

/// A table style wins over the document defaults, and not over what a paragraph or its style sets.
#[test]
fn a_paragraph_in_a_table_looks_as_it_did() {
    let mut s = document(["Normal"; 3]);
    let after = shown(&s, 0).0.space_after;
    assert!(after > 0.0);
    run(&mut s, "paragraph.set", json!({ "props": { "spaceAfter": after } }));
    let grid = s.doc.styles.table_style("TableGrid").unwrap_or_else(|| panic!("the style")).para;
    let in_table = |s: &Session| s.doc.styles.resolve_para_in(&para(s, 0).props, Some(&grid)).space_after;
    assert_eq!(in_table(&s), after);
    run(&mut s, "style.updateToMatch", json!({ "style": "Quote" }));
    assert_eq!(in_table(&s), after);
}

/// What the paragraph has for itself: its drop cap and its content control.
#[test]
fn the_paragraph_keeps_its_drop_cap() {
    let mut s = document(["Normal"; 3]);
    run(&mut s, "dropCap.set", json!({ "lines": 3 }));
    for target in ["Normal", "Quote"] {
        run(&mut s, "style.updateToMatch", json!({ "style": target }));
        assert_eq!((shown(&s, 0).0.drop_cap, shown(&s, 1).0.drop_cap), (3, 0), "{target}");
        assert_eq!(s.doc.styles.get(target).and_then(|style| style.para.drop_cap), None, "{target}");
    }
}

/// A theme font is taken as one, where the style it is based on has the same font by name too.
#[test]
fn a_style_takes_a_theme_font() {
    let mut s = document(["Normal"; 3]);
    run(&mut s, "format.set", json!({ "props": { "themeFont": "major" } }));
    let font = shown(&s, 0).1.font;
    run(&mut s, "style.set", json!({ "style": "Normal", "marks": { "fontFamily": font } }));
    run(&mut s, "style.updateToMatch", json!({ "style": "Quote" }));
    let quote = s.doc.styles.get("Quote").unwrap_or_else(|| panic!("the style"));
    let held = quote.chr.font_theme.as_deref().map(|theme| theme.holding(&quote.chr));
    assert!(held.is_some_and(|theme| theme.latin.is_some()), "{:?}", quote.chr);
}

/// The mark of an empty paragraph is its text.
#[test]
fn an_empty_paragraph_leaves_its_formatting_to_the_style() {
    let mut s = document(["Normal"; 3]);
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "format.set", json!({ "props": { "fontSize": 30 } }));
    let mark = para(&s, 0).mark.clone();
    assert!(para(&s, 0).text.is_empty() && mark.size == Some(30.0), "{mark:?}");
    run(&mut s, "style.updateToMatch", json!({ "style": "Quote" }));
    assert_eq!((para(&s, 0).mark.size, shown(&s, 0).1.size), (None, 30.0));
}
