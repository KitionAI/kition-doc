//! The editing session: document, selection, undo/redo, layout, view state.

use std::sync::Arc;

use kition_doc_doc::edit::Fragment;
use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Document, Path, Pos, StoryRef};
use kition_doc_layout::{DocLayout, LayoutCache, LayoutOptions, ViewMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CmdError, Registry};
use kdm_model::kition_kit::kdm::UndoScope;

/// A selection: anchor (where it started) and focus (where the caret is).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Selection {
    pub anchor: Pos,
    pub focus: Pos,
}

impl Selection {
    pub fn caret(p: Pos) -> Self {
        Selection { anchor: p.clone(), focus: p }
    }
    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }
    /// (start, end) in document order.
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.focus { (self.anchor.clone(), self.focus.clone()) } else { (self.focus.clone(), self.anchor.clone()) }
    }
}

/// A column (block) selection: the same x range on every line between two corners.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColumnBlock {
    /// The stream selection the block was made with (its corners). The block is current only
    /// while `Session::sel` still equals it, so any ordinary caret move or selection drops it.
    pub sel: Selection,
    /// Page x of the anchor and focus corners (points); the block spans the range between.
    pub anchor_x: f32,
    pub focus_x: f32,
    /// One `(start, end)` per line, in document order, each inside one paragraph.
    pub segments: Vec<(Pos, Pos)>,
}

/// View state that commands can change (ribbon View tab, status bar).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewState {
    pub zoom: f32,
    pub mode: ViewMode,
    pub read_mode: bool,
    pub focus_mode: bool,
    pub marks: bool,
    pub ruler: bool,
    /// View › Show › Gridlines: the drawing grid over the page's text area (on screen only).
    pub gridlines: bool,
    /// Table Layout › View Gridlines: outlines of table cells (on screen only); on by default.
    #[serde(default = "on")]
    pub table_gridlines: bool,
    pub nav_pane: bool,
    pub styles_pane: bool,
    /// Style Inspector pane (Home › Styles).
    #[serde(default)]
    pub style_inspector: bool,
    pub comments_pane: bool,
    /// The Clipboard pane (Home › Clipboard): items collected by Copy and Cut.
    #[serde(default)]
    pub clipboard_pane: bool,
    pub multi_page: bool,
    /// Zoom to fit: "pageWidth", "onePage", "multiplePages", or empty.
    pub fit: String,
    pub web_width: f32,
    pub dark_mode: bool,
    pub show_markup: bool,
    pub track_changes_pane: bool,
    /// Check spelling and grammar as you type.
    pub proofing: bool,
    /// Review › Hide Ink: ink strokes aren't shown on screen (they stay in the document).
    #[serde(default)]
    pub hide_ink: bool,
    /// Draw tab: the tool dragging on the page uses, and each pen's colour and thickness.
    #[serde(default)]
    pub draw: crate::cmd::draw::DrawState,
}

fn on() -> bool {
    true
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            zoom: 1.0,
            mode: ViewMode::Print,
            read_mode: false,
            focus_mode: false,
            marks: false,
            ruler: true,
            gridlines: false,
            table_gridlines: true,
            nav_pane: false,
            styles_pane: false,
            style_inspector: false,
            comments_pane: false,
            clipboard_pane: false,
            multi_page: false,
            fit: String::new(),
            web_width: 800.0,
            dark_mode: false,
            show_markup: true,
            track_changes_pane: false,
            proofing: true,
            hide_ink: false,
            draw: Default::default(),
        }
    }
}

/// Find/replace state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FindState {
    pub query: String,
    pub replace: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Matches from the last search: (start, end).
    #[serde(skip)]
    pub results: Vec<(Pos, Pos)>,
    pub current: usize,
    /// Reading Highlight: mark every match of `query` in the body.
    pub highlight: bool,
    /// Highlighted matches, for the document revision they were found in.
    #[serde(skip)]
    pub highlights: Option<(u64, Vec<(Pos, Pos)>)>,
}

#[derive(Clone)]
pub(crate) struct Undo {
    pub(crate) label: String,
    pub(crate) doc: Document,
    pub(crate) sel: Selection,
    /// How many of the document KDM state's undo steps this step took ([`crate::kdm_bridge`]):
    /// `Some(0)` for a step that changed nothing replicated, `None` for one the KDM state does not
    /// hold (taken before a reset, or put back by [`Session::restore`]), which undoes from this
    /// snapshot instead.
    pub(crate) steps: Option<u32>,
    /// Whose history the step is in (KitModel M12a): the person's, or the agents' working for
    /// them, as the origin of the command that made it.
    pub(crate) scope: UndoScope,
    /// The step's own number ([`Session::undo_step`]), given as it goes onto the undo stack.
    pub(crate) number: u64,
    /// Whether somebody else changed the document since the snapshot was taken (a host, a
    /// collaborator, the other scope): the snapshot would take that back, so only the KDM state may
    /// take this step.
    pub(crate) shared: bool,
    /// Which document the step made another ([`Session::make_over`]), and which that was: undone, the
    /// first is open again, with the lists and the tracked changes what was copied of it names.
    pub(crate) made_over: Option<(u64, u64)>,
}

/// A document as a file holds it, and the password that file opens with.
pub(crate) type Held = (Document, Option<crate::io::Password>);

/// What [`Session::restore`] needs to take commands back exactly: the document, the selection,
/// the undo and redo stacks (also the oldest undo steps the undo limit pushes out meanwhile), the
/// open typing group, a pending [`Session::join_next_undo`] and the dirty flag. See
/// [`Session::edit_snapshot`].
pub struct EditSnapshot {
    doc: Document,
    sel: Selection,
    history_len: usize,
    /// `Session::undo_evicted` when the snapshot was taken.
    evicted: u64,
    /// The oldest undo steps, kept only when the stack is near its limit (the commands that
    /// follow may push them out); at most [`SNAPSHOT_HEAD`].
    head: Vec<Arc<Undo>>,
    redo: Vec<Arc<Undo>>,
    typing_open: bool,
    join_next: bool,
    dirty: bool,
    document_id: u64,
    /// The KDM state bridge's counters then (see [`crate::kdm_bridge::Mark`]).
    kdm: crate::kdm_bridge::Mark,
}

/// Undo steps that the commands run between [`Session::edit_snapshot`] and [`Session::restore`]
/// may push out of a full stack and still come back.
const SNAPSHOT_HEAD: usize = 4;

/// What the numbers of the KDM state's own steps start after ([`Session::undo_step`]), past those of
/// the engine's: a number told before others came to edit names no step after.
const LIVE_STEPS: u64 = 1 << 40;

impl EditSnapshot {
    /// The document when the snapshot was taken.
    pub fn doc(&self) -> &Document {
        &self.doc
    }
    /// The dirty flag then.
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    /// The number of undo steps then.
    pub fn undo_depth(&self) -> usize {
        self.history_len
    }
}

/// An editing session.
pub struct Session {
    pub doc: Document,
    pub sel: Selection,
    pub view: ViewState,
    /// Formatting picked with a collapsed caret, applied to the next typed text. It belongs to
    /// the story it was picked in: moving the caret to another story drops it.
    pub pending: Option<CharProps>,
    /// Where the caret was in the body when it last went into a header, footer, note or text
    /// box: where Close Header and Footer (and leaving a note) take it back to.
    pub body_return: Option<Pos>,
    pub path: Option<std::path::PathBuf>,
    /// The parts of the file the document was opened from that could not be read and are not in it,
    /// by name (a damaged file; [`crate::io::open_file`]).
    pub unread_parts: Vec<String>,
    /// What was found nested too deep to be kept apart in that file.
    pub flattened: kition_doc_docx::Flattened,
    /// How many entries of the `.kdoc` the document was read from are none this kit knows: they stay in
    /// a `.kdoc`, and no other file has them.
    pub unknown_entries: usize,
    /// The Word file the document was read from or last written to, which a save goes over.
    pub opened: crate::opened::Opened,
    pub dirty: bool,
    pub clipboard: Option<Arc<Fragment>>,
    /// Plain text mirror of the clipboard (for the system clipboard).
    pub clipboard_text: String,
    /// Items collected by Copy and Cut this session, for the Clipboard pane.
    pub clip_history: crate::cmd::edit::ClipHistory,
    pub find: FindState,
    /// Page x the caret tries to keep on Up/Down.
    pub goal_x: Option<f32>,
    /// Page the caret was last on (headers/footers repeat on many pages).
    pub page_hint: usize,
    pub registry: Arc<Registry>,
    /// Author name for tracked changes, the saved file's last author, and comments written without
    /// a `name` (an agent's call; the editor passes the host's identity, KitCommon CM-C5).
    pub author: String,
    /// Principal and display name supplied by the host for comment commands.
    pub host_comment_identity: Option<(String, String)>,
    /// Format painter: copied formatting waiting to be applied (and whether it stays on).
    pub painter: Option<(CharProps, kition_doc_doc::props::ParaProps, bool)>,
    /// Last message for the status bar / agents.
    pub status: String,
    /// Undo and redo steps. Shared so `run` can snapshot both stacks cheaply (a pointer per
    /// step) and put them back exactly when a command fails.
    pub(crate) history: Vec<Arc<Undo>>,
    /// Undo steps dropped so far because of the undo limit.
    undo_evicted: u64,
    pub(crate) redo: Vec<Arc<Undo>>,
    /// Typing is coalesced into one undo step until something else happens.
    typing_open: bool,
    /// The next mutating command joins the previous undo step (later frames of a drag).
    join_next: bool,
    pub(crate) rev: u64,
    /// Which document this is: changes when another takes its place (open, new, mail merge, recover),
    /// never on an edit of what it holds. It is what it was when that is undone.
    document_id: u64,
    /// The last [`Session::document_id`] given: none is given twice, also not after an undo.
    last_document_id: u64,
    cache: LayoutCache,
    layout: Option<(u64, f32, ViewMode, Arc<DocLayout>, bool)>,
    /// The font database's revision `layout` was made with: faces added since lay it out again.
    layout_fonts: u64,
    /// The document's text was gone through for the fonts it needs ([`Session::want_fonts`]).
    fonts_sought: bool,
    /// Picture edits: edited media key → original media key (Reset Picture).
    pub originals: std::collections::HashMap<String, String>,
    /// Last mutating command (Repeat), of those that are not a comment's.
    pub last_command: Option<(String, Value)>,
    /// Whether an agent ran `last_command`.
    pub last_command_by_agent: bool,
    /// The mutating command before the running one: AutoFormat on Enter acts only right after
    /// typing ([`Session::typed_just_before`]).
    previous_command: Option<(String, Value)>,
    pub autocorrect_on: bool,
    pub autocorrect_user: Vec<(String, String)>,
    /// Saved versions: (label, date, document).
    pub versions: Vec<(String, String, Document)>,
    pub autosave: bool,
    /// Mail merge data source and preview.
    pub merge: crate::cmd::mailings::MergeState,
    /// Requests from commands to the UI (open a dialog, scroll…), drained by the front end.
    pub ui_requests: Vec<Value>,
    /// Read Aloud player (Review › Speech).
    pub read_aloud: crate::speech::ReadAloud,
    /// Preferences the front end saves between runs.
    pub prefs: Prefs,
    /// Editing inside an equation: which one and the caret in it.
    pub math: Option<MathEdit>,
    /// Equations are typed in LaTeX rather than the linear format.
    pub math_latex: bool,
    /// Text typed into equations is normal (non-math) text.
    pub math_normal_text: bool,
    /// The password Word documents are saved with (File › Info › Protect Document › Encrypt with
    /// Password, `file.encrypt`); `None` saves them unencrypted. Kept from a password-protected
    /// file that was opened, cleared when the document is replaced.
    pub password: Option<crate::io::Password>,
    /// More pictures and shapes selected along with the one the selection holds (Shift+click),
    /// for Group. Cleared by any edit or selection change other than adding to it.
    pub also_selected: Vec<Pos>,
    /// Column (block) selection, if one was made (see [`Session::column_segments`]).
    pub column: Option<ColumnBlock>,
    /// Column selection mode (Ctrl+Shift+F8): caret movement extends the block.
    pub column_mode: bool,
    /// The stretches of whole paragraphs the next command acts on ([`Session::act_on_each`]).
    pub(crate) stretches: Vec<(Pos, Pos)>,
    /// The next command's selection is what its step names ([`Session::act_on_named`]).
    pub(crate) named: bool,
    /// The paragraphs that step names whole, in document order ([`Session::act_on_paragraphs`]).
    pub(crate) named_paragraphs: Vec<Pos>,
    /// The document as last saved (or as opened, when its file has a save stamp), with the save
    /// stamp it was written with: a save with nothing new since writes that stamp again, so its
    /// bytes are the same ([`Session::save_stamped`]).
    pub(crate) saved: Option<Document>,
    /// The document as the last save wrote it, in any format, until the host says whether that reached
    /// the file ([`Session::file_saved`], [`Session::save_dropped`]). It says neither when the document
    /// changed while the file was written, which may then hold this or what it held before.
    pub(crate) written: Option<Held>,
    /// The same of a save given before the file was read again ([`Session::read_from`]).
    pub(crate) written_before: Option<Held>,
    /// An earlier save than those was never answered: the file may hold that one.
    superseded: bool,
    /// What the document's file holds: the document it was read as or last written from. `None` for
    /// one that has no file.
    pub(crate) on_file: Option<Held>,
    /// The undo limit (default 500).
    pub(crate) undo_limit: usize,
    /// How many undo steps were ever pushed (only grows): the KDM state bridge finds the steps a
    /// command pushed by it, since at the limit a push leaves the stack's length unchanged.
    pub(crate) pushed: u64,
    /// The number given to the last undo step ([`Undo::number`]); only grows, over failed commands too.
    pub(crate) numbered: u64,
    /// How deep [`Session::run`] is nested: 0 between top-level calls.
    pub(crate) depth: u32,
    /// Whether the running top-level command pushed an undo step: a nested command then pushes
    /// none, so one top-level command is one undo step (and one KDM state transaction).
    pub(crate) run_pushed: bool,
    /// The comments `comment.add` or `comment.reply` made in the running top-level command (the
    /// thread's first comment, the comment made): [`Session::run`] answers them by their objects'
    /// ids once the KDM state holds them.
    pub(crate) comment_made: Option<(u32, u32)>,
    /// The document's KDM state and what it last saw ([`crate::kdm_bridge`]).
    pub(crate) link: crate::kdm_bridge::Link,
    /// Who the commands act for on the KDM state; `None`: the local person.
    pub(crate) origin: Option<kdm_model::kition_kit::kdm::Origin>,
    /// Only comments may be written (a commenter of a shared document, Kit UI protocol
    /// `document.comments`): [`Session::set_comment_only`].
    pub(crate) comment_only: bool,
    /// Not even comments may be written (a viewer: the comment role `view`, KitCommon CM-C12):
    /// [`Session::set_comment_view`].
    pub(crate) comment_view: bool,
    /// The display name of the person the editor serves (`document.comments.name`,
    /// [`Session::set_comment_name`]): a comment whose author is only a name is theirs when it is
    /// this name (KitCommon CM-C12, `kition_kit::comments::is_own`).
    pub(crate) comment_name: Option<String>,
    /// Every file belongs to the host ([`Session::for_host`]: a kit's document; KHP A29): the
    /// engine reads only what the host lends and reaches nothing else by path ([`crate::disk`]).
    host_files: Option<crate::disk::HostFiles>,
    /// What anyone but a person may not run (an agent, a `model.batch` script or extension, a
    /// host's own change), checked before every command however it arrives: directly, as a
    /// batch's step or as a repeat (`edit.repeat`). The
    /// kit's own list: commands that name files or start programs.
    pub agent_gate: Option<fn(&str) -> Result<(), String>>,
    /// Every paragraph and table row keeps a unique `w14:paraId`, its tool id
    /// ([`Document::ensure_para_ids`]), every comment its durable id and every
    /// drawing object, picture and equation its number ([`Document::ensure_tool_ids`]):
    /// checked after every top-level command.
    /// A kit's session turns it on; the engine's own tests leave
    /// documents as they read them.
    pub stable_ids: bool,
    /// Stamp every top-level command that changes the document with the save stamp (modified
    /// time, last modified by, revision) as it runs: a session served for a host's
    /// agents, whose receipts must say what the saved file holds, the stamp included. A save
    /// then writes the document as it is ([`Session::saved_as_is`]).
    pub stamp_edits: bool,
}

/// The equation being edited.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MathEdit {
    /// The equation object (its U+FFFC).
    pub at: Pos,
    /// The caret inside it.
    pub pos: kition_office_core::math::edit::MathPos,
    /// What was typed in it since the caret went in: that, and no more, is built up.
    #[serde(default, skip_serializing_if = "crate::cmd::equation_typing::Typed::is_empty")]
    pub typed: crate::cmd::equation_typing::Typed,
}

/// Editing preferences that persist between runs (the front end saves and restores them).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// Word Count includes text boxes, footnotes and endnotes (off by default).
    pub count_notes: bool,
    /// Track Changes Options: what markup shows and how revisions are drawn (per user).
    pub markup: kition_doc_layout::display::MarkupOptions,
}

/// What Copy, Cut and Copy Formatting put aside: the clipboard, the items the Clipboard pane
/// collected, and the copied formatting. One value, so it is exchanged whole
/// ([`Session::swap_copied`]).
#[derive(Clone, Debug, Default)]
pub struct Copied {
    pub clipboard: Option<Arc<Fragment>>,
    pub text: String,
    pub history: crate::cmd::edit::ClipHistory,
    pub painter: Option<(CharProps, kition_doc_doc::props::ParaProps, bool)>,
}

/// Maximum undo depth.
const MAX_UNDO: usize = 500;

impl Session {
    /// Puts `copied` in the place of what the session holds copied, and answers what it held: a
    /// kit runs an agent's command between two of these, on a clipboard of the agent's own.
    pub fn swap_copied(&mut self, copied: Copied) -> Copied {
        Copied {
            clipboard: std::mem::replace(&mut self.clipboard, copied.clipboard),
            text: std::mem::replace(&mut self.clipboard_text, copied.text),
            history: std::mem::replace(&mut self.clip_history, copied.history),
            painter: std::mem::replace(&mut self.painter, copied.painter),
        }
    }

    /// An isolated command-planning session; no history or transient input is shared mutably.
    pub fn fork_for_premises(&self) -> Result<Self, CmdError> {
        let mut fork = Self::new(self.doc.clone());
        fork.sel = self.sel.clone();
        fork.view = self.view.clone();
        fork.pending = self.pending.clone();
        fork.body_return = self.body_return.clone();
        fork.path = self.path.clone();
        fork.dirty = self.dirty;
        fork.document_id = self.document_id;
        fork.last_document_id = self.last_document_id;
        fork.clipboard = self.clipboard.clone();
        fork.clipboard_text = self.clipboard_text.clone();
        fork.clip_history = self.clip_history.clone();
        fork.find = self.find.clone();
        fork.goal_x = self.goal_x;
        fork.page_hint = self.page_hint;
        fork.registry = self.registry.clone();
        fork.author = self.author.clone();
        fork.host_comment_identity.clone_from(&self.host_comment_identity);
        fork.painter = self.painter.clone();
        fork.history = self
            .history
            .iter()
            .map(|step| {
                let mut step = (**step).clone();
                step.steps = None;
                step.shared = false;
                Arc::new(step)
            })
            .collect();
        fork.redo = self
            .redo
            .iter()
            .map(|step| {
                let mut step = (**step).clone();
                step.steps = None;
                step.shared = false;
                Arc::new(step)
            })
            .collect();
        fork.originals = self.originals.clone();
        fork.last_command = self.last_command.clone();
        fork.last_command_by_agent = self.last_command_by_agent;
        fork.previous_command = self.previous_command.clone();
        fork.autocorrect_on = self.autocorrect_on;
        fork.autocorrect_user = self.autocorrect_user.clone();
        fork.versions = self.versions.clone();
        fork.merge = self.merge.clone();
        fork.prefs = self.prefs.clone();
        fork.math = self.math.clone();
        fork.math_latex = self.math_latex;
        fork.math_normal_text = self.math_normal_text;
        fork.password = self.password.clone();
        fork.also_selected = self.also_selected.clone();
        fork.column = self.column.clone();
        fork.column_mode = self.column_mode;
        fork.saved = self.saved.clone();
        fork.written = self.written.clone();
        fork.written_before = self.written_before.clone();
        fork.superseded = self.superseded;
        fork.on_file = self.on_file.clone();
        fork.opened = self.opened.clone();
        fork.host_files = self.host_files;
        fork.agent_gate = self.agent_gate;
        fork.stable_ids = self.stable_ids;
        fork.stamp_edits = self.stamp_edits;
        fork.comment_only = self.comment_only;
        fork.comment_view = self.comment_view;
        fork.comment_name = self.comment_name.clone();
        fork.link.kdm = self.link.kdm.as_ref().map(kdm_model::DocSession::fork).transpose().map_err(|error| CmdError::Failed(error.to_string()))?;
        Ok(fork)
    }

    pub fn new(doc: Document) -> Self {
        let start = doc.start_of(StoryRef::Body);
        let mut session = Session {
            link: crate::kdm_bridge::Link::new(&doc),
            undo_limit: MAX_UNDO,
            pushed: 0,
            numbered: 0,
            depth: 0,
            run_pushed: false,
            comment_made: None,
            origin: None,
            comment_only: false,
            comment_view: false,
            comment_name: None,
            host_files: None,
            agent_gate: None,
            stable_ids: false,
            stamp_edits: false,
            doc,
            sel: Selection::caret(start),
            view: ViewState::default(),
            pending: None,
            body_return: None,
            path: None,
            dirty: false,
            clipboard: None,
            clipboard_text: String::new(),
            clip_history: Default::default(),
            find: FindState::default(),
            goal_x: None,
            page_hint: 0,
            registry: Arc::new(crate::cmd::registry()),
            author: String::new(),
            host_comment_identity: None,
            painter: None,
            status: String::new(),
            history: Vec::new(),
            undo_evicted: 0,
            redo: Vec::new(),
            typing_open: false,
            join_next: false,
            rev: 1,
            document_id: 1,
            last_document_id: 1,
            cache: LayoutCache::new(),
            layout: None,
            layout_fonts: 0,
            fonts_sought: false,
            originals: Default::default(),
            last_command: None,
            last_command_by_agent: false,
            previous_command: None,
            autocorrect_on: true,
            autocorrect_user: Vec::new(),
            versions: Vec::new(),
            autosave: true,
            merge: Default::default(),
            ui_requests: Vec::new(),
            math: None,
            math_latex: false,
            math_normal_text: false,
            also_selected: Vec::new(),
            prefs: Prefs::default(),
            read_aloud: Default::default(),
            password: None,
            unread_parts: Vec::new(),
            flattened: Default::default(),
            unknown_entries: 0,
            opened: Default::default(),
            column: None,
            column_mode: false,
            stretches: Vec::new(),
            named: false,
            named_paragraphs: Vec::new(),
            saved: None,
            written: None,
            written_before: None,
            superseded: false,
            on_file: None,
        };
        session.saved = session.stamped_baseline();
        session
    }

    /// A session whose files all belong to the host (a kit's document, served headless or in the
    /// page; KHP A29, A45): it reads a file a command names only through `files`, by its path in
    /// the workspace, reaches nothing else by path and starts no program ([`crate::disk`]).
    pub fn for_host(doc: Document, files: crate::disk::HostFiles) -> Self {
        let mut session = Session::new(doc);
        session.host_files = Some(files);
        session
    }

    /// A new session on a copy of this one's document, which reaches files as this one does: for
    /// running a command to see what it would do.
    pub fn beside(&self) -> Self {
        Session { host_files: self.host_files, ..Session::new(self.doc.clone()) }
    }

    /// Whether the host owns every file ([`Session::for_host`]).
    pub fn host_files_only(&self) -> bool {
        self.host_files.is_some()
    }

    /// The line pieces of the current column selection, if there is one (the selection hasn't
    /// moved since the block was made).
    pub fn column_segments(&self) -> Option<&[(Pos, Pos)]> {
        self.column.as_ref().filter(|c| c.sel == self.sel).map(|c| c.segments.as_slice())
    }

    /// Document revision (bumped by every change).
    pub fn rev(&self) -> u64 {
        self.rev
    }
    /// Which document is open (see `document_id`): lets a caller tell an edit from a replacement.
    pub fn document_id(&self) -> u64 {
        self.document_id
    }
    pub fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
        self.dirty = true;
    }

    /// Reading Highlight ranges for the current document (searched again after edits); empty when it's off.
    pub fn find_highlights(&mut self) -> &[(Pos, Pos)] {
        if !self.find.highlight {
            return &[];
        }
        if self.find.highlights.as_ref().is_none_or(|(r, _)| *r != self.rev) {
            let found = crate::cmd::edit::search(self, StoryRef::Body).unwrap_or_default();
            self.find.highlights = Some((self.rev, found));
        }
        self.find.highlights.as_ref().map(|(_, v)| v.as_slice()).unwrap_or(&[])
    }

    /// The current layout (recomputed when the document or view changed).
    pub fn layout(&mut self) -> Arc<DocLayout> {
        let ww = self.view.web_width;
        let fonts = kition_doc_fonts::FontDb::global().revision();
        if let Some((r, w, m, l, pf)) = &self.layout
            && *r == self.rev
            && self.layout_fonts == fonts
            && (*w == ww || self.view.mode == ViewMode::Print)
            && *m == self.view.mode
            && *pf == self.view.proofing
        {
            return l.clone();
        }
        let opts = self.layout_options();
        let l = Arc::new(kition_doc_layout::layout(&self.doc, &mut self.cache, &opts));
        self.layout = Some((self.rev, ww, self.view.mode, l.clone(), self.view.proofing));
        // Faces the layout loaded itself (an installed fallback) count as known.
        self.layout_fonts = kition_doc_fonts::FontDb::global().revision();
        l
    }
    /// Has the document's text ask for the font files it needs that are not here. The first time that
    /// takes no layout, which would be done again with them; what is left to ask for then, the layout
    /// asks for.
    pub fn want_fonts(&mut self) {
        if !std::mem::replace(&mut self.fonts_sought, true) && self.layout.is_none() {
            kition_doc_layout::want_fonts(&self.doc, &self.layout_options());
            if kition_doc_fonts::FontDb::global().wants_more() {
                return;
            }
        }
        self.layout();
    }
    /// Whether the view leaves tracked deletions out of the page (No Markup).
    pub(crate) fn hides_deletions(&self) -> bool {
        !self.view.show_markup || self.prefs.markup.hides_deletions()
    }
    /// What the view lays the document out with.
    fn layout_options(&self) -> LayoutOptions {
        LayoutOptions {
            view: self.view.mode,
            web_width: self.view.web_width,
            show_hidden: self.view.marks,
            hide_deleted: self.hides_deletions(),
            proofing: self.view.proofing,
        }
    }
    /// `doc` laid out as the view lays out the session's document, with its cache of paragraphs:
    /// for a document the editor shows in its place for a moment (what an input method composes,
    /// typed in at the caret). The session's own document, layout and revision stay as they are.
    pub fn layout_of(&mut self, doc: &Document) -> Arc<DocLayout> {
        let opts = self.layout_options();
        Arc::new(kition_doc_layout::layout(doc, &mut self.cache, &opts))
    }
    /// A layout for output (PDF, images, print): no proofing marks, print view.
    pub fn export_layout(&self) -> Arc<DocLayout> {
        Self::output_layout(&self.doc)
    }

    fn output_layout(doc: &Document) -> Arc<DocLayout> {
        let opts = LayoutOptions { view: ViewMode::Print, web_width: 0.0, show_hidden: false, hide_deleted: false, proofing: false };
        Arc::new(kition_doc_fonts::to_come::for_output(|| kition_doc_layout::layout(doc, &mut LayoutCache::new(), &opts)))
    }

    /// The document as it prints ([`crate::print::printed`]: page references updated) and its
    /// print layout.
    pub fn export_document(&self) -> (std::borrow::Cow<'_, kition_doc_doc::Document>, Arc<DocLayout>) {
        match crate::print::printed(&self.doc, false) {
            Some(doc) => {
                let layout = Self::output_layout(&doc);
                (std::borrow::Cow::Owned(doc), layout)
            }
            None => (std::borrow::Cow::Borrowed(&self.doc), self.export_layout()),
        }
    }

    /// Invalidate the cached layout (fonts changed etc.).
    pub fn relayout(&mut self) {
        self.layout = None;
        self.cache.clear();
    }

    /// Snapshot for undo before a change.
    /// Inside a command that already pushed its step (a nested command), nothing: one top-level
    /// command is one undo step.
    /// Only a person's typing joins the step before it: each insertion of an agent is a step of its
    /// own. A host's change is none ([`Session::keeps_steps`]).
    pub fn checkpoint(&mut self, label: &str) {
        let typing = label == "Typing" && self.by_person();
        if typing && self.typing_open {
            return;
        }
        if self.depth > 1 && self.run_pushed {
            return;
        }
        self.typing_open = typing;
        if !self.keeps_steps() {
            return;
        }
        let scope = self.undo_scope();
        self.push_step(Undo {
            label: label.to_string(),
            doc: self.doc.clone(),
            sel: self.sel.clone(),
            steps: Some(0),
            scope,
            number: 0,
            shared: false,
            made_over: None,
        });
        // A new step clears its own history's redo, never the other scope's.
        self.redo.retain(|u| u.scope != scope);
    }
    /// Whether what the running command changes is an undo step: a person's and an agent's is one of
    /// theirs. A host's (origin `system`) and what an import brings are nobody's (KitModel M12a): they
    /// stay when the person or the agent undoes a step of their own, before them or after.
    fn keeps_steps(&self) -> bool {
        UndoScope::of(self.origin().kind).is_some()
    }
    pub(crate) fn push_step(&mut self, u: Undo) {
        let u = self.with_number(u);
        // What the other scope has to redo was taken back before this step.
        for other in self.redo.iter_mut().filter(|other| other.scope != u.scope && !other.shared) {
            Arc::make_mut(other).shared = true;
        }
        self.history.push(Arc::new(u));
        self.pushed = self.pushed.saturating_add(1);
        if self.depth > 0 {
            self.run_pushed = true;
        }
        while self.history.len() > self.undo_limit.max(1) {
            self.history.remove(0);
            self.undo_evicted += 1;
        }
    }
    /// `u` as a step on the undo stack, with a number no step had before.
    fn with_number(&mut self, mut u: Undo) -> Undo {
        self.numbered = self.numbered.saturating_add(1);
        u.number = self.numbered;
        u
    }
    /// Sets the undo limit (at least 1), dropping the oldest steps past it.
    pub fn set_undo_limit(&mut self, limit: usize) {
        self.undo_limit = limit.max(1);
        while self.history.len() > self.undo_limit {
            self.history.remove(0);
            self.undo_evicted += 1;
        }
        self.trim_kdm();
    }
    /// Record `doc`/`sel` as their own undo step after the fact and close the typing group, so
    /// Undo right after an automatic change (AutoFormat, AutoCorrect) reverts only that change.
    pub fn push_undo(&mut self, label: &str, doc: Document, sel: Selection) {
        self.typing_open = false;
        if !self.keeps_steps() {
            return;
        }
        let scope = self.undo_scope();
        self.push_step(Undo { label: label.to_string(), doc, sel, steps: Some(0), scope, number: 0, shared: false, made_over: None });
    }
    /// Make the next mutating command part of the previous undo step instead of a new one, so a
    /// drag that runs a command every frame is a single Undo. Call it on every frame of the drag
    /// except the first; it is consumed by the next `run`.
    pub fn join_next_undo(&mut self) {
        self.join_next = true;
    }
    /// Stamp the document's save metadata (modified time, last modified by, revision; created
    /// when it has none) as a save does, when the document changed since it was
    /// last saved or opened: a save with nothing new keeps the stamp it has, so it writes the
    /// same bytes. `file.save` calls it, and so does any front end that writes the bytes itself
    /// (the web build's download).
    pub fn stamp_save(&mut self) {
        let stamped = self.stamp_of(&self.doc);
        if stamped.properties != self.doc.properties {
            // A change the KDM state bridge must see (the dirty flag is the caller's).
            self.rev = self.rev.wrapping_add(1);
            self.doc.properties = stamped.properties;
        }
        self.saved = Some(self.doc.clone());
        self.gave(self.doc.clone());
    }
    /// The last save ([`Session::stamp_save`], [`Session::save_stamped`], [`Session::saved_as_is`],
    /// [`Session::wrote_state`]) reached the document's file. Nothing is unsaved but what changed since,
    /// and with no save on its way nothing is.
    pub fn file_saved(&mut self) {
        let given = self.written.take().or_else(|| self.written_before.take());
        self.on_file = Some(given.unwrap_or_else(|| self.held(self.doc.clone())));
        self.superseded = false;
        self.opened.saved();
        self.dirty = !self.is_its_file();
    }
    /// The bytes the last save gave did not reach the document's file, which holds what it held before
    /// them. A document undone to that while they were written has nothing to save.
    pub fn save_dropped(&mut self) {
        if self.written.take().is_none() {
            self.written_before = None;
        }
        self.clean_when_on_file();
    }
    /// A save gives the bytes of `doc`.
    fn gave(&mut self, doc: Document) {
        let given = self.held(doc);
        let earlier = self.written.replace(given).or_else(|| self.written_before.take());
        if earlier.is_some_and(|earlier| !self.is_on_file(&earlier)) {
            self.superseded = true;
        }
    }
    /// `doc` as a file written now holds it.
    fn held(&self, doc: Document) -> Held {
        (doc, self.password.clone())
    }
    /// `doc`, the document as a save writes it ([`Session::save_stamped`]), as the file `name` names:
    /// a Word package over the one it was read from, so that what nobody changed is as it was there,
    /// and with the document's password.
    pub fn file_bytes(&self, name: &str, doc: &Document) -> Result<Vec<u8>, String> {
        let bytes = self.opened.write(doc, name)?.map_or_else(|| crate::io::save_bytes(name, doc), Ok)?;
        self.with_password(name, bytes)
    }
    /// The document as a copy for the host to write beside its file, as [`Session::file_bytes`] but
    /// without the document's password ([`Session::with_password`]). No save goes over it.
    pub fn copy_bytes(&self, name: &str) -> Result<Vec<u8>, String> {
        self.copy_of(name, &self.doc)
    }
    fn copy_of(&self, name: &str, doc: &Document) -> Result<Vec<u8>, String> {
        self.opened.copy(doc, name)?.map_or_else(|| crate::io::save_bytes(name, doc), Ok)
    }
    /// The document as a copy that opens with its password alone, with the stamp a save gives it, or as
    /// it is where its commands stamped it (`as_is`). What is known of the document's own file stays: a
    /// save of that which nobody answered is on its way still, and what is to save is.
    pub fn copy_to_keep(&self, name: &str, as_is: bool) -> Result<Vec<u8>, String> {
        let bytes = if as_is { self.copy_of(name, &self.doc) } else { self.copy_of(name, &self.stamp_of(&self.doc)) }?;
        self.with_password(name, bytes)
    }
    /// `bytes`, the document as the file `name` names, which opens with the document's password alone.
    pub fn with_password(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        crate::io::with_password(name, bytes, self.password.as_ref().map(crate::io::Password::as_str))
    }
    /// A save wrote the document as its KDM state holds it (a `.kdoc`, which has no save stamp).
    pub fn wrote_state(&mut self) {
        self.gave(self.doc.clone());
    }
    /// After an undo or a redo: a document that is what its file holds, but for the save stamp, has
    /// nothing to save.
    fn clean_when_on_file(&mut self) {
        if self.dirty && self.is_its_file() {
            self.dirty = false;
        }
    }
    /// Whether the document is what its file holds. Not while the file may hold what a save gave that
    /// nobody answered.
    fn is_its_file(&self) -> bool {
        let known = |given: &Option<Held>| given.as_ref().is_none_or(|given| self.is_on_file(given));
        !self.superseded && known(&self.written) && known(&self.written_before) && self.is_on_file(&self.held(self.doc.clone()))
    }
    /// Whether the document's file holds this, but for the save stamp.
    fn is_on_file(&self, (doc, password): &Held) -> bool {
        self.on_file.as_ref().is_some_and(|(held, its)| {
            let mut doc = doc.clone();
            copy_stamp(&held.properties, &mut doc.properties);
            password == its && doc == *held
        })
    }
    /// The document as a save writes it, stamped like [`Session::stamp_save`], leaving the
    /// document (and its KDM state) as it is: for a front end that keeps the document's KDM state
    /// beside the file (Kition's embedded editor), where saving is not an edit of the shared
    /// document. [`Session::open_with_kdm_state`] compares a file to its KDM state without the stamp.
    /// The session remembers what it wrote, so saving again with nothing new writes the same.
    pub fn save_stamped(&mut self) -> Document {
        let doc = self.stamp_of(&self.doc);
        self.saved = Some(doc.clone());
        self.gave(doc.clone());
        doc
    }
    /// A save of the document as it is ([`Session::stamp_edits`]: its commands stamped it): what
    /// the next command's stamp compares with.
    pub fn saved_as_is(&mut self) -> Document {
        self.saved = Some(self.doc.clone());
        self.gave(self.doc.clone());
        self.doc.clone()
    }
    /// `doc` with the stamp of the last save when nothing but the stamp differs from what that
    /// save wrote, or with the file's when it is what the file holds (a change that was undone);
    /// else with a new stamp (on the last save's: its created time and revision).
    fn stamp_of(&self, doc: &Document) -> Document {
        let mut doc = doc.clone();
        let file = self.opened.reads();
        for known in file.iter().chain(&self.saved) {
            copy_stamp(&known.properties, &mut doc.properties);
            if doc == *known {
                return doc;
            }
        }
        stamp_core(&mut doc.properties, &self.author);
        doc
    }
    /// The document was read from `file`: saved with nothing new, it is that file, also one that
    /// says nothing of when it was saved. Undone back to this, it has nothing to save.
    pub fn read_from(&mut self, file: crate::opened::Opened) {
        self.on_file = Some(self.held(self.doc.clone()));
        // The answer to a save on its way is about the bytes it gave: until it comes, they may be written
        // over the file that was read.
        self.written_before = self.written.take().or_else(|| self.written_before.take());
        self.opened = file;
        if self.opened.reads().is_some() {
            self.saved = Some(self.doc.clone());
        }
        self.dirty |= !self.is_its_file();
    }
    /// Close an open typing group (caret moved, other command).
    pub fn close_typing(&mut self) {
        self.typing_open = false;
    }
    /// The undo scope of who runs the next command ([`Session::origin`]): `edit.undo` and
    /// `edit.redo` work in it unless their `scope` parameter names another (engine rule E14a).
    pub fn undo_scope(&self) -> UndoScope {
        UndoScope::of(self.origin().kind).unwrap_or(UndoScope::Person)
    }
    pub fn can_undo(&self) -> bool {
        self.can_undo_in(self.undo_scope())
    }
    pub fn can_redo(&self) -> bool {
        self.can_redo_in(self.undo_scope())
    }
    pub fn can_undo_in(&self, scope: UndoScope) -> bool {
        if let Some(kdm) = self.live_history() {
            return kdm.can_undo_in(scope);
        }
        self.can_step(false, scope)
    }
    pub fn can_redo_in(&self, scope: UndoScope) -> bool {
        if let Some(kdm) = self.live_history() {
            return kdm.can_redo_in(scope);
        }
        self.can_step(true, scope)
    }
    /// Whether `scope` has a step to take: one that somebody else's change came after, only while the
    /// KDM state holds it.
    fn can_step(&self, redo: bool, scope: UndoScope) -> bool {
        let from = if redo { &self.redo } else { &self.history };
        let Some((i, u)) = from.iter().enumerate().rev().find(|(_, u)| u.scope == scope) else { return false };
        (i + 1 == from.len() && !u.shared) || self.holds(u.steps, !redo, scope)
    }
    pub fn undo_label(&self) -> Option<&str> {
        let scope = self.undo_scope();
        self.history.iter().rev().find(|u| u.scope == scope).map(|u| u.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        let scope = self.undo_scope();
        self.redo.iter().rev().find(|u| u.scope == scope).map(|u| u.label.as_str())
    }
    /// The number of undo steps in [`Session::undo_scope`].
    pub fn undo_depth(&self) -> usize {
        let scope = self.undo_scope();
        self.history.iter().filter(|u| u.scope == scope).count()
    }
    pub fn undo_labels(&self) -> Vec<String> {
        let scope = self.undo_scope();
        self.history.iter().rev().filter(|u| u.scope == scope).map(|u| u.label.clone()).collect()
    }
    /// Undoes the last step of [`Session::undo_scope`]. On a document with a KDM state, the KDM state
    /// steps back the transactions the step took and the document becomes its result, which keeps
    /// every collaborator's edit since, and the other scope's ([`crate::kdm_bridge`]).
    pub fn undo(&mut self) -> bool {
        self.undo_in(self.undo_scope())
    }
    pub fn redo(&mut self) -> bool {
        self.redo_in(self.undo_scope())
    }
    pub fn undo_in(&mut self, scope: UndoScope) -> bool {
        let done = self.step(false, scope);
        self.clean_when_on_file();
        done
    }
    pub fn redo_in(&mut self, scope: UndoScope) -> bool {
        let done = self.step(true, scope);
        self.clean_when_on_file();
        done
    }
    /// The number of the person's last undo step, 0 for none, for [`Session::take_back_step`]. Every
    /// step has one of its own, higher than those before it, and a redo makes a step too; nothing else
    /// moves it: not an agent's step, a host's change or a collaborator's.
    pub fn undo_step(&self) -> u64 {
        if let Some(kdm) = self.live_history() {
            // While others edit the steps are the KDM state's, which counts its own.
            return match kdm.kdm_state().undo_step(UndoScope::Person) {
                0 => 0,
                step => LIVE_STEPS.saturating_add(step),
            };
        }
        self.history.iter().rev().find(|u| u.scope == UndoScope::Person).map_or(0, |u| u.number)
    }
    /// Takes back the person's last step when its number is `step`, as an undo does (what others changed
    /// since stays), and forgets it: it is not left to redo. For a value a dialog or a drag shows, whose
    /// next value takes its place. That step alone, also when nothing of it is left to change. Answers
    /// whether it did; nothing changes when the person's last step is another one.
    pub fn take_back_step(&mut self, step: u64) -> bool {
        if step == 0 || self.undo_step() != step {
            return false;
        }
        self.typing_open = false;
        // What changed since the last write belongs to the step on top.
        self.sync_kdm();
        let taken = if self.live_history().is_some() { self.take_back_kdm(1, None) } else { self.take_back_held() };
        if taken {
            self.clean_when_on_file();
        }
        taken
    }
    /// [`Session::take_back_step`] for the person's last step on the undo stack.
    fn take_back_held(&mut self) -> bool {
        let scope = UndoScope::Person;
        let Some((i, u)) = self.history.iter().cloned().enumerate().rev().find(|(_, u)| u.scope == scope) else { return false };
        if let Some(steps) = u.steps
            && self.holds(u.steps, true, scope)
        {
            if !self.take_back_kdm(steps, Some(&*u)) {
                return false;
            }
            self.take_from_under(true, i);
            self.goes_between(u.made_over, true);
            self.trim_kdm();
            return true;
        }
        // The KDM state does not hold the step: an undo, and nothing left of it to redo.
        if !self.step(false, scope) {
            return false;
        }
        self.redo.pop();
        self.trim_kdm();
        true
    }
    fn step(&mut self, redo: bool, scope: UndoScope) -> bool {
        self.typing_open = false;
        // What changed since the last write belongs to the step on top.
        self.sync_kdm();
        if self.live_history().is_some() {
            return self.step_live(!redo, scope);
        }
        let from = if redo { &self.redo } else { &self.history };
        let Some(i) = from.iter().rposition(|u| u.scope == scope) else { return false };
        if i + 1 < from.len() {
            // The other scope has steps after this one: only the KDM state can take this one back
            // and keep theirs.
            return self.step_under(redo, i, scope);
        }
        if from.get(i).is_some_and(|u| u.shared && !self.holds(u.steps, !redo, scope)) {
            // Only its snapshot is left of it, and somebody else changed the document since.
            self.drop_steps(!redo, scope);
            return false;
        }
        let from = if redo { &mut self.redo } else { &mut self.history };
        let Some(u) = from.pop().map(Arc::unwrap_or_clone) else { return false };
        let reference = u.doc.clone();
        let before = u.shared.then(|| (self.doc.clone(), self.sel.clone()));
        let cur = Undo {
            label: u.label.clone(),
            doc: std::mem::replace(&mut self.doc, u.doc),
            sel: std::mem::replace(&mut self.sel, u.sel),
            steps: u.steps,
            scope,
            number: 0,
            shared: false,
            made_over: u.made_over,
        };
        if redo {
            let cur = self.with_number(cur);
            self.history.push(Arc::new(cur))
        } else {
            self.redo.push(Arc::new(cur))
        }
        let stepped = self.step_kdm(u.steps, !redo, scope, &reference);
        if let Some((doc, sel)) = before.filter(|_| !stepped) {
            // The KDM state refused it, and its snapshot would take somebody else's change with it.
            if redo {
                self.history.pop()
            } else {
                self.redo.pop()
            };
            self.doc = doc;
            self.sel = sel;
            self.touch();
            self.clamp_selection();
            return false;
        }
        self.goes_between(u.made_over, !redo);
        self.touch();
        self.clamp_selection();
        if self.depth == 0 {
            self.sync_kdm();
        }
        true
    }
    /// [`Session::step`] for a step under the other scope's later ones: the KDM state undoes (or
    /// redoes) its transactions and the document becomes the KDM state's view. A step the KDM state
    /// does not hold can't be taken back without the later steps, so there is nothing to do.
    fn step_under(&mut self, redo: bool, i: usize, scope: UndoScope) -> bool {
        let from = if redo { &self.redo } else { &self.history };
        let Some(steps) = from.get(i).and_then(|u| u.steps) else { return false };
        let before = self.doc.clone();
        let Some((taken, past)) = self.replay_kdm(steps, !redo, scope) else { return false };
        let u = Arc::unwrap_or_clone(self.take_from_under(!redo, i));
        self.consume_older(!redo, scope, past);
        self.goes_between(u.made_over, !redo);
        let sel = self.sel.clone();
        let cur = Undo { label: u.label, doc: before, sel, steps: Some(taken), scope, number: 0, shared: false, made_over: u.made_over };
        if redo {
            let cur = self.with_number(cur);
            self.history.push(Arc::new(cur))
        } else {
            self.redo.push(Arc::new(cur))
        }
        self.touch();
        self.clamp_selection();
        true
    }
    /// A step that made one document another (`made_over`) was undone, or done again: the other of the
    /// two is open, unless a later step made this one over once more.
    fn goes_between(&mut self, made_over: Option<(u64, u64)>, undo: bool) {
        let Some((first, second)) = made_over else { return };
        let (from, to) = if undo { (second, first) } else { (first, second) };
        if self.document_id == from {
            self.document_id = to;
        }
    }
    /// While others edit, the KDM state's steps do not say which of them made the document another.
    /// Where one did, an undo or a redo that changes the lists or the tracked changes there are
    /// (`before` it) may be of that one: what was copied earlier then brings its own.
    pub(crate) fn may_be_another(&mut self, before: &Document) {
        let made_over = self.history.iter().chain(&self.redo).any(|u| u.made_over.is_some());
        if made_over && (self.doc.numbering != before.numbering || self.doc.revisions != before.revisions) {
            self.is_another();
        }
    }
    fn is_another(&mut self) {
        self.last_document_id = self.last_document_id.saturating_add(1);
        self.document_id = self.last_document_id;
    }
    /// Drop history (after open / new).
    pub fn reset_history(&mut self) {
        self.history.clear();
        self.redo.clear();
        self.typing_open = false;
    }

    /// Takes over what `fresh`, the same document read again from the bytes its file has now, has to
    /// say of that file: what could not be read of it, and what was found nested too deep.
    pub fn says_of_its_file_as(&mut self, fresh: &Self) {
        self.unread_parts.clone_from(&fresh.unread_parts);
        self.flattened = fresh.flattened;
    }

    /// Replace the document (open/new).
    pub fn set_document(&mut self, doc: Document) {
        // The KDM state (if the document has one) gets the new document as one change that is
        // nobody's undo step ([`crate::kdm_bridge`]).
        self.link.replaced = true;
        self.take_content(doc);
        self.password = None;
        self.unread_parts.clear();
        self.flattened = Default::default();
        self.unknown_entries = 0;
        self.opened = Default::default();
        self.reset_history();
        self.dirty = false;
        self.saved = self.stamped_baseline();
        self.written = None;
        self.written_before = None;
        self.superseded = false;
        self.on_file = None;
    }

    /// The running command makes another document of the open one: an envelope of a letter, a blank page.
    /// Where a host owns every file ([`Session::for_host`]) the document keeps its own, with its password
    /// and what is known of it. The command is an edit like any other there: whoever runs it has an undo
    /// step of it, which brings the document back, and there is something to save. Elsewhere it is a new
    /// document without a file, as [`Session::set_document`] makes it.
    pub(crate) fn make_over(&mut self, doc: Document) {
        if self.host_files_only() {
            let was = self.document_id;
            self.take_content(doc);
            let now = self.document_id;
            if self.keeps_steps()
                && let Some(step) = self.history.last_mut()
            {
                let step = Arc::make_mut(step);
                step.made_over = Some((step.made_over.map_or(was, |(first, _)| first), now));
            }
        } else {
            self.set_document(doc);
            self.path = None;
        }
    }

    /// `doc` in the place of what the document holds, the caret at its start.
    fn take_content(&mut self, doc: Document) {
        self.is_another();
        self.doc = doc;
        self.doc.ensure_nonempty();
        // Every shape has an id of its own (KitDrawing DR2): a file's drawing ids, else new ones.
        self.doc.assign_object_ids();
        self.sel = Selection::caret(self.doc.start_of(StoryRef::Body));
        self.pending = None;
        self.body_return = None;
        self.also_selected.clear();
        self.column = None;
        self.column_mode = false;
        self.touch();
        self.relayout();
    }

    /// The document as it is, as the last save when it carries a save stamp (a file saved
    /// before): saving it again with nothing new writes the stamp it has.
    pub(crate) fn stamped_baseline(&self) -> Option<Document> {
        (!self.doc.properties.modified.is_empty()).then(|| self.doc.clone())
    }

    /// A snapshot to put back with [`Session::restore`], for a caller that runs a command and
    /// may want to take it back without a trace (cheap: the document's blocks are shared).
    ///
    /// Covered: `doc`, `sel`, the undo stack (its length, and its oldest steps when it is near
    /// the limit), `redo`, the open typing group, a pending `join_next_undo`, `dirty` and which
    /// document it is. `rev`,
    /// `cache` and `layout` are derived (`restore` bumps `rev`). The other fields are not
    /// covered: a caller that lets the command change them (the view, the find state, the
    /// clipboard, the file path…) saves and puts them back itself.
    ///
    /// `restore` is exact when the commands in between only add undo steps (every mutating
    /// command adds at most one; up to [`SNAPSHOT_HEAD`] may push old steps out of a full
    /// stack). Taking steps off the stack (`edit.undo`) or clearing it (`file.new`,
    /// `file.open`) in between is not covered.
    ///
    /// The destructuring lists every field, so a new field does not build until someone decides
    /// whether a snapshot must cover it.
    pub fn edit_snapshot(&self) -> EditSnapshot {
        let Session {
            doc,
            sel,
            view: _,
            pending: _,
            // Like the caret's pending formatting: where the caret goes back to, not an edit.
            body_return: _,
            path: _,
            // Of the file opened, like its path.
            unread_parts: _,
            flattened: _,
            unknown_entries: _,
            opened: _,
            dirty,
            clipboard: _,
            clipboard_text: _,
            clip_history: _,
            find: _,
            goal_x: _,
            page_hint: _,
            registry: _,
            author: _,
            host_comment_identity: _,
            painter: _,
            status: _,
            history,
            undo_evicted,
            redo,
            typing_open,
            join_next,
            rev: _,
            cache: _,
            layout: _,
            layout_fonts: _,
            fonts_sought: _,
            originals: _,
            last_command: _,
            last_command_by_agent: _,
            previous_command: _,
            autocorrect_on: _,
            autocorrect_user: _,
            versions: _,
            autosave: _,
            merge: _,
            ui_requests: _,
            document_id,
            // No id is given twice.
            last_document_id: _,
            read_aloud: _,
            prefs: _,
            // Equation editing mode, like `view`: not part of the document or its history.
            math: _,
            math_latex: _,
            // Where files come from and who may run what: the session's setup, not an edit.
            host_files: _,
            agent_gate: _,
            stable_ids: _,
            stamp_edits: _,
            math_normal_text: _,
            // The save password, like the file path: not an edit to the document.
            password: _,
            also_selected: _,
            // Column selection, like `sel`'s shape: valid only while `sel` matches it.
            column: _,
            column_mode: _,
            // What the next command acts on besides the selection: used up as it starts.
            stretches: _,
            named: _,
            named_paragraphs: _,
            // What the last save wrote: not an edit (a document taken back to it saves the same).
            saved: _,
            written: _,
            written_before: _,
            superseded: _,
            on_file: _,
            undo_limit,
            // The KDM state bridge: what `restore` must take back of it is in `kdm`.
            pushed: _,
            // No number is given twice.
            numbered: _,
            depth: _,
            run_pushed: _,
            // What the running command made, for its answer only.
            comment_made: _,
            link,
            origin: _,
            // Who may edit: fixed for the session, not an edit.
            comment_only: _,
            comment_view: _,
            comment_name: _,
        } = self;
        let head = if history.len() + SNAPSHOT_HEAD > *undo_limit { history.iter().take(SNAPSHOT_HEAD).cloned().collect() } else { Vec::new() };
        EditSnapshot {
            doc: doc.clone(),
            sel: sel.clone(),
            history_len: history.len(),
            evicted: *undo_evicted,
            head,
            redo: redo.clone(),
            typing_open: *typing_open,
            join_next: *join_next,
            dirty: *dirty,
            document_id: *document_id,
            kdm: link.mark(history.last().map(|u| u.steps)),
        }
    }

    /// Put a snapshot back: the commands run since leave no trace in the document, the
    /// selection or undo/redo (undo steps the limit pushed out meanwhile come back). The layout
    /// is recomputed.
    ///
    /// On a document with a KDM state, the KDM state undoes the transactions the commands took (a
    /// collaborator's edit since stays, and then the document is the KDM state's result).
    pub fn restore(&mut self, snap: EditSnapshot) {
        self.sync_kdm();
        let EditSnapshot { doc, sel, history_len, evicted, head, redo, typing_open, join_next, dirty, document_id, kdm } = snap;
        let gone = usize::try_from(self.undo_evicted.saturating_sub(evicted)).unwrap_or(usize::MAX);
        if gone > 0 {
            let back = gone.min(head.len());
            self.history.splice(0..0, head.into_iter().take(back));
        }
        self.undo_evicted = evicted;
        self.doc = doc;
        self.document_id = document_id;
        self.sel = sel;
        self.also_selected.clear();
        self.history.truncate(history_len);
        self.redo = redo;
        self.typing_open = typing_open;
        self.join_next = join_next;
        self.restore_kdm(&kdm);
        self.touch();
        self.dirty = dirty;
        if self.depth == 0 {
            self.sync_kdm();
        }
    }

    /// Make the selection valid for the current document.
    pub fn clamp_selection(&mut self) {
        self.sel.anchor = self.doc.clamp(&self.sel.anchor);
        self.sel.focus = self.doc.clamp(&self.sel.focus);
        // The equation being edited must still be there, and the caret in it (undo, edits elsewhere, a
        // command that put the caret or a selection somewhere else).
        if self.math.as_ref().is_some_and(|m| self.sel != Selection::caret(m.at.clone())) {
            self.math = None;
        }
        if let Some(m) = &self.math {
            let eq = self.doc.para_at(&m.at).and_then(|p| match p.object_at(m.at.off) {
                Some(kition_doc_doc::InlineObject::Equation { math, .. }) => Some(kition_office_core::math::edit::clamp(&math.nodes, &m.pos)),
                _ => None,
            });
            match eq {
                Some(pos) => {
                    if let Some(m) = self.math.as_mut() {
                        m.pos = pos;
                    }
                }
                None => self.math = None,
            }
        }
    }

    /// Opens the document for commenting only (a commenter of a shared document): every command
    /// that changes the document but the comment commands is refused, typing included; undo and
    /// redo take back one's own comments. Only comment objects change then (what a sync server
    /// lets a commenter push).
    pub fn set_comment_only(&mut self, comment_only: bool) {
        self.comment_only = comment_only;
    }

    /// Opens the document for viewing only, comments too (the comment role `view`, KitCommon
    /// CM-C12): every comment command that writes is refused, as [`Session::set_comment_only`]
    /// refuses the other edits.
    pub fn set_comment_view(&mut self, comment_view: bool) {
        self.comment_view = comment_view;
    }

    /// The display name of the person the editor serves (empty clears it): a comment read from a
    /// file, its author only a name, is theirs when it is this name.
    pub fn set_comment_name(&mut self, name: &str) {
        self.comment_name = (!name.trim().is_empty()).then(|| name.to_owned());
    }

    /// Whether Read Mode (`view.readMode`) keeps the edit `id` from the person: in Read Mode the
    /// person's keys, typing and pointer change nothing but the view, the file, comments, and undo
    /// and redo (`cases/regressions/issue-read-mode-reads-only`).
    /// An agent's call (an origin other than a person) is never kept: Read Mode is the person's view.
    pub fn read_mode_refuses(&self, id: &str) -> bool {
        let person = self.origin.as_ref().is_none_or(|origin| origin.kind == kdm_model::kition_kit::kdm::OriginKind::Person);
        let reads = matches!(crate::cmd::family::family(id), "view" | "file") && !self.blanks(id);
        self.view.read_mode && person && !reads && !is_comment_command(id) && !matches!(id, "edit.undo" | "edit.redo")
    }

    /// Whether `id` empties the document that is open: `file.new` where a host owns every file, and the
    /// file stays the document's ([`Session::make_over`]). What keeps an edit from the document keeps
    /// this one from it, though elsewhere it is no edit ([`CommandSpec::mutates`]) but leaves the
    /// document for a new one.
    pub fn blanks(&self, id: &str) -> bool {
        id == "file.new" && self.host_files_only()
    }

    /// Whether the running command is a person's (their key, or a button of the editor), not an
    /// agent's or an extension's call.
    pub fn by_person(&self) -> bool {
        self.origin.as_ref().is_none_or(|origin| origin.kind == kdm_model::kition_kit::kdm::OriginKind::Person)
    }

    /// Whether only comments may be written ([`Session::set_comment_only`]).
    pub fn comment_only(&self) -> bool {
        self.comment_only
    }

    /// Run a command by id with JSON params (the single entry point for the editor and for
    /// Kition's agent). Mutating commands are undoable; a failed command leaves the document as
    /// it was; a panic inside a command becomes an error. After a top-level command, what it
    /// changed is written to the document's KDM state ([`crate::kdm_bridge`]).
    pub fn run(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        // A hosted session's command, and every command it runs, reaches files only through the
        // host and starts no program.
        let _files = crate::disk::enter(self.host_files);
        if self.depth == 0 {
            self.run_pushed = false;
            self.comment_made = None;
            // A comment command names threads and comments by their KDM objects' ids
            // (`thread:<id>`, `comment:<id>`): every comment is one before it runs. The anchors
            // of a host's own threads name no comment, and without a KDM state count in the
            // body's text ([`crate::cmd::anchors::BODY`]): reading them makes no KDM state.
            if is_comment_command(id) && !matches!(id, "comment.anchor" | "comment.locate") {
                self.hold_comments()?;
            }
        }
        let rev = self.rev;
        self.depth = self.depth.saturating_add(1);
        let result = self.run_command(id, params);
        self.depth = self.depth.saturating_sub(1);
        if self.depth == 0 {
            // Only a command that changed the document can have made a block or comment without
            // its tool id (the document had them all before it).
            if self.stable_ids && self.rev != rev && self.doc.ensure_tool_ids() {
                self.rev = self.rev.wrapping_add(1);
            }
            if self.stamp_edits && self.rev != rev {
                let stamped = self.stamp_of(&self.doc);
                if stamped.properties != self.doc.properties {
                    self.doc.properties = stamped.properties;
                    self.rev = self.rev.wrapping_add(1);
                }
            }
            self.sync_kdm();
            // A comment made now is answered by its object's id, which the KDM state just gave it.
            if let (Ok(answer), Some(made)) = (&result, self.comment_made.take()) {
                return Ok(crate::cmd::review::made_answer(self, answer.clone(), made));
            }
        }
        result
    }

    /// The next command acts on each of `stretches` in turn (from the start of its first paragraph
    /// to the end of its last) instead of on the selection, as one step: paragraphs named apart,
    /// with others between them that stay as they are. For a command that sets formatting; the
    /// commands it runs act on the selection as ever. None: the selection.
    pub fn act_on_each(&mut self, stretches: Vec<(Pos, Pos)>) {
        self.stretches = stretches;
    }

    /// Whether the selection is what the next command's step names (its `on`), so a command that
    /// looks through the text looks there and nowhere else; a selection an earlier step left is where
    /// it starts and no limit.
    pub fn act_on_named(&mut self, named: bool) {
        self.named = named;
        self.named_paragraphs.clear();
    }

    /// The paragraphs the next command's step names whole, of one story and in document order, for a
    /// command that looks through the text: the selection from the first to the last also holds those
    /// between them, and a block of table cells is another selection still.
    pub fn act_on_paragraphs(&mut self, paragraphs: Vec<Pos>) {
        self.named = true;
        self.named_paragraphs = paragraphs;
    }

    fn run_command(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        let stretches = std::mem::take(&mut self.stretches);
        let join = std::mem::take(&mut self.join_next);
        let reg = self.registry.clone();
        let Some(spec) = reg.get(id) else { return Err(CmdError::Unknown(id.to_string())) };
        // What the guards below go by (`cmd::family`): a command's namespace does not say it.
        let family = crate::cmd::family::family(id);
        // Anyone but a person passes the kit's gate before every command, nested ones included
        // (KHP A29, A45): a batch's step or a repeat gets the same check as a direct call.
        if let Some(gate) = self.agent_gate
            && self.origin.as_ref().is_some_and(|origin| origin.kind != kdm_model::kition_kit::kdm::OriginKind::Person)
        {
            gate(id).map_err(CmdError::Disabled)?;
        }
        // The object a command acts on comes from its `ids` when given; the selection otherwise.
        if crate::cmd::objects::TAKES_IDS.contains(&id)
            && let Some(ids) = params.get("ids").filter(|ids| !ids.is_null())
        {
            crate::cmd::objects::select_ids(self, id, ids)?;
        }
        if let Some(why) = (spec.enabled)(self) {
            return Err(CmdError::Disabled(format!("{id}: {why}")));
        }
        // A run that only moves the selection (Tab to the next cell) is no edit: no undo step.
        let moves_only = spec.only_moves(self, params);
        let mutates = spec.mutates && !moves_only;
        let blanks = self.blanks(id);
        let edits = mutates || blanks;
        // Open for commenting only: comments, and taking back one's own (rule M23).
        if edits && self.comment_only && !is_comment_command(id) && !matches!(id, "edit.undo" | "edit.redo") {
            return Err(CmdError::Disabled(format!("{id}: the document is open for commenting only")));
        }
        if mutates && self.comment_view && is_comment_command(id) {
            // In the words of every kit's comment commands (`read-only: …`, KitCommon CM-C12).
            return Err(CmdError::Failed(format!("read-only: {id} changes comments, and this document is open to view only")));
        }
        // Read Mode: what the person does edits nothing (the bar says so).
        if edits && self.depth <= 1 && self.read_mode_refuses(id) {
            return Err(CmdError::Disabled(format!("{id}: Read Mode is on; the document is open for reading")));
        }
        // Restrict Editing.
        let mut forms_guard = None;
        if edits && let Some(mode) = self.doc.settings.protection.clone() {
            let allowed = id == "file.restrictEditing" || (family == "file" && !blanks) || id == "edit.undo" || id == "edit.redo";
            // The comment commands.
            let comment_ok = matches!(id, "comment.add" | "comment.reply" | "comment.edit" | "comment.delete" | "comment.resolve" | "comment.move");
            // Filling in forms: the fields' values, and typing, deleting, pasting and formatting
            // that change nothing but the content of the fields a person may fill in (checked
            // once the command ran, `cmd::forms::outside_fields`).
            let fills = matches!(id, "form.fill" | "form.reset");
            let field_edit = matches!(family, "text" | "format" | "edit") || id.starts_with("edit.paste");
            match mode.as_str() {
                "forms" if allowed || fills || self.depth > 1 => {}
                "forms" if field_edit => forms_guard = Some(crate::cmd::forms::outside_fields(&self.doc)),
                "forms" => return Err(CmdError::Disabled(format!("{id}: the document is restricted to filling in its fields"))),
                "readOnly" if !allowed => return Err(CmdError::Disabled(format!("{id}: the document is protected (read only)"))),
                "comments" if !allowed && !comment_ok => return Err(CmdError::Disabled(format!("{id}: only comments are allowed in this document"))),
                "trackedChanges" if blanks => {
                    return Err(CmdError::Disabled(format!(
                        "{id}: only tracked changes are allowed in this document, and a blank one in its place is none"
                    )));
                }
                "trackedChanges" => self.doc.settings.track_changes = true,
                _ => {}
            }
        }
        // A comment is no command to repeat: whoever repeats it would write what somebody else said.
        if mutates && !matches!(id, "edit.undo" | "edit.redo" | "edit.repeat") && !is_comment_command(id) {
            self.previous_command = self.last_command.replace((id.to_string(), params.clone()));
            self.last_command_by_agent = self.origin.as_ref().is_some_and(|origin| origin.kind == kdm_model::kition_kit::kdm::OriginKind::Agent);
        }
        // Typing, caret movement and selection outside the equation commands leave the equation; what a
        // person pastes while in it goes into it.
        let into_equation = if self.math.is_some() && self.by_person() { crate::cmd::equation::in_equation(id) } else { None };
        if self.math.is_some()
            && into_equation.is_none()
            && (matches!(family, "text" | "caret" | "select") || id.starts_with("edit.paste"))
            && let Some(m) = self.math.take()
        {
            let off = m.at.off + kition_doc_doc::para::OBJ.len_utf8();
            self.sel = Selection::caret(Pos { off, ..m.at });
        }
        // The undo stacks are snapshotted whole, not as a length: commands run nested commands,
        // whose checkpoints, undos and redos (and evictions at the limit) must be put back too.
        let rev = self.rev;
        let before_doc = if mutates {
            Some((
                self.doc.clone(),
                self.sel.clone(),
                self.history.clone(),
                self.redo.clone(),
                self.typing_open,
                self.undo_evicted,
                self.column.clone(),
                (self.pushed, self.run_pushed, self.link.replaced, self.document_id),
            ))
        } else {
            None
        };
        let typing = spec.id == "text.insert" || spec.id == "equation.type";
        if mutates && !typing {
            self.typing_open = false;
        }
        if mutates {
            let label = if typing { "Typing" } else { spec.label };
            if !join || self.history.is_empty() {
                self.checkpoint(label);
            }
        } else if moves_only {
            // Tab to another cell ends the typing there, as moving the caret does.
            self.typing_open = false;
        } else if !spec.id.starts_with("caret.") && !spec.id.starts_with("view.") {
            // Non-mutating commands other than caret movement keep the typing group.
        } else if spec.id.starts_with("caret.") {
            self.typing_open = false;
        }
        let sel_before = self.sel.clone();
        let return_before = self.body_return.clone();
        let place_left = (sel_before.focus.story == StoryRef::Body).then(|| crate::cmd::page::place_left(self));
        let run = into_equation.unwrap_or(spec.run);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if stretches.is_empty() {
                crate::cmd::cells::dispatch(self, id, mutates, run, params)
            } else {
                crate::cmd::on_each(self, id, mutates, run, params, &stretches)
            }
        }));
        let result = match result {
            Ok(r) => r,
            Err(p) => {
                let msg = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
                Err(CmdError::Failed(format!("{id} panicked: {msg}")))
            }
        };
        // Restricted to filling in forms: an edit that reached outside the fields is refused (and
        // undone below).
        let result = match (result, forms_guard) {
            (Ok(_), Some(before)) if crate::cmd::forms::outside_fields(&self.doc) != before => {
                Err(CmdError::Disabled(format!("{id}: the document is restricted to filling in its fields; only their content can change")))
            }
            (result, _) => result,
        };
        // Typed in a comment that is not its caller's: the words are its author's to change.
        let result = match (result, &before_doc) {
            (Ok(answer), Some((before, ..))) => crate::cmd::review::may_have_edited(self, id, before).map(|()| answer),
            (result, _) => result,
        };
        match &result {
            Ok(_) => {
                if mutates {
                    // A removed text box must lose its ranges before comments follow their text.
                    self.doc.prune_text_boxes();
                    // Formatting changed while tracking becomes a formatting revision.
                    if let Some((before, ..)) = &before_doc {
                        crate::cmd::fmt_revisions::record(self, id, before);
                        // Comments follow their text: one whose text went goes too (one undo step). A value that is
                        // empty for a recipient takes no text away: what was said there stays in the letters.
                        let others = ["edit.undo", "edit.redo", "mailMerge.finish"];
                        if self.depth == 1 && !is_comment_command(id) && family != "file" && !others.contains(&id) {
                            let comments = self.doc.comments.len();
                            let decided = crate::cmd::review::decides_a_change(id);
                            crate::cmd::review::follow_comment_ranges(self, before, decided);
                            if self.doc.comments.len() < comments {
                                // A deleted comment may itself have held a text box.
                                self.doc.prune_text_boxes();
                            }
                        }
                    }
                    self.touch();
                    self.doc.ensure_nonempty();
                    // A command that can make or copy shapes leaves each with an id of its own
                    // (KitDrawing DR2); typing and formatting cannot, so they skip the scan.
                    if self.depth == 1
                        && (matches!(family, "insert" | "ink" | "drawing" | "file") || id.starts_with("edit.paste") || id == "text.move")
                    {
                        self.doc.assign_object_ids();
                    }
                    // Connectors follow what any other edit moved, in the same step (`drawing.*`
                    // commands reroute their own; undo and redo put back what was; typing, which
                    // runs per key, is left out of the document scan).
                    if self.depth == 1
                        && (!matches!(family, "drawing" | "text") || id == "text.move")
                        && !matches!(id, "edit.undo" | "edit.redo")
                        && self.doc.any_object(|o| matches!(o, kition_doc_doc::para::InlineObject::Shape { connection: Some(_), .. }))
                    {
                        let _ = crate::cmd::drawing::reroute_connectors(self);
                    }
                }
                self.clamp_selection();
                // Caret formatting stays in its story; a caret leaving the body remembers its place.
                if self.sel.focus.story != sel_before.focus.story {
                    self.pending = None;
                    // A command that chose the place itself (a new note: its reference) keeps it.
                    if place_left.is_some() && self.body_return == return_before {
                        self.body_return = place_left;
                    }
                }
                // Extra selected objects last until something else is edited or selected.
                if !matches!(id, "select.addObject" | "arrange.ungroup") && (mutates || self.sel != sel_before) {
                    self.also_selected.clear();
                }
            }
            Err(e) => {
                if let Some((d, s, h, r, t, ev, c, (pushed, run_pushed, replaced, document_id))) = before_doc {
                    // The steps it pushed are gone again, and a replacement it made is undone.
                    self.pushed = pushed;
                    self.run_pushed = run_pushed;
                    self.link.replaced = replaced;
                    self.document_id = document_id;
                    self.doc = d;
                    self.sel = s;
                    self.history = h;
                    self.redo = r;
                    self.typing_open = t;
                    // The steps the command pushed out are back, so they no longer count as gone.
                    self.undo_evicted = ev;
                    self.column = c;
                    // What was laid out while it ran is not the document that is back.
                    if self.rev != rev {
                        self.rev = self.rev.wrapping_add(1);
                    }
                }
                self.status = e.to_string();
            }
        }
        result
    }

    /// The paragraph path the caret is in.
    pub fn caret_path(&self) -> &Path {
        &self.sel.focus.path
    }
    pub fn story(&self) -> StoryRef {
        self.sel.focus.story
    }

    /// Whether the mutating command before the running one typed one character, as a key does
    /// (`text.insert` of a single character): AutoFormat as you type acts on typing, not on
    /// text an agent or a paste put in whole.
    pub fn typed_just_before(&self) -> bool {
        self.previous_command
            .as_ref()
            .is_some_and(|(id, params)| id == "text.insert" && params.get("text").and_then(Value::as_str).is_some_and(|t| t.chars().count() == 1))
    }

    /// The preceding command for a declaration asked before the next command starts.
    pub fn last_typed_one_char(&self) -> bool {
        self.last_command
            .as_ref()
            .is_some_and(|(id, params)| id == "text.insert" && params.get("text").and_then(Value::as_str).is_some_and(|t| t.chars().count() == 1))
    }

    /// Formatting typing would use at the caret.
    pub fn typing_props(&self) -> CharProps {
        if let Some(p) = &self.pending {
            return p.clone();
        }
        let f = &self.sel.focus;
        self.doc.para_at(f).map(|p| p.continuing_props(f.off)).unwrap_or_default()
    }

    /// Words in the document, as the status bar shows them (see [`Prefs::count_notes`]).
    pub fn word_count(&self) -> usize {
        if self.prefs.count_notes { self.doc.word_count_including_notes() } else { self.doc.word_count() }
    }

    /// The stories of `doc` (the session's, or what is selected of it) whose words count.
    pub fn counted_stories(&self, doc: &Document) -> Vec<StoryRef> {
        if self.prefs.count_notes { doc.counted_stories() } else { vec![StoryRef::Body] }
    }

    /// `fragment`, what is selected, as a document to count. A note's own number leads to the note: selected
    /// in the note, it does not bring the note's whole text.
    pub fn selected_document(&self, fragment: &Fragment) -> Document {
        let mut selected = fragment.as_document();
        if let StoryRef::Part(id) = self.sel.focus.story {
            selected.parts.remove(&id);
        }
        selected
    }

    /// Words in `fragment`, what is selected, counted as [`Self::word_count`] counts the document's.
    pub fn words_in(&self, fragment: &Fragment) -> usize {
        if self.prefs.count_notes { self.selected_document(fragment).word_count_including_notes() } else { fragment.word_count() }
    }

    /// Whether the selection's text is among what [`Self::word_count`] counts: that of a text box or a note
    /// is only when those count, and that of a header, a footer or a comment never is.
    pub fn selection_counted(&self) -> bool {
        let story = self.sel.focus.story;
        story == StoryRef::Body || (self.prefs.count_notes && self.doc.counted_stories().contains(&story))
    }

    /// Selected plain text.
    pub fn selected_text(&self) -> String {
        self.selected_fragment().plain_text()
    }

    /// A copy of what is selected.
    pub fn selected_fragment(&self) -> Fragment {
        let (a, b) = self.sel.ordered();
        self.doc.copy_range(&a, &b)
    }
}

/// The save stamp's fields of `from` into `to`.
pub(crate) fn copy_stamp(from: &kition_doc_doc::DocProps, to: &mut kition_doc_doc::DocProps) {
    to.modified.clone_from(&from.modified);
    to.created.clone_from(&from.created);
    to.last_modified_by.clone_from(&from.last_modified_by);
    to.revision = from.revision;
}

/// Word's save stamp: modified time, last modified by, revision; created when there is none.
pub(crate) fn stamp_core(core: &mut kition_doc_doc::DocProps, author: &str) {
    core.modified = crate::cmd::now_iso();
    if core.created.is_empty() {
        core.created = core.modified.clone();
    }
    core.last_modified_by = author.to_owned();
    core.revision = core.revision.saturating_add(1);
}

/// The commands that write only comments (rule M23): what a commenter may run.
pub fn is_comment_command(id: &str) -> bool {
    id.starts_with("comment.")
}
