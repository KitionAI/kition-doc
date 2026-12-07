//! Moving in and out of the text flows by hand.
//!
//! A press first decides which flow of text it is in (`press_story`):
//!
//! - **Editing the body** (or a text box, a note): a press on a text box's text goes into the text
//!   box (`story_at`); a press anywhere else is the body's, the page's top and bottom margins too
//!   (a click above the first line puts the caret in it). A **double click** in the
//!   header or footer area opens that page's header or footer (`header.edit` / `footer.edit` make
//!   one when the page has none) with the caret where it was double-clicked.
//! - **Editing a header or footer**: a press in the header or footer area of any page is that
//!   area's (a single click goes from the header to the footer), a text box in it
//!   too; a single press on the body does nothing (it does not leave); a **double click** on
//!   the body leaves, the caret where it was double-clicked. Escape does not leave; Close
//!   Header and Footer does.
//!
//! The double click goes in or out as its second press is let go (the browser's double click
//! event does it for a host that sends only that event). While a header or footer is edited the
//! body is drawn faded and the header and footer drawn as they print, with a dashed line along each
//! area's edge and its label (`flow_overlays`).
//!
//! **Links**: Cmd+click (Ctrl elsewhere) on a link follows it: a web or mail address is opened by
//! the host (the editor's `openUrl` request, `host/openUrl`), a link to a bookmark puts the caret
//! there; the pointer over a link with Cmd held is a hand. A click without Cmd puts the caret.
//!
//! Footnotes and equations are not entered by a click here (`docs/gaps.md`).

use kition_doc_doc::{PartKind, Pos, StoryRef};
use kition_doc_engine::layout::DocLayout;
use kition_kit::tools::ToolOverlay;
use serde_json::json;

use crate::{DocDocument, PageArea};

/// The area of a page a press is in: its header's, its footer's, or the body's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Zone {
    Header,
    Footer,
    Body,
}

/// How far the dashed edge of a header or footer area is drawn from the body (points).
const EDGE_GAP: f32 = 3.0;
/// The edges and labels take the kit's brand.
const EDGE: [u8; 4] = [crate::BRAND[0], crate::BRAND[1], crate::BRAND[2], 255];
/// Pages with the edges drawn, at most (a long document's).
const EDGED_PAGES: usize = 500;

/// The zone of page point (`x`, `y`): above the body is the header's, below it the footer's, on
/// the page; a blank page (one inserted so a section starts on an odd page) and the pasteboard
/// are the body's.
pub(crate) fn zone(layout: &DocLayout, page: usize, y: f32) -> Zone {
    let Some(p) = layout.pages.get(page) else { return Zone::Body };
    if p.blank || !(0.0..=p.h).contains(&y) {
        return Zone::Body;
    }
    if y < p.body.y {
        Zone::Header
    } else if y > p.body.bottom() {
        Zone::Footer
    } else {
        Zone::Body
    }
}

impl DocDocument {
    /// Whether the caret is in a header or a footer (not a text box, not a note).
    pub(crate) fn editing_header_footer(&self) -> bool {
        let session = self.session.borrow();
        matches!(session.sel.focus.story, StoryRef::Part(id) if session.doc.parts.get(&id).is_some_and(|part| matches!(part.kind, PartKind::Header | PartKind::Footer)))
    }

    /// Whether `story` is a text box's text.
    fn is_text_box(&self, story: StoryRef) -> bool {
        matches!(story, StoryRef::Part(id) if self.session.borrow().doc.parts.get(&id).is_some_and(|part| part.kind == PartKind::TextBox))
    }

    /// The story a press at page point (`x`, `y`) of `page` is in, by the rules of the module docs;
    /// `None` when it is the header or footer area of a page that has none yet, or the body while a
    /// header or footer is edited (a single press there does nothing).
    pub(crate) fn press_story(&self, layout: &DocLayout, page: usize, x: f32, y: f32) -> Option<StoryRef> {
        let focus = self.session.borrow().sel.focus.story;
        let zone = zone(layout, page, y);
        if self.editing_header_footer() {
            let p = layout.pages.get(page)?;
            return match zone {
                Zone::Body => layout.header_footer_text_box_at(page, x, y).map(StoryRef::Part),
                Zone::Header | Zone::Footer => match layout.header_footer_text_box_at(page, x, y) {
                    Some(text_box) => Some(StoryRef::Part(text_box)),
                    None => if zone == Zone::Header { p.header_story } else { p.footer_story }.map(StoryRef::Part),
                },
            };
        }
        // A text box's text, the story the caret is in (a note), or the body.
        let under = layout.story_at(page, x, y).filter(|story| *story == StoryRef::Body || *story == focus || self.is_text_box(*story));
        Some(under.unwrap_or(StoryRef::Body))
    }

    /// Whether a double click at `y` on `page` goes into the header or footer, or back to the
    /// body: a zone of the other flow than the one being edited.
    pub(crate) fn crosses_flow(&self, layout: &DocLayout, page: usize, y: f32) -> bool {
        (zone(layout, page, y) == Zone::Body) == self.editing_header_footer()
    }

    /// The double click at page point (`x`, `y`) of `page` that goes into the header or footer
    /// there, or back to the body: the caret goes where it was double-clicked.
    pub(crate) fn cross_flow(&mut self, page: usize, x: f32, y: f32) -> Result<(), String> {
        let layout = self.layout();
        let zone = zone(&layout, page, y);
        if zone == Zone::Body {
            // Back to the body (or a text box in it).
            let story = layout.story_at(page, x, y).filter(|story| *story == StoryRef::Body || self.is_text_box(*story)).unwrap_or(StoryRef::Body);
            let Some(pos) = layout.hit(page, x, y, story) else { return Ok(()) };
            return self.caret_to(page, &pos);
        }
        let header = zone == Zone::Header;
        let story = match layout.pages.get(page).and_then(|p| if header { p.header_story } else { p.footer_story }) {
            Some(id) => StoryRef::Part(id),
            None => match self.make_header_footer(&layout, page, x, y, header)? {
                Some(story) => story,
                None => return Ok(()),
            },
        };
        let layout = self.layout();
        match layout.hit(page, x, y, story) {
            Some(pos) => self.caret_to(page, &pos),
            // Not shown on this page (a first page's own header missing): the caret stays where
            // Edit Header put it.
            None => Ok(()),
        }
    }

    /// A press in the header or footer area of a page that has none, while a header or footer is
    /// edited: the area's is made and the caret goes where it was pressed.
    pub(crate) fn open_missing_area(&mut self, page: usize, x: f32, y: f32) -> Result<bool, String> {
        let layout = self.layout();
        let zone = zone(&layout, page, y);
        if zone == Zone::Body || !self.editing_header_footer() {
            return Ok(false);
        }
        let Some(story) = self.make_header_footer(&layout, page, x, y, zone == Zone::Header)? else { return Ok(false) };
        let layout = self.layout();
        if let Some(pos) = layout.hit(page, x, y, story) {
            self.caret_to(page, &pos)?;
        }
        Ok(true)
    }

    /// Makes the header (or footer) of `page`'s section with the existing `header.edit`
    /// (`footer.edit`), which takes the section from the body place the caret is at: the caret is
    /// put on the page's body first, and the place Close Header and Footer goes back to is kept.
    fn make_header_footer(&mut self, layout: &DocLayout, page: usize, x: f32, y: f32, header: bool) -> Result<Option<StoryRef>, String> {
        let Some(body) = layout.hit(page, x, y, StoryRef::Body) else { return Ok(None) };
        let back = {
            let mut session = self.session();
            let back = if session.sel.focus.story == StoryRef::Body { Some(session.sel.focus.clone()) } else { session.body_return.clone() };
            session.sel = kition_doc_engine::Selection::caret(body);
            back
        };
        let answer = self.session().run(if header { "header.edit" } else { "footer.edit" }, &json!({})).map_err(|error| error.to_string())?;
        self.session().body_return = back;
        Ok(answer.get("story").and_then(serde_json::Value::as_u64).and_then(|id| u32::try_from(id).ok()).map(StoryRef::Part))
    }

    /// The caret to `pos`, shown on `page` (a header repeats on every page).
    fn caret_to(&mut self, page: usize, pos: &Pos) -> Result<(), String> {
        self.session().page_hint = page;
        let params = json!({ "pos": self.pos_value(pos) });
        self.session().run("caret.set", &params).map(|_| ()).map_err(|error| error.to_string())
    }

    /// The link of the character under page point (`x`, `y`) of `page`, whose nearest place in its
    /// story is `pos`: the character before `pos` or after it, whichever the point is on, when the
    /// point is on its line.
    pub(crate) fn link_at(&self, layout: &DocLayout, page: usize, x: f32, y: f32, pos: &Pos) -> Option<String> {
        let caret = layout.caret_on(pos, page).filter(|caret| caret.page == page)?;
        if y < caret.top || y > caret.top + caret.height {
            return None;
        }
        let session = self.session.borrow();
        let para = session.doc.para_at(pos)?;
        let (start, end) = if x < caret.x { (para.prev_boundary(pos.off), pos.off) } else { (pos.off, para.next_boundary(pos.off)) };
        if start >= end || end > para.len() {
            return None;
        }
        // The point is on that character: between its edges (one point of slack).
        let edge = |off: usize| {
            layout.caret_on(&Pos { off, ..pos.clone() }, page).filter(|c| c.page == page && (c.top - caret.top).abs() < 0.5).map(|c| c.x)
        };
        let (a, b) = (edge(start)?, edge(end)?);
        if x < a.min(b) - 1.0 || x > a.max(b) + 1.0 {
            return None;
        }
        para.props_of_char(start).link.clone().filter(|link| !link.is_empty())
    }

    /// Follows `link` (Cmd+click): a bookmark's (`#name`) puts the caret there, any other the host
    /// opens (the editor's `openUrl`, which only sends the addresses a host may open).
    pub(crate) fn follow_link(&mut self, link: &str) -> Result<(), String> {
        if let Some(name) = link.strip_prefix('#') {
            let went = self.session().run("edit.goto", &json!({ "bookmark": name }));
            match went {
                Ok(_) => self.session().ui_requests.push(json!({ "scrollTo": "caret" })),
                Err(error) => self.session().status = error.to_string(),
            }
            return Ok(());
        }
        self.session().ui_requests.push(json!({ "open": "openUrl", "url": link }));
        Ok(())
    }

    /// While a header or footer is edited: on each page a dashed line along the header area's lower
    /// edge and the footer area's upper edge, each with its label (the editor draws the label in
    /// the person's language).
    pub(crate) fn flow_overlays(&self, layout: &DocLayout, areas: &[PageArea], out: &mut Vec<ToolOverlay>) {
        if !self.editing_header_footer() {
            return;
        }
        for (page, area) in layout.pages.iter().zip(areas).take(EDGED_PAGES) {
            if page.blank {
                continue;
            }
            let left = area.x;
            let right = area.x + f64::from(page.w);
            let text_left = area.x + f64::from(page.body.x);
            let top = area.y + f64::from(page.body.y - EDGE_GAP);
            let bottom = area.y + f64::from(page.body.bottom() + EDGE_GAP);
            out.push(ToolOverlay::Line { ax: left, ay: top, bx: right, by: top, color: EDGE, dashed: true });
            out.push(ToolOverlay::Label { x: text_left, y: top, text: "Header".into(), color: EDGE });
            out.push(ToolOverlay::Line { ax: left, ay: bottom, bx: right, by: bottom, color: EDGE, dashed: true });
            out.push(ToolOverlay::Label { x: text_left, y: bottom, text: "Footer".into(), color: EDGE });
        }
    }

    /// The pointer over a link with Cmd held: a hand (the press follows it).
    pub(crate) fn link_cursor(&self, layout: &DocLayout, page: usize, x: f32, y: f32) -> Option<String> {
        let story = self.press_story(layout, page, x, y)?;
        let pos = layout.hit(page, x, y, story)?;
        self.link_at(layout, page, x, y, &pos).map(|_| "pointer".into())
    }
}
