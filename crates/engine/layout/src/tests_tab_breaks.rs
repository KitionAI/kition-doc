use super::*;
use kition_doc_doc::props::{Align, LineSpacing, TabAlign, TabLeader, TabStop};

/// The text of each line of `text`, 12 pt, in a column `width` points wide, with the tab stop `stop`.
fn lines(text: &str, width: f32, stop: f32, align: TabAlign) -> (Vec<String>, ParaLayout) {
    let mut doc = Document::from_text(text);
    doc.styles.default_chr.font = Some("Source Sans 3".into());
    doc.styles.default_chr.size = Some(12.0);
    doc.styles.default_para.line_spacing = Some(LineSpacing::Exactly(20.0));
    doc.styles.default_para.align = Some(Align::Left);
    doc.last_section.page_width = width + doc.last_section.margin_left + doc.last_section.margin_right;
    doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.tabs = Some(vec![TabStop { pos: stop, align, leader: TabLeader::Dot }]);
    let laid = layout(&doc, &mut LayoutCache::new(), &Default::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!("no lines") };
    (para.lines.iter().map(|l| text[l.start..l.stop].to_string()).collect(), para.as_ref().clone())
}

#[test]
fn a_tab_goes_to_the_next_line_with_the_text_that_does_not_fit_after_it() {
    let word = "W".repeat(12); // About 125 pt.
    // After the tab there is room for the word on a line that starts with it.
    let (split, para) = lines(&format!("{}\t{word}", "a".repeat(30)), 220.0, 60.0, TabAlign::Left);
    assert_eq!(split, ["a".repeat(30), format!("\t{word}")]);
    assert!((para.lines[1].xs[1] - 60.0).abs() < 0.01, "the word starts at the stop: {:?}", para.lines[1].xs);
    assert!(para.lines[0].leaders.is_empty() && para.lines[1].leaders.len() == 1, "the leader goes with its tab");
    // The last of two tabs goes, the first stays.
    assert_eq!(lines(&format!("aa\t\t{word}"), 180.0, 60.0, TabAlign::Left).0, ["aa\t".to_string(), format!("\t{word}")]);
    // Nowhere is there room after the tab: it has a line of its own.
    assert_eq!(lines(&format!("aa\t{word}"), 180.0, 100.0, TabAlign::Left).0, ["aa".to_string(), "\t".into(), word.clone()]);
    assert_eq!(lines(&format!("\t{word}"), 180.0, 100.0, TabAlign::Left).0, ["\t".to_string(), word.clone()]);
    // A stop past the edge would have no room on the next line either.
    assert_eq!(lines("aa\tbb", 180.0, 200.0, TabAlign::Left).0, ["aa\t", "bb"]);
    // What fits after the tab stays: the words before the one that doesn't.
    assert_eq!(lines(&format!("aa\tbb {word}"), 180.0, 100.0, TabAlign::Left).0, ["aa\tbb ".to_string(), word.clone()]);
    // A page number that doesn't fit goes with the leader before it.
    let (split, para) = lines(&format!("{}\t12", "a".repeat(36)), 220.0, 220.0, TabAlign::Right);
    assert_eq!(split.len(), 2, "{split:?}");
    assert_eq!(split[1], "\t12");
    assert!((para.lines[1].xs[3] - 220.0).abs() < 0.01, "{:?}", para.lines[1].xs);
}

#[test]
fn a_word_wider_than_a_line_is_cut_after_its_tab() {
    let (split, _) = lines(&format!("aa\t{}", "W".repeat(40)), 180.0, 60.0, TabAlign::Left);
    assert_eq!(split[0], "aa");
    assert!(split[1].starts_with("\tWW") && split[1].len() < 20, "{split:?}");
    assert!(split[2].len() > split[1].len(), "{split:?}");
}

#[test]
fn a_centred_or_right_aligned_line_moves_whole_with_its_tab_stops() {
    // Where the number of a list and the clusters of "aa<tab>bb" start in a column 220 pt wide, with a tab stop at 80 pt.
    let places = |align: Align| {
        let mut doc = Document::from_text("aa\tbb");
        doc.styles.default_chr.font = Some("Source Sans 3".into());
        doc.styles.default_chr.size = Some(12.0);
        doc.last_section.page_width = 220.0 + doc.last_section.margin_left + doc.last_section.margin_right;
        let num = doc.numbering.add_list(kition_doc_doc::ListKind::Numbered);
        let props = &mut doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        props.numbering = Some(kition_doc_doc::props::NumRef { num, level: 0 });
        props.align = Some(align);
        props.tabs = Some(vec![TabStop { pos: 80.0, align: TabAlign::Left, leader: TabLeader::None }]);
        let laid = layout(&doc, &mut LayoutCache::new(), &Default::default());
        let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else {
            panic!("no lines")
        };
        let number = para.label.as_ref().expect("a number").x;
        std::iter::once(number).chain(para.lines[0].xs.iter().copied()).collect::<Vec<f32>>()
    };
    let left = places(Align::Left);
    let end = *left.last().unwrap();
    assert!((left[4] - 80.0).abs() < 0.01 && end < 120.0, "{left:?}");
    for (align, shift) in [(Align::Center, (220.0 - end) / 2.0), (Align::Right, 220.0 - end)] {
        let moved = places(align);
        assert!(moved.iter().zip(&left).all(|(x, from)| (x - from - shift).abs() < 0.01), "{align:?}: {moved:?} against {left:?} moved by {shift}");
    }
}
