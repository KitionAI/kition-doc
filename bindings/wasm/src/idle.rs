//! The commands with nothing to do where the caret is, for the editor's buttons: pressed there, each
//! could only answer that there is nothing for it (Merge Cells with one cell selected), so a person
//! finds it grey. The commands themselves run, and answer an agent, as anywhere.

use kition_doc_engine::Session;
use kition_doc_engine::cmd::{cells, table_style};
use kition_doc_engine::doc::StoryRef;

/// The ids of the commands that have nothing to do with the selection as it is, `shapes` the ids of
/// the drawing objects in it.
pub(crate) fn commands(session: &Session, shapes: &[String]) -> Vec<&'static str> {
    let focus = &session.sel.focus;
    let mut idle = Vec::new();
    if let Some((path, row, _)) = focus.path.cell() {
        if cells::block(session).is_none_or(|block| block.cells(&session.doc).len() < 2) {
            idle.push("table.merge");
        }
        if row == 0 {
            idle.push("table.splitTable");
        }
        let style = session.doc.table(focus.story, &path).and_then(|table| table.props.style.as_deref());
        let own = style.and_then(|id| session.doc.styles.get(id)).is_some_and(|style| !table_style::is_builtin_table_style(style));
        if !own {
            idle.push("table.deleteStyle");
        }
    }
    if session.doc.para_at(focus).and_then(|para| para.props.numbering).is_none_or(|numbering| numbering.num == 0) {
        idle.extend(["paragraph.restartNumbering", "paragraph.setNumberingValue"]);
    }
    if matches!(focus.story, StoryRef::Part(_)) && !several_parts(session) {
        idle.extend(["headerFooter.next", "headerFooter.previous"]);
    }
    // A shape in line with the text has no place in the stack.
    if shapes.iter().filter_map(|id| kition_doc_doc::ids::parse_shape(id)).any(|uid| in_line(session, uid)) {
        idle.push("drawing.arrange");
    }
    idle
}

fn in_line(session: &Session, uid: u32) -> bool {
    session.doc.numbered().into_iter().any(|(_, object)| object.tool_uid() == Some(uid) && !object.is_floating())
}

/// Whether the document has more than one header or footer to go to.
fn several_parts(session: &Session) -> bool {
    let sections = session.doc.sections();
    let mut parts = sections.iter().flat_map(|(_, section)| {
        let (headers, footers) = (&section.headers, &section.footers);
        [headers.default, headers.first, headers.even, footers.default, footers.first, footers.even].into_iter().flatten()
    });
    parts.next().is_some_and(|first| parts.any(|part| part != first))
}

#[cfg(test)]
mod tests {
    use crate::DocDocument;
    use kition_kit::KitDocument;
    use serde_json::{Value, json};

    fn idle(doc: &DocDocument) -> Vec<String> {
        doc.inspect().unwrap()["idle"].as_array().unwrap().iter().filter_map(Value::as_str).map(str::to_owned).collect()
    }

    /// A button with nothing to do where the caret is stands grey, and works where it has something.
    #[test]
    fn buttons_with_nothing_to_do_here_are_named() {
        let mut doc = DocDocument::create("Idle.docx", 0, 0).unwrap();
        doc.set_editing(true);
        let lists = ["paragraph.restartNumbering", "paragraph.setNumberingValue"];
        assert_eq!(idle(&doc), lists);
        doc.execute("paragraph.numbering", json!({ "kind": "numbered" })).unwrap();
        assert!(idle(&doc).is_empty());
        doc.execute("paragraph.numbering", json!({ "off": true })).unwrap();
        doc.execute("table.insert", json!({ "rows": 2, "columns": 2 })).unwrap();
        assert_eq!(idle(&doc)[..3], ["table.merge", "table.splitTable", "table.deleteStyle"]);
        doc.execute("table.selectTable", json!({})).unwrap();
        assert!(!idle(&doc).contains(&"table.merge".to_owned()), "several cells are selected");
        doc.execute("caret.docStart", json!({})).unwrap();
        doc.execute("table.newStyle", json!({ "name": "Plain rows", "apply": true })).unwrap();
        assert!(!idle(&doc).contains(&"table.deleteStyle".to_owned()), "the table has a style of the document's own");
        doc.execute("table.insertRowAbove", json!({})).unwrap();
        doc.execute("caret.down", json!({})).unwrap();
        assert!(!idle(&doc).contains(&"table.splitTable".to_owned()), "the caret is in the second row");
        // In a header: the next one only when there is another.
        doc.execute("header.edit", json!({})).unwrap();
        assert!(idle(&doc).contains(&"headerFooter.next".to_owned()));
    }

    /// Bring Forward and Send Backward stand grey for a shape in line with the text, which has no place
    /// in the stack, and work once it floats.
    #[test]
    fn a_shape_in_line_with_the_text_has_no_stack_to_move_in() {
        let mut doc = DocDocument::create("Idle.docx", 0, 0).unwrap();
        doc.set_editing(true);
        let arrange = "drawing.arrange".to_owned();
        assert!(!idle(&doc).contains(&arrange));
        doc.execute("shape.insert", json!({ "kind": "rectangle", "width": 90, "height": 60 })).unwrap();
        doc.execute("arrange.wrap", json!({ "wrap": "inline" })).unwrap();
        assert!(doc.inspect().unwrap()["shape"].is_string());
        assert!(idle(&doc).contains(&arrange));
        doc.execute("arrange.wrap", json!({ "wrap": "square" })).unwrap();
        assert!(!idle(&doc).contains(&arrange));
    }
}
