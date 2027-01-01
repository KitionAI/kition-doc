//! A line holding an equation is as tall as the equation sets it, whatever the paragraph's text
//! size: an equation of text only in a missing Cambria Math stands 1.136 em of its size above the
//! baseline and 0.208 em below with letters, 0.950 and 0.222 em with only digits and signs.
use super::*;
use kition_doc_doc::para::InlineObject;
use kition_office_core::math::{MNode, MRun, Math};

/// A single-spaced paragraph holding one equation, `x+z` at `size` points.
fn equation(size: f32, display: bool) -> Document {
    equation_of("x+z", size, display)
}

/// A single-spaced paragraph holding one equation, `text` at `size` points.
fn equation_of(text: &str, size: f32, display: bool) -> Document {
    let mut d = Document::from_text("");
    let run = MRun { text: text.into(), size: Some(size), ..Default::default() };
    let math = Math { nodes: vec![MNode::Run(run)], ..Default::default() };
    if let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) {
        p.props.space_after = Some(0.0);
        p.props.line_spacing = Some(kition_doc_doc::props::LineSpacing::Multiple(1.0));
        p.insert_object(0, InlineObject::Equation { linear: text.into(), display, math, uid: 0 }, &Default::default()).unwrap();
    }
    d
}

/// The first line's ascent (baseline below its top) and descent.
fn line(doc: &Document) -> (f32, f32) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let Some(Placed::Lines { para, .. }) = laid.pages[0].items.iter().find(|item| matches!(item, Placed::Lines { .. })) else { panic!() };
    let line = &para.lines[0];
    (line.baseline - line.top, line.top + line.height - line.baseline)
}

#[test]
fn an_equation_line_grows_with_the_equation_size() {
    let text = kition_doc_fonts::math::EquationLine { size: 1.0, base: 1.0, ascent: 0.0, descent: 0.0, letters: true, sign: None, plain: true };
    let (em_a, em_d) = kition_doc_fonts::math::equation_line_metrics("Cambria Math", text);
    for display in [true, false] {
        for size in [12.0, 20.0, 28.0] {
            let (ascent, descent) = line(&equation(size, display));
            assert!(ascent >= em_a as f32 * size - 0.01, "{display} {size}: ascent {ascent}");
            assert!(descent >= em_d as f32 * size - 0.01, "{display} {size}: descent {descent}");
        }
        // Twice the size, twice the height above the baseline (the text's 10 pt no longer counts).
        let (small, _) = line(&equation(14.0, display));
        let (large, _) = line(&equation(28.0, display));
        assert!((large - 2.0 * small).abs() < 0.05, "{display}: {small} at 14 pt, {large} at 28 pt");
    }
}

#[test]
fn a_missing_cambria_math_sets_the_line_height_of_an_equation() {
    if !kition_doc_fonts::word::resolve("Cambria Math", false, false).substituted {
        eprintln!("skipped: Cambria Math is installed");
        return;
    }
    let (ascent, descent) = line(&equation(20.0, true));
    assert!((ascent - 22.54).abs() < 0.01, "ascent {ascent}");
    assert!((descent - 4.26).abs() < 0.01, "descent {descent}");
}

#[test]
fn a_missing_cambria_math_sets_a_lower_line_for_digits_and_signs() {
    if !kition_doc_fonts::word::resolve("Cambria Math", false, false).substituted {
        eprintln!("skipped: Cambria Math is installed");
        return;
    }
    let (ascent, descent) = line(&equation_of("1+2=3", 20.0, true));
    assert!((ascent - 19.0).abs() < 0.01, "ascent {ascent}");
    assert!((descent - 4.44).abs() < 0.01, "descent {descent}");
}

#[test]
fn an_equation_of_normal_text_has_a_line_of_its_own_font() {
    let normal = |text: &str, math: Option<&str>| {
        let mut d = equation_of(text, 20.0, true);
        let run =
            |text: &str, nor: bool| MRun { text: text.into(), nor, font: Some("Times New Roman".into()), size: Some(20.0), ..Default::default() };
        let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) else { panic!() };
        let Some(InlineObject::Equation { math: m, .. }) = p.object_at_mut(0) else { panic!() };
        m.nodes = std::iter::once(MNode::Run(run(text, true))).chain(math.map(|t| MNode::Run(run(t, false)))).collect();
        line(&d)
    };
    let face = kition_doc_fonts::word::resolve("Times New Roman", false, false).face;
    let (a, d) = kition_doc_fonts::word::line_metrics(&face);
    let em = 20.0 / face.upem;
    let (ascent, descent) = normal("price", None);
    assert!((f64::from(ascent) - a * em).abs() < 0.01 && (f64::from(descent) - d * em).abs() < 0.01, "{ascent} {descent}");
    if !kition_doc_fonts::word::resolve("Cambria Math", false, false).substituted {
        eprintln!("skipped: Cambria Math is installed");
        return;
    }
    // With a mathematical letter it is a line of that, and the letters of normal text are none.
    assert!((normal("price", Some("=x")).0 - 22.54).abs() < 0.01);
    assert!((normal("price", Some("=1")).0 - 19.0).abs() < 0.01);
}

#[test]
fn the_paragraph_text_size_does_not_raise_an_equation_line() {
    if !kition_doc_fonts::word::resolve("Cambria Math", false, false).substituted {
        eprintln!("skipped: Cambria Math is installed");
        return;
    }
    // A 10 pt equation in a paragraph whose text is 20 pt: the line is the equation's.
    let mut d = equation(10.0, true);
    d.styles.default_chr.size = Some(20.0);
    let (ascent, descent) = line(&d);
    assert!((ascent - 11.27).abs() < 0.01 && (descent - 2.13).abs() < 0.01, "{ascent} {descent}");
}

/// A paragraph of text, then a display equation of `x+z` at 20 pt, on a 15.6 pt grid, with
/// `body` points between the top and bottom margins.
fn text_then_equation(body: f32) -> Document {
    let mut d = Document::from_text("a\n");
    d.last_section.grid = Some(kition_doc_doc::section::DocumentGrid { kind: Some("lines".into()), line_pitch: Some(312), char_space: None });
    d.last_section.margin_top = 72.0;
    d.last_section.margin_bottom = 72.0;
    d.last_section.page_height = 144.0 + body;
    let run = MRun { text: "x+z".into(), size: Some(20.0), ..Default::default() };
    let math = Math { nodes: vec![MNode::Run(run)], ..Default::default() };
    for index in 0..2 {
        if let Some(Block::Para(p)) = d.body.get_mut(index).map(Arc::make_mut) {
            p.props.space_after = Some(0.0);
            if index == 1 {
                p.insert_object(0, InlineObject::Equation { linear: "x+z".into(), display: true, math: math.clone(), uid: 0 }, &Default::default())
                    .unwrap();
            }
        }
    }
    d
}

/// Each line's page, and the last line's top, height and text bottom, below the page's top.
fn placed(doc: &Document) -> (Vec<usize>, (f32, f32, f32)) {
    let laid = layout(doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let mut pages = Vec::new();
    let mut last = (0.0, 0.0, 0.0);
    for (page, items) in laid.pages.iter().enumerate() {
        for item in &items.items {
            if let Placed::Lines { para, l0, l1, y, .. } = item {
                let first = para.lines.get(*l0).map_or(0.0, |line| line.top);
                for line in para.lines.get(*l0..*l1).unwrap_or_default() {
                    pages.push(page);
                    let top = y + line.top - first;
                    last = (top, line.height, top + line.baseline + line.descent - line.top);
                }
            }
        }
    }
    (pages, last)
}

#[test]
fn a_display_equation_on_a_grid_fits_at_the_page_bottom_only_whole() {
    let (_, (top, height, text_bottom)) = placed(&text_then_equation(600.0));
    let rows_end = top + height - 72.0;
    assert!(text_bottom + 1.0 < top + height, "the grid adds room below the equation: {text_bottom} {top} {height}");
    // Its text fits, its rows don't: it moves to the next page.
    assert_eq!(placed(&text_then_equation(rows_end - 0.5)).0, vec![0, 1]);
    assert_eq!(placed(&text_then_equation(rows_end + 0.1)).0, vec![0, 0]);
}
