//! A content control bound to other data of a Word file, one of its properties or an element of a
//! custom XML part (`w:dataBinding`): other office programs show it with that data, so what is filled
//! in is written there too, and a control this cannot be done for is bound no more
//! (`regressions/issue-bound-controls`). The file here is one another program wrote.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit::tools::{KitTools, ToolMods, ToolRequest};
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

fn relationships(list: &[(&str, &str, &str)]) -> String {
    let one = |(id, kind, target): &(&str, &str, &str)| {
        let base = if kind.starts_with("metadata") { "package" } else { "officeDocument" };
        format!("<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/{base}/2006/relationships/{kind}\" Target=\"{target}\"/>")
    };
    format!(
        "{HEAD}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{}</Relationships>",
        list.iter().map(one).collect::<String>()
    )
}

fn main_part(body: &str) -> String {
    format!("{HEAD}<w:document {W}><w:body>{body}</w:body></w:document>")
}

/// A file with these controls alone, and this data.
fn form_of(controls: &[String], data: &str) -> Vec<u8> {
    file_with(&[(MAIN, main_part(&controls.concat())), (FORM, data.to_owned())])
}

/// The properties part of a custom XML part with the id `id`.
fn store(id: &str) -> String {
    format!("{HEAD}<ds:datastoreItem ds:itemID=\"{id}\" xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\"/>")
}

fn file() -> Vec<u8> {
    file_with(&[])
}

/// The file with other `parts`.
fn file_with(other: &[(&str, String)]) -> Vec<u8> {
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
    let mut files: Vec<(&str, String)> = vec![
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
        (MAIN, main_part(&body())),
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
        (FORM, FORM_DATA.to_owned()),
        ("customXml/_rels/item1.xml.rels", relationships(&[("rId1", "customXmlProps", "itemProps1.xml")])),
        ("customXml/itemProps1.xml", store(FORM_ID)),
    ];
    for (name, text) in other {
        match files.iter_mut().find(|(own, _)| own == name) {
            Some((_, own)) => own.clone_from(text),
            None => files.push((*name, text.clone())),
        }
    }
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
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        (entry.name().to_owned(), String::from_utf8_lossy(&bytes).into_owned())
    };
    (0..zip::ZipArchive::new(Cursor::new(bytes)).unwrap().len()).map(part).collect()
}

/// `file` with `bytes` as its part `name`, which are of another encoding.
fn with_part(file: &[u8], name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut own = Vec::new();
        entry.read_to_end(&mut own).unwrap();
        out.start_file(entry.name(), zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(if entry.name() == name { bytes } else { &own }).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// `text`, which says that it is in UTF-8, in UTF-16 with its byte-order mark.
fn utf16(text: &str) -> Vec<u8> {
    let text = text.replace("UTF-8", "UTF-16");
    std::iter::once(0xFEFF).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect()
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
        .replace("Stone", "Labour");
    assert_eq!(data, &is);
    for tag in ["title", "subject", "company", "client", "city", "day", "agreed", "terms", "old", "far", "goods"] {
        assert!(is_bound(main, tag), "{tag} is bound: {}", control_of(main, tag));
    }
    // The status says of itself that it has no value (`xsi:nil`): that stays, and so do the words.
    assert!(!is_bound(main, "status") && main.contains(">Open<") && data.contains("<f:status xsi:nil=\"true\"/>"), "{main}");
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
    let text = [control("client", &form("client"), "<w:text/>", "Ada Lovelace")];
    let inside = ["Ada Lovelace<f:x/>", "Ada <!-- her name -->Lovelace", "<?by hand?>Ada Lovelace", "<![CDATA[Ada Lovelace]]>"];
    for data in inside.map(|inside| format!("<f:form xmlns:f=\"urn:example:form\"><f:client>{inside}</f:client></f:form>")) {
        assert_bound_no_more(&form_of(&text, &data), |doc| replace(doc, "Lovelace", "Byron"), "client");
    }
}

/// After `change` the control `tag` of `file` is bound to nothing, and nothing in the data changed.
fn assert_bound_no_more(file: &[u8], change: impl Fn(&mut DocDocument), tag: &str) {
    let before = parts(file);
    let mut doc = open(file);
    assert!(is_bound(&before[MAIN], tag));
    change(&mut doc);
    let saved = save(&doc);
    assert!(!is_bound(&saved[MAIN], tag), "{}", control_of(&saved[MAIN], tag));
    for name in before.keys().filter(|name| name.starts_with("customXml/")) {
        assert_eq!(saved[name], before[name], "{name}");
    }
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

/// Opens what `doc` is as a `.kdoc`, which knows nothing of the file.
fn through_a_kdoc(doc: &DocDocument) -> DocDocument {
    let stored = doc.save(Some("Cover.kdoc")).unwrap();
    let mut again = DocDocument::open("Cover.kdoc", &stored).unwrap();
    // The parts it names, from the host's store.
    for reference in again.wanted_assets() {
        assert!(again.add_asset(&reference, &doc.asset_bytes(&reference)).unwrap(), "{reference}");
    }
    again
}

/// Written with no file to go by (from a `.kdoc`) nothing says whether the text or the data is the newer
/// one: a control that shows its data stays as it is, another is bound no more, and no data is written.
#[test]
fn without_its_file_a_control_shows_what_it_showed() {
    let mut doc = open(&file());
    fill(&mut doc, json!({"title": "Harbour", "client": "Grace Hopper"}));
    let saved = save(&through_a_kdoc(&doc));
    let main = &saved[MAIN];
    assert_eq!(saved[FORM], FORM_DATA);
    assert!(saved[CORE].contains("Annual report"), "{}", saved[CORE]);
    for tag in ["city", "day", "agreed", "goods", "status"] {
        assert!(is_bound(main, tag), "{tag} shows its data");
    }
    // The data of `old` was changed after its text was. The new file has no company of its own, and the
    // part `far` is led to is in no file.
    for tag in ["title", "client", "old", "terms", "company", "far"] {
        assert!(!is_bound(main, tag), "{tag} shows something else, or that cannot be told");
    }
    for words in ["Harbour", "Grace Hopper", "As it was<", "Thirty days", "Port office", "Nowhere"] {
        assert!(main.contains(words), "{words}: {main}");
    }
    // Nor where the way to the data is not followed here.
    let text = [control("client", &bound(FORM_ID, "/f:form[1]/@client"), "<w:text/>", "Ada")];
    let mut doc = open(&form_of(&text, "<f:form xmlns:f=\"urn:example:form\" client=\"Ada\"/>"));
    replace(&mut doc, "Ada", "Grace");
    assert!(!is_bound(&save(&through_a_kdoc(&doc))[MAIN], "client"));
}

/// An export of it as a Word document says how many controls that is, to an agent in the answer and to
/// the person at the editor in a notice. Of the open file itself nothing is lost.
#[test]
fn an_export_says_which_controls_show_their_data_no_more() {
    let controls = [control("client", &form("client"), "<w:text/>", "Ada Lovelace"), control("terms", &form("terms"), "<w:text/>", "Thirty days")];
    let mut doc = open(&form_of(&controls, FORM_DATA));
    fill(&mut doc, json!({"client": "Grace Hopper"}));
    let export = |doc: &mut DocDocument| run(doc, "file.export", json!({"format": "docx"}));
    let asked = |doc: &mut DocDocument| -> Vec<(String, Value)> {
        let requests = doc.state(0.0, 0.0, ToolMods::default(), 1.0).requests;
        requests
            .into_iter()
            .filter_map(|request| match request {
                ToolRequest::Dialog { name, params } => Some((name, params)),
                _ => None,
            })
            .collect()
    };
    let answer = export(&mut doc);
    assert!(answer.get("note").is_none() && asked(&mut doc).is_empty(), "{answer}");
    let mut again = through_a_kdoc(&doc);
    let answer = export(&mut again);
    assert_eq!(answer["note"], "The .docx does not hold the data that 1 content control showed: the text is there, and is tied to it no more.");
    assert_eq!(asked(&mut again), [("wordWithout".to_owned(), json!({"macros": false, "controls": 1}))]);
}

/// A part is found by its id, which one part the document leads to has: by nothing else is it sure
/// that the data is this control's.
#[test]
fn data_that_may_be_another_ones_is_not_written() {
    let data = "<f:form xmlns:f=\"urn:example:form\"><f:client>Ada Lovelace</f:client></f:form>";
    let text = |store: &str| main_part(&control("client", &bound(store, "/f:form[1]/f:client[1]"), "<w:text/>", "Ada Lovelace"));
    let two = |first: &str, second: &str, main: String| {
        file_with(&[
            (MAIN, main),
            (FORM, data.to_owned()),
            ("customXml/itemProps1.xml", store(first)),
            (
                "word/_rels/document.xml.rels",
                relationships(&[
                    ("rId1", "header", "header1.xml"),
                    ("rId2", "customXml", "../customXml/item1.xml"),
                    ("rId3", "customXml", "../customXml/item2.xml"),
                ]),
            ),
            ("customXml/item2.xml", data.to_owned()),
            ("customXml/_rels/item2.xml.rels", relationships(&[("rId1", "customXmlProps", "itemProps2.xml")])),
            ("customXml/itemProps2.xml", store(second)),
        ])
    };
    let change = |doc: &mut DocDocument| replace(doc, "Lovelace", "Byron");
    assert_bound_no_more(&two("{1}", "{2}", text("")), change, "client");
    assert_bound_no_more(&two(FORM_ID, FORM_ID, text(FORM_ID)), change, "client");
    // An id that another vocabulary says, and one of a part that only stands in the package.
    let other = store(FORM_ID).replace("2006/customXml", "2006/other");
    assert_bound_no_more(&file_with(&[(MAIN, text(FORM_ID)), (FORM, data.to_owned()), ("customXml/itemProps1.xml", other)]), change, "client");
    let alone = relationships(&[("rId1", "header", "header1.xml")]);
    let mut doc = open(&file_with(&[(MAIN, text(FORM_ID)), (FORM, data.to_owned()), ("word/_rels/document.xml.rels", alone)]));
    change(&mut doc);
    let saved = save(&doc);
    // (A part that nothing leads to is none of the document, and goes.)
    assert!(!is_bound(&saved[MAIN], "client") && saved.get(FORM).is_none_or(|is| is == data));
    // So it is where the other one says its id in another encoding, or says none that can be read.
    let says_it_too = two(FORM_ID, "{2}", text(FORM_ID));
    for other in
        [utf16(&store(FORM_ID)), store(FORM_ID).replace("<ds:datastoreItem", "<ds:datastoreItem note='\u{e9}'").chars().map(|c| c as u8).collect()]
    {
        assert_bound_no_more(&with_part(&says_it_too, "customXml/itemProps2.xml", &other), change, "client");
    }
    let mut doc = open(&with_part(&says_it_too, "customXml/itemProps1.xml", &utf16(&store(FORM_ID))));
    change(&mut doc);
    assert_eq!(save(&doc)[FORM], data.replace("Lovelace", "Byron"), "an id in another encoding is one");
    // With another beside it, the one that has the id is written.
    let mut doc = open(&two("{2}", FORM_ID, text(FORM_ID)));
    change(&mut doc);
    let saved = save(&doc);
    assert!(is_bound(&saved[MAIN], "client"));
    assert_eq!((saved[FORM].as_str(), &saved["customXml/item2.xml"]), (data, &data.replace("Lovelace", "Byron")));
}

/// Data that is signed, that says of itself that it is none, or that is of an encoding of its own stays
/// as it is, and so does what only looks like such a mark.
#[test]
fn data_that_says_more_of_itself_is_left() {
    let form = |more: &str, client: &str| {
        format!(
            "<f:form xmlns:f=\"urn:example:form\" xmlns:v=\"urn:v\" xmlns:i=\"http://www.w3.org/2001/XMLSchema-instance\">{client}{more}</f:form>"
        )
    };
    let text = [control("client", &self::form("client"), "<w:text/>", "Ada Lovelace")];
    let change = |doc: &mut DocDocument| replace(doc, "Lovelace", "Byron");
    let plain = "<f:client>Ada Lovelace</f:client>";
    let signature = "<Signature xmlns=\"http://www.w3.org/2000/09/xmldsig#\"><SignatureValue>x</SignatureValue></Signature>";
    assert_bound_no_more(&form_of(&text, &form(signature, plain)), change, "client");
    assert_bound_no_more(&form_of(&text, &form("", "<f:client i:nil = 'true'/>")), change, "client");
    assert_bound_no_more(&form_of(&text, &format!("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>{}", form("", plain))), change, "client");
    let data = form("<f:Signature/>", "<f:client v:nil=\"1\" f:note=' x:nil=\"1\"'>Ada Lovelace</f:client>");
    let mut doc = open(&form_of(&text, &data));
    change(&mut doc);
    let saved = save(&doc);
    assert_eq!(saved[FORM], data.replace("Lovelace", "Byron"));
    assert!(is_bound(&saved[MAIN], "client"));
}

/// A part that says it is in ASCII stays in it: another character is written by its number.
#[test]
fn data_in_ascii_stays_in_ascii() {
    let data = "<?xml version=\"1.0\" encoding=\"US-ASCII\"?><f:form xmlns:f=\"urn:example:form\"><f:client>Ada Lovelace</f:client></f:form>";
    let mut doc = open(&form_of(&[control("client", &form("client"), "<w:text/>", "Ada Lovelace")], data));
    fill(&mut doc, json!({"client": "Chlo\u{e9} & \u{5b89}"}));
    let saved = save(&doc);
    assert_eq!(saved[FORM], data.replace("Ada Lovelace", "Chlo&#233; &amp; &#23433;"));
    assert!(is_bound(&saved[MAIN], "client"));
    let mut again = open(&doc.save(Some(NAME)).unwrap());
    assert!(run(&mut again, "form.listFields", json!({})).to_string().contains("Chlo\u{e9} & \u{5b89}"));
}

/// Emptied, a control empties its data only where that was all it showed: not the formatting beside the
/// words of one with formatted text, nor the hour a date was at.
#[test]
fn an_emptied_control_takes_no_data_it_did_not_show() {
    let reset = |doc: &mut DocDocument| _ = run(doc, "form.reset", json!({}));
    let terms = [control("terms", &form("terms"), "", "Thirty days")];
    let data = |inside: &str| format!("<f:form xmlns:f=\"urn:example:form\">{inside}</f:form>");
    let formatted = data("<f:terms>&lt;pkg&gt;Thirty days, of which ten are at no cost&lt;/pkg&gt;</f:terms>");
    assert_bound_no_more(&form_of(&terms, &formatted), reset, "terms");
    assert_bound_no_more(&form_of(&terms, &formatted), |doc| fill(doc, json!({"terms": ""})), "terms");
    let date = "<w:date w:fullDate=\"2026-12-18T10:30:00Z\"><w:dateFormat w:val=\"d MMMM yyyy\"/><w:storeMappedDataAs w:val=\"dateTime\"/></w:date>";
    let day = [control("day", &form("day"), date, "18 December 2026")];
    assert_bound_no_more(&form_of(&day, &data("<f:day>2026-12-18T10:30:00</f:day>")), reset, "day");
    // What was all of it goes.
    let client = [control("client", &form("client"), "<w:text/>", "Ada Lovelace")];
    let mut doc = open(&form_of(&client, &data("<f:client>Ada Lovelace</f:client>")));
    reset(&mut doc);
    let saved = save(&doc);
    assert!(is_bound(&saved[MAIN], "client"), "{}", saved[MAIN]);
    assert_eq!(saved[FORM], data("<f:client></f:client>"));
}

/// A date control shows a day: the time its data says beside one is no less there when a day is filled in,
/// be it the day it shows or another one.
#[test]
fn a_day_filled_in_keeps_the_time_beside_it() {
    let data = |day: &str| format!("<f:form xmlns:f=\"urn:example:form\"><f:day>{day}</f:day></f:form>");
    for (full, says) in [
        ("2026-12-18T10:30:00Z", "2026-12-18T10:30:00"),
        ("2026-12-18T00:00:00Z", "2026-12-18T10:30:00"),
        ("2026-12-18T10:30:00Z", "2026-12-18T10:30:00.5+01:00"),
    ] {
        let date = format!("<w:date w:fullDate=\"{full}\"><w:dateFormat w:val=\"d MMMM yyyy\"/><w:storeMappedDataAs w:val=\"dateTime\"/></w:date>");
        let file = form_of(&[control("day", &form("day"), &date, "18 December 2026")], &data(says));
        for day in ["2026-12-18", "2027-01-05"] {
            let mut doc = open(&file);
            fill(&mut doc, json!({ "day": day }));
            let saved = save(&doc);
            assert!(is_bound(&saved[MAIN], "day"), "{day}: {}", saved[MAIN]);
            assert_eq!(saved[FORM], data(&says.replace("2026-12-18", day)));
            assert!(saved[MAIN].contains(&format!("w:fullDate=\"{}\"", full.replace("2026-12-18", day))), "{day}: {}", saved[MAIN]);
        }
    }
    // What is no day is not known to be what the control showed.
    let date = "<w:date w:fullDate=\"2026-12-18T00:00:00Z\"><w:dateFormat w:val=\"d MMMM yyyy\"/><w:storeMappedDataAs w:val=\"dateTime\"/></w:date>";
    let file = form_of(&[control("day", &form("day"), date, "18 December 2026")], &data("the third Friday"));
    assert_bound_no_more(&file, |doc| fill(doc, json!({"day": "2027-01-05"})), "day");
}

#[test]
fn a_date_filled_at_midnight_keeps_utc() {
    let data = |day: &str| format!("<f:form xmlns:f=\"urn:example:form\"><f:day>{day}T00:00:00Z</f:day></f:form>");
    let date = "<w:date w:fullDate=\"2026-12-18T00:00:00Z\"><w:dateFormat w:val=\"d MMMM yyyy\"/><w:storeMappedDataAs w:val=\"dateTime\"/></w:date>";
    let file = form_of(&[control("day", &form("day"), date, "18 December 2026")], &data("2026-12-18"));
    let mut doc = open(&file);
    fill(&mut doc, json!({ "day": "2027-01-05" }));
    let saved = save(&doc);
    assert!(is_bound(&saved[MAIN], "day"));
    assert_eq!(saved[FORM], data("2027-01-05"));
}

/// Something between the words that is elsewhere is a change of formatted text.
#[test]
fn a_thing_moved_between_the_words_is_a_change() {
    let field = "<w:fldSimple w:instr=\" PAGE \"><w:r><w:rPr><w:b/></w:rPr><w:t>1</w:t></w:r></w:fldSimple>";
    let inside = format!("{}{field}{}", run_of("Ada"), run_of("Byron"));
    let text = [format!("<w:p>{}</w:p>", inline("terms", &form("terms"), "", &inside))];
    let move_it = |doc: &mut DocDocument| {
        replace(doc, "Byron", "");
        replace(doc, "Ada", "AdaByron");
    };
    assert_bound_no_more(&form_of(&text, FORM_DATA), move_it, "terms");
}

/// The hint of a control around a row, or around a whole table, is none when words take its place.
#[test]
fn words_in_a_row_or_a_table_that_was_a_hint() {
    let cell = format!("<w:tr><w:tc><w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/></w:tcPr><w:p>{}</w:p></w:tc></w:tr>", run_of("[Goods]"));
    let table = |rows: &str| {
        format!("<w:tbl><w:tblPr><w:tblW w:w=\"4000\" w:type=\"dxa\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid>{rows}</w:tbl>")
    };
    let hint = |inside: &str| inline("goods", &form("city"), "<w:showingPlcHdr/><w:text/>", inside);
    for around in [table(&hint(&cell)), hint(&table(&cell))] {
        let mut doc = open(&form_of(&[around, "<w:p/>".to_owned()], &FORM_DATA.replace("<f:city>ber</f:city>", "<f:city/>")));
        assert!(control_of(&save(&doc)[MAIN], "goods").contains("showingPlcHdr"));
        replace(&mut doc, "[Goods]", "Stone");
        let saved = save(&doc);
        let is = control_of(&saved[MAIN], "goods");
        assert!(!is.contains("showingPlcHdr") || is.contains("showingPlcHdr w:val=\"0\""), "{is}");
        assert!(is.contains("dataBinding ") && saved[FORM].contains("<f:city>Stone</f:city>"), "{is} {}", saved[FORM]);
    }
}

/// A date is written where the whole of it is shown in the control's format, and an item of a list where
/// one alone has that name.
#[test]
fn a_value_is_written_where_it_is_told_for_sure() {
    let date = |format: &str| {
        format!("<w:date w:fullDate=\"2026-01-18T00:00:00Z\"><w:dateFormat w:val=\"{format}\"/><w:storeMappedDataAs w:val=\"dateTime\"/></w:date>")
    };
    let data = "<f:form xmlns:f=\"urn:example:form\"><f:day>2026-01-18T00:00:00</f:day><f:room>a</f:room><f:agreed>no</f:agreed></f:form>";
    let day = |format: &str, shown: &str| form_of(&[control("day", &form("day"), &date(format), shown)], data);
    // The month alone was typed over: the control still holds the old date.
    assert_bound_no_more(&day("d MMMM yyyy", "18 January 2026"), |doc| replace(doc, "January", "February"), "day");
    assert_bound_no_more(
        &day("d MMMM yyyy", "18 January 2026"),
        |doc| {
            fill(doc, json!({"day": "2026-03-18"}));
            replace(doc, "March", "April");
        },
        "day",
    );
    // A format without the day is the whole of what it shows.
    let mut doc = open(&day("MMMM yyyy", "January 2026"));
    fill(&mut doc, json!({"day": "2026-03-01"}));
    let saved = save(&doc);
    assert_eq!(saved[FORM], data.replace("2026-01-18", "2026-03-01"));
    assert!(is_bound(&saved[MAIN], "day") && saved[MAIN].contains("March 2026"));
    let room = "<w:dropDownList><w:listItem w:displayText=\"Hall\" w:value=\"a\"/><w:listItem w:displayText=\"Office\" w:value=\"b\"/><w:listItem w:displayText=\"Office\" w:value=\"c\"/></w:dropDownList>";
    assert_bound_no_more(&form_of(&[control("room", &form("room"), room, "Hall")], data), |doc| replace(doc, "Hall", "Office"), "room");
    // A check box whose data is neither yes nor no in one of the two ways, and one with words in it.
    let check = "<w14:checkbox><w14:checked w14:val=\"0\"/></w14:checkbox>";
    assert_bound_no_more(
        &form_of(&[control("agreed", &form("agreed"), check, "\u{2610}")], data),
        |doc| fill(doc, json!({"agreed": true})),
        "agreed",
    );
    let words = form_of(&[control("agreed", &form("agreed"), check, "\u{2610}")], &data.replace(">no<", ">0<"));
    assert_bound_no_more(&words, |doc| replace(doc, "\u{2610}", "as agreed"), "agreed");
}

/// Line breaks and tabs are written as they are, and a control that has them and nobody changed stays.
#[test]
fn lines_and_tabs_are_words_too() {
    let data = "<f:form xmlns:f=\"urn:example:form\"><f:client>Ada\nLovelace</f:client><f:city>One</f:city></f:form>";
    let lines = "<w:r><w:t>Ada</w:t><w:br/><w:t>Lovelace</w:t></w:r>";
    let body = [
        format!("<w:p>{}</w:p>", inline("client", &form("client"), "<w:text w:multiLine=\"1\"/>", lines)),
        control("city", &form("city"), "<w:text w:multiLine=\"1\"/>", "One"),
    ];
    let mut doc = open(&form_of(&body, data));
    fill(&mut doc, json!({"city": "First\tline\nSecond\n"}));
    let saved = save(&doc);
    assert!(is_bound(&saved[MAIN], "client") && is_bound(&saved[MAIN], "city"), "{}", saved[MAIN]);
    assert_eq!(saved[FORM], data.replace(">One<", ">First&#9;line&#10;Second&#10;<"));
    // In one around paragraphs each line is one.
    let around = inline("client", &form("client"), "<w:text w:multiLine=\"1\"/>", &format!("<w:p>{}</w:p>", run_of("One")));
    let one = "<f:form xmlns:f=\"urn:example:form\"><f:client>One</f:client></f:form>";
    let mut doc = open(&form_of(&[around, "<w:p/>".to_owned()], one));
    fill(&mut doc, json!({"client": "First\nSecond"}));
    let saved = save(&doc);
    assert!(is_bound(&saved[MAIN], "client") && saved[MAIN].contains(">First</w:t>") && saved[MAIN].contains(">Second</w:t>"), "{}", saved[MAIN]);
    assert_eq!(saved[FORM], one.replace("One", "First&#10;Second"));
    // With no file to go by, too.
    let mut doc = open(&form_of(&body, data));
    replace(&mut doc, "One", "One");
    assert!(is_bound(&save(&through_a_kdoc(&doc))[MAIN], "client"));
}

/// Words in the place of a hint are a value, however they come there.
#[test]
fn words_in_the_place_of_a_hint_are_no_hint() {
    let changes: [&dyn Fn(&mut DocDocument); 3] = [
        &|doc| replace(doc, "[Subject]", "Repairs"),
        &|doc| {
            run(doc, "edit.find", json!({"text": "[Subject]"}));
            run(doc, "text.insert", json!({"text": "Repairs"}));
        },
        &|doc| {
            run(doc, "edit.find", json!({"text": "[Subject]"}));
            run(doc, "edit.replace", json!({"replacement": "Repairs"}));
        },
    ];
    for change in changes {
        let mut doc = open(&file());
        assert!(control_of(&save(&doc)[MAIN], "subject").contains("showingPlcHdr"));
        change(&mut doc);
        let read = run(&mut doc, "form.listFields", json!({})).to_string();
        assert!(read.contains("\"Repairs\""), "{read}");
        let saved = save(&doc);
        let is = control_of(&saved[MAIN], "subject");
        assert!(!is.contains("showingPlcHdr") || is.contains("showingPlcHdr w:val=\"0\""), "{is}");
        assert!(is.contains("dataBinding ") && saved[CORE].contains(">Repairs</"), "{is} {}", saved[CORE]);
    }
}

/// What is said of the document itself is not written over by a control that nobody changed, and stays
/// where a control was filled in with something else.
#[test]
fn a_property_set_on_its_own_stays() {
    let creator = control("by", &bound(CORE_ID, "/cp:coreProperties[1]/dc:creator[1]"), "<w:text/>", "R. Lee");
    let with = file_with(&[(MAIN, main_part(&format!("{creator}{}", body())))]);
    // The author is taken out; the control says who it was.
    let mut doc = open(&with);
    run(&mut doc, "file.removeHiddenContent", json!({"remove": ["properties"]}));
    let saved = save(&doc);
    assert!(!saved[CORE].contains("R. Lee"), "{}", saved[CORE]);
    assert!(is_bound(&saved[MAIN], "by"));
    // Then filled in: the property stays out.
    replace(&mut doc, "R. Lee", "M. Lee");
    let saved = save(&doc);
    assert!(!saved[CORE].contains("Lee") && saved[MAIN].contains("M. Lee") && !is_bound(&saved[MAIN], "by"), "{}", saved[CORE]);
    // Another title, by the document's properties.
    let mut doc = open(&with);
    run(&mut doc, "file.properties", json!({"set": {"title": "Quay"}}));
    let saved = save(&doc);
    assert!(saved[CORE].contains("<dc:title>Quay</dc:title>") && is_bound(&saved[MAIN], "title"), "{}", saved[CORE]);
}

/// What was filled in before a save counts after it as well.
#[test]
fn two_controls_of_one_element_are_told_apart_after_a_save() {
    let text = [control("one", &form("client"), "<w:text/>", "Ada"), control("two", &form("client"), "<w:text/>", "Ada")];
    let data = "<f:form xmlns:f=\"urn:example:form\"><f:client>Ada</f:client></f:form>";
    let mut doc = open(&form_of(&text, data));
    fill(&mut doc, json!({"one": "Grace"}));
    let saved = save(&doc);
    doc.mark_saved();
    assert!(saved[FORM].contains("Grace") && is_bound(&saved[MAIN], "one") && is_bound(&saved[MAIN], "two"));
    fill(&mut doc, json!({"two": "Mary"}));
    let saved = save(&doc);
    doc.mark_saved();
    let main = &saved[MAIN];
    assert!(!is_bound(main, "one") && !is_bound(main, "two") && main.contains("Grace") && main.contains("Mary"), "{main}");
    let data = saved[FORM].clone();
    assert!(data.contains("Grace"), "{data}");
    // They stay so: what they are filled in with later is no matter of the data.
    fill(&mut doc, json!({"one": "Ida", "two": "Ida"}));
    let saved = save(&doc);
    assert_eq!(saved[FORM], data);
    assert!(!is_bound(&saved[MAIN], "one") && saved[MAIN].matches("Ida").count() == 2, "{}", saved[MAIN]);
}

/// Of two controls of one element that were both filled in, one whose value cannot be told speaks for
/// the element too: the data is not what the other one says alone.
#[test]
fn a_control_that_cannot_be_told_keeps_the_data_from_the_others() {
    let text = [control("one", &form("client"), "<w:text/>", "Ada"), control("two", &form("client"), "", "Ada")];
    let data = "<f:form xmlns:f=\"urn:example:form\"><f:client>Ada</f:client></f:form>";
    let both = |doc: &mut DocDocument| fill(doc, json!({"one": "Grace", "two": "Mary"}));
    for tag in ["one", "two"] {
        assert_bound_no_more(&form_of(&text, data), both, tag);
    }
}

/// Bound text with formatting is shown with that of its data: another look is a change too.
#[test]
fn another_look_of_bound_text_with_formatting_is_a_change() {
    let mut doc = open(&file());
    run(&mut doc, "edit.find", json!({"text": "Thirty"}));
    run(&mut doc, "format.italic", json!({}));
    let saved = save(&doc);
    assert!(!is_bound(&saved[MAIN], "terms"), "{}", control_of(&saved[MAIN], "terms"));
    assert_eq!(saved[FORM], FORM_DATA);
    // In one of words alone it is not.
    let mut doc = open(&file());
    run(&mut doc, "edit.find", json!({"text": "Lovelace"}));
    run(&mut doc, "format.italic", json!({}));
    assert!(is_bound(&save(&doc)[MAIN], "client"));
}

/// The one of a title that is not there is made, no second one, and nothing a file does not know.
#[test]
fn a_property_is_made_once() {
    let one = |path: &str| {
        let text = control("one", &bound(CORE_ID, path), "<w:showingPlcHdr/><w:text/>", "[One]");
        let mut doc = open(&file_with(&[(MAIN, main_part(&text))]));
        fill(&mut doc, json!({"one": "Harbour"}));
        let saved = save(&doc);
        (is_bound(&saved[MAIN], "one"), saved[CORE].clone())
    };
    let (is_bound, core) = one("/cp:coreProperties[1]/cp:category[1]");
    assert!(is_bound && core.contains(">Harbour</"), "{core}");
    for path in ["/cp:coreProperties[1]/dc:title[2]", "/cp:coreProperties[1]/cp:version[1]", "/cp:coreProperties[1]/dc:nothing[1]"] {
        let (is_bound, core) = one(path);
        assert!(!is_bound && !core.contains("Harbour"), "{path}: {core}");
    }
}
