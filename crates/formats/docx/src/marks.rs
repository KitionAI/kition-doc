//! What a `.docx` says of its content that the document model does not hold, kept with that
//! content as a [`Wrapper`] ([`WrapperKind`] says which) and written back in its place: a phonetic
//! guide over its base text, a hyperlink's tip, a form field's data, the address of a linked
//! picture, a tracked row or cell, a section's note options.

use kition_doc_doc::{Wrapper, WrapperKind};

use crate::xml::{self, El, MAX_DEPTH, NAMESPACES, Node, OTHER_NAMESPACES};

/// Limit for markup kept with an object, apart from the code of a range field.
const MAX_MARK_XML: usize = 1024 * 1024;

/// The element holding the relationships a kept run's markup uses (`rel:Relationship`s, targets
/// as part names), first in the run.
pub(crate) const RELATIONSHIPS: &str = "rel:Relationships";

/// `e` as standalone XML, declaring only the prefixes it uses. `None` when empty or too long.
pub(crate) fn markup(e: &El) -> Option<String> {
    markup_up_to(e, MAX_MARK_XML)
}

pub(crate) fn markup_up_to(e: &El, limit: usize) -> Option<String> {
    let body = e.to_xml();
    let rest = body.get(1 + e.name.len()..).filter(|_| !body.is_empty())?;
    let mut used = Vec::new();
    prefixes(e, &mut used, 0);
    let mut out = format!("<{}", e.name);
    for (prefix, uri) in NAMESPACES.iter().chain(OTHER_NAMESPACES).filter(|(p, _)| *p != "xml" && used.contains(p)) {
        out.push_str(&format!(" xmlns:{prefix}=\"{}\"", xml::esc(uri)));
    }
    out.push_str(rest);
    (out.len() <= limit).then_some(out)
}

/// The prefixes `e` uses, each once.
pub(crate) fn prefixes(e: &El, out: &mut Vec<&'static str>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for name in std::iter::once(&e.name).chain(e.attrs.iter().map(|(k, _)| k)) {
        let prefix = name.split_once(':').map_or("", |(p, _)| p);
        if let Some((known, _)) = NAMESPACES.iter().chain(OTHER_NAMESPACES).find(|(p, _)| *p == prefix)
            && !out.contains(known)
        {
            out.push(known);
        }
    }
    e.els().for_each(|c| prefixes(c, out, depth + 1));
}

/// Whether `e` can be written back whole: every element and attribute in a namespace with a prefix
/// of ours, and no relationship (which would not travel with it).
pub(crate) fn plain(e: &El) -> bool {
    fn go(e: &El, depth: usize) -> bool {
        depth <= MAX_DEPTH
            && !e.name.starts_with("?:")
            && e.attrs.iter().all(|(k, _)| !k.starts_with("r:") && !k.starts_with("?:"))
            && e.els().all(|c| go(c, depth + 1))
    }
    go(e, 0)
}

/// An element named `name` with `attrs` and `kids`.
pub(crate) fn element(name: &str, attrs: &[(&str, &str)], kids: Vec<El>) -> El {
    El {
        name: name.into(),
        attrs: attrs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect(),
        kids: kids.into_iter().map(Node::El).collect(),
    }
}

/// The wrapper of `kind` among `wrappers`, parsed.
pub(crate) fn find(wrappers: &[Wrapper], kind: WrapperKind) -> Option<El> {
    let w = wrappers.iter().find(|w| w.kind() == kind)?;
    xml::parse(w.xml.as_bytes()).ok()
}

/// The id of the wrapper of `kind` among `wrappers`.
pub(crate) fn id_of(wrappers: &[Wrapper], kind: WrapperKind) -> Option<u32> {
    wrappers.iter().find(|w| w.kind() == kind).map(|w| w.id)
}

/// The markup kept with the field starting here ([`WrapperKind::Field`]) while it still is that of
/// a field with the code `instr`.
pub(crate) enum FieldMark {
    /// What the field's start holds beside its type (`w:ffData`, `w:fldData`), as XML.
    Start(String),
    /// The field from its start to the end of its code, one element a run, those of the fields nested in
    /// it too; before one that has not the field's formatting its own (`w:rPr`).
    Code(Vec<El>),
}

pub(crate) fn field_mark(wrappers: &[Wrapper], instr: &str) -> Option<FieldMark> {
    let e = find(wrappers, WrapperKind::Field)?;
    if e.name == "w:fldChar" {
        return Some(FieldMark::Start(e.els().map(El::to_xml).collect()));
    }
    let els: Vec<El> = e.els().cloned().collect();
    (field_code(&els).trim() == instr.trim()).then_some(FieldMark::Code(els))
}

/// The code of a field written as `els`, from its start on: its own instruction text, a field
/// nested in it standing for its cached result.
fn field_code(els: &[El]) -> String {
    let (mut code, mut depth, mut result) = (String::new(), 0usize, false);
    for e in els {
        match (e.name.as_str(), e.attr("w:fldCharType")) {
            ("w:fldChar", Some("begin")) => (depth, result) = (depth + 1, false),
            ("w:fldChar", Some("separate")) => result = true,
            ("w:fldChar", Some("end")) => (depth, result) = (depth.saturating_sub(1), false),
            ("w:instrText", _) if depth == 1 => code.push_str(&e.text()),
            ("w:t", _) if depth == 2 && result => code.push_str(&e.text()),
            _ => {}
        }
    }
    code
}

/// What `ruby` (`w:ruby`) says over its base text: the guide and its properties.
pub(crate) fn ruby(ruby: &El) -> Option<El> {
    ruby.child("w:rt")?;
    let kids: Vec<El> = ruby.els().filter(|e| matches!(e.name.as_str(), "w:rubyPr" | "w:rt") && plain(e)).cloned().collect();
    Some(element("w:ruby", &[], kids))
}

/// What a hyperlink says beside its address `link`.
const LINK_ATTRS: [&str; 3] = ["w:tgtFrame", "w:tooltip", "w:docLocation"];

/// What `link` (`w:hyperlink`, to `address`) says beside its address. `None` when nothing.
pub(crate) fn hyperlink(link: &El, address: &str) -> Option<El> {
    let says: Vec<(&str, &str)> = LINK_ATTRS.iter().filter_map(|a| link.attr(a).filter(|v| !v.is_empty()).map(|v| (*a, v))).collect();
    if says.is_empty() {
        return None;
    }
    let mut attrs = vec![("r:id", address)];
    attrs.extend(says);
    Some(element("w:hyperlink", &attrs, Vec::new()))
}

/// What the hyperlink to `address` said beside it, among `wrappers`: its attributes, and the id
/// of the wrapper that keeps them.
pub(crate) fn link_attrs(wrappers: &[Wrapper], address: &str) -> (Option<u32>, Vec<(&'static str, String)>) {
    let Some(link) = find(wrappers, WrapperKind::Link).filter(|e| e.attr("r:id") == Some(address)) else { return (None, Vec::new()) };
    let attrs = LINK_ATTRS.iter().filter_map(|a| link.attr(a).map(|v| (*a, v.to_string()))).collect();
    (id_of(wrappers, WrapperKind::Link), attrs)
}

/// The address the picture `media` is linked to, among `wrappers`.
pub(crate) fn picture_link(wrappers: &[Wrapper], media: &str) -> Option<String> {
    let blips = wrappers.iter().filter(|w| w.kind() == WrapperKind::Picture).filter_map(|w| xml::parse(w.xml.as_bytes()).ok());
    blips.filter(|e| e.attr("r:embed") == Some(media)).find_map(|e| e.attr("r:link").map(str::to_string))
}

/// `w:sectPr` in schema order (`CT_SectPr`), after the header and footer references.
const SECTION_ORDER: [&str; 19] = [
    "w:footnotePr",
    "w:endnotePr",
    "w:type",
    "w:pgSz",
    "w:pgMar",
    "w:paperSrc",
    "w:pgBorders",
    "w:lnNumType",
    "w:pgNumType",
    "w:cols",
    "w:formProt",
    "w:vAlign",
    "w:noEndnote",
    "w:titlePg",
    "w:textDirection",
    "w:bidi",
    "w:rtlGutter",
    "w:docGrid",
    "w:sectPrChange",
];

/// The section settings the model does not hold, or not all of.
const SECTION_KEPT: [&str; 6] = ["w:footnotePr", "w:endnotePr", "w:paperSrc", "w:formProt", "w:noEndnote", "w:rtlGutter"];

/// Element `e` of a section without what the model holds of it. `None` when it holds all of it.
fn section_kept(e: &El) -> Option<El> {
    match e.name.as_str() {
        _ if !plain(e) => None,
        "w:footnotePr" | "w:endnotePr" => crate::settings::section_note_options(e),
        name => SECTION_KEPT.contains(&name).then(|| e.clone()),
    }
}

/// What a section says in `sectpr` that the model does not hold, as a `w:sectPr`. `None` when nothing.
pub(crate) fn section(sectpr: &El) -> Option<El> {
    let kept: Vec<El> = sectpr.els().filter_map(section_kept).collect();
    (!kept.is_empty()).then(|| element("w:sectPr", &[], kept))
}

/// `written` (a section's settings as XML, the references left out) with what `kept`
/// ([`section`]) holds, each in its place.
pub(crate) fn merge_section(written: &str, kept: &El) -> String {
    let declared: String = xml::body_ns().iter().filter(|(k, _)| k.starts_with("xmlns:")).map(|(k, v)| format!(" {k}=\"{}\"", xml::esc(v))).collect();
    let Ok(root) = xml::parse(format!("<w:sectPr{declared}>{written}</w:sectPr>").as_bytes()) else { return written.to_string() };
    let rank = |e: &El| SECTION_ORDER.iter().position(|n| *n == e.name).unwrap_or(SECTION_ORDER.len());
    let mut els: Vec<El> = root.els().cloned().collect();
    for e in kept.els().filter_map(section_kept) {
        match els.iter_mut().find(|w| w.name == e.name) {
            Some(written) => *written = crate::settings::merge_section_note_options(written, &e),
            None => els.push(e),
        }
    }
    els.sort_by_key(rank);
    els.iter().map(El::to_xml).collect()
}
