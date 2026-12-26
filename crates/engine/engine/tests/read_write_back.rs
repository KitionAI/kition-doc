//! A value a read answers goes back unchanged to the command that writes it, and the document
//! does not change: `format.state`'s character values to `format.set`, `drawing.describe`'s frame
//! to `drawing.transform`, `list.get`'s levels to `list.define`, `view.zoom`'s answer to
//! `view.zoom`, `paragraph.dialog`'s props to `paragraph.set`, `page.section` to `page.pageSetup`,
//! `change.options` to itself, and the colours reads answer to the colour commands. A command that makes an object answers its id; a parameter given under an old
//! name or with a word the command does not know is refused with the right name or words.

use kition_doc_engine::Session;
use kition_doc_engine::doc::{Document, Path, Pos, StoryRef};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// The document's body as stored.
fn body(s: &Session) -> Value {
    serde_json::to_value(&s.doc.body).unwrap()
}

/// One paragraph, "Quarterly results", its second word selected.
fn session() -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Quarterly results" }));
    run(&mut s, "select.range", json!({ "anchor": Pos::body(0, 10), "focus": Pos::body(0, 17) }));
    s
}

#[test]
fn format_state_goes_back_to_format_set_unchanged() {
    let mut s = session();
    run(&mut s, "format.fontName", json!({ "fontFamily": "Georgia" }));
    run(&mut s, "format.fontSize", json!({ "fontSize": 14 }));
    run(&mut s, "format.strikethrough", json!({ "value": true }));
    run(&mut s, "format.bold", json!({ "value": true }));
    run(&mut s, "format.italic", json!({ "value": false }));
    run(&mut s, "format.underline", json!({ "style": "wavy" }));
    run(&mut s, "format.color", json!({ "color": { "theme": "accent1", "mods": [{"kind": "luminanceMultiply", "amount": 0.75}] } }));
    let state = run(&mut s, "format.state", json!({}));
    let props = &state["props"];
    assert_eq!(
        (&props["fontFamily"], &props["fontSize"], &props["strikethrough"], &props["bold"], &props["italic"]),
        (&json!("Georgia"), &json!(14.0), &json!("single"), &json!(true), &json!(false)),
        "{state}"
    );
    assert_eq!(&props["underline"], &json!("wavy"), "{state}");
    assert_eq!(props["color"], json!({ "theme": "accent1", "mods": [{"kind": "luminanceMultiply", "amount": 0.75}] }), "{state}");
    assert_eq!(state["mixed"], json!([]), "{state}");
    let before = body(&s);
    run(&mut s, "format.set", json!({ "props": props }));
    assert_eq!(body(&s), before, "the values format.state read, written back, change nothing");
    assert_eq!(run(&mut s, "format.state", json!({})), state);
}

/// `format.state` answers what is set on the text apart from what its styles give it: a heading's
/// size and colour come from its style, so they are effective values only, and the props written
/// back do not set them on the text.
#[test]
fn format_state_keeps_direct_and_effective_values_apart() {
    let mut s = session();
    run(&mut s, "paragraph.style", json!({ "style": "Heading1" }));
    let state = run(&mut s, "format.state", json!({}));
    assert_eq!(state["effective"]["fontSize"], json!(20.0), "Heading 1 is 20 pt: {state}");
    assert!(state["props"].get("fontSize").is_none(), "the size is the style's, not the text's: {state}");
    assert_eq!(state["effective"]["paragraphStyle"], json!("Heading1"), "{state}");
    let before = body(&s);
    run(&mut s, "format.set", json!({ "props": state["props"] }));
    assert_eq!(body(&s), before, "writing back what is set on the text changes nothing");
    // Text whose characters set a member differently names it as mixed and leaves it out.
    run(&mut s, "select.range", json!({ "anchor": Pos::body(0, 10), "focus": Pos::body(0, 12) }));
    run(&mut s, "format.bold", json!({ "value": true }));
    run(&mut s, "select.range", json!({ "anchor": Pos::body(0, 10), "focus": Pos::body(0, 17) }));
    let state = run(&mut s, "format.state", json!({}));
    assert_eq!((state["mixed"].clone(), state["props"].get("bold")), (json!(["bold"]), None), "{state}");
    assert_eq!(state["effective"]["bold"], json!(false), "{state}");
}

#[test]
fn a_described_frame_goes_back_to_drawing_transform_unchanged() {
    let mut s = session();
    let id = run(
        &mut s,
        "drawing.insert",
        json!({ "geometry": { "preset": "rect" }, "frame": { "x": 120, "y": 200, "width": 160, "height": 90, "rotation": 30 }, "placement": { "page": "page:1" } }),
    )["id"]
        .as_str()
        .map(str::to_owned)
        .expect("drawing.insert answers the new object's id");
    let described = run(&mut s, "drawing.describe", json!({ "ids": [id] }));
    let frame = described["objects"][0]["frame"].clone();
    assert_eq!((&frame["width"], &frame["height"], &frame["rotation"]), (&json!(160.0), &json!(90.0), &json!(30.0)), "{described}");
    let before = body(&s);
    run(&mut s, "drawing.transform", json!({ "ids": [id], "frame": frame }));
    assert_eq!(body(&s), before, "the frame drawing.describe read, written back, changes nothing");
    assert_eq!(run(&mut s, "drawing.describe", json!({ "ids": [id] })), described);
}

#[test]
fn list_levels_go_back_to_list_define_unchanged() {
    let mut s = session();
    run(
        &mut s,
        "list.define",
        json!({ "levels": [{ "format": "decimal", "text": "%1.", "alignedAt": 0, "indentAt": 18, "fontFamily": "Arial", "bold": true }] }),
    );
    let got = run(&mut s, "list.get", json!({}));
    assert_eq!(got["levels"][0]["fontFamily"], "Arial", "{got}");
    let before = body(&s);
    run(&mut s, "list.define", json!({ "list": got["list"], "levels": got["levels"], "apply": false }));
    assert_eq!(run(&mut s, "list.get", json!({ "list": got["list"] })), got);
    assert_eq!(body(&s), before);
}

#[test]
fn the_zoom_view_zoom_answers_goes_back_to_it() {
    let mut s = session();
    let answer = run(&mut s, "view.zoom", json!({ "zoom": 1.3 }));
    assert_eq!(run(&mut s, "view.zoom", json!({ "zoom": answer["zoom"] })), answer);
    assert_eq!(run(&mut s, "view.zoomToActual", json!({}))["zoom"], 1.0);
}

#[test]
fn commands_that_make_an_object_answer_its_id() {
    let mut s = session();
    let chart = run(&mut s, "chart.insert", json!({ "kind": "pie" }));
    assert!(chart["id"].as_str().is_some_and(|id| !id.is_empty()), "{chart}");
    let stroke = run(&mut s, "ink.stroke", json!({ "page": 0, "points": [[100, 100], [160, 120]] }));
    assert!(stroke["id"].as_str().is_some_and(|id| !id.is_empty()), "{stroke}");
    let described = run(&mut s, "drawing.describe", json!({ "ids": [stroke["id"]] }));
    assert_eq!(described["objects"].as_array().map(Vec::len), Some(1), "{described}");
}

/// `paragraph.dialog` answers what the paragraph sets itself apart from what its style gives it:
/// `props` goes back to `paragraph.set` unchanged, `effective` is read only.
#[test]
fn paragraph_dialog_props_go_back_to_paragraph_set_unchanged() {
    let mut s = session();
    run(&mut s, "paragraph.style", json!({ "style": "Heading1" }));
    run(&mut s, "paragraph.set", json!({ "props": { "align": "center", "indentLeft": 18, "shading": { "rgb": "#FFEECC" } } }));
    let dialog = run(&mut s, "paragraph.dialog", json!({}));
    assert_eq!((&dialog["props"]["align"], &dialog["props"]["indentLeft"]), (&json!("center"), &json!(18.0)), "{dialog}");
    assert_eq!(dialog["props"]["shading"], json!({ "rgb": "#FFEECC" }), "{dialog}");
    assert!(dialog["props"].get("keepWithNext").is_none(), "Heading 1's keep with next is its style's, not the paragraph's: {dialog}");
    assert_eq!(dialog["effective"]["keepWithNext"], json!(true), "{dialog}");
    let before = body(&s);
    run(&mut s, "paragraph.set", json!({ "props": dialog["props"] }));
    assert_eq!(body(&s), before, "writing back what the paragraph sets changes nothing");
    assert_eq!(run(&mut s, "paragraph.dialog", json!({})), dialog);
}

/// `page.section`'s answer goes back to `page.pageSetup` unchanged.
#[test]
fn page_section_goes_back_to_page_setup_unchanged() {
    let mut s = session();
    run(&mut s, "page.pageSetup", json!({ "section": { "margins": { "left": 54 }, "orientation": "landscape", "differentFirstPage": true } }));
    let section = run(&mut s, "page.section", json!({}));
    assert_eq!((&section["margins"]["left"], &section["orientation"]), (&json!(54.0), &json!("landscape")), "{section}");
    let before = (body(&s), serde_json::to_value(&s.doc.last_section).unwrap());
    run(&mut s, "page.pageSetup", json!({ "section": section }));
    assert_eq!(
        (body(&s), serde_json::to_value(&s.doc.last_section).unwrap()),
        before,
        "the section page.section read, written back, changes nothing"
    );
    assert_eq!(run(&mut s, "page.section", json!({})), section);
}

/// The Track Changes Options `change.options` answers, colours included, go back to it
/// unchanged.
#[test]
fn change_options_go_back_to_change_options_unchanged() {
    let mut s = session();
    let set =
        run(&mut s, "change.options", json!({ "insertColor": { "rgb": "#00AA00" }, "changedLinesColor": { "auto": true }, "deleteMark": "hidden" }));
    assert_eq!((&set["insertColor"], &set["deleteColor"]), (&json!({ "rgb": "#00AA00" }), &json!({ "auto": true })), "{set}");
    assert_eq!(run(&mut s, "change.options", set.clone()), set);
    assert_eq!(run(&mut s, "change.options", json!({})), set);
}

/// A shape's colours `drawing.describe` reads go back to `shape.fill` and `shape.outline`
/// unchanged, and the colour `format.state` reads to `format.color`.
#[test]
fn read_colours_go_back_to_the_colour_commands_unchanged() {
    let mut s = session();
    run(&mut s, "format.color", json!({ "color": { "theme": "accent2", "mods": [{"kind": "luminanceMultiply", "amount": 0.5}] } }));
    let colour = run(&mut s, "format.state", json!({}))["props"]["color"].clone();
    let before = body(&s);
    run(&mut s, "format.color", json!({ "color": colour }));
    assert_eq!(body(&s), before);
    run(&mut s, "shape.insert", json!({ "kind": "ellipse", "fill": { "rgb": "#204080" }, "stroke": { "theme": "accent1" } }));
    let described = run(&mut s, "drawing.describe", json!({}));
    let shape = &described["objects"][0];
    assert_eq!(shape["fill"]["color"], json!({ "rgb": "#204080" }), "{described}");
    let before = body(&s);
    run(&mut s, "shape.fill", json!({ "color": shape["fill"]["color"] }));
    assert_eq!(shape["stroke"]["color"], json!({ "theme": "accent1" }), "{described}");
    run(&mut s, "shape.outline", json!({ "color": shape["stroke"]["color"] }));
    assert_eq!(body(&s), before, "the colours drawing.describe read, written back, change nothing");
}

/// The error of a refused parameter, which must name each of `words`.
fn refused(s: &mut Session, id: &str, params: Value, words: &[&str]) {
    let error = s.run(id, &params).expect_err(id).to_string();
    for word in words {
        assert!(error.contains(word), "{id}: the error names `{word}`: {error}");
    }
}

#[test]
fn an_old_name_or_an_unknown_word_is_refused_with_the_right_one() {
    let mut s = session();
    refused(&mut s, "format.underline", json!({ "style": "wave" }), &["style", "wave", "wavy", "dashed"]);
    refused(&mut s, "chart.insert", json!({ "type": "pie" }), &["kind", "type"]);
    refused(&mut s, "table.newStyle", json!({ "name": "Ledger", "wholeTable": { "size": 10 } }), &["size", "fontSize", "fontFamily"]);
    refused(&mut s, "view.zoom", json!({ "zoom": 150 }), &["zoom", "0.1", "5"]);
    refused(&mut s, "format.fontSize", json!({ "fontSize": 0 }), &["fontSize", "1638"]);
    refused(&mut s, "list.define", json!({ "levels": [{ "follow": "tabs" }] }), &["follow", "tab, space, nothing", "tabs"]);
    refused(&mut s, "list.define", json!({ "levels": [{ "font": "Arial" }] }), &["font", "fontFamily"]);
    refused(&mut s, "format.set", json!({ "props": { "size": 14 } }), &["size", "fontSize"]);
    refused(&mut s, "style.set", json!({ "style": "Normal", "marks": { "strike": "single" } }), &["strike", "strikethrough"]);
    refused(&mut s, "format.color", json!({ "color": "C00000" }), &["C00000", r##"{"rgb":"#C00000"}"##]);
    refused(&mut s, "paragraph.shading", json!({ "color": "accent1" }), &["accent1", r#"{"theme":"accent1"}"#]);
    refused(&mut s, "format.set", json!({ "props": { "shading": "FFFF00" } }), &["shading", r##"{"rgb":"#FFFF00"}"##]);
    refused(&mut s, "format.spacing", json!({ "points": 2 }), &["spacing", "points"]);
    refused(&mut s, "format.position", json!({ "points": 2 }), &["position", "points"]);
    refused(&mut s, "symbol.insert", json!({ "char": "x", "font": "Symbol" }), &["fontFamily", "font"]);
    refused(&mut s, "view.zoom", json!({ "percent": 150 }), &["zoom", "percent"]);
    refused(&mut s, "table.insert", json!({ "rows": 2, "cols": 3 }), &["columns", "cols"]);
    refused(&mut s, "mailMerge.labels", json!({ "cols": 2 }), &["columns", "cols"]);
    run(&mut s, "shape.insert", json!({ "kind": "rectangle" }));
    refused(&mut s, "shape.outline", json!({ "color": null, "dash": "lgDash" }), &["dash", "lgDash", "longDash"]);
    refused(&mut s, "shape.fill", json!({ "color": "#204080" }), &[r##"{"rgb":"#204080"}"##]);
    refused(&mut s, "shape.effects", json!({ "glow": { "size": 4, "transparency": 50 } }), &["opacity", "transparency"]);
}

/// The conformance document `basic.docx` reads back with the sizes it was written with: its
/// Heading 1 title at 20 pt and its two Normal paragraphs at 12 pt, all set by their styles, so
/// none of them sets a size on its text.
#[test]
fn the_conformance_documents_sizes_read_back() {
    let bytes = include_bytes!("../../../../conformance/basic.docx");
    let mut s = Session::new(kition_doc_engine::io::open_bytes("basic.docx", bytes).unwrap());
    for (block, size) in [(0, 20.0), (1, 12.0), (2, 12.0)] {
        let len = s.doc.body[block].as_para().map(|p| p.scalar_len()).unwrap();
        run(&mut s, "select.range", json!({ "anchor": Pos::body(block, 0), "focus": Pos::body(block, len) }));
        let state = run(&mut s, "format.state", json!({}));
        assert_eq!(state["effective"]["fontSize"], json!(size), "block {block}: {state}");
        assert!(state["props"].get("fontSize").is_none(), "block {block}: {state}");
        assert_eq!(state["effective"]["fontFamily"], json!("Source Serif 4"), "block {block}: {state}");
    }
}

/// A theme font written alone takes effect on text that has a font of its own: the text is in the
/// theme's font, follows it, and its other scripts keep theirs.
#[test]
fn a_theme_font_alone_replaces_a_direct_font() {
    let mut s = session();
    run(&mut s, "format.set", json!({ "props": { "fontFamily": "Georgia", "fontFamilyEastAsian": "SimSun" } }));
    run(&mut s, "format.set", json!({ "props": { "themeFont": "major" } }));
    let props = run(&mut s, "format.state", json!({}))["props"].clone();
    assert_eq!(props["themeFont"], json!("major"), "{props}");
    assert_eq!(props["fontFamily"], json!(s.doc.theme.fonts.major.latin), "{props}");
    assert_eq!(props["fontFamilyEastAsian"], json!("SimSun"), "{props}");
    // A family written after it is the text's font again, not the theme's.
    run(&mut s, "format.set", json!({ "props": { "fontFamily": "Georgia" } }));
    let props = run(&mut s, "format.state", json!({}))["props"].clone();
    assert_eq!((&props["fontFamily"], props.get("themeFont").filter(|v| !v.is_null())), (&json!("Georgia"), None), "{props}");
}

/// A text box's paragraphs take their indents and spacing in `drawing.text` as `drawing.describe`
/// reads them, saved in a `.docx`; a value past what a paragraph takes is refused by name.
#[test]
fn a_text_boxs_indents_and_spacing_read_as_written() {
    let mut s = session();
    let id = run(
        &mut s,
        "drawing.insert",
        json!({ "kind": "textBox", "frame": { "x": 40, "y": 40, "width": 300, "height": 200 }, "text": { "paragraphs": [{ "runs": [{ "text": "a" }] }] } }),
    )["id"]
        .clone();
    let paragraphs = json!([
        { "runs": [{ "text": "b" }], "indentLeft": 12, "indentRight": 6, "indentFirstLine": -6, "lineSpacing": 1.2,
          "spaceBefore": { "points": 6 }, "spaceAfter": { "points": 0 } },
        { "runs": [{ "text": "c" }], "lineSpacing": { "points": 18 } },
    ]);
    run(&mut s, "drawing.text", json!({ "ids": [id], "text": { "paragraphs": paragraphs } }));
    let described = |s: &mut Session| run(s, "drawing.describe", json!({ "ids": [id] }))["objects"][0]["text"]["paragraphs"].clone();
    let holds = |read: &Value| {
        for (i, given) in paragraphs.as_array().unwrap().iter().enumerate() {
            for (member, value) in given.as_object().unwrap().iter().filter(|(member, _)| *member != "runs") {
                let read = &read[i][member];
                let same = read == value || read.as_f64().is_some_and(|n| Some(n) == value.as_f64()) || {
                    let points = |v: &Value| v["points"].as_f64();
                    points(read).is_some() && points(read) == points(value)
                };
                assert!(same, "{i} {member}: {read}, not {value}");
            }
        }
    };
    holds(&described(&mut s));
    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    let mut s = Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap());
    holds(&described(&mut s));
    let text = |member: &str, value: Value| {
        let mut paragraph = json!({ "runs": [{ "text": "d" }] });
        paragraph[member] = value;
        json!({ "ids": [id], "text": { "paragraphs": [paragraph] } })
    };
    for (member, value, said) in
        [("indentLeft", json!(5000), "indents"), ("spaceBefore", json!({ "points": -3 }), "spac"), ("lineSpacing", json!(1000), "pacing")]
    {
        let refused = s.run("drawing.text", &text(member, value)).unwrap_err().to_string();
        assert!(refused.contains(said), "{member}: {refused}");
    }
}

/// The list commands act in a text box's text as in the body, with the caret in it: its paragraphs
/// are bulleted, lettered and put a level deeper, and a `.docx` keeps them.
#[test]
fn a_text_boxs_paragraphs_take_the_list_commands() {
    let mut s = session();
    let words = json!([{ "runs": [{ "text": "a" }] }, { "runs": [{ "text": "b" }] }, { "runs": [{ "text": "c" }] }]);
    run(&mut s, "drawing.insert", json!({ "kind": "textBox", "frame": { "width": 300, "height": 200 }, "text": { "paragraphs": words } }));
    let boxed = |s: &Session| {
        let has = |story: &StoryRef| s.doc.para(*story, &Path::top(0)).is_some_and(|p| p.text == "a");
        s.doc.parts.keys().map(|id| StoryRef::Part(*id)).find(has).unwrap_or_else(|| panic!("no text box"))
    };
    let story = boxed(&s);
    let mut list = |command: &str, params: Value, from: usize, to: usize| {
        let at = |index: usize, off: usize| Pos::new(story, Path::top(index), off);
        run(&mut s, "select.range", json!({ "anchor": at(from, 0), "focus": at(to, 1) }));
        run(&mut s, command, params);
    };
    list("paragraph.bullets", json!({}), 0, 0);
    list("paragraph.numbering", json!({ "kind": "upperLetter" }), 1, 2);
    list("paragraph.listLevel", json!({ "level": 1 }), 2, 2);
    // Each paragraph's list: its number format, label and level; and whether another shares it.
    let lists = |s: &Session| {
        let story = boxed(s);
        let own: Vec<_> = (0..3).map(|i| s.doc.para(story, &Path::top(i)).unwrap().props.numbering.unwrap()).collect();
        let shown: Vec<_> = own.iter().map(|n| (s.doc.numbering.level(n.num, n.level).map(|l| (l.format, l.text.clone())), n.level)).collect();
        (shown, own[0].num == own[1].num, own[1].num == own[2].num)
    };
    let made = lists(&s);
    let format = |i: usize| serde_json::to_value(made.0[i].0.as_ref().unwrap().0).unwrap();
    assert_eq!((format(0), format(1)), (json!("bullet"), json!("upperLetter")), "{made:?}");
    assert_eq!((made.0[2].1, made.1, made.2), (1, false, true), "{made:?}");
    assert_eq!(s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().props.numbering, None, "the body is in no list");
    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    assert_eq!(lists(&Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap())), made, "as the file keeps them");
}

/// `drawing.text` writes a list in a text box as `drawing.describe` reads it: a bullet or a number,
/// its level, its colour and its size against the text's. A `.docx` keeps it. Paragraphs marked
/// alike are one list, which goes on past its deeper levels and ends at a paragraph in none.
#[test]
fn a_text_boxs_lists_read_as_written() {
    const MEMBERS: [&str; 4] = ["bullet", "level", "bulletColor", "bulletSize"];
    let mut s = session();
    let boxed = json!({ "kind": "textBox", "frame": { "width": 300, "height": 300 }, "text": { "paragraphs": [{ "runs": [{ "text": "a" }] }] } });
    let id = run(&mut s, "drawing.insert", boxed)["id"].clone();
    let first =
        json!({ "bullet": { "kind": "numbered", "scheme": "arabicPeriod", "startAt": 3 }, "bulletColor": { "rgb": "#1E3A8A" }, "bulletSize": 0.5 });
    let dash = json!({ "bullet": { "kind": "character", "character": "\u{2013}" }, "level": 1 });
    let roman = json!({ "bullet": { "kind": "numbered", "scheme": "upperRomanParenRight" } });
    let marks = [first.clone(), dash, first, json!({}), roman.clone(), roman];
    let paragraph = |mark: &Value, text: &str| {
        let mut paragraph = mark.clone();
        paragraph["runs"] = json!([{ "text": text, "fontSize": 20 }]);
        paragraph
    };
    let given: Vec<Value> = marks.iter().map(|mark| paragraph(mark, "item")).collect();
    let write = |s: &mut Session, paragraphs: &[Value]| run(s, "drawing.text", json!({ "ids": [id], "text": { "paragraphs": paragraphs } }));
    let read = |s: &mut Session| run(s, "drawing.describe", json!({ "ids": [id] }))["objects"][0]["text"]["paragraphs"].as_array().unwrap().clone();
    let lists = |s: &Session| -> Vec<_> {
        let story = *s.doc.parts.keys().next().unwrap();
        s.doc.parts[&story].blocks.iter().map(|block| block.as_para().unwrap().props.numbering.map(|n| (n.num, n.level))).collect()
    };
    let as_written = |s: &mut Session| {
        for (i, (read, mark)) in read(s).iter().zip(&marks).enumerate() {
            for member in MEMBERS {
                assert_eq!(read[member], mark[member], "{member} of paragraph {i}: {read}");
            }
        }
    };
    write(&mut s, &given);
    as_written(&mut s);
    let made = lists(&s);
    let (Some((first, 0)), Some((roman, 0))) = (made[0], made[4]) else { panic!("{made:?}") };
    assert_eq!(made, [Some((first, 0)), Some((first, 1)), Some((first, 0)), None, Some((roman, 0)), Some((roman, 0))]);
    assert_ne!(first, roman);
    // The numbers the box shows.
    let shown: Vec<String> = s
        .layout()
        .pages
        .iter()
        .flat_map(|page| &page.items)
        .filter_map(|item| match item {
            kition_doc_engine::layout::Placed::Lines { story: StoryRef::Part(_), para, l0: 0, .. } => {
                para.label.as_ref().map(|label| label.text.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["3.", "\u{2013}", "4.", "I)", "II)"]);

    // Read, changed and written back: each stays in its list, and what is added goes on with it.
    let mut changed = read(&mut s);
    changed[2]["runs"][0]["text"] = json!("changed");
    changed.push(changed[5].clone());
    write(&mut s, &changed);
    assert_eq!(lists(&s), [&made[..], &[Some((roman, 0))]].concat());

    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    let mut saved = Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap());
    as_written(&mut saved);

    // `none` takes a paragraph out of its list, whatever else it was read with.
    changed[0]["bullet"] = json!({ "kind": "none" });
    write(&mut s, &changed);
    assert_eq!(lists(&s)[..2], [None, made[1]]);

    for (mark, said) in [
        (json!({ "level": 1 }), "bullet"),
        (json!({ "bulletColor": { "rgb": "#1E3A8A" } }), "bullet"),
        (json!({ "bullet": { "kind": "picture", "media": "m" } }), "not a picture"),
        (json!({ "bullet": { "kind": "character", "character": "ab" } }), "one visible character"),
        (json!({ "bullet": { "kind": "numbered", "scheme": "hebrewAlphabetMinus" } }), "arabicPeriod"),
    ] {
        let refused = s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": [paragraph(&mark, "d")] } })).unwrap_err().to_string();
        assert!(refused.contains(said), "{mark}: {refused}");
    }
    assert_eq!(lists(&s).len(), 7, "a refused text changes nothing");
}

/// A list's mark has the size its own text asks for: neighbours marked alike over text of different
/// sizes have one count, text made larger or smaller keeps its number, and a `.docx` keeps it all.
#[test]
fn a_lists_marks_follow_the_size_of_their_text() {
    let number = json!({ "kind": "numbered", "scheme": "arabicPeriod", "startAt": 3 });
    let dash = json!({ "kind": "character", "character": "\u{2013}" });
    let marks = [&number, &number, &number, &number, &dash, &dash];
    let paragraph = |bullet: &Value, size: f64| json!({ "bullet": bullet, "bulletSize": 0.5, "runs": [{ "text": "item", "fontSize": size }] });
    let mut sizes = [20.0, 10.0, 20.0, 10.0, 20.0, 10.0];
    let given: Vec<Value> = marks.iter().zip(sizes).map(|(bullet, size)| paragraph(bullet, size)).collect();

    let mut s = session();
    let boxed = json!({ "kind": "textBox", "frame": { "width": 300, "height": 400 }, "text": { "paragraphs": given } });
    let id = run(&mut s, "drawing.insert", boxed)["id"].clone();
    let read = |s: &mut Session| run(s, "drawing.describe", json!({ "ids": [id] }))["objects"][0]["text"]["paragraphs"].as_array().unwrap().clone();
    let holds = |s: &mut Session, sizes: &[f64], when: &str| {
        for (i, (read, size)) in read(s).iter().zip(sizes).enumerate() {
            let is = (&read["bullet"], read["bulletSize"].as_f64(), read["runs"][0]["fontSize"].as_f64());
            assert_eq!(is, (marks[i], Some(0.5), Some(*size)), "{when}, paragraph {i}: {read}");
        }
        let pages = s.layout().pages.clone();
        let label = |item: &kition_doc_engine::layout::Placed| match item {
            kition_doc_engine::layout::Placed::Lines { story: StoryRef::Part(_), para, l0: 0, .. } => {
                para.label.as_ref().map(|label| label.text.clone())
            }
            _ => None,
        };
        let shown: Vec<String> = pages.iter().flat_map(|page| &page.items).filter_map(label).collect();
        assert_eq!(shown, ["3.", "4.", "5.", "6.", "\u{2013}", "\u{2013}"], "{when}");
    };
    let reopened = |s: &Session| {
        let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap();
        Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap())
    };
    holds(&mut s, &sizes, "written");
    holds(&mut reopened(&s), &sizes, "saved");

    // The first of the list, one in it, and a bullet.
    for (i, size) in [(0, 10.0), (2, 36.0), (5, 24.0)] {
        let mut changed = read(&mut s);
        changed[i]["runs"][0]["fontSize"] = json!(size);
        sizes[i] = size;
        run(&mut s, "drawing.text", json!({ "ids": [id], "text": { "paragraphs": changed } }));
        holds(&mut s, &sizes, &format!("paragraph {i} of {size} points"));
        holds(&mut reopened(&s), &sizes, &format!("paragraph {i} of {size} points, saved"));
    }

    // Written back as it is read, each stays in the list it is in.
    let lists = |s: &Session| s.doc.numbering.nums.len();
    let (there, same) = (lists(&s), read(&mut s));
    run(&mut s, "drawing.text", json!({ "ids": [id], "text": { "paragraphs": same } }));
    assert_eq!(lists(&s), there);
}

/// Marks of nearly one size keep each its own, in a file to the half point. Their size does not start
/// the count again.
#[test]
fn marks_of_nearly_one_size_keep_their_own() {
    let number = json!({ "kind": "numbered", "scheme": "arabicPeriod", "startAt": 3 });
    let dash = json!({ "kind": "character", "character": "\u{2013}" });
    let marks = [(&number, 0.52), (&number, 0.54), (&number, 0.52), (&dash, 0.52), (&dash, 0.54)];
    let paragraph = |(bullet, size): &(&Value, f64)| json!({ "bullet": bullet, "bulletSize": size, "runs": [{ "text": "item", "fontSize": 10 }] });
    let given: Vec<Value> = marks.iter().map(paragraph).collect();
    let mut s = session();
    let boxed = json!({ "kind": "textBox", "frame": { "width": 300, "height": 400 }, "text": { "paragraphs": given } });
    let id = run(&mut s, "drawing.insert", boxed)["id"].clone();
    let read = |s: &mut Session| run(s, "drawing.describe", json!({ "ids": [id] }))["objects"][0]["text"]["paragraphs"].as_array().unwrap().clone();
    let holds = |s: &mut Session, sizes: [f64; 5], when: &str| {
        let is: Vec<f64> = read(s).iter().map(|paragraph| paragraph["bulletSize"].as_f64().unwrap()).collect();
        assert_eq!(is, sizes, "{when}");
        let label = |item: &kition_doc_engine::layout::Placed| match item {
            kition_doc_engine::layout::Placed::Lines { story: StoryRef::Part(_), para, l0: 0, .. } => {
                para.label.as_ref().map(|label| label.text.clone())
            }
            _ => None,
        };
        let shown: Vec<String> = s.layout().pages.iter().flat_map(|page| &page.items).filter_map(label).collect();
        assert_eq!(shown, ["3.", "4.", "5.", "\u{2013}", "\u{2013}"], "{when}");
    };
    holds(&mut s, [0.52, 0.54, 0.52, 0.52, 0.54], "written");
    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    let mut saved = Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap());
    // 5.2 and 5.4 points are 5 and 5.5.
    holds(&mut saved, [0.5, 0.55, 0.5, 0.5, 0.55], "saved");
    // Written back as it is read, each stays in the list it is in.
    let (there, same) = (saved.doc.numbering.nums.len(), read(&mut saved));
    run(&mut saved, "drawing.text", json!({ "ids": [id], "text": { "paragraphs": same } }));
    assert_eq!(saved.doc.numbering.nums.len(), there);
    holds(&mut saved, [0.5, 0.55, 0.5, 0.5, 0.55], "written back");
}

/// A line's arrowheads, cap and join are written as `drawing.describe` reads them and saved in a
/// `.docx`; they were dropped without a word. One not given stays as it is.
#[test]
fn a_lines_ends_read_as_written() {
    let mut s = session();
    let given = json!({ "color": { "rgb": "#204080" }, "width": 2, "cap": "round", "join": "bevel",
        "head": { "kind": "oval" }, "tail": { "kind": "triangle", "width": "large" } });
    let line = json!({ "geometry": { "preset": "line" }, "frame": { "width": 200, "height": 20 }, "stroke": given });
    let id = run(&mut s, "drawing.insert", line)["id"].clone();
    let stroke = |s: &mut Session| run(s, "drawing.describe", json!({ "ids": [id] }))["objects"][0]["stroke"].clone();
    let holds = |read: &Value, given: &Value| {
        for (member, value) in given.as_object().unwrap() {
            let same = read[member] == *value || read[member].as_f64().is_some_and(|n| Some(n) == value.as_f64());
            assert!(same, "{member}: {read}, not {value}");
        }
    };
    holds(&stroke(&mut s), &given);
    // The other end changed, the rest as it was.
    run(&mut s, "drawing.format", json!({ "ids": [id], "stroke": { "head": { "kind": "none" }, "width": 3 } }));
    let mut changed = given.clone();
    changed["head"] = json!({ "kind": "none" });
    changed["width"] = json!(3);
    holds(&stroke(&mut s), &changed);
    run(&mut s, "drawing.format", json!({ "ids": [id], "stroke": { "head": { "kind": "stealth" } } }));
    changed["head"] = json!({ "kind": "stealth" });
    let bytes = kition_doc_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    let mut s = Session::new(kition_doc_engine::io::open_bytes("a.docx", &bytes).unwrap());
    holds(&stroke(&mut s), &changed);
}
