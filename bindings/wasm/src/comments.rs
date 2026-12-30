//! The seven comment commands as an agent has them in every kit (KitCommon CM-C2a), over the
//! engine's own: what each takes and answers is the shared implementation's list
//! (`kition_kit::comments::commands`), a thread's place is always the call's `anchor`, one id names
//! what a command acts on, and who writes a comment and when is never an agent's to say. The
//! editor's person keeps what the ribbon and the panel need of them: the selection as a new
//! thread's place, Delete and Resolve on the comment the caret is in, and Delete All.

use std::sync::OnceLock;

use kition_doc_engine::Session;
use kition_doc_engine::cmd::review;
use kition_kit::KitCommand;
use kition_kit::comments::{Anchors, COMMANDS, COMMENT, THREAD};
use kition_kit::kdm::Tx;
use kition_kit::kdm::comment::CommentAnchor;
use kition_kit::session::{KitError, Result as KitResult};
use serde_json::{Value, json};

/// The anchor an agent writes, as the refusals and the catalogue say it.
const ANCHOR: &str = "{ ids: [paragraph id], range?: { start, end }, quote?: string }";

/// Where a thread may be in a document, for the comment commands' catalogue. The engine finds the
/// place in the text itself (`cmd::anchors::given`).
struct DocAnchors;

impl Anchors for DocAnchors {
    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "additionalProperties": true,
            "x-khp-type": "kdm.CommentAnchor",
            "description": "The text the thread is on: whole paragraphs by their `ids`, or characters of them with `range`; or the anchor comment.anchor or comment.list answers, given back whole.",
            "properties": {
                "ids": { "type": "array", "items": { "type": "string" }, "description": "The paragraphs the text is in, in order, by their ids (para:<id>, as doc_inspect lists them). Without `range` the thread is on all of their text." },
                "field": { "type": "string", "description": "Always \"text\"." },
                "range": { "type": "object", "additionalProperties": false, "description": "The characters [start, end) the thread is on, counted from the start of the first paragraph, both within the paragraphs `ids` names; a paragraph's end counts one.", "properties": { "start": { "type": "integer", "required": true }, "end": { "type": "integer", "required": true } } },
                "quote": { "type": "string", "description": "The words the thread is on, as comment.anchor and comment.list give them: they find the place again when text before it changed." },
                "page": { "type": "string", "description": "The page it is on, as comment.list gives it; not read." },
                "label": { "type": "string", "description": "The place's name while the comment is written; not kept." }
            }
        })
    }

    fn notation(&self) -> String {
        ANCHOR.into()
    }

    fn check(&self, _tx: &Tx<'_>, value: &Value) -> KitResult<CommentAnchor> {
        Err(KitError::new(format!("invalid-params: the document's engine reads the anchor {value}")))
    }
}

/// The seven commands as every kit declares them, with what only a text document has: the change a
/// thread may suggest.
fn shared() -> &'static [KitCommand] {
    static SHARED: OnceLock<Vec<KitCommand>> = OnceLock::new();
    SHARED.get_or_init(|| {
        let mut commands = kition_kit::comments::commands(&DocAnchors);
        for command in &mut commands {
            match command.id.as_str() {
                "comment.list" => {
                    command.description = command.description.replace("oldest first", "in the document's order, those whose text is gone last");
                    command.description.push_str(
                        " A thread whose text was deleted is `orphaned`; its `anchor` is the `quote` it was on. A first comment's `suggest` ({text, quote, outcome?}) is the change it suggests.",
                    );
                    if let Some(comment) = command
                        .output_schema
                        .as_mut()
                        .and_then(|output| output.pointer_mut("/properties/threads/items/properties/comments/items/properties"))
                        .and_then(Value::as_object_mut)
                    {
                        comment.insert(
                            "suggest".into(),
                            json!({ "type": "object", "additionalProperties": true, "description": "A thread's first comment only: what its text is to become, `{text, quote, outcome?}` (`accepted` or `rejected` once decided); left out when it suggests nothing" }),
                        );
                    }
                }
                "comment.add" => {
                    command.params = Some(format!(
                        "{{ anchor: {ANCHOR}, body: string, suggest?: {{ text: string }}, name?: string, author?: string, created?: string, mentions?: CommentMentions }}"
                    ));
                    if let Some(schema) = command.schema.as_mut().and_then(Value::as_object_mut) {
                        schema.insert(
                            "suggest".into(),
                            json!({ "type": "object", "additionalProperties": false, "properties": { "text": { "type": "string", "required": true } }, "description": "A suggested change: the thread's anchored text becomes `text` (\"\" deletes it) when an editor accepts it (comment.accept)." }),
                        );
                    }
                }
                _ => {}
            }
        }
        commands
    })
}

/// Declares the comment commands of `commands` for an agent (`agent`; and for every caller of a kit a
/// host serves), else for the page's person, who names a comment the same way and may leave the
/// place to the selection.
pub(crate) fn declare(commands: &mut [KitCommand], agent: bool) {
    for command in commands.iter_mut().filter(|command| COMMANDS.contains(&command.id.as_str())) {
        if agent {
            let Some(form) = shared().iter().find(|form| form.id == command.id) else { continue };
            command.description.clone_from(&form.description);
            command.params.clone_from(&form.params);
            command.schema.clone_from(&form.schema);
            command.output_schema.clone_from(&form.output_schema);
            continue;
        }
        // The engine keeps a comment as one of a thread (`comment` beside `id`); its callers name it
        // by its own id ([`to_engine`]).
        if matches!(command.id.as_str(), "comment.edit" | "comment.delete")
            && let Some(schema) = command.schema.as_mut().and_then(Value::as_object_mut)
        {
            schema.remove("comment");
            command.params = Some(
                if command.id == "comment.edit" {
                    "{ id: string, body: string, mentions?: CommentMentions }"
                } else {
                    "{ id?: string, all?: boolean }"
                }
                .into(),
            );
        }
    }
}

/// Refuses who writes and when in a comment command: a person's to give, and nobody else's (CM-C5).
/// Whatever the value, `null` and the caller's own name too: who writes is who calls.
pub(crate) fn refuse_writer(command: &str, params: &Value) -> Result<(), String> {
    if !COMMANDS.contains(&command) || command == "comment.list" {
        return Ok(());
    }
    match ["author", "name", "created"].into_iter().find(|key| params.get(*key).is_some()) {
        Some(key) => Err(format!("invalid-params: {command}: `{key}` is not yours to give, whatever its value: leave it out")),
        None => Ok(()),
    }
}

/// Refuses in an agent's call of `command` what is not its one form (CM-C2a), each naming what to
/// write: who writes and when, a thread or a comment named another way than by `id`, and a thread
/// without its `anchor`. Whatever else the command does not take is refused by its schema.
pub(crate) fn check(command: &str, params: &Value) -> Result<(), String> {
    if !COMMANDS.contains(&command) || command == "comment.list" {
        return Ok(());
    }
    refuse_writer(command, params)?;
    let refuse = |what: String| Err(format!("invalid-params: {command}: {what}"));
    let (thread, comment) = match command {
        "comment.add" => (false, false),
        "comment.edit" => (false, true),
        "comment.delete" => (true, true),
        _ => (true, false),
    };
    let form = match (thread, comment) {
        (true, true) => "a comment's id (`comment:…`), or a thread's (`thread:…`) to delete it whole",
        (false, true) => "the comment's own id (`comment:…`)",
        _ => "the thread's id (`thread:…`)",
    };
    if let Some(key) = ["comment", "all"].into_iter().find(|key| params.get(*key).is_some()) {
        return refuse(format!("it has no `{key}`: `id` names what it is for, {form}, as comment.list gives it"));
    }
    if thread || comment {
        let id = params.get("id").unwrap_or(&Value::Null);
        let of = |prefix: &str| id.as_str().is_some_and(|id| id.len() > prefix.len() && id.starts_with(prefix));
        if !((thread && of(THREAD)) || (comment && of(COMMENT))) {
            let given = if id.is_null() { "missing".to_owned() } else { id.to_string() };
            return refuse(format!("`id` is {given}: write {form}, as comment.list gives it"));
        }
    }
    if matches!(command, "comment.add" | "comment.move") {
        let anchor = params.get("anchor").unwrap_or(&Value::Null);
        // `{}` and `{"ids": null}` name no place either.
        let empty = anchor.is_null() || anchor.as_object().is_some_and(|members| members.values().all(Value::is_null));
        if empty {
            return refuse(format!(
                "this call has not named where it acts: `anchor` is the place of the thread, {ANCHOR}, or the anchor comment.anchor or comment.list answers, whole. The selection and the step's `on` are not used"
            ));
        }
        // An anchor given back is whole, its range with the paragraphs' ids. A quote without the range is
        // one written by hand, and which occurrence of it was meant is not said.
        let ranged = anchor.get("range").and_then(|range| range.get("start")).is_some_and(Value::is_u64);
        let quoted = anchor.get("quote").and_then(Value::as_str).is_some_and(|quote| !quote.is_empty());
        let ids = anchor.get("ids").and_then(Value::as_array).filter(|_| quoted && !ranged);
        if let Some(id) = ids.into_iter().flatten().find(|id| id.as_str().is_some_and(|id| id.starts_with("para:"))) {
            return refuse(format!(
                "`anchor` holds {id} and a `quote`, and no `range`: which of its words are meant is not said. Give the anchor whole, as comment.list answers it, or comment.anchor after a select.range step or with the paragraph in `on`; or `ids` with `range`; or `ids` alone for whole paragraphs"
            ));
        }
    }
    Ok(())
}

/// `params` as the engine reads them: a comment named by its own id is there one of its thread
/// (`{id: thread, comment}`).
pub(crate) fn to_engine(session: &Session, command: &str, mut params: Value) -> Result<Value, String> {
    let own = params.get("id").and_then(Value::as_str).is_some_and(|id| id.starts_with(COMMENT));
    if !own || !matches!(command, "comment.edit" | "comment.delete") {
        return Ok(params);
    }
    let comment = review::comment_param(session, &params, "id").map_err(|error| error.to_string())?;
    let thread = review::thread_tool_id(session, review::thread_root(session, comment));
    if let Some(members) = params.as_object_mut() {
        let id = members.insert("id".into(), json!(thread)).unwrap_or(Value::Null);
        members.insert("comment".into(), id);
    }
    Ok(params)
}

/// What the engine answered for the comment command `command`, in the one form an agent reads:
/// `{threads}`, the new thread's or comment's `{id}`, or `{}`.
pub(crate) fn answer(command: &str, answer: Value) -> Value {
    let id = |key: &str| json!({ "id": answer.get(key).cloned().unwrap_or(Value::Null) });
    match command {
        "comment.list" => json!({ "threads": answer }),
        "comment.add" => id("id"),
        "comment.reply" => id("comment"),
        "comment.edit" | "comment.resolve" | "comment.move" | "comment.delete" => json!({}),
        _ => answer,
    }
}
