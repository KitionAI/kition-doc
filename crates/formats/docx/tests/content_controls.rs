//! A content control (`w:sdt`) is a model object (`doc.file.docx/content-controls`): its name
//! (`w:tag`), shown name (`w:alias`), kind, lock, placeholder, list items, date and date format and
//! check box state are read into [`ContentControl`], for controls around paragraphs, tables and
//! runs, in table cells, headers and footers. Saved again, each control's properties are written
//! as the file had them, the markup the model does not hold included; a change to the model is
//! written to the file and read back.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;

use kition_doc_doc::{Block, Blocks, ContentControl, ControlKind, ControlOption, Document, Wrapper};

#[path = "sources/content_controls.rs"]
mod sources;

use sources::*;

/// Every `word/*.xml` part of a package, by name.
fn word_parts(package: &[u8]) -> BTreeMap<String, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().to_owned();
        if name.starts_with("word/") && name.ends_with(".xml") {
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            out.insert(name, s);
        }
    }
    out
}

/// Each content control of the document (by its wrapper id, in story order) with the text it holds.
fn controls(doc: &Document) -> Vec<(ContentControl, String)> {
    let mut found: BTreeMap<u32, (usize, ContentControl, String)> = BTreeMap::new();
    let mut add = |w: &Wrapper, text: &str| {
        let Some(c) = &w.content_control else { return };
        let next = found.len();
        let entry = found.entry(w.id).or_insert_with(|| (next, (**c).clone(), String::new()));
        assert_eq!(entry.1, **c, "every block and run of a control holds the same control");
        entry.2.push_str(text);
    };
    fn walk(blocks: &Blocks, add: &mut dyn FnMut(&Wrapper, &str)) {
        for b in blocks {
            match &**b {
                Block::Para(p) => {
                    for w in &p.wrap {
                        add(w, &p.text);
                    }
                    let mut at = 0;
                    for run in &p.runs {
                        let text = p.text.get(at..at + run.len).unwrap_or_default();
                        for w in &run.props.sdt {
                            add(w, text);
                        }
                        at += run.len;
                    }
                }
                Block::Table(t) => {
                    for w in &t.wrap {
                        add(w, "<table>");
                    }
                    for cell in t.rows.iter().flat_map(|r| &r.cells) {
                        walk(&cell.blocks, add);
                    }
                }
            }
        }
    }
    walk(&doc.body, &mut add);
    for part in doc.parts.values() {
        walk(&part.blocks, &mut add);
    }
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_by_key(|(order, _, _)| *order);
    list.into_iter().map(|(_, c, t)| (c, t)).collect()
}

fn control(name: &str, kind: ControlKind) -> ContentControl {
    ContentControl { name: Some(name.into()), kind, ..Default::default() }
}

fn option(value: &str, label: &str) -> ControlOption {
    ControlOption { value: value.into(), label: label.into() }
}

#[test]
fn every_kind_of_content_control_is_read_into_the_model() {
    let doc = kition_doc_docx::read(&source()).unwrap();
    let got = controls(&doc);
    let rich = ContentControl {
        label: Some("Intro".into()),
        placeholder: Some("DefaultPlaceholder_1081868574".into()),
        showing_placeholder: true,
        ..control("intro", ControlKind::RichText)
    };
    let name = ContentControl { label: Some("Client name".into()), read_only: true, ..control("client", ControlKind::Text) };
    let agree = ContentControl { checked: true, ..control("agree", ControlKind::Checkbox) };
    let signed = ContentControl {
        label: Some("Signed on".into()),
        locked: true,
        date: Some("2026-12-18T00:00:00Z".into()),
        date_format: Some("yyyy-MM-dd".into()),
        ..control("signed", ControlKind::Date)
    };
    let city = ContentControl { options: vec![option("a", "Alpha"), option("b", "Beta")], ..control("city", ControlKind::ComboBox) };
    let size = ContentControl {
        locked: true,
        read_only: true,
        options: vec![option("s", "Small"), option("l", "Large")],
        ..control("size", ControlKind::ListBox)
    };
    let cell = ContentControl { multiline: true, ..control("amount", ControlKind::Text) };
    let table = ContentControl { label: Some("Prices".into()), kind: ControlKind::Group, ..Default::default() };
    let logo = control("logo", ControlKind::Image);
    let cover = ContentControl { kind: ControlKind::Other, ..Default::default() };
    let rows = control("items", ControlKind::RepeatingSection);
    let header = ContentControl { label: Some("Reference".into()), ..control("reference", ControlKind::Text) };
    let footer = ContentControl { date_format: Some("d MMMM yyyy".into()), ..control("printed", ControlKind::Date) };
    let want = vec![
        (rich, "Click or tap here to enter text.Second line.".to_owned()),
        (name, "Ada Lovelace".into()),
        (agree, "\u{2612}".into()),
        (signed, "2026-12-18".into()),
        (city, "Beta".into()),
        (size, "Small".into()),
        (table, "<table>".into()),
        (cell, "12.50".into()),
        (logo, "[logo]".into()),
        (cover, "Cover".into()),
        (rows, "Item one".into()),
    ];
    let (body, parts) = got.split_at(want.len().min(got.len()));
    assert_eq!(body, want.as_slice());
    let mut parts = parts.to_vec();
    parts.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    assert_eq!(parts, [(footer, "18 December 2026".to_owned()), (header, "REF-7".into())]);
    // Fields are the kinds that take a value.
    assert!(got.iter().filter(|(c, _)| c.kind.is_field()).count() == 10);
    // The wrapper's markup holds what the model does not: the control's id, its run properties.
    let Block::Para(p) = &*doc.body[3] else { panic!() };
    let w = p.runs.iter().find_map(|r| r.props.sdt.first()).unwrap();
    assert!(w.xml.contains(r#"<w:id w:val="202"/>"#) && w.xml.contains("<w:rPr><w:b/></w:rPr>"), "{}", w.xml);
    assert!(!w.xml.contains("Client name") && !w.xml.contains("contentLocked"), "{}", w.xml);
}

#[test]
fn content_controls_are_written_back_as_the_file_had_them() {
    let doc = kition_doc_docx::read(&source()).unwrap();
    let saved = kition_doc_docx::write(&doc).unwrap();
    let written: String = word_parts(&saved).into_values().collect();
    for pr in ALL {
        assert!(written.contains(&format!("<w:sdt>{pr}<w:sdtContent>")), "{pr} is written back as it was:\n{written}");
    }
    let back = kition_doc_docx::read(&saved).unwrap();
    assert_eq!(controls(&back), controls(&doc));
    assert_eq!(word_parts(&kition_doc_docx::write(&back).unwrap()), word_parts(&saved), "a second round trip writes the same");
}

#[test]
fn a_change_to_a_content_control_is_written_and_read_back() {
    let mut doc = kition_doc_docx::read(&source()).unwrap();
    let Block::Para(p) = Arc::make_mut(&mut doc.body[3]) else { panic!() };
    for run in &mut p.runs {
        for w in &mut run.props.sdt {
            let Some(c) = w.content_control.as_deref_mut() else { continue };
            match c.name.as_deref() {
                Some("client") => {
                    c.label = Some("Customer".into());
                    c.read_only = false;
                    c.locked = true;
                }
                Some("agree") => c.checked = false,
                Some("signed") => c.date = Some("2027-01-02T00:00:00Z".into()),
                Some("size") => c.options.push(option("m", "Medium")),
                _ => {}
            }
        }
    }
    let saved = kition_doc_docx::write(&doc).unwrap();
    let xml = &word_parts(&saved)["word/document.xml"];
    assert!(xml.contains(r#"<w:alias w:val="Customer"/><w:tag w:val="client"/><w:id w:val="202"/><w:lock w:val="sdtLocked"/><w:text/>"#), "{xml}");
    assert!(xml.contains(r#"<w14:checkbox><w14:checked w14:val="0"/><w14:checkedState"#), "{xml}");
    assert!(xml.contains(r#"<w:date w:fullDate="2027-01-02T00:00:00Z"><w:dateFormat w:val="yyyy-MM-dd"/><w:lid w:val="en-US"/>"#), "{xml}");
    assert!(
        xml.contains(r#"<w:listItem w:displayText="Large" w:value="l"/><w:listItem w:displayText="Medium" w:value="m"/></w:dropDownList>"#),
        "{xml}"
    );
    let back = kition_doc_docx::read(&saved).unwrap();
    assert_eq!(controls(&back), controls(&doc));
}
