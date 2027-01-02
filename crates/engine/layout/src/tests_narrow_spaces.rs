//! Spaces that get narrower to fit a line, with single-byte and double-byte widths balanced and
//! character compression on.
use super::*;
use crate::para::ClKind;
use kition_doc_doc::props::{Align, TabAlign, TabStop};

/// Latin text of 20 points in SimHei, whose space is half an em, on lines of `width` points.
fn document(text: &str, width: f32) -> Document {
    let mut doc = Document::from_text(text);
    doc.styles.default_chr.font = Some("SimHei".into());
    doc.styles.default_chr.font_ea = Some("SimHei".into());
    doc.styles.default_chr.size = Some(20.0);
    doc.styles.default_chr.lang_ea = Some("zh-CN".into());
    doc.settings.char_spacing = Some("compressPunctuation".to_string());
    doc.settings.compat_flags.push("balanceSingleByteDoubleByteWidth".into());
    doc.last_section.page_width = width + 144.0;
    doc
}

/// Each line's text, with how wide its spaces are and where its text ends.
fn lines(doc: &Document) -> Vec<(String, Vec<f32>, f32)> {
    let result = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = result.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let source = doc.plain_text(StoryRef::Body);
    para.lines
        .iter()
        .map(|line| {
            let clusters = &para.clusters[line.c0..line.c1];
            let text: String = clusters.iter().map(|cluster| &source[cluster.start..cluster.end]).collect();
            let content = text.trim_end().chars().count();
            let spaces = (0..content).filter(|k| clusters[*k].kind == ClKind::Space).map(|k| line.xs[k + 1] - line.xs[k]).collect();
            (text.trim_end().to_string(), spaces, line.xs[content] - line.xs[0])
        })
        .collect()
}

/// Where each character of the first line starts.
fn starts(doc: &Document) -> Vec<f32> {
    let result = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = result.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    para.lines[0].xs.clone()
}

/// How wide `text` is on one line.
fn natural(text: &str) -> f32 {
    lines(&document(text, 468.0))[0].2
}

#[test]
fn spaces_give_way_to_a_quarter_of_an_em_for_the_next_word() {
    let (text, whole) = ("ab cd ef", natural("ab cd ef"));
    for align in [Align::Left, Align::Center, Align::Justify] {
        let set = |short: f32| {
            let mut doc = document(text, whole - short);
            doc.styles.default_para.align = Some(align);
            lines(&doc)
        };
        // Ten points each, of which each gives up as much as the other, and five at most.
        for short in [0.0, 4.0, 9.8] {
            let laid = set(short);
            assert_eq!(laid.len(), 1, "{short}");
            assert!(laid[0].1.iter().all(|space| (space - (10.0 - short / 2.0)).abs() < 0.02), "{laid:?}");
            assert!((laid[0].2 - (whole - short)).abs() < 0.02, "{laid:?}");
        }
        assert_eq!(set(10.2).len(), 2);
    }
    // Text whose space starts past the edge goes to the next line.
    let (text, before) = ("a a a a a a a a a a", natural("a a a a a a a a a"));
    assert_eq!(lines(&document(text, before + 0.2)).len(), 1);
    assert_eq!(lines(&document(text, before - 0.2)).len(), 2);
    // Without balanced widths, or without compression, they keep their width, on a justified line
    // with balanced widths too.
    let kept = |change: fn(&mut Document)| {
        let mut doc = document("ab cd ef", whole - 1.0);
        change(&mut doc);
        lines(&doc).len() == 2
    };
    assert!(kept(|doc| doc.settings.compat_flags.clear()));
    assert!(kept(|doc| doc.settings.char_spacing = None));
    assert!(kept(|doc| {
        doc.settings.char_spacing = None;
        doc.settings.compat_mode = kition_doc_doc::COMPAT_MODE_CURRENT;
        doc.styles.default_para.align = Some(Align::Justify);
    }));
}

#[test]
fn only_single_spaces_between_latin_words_give_way() {
    let fits = |text: &str, short: f32, spacing: f32| {
        let mut doc = document(text, 468.0);
        doc.styles.default_chr.spacing = Some(spacing);
        let whole = lines(&doc)[0].2;
        doc.last_section.page_width = whole - short + 144.0;
        lines(&doc).len() == 1
    };
    // One beside Chinese text, and one beside another, keep their half em, and an ideographic one its
    // em, at the start of a paragraph too.
    for text in ["ab \u{4e00}", "\u{4e00} ab", "ab  cd", "ab\u{3000}cd", "\u{4e00}\u{3000}\u{3000}\u{4e01}", "\u{3000}\u{3000}\u{4e00}"] {
        assert!(fits(text, -0.2, 0.0) && !fits(text, 0.5, 0.0), "{text}");
    }
    // Half of the letter spacing after a space goes too.
    for (spacing, most) in [(0.0, 5.0), (4.0, 7.0), (-2.0, 4.0)] {
        assert!(fits("ab cd", most - 0.2, spacing) && !fits("ab cd", most + 0.2, spacing), "{spacing}");
    }
}

#[test]
fn a_chinese_character_comes_back_by_half_its_width_for_the_spaces() {
    let (text, whole) = ("a b c d\u{4e00}\u{4e01}\u{4e02}", natural("a b c d\u{4e00}\u{4e01}"));
    let fits = |short: f32| lines(&document(text, whole - short))[0].0.ends_with('\u{4e01}');
    assert!(fits(9.8) && !fits(10.2));
}

#[test]
fn spaces_give_way_after_the_mark_at_the_lines_end_and_before_the_others() {
    // The full stop gives up its blank half, 10 points, then the spaces 5 each.
    let (text, whole) = ("ab cd ef\u{3002}", natural("ab cd ef\u{3002}"));
    for (short, space) in [(9.0, 10.0), (14.0, 8.0), (19.8, 5.1)] {
        let laid = lines(&document(text, whole - short));
        assert!(laid.len() == 1 && laid[0].1.iter().all(|width| (width - space).abs() < 0.02), "{short}: {laid:?}");
    }
    // That isn't enough: it hangs, and the text before it ends at the edge, with more after it too.
    for text in ["ab cd ef\u{3002}", "ab cd ef\u{3002} gh ij"] {
        let laid = lines(&document(text, whole - 24.0));
        assert!(laid[0].0 == "ab cd ef\u{3002}" && laid[0].1.iter().all(|width| (width - 8.0).abs() < 0.02), "{laid:?}");
    }
    // With another mark inside the line, that one gives way last.
    let (text, whole) = ("\u{4e00}\u{ff0c}ab cd\u{3002}", natural("\u{4e00}\u{ff0c}ab cd\u{3002}"));
    for (short, mark, space) in [(9.0, 20.0, 10.0), (14.0, 20.0, 6.0), (18.0, 17.0, 5.0)] {
        let doc = document(text, whole - short);
        let (laid, comma) = (lines(&doc), starts(&doc)[2] - starts(&doc)[1]);
        assert!(laid.len() == 1 && (laid[0].1[0] - space).abs() < 0.02 && (comma - mark).abs() < 0.02, "{short}: {comma} {laid:?}");
    }
    // The same on a line that ends in a break.
    let plain = document(text, whole - 9.0);
    let mut broken = plain.clone();
    let paragraph = kition_doc_doc::Paragraph::with_text(&format!("{text}\n\u{4e8c}"), Default::default());
    broken.body = vec![kition_doc_doc::para_block(paragraph)];
    let (plain, broken) = (starts(&plain), starts(&broken));
    assert!(plain[..8].iter().zip(&broken).all(|(plain, broken)| (plain - broken).abs() < 0.02), "{plain:?} {broken:?}");
    // A mark inside the line keeps its width until the spaces have given up theirs.
    let (text, whole) = ("\u{4e00}\u{ff0c}ab cd", natural("\u{4e00}\u{ff0c}ab cd"));
    for (short, space) in [(4.0, 6.0), (9.0, 5.0)] {
        let laid = lines(&document(text, whole - short));
        assert!(laid.len() == 1 && (laid[0].1[0] - space).abs() < 0.02, "{short}: {laid:?}");
    }
}

#[test]
fn the_text_before_a_hanging_mark_ends_at_the_edge_with_more_after_it() {
    // The last comma starts 5 points past the edge, which the first one gives up.
    for text in
        ["\u{4e00}\u{ff0c}\u{4e8c}\u{4e09}\u{56db}\u{ff0c}\u{4e94}\u{516d}", "\u{4e00}\u{ff0c}\u{4e8c}\u{4e09}\u{56db}\u{ff0c} \u{4e94}\u{516d}"]
    {
        let xs = starts(&document(text, 95.0));
        assert!((xs[2] - 35.0).abs() < 0.02 && (xs[5] - 95.0).abs() < 0.02 && (xs[6] - 115.0).abs() < 0.02, "{xs:?}");
    }
}

#[test]
fn spaces_after_a_left_tab_give_way_and_those_before_it_do_not() {
    let set = |align: TabAlign, short: f32| {
        let mut doc = document("a b\tc d", 468.0);
        doc.styles.default_para.tabs = Some(vec![TabStop { pos: 100.0, align, leader: Default::default() }]);
        doc.last_section.page_width = 100.0 + natural("c d") - short + 144.0;
        lines(&doc)
    };
    let laid = set(TabAlign::Left, 4.0);
    assert!(laid.len() == 1 && (laid[0].1[0] - 10.0).abs() < 0.02 && (laid[0].1[1] - 6.0).abs() < 0.02, "{laid:?}");
    assert_eq!(set(TabAlign::Left, 5.2).len(), 2);
    // Text that ends at its stop keeps its spaces.
    let (text, whole) = ("a b\tc d e", natural("c d e"));
    let mut doc = document(text, 468.0);
    doc.styles.default_para.tabs = Some(vec![TabStop { pos: 100.0 + whole, align: TabAlign::Right, leader: Default::default() }]);
    doc.last_section.page_width = 100.0 + whole - 4.0 + 144.0;
    assert!(lines(&doc).iter().flat_map(|line| &line.1).all(|space| (space - 10.0).abs() < 0.02), "{:?}", lines(&doc));
}
