//! Marks at the end of a line of East Asian text: which of them hang past the edge and where, and
//! which give up their blank half to fit the line.
use super::*;
use crate::para::ClKind;
use kition_doc_doc::graphic::{TextFrame, VerticalAlign};
use kition_doc_doc::props::Align;
use kition_doc_doc::{Table, para_block};

const COMPRESS: Option<&str> = Some("compressPunctuation");

/// Justified Chinese text of 20 points on lines of `width` points, without automatic spaces in it.
fn document(text: &str, width: f32, mode: Option<&str>) -> Document {
    let mut doc = Document::from_text(text);
    doc.styles.default_chr.size = Some(20.0);
    doc.styles.default_chr.lang_ea = Some("zh-CN".to_string());
    doc.styles.default_para.align = Some(Align::Justify);
    doc.styles.default_para.auto_space_de = Some(false);
    doc.styles.default_para.auto_space_dn = Some(false);
    doc.settings.char_spacing = mode.map(str::to_string);
    doc.last_section.page_width = width + 144.0;
    doc
}

/// The first paragraph with text in it, in the body, a table cell or a text box.
fn laid(doc: &Document) -> Arc<ParaLayout> {
    let result = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let text = |para: &ParaLayout| para.clusters.iter().any(|cluster| cluster.kind == ClKind::Text);
    result.pages[0]
        .items
        .iter()
        .find_map(|item| match item {
            Placed::Lines { para, .. } if text(para) => Some(para.clone()),
            _ => None,
        })
        .unwrap()
}

/// How many characters the first line holds, and where each starts, with the line's end.
fn first(doc: &Document) -> (usize, Vec<f32>) {
    let line = &laid(doc).lines[0];
    (line.xs.len() - 1, line.xs.clone())
}

/// How wide `text` is on one line.
fn natural(text: &str) -> f32 {
    let (_, xs) = first(&document(text, 468.0, None));
    xs[xs.len() - 1] - xs[0]
}

#[test]
fn every_closing_mark_hangs_past_the_edge_of_body_text() {
    let width = natural("一二三四") + 2.0;
    let count = |mark: char, overflow: Option<bool>| {
        let mut doc = document(&format!("一二三四{mark}五六"), width, None);
        doc.styles.default_para.overflow_punct = overflow;
        first(&doc).0
    };
    for mark in "、。，：；！）》〉」』】〕］｝〗”’.,:;!?)]}".chars() {
        assert_eq!(count(mark, None), 5, "{mark} hangs");
        assert!(count(mark, Some(false)) < 5, "{mark} doesn't where the paragraph has that off");
    }
    for mark in "？…%·\"'".chars() {
        assert!(count(mark, None) < 5, "{mark} doesn't hang");
    }
}

#[test]
fn no_mark_hangs_in_a_table_cell_or_a_text_box() {
    let width = natural("一二三四") + 2.0;
    let text = "一二三四，五六";
    assert_eq!(first(&document(text, width, None)).0, 5);
    let content = || document(text, width, None).body;
    let mut cell = document("", 300.0, None);
    let mut table = Table::new(1, 1, width);
    table.props.cell_insets = Some([0.0; 4]);
    table.rows[0].cells[0].blocks = content();
    cell.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
    assert_eq!(first(&cell).0, 3, "the comma takes the character before it along in a cell");
    let mut boxed = document("", 300.0, None);
    let story = boxed.add_part(kition_doc_doc::PartKind::TextBox, content());
    let mut shape = InlineObject::new_shape(kition_doc_doc::drawing::DrawingKind::TextBox, kition_doc_doc::drawing::rect(), width, 80.0);
    if let InlineObject::Shape { story: own, text, .. } = &mut shape {
        *own = Some(story);
        *text = Some(TextFrame { vertical_align: VerticalAlign::Top, insets: [0.0; 4], wrap: true, resize: false, direction: None, upright: false });
    }
    let mut anchor = Paragraph::with_text("", Default::default());
    anchor.insert_object(0, shape, &Default::default()).unwrap();
    boxed.body = vec![para_block(anchor)];
    assert_eq!(first(&boxed).0, 3, "and in a text box");
}

#[test]
fn full_width_marks_give_up_half_their_width_opening_ones_too() {
    for mark in "、。，：；！）》〉」』】〕］｝〗（《〈「『【〔［｛〖".chars() {
        let text = format!("一二{mark}三四");
        let width = natural(&text);
        assert_eq!(first(&document(&text, width - 9.8, COMPRESS)).0, 5, "{mark}");
        assert!(first(&document(&text, width - 10.4, COMPRESS)).0 < 5, "{mark}");
        assert!(first(&document(&text, width - 9.8, None)).0 < 5, "{mark}");
    }
    for mark in "？“”‘’…".chars() {
        let text = format!("一二{mark}三四");
        assert!(first(&document(&text, natural(&text) - 2.0, COMPRESS)).0 < 5, "{mark} keeps its width");
    }
    // The blank half of an opening mark is before it: the mark itself moves back.
    let places = |text: &str| {
        let width = natural(text);
        let (plain, squeezed) = (first(&document(text, width, COMPRESS)).1, first(&document(text, width - 8.0, COMPRESS)).1);
        plain.iter().zip(&squeezed).map(|(plain, squeezed)| (plain - squeezed).round()).collect::<Vec<_>>()
    };
    assert_eq!(places("一二（三四"), [0.0, 0.0, 8.0, 8.0, 8.0, 8.0]);
    assert_eq!(places("一二，三四"), [0.0, 0.0, 0.0, 8.0, 8.0, 8.0]);
}

#[test]
fn a_mark_kept_with_the_text_before_it_takes_all_the_room_the_marks_give() {
    let count = |text: &str, short: f32| {
        let end = text.chars().count() - 2;
        let mut doc = document(text, natural(&text.chars().take(end).collect::<String>()) - short, COMPRESS);
        doc.styles.default_para.overflow_punct = Some(false);
        first(&doc).0 == end
    };
    // The full stop of `四。` can't start a line: both commas and the stop itself give up 10 pt.
    assert!(count("一，二，三四。五六", 29.5) && !count("一，二，三四。五六", 30.5));
    // A character can: only half of it may be past the edge.
    assert!(count("一，二，三四五六七", 9.5) && !count("一，二，三四五六七", 10.5));
}

#[test]
fn marks_give_up_their_room_for_the_rest_of_a_word_that_starts_on_the_line() {
    let count = |text: &str, width: f32| first(&document(text, width, COMPRESS)).0;
    // The word and the full stop kept with it: both commas and the full stop give up 10 pt each.
    let (text, whole) = ("一，二，三Hello。四五", natural("一，二，三Hello。"));
    let doc = |short: f32| {
        let mut doc = document(text, whole - short, COMPRESS);
        doc.styles.default_para.overflow_punct = Some(false);
        first(&doc).0
    };
    assert_eq!((doc(29.5), doc(30.5)), (11, 5));
    // A word whose first letter is past the edge goes to the next line, however little it lacks.
    let (text, start) = ("一，二，三Hi四五", natural("一，二，三H"));
    assert_eq!((count(text, start + 1.0), count(text, start - 1.0)), (7, 5));
}

#[test]
fn marks_bring_back_half_the_character_before_the_one_that_does_not_fit() {
    let assert_reach = |before: &str, next: &str, most: f32| {
        let (text, whole) = (format!("{before}{next}五六"), natural(&format!("{before}{next}")));
        let end = text.chars().count() - 2;
        let fits = |short: f32| first(&document(&text, whole - short, COMPRESS)).0 == end;
        assert!(fits(most - 0.4) && !fits(most + 0.4), "{before} then {next}: not {most}");
    };
    assert_reach("一，二，三", "四", 10.0);
    assert_reach("一，二，", "四", 10.0);
    assert_reach("一，二，三W", "四", natural("W") / 2.0);
    assert_reach("一，二，三", "W", 10.0);
    // No further than it is wide itself.
    assert_reach("一，二，三", "i", natural("i"));
}

/// [`first`] of `text` with the automatic spaces beside its digits.
fn digits(text: &str, width: f32, mode: Option<&str>) -> (usize, Vec<f32>) {
    let mut doc = document(text, width, mode);
    doc.styles.default_para.auto_space_dn = Some(true);
    first(&doc)
}

#[test]
fn automatic_gaps_give_way_for_a_mark_that_hangs() {
    // The comma gives up 10 points and the gap before the digit 2.4 of its 5: the last mark starts at
    // the edge when the word before it is no further past it than both.
    let text = "一，二8 Hi，五六";
    let (_, xs) = digits(text, 468.0, None);
    let whole = xs[7] - xs[0];
    let (count, xs) = digits(text, whole - 11.0, COMPRESS);
    assert_eq!(count, 8);
    assert!((xs[7] - xs[0] - (whole - 11.0)).abs() < 0.01, "{xs:?}");
    assert!(digits(text, whole - 13.5, COMPRESS).0 < 8);
}

#[test]
fn the_automatic_gap_after_a_character_counts_with_it() {
    // A digit and the quarter of 20 points after it: the marks bring back half of both.
    let (_, xs) = digits("一，二，三8四", 468.0, None);
    let (whole, reach) = (xs[7] - xs[0], (xs[6] - xs[5]) / 2.0);
    assert!((reach - (natural("8") + 5.0) / 2.0).abs() < 0.01, "{reach}");
    let fits = |short: f32| digits("一，二，三8四五六", whole - short, COMPRESS).0 == 7;
    assert!(fits(reach - 0.4) && !fits(reach + 0.4), "not {reach}");
}

#[test]
fn after_a_space_marks_give_up_all_they_have() {
    for next in ["四", "Hi"] {
        let (text, whole) = (format!("一，二，三 {next}，五六"), natural(&format!("一，二，三 {next}")));
        let count = text.chars().count() - 3;
        let fits = |short: f32| first(&document(&text, whole - short, COMPRESS)).0 >= count;
        // Two commas, 10 points each, and a tenth of the space.
        assert!(fits(19.5) && !fits(21.5), "{next}");
    }
}

#[test]
fn marks_give_up_their_room_before_one_hangs() {
    let text = "一，二三四，五六";
    let (whole, before) = (natural("一，二三四，"), natural("一，二三四"));
    // Both commas give up 10 pt: the second one still ends at the edge.
    let (count, xs) = first(&document(text, whole - 18.0, COMPRESS));
    assert_eq!(count, 6);
    assert!((xs[6] - (whole - 18.0)).abs() < 0.05, "{xs:?}");
    // That isn't enough: the text before it ends at the edge, and it hangs whole.
    let (count, xs) = first(&document(text, before - 5.0, COMPRESS));
    assert_eq!(count, 6);
    assert!((xs[5] - (before - 5.0)).abs() < 0.05 && (xs[6] - xs[5] - (whole - before)).abs() < 0.05, "{xs:?}");
}

#[test]
fn no_more_than_one_mark_of_a_line_hangs() {
    let width = natural("一二三四") + 2.0;
    let count = |kinsoku: bool| {
        let mut doc = document("一二三四，。五六", width, None);
        doc.styles.default_para.kinsoku = Some(kinsoku);
        first(&doc).0
    };
    // The full stop can't start a line: both marks go to the next one, with the character before
    // them. Where it can, it does, and the comma hangs.
    assert_eq!((count(true), count(false)), (3, 5));
}
