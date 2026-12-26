//! A document's watermark in its `.docx` file: art text in every header its pages show, and one
//! watermark of the document again when the file is read.

use std::io::Read;

use kition_doc_doc::{Block, CharProps, Document, Paragraph, PartKind, Rgb, SectionProps, StoryRef, Watermark, para_block};

/// The parts of a package whose names start with `prefix`, by name.
fn parts(bytes: &[u8], prefix: &str) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = zip.file_names().filter(|name| name.starts_with(prefix)).map(str::to_owned).collect();
    let mut out: Vec<(String, String)> = names
        .into_iter()
        .map(|name| {
            let mut text = String::new();
            zip.by_name(&name).unwrap().read_to_string(&mut text).unwrap();
            (name, text)
        })
        .collect();
    out.sort();
    out
}

fn marked(text: &str) -> Document {
    let mut d = Document::from_text("First page.");
    d.settings.watermark = Some(Watermark { text: text.into(), ..Default::default() });
    d
}

/// Written, read and written again, the document has the same watermark and nothing else new.
fn holds(d: &Document) -> Vec<u8> {
    let bytes = kition_doc_docx::write(d).unwrap();
    let again = kition_doc_docx::read(&bytes).unwrap();
    assert_eq!(again.settings.watermark, d.settings.watermark);
    assert_eq!(again.parts.len(), d.parts.len(), "no header or text box is left behind");
    let headers = |d: &Document| -> Vec<[Option<String>; 3]> {
        d.sections()
            .iter()
            .map(|(_, s)| [s.headers.default, s.headers.first, s.headers.even].map(|id| id.map(|id| d.plain_text(StoryRef::Part(id)))))
            .collect()
    };
    assert_eq!(headers(&again), headers(d));
    let second = kition_doc_docx::write(&again).unwrap();
    assert_eq!(parts(&second, "word/header"), parts(&bytes, "word/header"), "a second save writes the same headers");
    bytes
}

#[test]
fn a_watermark_is_kept_in_the_headers() {
    for watermark in [
        Watermark::default(),
        Watermark { text: "Q&A \"draft\" <1>".into(), font: "Times New Roman".into(), color: Rgb(200, 0, 16).into(), ..Default::default() },
        Watermark { text: "\u{673a}\u{5bc6}".into(), diagonal: false, semitransparent: false, ..Default::default() },
    ] {
        let mut d = marked("");
        d.settings.watermark = Some(watermark);
        let bytes = holds(&d);
        let headers = parts(&bytes, "word/header");
        assert_eq!(headers.len(), 1, "a header is made for it");
        assert_eq!(headers[0].1.matches("<v:textpath style=").count(), 1);
    }
    // Of a document whose paragraphs have ids, which the header's paragraph is given too.
    let mut d = marked("DRAFT");
    d.ensure_para_ids();
    assert!(parts(&holds(&d), "word/header")[0].1.contains("w14:paraId="));
    // One with nothing to show leaves nothing in the file.
    assert!(parts(&kition_doc_docx::write(&marked(" \t")).unwrap(), "word/header").is_empty());
}

/// Every header a page shows has it, once: what was in them stays, and one is made for the pages
/// that have none.
#[test]
fn each_header_a_page_shows_has_the_watermark_once() {
    let mut d = Document::from_text("Letter.\nLandscape.\nLast.");
    let header = d.add_part(PartKind::Header, vec![para_block(Paragraph::with_text("Report", CharProps::default()))]);
    let table = d.add_part(
        PartKind::Header,
        vec![
            std::sync::Arc::new(Block::Table(kition_doc_doc::Table::new(1, 1, 100.0))),
            para_block(Paragraph::with_text("Wide", CharProps::default())),
        ],
    );
    let mut first = SectionProps { title_page: true, ..Default::default() };
    first.headers.default = Some(header);
    let mut second = SectionProps::default();
    second.set_landscape(true);
    second.headers.default = Some(table);
    for (i, section) in [first, second].into_iter().enumerate() {
        if let Some(Block::Para(p)) = d.body.get_mut(i).map(std::sync::Arc::make_mut) {
            p.section = Some(Box::new(section));
        }
    }
    d.settings.even_odd_headers = true;
    d.settings.watermark = Some(Watermark { text: "CONFIDENTIAL".into(), diagonal: false, ..Default::default() });
    let bytes = holds(&d);
    let headers = parts(&bytes, "word/header");
    // The two there are, the first page's and the even pages'.
    assert_eq!(headers.len(), 4);
    for (name, xml) in &headers {
        assert_eq!(xml.matches(r#"string="CONFIDENTIAL""#).count(), 1, "{name}");
    }
    // As wide as the text of its own section allows.
    let width = |text: &str| {
        let xml = &headers.iter().find(|(_, xml)| xml.contains(text)).unwrap().1;
        xml.split(";width:").nth(1).unwrap().split("pt").next().unwrap().parse::<f32>().unwrap()
    };
    assert_eq!((width("Report"), width("Wide")), (468.0, 648.0));
}

/// What a save would not write is the headers' own: the drawing of another program, or a
/// watermark one of the headers has lost.
#[test]
fn another_watermark_stays_in_its_header() {
    let mut d = marked("DRAFT");
    let mut first = SectionProps::default();
    first.headers.default = Some(d.add_part(PartKind::Header, vec![para_block(Paragraph::with_text("One", CharProps::default()))]));
    d.last_section = first;
    let bytes = kition_doc_docx::write(&d).unwrap();
    for (from, to) in [(r#"rotation:315"#, "rotation:300"), (r#"o:allowincell="f""#, r#"o:allowincell="t""#), ("margin-left:0;", "margin-left:3pt;")]
    {
        let other = replaced(&bytes, "word/header", from, to);
        let read = kition_doc_docx::read(&other).unwrap();
        assert_eq!(read.settings.watermark, None, "{to}");
        let again = kition_doc_docx::write(&read).unwrap();
        let headers = parts(&again, "word/header");
        assert!(headers[0].1.contains(to) && headers[0].1.matches(r#"string="DRAFT""#).count() == 1, "{to}: {}", headers[0].1);
    }
}

/// The package with `from` as `to` in the parts whose names start with `prefix`.
fn replaced(bytes: &[u8], prefix: &str, from: &str, to: &str) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut found = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().to_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if name.starts_with(prefix) {
            let text = String::from_utf8(content).unwrap();
            found += text.matches(from).count();
            content = text.replace(from, to).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(&content).unwrap();
    }
    assert!(found > 0, "{from} is in no {prefix}");
    out.finish().unwrap().into_inner()
}
