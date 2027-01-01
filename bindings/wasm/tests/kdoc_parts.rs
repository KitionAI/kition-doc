//! Which of the package parts a Word file brought a `.kdoc` carries that is written without the editor
//! (the pictures: `kdoc_assets.rs`): those of the charts, diagrams, embedded objects and other drawings
//! the document still has, and every part it keeps without showing it. What belonged to an object that
//! was deleted is not in the file, and Undo brings it back.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use kition_doc_kit::{DocDocument, kdm_model};
use kition_kit::KitDocument;
use kition_kit::kdm::ActorId;
use serde_json::{Value, json};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const MICROSOFT: &str = "http://schemas.microsoft.com/office";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006";
/// In every part of an object that is deleted here, and of one that is not.
const GOES: &str = "goes";
const STAYS: &str = "stays";

type Parts = BTreeMap<String, Vec<u8>>;

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// A Word file being put together: its parts, and the relationships of each (`""`: the package).
#[derive(Default)]
struct Package {
    parts: Parts,
    rels: BTreeMap<String, String>,
}

impl Package {
    /// `part`, which `from` relates to as `id` by a relationship of type `kind`.
    fn part(&mut self, from: &str, id: &str, kind: &str, part: &str, bytes: impl Into<Vec<u8>>) {
        let rel = format!(r#"<Relationship Id="{id}" Type="{kind}" Target="/{part}"/>"#);
        self.rels.entry(from.into()).or_default().push_str(&rel);
        self.parts.insert(part.into(), bytes.into());
    }

    fn zip(mut self) -> Vec<u8> {
        for (from, rels) in std::mem::take(&mut self.rels) {
            let (folder, file) = from.rsplit_once('/').map_or((String::new(), from.as_str()), |(folder, file)| (format!("{folder}/"), file));
            let rels = format!(r#"<Relationships xmlns="{PACKAGE}">{rels}</Relationships>"#);
            self.parts.insert(format!("{folder}_rels/{file}.rels"), rels.into_bytes());
        }
        let types = [
            ("rels", "application/vnd.openxmlformats-package.relationships+xml"),
            ("xml", "application/xml"),
            ("png", "image/png"),
            ("bin", "application/octet-stream"),
            ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
            ("html", "text/html"),
            ("odttf", "application/vnd.openxmlformats-officedocument.obfuscatedFont"),
            ("sigs", "application/vnd.openxmlformats-package.digital-signature-origin"),
        ]
        .map(|(extension, kind)| format!(r#"<Default Extension="{extension}" ContentType="{kind}"/>"#))
        .concat();
        let main = r#"<Override PartName="/word/document.xml" ContentType="application/vnd.ms-word.document.macroEnabled.main+xml"/>"#;
        let types = format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">{types}{main}</Types>"#);
        self.parts.insert("[Content_Types].xml".into(), types.into_bytes());
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in &self.parts {
            zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
}

fn parts_of(package: &[u8]) -> Parts {
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    names
        .into_iter()
        .map(|name| {
            let mut bytes = Vec::new();
            zip.by_name(&name).unwrap().read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}

fn png(seed: u8, says: &str) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 2, image::Rgba([seed, 30, 90, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    let mut bytes = out.into_inner();
    bytes.extend_from_slice(says.as_bytes());
    bytes
}

const PNG_KIND: &str = "image";

/// An embedded object, its picture and its data, in the story `story`.
fn embedded(package: &mut Package, story: &str, n: u8, says: &str) -> String {
    package.part(story, &format!("pic{n}"), &format!("{OFFICE}/{PNG_KIND}"), &format!("word/media/object{n}.png"), png(n, says));
    package.part(story, &format!("ole{n}"), &format!("{OFFICE}/oleObject"), &format!("word/embeddings/object{n}.bin"), format!("object {n} {says}"));
    format!(
        r##"<w:r><w:object w:dxaOrig="1440" w:dyaOrig="720"><v:shape id="object{n}" type="#_x0000_t75" style="width:72pt;height:36pt" o:ole=""><v:imagedata r:id="pic{n}" o:title=""/></v:shape><o:OLEObject Type="Embed" ProgID="Package" ShapeID="object{n}" DrawAspect="Content" ObjectID="_100000000{n}" r:id="ole{n}"/></w:object></w:r>"##
    )
}

/// The graphic of a chart with its workbook and its colours.
fn chart(package: &mut Package, n: u8, says: &str) -> String {
    let part = format!("word/charts/chart{n}.xml");
    let xml = format!(
        r#"<c:chartSpace xmlns:c="{DRAWINGML}/chart" xmlns:r="{OFFICE}"><!-- {n} {says} --><c:chart><c:plotArea><c:barChart><c:ser><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:val></c:ser></c:barChart></c:plotArea></c:chart><c:externalData r:id="book"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#
    );
    package.part("word/document.xml", &format!("chart{n}"), &format!("{OFFICE}/chart"), &part, xml);
    package.part(&part, "book", &format!("{OFFICE}/package"), &format!("word/embeddings/sheet{n}.xlsx"), format!("workbook {n} {says}"));
    let colors = format!(r#"<cs:colorStyle xmlns:cs="{MICROSOFT}/drawing/2012/chartStyle" meth="cycle" id="1{n}"/><!-- {says} -->"#);
    package.part(&part, "colors", &format!("{MICROSOFT}/2011/relationships/chartColorStyle"), &format!("word/charts/colors{n}.xml"), colors);
    format!(r#"<a:graphic><a:graphicData uri="{DRAWINGML}/chart"><c:chart xmlns:c="{DRAWINGML}/chart" r:id="chart{n}"/></a:graphicData></a:graphic>"#)
}

fn inline(n: u8, width: u32, graphic: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{width}" cy="1828800"/><wp:docPr id="{n}" name="Drawing {n}"/><wp:cNvGraphicFramePr/>{graphic}</wp:inline></w:drawing></w:r>"#
    )
}

/// The runs of one of every kind of object that has parts of its own: an embedded object, a chart, a
/// diagram, a chart in a group, and two drawings filled with a picture, one with text and one without.
fn objects(package: &mut Package, n: u8, says: &str) -> String {
    let main = "word/document.xml";
    let object = embedded(package, main, n, says);
    let alone = inline(n + 10, 2_743_200, &chart(package, n, says));
    let diagram = {
        let of = |kind: &str| format!("word/diagrams/{kind}{n}.xml");
        let root = |root: &str, kids: &str| format!(r#"<dgm:{root} xmlns:dgm="{DRAWINGML}/diagram"><!-- {n} {says} -->{kids}</dgm:{root}>"#);
        let drawn = format!(
            r#"<dgm:ptLst/><dgm:cxnLst/><dgm:extLst><a:ext xmlns:a="{DRAWINGML}/main" uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="{MICROSOFT}/drawing/2008/diagram" relId="drawn{n}" minVer="{DRAWINGML}/diagram"/></a:ext></dgm:extLst>"#
        );
        for (id, kind, part, xml) in [
            ("data", "diagramData", "data", root("dataModel", &drawn)),
            ("layout", "diagramLayout", "layout", root("layoutDef", "")),
            ("style", "diagramQuickStyle", "quickStyle", root("styleDef", "")),
            ("color", "diagramColors", "colors", root("colorsDef", "")),
        ] {
            package.part(main, &format!("{id}{n}"), &format!("{OFFICE}/{kind}"), &of(part), xml);
        }
        let drawing = format!(r#"<dsp:drawing xmlns:dsp="{MICROSOFT}/drawing/2008/diagram"><!-- {n} {says} --><dsp:spTree/></dsp:drawing>"#);
        package.part(main, &format!("drawn{n}"), &format!("{MICROSOFT}/2007/relationships/diagramDrawing"), &of("drawing"), drawing);
        let ids = format!(r#"r:dm="data{n}" r:lo="layout{n}" r:qs="style{n}" r:cs="color{n}""#);
        inline(
            n + 20,
            2_743_200,
            &format!(
                r#"<a:graphic><a:graphicData uri="{DRAWINGML}/diagram"><dgm:relIds xmlns:dgm="{DRAWINGML}/diagram" {ids}/></a:graphicData></a:graphic>"#
            ),
        )
    };
    let group = {
        let chart = chart(package, n + 4, says);
        let members = format!(
            r#"<wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"/></wps:spPr><wps:bodyPr/></wps:wsp><wpg:graphicFrame><wpg:cNvPr id="{}" name="Member {n}"/><wpg:cNvFrPr/><wpg:xfrm><a:off x="914400" y="0"/><a:ext cx="2743200" cy="1371600"/></wpg:xfrm>{chart}</wpg:graphicFrame>"#,
            n + 30
        );
        inline(
            n + 40,
            3_657_600,
            &format!(
                r#"<a:graphic><a:graphicData uri="{MICROSOFT}/word/2010/wordprocessingGroup"><wpg:wgp><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="3657600" cy="1828800"/><a:chOff x="0" y="0"/><a:chExt cx="3657600" cy="1828800"/></a:xfrm></wpg:grpSpPr>{members}</wpg:wgp></a:graphicData></a:graphic>"#
            ),
        )
    };
    for (id, seed) in [("fill", 60), ("back", 80)] {
        let part = format!("word/media/{id}{n}.png");
        package.part(main, &format!("{id}{n}"), &format!("{OFFICE}/{PNG_KIND}"), &part, png(seed + n, says));
    }
    let filled =
        format!(r#"<w:r><w:pict><v:rect id="rect{n}" style="width:10pt;height:10pt"><v:fill r:id="fill{n}" type="frame"/></v:rect></w:pict></w:r>"#);
    let text = format!(
        r#"<w:r><w:pict><v:shape id="box{n}" style="width:90pt;height:30pt"><v:fill r:id="back{n}" type="frame"/><v:textbox><w:txbxContent><w:p><w:r><w:t>In a box</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r>"#
    );
    [object, alone, diagram, group, filled, text].concat()
}

/// The parts a save keeps that no object leads to, which a Word document written later has as they were.
const KEPT: [&str; 12] = [
    "customXml/item1.xml",
    "customXml/itemProps1.xml",
    "customUI/customUI.xml",
    "customUI/logo.png",
    "docProps/thumbnail.png",
    "word/glossary/document.xml",
    "word/glossary/styles.xml",
    "word/webSettings.xml",
    "word/printer.bin",
    "word/fonts/font1.odttf",
    "word/vbaProject.bin",
    "word/vbaData.xml",
];

/// A Word file with each kind of object twice, one more embedded object in its header, another file's
/// content twice, and every kind of part that is kept without being shown.
fn word_file() -> Vec<u8> {
    let mut package = Package::default();
    let main = "word/document.xml";
    let (stays, goes) = (objects(&mut package, 1, STAYS), objects(&mut package, 2, GOES));
    for (n, says) in [(1, STAYS), (2, GOES)] {
        let html = format!("<p>Another file {n} {says}</p>");
        package.part(main, &format!("chunk{n}"), &format!("{OFFICE}/aFChunk"), &format!("word/chunk{n}.html"), html);
    }
    let spaces = format!(
        r#"xmlns:w="{W}" xmlns:r="{OFFICE}" xmlns:a="{DRAWINGML}/main" xmlns:wp="{DRAWINGML}/wordprocessingDrawing" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:wps="{MICROSOFT}/word/2010/wordprocessingShape" xmlns:wpg="{MICROSOFT}/word/2010/wordprocessingGroup""#
    );
    let header = embedded(&mut package, "word/header1.xml", 3, STAYS);
    let header = format!(r#"<w:hdr {spaces}><w:p>{header}</w:p></w:hdr>"#);
    package.part(main, "header", &format!("{OFFICE}/header"), "word/header1.xml", header);
    let store = "{3F1A6C2E-0000-4000-8000-000000000001}";
    let bound = format!(
        r#"<w:p><w:sdt><w:sdtPr><w:id w:val="5"/><w:dataBinding w:xpath="/order[1]/client[1]" w:storeItemID="{store}"/><w:text/></w:sdtPr><w:sdtContent><w:r><w:t>Ada</w:t></w:r></w:sdtContent></w:sdt></w:p>"#
    );
    let text = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let body = [
        format!(r#"<w:p>{}{stays}</w:p><w:altChunk r:id="chunk1"/>{bound}"#, text("Kept ")),
        format!(r#"<w:p>{}{goes}</w:p><w:altChunk r:id="chunk2"/><w:p>{}</w:p>"#, text("Gone "), text("End")),
        r#"<w:sectPr><w:headerReference w:type="default" r:id="header"/><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#.to_owned(),
    ]
    .concat();
    let document = format!(r#"<w:document {spaces}><w:body>{body}</w:body></w:document>"#);
    package.part("", "main", &format!("{OFFICE}/officeDocument"), main, document);

    package.part(main, "item", &format!("{OFFICE}/customXml"), KEPT[0], "<order><client>Ada</client></order>");
    let about = format!(r#"<ds:datastoreItem ds:itemID="{store}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"/>"#);
    package.part(KEPT[0], "about", &format!("{OFFICE}/customXmlProps"), KEPT[1], about);
    let ui = format!(r#"<customUI xmlns="{MICROSOFT}/2006/01/customui"/>"#);
    package.part("", "ui", &format!("{MICROSOFT}/2006/relationships/ui/extensibility"), KEPT[2], ui);
    package.part(KEPT[2], "logo", &format!("{OFFICE}/{PNG_KIND}"), KEPT[3], png(200, "logo"));
    package.part("", "small", &format!("{PACKAGE}/metadata/thumbnail"), KEPT[4], png(201, "thumbnail"));
    let entry = r#"<w:docPart><w:docPartPr><w:name w:val="closing"/><w:category><w:name w:val="General"/><w:gallery w:val="docParts"/></w:category></w:docPartPr><w:docPartBody><w:p><w:r><w:t>Yours truly</w:t></w:r></w:p></w:docPartBody></w:docPart>"#;
    let glossary = format!(r#"<w:glossaryDocument xmlns:w="{W}"><w:docParts>{entry}</w:docParts></w:glossaryDocument>"#);
    package.part(main, "glossary", &format!("{OFFICE}/glossaryDocument"), KEPT[5], glossary);
    let styles = format!(r#"<w:styles xmlns:w="{W}"><w:style w:type="paragraph" w:styleId="Normal"><w:name w:val="Normal"/></w:style></w:styles>"#);
    package.part(KEPT[5], "styles", &format!("{OFFICE}/styles"), KEPT[6], styles);
    let web = format!(r#"<w:webSettings xmlns:w="{W}"><w:allowPNG/></w:webSettings>"#);
    package.part(main, "web", &format!("{OFFICE}/webSettings"), KEPT[7], web);
    package.part(main, "printer", &format!("{OFFICE}/printerSettings"), KEPT[8], "a printer's settings");
    let fonts = format!(
        r#"<w:fonts xmlns:w="{W}" xmlns:r="{OFFICE}"><w:font w:name="House Serif"><w:family w:val="roman"/><w:embedRegular r:id="font" w:fontKey="{{11111111-2222-3333-4444-555555555555}}"/></w:font></w:fonts>"#
    );
    package.part(main, "fonts", &format!("{OFFICE}/fontTable"), "word/fontTable.xml", fonts);
    package.part("word/fontTable.xml", "font", &format!("{OFFICE}/font"), KEPT[9], "an embedded font");
    package.part(main, "macros", &format!("{MICROSOFT}/2006/relationships/vbaProject"), KEPT[10], "a macro project");
    package.part(KEPT[10], "data", &format!("{MICROSOFT}/2006/relationships/wordVbaData"), KEPT[11], "<data>macros</data>");

    let people = r#"<w15:person w15:author="R. Lee"><w15:presenceInfo w15:providerId="None" w15:userId="R. Lee"/></w15:person>"#;
    let people = format!(r#"<w15:people xmlns:w15="{MICROSOFT}/word/2012/wordml">{people}</w15:people>"#);
    package.part(main, "people", &format!("{MICROSOFT}/2011/relationships/people"), "word/people.xml", people);
    let settings = format!(r#"<w:settings xmlns:w="{W}"><w:docVars><w:docVar w:name="kept" w:val="yes"/></w:docVars></w:settings>"#);
    package.part(main, "settings", &format!("{OFFICE}/settings"), "word/settings.xml", settings);
    package.part("", "signed", &format!("{PACKAGE}/digital-signature/origin"), "_xmlsignatures/origin.sigs", "");
    package.part("_xmlsignatures/origin.sigs", "one", &format!("{PACKAGE}/digital-signature/signature"), "_xmlsignatures/sig1.xml", "<Signature/>");
    package.zip()
}

/// The assets `file`, a `.kdoc`, carries, by hash.
fn assets(file: &[u8]) -> Parts {
    kdm_model::kdoc::read(file).unwrap().assets.0.into_iter().map(|(hash, bytes)| (hash, bytes.to_vec())).collect()
}

fn carried(file: &[u8]) -> BTreeSet<String> {
    assets(file).into_keys().collect()
}

/// `file`, a `.kdoc` of `doc`, with all the document has the bytes of.
fn carrying_all(doc: &DocDocument, file: &[u8]) -> Vec<u8> {
    let mut file = kdm_model::kdoc::read(file).unwrap();
    for asset in doc.assets().as_array().unwrap() {
        let reference = asset["ref"].as_str().unwrap();
        file.assets.0.insert(reference.replace("kition-asset:", ""), doc.asset_bytes(reference).into());
    }
    kdm_model::kdoc::write_carrying(&file.kdm_state(ActorId::random()).unwrap(), &file.extra, &file.assets).unwrap()
}

/// The parts of the Word document written of `file`, a `.kdoc`, opened with nothing but itself.
fn as_word(file: &[u8]) -> Parts {
    let doc = DocDocument::open("Report.kdoc", file).unwrap();
    assert!(doc.summary().ends_with("words"), "nothing it needs is missing: {}", doc.summary());
    assert_eq!(doc.lacking(&[], false)["parts"], 0);
    parts_of(&doc.copy_as("Report.docm").unwrap())
}

fn saying(what: &str, parts: &Parts) -> Vec<String> {
    parts.iter().filter(|(_, bytes)| bytes.windows(what.len()).any(|at| at == what.as_bytes())).map(|(name, _)| name.clone()).collect()
}

#[test]
fn a_kdoc_carries_no_part_of_an_object_that_was_deleted() {
    kition_doc_kit::files::serve_hosted();
    let source = word_file();
    let word = DocDocument::open("Report.docm", &source).unwrap();
    let whole = word.copy_as("Report.kdoc").unwrap();
    // With every object in its place the file carries everything, and a Word document of it has it all.
    assert_eq!(carried(&whole), carried(&carrying_all(&word, &whole)));
    let (of_source, of_whole) = (parts_of(&source), as_word(&whole));
    for part in KEPT {
        assert_eq!(of_whole.get(part), of_source.get(part), "{part}");
    }
    // Two charts of two parts more each, a diagram of five, an object, two fills and another file.
    let parts_of_objects = |says: &str| saying(says, &of_whole).into_iter().filter(|name| !name.contains("object")).count();
    assert_eq!((parts_of_objects(GOES), parts_of_objects(STAYS)), (14, 14), "{:?}", of_whole.keys());

    let kdoc = DocDocument::open("Report.kdoc", &whole).unwrap();
    for (from, mut doc) in [("a Word file", word), ("a .kdoc", kdoc)] {
        let text = kdm_model::decode("Report.docm", &source).unwrap();
        let block = |has: &str| {
            let at = text.body.iter().position(|block| block.as_para().is_some_and(|p| p.text.contains(has))).unwrap();
            json!({ "story": "body", "path": [at], "off": text.body[at].as_para().unwrap().text.find(has).unwrap() })
        };
        run(&mut doc, "select.range", json!({ "anchor": block("Gone "), "focus": block("End") }));
        run(&mut doc, "text.backspace", json!({}));
        let file = doc.copy_as("Report.kdoc").unwrap();
        let left = saying(GOES, &assets(&file));
        assert_eq!(left, Vec::<String>::new(), "{from}: of what was deleted nothing is in the file");

        // All else is, signatures too: a Word document of it is the one of a file that carries everything.
        let (all, without) = (carrying_all(&doc, &file), as_word(&file));
        let (held, mut dropped) = (carried(&file), assets(&all));
        assert!(held.iter().all(|hash| dropped.remove(hash).is_some()), "{from}");
        assert_eq!((saying(GOES, &dropped).len(), dropped.len()), (16, 16), "{from}: the parts above, the object and its picture");
        let of_all = as_word(&all);
        assert_eq!(without.keys().collect::<Vec<_>>(), of_all.keys().collect::<Vec<_>>(), "{from}");
        for (name, bytes) in &of_all {
            assert!(without[name] == *bytes, "{from}: {name} is another");
        }
        assert_eq!(saying(STAYS, &without), saying(STAYS, &of_whole), "{from}");
        assert_eq!(saying(GOES, &without), Vec::<String>::new(), "{from}");
        for part in KEPT {
            assert_eq!(without.get(part), of_source.get(part), "{from}: {part}");
        }
        let mut again = DocDocument::open("Report.kdoc", &file).unwrap();
        assert_eq!(run(&mut again, "quickPart.insert", json!({}))["parts"], json!(["closing"]), "{from}");

        // So does a copy of it, and a document made from it misses nothing either.
        let ask = kition_kit::template::InstantiateFormatParams { now: "2027-01-01T00:00:00Z".into(), ..Default::default() };
        let made = DocDocument::instantiate_format(&file, "kdoc", &ask).unwrap().bytes;
        for copy in [DocDocument::fork_file(&file, "kdoc").unwrap(), made.clone()] {
            assert_eq!(carried(&copy), carried(&file), "{from}");
        }
        assert_eq!(DocDocument::open("Report.kdoc", &made).unwrap().wanted_assets(), Vec::<String>::new(), "{from}: nor is it named");

        // Undo after the save brings the objects back, and the next file has them.
        run(&mut doc, "edit.undo", json!({}));
        let back = doc.copy_as("Report.kdoc").unwrap();
        assert_eq!(carried(&back), carried(&whole), "{from}");
        assert_eq!(saying(GOES, &as_word(&back)), saying(GOES, &of_whole), "{from}");
    }
}
