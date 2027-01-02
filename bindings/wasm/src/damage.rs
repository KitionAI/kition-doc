//! The area typed text changed on the pages ("the typing's dirty area"): the
//! layouts before and after the keys are compared page by page, and only what is placed
//! differently is drawn again (kit-editor repaints the area `take_damage` gives instead of the
//! whole view). A paragraph laid out anew damages the page's width from its first line drawn
//! differently to its last (the lines before it stay); one moved, all its lines; whatever the
//! comparison cannot bound (a picture, a shape, a turned or warped text, a page that changed size
//! or number, a page more or fewer) damages its whole page, or everything.

use std::sync::Arc;

use kition_doc_engine::layout::para::{ClKind, Line, ParaLayout};
use kition_doc_engine::layout::{DocLayout, Page, Placed};
use kition_kit::tools::ToolDamage;

use crate::{DocDocument, PageArea};

/// What changed on one page, in page points from its top: nothing, the rows `top..bottom`, or all of it.
enum Changed {
    Nothing,
    Rows(f32, f32),
    Page,
}

impl Changed {
    fn add(self, top: f32, bottom: f32) -> Self {
        match self {
            Changed::Nothing => Changed::Rows(top, bottom),
            Changed::Rows(a, b) => Changed::Rows(a.min(top), b.max(bottom)),
            Changed::Page => Changed::Page,
        }
    }
}

/// The rows a paragraph's placed lines take, with as much again as their tallest line above and
/// below (accents and descenders that reach past the line, a squiggle under it).
fn rows(item: &Placed) -> Option<(f32, f32)> {
    let Placed::Lines { para, l0, l1, y, turn, .. } = item else { return None };
    if *turn != Default::default() {
        return None;
    }
    let lines = para.lines.get(*l0..*l1)?;
    let (first, last) = (lines.first()?, lines.last()?);
    let tallest = lines.iter().map(|line| line.height).fold(0.0f32, f32::max);
    let bottom = y + (last.top + last.height - first.top);
    (y.is_finite() && bottom.is_finite()).then_some((y - tallest, bottom + tallest))
}

/// Whether two placed items draw the same: the same paragraph layout (shared when nothing in the
/// paragraph changed) at the same place, or, for anything else, the same description.
fn same(a: &Placed, b: &Placed) -> bool {
    match (a, b) {
        (
            Placed::Lines { story, path, para, l0, l1, x, y, turn },
            Placed::Lines { story: story2, path: path2, para: para2, l0: l02, l1: l12, x: x2, y: y2, turn: turn2 },
        ) => story == story2 && path == path2 && Arc::ptr_eq(para, para2) && l0 == l02 && l1 == l12 && x == x2 && y == y2 && turn == turn2,
        (Placed::Lines { .. }, _) | (_, Placed::Lines { .. }) => false,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b) && format!("{a:?}") == format!("{b:?}"),
    }
}

/// Items drawn together with the ones after them (a warped or flattened group, a clip): a change
/// near them is bounded by the page only.
fn groups(items: &[Placed]) -> bool {
    items.iter().any(|item| matches!(item, Placed::Warp { .. } | Placed::Flat { .. } | Placed::Spun { .. } | Placed::Clip { .. }))
}

/// What draws `line` of `para` (its place, clusters, glyphs, their faces, the squiggles on it, its
/// equations, and on a paragraph's first line its label and drop cap), described: two lines alike draw alike.
fn drawn_line(para: &ParaLayout, index: usize, line: &Line) -> String {
    let clusters = para.clusters.get(line.c0..line.c1).unwrap_or(&[]);
    let (g0, g1) = (clusters.first().map_or(0, |c| c.g0 as usize), clusters.last().map_or(0, |c| c.g1 as usize));
    let glyphs = para.glyphs.get(g0..g1.max(g0)).unwrap_or(&[]);
    let mut faces: Vec<u16> = clusters.iter().map(|c| c.style).collect();
    faces.sort_unstable();
    faces.dedup();
    let styles: Vec<_> = faces.iter().map(|face| para.styles.get(usize::from(*face))).collect();
    let issues: Vec<_> = para.issues.iter().filter(|(start, end, _)| *start < line.stop && *end > line.start).collect();
    let objects = || clusters.iter().filter_map(|c| if let ClKind::Object(at) = c.kind { Some(at) } else { None });
    let maths: Vec<_> = objects().filter_map(|at| para.maths.iter().find(|(object, _)| *object == at)).map(|(_, math)| &math.items).collect();
    let first = if index == 0 { format!("{:?}{:?}", para.label, para.drop_cap) } else { String::new() };
    format!("{line:?}{clusters:?}{glyphs:?}{styles:?}{issues:?}{maths:?}{first}")
}

/// The rows from the first of a paragraph's placed lines that is drawn differently to the end of
/// the lines, before and after (the lines before it stay): `Some(None)` when every line draws as
/// before (a paragraph laid out anew, say after the user dictionary changed, line for line alike),
/// `None` when the comparison cannot tell.
fn changed_lines(a: &Placed, b: &Placed) -> Option<Option<(f32, f32)>> {
    let (
        Placed::Lines { story, path, para, l0, l1, x, y, turn },
        Placed::Lines { story: story2, path: path2, para: para2, l0: l02, l1: l12, x: x2, y: y2, turn: turn2 },
    ) = (a, b)
    else {
        return None;
    };
    let ((a0, a1), (b0, b1)) = (rows(a)?, rows(b)?);
    let whole = (a0.min(b0), a1.max(b1));
    if story != story2 || path != path2 || l0 != l02 || x != x2 || y != y2 || turn != turn2 || format!("{:?}", para.rp) != format!("{:?}", para2.rp) {
        return Some(Some(whole));
    }
    let base = para.lines.get(*l0)?.top;
    let same = (*l0..(*l1).min(*l12)).take_while(|&index| match (para.lines.get(index), para2.lines.get(index)) {
        (Some(one), Some(two)) => drawn_line(para, index, one) == drawn_line(para2, index, two),
        _ => false,
    });
    let first = same.last().map_or(*l0, |index| index + 1);
    if first == *l1 && l1 == l12 {
        return Some(None);
    }
    let line = para2.lines.get(first).or_else(|| para.lines.get(first))?;
    let tallest = para.lines.iter().chain(&para2.lines).map(|line| line.height).fold(0.0f32, f32::max);
    Some(Some(((y + line.top - base - tallest).max(whole.0), whole.1)))
}

fn compare(changed: Changed, before: &[Placed], after: &[Placed]) -> Changed {
    if before.len() != after.len() || ((groups(before) || groups(after)) && before.iter().zip(after).any(|(a, b)| !same(a, b))) {
        return Changed::Page;
    }
    let mut changed = changed;
    for (a, b) in before.iter().zip(after) {
        if same(a, b) {
            continue;
        }
        match changed_lines(a, b) {
            None => return Changed::Page,
            Some(None) => {}
            Some(Some((top, bottom))) => changed = changed.add(top, bottom),
        }
    }
    changed
}

fn page_changed(before: &Page, after: &Page) -> Changed {
    let frame = |page: &Page| (page.w, page.h, page.section, page.number, page.body, page.header_story, page.footer_story, page.blank);
    if frame(before) != frame(after) {
        return Changed::Page;
    }
    let changed = compare(Changed::Nothing, &before.items, &after.items);
    let changed = compare(changed, &before.header, &after.header);
    compare(changed, &before.footer, &after.footer)
}

/// The canvas area (points) that differs between the pages laid out `before` and `after`, or
/// `None` when all of it may (the pages moved, came or went).
pub(crate) fn between(before: &DocLayout, after: &DocLayout) -> Option<ToolDamage> {
    if before.pages.len() != after.pages.len() {
        return None;
    }
    let areas = DocDocument::areas(after);
    if DocDocument::areas(before) != areas {
        return None;
    }
    let mut damage: Option<ToolDamage> = None;
    for ((old, new), area) in before.pages.iter().zip(&after.pages).zip(&areas) {
        let (top, bottom) = match page_changed(old, new) {
            Changed::Nothing => continue,
            Changed::Rows(top, bottom) => (f64::from(top.max(0.0)), f64::from(bottom).min(area.h)),
            Changed::Page => (0.0, area.h),
        };
        let PageArea { x, y, w, .. } = *area;
        let rect = ToolDamage { x0: x, y0: y + top, x1: x + w, y1: y + bottom.max(top) };
        damage = Some(match damage {
            None => rect,
            Some(d) => ToolDamage { x0: d.x0.min(rect.x0), y0: d.y0.min(rect.y0), x1: d.x1.max(rect.x1), y1: d.y1.max(rect.y1) },
        });
    }
    // Nothing differs on the pages: an empty area repaints nothing.
    Some(damage.unwrap_or(ToolDamage { x0: 0.0, y0: 0.0, x1: 0.0, y1: 0.0 }))
}
