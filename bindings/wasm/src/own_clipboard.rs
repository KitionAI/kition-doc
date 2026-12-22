//! The clipboard of an agent's call. What the session holds copied (the clipboard, the Clipboard
//! pane's items, the copied formatting) is the person's: every command of an agent (its call
//! through the editor or the headless kit, and every call a served kit takes,
//! [`crate::files::serve_hosted`]) runs with it put aside, on a clipboard of the call's own
//! ([`DocDocument::on_clipboard_of`]), and finds it put back exactly as it was, also when the
//! command fails.
//!
//! A call's clipboard starts empty and holds only what a step of the call copied or cut. It
//! belongs to the agent's editor state, which names it (`agentCopied`): an editor puts the
//! person's state back between an agent's steps and the agent's before the next one, a step rolled
//! back puts back an earlier one, and the next call's state names none.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kition_doc_engine::{CmdError, Copied, Session};
use serde_json::Value;

use crate::{DocDocument, acts, agent, files};

/// How many copies are kept for the states that may still name them; the oldest go first. A state
/// lasts one call, so more than a call's own steps are not asked for.
const KEPT: usize = 16;

/// The last copies agents' steps made, each under the number a state names it by.
#[derive(Clone, Default)]
pub(crate) struct OwnClipboard {
    at: Option<u64>,
    kept: Vec<(u64, Arc<Copied>)>,
}

impl OwnClipboard {
    /// The copy the state now in place names.
    pub(crate) fn at(&self) -> Option<u64> {
        self.at
    }

    pub(crate) fn set_at(&mut self, at: Option<u64>) {
        self.at = at;
    }

    /// What the call under way copied: nothing without a copy of its own.
    fn copied(&self) -> Copied {
        self.kept.iter().find(|(n, _)| Some(*n) == self.at).map(|(_, copied)| (**copied).clone()).unwrap_or_default()
    }

    /// The last copy any agent's step made.
    pub(crate) fn last(&self) -> Copied {
        self.kept.last().map(|(_, copied)| (**copied).clone()).unwrap_or_default()
    }

    /// Keeps `copied` as what the call copied, under a number no other document's state names.
    fn keep(&mut self, copied: Copied) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        self.kept.push((n, Arc::new(copied)));
        let old = self.kept.len().saturating_sub(KEPT);
        self.kept.drain(..old);
        self.at = Some(n);
    }
}

/// Whether two clipboards hold the same copy (a copy makes a new one).
fn same(a: &Copied, b: &Copied) -> bool {
    let clipboard = match (&a.clipboard, &b.clipboard) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (a, b) => a.is_none() && b.is_none(),
    };
    clipboard && a.painter == b.painter
}

impl DocDocument {
    /// Runs `run` (a command) on the session: an agent's with the person's clipboard put aside and
    /// the call's own in its place, and the person's put back after it.
    pub(crate) fn on_clipboard_of(&mut self, agent: bool, run: impl FnOnce(&mut Session) -> Result<Value, CmdError>) -> Result<Value, CmdError> {
        if !(agent || files::served()) {
            return run(self.session.get_mut());
        }
        let own = self.own_clipboard.copied();
        let session = self.session.get_mut();
        let person = session.swap_copied(own.clone());
        let answer = run(session);
        // Its Clipboard pane is no agent's: only the clipboard itself goes on to the next step.
        let left = Copied { history: Default::default(), ..session.swap_copied(person) };
        if answer.is_ok() && !same(&left, &own) {
            self.own_clipboard.keep(left);
        }
        answer
    }

    /// Refuses an agent's paste of a clipboard its call put nothing on ([`acts::reads_clipboard`]),
    /// saying what to do instead. `edit.repeat` is checked as the command it repeats: an agent
    /// repeats only a command it is offered, and no content a person pasted. People in the editor
    /// are not refused.
    pub(crate) fn clipboard_gate(&self, command: &str, params: &Value, agent: bool) -> Result<(), String> {
        if !(agent || files::served()) {
            return Ok(());
        }
        let session = self.session.borrow();
        let repeated = session.last_command.as_ref().filter(|_| command == "edit.repeat");
        let (runs, given) = repeated.map_or((command, params), |(last, given)| (last.as_str(), given));
        if repeated.is_some() {
            if agent {
                agent::refuse_unoffered(runs).map_err(|why| format!("`edit.repeat` would repeat `{runs}`: {why}"))?;
            }
            let content = ["text", "html", "rtf"].iter().any(|name| given.get(*name).is_some_and(|value| !value.is_null()));
            if content && !(session.last_command_by_agent || files::served()) && runs.starts_with("edit.paste") {
                return Err(format!(
                    "invalid_params: `edit.repeat` would repeat a person's `{runs}` of their own clipboard: give the content (edit.pasteSpecial {{\"as\": \"html\", \"html\"}}, or text.insert {{\"text\"}})"
                ));
            }
        }
        let own = self.own_clipboard.copied();
        let empty = if runs == "edit.pasteFormat" { own.painter.is_none() } else { own.clipboard.is_none() };
        if empty && acts::reads_clipboard(runs, given) {
            return Err(format!(
                "invalid_params: `{command}` pastes the clipboard, and this call has copied nothing (the person's clipboard is not an agent's): put an edit.copy step before it in the same call, or give the content (edit.pasteSpecial {{\"as\": \"html\", \"html\"}}, or text.insert {{\"text\"}})"
            ));
        }
        Ok(())
    }
}
