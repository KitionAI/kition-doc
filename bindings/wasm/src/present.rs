//! What the document has now of what the ribbon's forms and menus set, so that none of them opens on a
//! value the document does not have. A value no form could send (a theme, a spacing that is none of those
//! offered) is null: the form then says that it does not know it.

use kition_doc_doc::InlineObject;
use kition_doc_engine::Session;
use kition_doc_engine::cmd::{design, objects, review};
use serde_json::{Value, json};

/// The values, for `inspect()`.
pub(crate) fn values(session: &Session) -> Value {
    let doc = &session.doc;
    // The object the picture commands change, by where it is in the text and never by its number in it.
    let object = objects::selected(session).map(|(_, object)| object);
    let described = object.as_ref().and_then(|object| match object {
        InlineObject::Image { alt, .. } | InlineObject::Graphic { alt, .. } => Some(alt.as_str()),
        _ => None,
    });
    let spin = object.as_ref().and_then(InlineObject::frame).map(|(_, _, float)| float.spin());
    json!({
        "restriction": doc.settings.protection.as_deref().unwrap_or("none"),
        "theme": design::theme_now(doc),
        "themeColors": design::colors_now(doc),
        "headingFont": doc.major_font(),
        "bodyFont": doc.minor_font(),
        "paragraphSpacing": design::spacing_now(doc),
        "watermark": doc.settings.watermark,
        "altText": described,
        "rotation": spin.map(|spin| json!({ "rotation": spin.deg, "flipH": spin.flip_h, "flipV": spin.flip_v })),
        "merge": if session.merge.kind.is_empty() { "normal" } else { session.merge.kind.as_str() },
        "recipients": session.merge.rows.len(),
        "suggestion": review::suggestion_at_caret(session),
    })
}

#[cfg(test)]
mod tests {
    use crate::DocDocument;
    use kition_kit::KitDocument;
    use serde_json::{Value, json};

    /// A 1 by 1 picture.
    const PICTURE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    fn now(doc: &DocDocument) -> Value {
        doc.inspect().unwrap()["now"].clone()
    }

    fn document() -> DocDocument {
        let mut doc = DocDocument::create("Now.docx", 0, 0).unwrap();
        doc.set_editing(true);
        doc
    }

    /// What each setting is now, as its command takes it (regressions/issue-forms-show-what-is-so); one
    /// the command does not offer is unknown.
    #[test]
    fn the_settings_are_read_as_their_commands_take_them() {
        let mut doc = document();
        let new = now(&doc);
        assert_eq!(
            (&new["restriction"], &new["merge"], &new["watermark"], &new["altText"]),
            (&json!("none"), &json!("normal"), &Value::Null, &Value::Null)
        );
        for (command, param, key, values) in [
            ("theme.set", "name", "theme", ["Studio", "Gallery"]),
            ("theme.colors", "name", "themeColors", ["Darkroom", "Classic"]),
            ("theme.paragraphSpacing", "value", "paragraphSpacing", ["double", "none"]),
            ("mailMerge.start", "kind", "merge", ["directory", "normal"]),
            ("file.restrictEditing", "mode", "restriction", ["readOnly", "none"]),
        ] {
            for value in values {
                doc.execute(command, json!({ param: value })).unwrap();
                assert_eq!(now(&doc)[key], value, "{command}");
            }
        }
        doc.execute("theme.fonts", json!({ "heading": "Georgia", "body": "Georgia" })).unwrap();
        assert_eq!((&now(&doc)["headingFont"], &now(&doc)["bodyFont"]), (&json!("Georgia"), &json!("Georgia")));
        doc.execute("page.watermark", json!({ "text": "Copy", "diagonal": false, "color": { "rgb": "#C00000" } })).unwrap();
        let mark = now(&doc)["watermark"].clone();
        assert_eq!((&mark["text"], &mark["diagonal"], &mark["color"]), (&json!("Copy"), &json!(false), &json!({ "rgb": "#C00000" })));
        // A spacing none of the offered ones is.
        doc.execute("edit.selectAll", json!({})).unwrap();
        doc.session.borrow_mut().doc.styles.default_para.space_after = Some(7.0);
        assert_eq!(now(&doc)["paragraphSpacing"], Value::Null);
    }

    /// The selected picture's description and turn, whatever stands before it in its paragraph.
    #[test]
    fn a_picture_is_read_where_it_is() {
        let mut doc = document();
        doc.execute("text.insert", json!({ "text": "Before " })).unwrap();
        doc.execute("edit.selectAll", json!({})).unwrap();
        doc.execute("comment.add", json!({ "body": "Check this" })).unwrap();
        doc.execute("caret.docEnd", json!({})).unwrap();
        for text in ["A river", "A bridge"] {
            doc.execute("image.insert", json!({ "data": PICTURE })).unwrap();
            doc.execute("image.altText", json!({ "text": text })).unwrap();
            assert_eq!(now(&doc)["altText"], text);
        }
        doc.execute("arrange.rotation", json!({ "rotation": 30, "flipH": true })).unwrap();
        assert_eq!(now(&doc)["rotation"], json!({ "rotation": 30.0, "flipH": true, "flipV": false }));
        doc.execute("caret.docStart", json!({})).unwrap();
        assert_eq!((&now(&doc)["altText"], &now(&doc)["rotation"]), (&Value::Null, &Value::Null), "no picture");
    }

    /// The suggestion the caret is in, by its thread, until it is decided.
    #[test]
    fn a_suggestion_is_known_by_the_caret_in_it() {
        let mut doc = document();
        doc.execute("text.insert", json!({ "text": "One two three" })).unwrap();
        assert_eq!(now(&doc)["suggestion"], Value::Null);
        doc.execute("caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 5 } })).unwrap();
        doc.execute("select.word", json!({})).unwrap();
        let made = doc.execute("comment.add", json!({ "body": "Shorter", "suggest": { "text": "2" } })).unwrap();
        doc.execute("caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 5 } })).unwrap();
        assert!(made["id"].is_string());
        assert_eq!(now(&doc)["suggestion"], made["id"]);
        doc.execute("caret.docEnd", json!({})).unwrap();
        assert_eq!(now(&doc)["suggestion"], Value::Null, "the caret is past it");
        doc.execute("caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 5 } })).unwrap();
        doc.execute("comment.reject", json!({})).unwrap();
        assert_eq!(now(&doc)["suggestion"], Value::Null, "it is decided");
    }
}
