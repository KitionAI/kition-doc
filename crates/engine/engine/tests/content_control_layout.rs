//! A content control's content lays out exactly as it did while the control was markup kept
//! around it (`doc.file.docx/content-controls`): the model object a control is takes no room and
//! moves nothing. Only its start and end marks do, as before ([`kition_doc_doc::props::ControlMarks`]).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use kition_doc_doc::{Block, Blocks, Document};
use kition_doc_layout::{DocLayout, LayoutCache, LayoutOptions, Page, Placed};

#[path = "../../../formats/docx/tests/sources/content_controls.rs"]
mod sources;

/// What a page shows, as positions and glyphs: every line's place, height, baseline, cluster
/// positions and glyphs, and every other item as it is.
fn geometry(page: &Page) -> Vec<String> {
    let item = |p: &Placed| match p {
        Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
            let lines: Vec<String> = para.lines[*l0..*l1].iter().map(|l| format!("{} {} {} {:?}", l.top, l.height, l.baseline, l.xs)).collect();
            let glyphs: Vec<u32> = para.glyphs.iter().map(|g| g.gid).collect();
            format!("lines {story:?} {path:?} {x} {y} {turn:?} {} {lines:?} {glyphs:?}", para.height)
        }
        other => format!("{other:?}"),
    };
    let mut out = vec![format!("page {} {} {} {:?}", page.w, page.h, page.number, page.body)];
    out.extend(page.items.iter().map(item));
    out.extend(page.header.iter().map(|p| format!("header {}", item(p))));
    out.extend(page.footer.iter().map(|p| format!("footer {}", item(p))));
    out
}

fn layout(doc: &Document) -> DocLayout {
    kition_doc_layout::layout(doc, &mut LayoutCache::new(), &LayoutOptions::default())
}

fn pages(doc: &Document) -> Vec<Vec<String>> {
    layout(doc).pages.iter().map(geometry).collect()
}

/// `doc` with every wrapper changed by `f` (blocks, tables, runs; body and parts).
fn rewrap(doc: &Document, f: &dyn Fn(&mut Vec<kition_doc_doc::Wrapper>)) -> Document {
    fn walk(blocks: &mut Blocks, f: &dyn Fn(&mut Vec<kition_doc_doc::Wrapper>)) {
        for b in blocks {
            match Arc::make_mut(b) {
                Block::Para(p) => {
                    f(&mut p.wrap);
                    for run in &mut p.runs {
                        f(&mut run.props.sdt);
                    }
                }
                Block::Table(t) => {
                    f(&mut t.wrap);
                    for cell in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        walk(&mut cell.blocks, f);
                    }
                }
            }
        }
    }
    let mut d = doc.clone();
    walk(&mut d.body, f);
    for part in d.parts.values_mut() {
        walk(&mut part.blocks, f);
    }
    d
}

#[test]
fn content_controls_lay_out_as_the_markup_kept_around_their_content_did() {
    let doc = kition_doc_docx::read(&sources::source()).unwrap();
    let with_controls = pages(&doc);
    assert!(!with_controls.is_empty());
    let shown = format!("{with_controls:?}");
    assert!(shown.contains("header") && shown.contains("footer"), "the header's and footer's controls are laid out");
    // The same document whose controls are markup only, and with no wrapper at all: the same pages.
    let markup_only = rewrap(&doc, &|ws| ws.iter_mut().for_each(|w| w.content_control = None));
    assert_eq!(pages(&markup_only), with_controls);
    let unwrapped = rewrap(&doc, &|ws| ws.clear());
    assert_eq!(pages(&unwrapped), with_controls);
    // Saved and opened again, the same pages.
    let back = kition_doc_docx::read(&kition_doc_docx::write(&doc).unwrap()).unwrap();
    assert_eq!(pages(&back), with_controls);
}
