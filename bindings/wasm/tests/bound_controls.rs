//! A content control bound to other data of a Word file, one of its properties or an element of a
//! custom XML part (`w:dataBinding`): other office programs show it with that data, so what is filled
//! in is written there too, and a control this cannot be done for is bound no more
//! (`regressions/issue-bound-controls`). The file here is one another program wrote.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const NAME: &str = "Cover.docx";
const MAIN: &str = "word/document.xml";
const CORE: &str = "docProps/core.xml";
const APP: &str = "docProps/app.xml";
const FORM: &str = "customXml/item1.xml";
const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
    xmlns:w14=\"http://schemas.microsoft.com/office/word/2010/wordml\" xmlns:w15=\"http://schemas.microsoft.com/office/word/2012/wordml\" \
    xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";
const CORE_ID: &str = "{6C3C8BC8-F283-45AE-878A-BAB7291924A1}";
const APP_ID: &str = "{6668398D-A668-4E3E-A5EB-62B293D839F1}";
const FORM_ID: &str = "{B1977F7D-205B-4081-913C-38D41E755F92}";
const FORM_DATA: &str = "<?xml version=\"1.0\"?><!-- by the office --><f:form xmlns:f=\"urn:example:form\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
    <f:client>Ada Lovelace</f:client><f:city>ber</f:city><f:day>2026-12-18</f:day><f:agreed>false</f:agreed><f:status xsi:nil=\"true\"/>\
    <f:terms>Thirty days</f:terms><f:old>As it was then</f:old><f:line><f:item>Stone</f:item></f:line></f:form>";

/// The binding of a control to the element `path` of the part `store`.
fn bound(store: &str, path: &str) -> String {
    format!(
        "<w:dataBinding w:prefixMappings=\"xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:cp='http://schemas.openxmlformats.org/package/2006/metadata/core-properties' \
         xmlns:ep='http://schemas.openxmlformats.org/officeDocument/2006/extended-properties' xmlns:f='urn:example:form' \" w:xpath=\"{path}\" w:storeItemID=\"{store}\"/>"
    )
}

fn run_of(text: &str) -> String {
    format!("<w:r><w:rPr><w:b/></w:rPr><w:t>{text}</w:t></w:r>")
}

/// A control named `tag` in a paragraph.
fn control(tag: &str, binding: &str, kind: &str, text: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{tag}: </w:t></w:r>{}</w:p>", inline(tag, binding, kind, &run_of(text)))
}

fn inline(tag: &str, binding: &str, kind: &str, inside: &str) -> String {
    format!(
        "<w:sdt><w:sdtPr><w:tag w:val=\"{tag}\"/><w:id w:val=\"{}\"/>{binding}{kind}</w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>",
        number(tag)
    )
}

/// A number of its own for a control's name.
fn number(tag: &str) -> u32 {
    tag.bytes().fold(7, |number, byte| (number * 31 + u32::from(byte)) % 1_000_003)
}

fn form(element: &str) -> String {
    bound(FORM_ID, &format!("/f:form[1]/f:{element}[1]"))
}

fn body() -> String {
    let title = bound(CORE_ID, "/cp:coreProperties[1]/dc:title[1]");
    let list =
        "<w:dropDownList><w:listItem w:displayText=\"Berlin\" w:value=\"ber\"/><w:listItem w:displayText=\"Oslo\" w:value=\"osl\"/></w:dropDownList>";
    let date = "<w:date w:fullDate=\"2026-12-18T00:00:00Z\"><w:dateFormat w:val=\"d MMMM yyyy\"/><w:lid w:val=\"en-GB\"/><w:storeMappedDataAs w:val=\"date\"/></w:date>";
    let check = "<w14:checkbox><w14:checked w14:val=\"0\"/><w14:checkedState w14:val=\"2612\" w14:font=\"MS Gothic\"/><w14:uncheckedState w14:val=\"2610\" w14:font=\"MS Gothic\"/></w14:checkbox>";
    let row = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"4000\" w:type=\"dxa\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/></w:tcPr>\
         <w:p>{}</w:p></w:tc></w:tr></w:tbl>",
        inline("goods", &bound(FORM_ID, "/f:form[1]/f:line[1]/f:item[1]"), "<w:text/>", &run_of("Stone"))
    );
    [
        // Around a paragraph, as cover pages have it.
        inline("title", &title, "<w:text/>", &format!("<w:p>{}</w:p>", run_of("Annual report"))),
        control("subject", &bound(CORE_ID, "/cp:coreProperties[1]/dc:subject[1]"), "<w:text/>", "[Subject]")
            .replace("<w:text/>", "<w:showingPlcHdr/><w:text/>"),
        control("company", &bound(APP_ID, "/ep:Properties[1]/ep:Company[1]"), "<w:text/>", "Port office"),
        control("client", &form("client"), "<w:text/>", "Ada Lovelace"),
        control("city", &form("city"), list, "Berlin"),
        control("day", &form("day"), date, "18 December 2026"),
        control("agreed", &form("agreed"), check, "\u{2610}"),
        control("status", &form("status"), "<w:showingPlcHdr/><w:text/>", "[Status]"),
        control("terms", &form("terms").replace("w:dataBinding", "w15:dataBinding"), "", "Thirty days"),
        // Not what the data says: nobody opened it since that was changed.
        control("old", &form("old"), "<w:text/>", "As it was"),
        control("far", &bound("{00000000-0000-0000-0000-000000000000}", "/x[1]"), "<w:text/>", "Nowhere"),
        row,
        "<w:p><w:r><w:t>Yours truly</w:t></w:r></w:p>".to_owned(),
        "<w:sectPr><w:headerReference w:type=\"default\" r:id=\"rId1\"/><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr>".to_owned(),
    ]
    .concat()
}

fn file() -> Vec<u8> {
    file_with(FORM_DATA)
}

fn file_with(data: &str) -> Vec<u8> {
    let relationships = |list: &[(&str, &str, &str)]| {
        let one = |(id, kind, target): &(&str, &str, &str)| {
            let base = if kind.starts_with("metadata") { "package" } else { "officeDocument" };
            format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/{base}/2006/relationships/{kind}\" Target=\"{target}\"/>")
        };
        format!(
            "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
            list.iter().map(one).collect::<String>()
        )
    };
    let word = "application/vnd.openxmlformats-officedocument.wordprocessingml";
    let types: String = [
        (MAIN, format!("{word}.document.main+xml")),
        ("word/header1.xml", format!("{word}.header+xml")),
        (CORE, "application/vnd.openxmlformats-package.core-properties+xml".to_owned()),
        (APP, "application/vnd.openxmlformats-officedocument.extended-properties+xml".to_owned()),
        ("customXml/itemProps1.xml", "application/vnd.openxmlformats-officedocument.customXmlProperties+xml".to_owned()),
    ]
    .iter()
    .map(|(name, kind)| format!("<Override PartName=\"/{name}\" ContentType=\"{kind}\"/>"))
    .collect();
    let title = bound(CORE_ID, "/cp:coreProperties[1]/dc:title[1]");
    let files: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            format!(
                "{HEAD}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{types}</Types>"
            ),
        ),
        (
            "_rels/.rels",
            relationships(&[("rId1", "officeDocument", MAIN), ("rId2", "metadata/core-properties", CORE), ("rId3", "extended-properties", APP)]),
        ),
        (MAIN, format!("{HEAD}<w:document {W}><w:body>{}</w:body></w:document>", body())),
        ("word/_rels/document.xml.rels", relationships(&[("rId1", "header", "header1.xml"), ("rId2", "customXml", "../customXml/item1.xml")])),
        ("word/header1.xml", format!("{HEAD}<w:hdr {W}><w:p>{}</w:p></w:hdr>", inline("top", &title, "<w:text/>", &run_of("Annual report")))),
        (
            CORE,
            format!(
                "{HEAD}<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>Annual report</dc:title><dc:creator>R. Lee</dc:creator></cp:coreProperties>"
            ),
        ),
        (
            APP,
            format!(
                "{HEAD}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Company>Port office</Company></Properties>"
            ),
        ),
        (FORM, data.to_owned()),
        ("customXml/_rels/item1.xml.rels", relationships(&[("rId1", "customXmlProps", "itemProps1.xml")])),
        (
            "customXml/itemProps1.xml",
            format!("{HEAD}<ds:datastoreItem ds:itemID=\"{FORM_ID}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"/>"),
        ),
    ];
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    out.finish().unwrap().into_inner()
}

fn parts(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let part = |i| {
        let mut entry = zip.by_index(i).unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        (entry.name().to_owned(), text)
    };
    (0..zip::ZipArchive::new(Cursor::new(bytes)).unwrap().len()).map(part).collect()
}

fn open(bytes: &[u8]) -> DocDocument {
    DocDocument::open(NAME, bytes).unwrap()
}

fn save(doc: &DocDocument) -> BTreeMap<String, String> {
    parts(&doc.save(Some(NAME)).unwrap())
}

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn replace(doc: &mut DocDocument, find: &str, with: &str) {
    run(doc, "edit.replace", json!({"text": find, "replacement": with, "all": true}));
}

fn fill(doc: &mut DocDocument, values: Value) {
    let answer = run(doc, "form.fill", json!({ "values": values }));
    assert!(answer["rejected"].as_array().is_none_or(Vec::is_empty), "{answer}");
}

/// The properties of the control `tag` in `text`.
fn control_of(text: &str, tag: &str) -> String {
    let from = text.find(&format!("<w:tag w:val=\"{tag}\"/>")).unwrap_or_else(|| panic!("no {tag} in {text}"));
    text[from..].split("</w:sdtPr>").next().unwrap().to_owned()
}

fn is_bound(text: &str, tag: &str) -> bool {
    control_of(text, tag).contains("dataBinding ")
}

/// What is filled in is in the text and in the data it is bound to, and nothing else is in either.
#[test]
fn what_is_filled_in_is_written_to_the_data_too() {
    let file = file();
    let before = parts(&file);
    let mut doc = open(&file);
    fill(
        &mut doc,
        json!({"title": "Harbour & quay", "subject": "Repairs", "company": "Dock office", "client": "Grace Hopper", "city": "osl", "day": "2027-01-05", "agreed": true, "status": "Open", "goods": "Labour"}),
    );
    let saved = save(&doc);
    let (main, core, app, data) = (&saved[MAIN], &saved[CORE], &saved[APP], &saved[FORM]);
    assert!(core.contains("<dc:title>Harbour &amp; quay</dc:title>") && core.contains(">Repairs</"), "{core}");
    assert!(app.contains("<Company>Dock office</Company>"), "{app}");
    let is = FORM_DATA
        .replace("Ada Lovelace", "Grace Hopper")
        .replace(">ber<", ">osl<")
        .replace("2026-12-18", "2027-01-05")
        .replace(">false<", ">true<")
        .replace(" xsi:nil=\"true\"/>", ">Open</f:status>")
        .replace("Stone", "Labour");
    assert_eq!(data, &is);
    for tag in ["title", "subject", "company", "client", "city", "day", "agreed", "status", "terms", "old", "far", "goods"] {
        assert!(is_bound(main, tag), "{tag} is bound: {}", control_of(main, tag));
    }
    // The header shows the title of the data there; nobody wrote in it.
    assert_eq!(saved["word/header1.xml"], before["word/header1.xml"]);
    // Opened again, the controls and the properties say the same.
    let mut again = open(&doc.save(Some(NAME)).unwrap());
    let read = run(&mut again, "form.listFields", json!({})).to_string();
    for value in ["Harbour & quay", "Repairs", "Grace Hopper", "\"value\":\"osl\"", "2027-01-05", "Open", "Labour"] {
        assert!(read.contains(value), "{value}: {read}");
    }
}

/// Words typed or replaced in the text are filled in as well.
#[test]
fn words_changed_in_the_text_are_written_to_the_data() {
    let mut doc = open(&file());
    replace(&mut doc, "Annual", "Yearly");
    replace(&mut doc, "Lovelace", "Byron");
    let saved = save(&doc);
    assert!(saved[CORE].contains("<dc:title>Yearly report</dc:title>"), "{}", saved[CORE]);
    assert_eq!(saved[FORM], FORM_DATA.replace("Lovelace", "Byron"));
    assert!(is_bound(&saved[MAIN], "title") && is_bound(&saved[MAIN], "client"));
}

/// A control nobody changed stays bound and leaves its data, also where that is not what it shows.
#[test]
fn a_control_nobody_changed_is_left_alone() {
    let before = parts(&file());
    let mut doc = open(&file());
    replace(&mut doc, "truly", "sincerely");
    let saved = save(&doc);
    assert_eq!(saved[FORM], before[FORM]);
    assert!(saved[CORE].contains("<dc:title>Annual report</dc:title>"), "{}", saved[CORE]);
    for tag in ["title", "client", "day", "terms", "old", "goods"] {
        assert_eq!(control_of(&saved[MAIN], tag), control_of(&before[MAIN], tag));
    }
}

/// Where it cannot be told what the data is to say, the control is bound no more and shows its text.
#[test]
fn a_control_whose_data_cannot_be_written_is_bound_no_more() {
    let before = parts(&file());
    let mut doc = open(&file());
    replace(&mut doc, "Thirty days", "Sixty days");
    replace(&mut doc, "18 December 2026", "some day in spring");
    let saved = save(&doc);
    let main = &saved[MAIN];
    assert!(!is_bound(main, "terms") && !is_bound(main, "day"), "{main}");
    assert!(main.contains("Sixty days") && main.contains("some day in spring"), "{main}");
    assert_eq!(saved[FORM], before[FORM]);
    for tag in ["title", "client", "city", "old"] {
        assert_eq!(control_of(main, tag), control_of(&before[MAIN], tag), "{tag}");
    }
    // Two that say one thing, each in its own way: neither can have the data.
    let mut doc = open(&file());
    replace(&mut doc, "Annual report", "Yearly report");
    fill(&mut doc, json!({"title": "Harbour"}));
    let saved = save(&doc);
    assert!(!is_bound(&saved[MAIN], "title") && !is_bound(&saved["word/header1.xml"], "top"), "{}", saved[MAIN]);
    assert!(saved[CORE].contains("<dc:title>Annual report</dc:title>"), "{}", saved[CORE]);
    // Data that is more than words is not written over.
    let mut doc = open(&file_with("<f:form xmlns:f=\"urn:example:form\"><f:client>Ada Lovelace<f:x/></f:client></f:form>"));
    replace(&mut doc, "Lovelace", "Byron");
    assert!(!is_bound(&save(&doc)[MAIN], "client"));
}

/// Saved and changed again, also back to what it was, the data goes with the text.
#[test]
fn every_save_writes_the_data_anew() {
    let mut doc = open(&file());
    for title in ["Harbour", "Quay", "Annual report", "Harbour"] {
        fill(&mut doc, json!({"title": title, "client": title}));
        let saved = save(&doc);
        doc.mark_saved();
        assert!(saved[CORE].contains(&format!("<dc:title>{title}</dc:title>")), "{title}: {}", saved[CORE]);
        assert_eq!(saved[FORM], FORM_DATA.replace("Ada Lovelace", title));
        // Something else changes: the data stays as it was written.
        replace(&mut doc, "Yours", "Ever yours");
        let saved = save(&doc);
        doc.mark_saved();
        assert!(saved[CORE].contains(&format!("<dc:title>{title}</dc:title>")), "{title}: {}", saved[CORE]);
        assert_eq!(saved[FORM], FORM_DATA.replace("Ada Lovelace", title));
        assert!(is_bound(&saved[MAIN], "title") && is_bound(&saved[MAIN], "client"));
    }
}

/// Written with no file to go by (from a `.kdoc`), a control is as it is shown: the data goes with its
/// text, and where another control shows that data as it is, this one is bound no more.
#[test]
fn without_its_file_a_control_shows_what_it_showed() {
    let mut doc = open(&file());
    fill(&mut doc, json!({"title": "Harbour", "client": "Grace Hopper"}));
    let stored = doc.save(Some("Cover.kdoc")).unwrap();
    let mut again = DocDocument::open("Cover.kdoc", &stored).unwrap();
    // The parts it names, from the host's store.
    for reference in again.wanted_assets() {
        assert!(again.add_asset(&reference, &doc.asset_bytes(&reference)).unwrap(), "{reference}");
    }
    let saved = save(&again);
    let main = &saved[MAIN];
    assert!(saved[FORM].contains(">Grace Hopper<") && is_bound(main, "client"), "{}", saved[FORM]);
    assert!(is_bound(main, "city") && is_bound(main, "day") && is_bound(main, "goods"), "{main}");
    // The header still says the old title.
    assert!(!is_bound(main, "title") && saved[CORE].contains("Annual report"), "{main}");
}
