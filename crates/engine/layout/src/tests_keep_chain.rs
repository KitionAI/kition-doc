use super::*;
use kition_doc_doc::props::{LineSpacing, ParaProps};

fn fixture(text: &str, filler: f32) -> Document {
    let mut doc = Document::from_text(text);
    doc.last_section.page_height = 140.0;
    doc.last_section.margin_top = 10.0;
    doc.last_section.margin_bottom = 10.0;
    for index in 0..doc.body.len() {
        let paragraph = doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap();
        paragraph.text = paragraph.text.replace('\u{000b}', "\n");
        paragraph.props = ParaProps {
            line_spacing: Some(LineSpacing::Exactly(if index == 0 { filler } else { 20.0 })),
            space_before: Some(0.0),
            space_after: Some(0.0),
            widow_control: Some(false),
            ..Default::default()
        };
    }
    doc
}

fn pages(doc: &Document) -> Vec<usize> {
    let layout = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    (0..doc.body.len())
        .map(|block| {
            layout
                .pages
                .iter()
                .position(|page| page.items.iter().any(|item| matches!(item, Placed::Lines { path, .. } if *path == Path::top(block))))
                .unwrap()
        })
        .collect()
}

#[test]
fn keep_chain_moves_all_linked_headings_with_the_following_line() {
    let mut doc = fixture("Filler\nHeading\nSubheading\nBody", 80.0);
    for index in 1..=2 {
        doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap().props.keep_next = Some(true);
    }
    assert_eq!(pages(&doc), vec![0, 1, 1, 1]);
}

#[test]
fn keep_chain_respects_keep_lines_on_the_final_paragraph() {
    let mut doc = fixture("Filler\nHeading\nFirst\u{000b}Second", 80.0);
    doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.keep_next = Some(true);
    doc.para_mut(StoryRef::Body, &Path::top(2)).unwrap().props.keep_lines = Some(true);
    assert_eq!(pages(&doc), vec![0, 1, 1]);
}

#[test]
fn keep_chain_stops_before_a_forced_page_break() {
    let mut doc = fixture("Filler\nHeading\nBody", 100.0);
    doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.keep_next = Some(true);
    doc.para_mut(StoryRef::Body, &Path::top(2)).unwrap().props.page_break_before = Some(true);
    assert_eq!(pages(&doc), vec![0, 0, 1]);
}

#[test]
fn keep_chain_stops_at_a_section_boundary() {
    let mut doc = fixture("Filler\nHeading\nBody", 100.0);
    let section = doc.last_section.clone();
    let heading = doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    heading.props.keep_next = Some(true);
    heading.section = Some(Box::new(section));
    assert_eq!(pages(&doc), vec![0, 0, 1]);
}

#[test]
fn keep_chain_taller_than_a_page_starts_on_a_fresh_page() {
    let mut doc = fixture("Filler\nHeading\nSubheading\nBody", 40.0);
    for index in 1..=2 {
        let paragraph = doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap();
        paragraph.props.keep_next = Some(true);
        paragraph.props.line_spacing = Some(LineSpacing::Exactly(60.0));
    }
    let actual = pages(&doc);
    assert_eq!(actual[0], 0);
    assert_eq!(actual[1], 1, "an oversized keep chain must start on an empty page before flowing across pages");
    assert!(actual.windows(2).all(|pages| pages[0] <= pages[1]));
}

#[test]
fn keep_chain_does_not_make_a_blank_page_for_leading_spacing() {
    let mut doc = fixture("Heading\nSubheading\nBody", 60.0);
    for index in 0..3 {
        let paragraph = doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap();
        paragraph.props.keep_next = Some(index < 2);
        paragraph.props.line_spacing = Some(LineSpacing::Exactly(60.0));
    }
    doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.space_before = Some(20.0);
    assert_eq!(pages(&doc)[0], 0);
}

#[test]
fn keep_chain_is_decided_where_it_starts() {
    // A chain longer than a page starts at the top of one and then flows: its paragraphs are not
    // moved again further down, where what is left of the chain no longer fits.
    let mut doc = fixture("Filler\nOne\nTwo\nThree\nFour\nFive\nSix\nSeven\nEight\nNine\nTen", 40.0);
    for index in 1..=9 {
        doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap().props.keep_next = Some(true);
    }
    assert_eq!(pages(&doc), vec![0, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2]);
}

#[test]
fn keep_chain_ends_at_a_paragraph_that_breaks_between_its_lines() {
    // The long paragraph, kept with the one after it, begins below the heading and breaks at the
    // page's end: both paragraphs are with their neighbours, and nothing moves.
    let mut doc = fixture("Filler\nHeading\nFirst\u{000b}Second\u{000b}Third\u{000b}Fourth\nLast", 60.0);
    for index in 1..=2 {
        doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap().props.keep_next = Some(true);
    }
    assert_eq!(pages(&doc), vec![0, 0, 0, 1]);
}

#[test]
fn keep_lines_taller_than_a_page_starts_on_a_fresh_page() {
    let mut doc = fixture("Filler\n1\u{000b}2\u{000b}3\u{000b}4\u{000b}5\u{000b}6\u{000b}7\u{000b}8", 40.0);
    assert_eq!(pages(&doc), vec![0, 0]);
    doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.keep_lines = Some(true);
    assert_eq!(pages(&doc), vec![0, 1]);
}

#[test]
fn keep_three_lines_together_under_widow_control() {
    // Two of three lines fit: one line would stand alone on the next page, and taking a second
    // along leaves one alone here. All three go on.
    let mut doc = fixture("Filler\nFirst\u{000b}Second\u{000b}Third", 80.0);
    assert_eq!(pages(&doc), vec![0, 0]);
    doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.widow_control = Some(true);
    assert_eq!(pages(&doc), vec![0, 1]);
}

/// Twenty headings kept with the paragraph after them, on pages that hold about three pairs.
fn headed(pairs: usize) -> Document {
    let text: Vec<String> = (0..pairs).flat_map(|i| [format!("Heading {i}"), format!("Body {i} with a few words on its line")]).collect();
    let mut doc = fixture(&text.join("\n"), 20.0);
    for index in (0..doc.body.len()).step_by(2) {
        doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap().props.keep_next = Some(true);
    }
    doc
}

fn placed(layout: &DocLayout) -> Vec<(usize, Path, f32)> {
    layout
        .pages
        .iter()
        .enumerate()
        .flat_map(|(page, p)| {
            p.items.iter().filter_map(move |item| if let Placed::Lines { path, y, .. } = item { Some((page, path.clone(), *y)) } else { None })
        })
        .collect()
}

#[test]
fn keep_chain_lookahead_keeps_its_paragraph_layouts_between_layouts() {
    // The lookahead once shaped the paragraph after every
    // heading again at each layout (each keystroke, in a long document).
    let mut doc = headed(20);
    let mut cache = LayoutCache::new();
    let first = layout(&doc, &mut cache, &LayoutOptions::default());
    let shaped = cache.peek.as_ref().map_or(0, |peek| peek.misses);
    assert!(shaped > 0, "the lookahead measured the paragraphs after the headings");
    let again = layout(&doc, &mut cache, &LayoutOptions::default());
    assert_eq!(cache.peek.as_ref().map_or(0, |peek| peek.misses), shaped, "nothing changed: nothing is shaped again");
    assert_eq!(placed(&again), placed(&first));
    // An edit to one body paragraph shapes that one again, and the pages are those a fresh cache lays out.
    let body = doc.para_mut(StoryRef::Body, &Path::top(21)).unwrap();
    let end = body.text.len();
    body.insert_text(end, &" and more words that make the paragraph run onto lines of its own".repeat(8), &Default::default()).unwrap();
    let edited = layout(&doc, &mut cache, &LayoutOptions::default());
    assert!(cache.peek.as_ref().map_or(0, |peek| peek.misses) <= shaped + 1, "only the edited paragraph is measured again");
    assert_eq!(placed(&edited), placed(&layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default())));
    assert_ne!(placed(&edited), placed(&first), "the edit moved what follows");
}

#[test]
fn keep_chain_lookahead_cache_follows_the_styles() {
    // A change to the document's environment (here the default tab stop, part of it) lays the
    // lookahead's paragraphs out again, as the walk's own cache is.
    let mut doc = headed(6);
    let mut cache = LayoutCache::new();
    layout(&doc, &mut cache, &LayoutOptions::default());
    let shaped = cache.peek.as_ref().map_or(0, |peek| peek.misses);
    doc.settings.default_tab += 1.0;
    let changed = layout(&doc, &mut cache, &LayoutOptions::default());
    assert!(cache.peek.as_ref().map_or(0, |peek| peek.misses) > shaped);
    assert_eq!(placed(&changed), placed(&layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default())));
}
