use super::*;
use kition_doc_doc::props::{Align, ParaProps};

const HAN: &str = "\u{4e2d}";

fn paragraph(text: &str, latin: bool, numbers: bool, split_runs: bool, width: f32) -> Arc<ParaLayout> {
    let mut doc = Document::from_text(text);
    doc.styles.default_chr.size = Some(20.0);
    doc.last_section.page_width = width + 144.0;
    let source = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    source.props = ParaProps { align: Some(Align::Left), auto_space_de: Some(latin), auto_space_dn: Some(numbers), ..Default::default() };
    if split_runs {
        for (offset, c) in text.char_indices() {
            doc.format_range(&kition_doc_doc::Pos::body(0, offset), &kition_doc_doc::Pos::body(0, offset + c.len_utf8()), &|props| {
                props.bold = Some(offset % 2 == 0);
            })
            .unwrap();
        }
    }
    let layout = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Placed::Lines { para, .. } = &layout.pages[0].items[0] else { panic!() };
    para.clone()
}

fn width(para: &ParaLayout) -> f32 {
    para.lines[0].end_x() - para.lines[0].xs[0]
}

#[test]
fn automatic_east_asian_spacing_honors_independent_flags_across_runs() {
    for split in [false, true] {
        let text = format!("{HAN}A{HAN}1{HAN}");
        let plain = width(&paragraph(&text, false, false, split, 468.0));
        let latin = width(&paragraph(&text, true, false, split, 468.0));
        let numbers = width(&paragraph(&text, false, true, split, 468.0));
        let both = width(&paragraph(&text, true, true, split, 468.0));
        assert!((latin - plain - 10.0).abs() < 0.01, "two Latin boundaries: {}", latin - plain);
        assert!((numbers - plain - 10.0).abs() < 0.01, "two numeric boundaries: {}", numbers - plain);
        assert!((both - plain - 20.0).abs() < 0.01);
    }
}

#[test]
fn automatic_east_asian_spacing_does_not_duplicate_spaces_or_pad_line_edges() {
    for text in [format!("{HAN} A {HAN}"), format!("{HAN}\tA\t{HAN}"), format!("{HAN}\u{ff21}{HAN}"), format!("{HAN},A")] {
        assert!((width(&paragraph(&text, true, true, false, 468.0)) - width(&paragraph(&text, false, false, false, 468.0))).abs() < 0.01);
    }
    let text = format!("{HAN}A");
    let plain = paragraph(&text, false, false, false, 468.0);
    let wrapped = paragraph(&text, true, true, false, width(&plain) + 1.0);
    assert_eq!(wrapped.lines.len(), 2, "automatic spacing must participate in wrapping");
    assert!(wrapped.lines.iter().all(|line| line.xs[0].abs() < 0.01), "wrapped lines must not inherit leading spacing");
    let first = &wrapped.clusters[0];
    assert!((wrapped.lines[0].end_x() - first.adv).abs() < 0.01, "no trailing spacing at a wrap");
}

#[test]
fn automatic_east_asian_spacing_does_not_follow_hidden_markers_onto_a_new_line() {
    let plain = paragraph(&format!("{HAN}A"), false, false, false, 468.0);
    let mut doc = Document::from_text(&format!("{HAN}XA"));
    doc.styles.default_chr.size = Some(20.0);
    doc.last_section.page_width = width(&plain) + 145.0;
    doc.format_range(&kition_doc_doc::Pos::body(0, HAN.len()), &kition_doc_doc::Pos::body(0, HAN.len() + 1), &|props| {
        props.hidden = Some(true);
    })
    .unwrap();
    let layout = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Placed::Lines { para, .. } = &layout.pages[0].items[0] else { panic!() };
    assert_eq!(para.lines.len(), 2);
    let second = &para.lines[1];
    let visible = para.clusters.iter().position(|cluster| cluster.start == HAN.len() + 1).unwrap();
    assert!(second.xs[visible - second.c0].abs() < 0.01, "the first visible cluster must start at the margin");
    assert_eq!(doc.body[0].as_para().unwrap().text, format!("{HAN}XA"));
}

#[test]
fn automatic_east_asian_spacing_respects_the_font_slot_of_numeric_symbols() {
    fn measured(text: &str, enabled: bool) -> Arc<ParaLayout> {
        let mut doc = Document::from_text(text);
        doc.styles.default_chr.size = Some(20.0);
        doc.styles.default_chr.font_hint = Some("eastAsia".into());
        let props = &mut doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        props.auto_space_dn = Some(enabled);
        props.auto_space_de = Some(enabled);
        let result = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let Placed::Lines { para, .. } = &result.pages[0].items[0] else { panic!() };
        para.clone()
    }
    // Enclosed and Roman numerals in the East Asian slot are not ASCII digit runs.
    for symbol in ['\u{2460}', '\u{2776}', '\u{2160}'] {
        for text in [format!("{symbol}{HAN}"), format!("{HAN}{symbol}")] {
            let plain = width(&measured(&text, false));
            let automatic = width(&measured(&text, true));
            assert!((automatic - plain).abs() < 0.01, "{symbol:?}: unexpected numeric spacing {}", automatic - plain);
        }
        let latin = format!("{symbol}A");
        assert!((width(&measured(&latin, true)) - width(&measured(&latin, false)) - 5.0).abs() < 0.01);
    }
    let text = format!("1{HAN}");
    assert!((width(&measured(&text, true)) - width(&measured(&text, false)) - 5.0).abs() < 0.01);
}

#[test]
fn automatic_east_asian_spacing_is_for_digits_not_for_numeric_symbols() {
    // In the Latin font slot too: a circled number before a heading's text stands right beside it.
    let width_of = |text: &str, enabled: bool| {
        let mut doc = Document::from_text(text);
        doc.styles.default_chr.size = Some(20.0);
        let props = &mut doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        (props.auto_space_dn, props.auto_space_de) = (Some(enabled), Some(enabled));
        let result = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let Placed::Lines { para, .. } = &result.pages[0].items[0] else { panic!() };
        width(para)
    };
    for (symbol, gap) in [('\u{2460}', 0.0), ('\u{2474}', 0.0), ('\u{2160}', 0.0), ('\u{bd}', 0.0), ('\u{b2}', 0.0), ('7', 5.0)] {
        for text in [format!("{symbol}{HAN}"), format!("{HAN}{symbol}")] {
            let added = width_of(&text, true) - width_of(&text, false);
            assert!((added - gap).abs() < 0.01, "{text}: {added}, not {gap}");
        }
    }
}

/// How much wider `text` is with automatic spacing than without, its Chinese characters in `han`, 20 pt, and its
/// letters in Times New Roman in `size`, in a document with the layout options `flags`.
fn added(flags: &[&str], text: &str, han: &str, size: f32) -> f32 {
    let measured = |enabled: bool| {
        let mut doc = Document::from_text(text);
        doc.settings.compat_flags = flags.iter().map(|flag| flag.to_string()).collect();
        doc.styles.default_chr.size = Some(20.0);
        doc.styles.default_chr.font = Some("Times New Roman".into());
        doc.styles.default_chr.font_ea = Some(han.into());
        let props = &mut doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        (props.align, props.auto_space_de, props.auto_space_dn) = (Some(Align::Left), Some(enabled), Some(enabled));
        for (offset, _) in text.char_indices().filter(|(_, c)| c.is_ascii()) {
            doc.format_range(&kition_doc_doc::Pos::body(0, offset), &kition_doc_doc::Pos::body(0, offset + 1), &|props| {
                props.size = Some(size);
            })
            .unwrap();
        }
        let layout = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
        let Placed::Lines { para, .. } = &layout.pages[0].items[0] else { panic!() };
        para.clone()
    };
    width(&measured(true)) - width(&measured(false))
}

#[test]
fn a_document_that_does_not_balance_widths_spaces_by_the_font_before_the_space() {
    const OPTIONS: &[&str] = &["useFELayout"];
    const BALANCED: &[&str] = &["balanceSingleByteDoubleByteWidth", "useFELayout"];
    let close = |found: f32, expected: f32, what: &str| assert!((found - expected).abs() < 0.01, "{what}: {found}, not {expected}");
    for sign in ["A", "7"] {
        for (family, average) in [("SimSun", 1.0), ("KaiTi", 1.0), ("FangSong", 0.5), ("DengXian", 0.42)] {
            // After a Chinese character: by its font and size, whatever size the letter has.
            for size in [10.0, 20.0, 30.0] {
                close(added(OPTIONS, &format!("{HAN}{sign}"), family, size), average * 10.0, family);
            }
            // With the widths balanced, a quarter of an em in every font.
            close(added(BALANCED, &format!("{HAN}{sign}"), family, 20.0), 5.0, family);
            close(added(&[], &format!("{HAN}{sign}"), family, 20.0), 5.0, family);
        }
        // After a letter or a digit: by its own, whose characters are 821 2048ths of an em wide on average,
        // whatever font stands in for it here.
        for size in [10.0, 20.0, 30.0] {
            close(added(OPTIONS, &format!("{sign}{HAN}"), "SimSun", size), 821.0 / 2048.0 * size * 0.5, "after a letter");
        }
        close(added(BALANCED, &format!("{sign}{HAN}"), "SimSun", 20.0), 5.0, "after a letter");
        // After a Chinese character that names a Latin font: by Times New Roman, whichever it names and
        // whatever draws it.
        for family in ["Times New Roman", "Arial", "Courier New"] {
            close(added(OPTIONS, &format!("{HAN}{sign}"), family, 20.0), 821.0 / 2048.0 * 10.0, family);
        }
    }
}
