//! The numbers of footnotes and endnotes: from a first number on, through the document or over again on
//! each page or in each section, as its settings and sections say.

use std::collections::HashMap;

use kition_doc_doc::para::{InlineObject, NoteKind};
use kition_doc_doc::section::{LineNumberRestart, NoteNumbering};
use kition_doc_doc::{Document, Paragraph, PartKind, StoryRef};

use crate::{DocLayout, Placed, left_out_objects};

/// The page each footnote is referred to on, by note part id (see [`footnote_pages`]).
pub(crate) type NotePages = HashMap<u32, usize>;

/// How a section numbers one kind of notes.
#[derive(Clone, Copy, PartialEq)]
struct Way {
    /// The number they start with, and start over with.
    start: u32,
    restart: LineNumberRestart,
    /// The section gives a first number of its own: its notes start with it, whatever came before.
    anew: bool,
}

/// How each section numbers the notes `of` gives the numbering of, the document's being `settings`.
fn ways(doc: &Document, settings: NoteNumbering, of: impl Fn(&kition_doc_doc::section::SectionProps) -> NoteNumbering) -> Vec<Way> {
    let mut ways: Vec<Way> = Vec::new();
    for (_, sect) in doc.sections() {
        let own = of(sect);
        let start = own.start.or(settings.start).unwrap_or(1);
        // Sections split from one keep its first number; they count on.
        let anew = own.start.is_some() && ways.last().is_some_and(|before| before.start != start);
        ways.push(Way { start, restart: own.restart.or(settings.restart).unwrap_or(LineNumberRestart::Continuous), anew });
    }
    ways
}

/// Whether a section of `doc` numbers its footnotes from the start on each page.
pub(crate) fn by_page(doc: &Document) -> bool {
    ways(doc, doc.settings.footnote_numbering, |sect| sect.footnote_numbering).iter().any(|way| way.restart == LineNumberRestart::Page)
}

/// The numbers given so far to one kind of notes.
#[derive(Default)]
struct Count {
    /// The last number.
    last: Option<u32>,
    /// The section of the last note.
    section: usize,
    /// The last number on each page (`None`: a page not known yet), in sections that start over there.
    pages: HashMap<Option<usize>, u32>,
}

impl Count {
    /// The number of the next note, in section `section`, which numbers them `way`, and on page `page`.
    /// A note referred to again keeps the number it was `given`, and no note after it there gets that.
    fn next(&mut self, section: usize, page: Option<usize>, way: Way, given: Option<u32>) -> u32 {
        let before = match way.restart {
            LineNumberRestart::Page => self.pages.get(&page).copied(),
            LineNumberRestart::Section => self.last.filter(|_| self.section == section),
            LineNumberRestart::Continuous => self.last.filter(|_| self.section == section || !way.anew),
        };
        let n = given.unwrap_or_else(|| before.map_or(way.start, |n| n.saturating_add(1)));
        let last = before.map_or(n, |before| before.max(n));
        if way.restart == LineNumberRestart::Page {
            self.pages.insert(page, last);
        }
        (self.last, self.section) = (Some(last), section);
        n
    }
}

/// Note part ids in document order → numbers (footnotes and endnotes numbered separately). With
/// `hide_deleted`, notes whose reference mark is a tracked deletion are left out, as in the final
/// text. `pages` says where the footnotes are, for the sections that number each page's from the
/// start; those it does not have count on as on one page.
pub(crate) fn note_numbers(doc: &Document, hide_deleted: bool, pages: &NotePages) -> HashMap<u32, u32> {
    let mut m = HashMap::new();
    let (mut foot, mut end) = (Count::default(), Count::default());
    let footnotes = ways(doc, doc.settings.footnote_numbering, |sect| sect.footnote_numbering);
    let mut endnotes = ways(doc, doc.settings.endnote_numbering, |sect| sect.endnote_numbering);
    // Endnotes stand together, not on their references' pages.
    for way in endnotes.iter_mut().filter(|way| way.restart == LineNumberRestart::Page) {
        way.restart = LineNumberRestart::Continuous;
    }
    let ends: Vec<usize> = doc.sections().iter().map(|(end, _)| *end).collect();
    // Reading order, text boxes included where they are. A hidden reference mark still takes
    // its number; a deleted one (or one in a deleted text box) does not.
    let mut cur: Option<(usize, Vec<bool>)> = None;
    doc.objects_in_reading_order_at(&mut |block, p, k| {
        let key = p as *const Paragraph as usize;
        if cur.as_ref().is_none_or(|(at, _)| *at != key) {
            let deleted = left_out_objects(doc, p, None, true, hide_deleted);
            cur = Some((key, (0..p.objects.len()).map(deleted).collect()));
        }
        if cur.as_ref().is_some_and(|(_, deleted)| deleted.get(k).copied().unwrap_or(false)) {
            return false;
        }
        if let Some(InlineObject::NoteRef { kind, id, .. }) = p.objects.get(k) {
            let section = ends.partition_point(|end| *end < block);
            let (Some(footnotes), Some(endnotes)) = (footnotes.get(section), endnotes.get(section)) else { return true };
            let given = m.get(id).copied();
            let n = match kind {
                NoteKind::Footnote => foot.next(section, pages.get(id).copied(), *footnotes, given),
                NoteKind::Endnote => end.next(section, None, *endnotes, given),
            };
            m.insert(*id, n);
        }
        true
    });
    m
}

/// The page of `laid` each footnote is referred to on; for one referred to where no line shows it
/// (in a text box), the page its text starts on.
pub(crate) fn footnote_pages(doc: &Document, laid: &DocLayout) -> NotePages {
    let (mut referred, mut noted) = (NotePages::new(), NotePages::new());
    for (pi, page) in laid.pages.iter().enumerate() {
        for it in &page.items {
            let Placed::Lines { story, para, l0, l1, .. } = it else { continue };
            if let StoryRef::Part(id) = story
                && doc.parts.get(id).is_some_and(|part| part.kind == PartKind::Footnote)
            {
                noted.entry(*id).or_insert(pi);
            }
            let (Some(first), Some(last)) = (para.lines.get(*l0), l1.checked_sub(1).and_then(|l| para.lines.get(l))) else { continue };
            for (at, id) in &para.notes {
                if (first.c0..last.c1).contains(at) {
                    referred.entry(*id).or_insert(pi);
                }
            }
        }
    }
    noted.extend(referred);
    noted
}
