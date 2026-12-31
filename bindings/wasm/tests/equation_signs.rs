//! An equation asks for the font its signs come from (engine contract E9c) when it has a sign its own font
//! lacks or has too small, and is set again when that came. A test binary of its own, in one test: fonts are
//! the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::Path;

use kition_doc_kit::DocDocument;
use kition_kit::{KitDocument, resources};
use serde_json::json;

const SIGNS: &str = "fonts/noto-sans-math/NotoSansMath-Regular.ttf";

/// The bytes of a file the kit brings, from its kition-resources checkout.
fn read(file: &str) -> Option<Vec<u8>> {
    kition_resources::RepositoryFiles::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap().read(file).ok()
}

fn equation(linear: &str) -> DocDocument {
    let mut doc = DocDocument::create("Equation.docx", 0, 0).unwrap();
    doc.execute("equation.insert", json!({ "linear": linear, "edit": false })).unwrap();
    doc
}

/// Gives the engine every file `doc` asks for but the font of signs: whether it asks for that one.
fn settle(doc: &DocDocument) -> bool {
    loop {
        let files = doc.package_resources();
        let others: Vec<&String> = files.iter().filter(|file| *file != SIGNS).collect();
        if others.is_empty() {
            return !files.is_empty();
        }
        for file in others {
            assert!(DocDocument::add_package_resource(file, read(file).unwrap()), "{file}");
        }
    }
}

fn picture(doc: &DocDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.5, 1200, 600).unwrap()
}

#[test]
fn an_equation_is_set_again_with_the_font_of_its_signs() {
    assert!(SIGNS.starts_with(resources::FONTS));
    if read(SIGNS).is_none() {
        eprintln!("skipped: no kition-resources checkout next to the repository");
        return;
    }
    kition_doc_fonts::fonts_from_package();
    assert!(!settle(&equation("x+1=2")), "nothing here needs another font");

    let equations = [equation("(a/b)"), equation("√(c/d)"), equation("a⊕b"), equation("∮_C▒x")];
    let before: Vec<Vec<u8>> = equations
        .iter()
        .map(|doc| {
            assert!(settle(doc), "the font of signs is asked for");
            picture(doc)
        })
        .collect();
    assert!(DocDocument::add_package_resource(SIGNS, read(SIGNS).unwrap()));
    for (doc, before) in equations.iter().zip(before) {
        assert!(!settle(doc) && picture(doc) != before, "the equation is drawn with it");
    }
}
