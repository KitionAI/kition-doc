//! What of a document its pages show, read from the finished layout: where one object lies on its
//! page ([`DocLayout::area_of`], for a picture of that object alone), what does not fit
//! ([`DocLayout::overflows`]) and the empty paragraphs that make a blank last page
//! ([`DocLayout::blank_end`]), both for the document's check.

use std::collections::{BTreeSet, HashMap, HashSet};

use kition_doc_doc::para::{COLUMN_BREAK, InlineObject, OBJ, PAGE_BREAK, Paragraph, Wrap};
use kition_doc_doc::props::{HeightRule, VMerge};
use kition_doc_doc::{Block, Document, PartKind, Path, StoryRef};
use kition_doc_geom::Rect;

use crate::para::{Line, ParaLayout};
use crate::{DocLayout, Page, Placed};

/// Room beyond an edge that is no overflow, points: rounding, and the hair a line's descent may
/// reach past the box that holds it.
const SLACK: f32 = 0.5;

/// Something a page shows, by where it is in the document.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Shown {
    Paragraph(StoryRef, Path),
    Table(StoryRef, Path),
    /// The picture, chart, shape or text box at byte `.2` of its paragraph.
    Object(StoryRef, Path, usize),
}

/// Content its page or its box does not show whole.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Overflow {
    /// Text of the text box story `Document::parts` holds under this id: hidden, or cut at the
    /// box's edge.
    TextBox(u32),
    /// Text past the edge of a table cell whose row has an exact height, by the cell's path (its
    /// table's, the row, the cell).
    Cell(StoryRef, Path),
    /// A floating object wholly outside its page.
    OffPage(StoryRef, Path, usize),
    /// A table cell wholly outside its page (the first of its table), by the cell's path.
    CellOffPage(StoryRef, Path),
    /// A table row a page break cuts in two, by the path of its first cell.
    SplitRow(StoryRef, Path),
}

/// Whether `line` shows a character or an object of `text`, its paragraph's.
fn shows(line: &Line, text: &str) -> bool {
    text.get(line.start..line.stop).is_some_and(|t| !t.trim().is_empty())
}

/// The page area of placed lines, upright or turned.
fn lines_area(item: &Placed) -> Option<Rect> {
    if let Some(turned) = item.turned_bounds() {
        return Some(turned);
    }
    let Placed::Lines { para, l0, l1, x, y, .. } = item else { return None };
    let lines = para.lines.get(*l0..*l1)?;
    let (first, last) = (lines.first()?, lines.last()?);
    let right = lines.iter().map(|l| l.right).fold(0.0f32, f32::max);
    Some(Rect::new(*x, *y, right, last.top + last.height - first.top))
}

/// Where the text of the last line of `l0..l1` that shows any ends, below the lines' top `y`.
fn text_bottom(para: &ParaLayout, text: &str, l0: usize, l1: usize, y: f32) -> Option<f32> {
    let lines = para.lines.get(l0..l1)?;
    let last = lines.iter().rev().find(|line| shows(line, text))?;
    Some(y + last.baseline + last.descent - lines.first()?.top)
}

fn parts(page: &Page) -> [&[Placed]; 3] {
    [&page.items, &page.header, &page.footer]
}

impl DocLayout {
    /// Where `what` lies on page `page` (from 0), page points: a paragraph's lines, a table's
    /// cells, a drawing object's frame as it is turned. `None` when the page shows nothing of it:
    /// it is elsewhere, or empty.
    pub fn area_of(&self, doc: &Document, page: usize, what: &Shown) -> Option<Rect> {
        let page = self.pages.get(page)?;
        if let Shown::Paragraph(story, path) = what {
            let text = &doc.para(*story, path)?.text;
            if text.trim().is_empty() {
                return None;
            }
        }
        let area = parts(page)
            .into_iter()
            .flatten()
            .filter_map(|item| match (item, what) {
                (Placed::Lines { story, path, .. }, Shown::Paragraph(s, p)) if (story, path) == (s, p) => lines_area(item),
                (Placed::Cell { rect, table, story, .. }, Shown::Table(s, p)) if (story, table) == (s, p) => Some(*rect),
                (Placed::Object { rect, spin, story, path, off, .. }, Shown::Object(s, p, o)) if (story, path, off) == (s, p, o) => {
                    Some(spin.bounds(*rect))
                }
                _ => None,
            })
            .reduce(|a, b| a.union(&b))?;
        let paper = Rect::new(0.0, 0.0, page.w, page.h);
        area.intersects(&paper).then(|| {
            let (x, y) = (area.x.max(0.0), area.y.max(0.0));
            Rect::new(x, y, area.right().min(paper.w) - x, area.bottom().min(paper.h) - y)
        })
    }

    /// The pages (counted from 1) on which each of `pictures` (keys in `Document::media`) is first
    /// seen, in order, each page once.
    pub fn pages_with(&self, doc: &Document, pictures: &BTreeSet<String>) -> Vec<usize> {
        let mut left: BTreeSet<&str> = pictures.iter().map(String::as_str).collect();
        let mut pages = Vec::new();
        for (number, page) in self.pages.iter().enumerate() {
            if left.is_empty() {
                break;
            }
            let before = left.len();
            for item in parts(page).into_iter().flatten() {
                let Placed::Object { story, path, off, .. } = item else { continue };
                if let Some(object) = doc.para(*story, path).and_then(|p| p.object_at(*off)) {
                    object.pictures(&mut |key| {
                        left.remove(key);
                    });
                }
            }
            if left.len() < before {
                pages.push(number + 1);
            }
        }
        pages
    }

    /// Everything that does not fit where it is, each once, in page order.
    pub fn overflows(&self, doc: &Document) -> Vec<Overflow> {
        let mut found = Found::default();
        // The rows with a cell on a page before this one.
        let mut rows: HashMap<(StoryRef, &Path, usize), usize> = HashMap::new();
        let mut wide: HashSet<(StoryRef, &Path)> = HashSet::new();
        // Of each text box's paragraphs: the lines placed.
        let mut boxes: HashMap<u32, HashMap<&Path, (usize, &ParaLayout)>> = HashMap::new();
        for (number, page) in self.pages.iter().enumerate() {
            let paper = Rect::new(0.0, 0.0, page.w, page.h);
            for items in parts(page) {
                exact_rows(doc, items, &mut found);
                // The boxes whose text is cut at their bottom edge: until which item, and where.
                let mut clips: Vec<(usize, f32)> = Vec::new();
                for (i, item) in items.iter().enumerate() {
                    clips.retain(|(end, _)| i < *end);
                    match item {
                        Placed::Clip { rect, items } => clips.push((i + 1 + items, rect.bottom())),
                        Placed::Lines { story: StoryRef::Part(id), path, para, l0, l1, y, turn, .. }
                            if doc.parts.get(id).is_some_and(|part| part.kind == PartKind::TextBox) =>
                        {
                            let placed = boxes.entry(*id).or_default().entry(path).or_insert((0, para));
                            placed.0 = placed.0.max(*l1);
                            let text = doc.para(StoryRef::Part(*id), path).map_or("", |p| p.text.as_str());
                            let edge = clips.iter().map(|(_, bottom)| *bottom).reduce(f32::min);
                            if !turn.is_turned()
                                && let (Some(edge), Some(bottom)) = (edge, text_bottom(para, text, *l0, *l1, *y))
                                && bottom > edge + SLACK
                            {
                                found.push(Overflow::TextBox(*id));
                            }
                        }
                        Placed::Object { rect, spin, story, path, off, wrap, .. }
                            if *wrap != Wrap::Inline && !spin.bounds(*rect).intersects(&paper) =>
                        {
                            found.push(Overflow::OffPage(*story, path.clone(), *off));
                        }
                        Placed::Cell { rect, table, row, cell, story } => {
                            if (rect.x >= paper.w || rect.right() <= 0.0) && wide.insert((*story, table)) {
                                found.push(Overflow::CellOffPage(*story, cell_path(table, *row, *cell)));
                            }
                            let first = *rows.entry((*story, table, *row)).or_insert(number);
                            // A header row is on every page its table is on.
                            if first < number
                                && *story == StoryRef::Body
                                && doc.table(*story, table).and_then(|t| t.rows.get(*row)).is_some_and(|row| !row.props.header)
                            {
                                found.push(Overflow::SplitRow(*story, cell_path(table, *row, 0)));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut hidden: Vec<u32> = boxes.iter().filter(|(id, placed)| hides_text(doc, **id, placed)).map(|(id, _)| *id).collect();
        hidden.sort_unstable();
        for id in hidden {
            found.push(Overflow::TextBox(id));
        }
        found.list
    }

    /// The first of the blank pages the document ends in (from 0), and the empty body paragraphs
    /// that make them, which found no room on the page before. A blank page has nothing but empty
    /// lines between its header and its footer. `None` when the last page shows something, and when
    /// the document asks for the page: a page or column break, or a section that starts there.
    pub fn blank_end(&self, doc: &Document) -> Option<(usize, Vec<Path>)> {
        let first = self.pages.iter().rposition(|page| !page.items.iter().all(|item| shows_nothing(doc, item)))? + 1;
        let mut paths: Vec<Path> = Vec::new();
        for item in self.pages.get(first..)?.iter().flat_map(|page| &page.items) {
            let Placed::Lines { path, para, .. } = item else { continue };
            if para.rp.page_break_before {
                return None;
            }
            if paths.last() != Some(path) {
                paths.push(path.clone());
            }
        }
        // Every block from the first of them to the document's end, each on its own.
        let start = paths.first()?.last();
        if paths.iter().enumerate().any(|(i, path)| *path != Path::top(start + i)) || start + paths.len() != doc.body.len() {
            return None;
        }
        let before = &**doc.body.get(start.checked_sub(1)?)?;
        let asked = |p: &Paragraph| p.section.is_some() || p.text.chars().rev().take_while(|c| *c == OBJ || c.is_whitespace()).any(is_break);
        let asked_for = matches!(before, Block::Para(p) if asked(p)) || paths.iter().any(|path| doc.para(StoryRef::Body, path).is_none_or(asked));
        (!asked_for).then_some((first, paths))
    }
}

fn is_break(c: char) -> bool {
    matches!(c, PAGE_BREAK | COLUMN_BREAK)
}

/// Whether `item` is a line around the page or between its columns, or lines of a body paragraph
/// that shows nothing: no text, number, object, border or shading, only the places of bookmarks and
/// comments.
fn shows_nothing(doc: &Document, item: &Placed) -> bool {
    let (path, para) = match item {
        // A paragraph's own border is told by the paragraph.
        Placed::Rule { .. } => return true,
        Placed::Lines { story: StoryRef::Body, path, para, .. } => (path, para),
        _ => return false,
    };
    para.label.is_none()
        && para.rp.borders.is_none()
        && para.rp.shading.is_none()
        && doc.para(StoryRef::Body, path).is_some_and(|p| {
            p.text.chars().all(|c| c == OBJ || c.is_whitespace())
                && p.objects.iter().all(|object| {
                    matches!(
                        object,
                        InlineObject::BookmarkStart { .. }
                            | InlineObject::BookmarkEnd { .. }
                            | InlineObject::CommentStart { .. }
                            | InlineObject::CommentEnd { .. }
                    )
                })
        })
}

#[derive(Default)]
struct Found {
    list: Vec<Overflow>,
    seen: HashSet<Overflow>,
}

impl Found {
    fn push(&mut self, overflow: Overflow) {
        if self.seen.insert(overflow.clone()) {
            self.list.push(overflow);
        }
    }
}

fn cell_path(table: &Path, row: usize, cell: usize) -> Path {
    let mut path = table.0.clone();
    path.extend([row as u32, cell as u32]);
    Path(path)
}

/// Whether text of box `id` starts below the box, where the layout leaves its lines out: `placed`
/// holds the lines it kept (a box shows its first line at least, so one with none is not laid
/// out).
fn hides_text(doc: &Document, id: u32, placed: &HashMap<&Path, (usize, &ParaLayout)>) -> bool {
    doc.para_paths(StoryRef::Part(id)).iter().any(|path| {
        let Some(p) = doc.para(StoryRef::Part(id), path) else { return false };
        match placed.get(path) {
            Some((l1, para)) => para.lines.get(*l1..).is_some_and(|rest| rest.iter().any(|line| shows(line, &p.text))),
            None => {
                // Hidden text and tracked deletions may take no line without being cut.
                let mut at = 0;
                p.runs.iter().any(|run| {
                    let text = p.text.get(at..at + run.len).unwrap_or("");
                    at += run.len;
                    run.props.hidden != Some(true) && run.props.del.is_none() && !text.trim().is_empty()
                })
            }
        }
    })
}

/// The cells of exact-height rows whose text runs past the cell (the row does not grow, and the
/// text goes over what is below).
fn exact_rows(doc: &Document, items: &[Placed], found: &mut Found) {
    let mut cells: HashMap<(StoryRef, Path), Rect> = HashMap::new();
    for item in items {
        let Placed::Cell { rect, table, row, cell, story } = item else { continue };
        let Some(t) = doc.table(*story, table) else { continue };
        let Some(r) = t.rows.get(*row) else { continue };
        let exact = r.props.height_rule == HeightRule::Exact && r.props.height.is_some_and(|h| h > 0.0);
        match r.cells.get(*cell).map(|c| c.props.vmerge) {
            Some(VMerge::Continue) => {
                // The merged cell above reaches down through this one.
                let above = cells.iter_mut().find(|((s, path), above)| {
                    s == story && path.0.starts_with(&table.0) && (above.x - rect.x).abs() < SLACK && (above.bottom() - rect.y).abs() < SLACK
                });
                if let Some((_, above)) = above {
                    *above = above.union(rect);
                }
            }
            Some(_) if exact => {
                cells.insert((*story, cell_path(table, *row, *cell)), *rect);
            }
            _ => {}
        }
    }
    if cells.is_empty() {
        return;
    }
    for item in items {
        let Placed::Lines { story, path, para, l0, l1, y, .. } = item else { continue };
        // The innermost cell the paragraph is in.
        let Some(cell) = path.0.split_last().map(|(_, cell)| Path(cell.to_vec())) else { continue };
        let Some(rect) = cells.get(&(*story, cell.clone())) else { continue };
        let Some(p) = doc.para(*story, path) else { continue };
        let past = match item.turned_bounds() {
            Some(b) => !p.text.trim().is_empty() && (b.x < rect.x - SLACK || b.right() > rect.right() + SLACK),
            None => text_bottom(para, &p.text, *l0, *l1, *y).is_some_and(|bottom| bottom > rect.bottom() + SLACK),
        };
        if past {
            found.push(Overflow::Cell(*story, cell));
        }
    }
}
