//! The page has the kit's fonts as files (engine contract E9c): a document is laid out as with every
//! one of them in memory, and loads only those its text is set in. A test binary of its own, in one
//! test: fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_doc_fonts::to_come::PACKAGE;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// The font files a document needs of the kit's package, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for DocDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).expect("a font of the package").to_owned()).collect()
}

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    DocDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

/// The bytes of a file of the package, which `web/scripts/build-engine.sh` copies from the
/// repository and from its kition-fonts checkout.
fn read(file: &str) -> Option<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fonts = std::env::var_os("KITION_FONTS_DIR").map_or_else(|| root.join("../kition-fonts"), PathBuf::from).join("fonts");
    let folders = std::fs::read_dir(fonts).into_iter().flatten().flatten().map(|entry| entry.path());
    std::iter::once(root.join("assets/fonts")).chain(folders).find_map(|folder| std::fs::read(folder.join(file)).ok())
}

/// Gives the engine what it asks for until it needs nothing new, as the editor does before it shows
/// a document. Answers the files it read, in order.
fn settle(doc: &DocDocument) -> Vec<String> {
    let mut given = Vec::new();
    loop {
        assert!(doc.font_families().is_empty(), "a host that lends no fonts is asked for none");
        let files = doc.fonts_wanted();
        if files.is_empty() {
            return given;
        }
        for file in files {
            assert!(give_font(&file, read(&file).unwrap()), "{file}");
            given.push(file);
        }
    }
}

fn document(paragraphs: &[(&str, &str)]) -> DocDocument {
    let mut doc = DocDocument::create("Fonts.docx", 0, 0).unwrap();
    write(&mut doc, paragraphs);
    doc
}

/// Paragraphs at the end of the document, each a font and its text.
fn write(doc: &mut DocDocument, paragraphs: &[(&str, &str)]) {
    for (font, text) in paragraphs {
        doc.execute("caret.docEnd", json!({})).unwrap();
        doc.execute("text.newParagraph", json!({})).unwrap();
        doc.execute("format.fontName", json!({ "fontFamily": font })).unwrap();
        doc.execute("text.insert", json!({ "text": text })).unwrap();
    }
}

fn picture(doc: &DocDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.5, 1200, 1500).unwrap()
}

#[test]
fn a_document_loads_the_fonts_its_text_is_set_in_and_looks_as_with_all_of_them() {
    if read("Carlito-Regular.ttf").is_none() {
        eprintln!("skipped: no kition-fonts checkout next to the repository");
        return;
    }
    kition_doc_fonts::fonts_from_package();
    let size = |files: &[String]| PACKAGE.iter().filter(|font| files.iter().any(|file| file == font.file)).map(|font| font.size).sum::<u32>();

    // A document in English: the stand-in for Calibri, in the styles it has, and nothing for the
    // Chinese its styles name a font for.
    let mut english = document(&[("Calibri", "Quarterly report"), ("Calibri", "Sales grew by 12% (see the table).")]);
    let mut loaded = settle(&english);
    assert_eq!(loaded, ["Carlito-Regular.ttf"]);
    assert!(size(&loaded) < 3 << 20, "{}", size(&loaded));
    let settled = picture(&english);
    assert!(settled == picture(&english));

    // Bold text needs the bold face, once.
    write(&mut english, &[("Calibri", "Outlook")]);
    assert!(settle(&english).is_empty(), "the same face again");
    english.execute("text.newParagraph", json!({})).unwrap();
    english.execute("format.bold", json!({ "value": true })).unwrap();
    english.execute("text.insert", json!({ "text": "Costs" })).unwrap();
    assert_eq!(settle(&english), ["Carlito-Bold.ttf"]);
    loaded.push("Carlito-Bold.ttf".into());
    assert!(settled != picture(&english));

    // Chinese brings the Chinese face, Korean the Korean one.
    let chinese = document(&[("宋体", "季度报告：销售增长百分之十二。"), ("Times New Roman", "Report 报告")]);
    let files = settle(&chinese);
    assert_eq!(files, ["DroidSansFallbackFull.ttf", "Tinos-Regular.ttf"]);
    assert!(size(&files) < 8 << 20, "{}", size(&files));
    loaded.extend(files);
    let korean = document(&[("Calibri", "\u{D55C}\u{AD6D}\u{C5B4}")]);
    let files = settle(&korean);
    assert_eq!(files, ["NanumGothic-Regular.ttf"]);
    loaded.extend(files);

    // Every other font of the package changes nothing on these pages.
    let documents = [english, chinese, korean];
    let before: Vec<_> = documents.iter().map(picture).collect();
    let pages: Vec<_> = documents.iter().map(|doc| doc.inspect().unwrap()["pages"].clone()).collect();
    let rest: Vec<&str> = PACKAGE.iter().map(|font| font.file).filter(|file| !loaded.iter().any(|name| name == file)).collect();
    assert_eq!(rest.len() + loaded.len(), PACKAGE.len());
    for file in rest {
        assert!(give_font(file, read(file).unwrap()), "{file}");
    }
    for (at, doc) in documents.iter().enumerate() {
        assert!(settle(doc).is_empty());
        assert!(picture(doc) == before[at], "document {at} is drawn as with every font here");
        assert_eq!(doc.inspect().unwrap()["pages"], pages[at]);
    }
}
