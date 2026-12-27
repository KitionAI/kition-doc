//! A comment's file identity (its paragraph id, durable id and UTC date, which
//! `commentsExtended`, `commentsIds` and `commentsExtensible` name it by) and the people part
//! replicate, and a KDM state keeps them across edits, so a saved file's comment parts stay
//! consistent. They are the comment's own `props` register (rule M23 lets a kit add optional
//! fields to `Comment`), and the people part a blob.

mod common;

use std::sync::Arc;

use common::{SharedBlobs, assert_same, edit, first, new_kdm_state, para, peer, sync};
use kdm_model::{decode, encode, read_document};
use kition_doc_doc::{Comment, Document, PartKind};
use kition_kit::kdm::ObjectId;
use serde_json::Value;

const PEOPLE: &str = r#"<w15:people xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml"><w15:person w15:author="Ann"><w15:presenceInfo w15:providerId="None" w15:userId="Ann"/></w15:person></w15:people>"#;

fn document() -> Document {
    let mut d = Document::new();
    d.body = vec![para("Commented")];
    let text = d.add_part(PartKind::Comment, vec![para("Check this")]);
    d.comments.insert(
        1,
        Comment {
            author: "Ann".into(),
            date: "2026-03-01T09:00:00Z".into(),
            resolved: true,
            part: text,
            para_id: "1A2B3C4D".into(),
            durable_id: "5E6F7081".into(),
            date_utc: "2026-03-01T01:00:00Z".into(),
            ..Default::default()
        },
    );
    let reply = d.add_part(PartKind::Comment, vec![para("Done")]);
    d.comments.insert(2, Comment { author: "Ben".into(), parent: Some(1), part: reply, para_id: "0000BBB2".into(), ..Default::default() });
    d.passthrough.insert("word/people.xml".into(), Arc::new(PEOPLE.as_bytes().to_vec()));
    d
}

#[test]
fn comment_ids_and_people_replicate_and_save() {
    let doc = document();
    let blobs = SharedBlobs::default();
    let (kdm_state, ids) = new_kdm_state(&doc, &blobs);
    let (read, _) = read_document(&kdm_state, &blobs).unwrap_or_else(|error| panic!("read: {error}"));
    assert_same("kept", &doc, &read);
    assert_eq!(read.comments, doc.comments);
    assert_eq!(read.passthrough.get("word/people.xml"), doc.passthrough.get("word/people.xml"));

    // The comments are one thread beside the content (rule M23): the comment that opened it and
    // its reply, each with its file identity in its `props`.
    let thread = &ids.threads[&1];
    assert_eq!(kdm_state.object_type(thread).ok().as_deref(), Some("CommentThread"));
    assert_eq!(kdm_state.list(thread, "comments").ok(), Some(vec![ids.comments[&1].clone(), ids.comments[&2].clone()]));
    assert_eq!(kdm_state.get(thread, "resolved").ok(), Some(Value::Bool(true)));
    let first = &ids.comments[&1];
    // A file's comment has no principal (D2): the author is empty, the name the file's.
    assert_eq!(kdm_state.get(first, "author").ok(), Some(Value::from("")));
    assert_eq!(kdm_state.get(first, "name").ok(), Some(Value::from("Ann")));
    assert_eq!(kdm_state.get(first, "created").ok(), Some(Value::from("2026-03-01T01:00:00Z")), "the file's UTC date");
    assert_eq!(kdm_state.text(first, "body").ok().as_deref(), Some("Check this"));
    let props: Value = kdm_state.get(first, "props").unwrap_or_else(|error| panic!("props: {error}"));
    assert_eq!(props.get("durableId").and_then(Value::as_str), Some("5E6F7081"));
    assert_eq!(props.get("paragraphId").and_then(Value::as_str), Some("1A2B3C4D"));
    assert_eq!(props.get("date").and_then(Value::as_str), Some("2026-03-01T09:00:00Z"));

    // The objects of a comment with a durable id take the ids it gives (`ObjectId::derived` of
    // the type and the durable id: 22 characters, like any id the KDM mints), so another KDM state
    // made from the same file names them the same; the reply has no durable id and a fresh id.
    assert_eq!(thread.as_str(), "33YZ5EP4SOmn18LgUN7pvu");
    assert_eq!(*thread, ObjectId::derived("CommentThread", "5E6F7081"));
    assert_eq!(first.as_str(), "2NEVaSjVxMwHvtWjr1iFaS");
    assert_eq!(*first, ObjectId::derived("Comment", "5E6F7081"));
    let reply = &ids.comments[&2];
    assert!(reply.as_str().len() == 22 && ObjectId::is_minted_form(reply.as_str()), "{reply}");
    assert!(![thread, first].contains(&reply), "{reply}");
    let (_, again_ids) = new_kdm_state(&doc, &blobs);
    assert_eq!((&again_ids.threads[&1], &again_ids.comments[&1]), (thread, first));
    // A durable id in another case is the same durable id.
    let mut lower = document();
    lower.comments.get_mut(&1).unwrap_or_else(|| panic!("comment")).durable_id = "5e6f7081".into();
    let (_, lower_ids) = new_kdm_state(&lower, &blobs);
    assert_eq!(&lower_ids.threads[&1], thread);

    // Saved from the KDM state's view, the comment parts carry the same ids.
    let bytes = encode("Comments.docx", &read).unwrap_or_else(|error| panic!("encode: {error}"));
    let again = decode("Comments.docx", &bytes).unwrap_or_else(|error| panic!("decode: {error}"));
    assert_eq!(again.comments[&1].durable_id, "5E6F7081");
    assert_eq!(again.comments[&1].date_utc, "2026-03-01T01:00:00Z");
    assert_eq!(again.comments[&2].parent, Some(1));
    assert_eq!(again.comments[&2].para_id, "0000BBB2");
    assert!(!again.comments[&2].durable_id.is_empty(), "the reply gets a durable id");
    assert_eq!(again.passthrough.get("word/people.xml").map(|b| b.as_slice()), Some(PEOPLE.as_bytes()));
}

#[test]
fn comment_ids_survive_edits_on_two_kdm_states() {
    let blobs = SharedBlobs::default();
    let mut a = first(&document(), &blobs);
    let mut b = peer(&a, 2, &blobs);
    // One person resolves the reply, the other edits the first comment's text.
    edit(&mut a, &blobs, |d| d.comments.get_mut(&2).unwrap_or_else(|| panic!("reply")).resolved = true);
    sync(&mut a, &mut b);
    edit(&mut b, &blobs, |d| {
        let part = d.comments[&1].part;
        d.parts.get_mut(&part).unwrap_or_else(|| panic!("part")).blocks = vec![para("Checked")];
    });
    sync(&mut a, &mut b);
    for s in [&a, &b] {
        let d = &s.model().document;
        assert!(d.comments[&2].resolved);
        assert_eq!((d.comments[&1].para_id.as_str(), d.comments[&1].durable_id.as_str()), ("1A2B3C4D", "5E6F7081"));
    }
}

/// A comment written in Kition keeps its UTC time when its local time reads the same (a writer
/// in UTC), and that it was written here, so a save still writes `w16cex:dateUtc` and lists its
/// author among the people.
#[test]
fn a_comment_made_here_keeps_its_utc_time_and_its_origin() {
    let mut d = Document::new();
    d.body = vec![para("Commented")];
    let text = d.add_part(PartKind::Comment, vec![para("New")]);
    d.comments.insert(
        1,
        Comment {
            author: "Cy".into(),
            date: "2026-05-04T10:30:00Z".into(),
            date_utc: "2026-05-04T10:30:00Z".into(),
            part: text,
            in_people: true,
            ..Default::default()
        },
    );
    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&d, &blobs);
    let (read, _) = read_document(&kdm_state, &blobs).unwrap_or_else(|error| panic!("read: {error}"));
    assert_eq!(read.comments, d.comments);
    let bytes = encode("Comments.docx", &read).unwrap_or_else(|error| panic!("encode: {error}"));
    let again = decode("Comments.docx", &bytes).unwrap_or_else(|error| panic!("decode: {error}"));
    assert_eq!(again.comments[&1].date_utc, "2026-05-04T10:30:00Z");
    let people = again.passthrough.get("word/people.xml").map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    assert!(people.contains(r#"w15:author="Cy""#), "{people}");
}

/// Who a comment mentions and what a thread suggests are the `Comment`'s own `mentions` and
/// `suggest` (optional fields a kit may add, rule M23): they replicate, survive an edit on
/// another KDM state, and are saved with the comment (a mention by its name only).
#[test]
fn mentions_and_suggestions_replicate_and_save() {
    let mut d = document();
    let part = d.comments[&1].part;
    d.parts.get_mut(&part).unwrap_or_else(|| panic!("part")).blocks = vec![para("Check this, @Bo")];
    let first_comment = d.comments.get_mut(&1).unwrap_or_else(|| panic!("comment"));
    first_comment.mentions = vec![kition_doc_doc::Mention { person: "user:bo".into(), name: "Bo".into(), start: 12, length: 3 }];
    first_comment.suggest = Some(kition_doc_doc::Suggestion { text: "Commented!".into(), quote: "Commented".into(), outcome: String::new() });
    let blobs = SharedBlobs::default();
    let (kdm_state, _) = new_kdm_state(&d, &blobs);
    let (read, _) = read_document(&kdm_state, &blobs).unwrap_or_else(|error| panic!("read: {error}"));
    assert_eq!(read.comments, d.comments);

    let mut a = first(&d, &blobs);
    let mut b = peer(&a, 2, &blobs);
    edit(&mut b, &blobs, |d| {
        let c = d.comments.get_mut(&1).unwrap_or_else(|| panic!("comment"));
        c.resolved = true;
        if let Some(suggest) = c.suggest.as_mut() {
            suggest.outcome = "rejected".into();
        }
    });
    sync(&mut a, &mut b);
    let c = &a.model().document.comments[&1];
    assert_eq!(c.mentions, d.comments[&1].mentions);
    assert_eq!(c.suggest.as_ref().map(|s| s.outcome.as_str()), Some("rejected"));

    let bytes = encode("Comments.docx", &a.model().document).unwrap_or_else(|error| panic!("encode: {error}"));
    let again = decode("Comments.docx", &bytes).unwrap_or_else(|error| panic!("decode: {error}"));
    // The file holds the mention by its name only (CM-C13): its name stands for the person.
    let by_name: Vec<_> = d.comments[&1].mentions.iter().map(|m| kition_doc_doc::Mention { person: m.name.clone(), ..m.clone() }).collect();
    assert_eq!(again.comments[&1].mentions, by_name);
    assert_eq!(again.comments[&1].suggest.as_ref().map(|s| (s.text.as_str(), s.outcome.as_str())), Some(("Commented!", "rejected")));
}

/// A file read again may number its comments anew: each is the one of its durable id. Another comment
/// under the number of one that is gone is another object.
#[test]
fn a_file_read_again_keeps_each_comment_by_its_durable_id() {
    let blobs = SharedBlobs::default();
    let mut d = document();
    d.comments.get_mut(&2).unwrap_or_else(|| panic!("reply")).durable_id = "0000AAA2".into();
    let mut s = first(&d, &blobs);
    let ids = s.model().ids().clone();
    edit(&mut s, &blobs, |d| {
        let (thread, mut reply) = (d.comments[&1].clone(), d.comments[&2].clone());
        reply.parent = Some(2);
        d.comments = std::collections::BTreeMap::from([(2, thread), (3, reply)]).into();
    });
    let now = s.model().ids().clone();
    assert_eq!((&now.threads[&2], &now.comments[&2], &now.comments[&3]), (&ids.threads[&1], &ids.comments[&1], &ids.comments[&2]));

    edit(&mut s, &blobs, |d| d.comments.get_mut(&3).unwrap_or_else(|| panic!("reply")).durable_id = "0000CCC3".into());
    let last = s.model().ids().clone();
    assert_eq!(last.comments[&2], ids.comments[&1]);
    assert_ne!(last.comments[&3], ids.comments[&2], "another comment of the same number");
}
