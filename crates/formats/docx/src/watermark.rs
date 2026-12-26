//! The document's watermark in a `.docx` file: art text (VML, `v:textpath`) behind the text of each
//! page, anchored in every header the document shows, which is where office programs keep one.
//!
//! A save puts it there ([`in_headers`]) and a read takes it out again ([`take`]), so that the
//! document has one watermark and its headers hold only what was written in them. Only what a save
//! would write is taken: a watermark another program made stays the art text of its headers, and is
//! written back as it was.

use std::collections::HashSet;
use std::sync::Arc;

use kition_doc_doc::para::OBJ;
use kition_doc_doc::section::HeaderSet;
use kition_doc_doc::{Block, CharProps, Document, InlineObject, ParaProps, Paragraph, PartKind, Rgb, Watermark, para_block};

use crate::xml::{self, esc};

/// What the art text is named, with its number: office programs know a watermark by it.
const NAME: &str = "PowerPlusWaterMarkObject";

/// The run around the drawing, with the names its markup uses.
const RUN: &str = concat!(
    r#"<w:r xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
    r#" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office""#,
    r#" xmlns:w10="urn:schemas-microsoft-com:office:word">"#
);

/// Plain art text, stretched to fill its shape: shape type 136.
const SHAPE_TYPE: &str = concat!(
    r##"<v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e"><v:formulas>"##,
    r##"<v:f eqn="sum #0 0 10800"/><v:f eqn="prod #0 2 1"/><v:f eqn="sum 21600 0 @1"/><v:f eqn="sum 0 0 @2"/><v:f eqn="sum 21600 0 @3"/>"##,
    r##"<v:f eqn="if @0 @3 0"/><v:f eqn="if @0 21600 @1"/><v:f eqn="if @0 0 @2"/><v:f eqn="if @0 @4 21600"/><v:f eqn="mid @5 @6"/>"##,
    r##"<v:f eqn="mid @8 @5"/><v:f eqn="mid @7 @8"/><v:f eqn="mid @6 @7"/><v:f eqn="sum @6 0 @5"/></v:formulas>"##,
    r##"<v:path textpathok="t" o:connecttype="custom" o:connectlocs="@9,0;@10,10800;@11,21600;@12,10800" o:connectangles="270,180,90,0"/>"##,
    r##"<v:textpath on="t" fitshape="t"/><v:handles><v:h position="#0,bottomRight" xrange="6629,14971"/></v:handles>"##,
    r##"<o:lock v:ext="edit" text="t" shapetype="t"/></v:shapetype>"##
);

/// A header a page of the document shows, or would show if it had one.
struct Header {
    /// The last body block of its section, which names the section ([`Document::section_mut`]).
    section: usize,
    /// Which pages it is for: every page, the section's first, the even ones ([`slots`]).
    kind: usize,
    /// Its part; `None` where neither the section nor one before it has a header of the kind.
    part: Option<u32>,
    /// No section before has a header of the kind: without this one its pages show none.
    first: bool,
    /// The section's text area, width and height in points.
    area: (f32, f32),
}

fn slots(headers: &HeaderSet) -> [Option<u32>; 3] {
    [headers.default, headers.first, headers.even]
}

fn slot(headers: &mut HeaderSet, kind: usize) -> &mut Option<u32> {
    match kind {
        0 => &mut headers.default,
        1 => &mut headers.first,
        _ => &mut headers.even,
    }
}

/// The document's headers, each once, and the ones that are missing. A section without a header of
/// a kind shows the one of the section before it.
fn headers(doc: &Document) -> Vec<Header> {
    let mut had = [false; 3];
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (section, props) in doc.sections() {
        let area = (props.text_width(), props.text_height());
        let shown = [true, props.title_page, doc.settings.even_odd_headers];
        for (kind, ((part, shown), had)) in slots(&props.headers).into_iter().zip(shown).zip(&mut had).enumerate() {
            let part = part.filter(|id| doc.parts.contains_key(id));
            let new = match part {
                Some(id) => seen.insert(id),
                None => shown && !*had,
            };
            if new {
                out.push(Header { section, kind, part, first: !*had, area });
            }
            *had |= new || part.is_some();
        }
    }
    out
}

/// The document as it is written: its watermark in each header, and a header where a page shows
/// none. `None` when it has no watermark to write.
pub(crate) fn in_headers(doc: &Document) -> Option<Document> {
    let watermark = doc.settings.watermark.as_ref()?;
    // What a file can say of it: one line of text, in one colour.
    let color = doc.palette().or(&watermark.color, Rgb(0xC0, 0xC0, 0xC0));
    let line: String = watermark.text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let written = Watermark {
        text: line.trim().to_owned(),
        font: watermark.font.chars().filter(|c| !matches!(c, '"' | ';') && !c.is_control()).collect(),
        ..watermark.clone()
    };
    if written.text.is_empty() {
        return None;
    }
    let mut out = doc.clone();
    for (number, header) in (1u32..).zip(headers(doc)) {
        let (width, height) = written.frame(header.area.0, header.area.1);
        let xml = art_text(&written, color, &format!("{width:.2}"), &format!("{height:.2}"), number);
        let id = header.part.unwrap_or_else(|| {
            let id = out.add_part(PartKind::Header, vec![para_block(blank(doc))]);
            *slot(&mut out.section_mut(header.section).headers, header.kind) = Some(id);
            id
        });
        let Some(part) = out.parts.get_mut(&id) else { continue };
        if !part.blocks.iter().any(|b| b.as_para().is_some()) {
            part.blocks.push(para_block(blank(doc)));
        }
        if let Some(p) = part.blocks.iter_mut().find_map(paragraph) {
            // It stands on the header's first line and makes it no higher.
            let size = p.runs.first().map_or(p.mark.size, |run| run.props.size);
            let _ = p.insert_object(
                0,
                InlineObject::Opaque { format: "docx".into(), xml, text: String::new() },
                &CharProps { size, ..Default::default() },
            );
        }
    }
    Some(out)
}

/// The paragraph of a header made for the watermark alone.
fn blank(doc: &Document) -> Paragraph {
    let p = Paragraph::new();
    if doc.styles.get("Header").is_some() { p.styled("Header") } else { p }
}

fn paragraph(block: &mut Arc<Block>) -> Option<&mut Paragraph> {
    match Arc::make_mut(block) {
        Block::Para(p) => Some(p),
        _ => None,
    }
}

/// The run that draws `watermark` in `color` in a box of `width` by `height` points in the middle of the text
/// area, as the `number`th of the file.
fn art_text(watermark: &Watermark, color: Rgb, width: &str, height: &str, number: u32) -> String {
    let turn = if watermark.diagonal { format!("rotation:{};", Watermark::TURN) } else { String::new() };
    let fill = if watermark.semitransparent { format!(r#"<v:fill opacity="{}"/>"#, watermark.opacity()) } else { String::new() };
    format!(
        concat!(
            r##"{run}<w:pict>{shape_type}<v:shape id="{name}{number}" o:spid="_x0000_s{spid}" type="#_x0000_t136" style="position:absolute;"##,
            r##"margin-left:0;margin-top:0;width:{width}pt;height:{height}pt;{turn}z-index:-251658752;mso-position-horizontal:center;"##,
            r##"mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" "##,
            r##"fillcolor="#{color}" stroked="f">{fill}<v:textpath style="font-family:&quot;{font}&quot;;font-size:1pt" string="{text}"/>"##,
            r##"<w10:wrap anchorx="margin" anchory="margin"/></v:shape></w:pict></w:r>"##
        ),
        run = RUN,
        shape_type = SHAPE_TYPE,
        name = NAME,
        number = number,
        spid = 2048 + u64::from(number),
        width = width,
        height = height,
        turn = turn,
        color = color.hex(),
        fill = fill,
        font = esc(&watermark.font),
        text = esc(&watermark.text),
    )
}

/// The watermark of a header's part: the first thing in it, and to the letter what a save writes in
/// a text area of `area`.
fn found(doc: &Document, part: u32, area: (f32, f32)) -> Option<Watermark> {
    let p = doc.parts.get(&part)?.blocks.iter().find_map(|b| b.as_para())?;
    let Some(InlineObject::Shape { vml: Some(kept), .. }) = p.object_at(0) else { return None };
    let pict = xml::parse(kept.xml.as_bytes()).ok()?;
    let shape = crate::read::story::vml_shape(&pict)?;
    let (path, style) = (shape.child("v:textpath")?, shape.attr("style")?);
    let size = |key: &str| style.split(';').find_map(|s| s.strip_prefix(key)?.strip_suffix("pt"));
    let (width, height) = (size("width:")?, size("height:")?);
    let color = Rgb::parse(shape.attr("fillcolor")?)?;
    let watermark = Watermark {
        text: path.attr("string")?.to_owned(),
        font: path.attr("style")?.strip_prefix("font-family:\"")?.split_once('"')?.0.to_owned(),
        color: color.into(),
        diagonal: style.contains(";rotation:"),
        semitransparent: shape.child("v:fill").is_some(),
    };
    // A file keeps lengths in twentieths of a point.
    let near = |text: &str, wanted: f32| text.parse::<f32>().is_ok_and(|v| (v - wanted).abs() < 0.5);
    let (w, h) = watermark.frame(area.0, area.1);
    let number: u32 = shape.attr("id")?.strip_prefix(NAME)?.parse().ok()?;
    let ours = xml::parse(art_text(&watermark, color, width, height, number).as_bytes()).ok()?;
    (near(width, w) && near(height, h) && ours.child("w:pict") == Some(&pict)).then_some(watermark)
}

/// Takes the watermark a save put in the headers out of them, into the document's settings. Headers
/// that do not all hold the same one, as a save writes it, stay as they are.
pub(crate) fn take(doc: &mut Document) {
    let headers = headers(doc);
    let mut watermark: Option<Watermark> = None;
    for header in &headers {
        let Some(here) = header.part.and_then(|id| found(doc, id, header.area)) else { return };
        if watermark.as_ref().is_some_and(|w| *w != here) {
            return;
        }
        watermark = Some(here);
    }
    if watermark.is_none() {
        return;
    }
    doc.settings.watermark = watermark;
    let blank = blank(doc);
    for Header { section, kind, part, first, .. } in headers {
        let Some(id) = part else { continue };
        let Some(blocks) = doc.parts.get_mut(&id).map(|part| &mut part.blocks) else { continue };
        let alone = blocks.len() == 1;
        let Some(p) = blocks.iter_mut().find_map(paragraph) else { continue };
        let story = if let Some(InlineObject::Shape { story, .. }) = p.object_at(0) { *story } else { None };
        let _ = p.delete(0, OBJ.len_utf8());
        // A header made for the watermark alone goes with it: no page shows another in its place. A
        // save gives its paragraph an id when the document's have ids.
        let props = ParaProps { para_id: None, ..p.props.clone() };
        let made = alone && first && p.text.is_empty() && props == blank.props && p.mark.is_empty();
        if let Some(story) = story {
            doc.parts.remove(&story);
        }
        if made && doc.sections().iter().flat_map(|(_, s)| slots(&s.headers)).filter(|slot| *slot == Some(id)).count() == 1 {
            *slot(&mut doc.section_mut(section).headers, kind) = None;
            doc.parts.remove(&id);
        }
    }
}
