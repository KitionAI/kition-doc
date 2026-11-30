//! What the paste options button stands on: after the person's paste, `inspect().pasted` says
//! where the pasted content ends on the canvas (the caret after it; the button sits at its foot,
//! to the right), how it was pasted, and its two ends. A choice on the button selects the pasted
//! content (its ends, `select.range`, a pure command) and pastes it again the other way, a paste
//! of its own: the first undo gives back the first paste, the second takes it out. The editor draws the button
//! (`web/src/PasteOptions.tsx`); the binding only gives the place.
//!
//! The button is there while nothing happened after the paste: the next key that types or moves
//! the caret, a click elsewhere, any change of the document (an agent's too) puts it away for good.
//! An agent's paste has none, and neither has a paste while changes are tracked (its insertion is
//! not one stretch of the document), into a block of table cells, or of a picture alone.

use kition_doc_engine::Selection;
use kition_doc_engine::doc::Pos;
use kition_kit::KitDocument;
use serde_json::{Value, json};

use crate::DocDocument;

/// A paste the person just made.
#[derive(Clone, Debug)]
pub(crate) struct Pasted {
    /// Where the pasted content starts.
    from: Pos,
    /// The selection the paste left (the caret after the pasted content).
    after: Selection,
    /// The document's revision after it.
    revision: u64,
    /// How it was pasted: `keep` (as it came), `merge` (Merge Formatting) or `text` (text only).
    mode: &'static str,
}

/// How `command` with `params` pastes, if it is a paste the button can paste again another way.
fn mode_of(command: &str, params: &Value) -> Option<&'static str> {
    match command {
        "edit.paste" => Some("keep"),
        "edit.pasteText" => Some("text"),
        "edit.pasteMerge" => Some("merge"),
        // Without `as` Paste Special only asks for its dialog, and pastes nothing.
        "edit.pasteSpecial" => match params.get("as").and_then(Value::as_str)?.to_ascii_lowercase().as_str() {
            "formatted" | "keep" | "kition-doc" | "html" | "rtf" => Some("keep"),
            "text" | "unformatted" | "plain" => Some("text"),
            _ => None,
        },
        _ => None,
    }
}

/// Before a paste runs: where its content will start, and how it pastes.
pub(crate) struct PasteStart {
    from: Pos,
    revision: u64,
    mode: &'static str,
}

impl DocDocument {
    /// Before `command` runs as `scope` (the session's own when `None`): what a paste of the
    /// person's needs to be remembered after it (see the module docs for the pastes that have no
    /// button).
    pub(crate) fn paste_start(&self, command: &str, params: &Value, scope: Option<kition_kit::kdm::UndoScope>) -> Option<PasteStart> {
        let mode = mode_of(command, params)?;
        if crate::files::served() {
            return None;
        }
        let session = self.session.borrow();
        if scope.unwrap_or_else(|| session.undo_scope()) != kition_kit::kdm::UndoScope::Person
            || session.doc.settings.track_changes
            || kition_doc_engine::cmd::cells::block(&session).is_some()
        {
            return None;
        }
        Some(PasteStart { from: session.sel.ordered().0, revision: session.rev(), mode })
    }

    /// After a command ran (`start`: its `paste_start`): a paste that put content in is remembered
    /// for the button. Any other command leaves the last paste as it is (`pasted` checks it).
    pub(crate) fn note_paste(&self, start: Option<PasteStart>) {
        let Some(PasteStart { from, revision, mode }) = start else { return };
        let session = self.session.borrow();
        let after = session.sel.clone();
        let content = session.rev() != revision && after.is_collapsed() && after.focus.story == from.story && from < after.focus;
        // A picture alone (a screenshot) is selected after its paste: no button.
        *self.pasted.borrow_mut() = content.then(|| Pasted { from, after, revision: session.rev(), mode });
    }

    /// The person's last paste, while nothing happened after it.
    fn last_paste(&self) -> Option<Pasted> {
        let session = self.session.borrow();
        let mut pasted = self.pasted.borrow_mut();
        let valid = pasted.as_ref().is_some_and(|paste| paste.revision == session.rev() && paste.after == session.sel);
        if !valid {
            *pasted = None;
        }
        pasted.clone()
    }

    /// The paste options button's choice: the person's last paste pasted again
    /// with `command` (`edit.paste`, `edit.pasteMerge`, `edit.pasteText`, or `edit.pasteSpecial`
    /// with a format) and `params`, in its place: what it pasted is taken out and the new paste put
    /// in, one undo step. Answers the paste's result; an error when there is no paste to take back
    /// or `command` is no paste (then nothing changed).
    pub fn repaste(&mut self, command: &str, params: Value) -> Result<Value, String> {
        let Some(paste) = self.last_paste() else { return Err("invalid_params: there is no paste to paste again".into()) };
        if mode_of(command, &params).is_none() {
            return Err(format!("invalid_params: `{command}` is not a paste"));
        }
        let ends = json!({ "anchor": kition_doc_engine::cmd::pos_json(&paste.from), "focus": kition_doc_engine::cmd::pos_json(&paste.after.focus) });
        self.session().run("select.range", &ends).map_err(|error| error.to_string())?;
        self.session().run("text.delete", &json!({})).map_err(|error| error.to_string())?;
        self.session().join_next_undo();
        match self.execute(command, params) {
            Ok(answer) => Ok(answer),
            Err(error) => {
                // The paste failed: what it was to replace comes back.
                self.session().run("edit.undo", &json!({})).map_err(|undo| undo.to_string())?;
                Err(error)
            }
        }
    }

    /// `inspect().pasted`: the person's last paste while nothing happened after it (the caret still
    /// after the pasted content, the document as the paste left it), else `null` (and the paste is
    /// forgotten). `page`, `x`, `top`, `height`: the caret after it on the canvas (points); `mode`:
    /// how it was pasted; `from`, `to`: its ends, for `select.range`.
    pub(crate) fn pasted_info(&self, layout: &kition_doc_engine::layout::DocLayout, areas: &[crate::PageArea]) -> Value {
        let Some(paste) = self.last_paste() else { return Value::Null };
        let session = self.session.borrow();
        let Some(caret) = layout.caret_on(&paste.after.focus, session.page_hint) else { return Value::Null };
        let Some(area) = areas.get(caret.page) else { return Value::Null };
        json!({
            "page": caret.page,
            "x": area.x + f64::from(caret.x),
            "top": area.y + f64::from(caret.top),
            "height": f64::from(caret.height),
            "mode": paste.mode,
            "from": kition_doc_engine::cmd::pos_json(&paste.from),
            "to": kition_doc_engine::cmd::pos_json(&paste.after.focus),
        })
    }
}
