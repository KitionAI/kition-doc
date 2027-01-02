//! The text tool in an equation: while the person's caret is inside one (`Session::math`: it was just
//! inserted, or clicked), what they type, an input method's text, Backspace, Delete, the arrows,
//! Home, End, Tab and Enter work in the equation, through the `equation.*` commands. The `text.*`
//! and `caret.*` commands themselves leave it: an agent's text goes where its call says.
//!
//! A press on an equation puts the caret in it, and the arrows go into one they come to and out of it
//! past its ends. Selecting works on the whole equation: a drag out of it, or an arrow with Shift, takes
//! all of it (part of an equation cannot be selected).

use kition_doc_engine::cmd::equation;
use kition_doc_engine::doc::para::OBJ;
use kition_doc_engine::doc::{InlineObject, Pos, StoryRef};
use kition_doc_engine::layout::hit::Caret;
use kition_doc_engine::layout::{DocLayout, VisualStep};
use kition_doc_engine::{MathEdit, Session};
use kition_kit::tools::ToolMods;
use serde_json::{Value, json};

use crate::DocDocument;
use crate::text_tool::Gesture;

impl DocDocument {
    /// Whether the caret is in an equation.
    pub(crate) fn in_equation(&self) -> bool {
        self.session.borrow().math.is_some()
    }

    /// Where the caret is drawn: inside the equation being edited, else in the text.
    pub(crate) fn caret_of(session: &Session, layout: &DocLayout) -> Option<Caret> {
        let inside = session.math.as_ref().and_then(|MathEdit { at, pos, .. }| layout.equation_caret(at, pos, session.page_hint));
        inside.or_else(|| layout.caret_on(&session.sel.focus, session.page_hint))
    }

    fn equation(&self, command: &str, params: Value) -> Result<(), String> {
        self.session.borrow_mut().run(command, &params).map(|_| ()).map_err(|error| error.to_string())
    }

    /// Typed text, or what an input method chose, with the caret in an equation. Answers whether it was.
    pub(crate) fn type_in_equation(&self, text: &str) -> Result<bool, String> {
        if !self.in_equation() {
            return Ok(false);
        }
        if self.closed_to_typing() {
            return Ok(true);
        }
        self.equation("equation.type", json!({ "text": text }))?;
        Ok(true)
    }

    /// Puts the caret in the equation at `at`, at `pos` in it (its end by default).
    fn go_into_equation(&self, at: &Pos, pos: Option<Value>) -> Result<(), String> {
        self.text_tool.told_closed.set(false);
        // A place in the equation the caret is in already is a move inside it.
        if self.session.borrow().math.as_ref().is_none_or(|math| math.at != *at) {
            self.equation("caret.set", json!({ "pos": self.pos_value(at) }))?;
        }
        self.equation("equation.edit", pos.map_or_else(|| json!({}), |pos| json!({ "pos": pos })))
    }

    /// Whether the equation is only to be looked at: Read Mode, or open for comments only.
    fn equations_closed(&self) -> bool {
        let session = self.session.borrow();
        session.comment_only() || session.read_mode_refuses("equation.type")
    }

    /// Whether the document's protection keeps the equation the caret is in as it is. The person is told,
    /// at the first key that would change it and not again while the caret is in it; the caret goes on
    /// moving, and out of it.
    fn closed_to_typing(&self) -> bool {
        let session = self.session.borrow();
        if !equation::closed(&session) {
            return false;
        }
        let tracked = session.doc.settings.protection.as_deref() == Some("trackedChanges");
        drop(session);
        if !self.text_tool.told_closed.replace(true) {
            self.session.borrow_mut().ui_requests.push(json!({ "open": "equationClosed", "tracked": tracked }));
        }
        true
    }

    /// A press on an equation of the flow the press is in: the caret goes into it, at the place
    /// nearest the pointer. Answers whether there was one.
    pub(crate) fn press_equation(&mut self, layout: &DocLayout, page: usize, x: f32, y: f32, story: StoryRef) -> Result<bool, String> {
        if self.equations_closed() {
            return Ok(false);
        }
        let Some((at, pos)) = layout.equation_hit(page, x, y, story) else { return Ok(false) };
        self.session.borrow_mut().page_hint = page;
        // What was typed in the equation is finished before the caret moves in it, or leaves it.
        let before = self.session.borrow().rev();
        self.finish_equation()?;
        let layout = if self.session.borrow().rev() == before { None } else { Some(self.layout()) };
        let (at, pos) = layout.and_then(|layout| layout.equation_hit(page, x, y, story)).unwrap_or((at, pos));
        self.go_into_equation(&at, serde_json::to_value(&pos).ok())?;
        self.text_tool.gesture = Some(Gesture::Equation { at });
        Ok(true)
    }

    /// A drag that started in the equation at `at`: nothing while it stays there; out of it, the
    /// selection takes the whole equation and goes on as any drag's (its anchor is answered).
    pub(crate) fn drag_out_of_equation(&self, at: &Pos, to: &Pos) -> Option<Pos> {
        let after = Pos { off: at.off.saturating_add(OBJ.len_utf8()), ..at.clone() };
        if to <= at {
            Some(after)
        } else if *to >= after {
            Some(at.clone())
        } else {
            None
        }
    }

    /// What was typed in the equation is finished (a name, `x^2`) before the caret leaves it.
    pub(crate) fn finish_equation(&self) -> Result<(), String> {
        equation::finish(&mut self.session.borrow_mut()).map_err(|error| error.to_string())
    }

    /// A key with the caret in an equation, or next to one. Answers whether it was the equation's.
    pub(crate) fn equation_key(&mut self, name: &str, mods: ToolMods) -> Result<bool, String> {
        if !self.in_equation() {
            self.text_tool.told_closed.set(false);
            return self.arrow_into_equation(name, mods);
        }
        let held = mods.command || mods.control || mods.alt;
        // Backspace and Delete, by the word and the line too, stay in the equation.
        if let Some(command) = match name {
            "Backspace" => Some("equation.backspace"),
            "Delete" => Some("equation.delete"),
            "Enter" if !held && !mods.shift => Some("equation.enter"),
            _ => None,
        } {
            if !self.equations_closed() && !self.closed_to_typing() {
                self.equation(command, json!({}))?;
            }
            return Ok(true);
        }
        let direction = match name {
            "Left" => "left",
            "Right" => "right",
            "Up" => "up",
            "Down" => "down",
            "Home" => "home",
            "End" => "end",
            "Tab" if mods.shift => "previous",
            "Tab" => "next",
            _ => return Ok(false),
        };
        if held {
            // By the word, the paragraph, or to the line's end: out of the equation, as in text.
            self.finish_equation()?;
            return Ok(false);
        }
        if mods.shift && name != "Tab" {
            // Selecting takes the equation whole, from the side the selection starts at.
            self.finish_equation()?;
            self.equation("equation.exit", json!({ "before": matches!(direction, "right" | "down" | "end") }))?;
            return Ok(false);
        }
        self.finish_equation()?;
        let place = |document: &Self| document.session.borrow().math.clone();
        let before = place(self);
        self.equation("equation.move", json!({ "direction": direction }))?;
        if matches!(direction, "left" | "right" | "home" | "end") || place(self) != before {
            return Ok(true);
        }
        match direction {
            // No line of the equation above or below: the line of text there.
            "up" | "down" => Ok(false),
            // Every slot is filled: Tab in a table goes to the next cell, elsewhere out of the equation.
            _ if self.session.borrow().sel.focus.path.cell().is_some() => Ok(false),
            _ => self.equation("equation.exit", json!({ "before": direction == "previous" })).map(|()| true),
        }
    }

    /// Right or Left pressed towards an equation the caret stands next to: into it, at the end it
    /// comes to first. Answers whether there was one.
    fn arrow_into_equation(&self, name: &str, mods: ToolMods) -> Result<bool, String> {
        if !matches!(name, "Left" | "Right") || mods.command || mods.control || mods.alt || mods.shift || self.equations_closed() {
            return Ok(false);
        }
        let (from, page_hint) = {
            let session = self.session.borrow();
            let beside = |off: Option<usize>| {
                let object = off.and_then(|off| session.doc.para_at(&session.sel.focus)?.object_at(off));
                matches!(object, Some(InlineObject::Equation { .. }))
            };
            let off = session.sel.focus.off;
            if !session.sel.is_collapsed() || !(beside(Some(off)) || beside(off.checked_sub(OBJ.len_utf8()))) {
                return Ok(false);
            }
            (session.sel.focus.clone(), session.page_hint)
        };
        // The step the arrow makes on the screen (a line may run from right to left). At the line's end, the
        // next character: an equation on a line of its own is the line's whole text.
        let left = name == "Left";
        let to = match self.layout().visual_step(&from, left, page_hint) {
            Some(VisualStep::Moved(to)) => Some(to.off),
            Some(VisualStep::Edge { rtl, .. }) if left == rtl => from.off.checked_add(OBJ.len_utf8()),
            Some(VisualStep::Edge { .. }) => from.off.checked_sub(OBJ.len_utf8()),
            None => None,
        };
        let Some(to) = to else { return Ok(false) };
        let onward = to > from.off;
        let at = Pos { off: from.off.min(to), ..from.clone() };
        let over = {
            let session = self.session.borrow();
            let object = session.doc.para_at(&at).and_then(|para| para.object_at(at.off));
            from.off.abs_diff(to) == OBJ.len_utf8() && matches!(object, Some(InlineObject::Equation { .. }))
        };
        if !over {
            return Ok(false);
        }
        self.go_into_equation(&at, onward.then(|| json!({ "path": [], "off": 0 })))?;
        Ok(true)
    }
}
