//! References in pasted text and inserted documents.

use kition_doc_doc::para::CodeField;
use kition_doc_doc::{CharProps, Document, InlineObject, Paragraph, PartKind, Path, Pos, StoryRef, para_block};
use kition_doc_engine::{MemoryBlobs, Session};
use serde_json::json;

fn reopened(doc: &Document) -> Document {
    kition_doc_docx::read(&kition_doc_docx::write(doc).unwrap()).unwrap()
}

fn bookmarked() -> Document {
    let mut d = Document::from_text("a");
    let props = CharProps::default();
    d.insert_object(&Pos::body(0, 1), InlineObject::BookmarkEnd { name: "Place".into() }, &props).unwrap();
    d.insert_object(&Pos::body(0, 0), InlineObject::BookmarkStart { name: "Place".into() }, &props).unwrap();
    d
}

#[test]
fn a_nested_reference_follows_the_renamed_bookmark_in_a_form() {
    let mut source = bookmarked();
    let field = InlineObject::Field {
        instr: r#"IF a = "a" "x" "y""#.into(),
        result: "x".into(),
        locked: false,
        code_runs: vec![],
        code_fields: vec![CodeField { start: 3, len: 1, instr: "REF Place".into() }],
    };
    source.insert_object(&source.end_of(StoryRef::Body), field, &CharProps::default()).unwrap();
    let bytes = kition_doc_docx::write(&source).unwrap();
    let mut target = bookmarked();
    target.split_paragraph(&target.end_of(StoryRef::Body)).unwrap();
    let mut s = Session::new(target);
    s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 0));
    s.run("form.addField", &json!({"kind": "documentPart", "name": "part"})).unwrap();
    let hash = kdm_model::kition_kit::session::sha256_hex(&bytes);
    let mut blobs = MemoryBlobs::default();
    blobs.0.insert(hash.clone(), bytes.into());
    s.add_blobs(&blobs).unwrap();
    let asset = json!({"asset": format!("kition-asset:{hash}"), "mime": "application/vnd.openxmlformats-officedocument.wordprocessingml.document"});
    s.run("form.fill", &json!({"values": {"part": asset}})).unwrap();
    for d in [&s.doc, &reopened(&s.doc)] {
        assert_eq!(d.bookmarks()[0].0, "Place");
        let name = &d.bookmarks()[1].0;
        assert_ne!(name, "Place");
        let p = d.para_at(&Pos::body(1, 0)).unwrap();
        let InlineObject::Field { code_fields, instr, .. } = p.objects.last().unwrap() else { panic!() };
        assert_eq!(code_fields[0].instr.trim(), format!("REF {name}"));
        assert_eq!(&instr[code_fields[0].start..][..code_fields[0].len], "a");
    }
}

#[test]
fn an_inserted_section_uses_the_headers_and_footers_from_its_file() {
    let mut src = Document::from_text("First\nMiddle\nLast");
    let mut dst = Document::from_text("Here");
    for d in [&mut src, &mut dst] {
        d.settings.even_odd_headers = true;
    }
    let mut section = src.last_section.clone();
    section.title_page = true;
    for (kind, set) in [(PartKind::Header, &mut section.headers), (PartKind::Footer, &mut section.footers)] {
        for (slot, label) in [(&mut set.default, "Default"), (&mut set.first, "First"), (&mut set.even, "Even")] {
            let p = Paragraph::with_text(&format!("{kind:?} {label}"), CharProps::default());
            *slot = Some(src.add_part(kind, vec![para_block(p)]));
        }
    }
    src.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(Box::new(section));
    dst.last_section.headers.default = Some(dst.add_part(PartKind::Header, vec![para_block(Paragraph::with_text("Here", CharProps::default()))]));
    let path = std::env::temp_dir().join(format!("kition-doc-insert-sections-{}.docx", std::process::id()));
    kition_doc_engine::io::save_path(&path, &src).unwrap();
    let mut s = Session::new(dst.clone());
    s.run("caret.docEnd", &json!({})).unwrap();
    let result = s.run("text.insertFromFile", &json!({"path": path}));
    std::fs::remove_file(path).unwrap();
    result.unwrap();
    for d in [&s.doc, &reopened(&s.doc)] {
        let section = d.para_at(&Pos::body(1, 0)).unwrap().section.as_ref().unwrap();
        for (kind, set) in [(PartKind::Header, section.headers), (PartKind::Footer, section.footers)] {
            for (id, label) in [(set.default, "Default"), (set.first, "First"), (set.even, "Even")] {
                assert_eq!(d.plain_text(StoryRef::Part(id.unwrap())), format!("{kind:?} {label}"));
            }
        }
        assert_eq!(d.plain_text(StoryRef::Part(d.last_section.headers.default.unwrap())), "Here");
    }
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.doc.parts, dst.parts);
    assert_eq!(s.doc.body, dst.body);
}

#[test]
fn opening_another_file_keeps_the_copied_list_and_revision_author() {
    use kition_doc_doc::props::NumRef;
    use kition_doc_doc::{ListKind, Revision, RevisionKind};
    use kition_doc_engine::cmd::insert::base64_encode;

    let numbered = |kind, author: &str| {
        let mut doc = Document::from_text("First\nSecond\nLast");
        let num = doc.numbering.add_list(kind);
        doc.revisions.push(Revision { kind: RevisionKind::Insert, author: author.into(), date: String::new() });
        let p = doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
        p.props.numbering = Some(NumRef { num, level: 0 });
        p.runs[0].props.ins = Some(0);
        doc
    };
    let mut src = numbered(ListKind::Numbered, "Ann");
    src.numbering.add_list(ListKind::Outline);
    src.revisions.push(Revision { author: "Other".into(), ..Default::default() });
    let mut s = Session::new(src);
    s.run("edit.selectAll", &json!({})).unwrap();
    s.run("edit.copy", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("edit.paste", &json!({})).unwrap();
    assert_eq!(s.doc.numbering.nums.len(), 2);
    assert_eq!(s.doc.revisions.len(), 2);
    let file = kition_doc_docx::write(&numbered(ListKind::Bullet, "Bo")).unwrap();
    s.run("file.open", &json!({"path": "list.docx", "data": base64_encode(&file)})).unwrap();
    let before = s.doc.clone();
    for (command, params) in
        [("edit.paste", json!({})), ("edit.pasteClipboardItem", json!({"index": 0})), ("edit.pasteSpecial", json!({"as":"formatted"}))]
    {
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run(command, &params).unwrap();
        assert_eq!(s.doc.numbering.nums.len(), before.numbering.nums.len() + 1);
        assert_eq!(s.doc.revisions.len(), before.revisions.len() + 1);
        for d in [&s.doc, &reopened(&s.doc)] {
            for (block, author, kind) in [(1, "Bo", ListKind::Bullet), (3, "Ann", ListKind::Numbered)] {
                let p = d.para_at(&Pos::body(block, 0)).unwrap();
                let n = p.props.numbering.unwrap();
                assert_eq!(d.numbering.level(n.num, n.level).unwrap().format, kition_doc_doc::numbering::levels_for(kind)[0].format);
                assert_eq!(d.revisions[p.runs[0].props.ins.unwrap() as usize].author, author);
            }
        }
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.numbering, before.numbering);
        assert_eq!(s.doc.revisions, before.revisions);
    }

    // One list item, into an empty paragraph with a different list already defined.
    s.sel = kition_doc_engine::Selection { anchor: Pos::body(1, 0), focus: Pos::body(1, 6) };
    s.run("edit.copy", &json!({})).unwrap();
    s.run("file.new", &json!({})).unwrap();
    s.doc.numbering.add_list(ListKind::Numbered);
    s.doc.numbering.nums[0].id = 8;
    s.run("edit.paste", &json!({})).unwrap();
    let item = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(item.props.numbering, before.para_at(&Pos::body(1, 0)).unwrap().props.numbering);
    assert_eq!(s.doc.revisions[item.runs[0].props.ins.unwrap() as usize].author, "Bo");
}

#[test]
fn formatted_text_inside_a_control_stays_inside_one_control_after_save() {
    use kition_doc_engine::Selection;
    use kition_doc_engine::cmd::forms::{content_text, controls};

    let mut d = Document::from_text("AB\nx");
    d.format_range(&Pos::body(1, 0), &Pos::body(1, 1), &|p| p.bold = Some(true)).unwrap();
    let mut s = Session::new(d);
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 2) };
    s.run("form.addField", &json!({"kind":"richText","name":"word"})).unwrap();
    s.sel = Selection { anchor: Pos::body(1, 0), focus: Pos::body(1, 1) };
    s.run("edit.copy", &json!({})).unwrap();
    s.sel = Selection::caret(Pos::body(0, 1));
    s.run("edit.paste", &json!({})).unwrap();
    for d in [&s.doc, &reopened(&s.doc)] {
        let fields = controls(d);
        assert_eq!(fields.len(), 1);
        assert_eq!(content_text(d, &fields[0].place), "AxB");
        let p = d.para_at(&Pos::body(0, 1)).unwrap();
        assert_eq!(p.props_of_char(1).bold, Some(true));
        assert_eq!(p.props_of_char(1).sdt[0].id, fields[0].id);
    }
    s.run("edit.undo", &json!({})).unwrap();
    s.sel = Selection::caret(Pos::body(0, 1));
    let before = s.doc.clone();
    assert!(s.run("edit.paste", &json!({"text":"one\ntwo"})).is_err());
    assert_eq!(s.doc, before);
    s.sel = Selection::caret(Pos::body(0, 2));
    s.run("edit.paste", &json!({})).unwrap();
    let d = reopened(&s.doc);
    assert_eq!(content_text(&d, &controls(&d)[0].place), "AB");
}

/// Text copied to another program lost its footnotes: the HTML beside it had neither the mark nor
/// what the note says.
#[test]
fn copied_text_takes_its_footnotes_along() {
    let mut s = Session::new(Document::from_text("First\nSecond\nThird"));
    for (block, note) in [(0, "of the first"), (1, "of the second")] {
        s.sel = kition_doc_engine::Selection::caret(s.doc.clamp(&Pos::body(block, usize::MAX)));
        s.run("footnote.insert", &json!({ "text": note })).unwrap();
    }
    let copied = |s: &mut Session, block: usize| {
        s.sel = kition_doc_engine::Selection { anchor: Pos::body(block, 0), focus: s.doc.clamp(&Pos::body(block, usize::MAX)) };
        let copied = s.run("edit.copy", &json!({})).unwrap();
        (copied["text"].as_str().unwrap().to_owned(), copied["html"].as_str().unwrap().to_owned())
    };
    let (text, html) = copied(&mut s, 1);
    assert_eq!(text, "Second");
    assert!(html.contains("Second") && html.matches("<sup>1</sup>").count() == 2 && html.contains("of the second"), "{html}");
    assert!(!html.contains("of the first"), "{html}");
    let (_, html) = copied(&mut s, 2);
    assert!(html.contains("Third") && !html.contains("<sup>") && !html.contains("<hr>"), "{html}");
    // A part of what a note says is that part alone, also with the note's own mark before it.
    s.sel = kition_doc_engine::Selection::caret(s.doc.clamp(&Pos::body(2, usize::MAX)));
    s.run("footnote.insert", &json!({ "text": "One. Two." })).unwrap();
    let part = s.doc.parts.iter().filter(|(_, part)| part.kind == PartKind::Footnote).map(|(id, _)| *id).max().unwrap();
    let start = s.doc.start_of(StoryRef::Part(part));
    let mut end = start.clone();
    let said = s.doc.para_at(&start).unwrap().text.clone();
    end.off = said.find("One.").unwrap() + "One.".len();
    s.sel = kition_doc_engine::Selection { anchor: start, focus: end };
    let html = s.run("edit.copy", &json!({})).unwrap()["html"].as_str().unwrap().to_owned();
    assert!(html.contains("One.") && !html.contains("Two.") && !html.contains("<hr>"), "{html}");
}
