//! Theme colours, font references and paragraph ids (Phase 7 fidelity): a theme colour is the
//! shared colour (`{"theme":"accent1","mods":[{"kind":"luminanceMultiply","amount":0.74902}]}`) with the `.docx` value
//! kept beside it in a `colorKept` mark; font references and ids are optional fields of existing
//! JSON registers. Two KDM states editing other fields one after the other agree on them.

mod common;

use common::{SharedBlobs, assert_same, edit, first, new_kdm_state, para, peer, sync};
use kdm_model::read_document;
use kition_doc_doc::color::{ColorKept, SchemeSlot, theme_color};
use kition_doc_doc::props::{Rgb, ThemeFont, ThemeFonts};
use kition_doc_doc::{Block, Color, Document};
use serde::Deserialize;
use serde_json::{Value, json};

/// Accent 1 darker (the `.docx` shade BF).
fn accent() -> Color {
    theme_color(SchemeSlot::Accent1, None, Some(0xBF))
}

/// The value a file cached beside [`accent`], which the theme of a new document does not give back.
fn accent_kept() -> Option<ColorKept> {
    Some(ColorKept { val: "2F5496".into(), resolved: kition_kdm::color::Rgb(0x10, 0x48, 0x61) })
}

fn document() -> Document {
    let mut d = Document::new();
    d.body = vec![para("Themed title"), para("Body text")];
    if let Block::Para(p) = std::sync::Arc::make_mut(&mut d.body[0]) {
        p.props.para_id = Some(0x1A2B_3C4D);
        p.props.shading = Some(theme_color(SchemeSlot::Background1, None, Some(0xF2)));
        p.format(0, 6, &|c| {
            c.color = Some(accent());
            c.color_kept = accent_kept();
            c.font_theme = Some(Box::new(ThemeFonts { latin: Some(ThemeFont::Major), ..Default::default() }));
        })
        .unwrap_or_else(|e| panic!("{e}"));
    }
    let h1 = d.styles.styles.iter_mut().find(|s| s.id == "Heading1").unwrap_or_else(|| panic!("Heading1"));
    h1.chr.color = Some(accent());
    h1.chr.color_kept = accent_kept();
    d
}

/// A run's marks as a reader that knows only some of them reads them into its character
/// properties.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
#[allow(dead_code)]
struct CharPropsV04 {
    color: Option<Value>,
    bold: Option<bool>,
}

#[test]
fn theme_references_and_paragraph_ids_replicate_and_older_builds_read_them() {
    let doc = document();
    let blobs = SharedBlobs::default();
    let (kdm_state, ids) = new_kdm_state(&doc, &blobs);
    let (read, _) = read_document(&kdm_state, &blobs).unwrap_or_else(|error| panic!("read: {error}"));
    assert_same("kept", &doc, &read);

    // The paragraph's shading is the shared colour; its id is beside it.
    let meta: Value = kdm_state.get(&ids.body[0].object, "paragraph").unwrap_or_else(|error| panic!("para: {error}"));
    let props = meta.get("props").cloned().unwrap_or_default();
    assert_eq!(props.get("paragraphId").and_then(Value::as_u64), Some(0x1A2B_3C4D));
    assert_eq!(props.get("shading"), Some(&json!({"theme": "background1", "mods": [{"kind": "luminanceMultiply", "amount": 0.94902}]})), "{props}");
    let runs = kdm_state.text_delta(&ids.body[0].object, "text").unwrap_or_else(|error| panic!("text: {error}"));
    let marks = Value::Object(runs[0].attributes.clone().into_iter().collect());
    assert_eq!(marks.get("color"), Some(&json!({"theme": "accent1", "mods": [{"kind": "luminanceMultiply", "amount": 0.74902}]})), "{marks}");
    assert!(marks.get("colorKept").is_some() && marks.get("themeFont").is_some(), "{marks}");
    let old: CharPropsV04 = serde_json::from_value(marks).unwrap_or_else(|error| panic!("run marks: {error}"));
    assert!(old.color.is_some());
}

#[test]
fn two_kdm_states_agree_on_theme_references() {
    let blobs = SharedBlobs::default();
    let mut a = first(&document(), &blobs);
    let mut b = peer(&a, 2, &blobs);
    // One edits the themed run's colour (its reference no longer holds); the other gives the
    // second paragraph an id and a themed shading.
    edit(&mut a, &blobs, |d| {
        if let Block::Para(p) = std::sync::Arc::make_mut(&mut d.body[0]) {
            p.format(0, 3, &|c| c.color = Some(Rgb(1, 2, 3).into())).unwrap_or_else(|e| panic!("{e}"));
        }
    });
    sync(&mut a, &mut b);
    edit(&mut b, &blobs, |d| {
        if let Block::Para(p) = std::sync::Arc::make_mut(&mut d.body[1]) {
            p.props.para_id = Some(0x2B3C_4D5E);
            p.props.shading = Some(theme_color(SchemeSlot::Accent1, None, None));
        }
    });
    sync(&mut a, &mut b);
    assert_eq!(a.state_hash().ok(), b.state_hash().ok(), "same KDM state state");
    assert_same("views", &a.model().document, &b.model().document);
    let d = &a.model().document;
    let Block::Para(p0) = &*d.body[0] else { panic!("para") };
    assert_eq!(p0.props.para_id, Some(0x1A2B_3C4D));
    assert_eq!(p0.runs[0].props.color, Some(Rgb(1, 2, 3).into()));
    let pal = d.palette();
    assert_eq!(
        ColorKept::val(p0.runs[0].props.color_kept.as_ref(), &Color::from(Rgb(1, 2, 3)), &pal).as_deref(),
        Some("010203"),
        "an edited colour is not themed"
    );
    assert_eq!(
        (p0.runs[1].props.color.clone(), p0.runs[1].props.color_kept.clone()),
        (Some(accent()), accent_kept()),
        "the rest of the run keeps its theme colour"
    );
    let Block::Para(p1) = &*d.body[1] else { panic!("para") };
    assert_eq!(p1.props.para_id, Some(0x2B3C_4D5E));
    assert_eq!(p1.props.shading, Some(theme_color(SchemeSlot::Accent1, None, None)));
    assert_eq!(d.styles.get("Heading1").and_then(|s| s.chr.color.clone()), Some(accent()));
}
