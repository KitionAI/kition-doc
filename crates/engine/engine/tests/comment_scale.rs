//! Comments at scale, counted rather than timed (CI machines vary): with 2,000 threads, a command
//! that touches one thread or no thread writes and reads only that thread in the KDM state, a
//! caret move goes over no document, and listing or locating every thread builds each block
//! list's text shape once. The real times are printed (and held to a generous budget).

use std::time::{Duration, Instant};

use kition_doc_engine::Session;
use kition_doc_engine::doc::{Comment, Document, InlineObject, Paragraph, PartKind, Pos, para_block};
use kition_doc_engine::kdm_model::counters::{Counts, counts};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// 2,000 paragraphs, each with a thread on its words 10..14 (a third with a reply, a quarter
/// resolved), and one plain paragraph at the end, as a session with a KDM state whose blocks and
/// comments have their tool ids, as the kit opens a document.
fn many_threads() -> Session {
    let mut d = Document::new();
    d.body =
        (0..2000).map(|i| para_block(Paragraph::with_text(&format!("Paragraph {i} with some words to comment on."), Default::default()))).collect();
    d.body.push(para_block(Paragraph::with_text("A plain paragraph without comments.", Default::default())));
    let mut next = 0u32;
    for i in 0..2000usize {
        let root = next;
        let part = d.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text(&format!("Comment {i}"), Default::default()))]);
        d.comments
            .insert(root, Comment { author: "Ann".into(), date: "2026-12-14T10:00:00Z".into(), resolved: i % 4 == 0, part, ..Default::default() });
        next += 1;
        if i % 3 == 0 {
            let part = d.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text("Reply", Default::default()))]);
            d.comments.insert(next, Comment { author: "Bo".into(), parent: Some(root), part, ..Default::default() });
            next += 1;
        }
        d.insert_object(&Pos::body(i, 14), InlineObject::CommentEnd { id: root }, &Default::default()).unwrap_or_else(|e| panic!("{e}"));
        d.insert_object(&Pos::body(i, 10), InlineObject::CommentStart { id: root }, &Default::default()).unwrap_or_else(|e| panic!("{e}"));
    }
    d.ensure_tool_ids();
    let mut s = Session::new(d);
    s.stable_ids = true;
    s.version().unwrap_or_else(|e| panic!("{e}"));
    s
}

fn caret(s: &mut Session, block: usize, off: usize) {
    run(s, "caret.set", json!({ "pos": serde_json::to_value(Pos::body(block, off)).unwrap_or_default() }));
}

/// Runs `f`, prints its time, holds it to a generous budget, and answers what it counted.
fn counted(what: &str, s: &mut Session, f: impl FnOnce(&mut Session)) -> Counts {
    let (before, at) = (counts(), Instant::now());
    f(s);
    let took = at.elapsed();
    println!("{what}: {took:?}");
    assert!(took < Duration::from_secs(10), "{what} took {took:?}");
    counts().since(before)
}

#[test]
fn edits_at_two_thousand_threads_touch_only_what_they_change() {
    let mut s = many_threads();
    let threads = run(&mut s, "comment.list", json!({})).as_array().cloned().unwrap_or_default();
    assert_eq!(threads.len(), 2000);
    let id = |n: usize| threads[n]["id"].clone();

    // Caret moves change nothing: no pass over the document for tool ids, no write.
    let passes = kition_doc_engine::doc::tool_id_passes();
    let moved = counted("10 caret moves", &mut s, |s| (0..10).for_each(|i| caret(s, i * 150, 3)));
    assert_eq!(kition_doc_engine::doc::tool_id_passes(), passes, "a caret move goes over no document");
    assert_eq!(moved.writes, 0);

    // A character typed where no comment is: one write, no comment or thread written again.
    let plain = counted("typing where no comment is", &mut s, |s| {
        caret(s, 2000, 1);
        run(s, "text.insert", json!({ "text": "x" }));
    });
    assert_eq!(plain.writes, 1, "the document before the command is not written again");
    assert_eq!((plain.registers, plain.thread_anchors), (0, 0), "{plain:?}");

    // In a commented paragraph: its thread (anchor and first comment) only.
    let near = counted("typing in a commented paragraph", &mut s, |s| {
        caret(s, 1000, 2);
        run(s, "text.insert", json!({ "text": "y" }));
    });
    assert_eq!(near.writes, 1);
    assert!(near.registers <= 1 && near.thread_anchors <= 1, "{near:?}");

    // Each comment command writes the thread it acts on, not every thread.
    for (what, command, params) in [
        ("comment.resolve", "comment.resolve", json!({ "id": id(1), "resolved": true })),
        ("comment.reply", "comment.reply", json!({ "id": id(2), "body": "Another reply", "name": "Cy" })),
        ("comment.edit", "comment.edit", json!({ "id": id(5), "body": "Comment 5, edited" })),
        ("comment.delete", "comment.delete", json!({ "id": id(7) })),
    ] {
        let c = counted(what, &mut s, |s| {
            run(s, command, params);
        });
        assert_eq!(c.writes, 1, "{what}");
        assert!(c.registers <= 3 && c.thread_anchors <= 1, "{what}: {c:?}");
    }
    let add = counted("comment.add", &mut s, |s| {
        let at = Pos::body(1500, 0);
        let to = Pos::body(1500, 9);
        run(s, "caret.set", json!({ "pos": serde_json::to_value(at).unwrap_or_default() }));
        run(s, "caret.set", json!({ "pos": serde_json::to_value(to).unwrap_or_default(), "extend": true }));
        run(s, "comment.add", json!({ "body": "One more", "name": "Dee" }));
    });
    assert!(add.registers <= 3 && add.thread_anchors <= 2, "comment.add: {add:?}");
    let undo = counted("edit.undo", &mut s, |s| {
        run(s, "edit.undo", json!({}));
    });
    assert!(undo.registers <= 2 && undo.thread_anchors <= 2, "edit.undo: {undo:?}");

    // Listing and locating every thread read each block list's shape once.
    let mut listed = Vec::new();
    let list = counted("comment.list", &mut s, |s| listed = run(s, "comment.list", json!({})).as_array().cloned().unwrap_or_default());
    assert!(list.list_shapes <= 2, "comment.list: {list:?}");
    let anchors: Vec<Value> = listed.iter().map(|t| t["anchor"].clone()).collect();
    let mut located = Vec::new();
    let locate = counted("comment.locate", &mut s, |s| {
        located = run(s, "comment.locate", json!({ "anchors": anchors })).as_array().cloned().unwrap_or_default()
    });
    assert!(locate.list_shapes <= 2 && locate.block_indexes <= 1, "comment.locate: {locate:?}");
    assert_eq!(located.len(), listed.len());
    assert!(located.iter().all(|l| l["found"] == json!(true)), "every thread is found");
}

/// The view as the KDM state reads it whole, against the session's view.
fn reads_the_same(s: &mut Session) {
    use kition_doc_engine::kdm_model::kition_kit::kdm::{ActorId, KdmState};
    use kition_doc_engine::kdm_model::kition_kit::session::KitModel;
    use kition_doc_engine::kdm_model::{normalize, read_document};
    let snapshot = s.snapshot().unwrap_or_else(|e| panic!("{e}"));
    let blobs = s.blobs().unwrap_or_else(|e| panic!("{e}"));
    let kdm_state = KdmState::load(kition_doc_engine::kdm_model::DocModel::schema(), &snapshot, ActorId::random()).unwrap_or_else(|e| panic!("{e}"));
    let (whole, _) = read_document(&kdm_state, &blobs).unwrap_or_else(|e| panic!("{e}"));
    assert!(normalize(&whole) == normalize(&s.doc), "the view read in part is the view read whole");
}

#[test]
fn undo_and_redo_of_typing_read_only_its_paragraph_again() {
    let mut s = many_threads();
    let quotes = |s: &mut Session| -> Vec<Value> {
        run(s, "comment.list", json!({})).as_array().into_iter().flatten().map(|t| t["anchor"]["quote"].clone()).collect()
    };
    let before = quotes(&mut s);
    for (what, block) in [("a commented paragraph", 1000), ("a paragraph without comments", 2000)] {
        caret(&mut s, block, 2);
        run(&mut s, "text.insert", json!({ "text": "z" }));
        let undo = counted(&format!("edit.undo of typing in {what}"), &mut s, |s| {
            run(s, "edit.undo", json!({}));
        });
        assert_eq!((undo.reloads, undo.patches), (0, 1), "{what}: undo {undo:?}");
        reads_the_same(&mut s);
        let redo = counted(&format!("edit.redo of typing in {what}"), &mut s, |s| {
            run(s, "edit.redo", json!({}));
        });
        assert_eq!((redo.reloads, redo.patches), (0, 1), "{what}: redo {redo:?}");
        reads_the_same(&mut s);
    }
    assert_eq!(quotes(&mut s), before, "every range still on its words");
}
