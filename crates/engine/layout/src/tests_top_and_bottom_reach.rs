//! An object text goes only above and below, positioned from its paragraph, keeps text before its
//! anchor clear of it too: a line of an earlier paragraph whose box, with its paragraph's space
//! after when it is the last line, reaches the object (with its distances from text) moves below
//! it, and the text after follows. Objects further down are positioned from where their anchors
//! end up then.
use super::*;
use kition_doc_doc::Pos;
use kition_doc_doc::para::{Anchor, Float, Wrap};

fn rect_shape(w: f32, h: f32, float: Float) -> InlineObject {
    InlineObject::Shape {
        kind: kition_doc_doc::drawing::DrawingKind::Shape,
        w,
        h,
        float,
        story: None,
        geometry: kition_doc_doc::drawing::Geom::preset("rect"),
        fill: kition_doc_doc::drawing::Fill::None,
        stroke: kition_doc_doc::drawing::no_line(1.0),
        effects: Default::default(),
        ink: Vec::new(),
        uid: 0,
        vml: None,
        connection: None,
        warp: None,
        text: None,
    }
}

/// Paragraphs `texts`, each 10 pt after; a 100 x 54 pt object 7.2 pt from text above and below
/// at `offset` from the top of each paragraph in `anchors`.
fn doc(texts: &[&str], anchors: &[usize], offset: f32) -> Document {
    let mut d = Document::from_text(&texts.join("\n"));
    for b in d.body.iter_mut() {
        if let Block::Para(p) = Arc::make_mut(b) {
            p.props.space_after = Some(10.0);
            p.props.space_before = Some(0.0);
        }
    }
    for &a in anchors {
        let f = Float {
            wrap: Wrap::TopAndBottom,
            h_rel: Anchor::Column,
            v_rel: Anchor::Paragraph,
            y: offset,
            dist_top: 7.2,
            dist_bottom: 7.2,
            ..Default::default()
        };
        d.insert_object(&Pos::body(a, 0), rect_shape(100.0, 54.0, f), &Default::default()).unwrap();
    }
    d
}

fn lay(d: &Document) -> DocLayout {
    layout(d, &mut LayoutCache::new(), &LayoutOptions::default())
}

fn shapes(l: &DocLayout) -> Vec<Rect> {
    let mut r: Vec<Rect> = l.pages[0].items.iter().filter_map(|i| if let Placed::Shape { rect, .. } = i { Some(*rect) } else { None }).collect();
    r.sort_by(|a, b| a.y.total_cmp(&b.y));
    r
}

/// Top of the line holding the start of paragraph `block`.
fn line_top(l: &DocLayout, block: usize) -> f32 {
    l.caret(&Pos::body(block, 0)).unwrap().top
}

#[test]
fn a_caption_whose_space_after_reaches_the_object_moves_below_it() {
    let l = lay(&doc(&["Lead line.", "Caption.", "Anchor text."], &[2], 0.0));
    let r = shapes(&l)[0];
    let (lead, caption, anchor) = (line_top(&l, 0), line_top(&l, 1), line_top(&l, 2));
    assert!(lead < r.y, "the lead line stays above: {lead} {r:?}");
    assert!(caption >= r.bottom() + 7.2 - 0.01, "caption {caption} below the object ending at {}", r.bottom());
    assert!(anchor > caption, "the anchor's text follows the caption: {anchor} {caption}");
}

#[test]
fn a_caption_clear_of_the_object_stays_above_it() {
    // The object 20 pt below its paragraph's top: the caption's space after ends above it.
    let l = lay(&doc(&["Lead line.", "Caption.", "Anchor text."], &[2], 20.0));
    let r = shapes(&l)[0];
    let caption = line_top(&l, 1);
    assert!(caption < r.y, "caption {caption} stays above the object at {}", r.y);
}

#[test]
fn a_second_object_is_placed_from_where_its_anchor_ends_up() {
    let l = lay(&doc(&["Lead line.", "First caption.", "First anchor.", "Second caption.", "Second anchor."], &[2, 4], 0.0));
    let r = shapes(&l);
    assert_eq!(r.len(), 2, "{r:?}");
    let (first_anchor, second_caption) = (line_top(&l, 2), line_top(&l, 3));
    assert!(line_top(&l, 1) >= r[0].bottom() + 7.2 - 0.01, "first caption below the first object");
    assert!(first_anchor < r[1].y, "the first anchor's text {first_anchor} stays above the second object at {}", r[1].y);
    assert!(second_caption >= r[1].bottom() + 7.2 - 0.01, "second caption below the second object");
}

#[test]
fn only_the_last_line_of_a_longer_caption_moves() {
    let caption = "A caption long enough to take several lines of the column. ".repeat(3);
    let l = lay(&doc(&["Lead line.", &caption, "Anchor text."], &[2], 0.0));
    let r = shapes(&l)[0];
    let first = line_top(&l, 1);
    let last = l.caret(&Pos::body(1, caption.trim_end().len())).unwrap().top;
    assert!(first < r.y, "the caption's first line {first} stays above the object at {}", r.y);
    assert!(last >= r.bottom() + 7.2 - 0.01, "its last line {last} goes below the object ending at {}", r.bottom());
}
