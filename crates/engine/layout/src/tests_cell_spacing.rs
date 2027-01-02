//! Tables with space between their cells: each cell a box of its own, the table's border around them.

use super::*;
use kition_doc_doc::props::{Borders, VMerge};
use kition_doc_doc::{Pos, Table};

/// A Letter page with 1 inch margins and a table of two rows and columns, 468 points wide, 7.8 points
/// of space on every side of its cells.
fn spaced(borders: Borders) -> Document {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(2, 2, 468.0);
    t.props.style = None;
    t.props.borders = Some(borders);
    t.props.cell_spacing = Some(7.8);
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
    d
}

/// The upright and level lines on the first page: (where across, from, to), in order.
fn rules(d: &Document) -> (Vec<(f32, f32, f32)>, Vec<(f32, f32, f32)>) {
    let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
    let (mut upright, mut level) = (Vec::new(), Vec::new());
    for it in &l.pages[0].items {
        if let Placed::Rule { x0, y0, x1, y1, .. } = it {
            if (x0 - x1).abs() < 0.01 { upright.push((*x0, *y0, *y1)) } else { level.push((*y0, *x0, *x1)) }
        }
    }
    let order = |a: &(f32, f32, f32), b: &(f32, f32, f32)| a.partial_cmp(b).unwrap();
    upright.sort_by(order);
    level.sort_by(order);
    (upright, level)
}

/// The different places among `rules`, a hundredth of a point apart or more.
fn places(rules: &[(f32, f32, f32)]) -> Vec<f32> {
    let mut at: Vec<f32> = rules.iter().map(|r| r.0).collect();
    at.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    at
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

#[test]
fn spaced_cells_are_boxes_as_far_apart_across_as_down() {
    let d = spaced(Borders::all(Border::single(0.5)));
    let (upright, level) = rules(&d);
    // The table's border, a cell, a cell, the table's border: 468 points in all, the space inside.
    let across = places(&upright);
    let want = [50.5, 66.35, 276.45, 292.55, 502.65, 518.5];
    assert!(across.len() == 6 && across.iter().zip(want).all(|(a, b)| close(*a, b)), "{across:?}");
    // The same space above, between and below the rows.
    let down = places(&level);
    let gaps: Vec<f32> = down.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.len() == 5 && [gaps[0], gaps[2], gaps[4]].into_iter().all(|gap| close(gap, 15.6 + 0.5)), "{down:?}");
    // The first cell's text still starts at the page's margin.
    let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let text = l.caret(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, 0]), off: 0 }).unwrap();
    assert!(close(text.x, 72.0), "{text:?}");
}

#[test]
fn a_spaced_table_has_its_own_border_around_cells_without_any() {
    let (upright, level) = rules(&spaced(Borders::box_(Border::single(0.5))));
    let across = places(&upright);
    // No borders of the cells': nothing but the two sides, unbroken from the top to the foot.
    assert!(across.len() == 2 && close(across[1] - across[0], 468.0), "{across:?}");
    assert_eq!(places(&level).len(), 2, "{level:?}");
    let left: Vec<_> = upright.iter().filter(|r| close(r.0, across[0])).collect();
    assert!(close(left[0].1, level[0].0) && close(left[0].2, left[1].1) && close(left[1].2, level[1].0), "{left:?} {level:?}");
}

#[test]
fn a_cell_merged_down_is_one_box_across_the_space() {
    let mut d = spaced(Borders::all(Border::single(0.5)));
    let t = d.table_mut(StoryRef::Body, &Path::top(1)).unwrap();
    t.rows[0].cells[0].props.vmerge = VMerge::Restart;
    t.rows[1].cells[0].props.vmerge = VMerge::Continue;
    let (upright, level) = rules(&d);
    let sides: Vec<_> = upright.iter().filter(|r| close(r.0, 66.35)).collect();
    let down = places(&level);
    assert!(sides.len() == 2 && close(sides[0].2, sides[1].1), "one unbroken side: {sides:?}");
    assert!(close(sides[0].1, down[1]) && close(sides[1].2, down[4]), "{sides:?} {down:?}");
}

#[test]
fn cells_with_a_space_of_nought_touch_and_keep_all_their_borders() {
    let heights = [Some(0.0), None].map(|spacing| {
        let mut d = Document::from_text("before\nafter");
        let mut t = Table::new(2, 2, 468.0);
        t.props.style = None;
        t.props.borders = Some(Borders::all(Border::single(1.0)));
        t.props.cell_spacing = spacing;
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let top = |path: Vec<u32>| l.caret(&Pos { story: StoryRef::Body, path: Path(path), off: 0 }).unwrap().top;
        let tops = [top(vec![0]), top(vec![1, 0, 0, 0]), top(vec![1, 1, 0, 0]), top(vec![2])];
        [tops[1] - tops[0], tops[2] - tops[1], tops[3] - tops[2]]
    });
    // The table's border and the first cells', the borders of two cells, the last cells' and the table's: each
    // is a border more than where cells share them.
    let [touching, shared] = heights;
    for (k, (a, b)) in touching.into_iter().zip(shared).enumerate() {
        assert!(close(a - b, 1.0), "{k}: {a} and {b}");
    }
}
