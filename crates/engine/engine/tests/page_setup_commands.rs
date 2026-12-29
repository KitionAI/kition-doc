//! Page setup through the commands an agent uses: a partial
//! `page.pageSetup` changes only what it names, `page.size` keeps a landscape size,
//! vertical alignment is drawn, and keep with next holds at the foot of a page and a column.

use kition_doc_engine::{
    Session,
    doc::{Document, StoryRef},
    layout::Placed,
};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.run(command, &params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn session() -> Session {
    Session::new(Document::new())
}

fn type_paragraphs(s: &mut Session, texts: &[&str]) {
    for (index, text) in texts.iter().enumerate() {
        if index > 0 {
            run(s, "text.newParagraph", json!({}));
        }
        run(s, "text.insert", json!({ "text": text }));
    }
}

/// The page and top of the first line of the body paragraph that starts with `text`.
fn where_is(s: &mut Session, text: &str) -> (usize, f32) {
    let layout = s.layout();
    let doc = &s.doc;
    for (index, page) in layout.pages.iter().enumerate() {
        for item in &page.items {
            if let Placed::Lines { story: StoryRef::Body, path, l0: 0, y, .. } = item
                && doc.para(StoryRef::Body, path).is_some_and(|p| p.text.starts_with(text))
            {
                return (index, *y);
            }
        }
    }
    panic!("no paragraph starts with {text}")
}

#[test]
fn a_partial_page_setup_changes_only_the_fields_it_names() {
    let mut s = session();
    run(&mut s, "page.size", json!({ "name": "a4" }));
    let set = run(&mut s, "page.pageSetup", json!({ "section": { "margins": { "left": 90 }, "verticalAlign": "center" } }));
    assert_eq!(set["margins"]["left"], 90.0);
    assert_eq!(set["verticalAlign"], "center");
    // Still A4 (595.3 x 841.9 pt), with the other margins as they were.
    assert!((set["pageSize"]["width"].as_f64().unwrap() - 595.3).abs() < 0.5, "{set}");
    assert!((set["pageSize"]["height"].as_f64().unwrap() - 841.9).abs() < 0.5, "{set}");
    assert_eq!(set["margins"]["right"], 72.0);
    // A field it does not know (here an old name of `pageSize.width`) is refused, not dropped.
    assert!(s.run("page.pageSetup", &json!({ "section": { "pageW": 400 } })).is_err());
}

/// The page's width, height and orientation as `section` has them.
fn paper(section: &Value) -> (f64, f64, &str) {
    let side = |name: &str| section["pageSize"][name].as_f64().unwrap();
    (side("width"), side("height"), section["orientation"].as_str().unwrap())
}

fn set_up(s: &mut Session, section: Value) -> Value {
    run(s, "page.pageSetup", json!({ "section": section }))
}

/// `page.pageSetup` called the page landscape and left its paper upright, in the answer, on the
/// screen and in a PDF.
#[test]
fn an_orientation_set_by_page_setup_turns_the_page() {
    let mut s = session();
    set_up(&mut s, json!({ "margins": { "left": 54 } }));
    let landscape = set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(paper(&landscape), (792.0, 612.0, "landscape"));
    assert_eq!((s.layout().pages[0].w, s.layout().pages[0].h), (792.0, 612.0));
    // As `page.orientation` turns it, margins too, and only once.
    let mut by_hand = session();
    set_up(&mut by_hand, json!({ "margins": { "left": 54 } }));
    assert_eq!(run(&mut by_hand, "page.orientation", json!({ "value": "landscape" })), landscape);
    assert_eq!(set_up(&mut s, json!({ "orientation": "landscape" })), landscape);
    let back = set_up(&mut s, json!({ "orientation": "portrait" }));
    assert_eq!((paper(&back), &back["margins"]["left"]), ((612.0, 792.0, "portrait"), &json!(54.0)));
    // A margin named with it is the turned page's.
    let set = set_up(&mut s, json!({ "orientation": "landscape", "margins": { "left": 100 } }));
    assert_eq!((paper(&set), &set["margins"]["left"], &set["margins"]["top"]), ((792.0, 612.0, "landscape"), &json!(100.0), &json!(54.0)));
}

#[test]
fn a_page_size_and_an_orientation_agree() {
    // A size alone says which way the page lies, one side of it too.
    let mut s = session();
    assert_eq!(paper(&set_up(&mut s, json!({ "pageSize": { "width": 800, "height": 600 } }))), (800.0, 600.0, "landscape"));
    assert_eq!(paper(&set_up(&mut s, json!({ "pageSize": { "height": 1000 } }))), (800.0, 1000.0, "portrait"));
    // Of both, the orientation says which side is the long one.
    let a4 = json!({ "width": 595, "height": 842 });
    assert_eq!(paper(&set_up(&mut s, json!({ "orientation": "landscape", "pageSize": a4 }))), (842.0, 595.0, "landscape"));
    assert_eq!(paper(&set_up(&mut s, json!({ "orientation": "landscape", "pageSize": a4 }))), (842.0, 595.0, "landscape"));
    assert_eq!(paper(&set_up(&mut s, json!({ "orientation": "portrait", "pageSize": a4 }))), (595.0, 842.0, "portrait"));
    // One side given with an orientation is the turned page's, and asked for again changes nothing.
    let mut s = session();
    for _ in 0..2 {
        assert_eq!(paper(&set_up(&mut s, json!({ "orientation": "landscape", "pageSize": { "width": 700 } }))), (700.0, 612.0, "landscape"));
    }
    let before = run(&mut s, "page.section", json!({}));
    let error = s.run("page.pageSetup", &json!({ "section": { "orientation": "landscape", "pageSize": { "width": 500 } } })).unwrap_err().to_string();
    assert!(error.contains("both its sides"), "{error}");
    assert_eq!(run(&mut s, "page.section", json!({})), before);
    // The margins turn with the paper, whether its size is given or not.
    let mut s = session();
    set_up(&mut s, json!({ "margins": { "left": 54 } }));
    let turned = set_up(&mut s, json!({ "orientation": "landscape", "pageSize": a4 }));
    assert_eq!((paper(&turned), &turned["margins"]["top"], &turned["margins"]["left"]), ((842.0, 595.0, "landscape"), &json!(54.0), &json!(72.0)));
    // The whole section, read and written back with the other orientation.
    let mut s = session();
    set_up(&mut s, json!({ "pageSize": a4 }));
    let mut section = run(&mut s, "page.section", json!({}));
    section["orientation"] = json!("landscape");
    assert_eq!(paper(&set_up(&mut s, section)), (842.0, 595.0, "landscape"));
    for orientation in [json!("sideways"), Value::Null] {
        assert!(s.run("page.pageSetup", &json!({ "section": { "orientation": orientation } })).is_err());
    }
    assert_eq!(paper(&run(&mut s, "page.section", json!({}))), (842.0, 595.0, "landscape"));
}

/// A page called landscape whose paper stands upright, as the command used to leave it, is turned
/// when it is asked for again, and stays as it is when only read and written back.
#[test]
fn a_page_called_landscape_that_stands_upright_can_be_turned() {
    let mut s = session();
    s.doc.last_section.landscape = true;
    let section = run(&mut s, "page.section", json!({}));
    assert_eq!(set_up(&mut s, section.clone()), section);
    assert_eq!(paper(&set_up(&mut s, json!({ "orientation": "landscape" }))), (792.0, 612.0, "landscape"));
    // Written back with anything else in it, it is asked to be what it is called.
    for (member, value) in [("verticalAlign", json!("center")), ("pageSize", json!({}))] {
        s.doc.last_section = kition_doc_doc::section::SectionProps { landscape: true, ..Default::default() };
        let mut other = section.clone();
        assert!(other.get(member).is_some(), "{other}");
        other[member] = value;
        assert_eq!(paper(&set_up(&mut s, other)), (792.0, 612.0, "landscape"), "{member}");
    }
    // A size without a side says nothing.
    s.doc.last_section = kition_doc_doc::section::SectionProps { landscape: true, page_height: 612.0, margin_left: 50.0, ..Default::default() };
    let square = run(&mut s, "page.section", json!({}));
    assert_eq!(set_up(&mut s, json!({ "pageSize": {} })), square);
    // The paper it has, named with the orientation, is no reason to leave it upright.
    s.doc.last_section = kition_doc_doc::section::SectionProps { landscape: true, ..Default::default() };
    let same = json!({ "orientation": "landscape", "pageSize": { "width": 612, "height": 792 } });
    assert_eq!(paper(&set_up(&mut s, same)), (792.0, 612.0, "landscape"));
    // Turned over without saying which way, or given a named paper, it goes by how it stands.
    s.doc.last_section = kition_doc_doc::section::SectionProps { landscape: true, ..Default::default() };
    assert_eq!(paper(&run(&mut s, "page.orientation", json!({}))), (792.0, 612.0, "landscape"));
    s.doc.last_section = kition_doc_doc::section::SectionProps { landscape: true, ..Default::default() };
    let a4 = run(&mut s, "page.size", json!({ "name": "a4" }));
    assert!(a4["pageSize"]["width"].as_f64() < a4["pageSize"]["height"].as_f64() && a4["orientation"] == "portrait", "{a4}");
}

/// Each section of the selection is turned from its own paper.
#[test]
fn every_section_of_the_selection_is_turned() {
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "text.insert", json!({ "text": "Second" }));
    set_up(&mut s, json!({ "pageSize": { "width": 500, "height": 700 } }));
    run(&mut s, "edit.selectAll", json!({}));
    set_up(&mut s, json!({ "orientation": "landscape" }));
    let pages = |s: &Session| -> Vec<_> { s.doc.sections().iter().map(|(_, x)| (x.page_width, x.page_height, x.landscape)).collect() };
    assert_eq!(pages(&s), [(792.0, 612.0, true), (700.0, 500.0, true)]);
    // What one of them can not take, none takes: 550 pt is a landscape width for the second alone.
    assert!(s.run("page.pageSetup", &json!({ "section": { "orientation": "landscape", "pageSize": { "width": 550 } } })).is_err());
    assert_eq!(pages(&s), [(792.0, 612.0, true), (700.0, 500.0, true)]);
}

/// The section that can not take it is the last one asked: the first, which could, is as it was.
#[test]
fn no_section_is_changed_when_the_last_can_not_be() {
    let mut s = session();
    set_up(&mut s, json!({ "pageSize": { "width": 500, "height": 700 } }));
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "text.insert", json!({ "text": "Second" }));
    set_up(&mut s, json!({ "pageSize": { "width": 612, "height": 792 } }));
    run(&mut s, "edit.selectAll", json!({}));
    let papers = |s: &Session| -> Vec<_> { s.doc.sections().iter().map(|(_, x)| (x.page_width, x.page_height, x.landscape)).collect() };
    let before = papers(&s);
    assert_eq!(before, [(500.0, 700.0, false), (612.0, 792.0, false)]);
    let asked = json!({ "section": { "orientation": "landscape", "pageSize": { "width": 550 } } });
    assert!(s.run("page.pageSetup", &asked).is_err());
    assert_eq!(papers(&s), before);
    // The first alone takes it.
    s.sel = kition_doc_engine::Selection::caret(kition_doc_doc::Pos::body(0, 0));
    run(&mut s, "page.pageSetup", asked);
    assert_eq!(papers(&s), [(550.0, 500.0, true), before[1]]);
}

/// Selects the paragraph the first section ends with.
fn select_first_section_end(s: &mut Session) {
    let caret = kition_doc_doc::Pos::body(s.doc.sections()[0].0, 0);
    s.sel = kition_doc_engine::Selection { anchor: caret.clone(), focus: caret };
    run(s, "select.paragraph", json!({}));
}

/// Turning the last paragraph of a section turned the next section too: a selected paragraph ends at
/// the start of the next one.
#[test]
fn a_selected_paragraph_is_of_its_own_section() {
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "text.insert", json!({ "text": "Second" }));
    select_first_section_end(&mut s);
    let first = set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(paper(&first), (792.0, 612.0, "landscape"));
    let pages = |s: &Session| -> Vec<_> { s.doc.sections().iter().map(|(_, x)| x.landscape).collect() };
    assert_eq!(pages(&s), [true, false]);
    // So do the other commands of one section.
    let before = s.doc.last_section.clone();
    for (command, params) in [
        ("page.borders", json!({ "kind": "box" })),
        ("headerFooter.position", json!({ "header": 20, "footer": 20 })),
        ("header.insert", json!({ "text": "Top" })),
    ] {
        select_first_section_end(&mut s);
        run(&mut s, command, params);
        let first = s.doc.sections()[0].1.clone();
        assert!(first != before && s.doc.last_section == before, "{command}");
    }
    assert!(s.doc.sections()[0].1.headers.default.is_some());
    select_first_section_end(&mut s);
    run(&mut s, "page.linkToPrevious", json!({}));
    assert!(s.doc.sections()[0].1.headers.default.is_none());
    // Also when the next section starts with an empty paragraph, the document's last.
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    select_first_section_end(&mut s);
    set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(pages(&s), [true, false]);
    // The whole document is selected with that paragraph.
    let mut s = session();
    type_paragraphs(&mut s, &["First", "Second"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "edit.selectAll", json!({}));
    set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(pages(&s), [true, true]);
}

/// Several paragraphs selected to the end of a section, and a selection that ends where the next one
/// begins with a table.
#[test]
fn a_selection_to_the_end_of_a_section_is_of_that_section() {
    let landscape = |s: &Session| -> Vec<bool> { s.doc.sections().iter().map(|(_, x)| x.landscape).collect() };
    let mut s = session();
    type_paragraphs(&mut s, &["First", "Second"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "text.insert", json!({ "text": "Third" }));
    let start = kition_doc_doc::Pos::body(0, 0);
    let end = kition_doc_doc::Pos::body(s.doc.sections()[0].0 + 1, 0);
    s.sel = kition_doc_engine::Selection { anchor: start.clone(), focus: end };
    set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(landscape(&s), [true, false]);
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "table.insert", json!({ "rows": 1, "columns": 1 }));
    let table = s.doc.sections()[0].0 + 1;
    assert!(matches!(&*s.doc.body[table], kition_doc_doc::Block::Table(_)));
    let cell = kition_doc_doc::Pos::new(kition_doc_doc::StoryRef::Body, kition_doc_doc::Path(vec![table as u32, 0, 0, 0]), 0);
    s.sel = kition_doc_engine::Selection { anchor: start, focus: cell.clone() };
    set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(landscape(&s), [true, false]);
    // The caret there is in the table.
    s.sel = kition_doc_engine::Selection { anchor: cell.clone(), focus: cell };
    set_up(&mut s, json!({ "orientation": "landscape" }));
    assert_eq!(landscape(&s), [true, true]);
}

/// In a header, the commands of one section act on a section that shows it: the one the caret came
/// from when that does, whatever place in the body it goes back to.
#[test]
fn a_header_is_of_a_section_that_shows_it() {
    let two = || {
        let mut s = session();
        type_paragraphs(&mut s, &["First"]);
        run(&mut s, "page.break", json!({ "kind": "nextPage" }));
        run(&mut s, "text.insert", json!({ "text": "Second" }));
        s
    };
    let headers = |s: &Session| -> Vec<bool> { s.doc.sections().iter().map(|(_, x)| x.headers.default.is_some()).collect() };
    let distances = |s: &Session| -> Vec<f32> { s.doc.sections().iter().map(|(_, x)| x.header).collect() };
    // Right after the header was put on the selected section, which the second one shows too.
    let mut s = two();
    select_first_section_end(&mut s);
    run(&mut s, "header.insert", json!({ "text": "Top" }));
    assert_eq!(headers(&s), [true, false]);
    let was = distances(&s)[0];
    run(&mut s, "headerFooter.position", json!({ "header": 20 }));
    assert_eq!(distances(&s), [20.0, was]);
    run(&mut s, "page.linkToPrevious", json!({}));
    assert_eq!(headers(&s), [false, false]);
    // From the second section's own header back to the first's.
    let mut s = two();
    run(&mut s, "header.insert", json!({ "text": "Second" }));
    select_first_section_end(&mut s);
    run(&mut s, "header.insert", json!({ "text": "First" }));
    s.sel = kition_doc_engine::Selection::caret(kition_doc_doc::Pos::body(s.doc.body.len() - 1, 0));
    run(&mut s, "header.edit", json!({}));
    run(&mut s, "headerFooter.position", json!({ "header": 30 }));
    assert_eq!(distances(&s), [was, 30.0]);
    let second = s.sel.clone();
    run(&mut s, "headerFooter.previous", json!({}));
    assert_ne!(s.sel, second);
    run(&mut s, "headerFooter.position", json!({ "header": 20 }));
    assert_eq!(distances(&s), [20.0, 30.0]);
    // A caret put in a header with no place in the body to go by.
    s.sel = second;
    s.body_return = None;
    run(&mut s, "headerFooter.position", json!({ "header": 40 }));
    run(&mut s, "page.borders", json!({ "kind": "box" }));
    assert_eq!(distances(&s), [20.0, 40.0]);
    assert_eq!(s.doc.sections().iter().map(|(_, x)| x.page_borders.is_some()).collect::<Vec<_>>(), [false, true]);
    // Linked again, the first section's header is no other's: the second section keeps its own.
    s.sel = kition_doc_engine::Selection::caret(kition_doc_doc::Pos::body(s.doc.body.len() - 1, 0));
    run(&mut s, "header.edit", json!({}));
    run(&mut s, "headerFooter.previous", json!({}));
    run(&mut s, "page.linkToPrevious", json!({}));
    assert_eq!(headers(&s), [false, true]);
    assert!(s.run("page.linkToPrevious", &json!({})).is_err());
    assert_eq!(headers(&s), [false, true]);
    // A first page's header is of a section whose first page is another.
    let mut s = two();
    let part = s.doc.add_part(kition_doc_doc::PartKind::Header, Vec::new());
    s.doc.section_mut(0).headers.first = Some(part);
    s.doc.last_section.title_page = true;
    s.sel = kition_doc_engine::Selection::caret(kition_doc_doc::Pos::body(0, 0));
    run(&mut s, "footnote.insert", json!({}));
    s.sel = kition_doc_engine::Selection::caret(s.doc.start_of(kition_doc_doc::StoryRef::Part(part)));
    run(&mut s, "headerFooter.position", json!({ "header": 25 }));
    assert_eq!(distances(&s), [was, 25.0]);
    // In a note, which no section shows as its own, there is none to go by.
    let mut s = two();
    run(&mut s, "footnote.insert", json!({}));
    assert_ne!(s.sel.focus.story, kition_doc_doc::StoryRef::Body);
    s.body_return = None;
    for (command, params) in
        [("page.borders", json!({ "kind": "box" })), ("header.insert", json!({ "text": "Top" })), ("page.linkToPrevious", json!({}))]
    {
        assert!(s.run(command, &params).is_err(), "{command}");
    }
}

/// A header named alone, with no place in the body the caret came from, tells its section only in a
/// document of one. Of several sections that show it the first was changed, and of one alone the page
/// setup was refused.
#[test]
fn a_header_that_several_sections_show_tells_none_of_them() {
    let sections = |s: &Session| -> Vec<_> { s.doc.sections().iter().map(|(_, x)| (*x).clone()).collect() };
    let in_header = |s: &mut Session| {
        let part = s.doc.sections()[0].1.headers.default.unwrap();
        s.sel = kition_doc_engine::Selection::caret(s.doc.start_of(kition_doc_doc::StoryRef::Part(part)));
        s.body_return = None;
    };
    let commands = [
        ("page.pageSetup", json!({ "section": { "orientation": "landscape" } })),
        ("page.margins", json!({ "preset": "narrow" })),
        ("headerFooter.position", json!({ "header": 20 })),
    ];
    // The only section.
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "header.insert", json!({ "text": "Top" }));
    for (command, params) in &commands {
        in_header(&mut s);
        run(&mut s, command, params.clone());
    }
    let only = &sections(&s)[0];
    assert_eq!((only.page_width, only.landscape, only.header), (792.0, true, 20.0));
    in_header(&mut s);
    assert_eq!(paper(&run(&mut s, "page.section", json!({}))), (792.0, 612.0, "landscape"));
    // A header of the first section that the second shows too: neither is changed, nor told as the one.
    run(&mut s, "header.close", json!({}));
    s.sel = kition_doc_engine::Selection::caret(kition_doc_doc::Pos::body(0, 5));
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "text.insert", json!({ "text": "Second" }));
    let before = sections(&s);
    assert_eq!(before.len(), 2);
    for (command, params) in commands.iter().chain(&[("page.section", json!({})), ("page.pageSetup", json!({}))]) {
        in_header(&mut s);
        assert!(s.run(command, params).is_err(), "{command}");
        assert_eq!(sections(&s), before, "{command}");
    }
}

/// The section a break at the document's end opens has no paragraph of its own: it is not selected
/// with the one before it, and does not refuse what that one takes.
#[test]
fn an_empty_last_section_is_not_asked() {
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    let last = s.doc.body.len() - 1;
    let mut section = s.doc.last_section.clone();
    (section.page_width, section.page_height) = (500.0, 700.0);
    let Some(kition_doc_doc::Block::Para(p)) = s.doc.body.get_mut(last).map(std::sync::Arc::make_mut) else { panic!("a paragraph") };
    p.section = Some(Box::new(section));
    let set = set_up(&mut s, json!({ "orientation": "landscape", "pageSize": { "width": 550 } }));
    assert_eq!(paper(&set), (550.0, 500.0, "landscape"));
    assert_eq!((s.doc.last_section.page_width, s.doc.last_section.page_height), (612.0, 792.0));
    // Nor does it take a page for having other paper.
    s.doc.last_section.start = kition_doc_doc::section::SectionStart::Continuous;
    s.relayout();
    let pages: Vec<_> = s.layout().pages.iter().map(|page| (page.w, page.h)).collect();
    assert_eq!(pages, [(550.0, 500.0)]);
}

/// A section that goes on below another's text can not do so on another paper: it was laid out as wide
/// as its own page on the page of the section before it.
#[test]
fn a_continuous_section_on_another_paper_starts_a_page() {
    let mut s = session();
    type_paragraphs(&mut s, &["First"]);
    run(&mut s, "page.break", json!({ "kind": "continuous" }));
    run(&mut s, "text.insert", json!({ "text": "Second" }));
    assert_eq!(s.layout().pages.len(), 1);
    set_up(&mut s, json!({ "orientation": "landscape" }));
    let pages: Vec<_> = s.layout().pages.iter().map(|page| (page.w, page.h)).collect();
    assert_eq!(pages, [(612.0, 792.0), (792.0, 612.0)]);
    // Papers a quarter of a point apart are two papers, those a rounding apart are one.
    for (height, pages) in [(600.25, 2), (600.005, 1)] {
        let mut s = session();
        type_paragraphs(&mut s, &["First"]);
        set_up(&mut s, json!({ "pageSize": { "width": 600, "height": height } }));
        run(&mut s, "page.break", json!({ "kind": "continuous" }));
        run(&mut s, "text.insert", json!({ "text": "Second" }));
        assert_eq!(s.layout().pages.len(), 1);
        set_up(&mut s, json!({ "orientation": "landscape" }));
        assert_eq!(s.layout().pages.len(), pages, "{height}");
    }
}

#[test]
fn a_size_wider_than_tall_is_landscape() {
    let mut s = session();
    let set = run(&mut s, "page.size", json!({ "width": 504, "height": 360 }));
    assert_eq!(
        (set["pageSize"]["width"].as_f64(), set["pageSize"]["height"].as_f64(), set["orientation"].as_str()),
        (Some(504.0), Some(360.0), Some("landscape"))
    );
    let set = run(&mut s, "page.size", json!({ "width": 360, "height": 504 }));
    assert_eq!(
        (set["pageSize"]["width"].as_f64(), set["pageSize"]["height"].as_f64(), set["orientation"].as_str()),
        (Some(360.0), Some(504.0), Some("portrait"))
    );
    // A named paper keeps the orientation the section has.
    run(&mut s, "page.orientation", json!({ "value": "landscape" }));
    let set = run(&mut s, "page.size", json!({ "name": "a5" }));
    assert!(set["orientation"] == "landscape" && set["pageSize"]["width"].as_f64() > set["pageSize"]["height"].as_f64(), "{set}");
}

#[test]
fn vertical_alignment_centres_the_page_even_when_another_section_follows() {
    let mut s = session();
    type_paragraphs(&mut s, &["Title page"]);
    let top = where_is(&mut s, "Title page").1;
    run(&mut s, "page.verticalAlign", json!({ "value": "center" }));
    let centred = where_is(&mut s, "Title page").1;
    assert!(centred > top + 250.0, "centred on the page: {top} -> {centred}");
    // A next-page section after it keeps the title page centred.
    run(&mut s, "page.break", json!({ "kind": "nextPage" }));
    run(&mut s, "page.verticalAlign", json!({ "value": "top" }));
    run(&mut s, "text.insert", json!({ "text": "Contents" }));
    let (page, y) = where_is(&mut s, "Title page");
    assert_eq!(page, 0);
    assert!((y - centred).abs() < 1.0, "still centred: {y} vs {centred}");
    let (page, y) = where_is(&mut s, "Contents");
    assert_eq!(page, 1);
    assert!((y - top).abs() < 1.0, "the next section is top-aligned: {y} vs {top}");
    assert!(s.run("page.verticalAlign", &json!({ "value": "middle" })).is_err(), "an unknown alignment is refused");
}

/// A heading kept with a body paragraph under widow control: at the foot of a page (or column)
/// where the heading and only one line of the body fit, the heading moves on with the body.
fn kept_heading(columns: bool) -> (Session, usize) {
    let mut s = session();
    run(&mut s, "page.size", json!({ "width": 300, "height": 300 }));
    run(&mut s, "page.margins", json!({ "top": 20, "bottom": 20, "left": 20, "right": 20 }));
    if columns {
        run(&mut s, "page.columns", json!({ "count": 2, "space": 12 }));
    }
    run(&mut s, "style.set", json!({ "style": "Normal", "paragraph": { "spaceBefore": 0, "spaceAfter": 0, "lineSpacing": { "points": 20 } } }));
    // 11 filler lines of 20 pt (220 pt of the 260 pt column), then the heading (20 pt): one
    // body line would fit below it, two would not.
    let filler: Vec<String> = (1..=11).map(|i| format!("Filler {i}")).collect();
    let filler: Vec<&str> = filler.iter().map(String::as_str).collect();
    type_paragraphs(&mut s, &filler);
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "paragraph.set", json!({ "props": { "keepWithNext": true } }));
    run(&mut s, "text.insert", json!({ "text": "Heading" }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "paragraph.set", json!({ "props": { "keepWithNext": false, "widowControl": true } }));
    run(&mut s, "text.insert", json!({ "text": "Body one" }));
    run(&mut s, "text.lineBreak", json!({}));
    run(&mut s, "text.insert", json!({ "text": "Body two" }));
    run(&mut s, "text.lineBreak", json!({}));
    run(&mut s, "text.insert", json!({ "text": "Body three" }));
    let pages = s.layout().pages.len();
    (s, pages)
}

#[test]
fn keep_with_next_moves_a_heading_whose_next_paragraph_would_leave_an_orphan() {
    let (mut s, _) = kept_heading(false);
    let heading = where_is(&mut s, "Heading");
    let body = where_is(&mut s, "Body one");
    assert_eq!((heading.0, body.0), (1, 1), "the heading goes with its body to page 2");
    let (mut s, pages) = kept_heading(true);
    assert_eq!(pages, 1);
    let heading = where_is(&mut s, "Heading");
    let body = where_is(&mut s, "Body one");
    assert!((heading.1 - 20.0).abs() < 0.5, "the heading starts the second column: {heading:?}");
    assert!(body.1 > heading.1, "{body:?}");
}
