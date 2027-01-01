//! OPC package access: bounded zip reading, relationships, part names.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};

use crate::DocxError;
use crate::xml::{self, El};

/// Largest single part we decompress.
pub const MAX_PART: u64 = 256 * 1024 * 1024;
/// Largest total of all decompressed parts.
pub const MAX_TOTAL: u64 = 512 * 1024 * 1024;
/// Most zip entries we look at.
pub const MAX_ENTRIES: usize = 20_000;

/// Relationship type suffixes (after `.../relationships/`).
pub mod rt {
    pub const OFFICE_DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
    pub const CORE: &str = "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
    pub const APP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties";
    pub const CUSTOM: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties";
    pub const STYLES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
    pub const NUMBERING: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering";
    pub const SETTINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings";
    pub const THEME: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";
    pub const FONT_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable";
    pub const FOOTNOTES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes";
    pub const ENDNOTES: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/endnotes";
    pub const COMMENTS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
    pub const COMMENTS_EX: &str = "http://schemas.microsoft.com/office/2011/relationships/commentsExtended";
    pub const COMMENTS_IDS: &str = "http://schemas.microsoft.com/office/2016/09/relationships/commentsIds";
    pub const COMMENTS_EXTENSIBLE: &str = "http://schemas.microsoft.com/office/2018/08/relationships/commentsExtensible";
    pub const PEOPLE: &str = "http://schemas.microsoft.com/office/2011/relationships/people";
    pub const HEADER: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header";
    pub const FOOTER: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer";
    pub const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
    pub const HYPERLINK: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
    pub const VBA_PROJECT: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
    pub const CHART: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";
    pub const THEME_OVERRIDE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/themeOverride";
    pub const DIAGRAM_DATA: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramData";
    pub const DIAGRAM_DRAWING: &str = "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing";
    pub const DIAGRAM_LAYOUT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramLayout";
}

/// `Document::passthrough` key for the font table (`w:fonts`: the panose numbers, character sets,
/// pitches and alternate names Word substitutes missing fonts by), kept verbatim.
pub const FONT_TABLE_PART: &str = "word/fontTable.xml";

pub use kition_doc_doc::SETTINGS_KEPT;

/// `Document::passthrough` key for the people part (`w15:people`: the comment and revision
/// authors' sign-in identities), kept verbatim.
pub const PEOPLE_PART: &str = "word/people.xml";

/// `Document::passthrough` key for the theme part a file had, written back verbatim while the
/// document's theme (name, colours, fonts) is still what it says; otherwise a theme is written from
/// the document's settings.
pub const THEME_PART: &str = "word/theme/theme1.xml";

/// `Document::passthrough` key for the styles part's `w:latentStyles` (the built-in styles Word
/// lists, hides or locks before they are used), kept verbatim. Not a package part.
pub const LATENT_STYLES: &str = "kition-doc:styles.latentStyles";

/// `Document::passthrough` key for the styles a file had (`w:style` elements), kept as their XML
/// with a digest of what the writer writes for the style as read: a style is written back as the
/// file had it (table style regions, `w14` effects, flags the model does not hold) while the writer
/// would still write it the same; an edited style is written from the model. [`kept_records`]
/// format. Not a package part.
pub const STYLES_KEPT: &str = "kition-doc:styles.kept";

/// `Document::passthrough` key for what the file says of its last section that the model does not
/// hold ([`crate::marks::section`]), kept as its XML; an earlier section's goes with the paragraph
/// that ends it. Not a package part.
pub const SECTION_KEPT: &str = "kition-doc:section.kept";

/// Most bytes of kept markup records under one passthrough key.
pub const MAX_KEPT_RECORDS: usize = 32 * 1024 * 1024;

/// FNV-1a of `s`: tells whether what the writer would write for an object is still what it wrote
/// for the object as read.
pub fn digest(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Records of kept markup with digests, as stored: `{digest:016x} {len}\n{xml}` each.
pub fn kept_records_to_bytes(records: &[(u64, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (d, xml) in records {
        out.extend_from_slice(format!("{d:016x} {}\n", xml.len()).as_bytes());
        out.extend_from_slice(xml.as_bytes());
    }
    out
}

/// The records of [`kept_records_to_bytes`]; stops at the first malformed one.
pub fn kept_records(bytes: &[u8]) -> Vec<(u64, &str)> {
    let mut out = Vec::new();
    let mut rest = bytes.get(..bytes.len().min(MAX_KEPT_RECORDS)).unwrap_or_default();
    while !rest.is_empty() {
        let Some(nl) = rest.iter().position(|b| *b == b'\n') else { break };
        let Some(head) = rest.get(..nl).and_then(|h| std::str::from_utf8(h).ok()) else { break };
        let Some((d, len)) = head.split_once(' ') else { break };
        let (Ok(d), Ok(len)) = (u64::from_str_radix(d, 16), len.parse::<usize>()) else { break };
        let Some(xml) = nl.checked_add(1).and_then(|start| Some((start, start.checked_add(len)?))).and_then(|(a, b)| rest.get(a..b)) else { break };
        let Ok(xml) = std::str::from_utf8(xml) else { break };
        out.push((d, xml));
        rest = rest.get(nl + 1 + len..).unwrap_or_default();
    }
    out
}

/// The target of a kept object's relationship that names the object's own picture (a VML
/// picture's `v:imagedata`): written as a relationship to the media file the writer writes for that
/// picture, so the image is not carried twice. Not a package part.
pub const OWN_MEDIA: &str = "kition-doc:media";

/// `Document::passthrough` key for a macro project, kept as opaque bytes (never parsed or run).
pub const VBA_PROJECT_PART: &str = "word/vbaProject.bin";
/// `Document::passthrough` key listing the parts the project relates to (VBA data, signatures…),
/// one `relationship type \t part name \t content type` line each; each part's bytes are kept
/// under its part name. Not a package part: Kition Doc's own bookkeeping.
pub const VBA_RELATED: &str = "kition-doc:vbaProject.related";
/// Most parts we carry along with a macro project.
pub const MAX_VBA_RELATED: usize = 64;

/// `Document::passthrough` key listing the parts that objects read from a file refer to (charts,
/// smart graphics, OLE objects: see `kition_doc_doc::graphic::Embedded`), with their content
/// types and own relationships, as [`EmbeddedManifest`] lines. Each part's bytes are kept under its
/// part name. Not a package part: Kition Doc's own bookkeeping.
pub const EMBEDDED_PARTS: &str = "kition-doc:embedded.parts";
/// `Document::passthrough` key listing the parts a file had that the writer does not write
/// (custom XML data, a glossary of building blocks, web settings, a thumbnail, add-in parts…),
/// each kept with the parts it reaches in the [`EMBEDDED_PARTS`] manifest and written back byte
/// for byte: one `source \t relationship type \t part` line each, `source` being `/` for the
/// package and `word/document.xml` for the main document (the parts that relate to it). Not a
/// package part: Kition Doc's own bookkeeping.
pub const KEPT_PARTS: &str = "kition-doc:package.kept";

/// The relationship types of the package and of the main document whose parts the writer writes
/// itself (or keeps through another record): every other part a file relates to is kept as it was
/// ([`KEPT_PARTS`]).
pub const WRITTEN_RELS: &[&str] = &[
    rt::OFFICE_DOC,
    rt::CORE,
    rt::APP,
    rt::CUSTOM,
    rt::STYLES,
    rt::NUMBERING,
    rt::SETTINGS,
    rt::THEME,
    rt::FONT_TABLE,
    rt::FOOTNOTES,
    rt::ENDNOTES,
    rt::COMMENTS,
    rt::COMMENTS_EX,
    rt::COMMENTS_IDS,
    rt::COMMENTS_EXTENSIBLE,
    rt::PEOPLE,
    rt::HEADER,
    rt::FOOTER,
    rt::IMAGE,
    rt::HYPERLINK,
    rt::VBA_PROJECT,
    rt::CHART,
    rt::DIAGRAM_DATA,
    rt::DIAGRAM_DRAWING,
    rt::DIAGRAM_LAYOUT,
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramQuickStyle",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/diagramColors",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/package",
];

/// Most parts we carry along for a file's embedded objects.
pub const MAX_EMBEDDED_PARTS: usize = 4096;
/// Most relationships we keep for one such part.
pub const MAX_EMBEDDED_RELS: usize = 1024;
/// Longest markup we keep for one embedded object.
pub const MAX_EMBEDDED_XML: usize = 1024 * 1024;

/// One part an embedded object needs: its content type and its own relationships (internal
/// targets are part names).
#[derive(Clone, Debug, Default)]
pub struct EmbeddedPart {
    pub content_type: String,
    pub rels: Vec<Rel>,
}

/// The parts kept for embedded objects, by part name (see [`EMBEDDED_PARTS`]). Stored as text:
/// `P\tpart\tcontent type` per part, then `R\tpart\tid\ttype\ttarget\tI|E` per relationship of
/// that part (`E`: `target` is an external URL).
#[derive(Clone, Debug, Default)]
pub struct EmbeddedManifest {
    pub parts: BTreeMap<String, EmbeddedPart>,
}

/// Can `s` be a field of a manifest line?
pub fn manifest_field_ok(s: &str) -> bool {
    !s.is_empty() && !s.contains(['\t', '\r', '\n'])
}

impl EmbeddedManifest {
    pub fn parse(bytes: &[u8]) -> EmbeddedManifest {
        let mut m = EmbeddedManifest::default();
        for line in String::from_utf8_lossy(bytes).lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f.as_slice() {
                ["P", part, ct] if m.parts.len() < MAX_EMBEDDED_PARTS => {
                    m.parts.entry((*part).to_string()).or_insert_with(|| EmbeddedPart { content_type: (*ct).to_string(), rels: Vec::new() });
                }
                ["R", part, id, kind, target, mode] => {
                    if let Some(p) = m.parts.get_mut(*part)
                        && p.rels.len() < MAX_EMBEDDED_RELS
                        && !p.rels.iter().any(|r| r.id == *id)
                    {
                        p.rels.push(Rel { id: (*id).to_string(), kind: (*kind).to_string(), target: (*target).to_string(), external: *mode == "E" });
                    }
                }
                _ => {}
            }
        }
        m
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = String::new();
        for (part, p) in &self.parts {
            if !manifest_field_ok(part) || !manifest_field_ok(&p.content_type) {
                continue;
            }
            s.push_str(&format!("P\t{part}\t{}\n", p.content_type));
        }
        for (part, p) in &self.parts {
            for r in p.rels.iter().filter(|r| [&r.id, &r.kind, &r.target].iter().all(|f| manifest_field_ok(f))) {
                s.push_str(&format!("R\t{part}\t{}\t{}\t{}\t{}\n", r.id, r.kind, r.target, if r.external { "E" } else { "I" }));
            }
        }
        s.into_bytes()
    }
}

/// Does relationship type `t` end with `suffix` (ignoring the transitional/strict prefix)?
pub fn rel_is(t: &str, full: &str) -> bool {
    let tail = |s: &str| s.rsplit('/').next().unwrap_or(s).to_string();
    t == full || tail(t) == tail(full)
}

/// The decompressed parts of a package (bounded).
pub struct Package {
    files: BTreeMap<String, Vec<u8>>,
    /// The entries that do not come out whole (a damaged file), and why.
    damaged: BTreeMap<String, String>,
}

impl Package {
    /// A package of these parts, its relationships and content types among them.
    pub(crate) fn of(files: BTreeMap<String, Vec<u8>>) -> Package {
        Package { files, damaged: BTreeMap::new() }
    }

    pub fn open(bytes: &[u8]) -> Result<Package, DocxError> {
        Package::open_limited(bytes, MAX_PART, MAX_TOTAL)
    }

    pub fn open_limited(bytes: &[u8], max_part: u64, max_total: u64) -> Result<Package, DocxError> {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| DocxError::Zip(e.to_string()))?;
        if zip.len() > MAX_ENTRIES {
            return Err(DocxError::Limit(format!("{} zip entries", zip.len())));
        }
        let mut files = BTreeMap::new();
        // An entry that does not come out whole is a part the file has and the document will not:
        // what reads it says whether the document can do without ([`Package::damaged`]).
        let mut damaged = BTreeMap::new();
        let mut total: u64 = 0;
        for i in 0..zip.len() {
            let entry = zip.name_for_index(i).unwrap_or_default().trim_start_matches('/').to_string();
            let mut f = match zip.by_index(i) {
                Ok(f) => f,
                Err(e) => {
                    damaged.insert(entry, e.to_string());
                    continue;
                }
            };
            if f.is_dir() {
                continue;
            }
            let name = f.name().trim_start_matches('/').to_string();
            if f.size() > max_part {
                return Err(DocxError::Limit(format!("part {name} declares {} bytes", f.size())));
            }
            let room = max_part.min(max_total.saturating_sub(total));
            let mut buf = Vec::with_capacity(f.size().min(16 * 1024 * 1024) as usize);
            let read = (&mut f).take(room + 1).read_to_end(&mut buf);
            if buf.len() as u64 > room {
                return Err(DocxError::Limit(format!("part {name} decompresses past the size limit")));
            }
            total = total.saturating_add(buf.len() as u64);
            match read {
                Ok(_) => {
                    files.insert(name, buf);
                }
                Err(e) => {
                    damaged.insert(name, e.to_string());
                }
            }
        }
        Ok(Package { files, damaged })
    }

    /// The parts the file has whose bytes are damaged.
    pub fn damaged(&self) -> impl Iterator<Item = &str> {
        self.damaged.keys().map(String::as_str)
    }

    /// Part bytes by name (leading `/` ignored; case-insensitive fallback).
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        let n = name.trim_start_matches('/');
        if let Some(v) = self.files.get(n) {
            return Some(v);
        }
        self.files.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.as_slice())
    }

    /// The part `name`, parsed: `None` when the file has none, an error naming it when its bytes
    /// are damaged.
    pub fn xml(&self, name: &str) -> Result<Option<El>, DocxError> {
        if let Some(b) = self.get(name) {
            return xml::parse(b).map(Some);
        }
        let name = name.trim_start_matches('/');
        match self.damaged.iter().find(|(part, _)| part.eq_ignore_ascii_case(name)) {
            Some((part, why)) => Err(DocxError::Unreadable { part: part.clone(), why: why.clone() }),
            None => Ok(None),
        }
    }

    /// The package's own bookkeeping that is not well-formed: its parts' relationships and content
    /// types. What only these name is not found, as if the file did not have it.
    pub fn malformed_records(&self) -> impl Iterator<Item = &str> {
        let records = self.files.iter().filter(|(name, _)| {
            let lower = name.to_ascii_lowercase();
            lower.ends_with(".rels") || lower == "[content_types].xml"
        });
        records.filter(|(_, bytes)| xml::parse(bytes).is_err()).map(|(name, _)| name.as_str())
    }

    /// Relationships of `part` (from [`rels_part`]).
    pub fn rels(&self, part: &str) -> Rels {
        let path = rels_part(part);
        match self.xml(&path) {
            Ok(Some(root)) => Rels::of(&root, part),
            Ok(None) => Rels::default(),
            Err(e) => {
                log::warn!("docx: ignoring unreadable relationships {path}: {e}");
                Rels::default()
            }
        }
    }
}

/// `[Content_Types].xml`: Override by part name, then Default by extension (both case-insensitive).
#[derive(Default)]
pub struct ContentTypes {
    overrides: HashMap<String, String>,
    defaults: HashMap<String, String>,
}

impl ContentTypes {
    pub fn read(pkg: &Package) -> ContentTypes {
        let mut ct = ContentTypes::default();
        let root = match pkg.xml("[Content_Types].xml") {
            Ok(Some(root)) => root,
            Ok(None) => return ct,
            Err(e) => {
                log::warn!("docx: ignoring unreadable [Content_Types].xml: {e}");
                return ct;
            }
        };
        for e in root.els() {
            let (Some(key), Some(t)) = (e.attr("PartName").or_else(|| e.attr("Extension")), e.attr("ContentType")) else { continue };
            let map = if e.local() == "Override" { &mut ct.overrides } else { &mut ct.defaults };
            map.entry(key.trim_start_matches('/').to_ascii_lowercase()).or_insert_with(|| t.to_string());
        }
        ct
    }

    /// Content type of `part` (a package path without the leading `/`).
    pub fn of(&self, part: &str) -> Option<&str> {
        let part = part.trim_start_matches('/').to_ascii_lowercase();
        if let Some(t) = self.overrides.get(&part) {
            return Some(t);
        }
        let ext = part.rsplit_once('.').map(|(_, e)| e)?;
        self.defaults.get(ext).map(String::as_str)
    }
}

#[derive(Clone, Debug)]
pub struct Rel {
    pub id: String,
    pub kind: String,
    /// Package path (internal) or URL (external).
    pub target: String,
    pub external: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Rels {
    pub list: Vec<Rel>,
}

impl Rels {
    /// Those `root`, a part with relationships, gives the part `part`.
    pub fn of(root: &El, part: &str) -> Rels {
        let (dir, _) = split_dir(part);
        let mut rels = Rels::default();
        for r in root.els().filter(|e| e.local() == "Relationship") {
            let (Some(id), Some(target)) = (r.attr("Id"), r.attr("Target")) else { continue };
            let external = r.attr("TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External"));
            let resolved = if external { target.to_string() } else { resolve(dir, target) };
            rels.list.push(Rel { id: id.to_string(), kind: r.attr("Type").unwrap_or("").to_string(), target: resolved, external });
        }
        rels
    }

    pub fn by_id(&self, id: &str) -> Option<&Rel> {
        self.list.iter().find(|r| r.id == id)
    }
    pub fn by_type(&self, full: &str) -> Option<&Rel> {
        self.list.iter().find(|r| rel_is(&r.kind, full))
    }
}

fn split_dir(part: &str) -> (&str, &str) {
    let p = part.trim_start_matches('/');
    match p.rfind('/') {
        Some(i) => (p.get(..i).unwrap_or(""), p.get(i + 1..).unwrap_or(p)),
        None => ("", p),
    }
}

/// The part that holds the relationships of `part`: `dir/_rels/name.rels`.
pub fn rels_part(part: &str) -> String {
    let (dir, file) = split_dir(part);
    if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") }
}

/// Resolve a relative target against a source directory into a package path.
pub fn resolve(dir: &str, target: &str) -> String {
    let target = target.split('#').next().unwrap_or(target);
    let mut parts: Vec<&str> = if target.starts_with('/') { Vec::new() } else { dir.split('/').filter(|s| !s.is_empty()).collect() };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// The relative reference from part `from` to part `to` (both package paths), as a
/// relationship target: `word/document.xml` → `word/charts/chart1.xml` is `charts/chart1.xml`.
pub fn relative(from: &str, to: &str) -> String {
    let from_dir: Vec<&str> = from.split('/').filter(|s| !s.is_empty()).collect();
    let from_dir = from_dir.get(..from_dir.len().saturating_sub(1)).unwrap_or(&[]);
    let to: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let to_dir = to.get(..to.len().saturating_sub(1)).unwrap_or(&[]);
    let common = from_dir.iter().zip(to_dir).take_while(|(a, b)| a == b).count();
    let mut out: Vec<&str> = vec![".."; from_dir.len() - common];
    out.extend(to.get(common..).unwrap_or(&[]));
    let s = out.join("/");
    // A relative reference whose first segment has a colon would read as a URI scheme.
    if s.split('/').next().is_some_and(|seg| seg.contains(':')) { format!("./{s}") } else { s }
}

/// Refuses to write a package [`Package::open`] would not read again: one with a part (or all its
/// parts together) larger than it unpacks, or with more parts than it looks at.
pub fn readable<'a>(parts: impl Iterator<Item = (&'a str, usize)>) -> Result<(), DocxError> {
    readable_within(parts, MAX_PART, MAX_TOTAL)
}

fn readable_within<'a>(parts: impl Iterator<Item = (&'a str, usize)>, max_part: u64, max_total: u64) -> Result<(), DocxError> {
    let too_large = |what: String, limit: u64| DocxError::TooLarge { what, limit: limit / (1024 * 1024) };
    let (mut count, mut total) = (0usize, 0u64);
    for (name, size) in parts {
        let size = size as u64;
        if size > max_part {
            return Err(too_large(format!("its part {name}"), max_part));
        }
        count += 1;
        total = total.saturating_add(size);
    }
    if total > max_total {
        return Err(too_large("it".to_owned(), max_total));
    }
    if count > MAX_ENTRIES {
        return Err(DocxError::Limit(format!(
            "a file of {count} parts could not be read again, so none was written. Divide the document into smaller files."
        )));
    }
    Ok(())
}

/// Check the final parts, after any markup and data kept from the original file have been put back. Each
/// says whether it is as it was in that file, which was opened with it.
pub fn check_parts<'a>(parts: impl Iterator<Item = (&'a str, &'a [u8], bool)>) -> Result<(), DocxError> {
    let parts: Vec<_> = parts.collect();
    readable(parts.iter().map(|&(name, bytes, _)| (name, bytes.len())))?;
    for (name, bytes, _) in parts.into_iter().filter(|(.., as_it_was)| !as_it_was) {
        if let Err(why) = xml::check_limits(bytes) {
            return Err(DocxError::Limit(format!(
                "the part {name} could not be opened again ({why}), so no file was written. Divide the document or simplify its layout."
            )));
        }
    }
    Ok(())
}

/// Build a zip from (name, bytes) entries. Refused when it could not be read again ([`check_parts`]).
pub fn zip_entries(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, DocxError> {
    check_parts(entries.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice(), false)))?;
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(6));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        // Already-compressed media gain nothing from deflate.
        let lower = name.to_ascii_lowercase();
        let o = if [".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().any(|e| lower.ends_with(e)) { stored } else { opts };
        zw.start_file(name.as_str(), o).map_err(|e| DocxError::Zip(e.to_string()))?;
        zw.write_all(bytes).map_err(|e| DocxError::Zip(e.to_string()))?;
    }
    let c = zw.finish().map_err(|e| DocxError::Zip(e.to_string()))?;
    Ok(c.into_inner())
}

/// What the KDM state says of a package part kept verbatim (`Document::passthrough`): its content
/// type and its own relationships, `(id, type, target, external)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptPart {
    pub content_type: String,
    pub rels: Vec<(String, String, String, bool)>,
}

/// The content types and relationships of the package parts `doc` keeps verbatim, by part name
/// (from the embedded-parts manifest and the macro project's list). Keys of `passthrough` that are
/// no package part (Kition Doc's own records) are not listed.
pub fn kept_part_info(doc: &kition_doc_doc::Document) -> BTreeMap<String, KeptPart> {
    let mut out = BTreeMap::new();
    if let Some(m) = doc.passthrough.get(EMBEDDED_PARTS) {
        for (name, part) in EmbeddedManifest::parse(m).parts {
            let rels = part.rels.into_iter().map(|r| (r.id, r.kind, r.target, r.external)).collect();
            out.insert(name, KeptPart { content_type: part.content_type, rels });
        }
    }
    if let Some(m) = doc.passthrough.get(VBA_RELATED) {
        for line in String::from_utf8_lossy(m).lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if let [_, path, ct] = f.as_slice() {
                out.entry((*path).to_string()).or_insert_with(|| KeptPart { content_type: (*ct).to_string(), rels: Vec::new() });
            }
        }
    }
    if doc.passthrough.contains_key(VBA_PROJECT_PART) {
        out.entry(VBA_PROJECT_PART.to_string())
            .or_insert_with(|| KeptPart { content_type: "application/vnd.ms-office.vbaProject".into(), rels: Vec::new() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let e: Vec<(String, Vec<u8>)> = entries.iter().map(|(n, b)| (n.to_string(), b.clone())).collect();
        zip_entries(&e).unwrap()
    }

    #[test]
    fn decompression_bomb_is_rejected() {
        let z = zip_of(&[("word/document.xml", vec![b' '; 2_000_000])]);
        assert!(z.len() < 100_000);
        assert!(matches!(Package::open_limited(&z, 1_000_000, 10_000_000), Err(DocxError::Limit(_))));
        assert!(matches!(Package::open_limited(&z, 10_000_000, 1_000_000), Err(DocxError::Limit(_))));
        assert!(Package::open_limited(&z, 10_000_000, 10_000_000).is_ok());
    }

    /// What is refused as it is written is what would not be read, by the same limits.
    #[test]
    fn a_package_that_could_not_be_read_again_is_not_written() {
        let parts = [("word/document.xml", vec![b' '; 2_000_000]), ("word/styles.xml", vec![b' '; 1_000_000])];
        let z = zip_of(&parts);
        let sizes = || parts.iter().map(|(name, bytes)| (*name, bytes.len()));
        for (part, total) in [(1_999_999, 10_000_000), (2_000_000, 2_999_999), (2_000_000, 3_000_000)] {
            let (written, read) = (readable_within(sizes(), part, total), Package::open_limited(&z, part, total));
            assert_eq!(written.is_ok(), read.is_ok(), "{part} {total}");
        }
        let refused = readable([("word/document.xml", 260 * 1024 * 1024)].into_iter()).unwrap_err().to_string();
        assert!(refused.contains("word/document.xml") && refused.contains("256 MB") && refused.contains("no file was written"), "{refused}");
        assert!(readable([("word/document.xml", 256 * 1024 * 1024), ("word/media/image1.png", 256 * 1024 * 1024)].into_iter()).is_ok());
        assert!(readable([("a", 200 << 20), ("b", 200 << 20), ("c", 200 << 20)].into_iter()).is_err());
        assert!(readable((0..=MAX_ENTRIES).map(|_| ("a", 0))).is_err());
    }

    #[test]
    fn each_written_part_obeys_the_readers_xml_limits() {
        use kition_office_core::original::{Limits, Parts, Source};

        let nested = |depth| format!("{}<leaf/>{}", "<a>".repeat(depth), "</a>".repeat(depth)).into_bytes();
        let deepest = nested(xml::MAX_DEPTH);
        assert!(xml::parse(&deepest).is_ok());
        assert!(zip_entries(&[("word/document.xml".into(), deepest)]).is_ok());
        let deep = nested(xml::MAX_DEPTH + 1);
        assert!(matches!(xml::parse(&deep), Err(DocxError::Limit(_))));
        let error = zip_entries(&[("word/header1.xml".into(), deep)]).unwrap_err().to_string();
        assert!(error.contains("word/header1.xml") && error.contains("nesting") && error.contains("no file was written"), "{error}");

        // A part the reader leaves alone was opened as deep as it is: the file is saved with it.
        let file = crate::write(&kition_doc_doc::Document::from_text("One")).unwrap();
        let mut parts = Parts::unpack(&file, Limits { total: MAX_TOTAL, parts: MAX_ENTRIES }).unwrap();
        let extra = nested(xml::MAX_DEPTH + 1);
        parts.put("customXml/extra.xml", extra.clone());
        let file = parts.pack().unwrap();
        let (before, _, names) = crate::read_named(&file).unwrap();
        let source = Source::read("docx", file, ());
        let mut now = before.clone();
        now.properties.title = "New".into();
        let base = crate::Named { doc: &before, names: &names };
        let (saved, _) = crate::write_over(crate::Named { doc: &now, ..base }, base, source.file().unwrap(), crate::Flavor::Document, false).unwrap();
        let saved_parts = Parts::unpack(&saved, Limits { total: MAX_TOTAL, parts: MAX_ENTRIES }).unwrap();
        assert!(saved_parts.get("customXml/extra.xml").is_some_and(|kept| **kept == extra));
        assert_eq!(crate::read_named(&saved).unwrap().0.properties.title, "New");

        // One root plus the reader's entire allowance of empty elements, well under the byte limit.
        let mut many = b"<a>".to_vec();
        for _ in 0..xml::MAX_ELEMENTS {
            many.extend_from_slice(b"<x/>");
        }
        many.extend_from_slice(b"</a>");
        let error = zip_entries(&[("word/document.xml".into(), many)]).unwrap_err().to_string();
        assert!(error.contains("word/document.xml") && error.contains("elements") && error.contains("Divide"), "{error}");
    }

    /// A table inside as many others as are opened is written and read; one more stops the save,
    /// which names it, and of a file that was opened as of a new one.
    #[test]
    fn a_table_too_deep_to_be_read_again_is_not_written() {
        use kition_doc_doc::{Block, Blocks, Document, MAX_TABLE_DEPTH, PartKind, StoryRef, table::Table};
        use kition_office_core::original::Source;
        let nested = |tables: usize, text: &str| -> Blocks {
            (0..tables).fold(Document::from_text(text).body, |inner, _| {
                let mut table = Table::new(1, 1, 200.0);
                table.rows[0].cells[0].blocks = inner;
                vec![std::sync::Arc::new(Block::Table(table)), kition_doc_doc::para_block(Default::default())]
            })
        };
        let with = |body: Blocks| Document { body, ..Document::from_text("") };
        let file = crate::write(&with(nested(MAX_TABLE_DEPTH, "As deep as it goes"))).unwrap();
        let (before, _, names) = crate::read_named(&file).unwrap();
        assert!(before.plain_text(StoryRef::Body).contains("As deep as it goes"));

        let deeper = with(nested(MAX_TABLE_DEPTH + 1, "One too deep"));
        let mut in_header = Document::from_text("Text");
        let header = in_header.add_part(PartKind::Header, nested(MAX_TABLE_DEPTH + 3, "One too deep"));
        in_header.last_section.headers.default = Some(header);
        for now in [deeper, in_header] {
            let over = |file: Vec<u8>| {
                let source = Source::read("docx", file, ());
                let base = crate::Named { doc: &before, names: &names };
                crate::write_over(crate::Named { doc: &now, ..base }, base, source.file().unwrap(), crate::Flavor::Document, false).map(|_| ())
            };
            for saved in [crate::write(&now).map(|_| ()), over(file.clone())] {
                let refused = saved.unwrap_err().to_string();
                assert!(refused.contains("no file was written") && refused.contains("One too deep"), "{refused}");
            }
        }
    }

    #[test]
    fn lying_declared_size_is_rejected_or_bounded() {
        let mut z = zip_of(&[("a.xml", b"<a/>".to_vec())]);
        // Patch the uncompressed size in the central directory and local header to ~4 GB.
        let mut patched = 0;
        for sig in [[0x50u8, 0x4B, 0x01, 0x02], [0x50, 0x4B, 0x03, 0x04]] {
            if let Some(pos) = z.windows(4).position(|w| w == sig) {
                let off = if sig[2] == 1 { pos + 24 } else { pos + 22 };
                z[off..off + 4].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
                patched += 1;
            }
        }
        assert_eq!(patched, 2);
        match Package::open(&z) {
            Err(_) => {}
            Ok(p) => assert!(p.get("a.xml").is_none_or(|b| b.len() < 1024)),
        }
    }

    #[test]
    fn resolves_targets() {
        assert_eq!(resolve("word", "media/image1.png"), "word/media/image1.png");
        assert_eq!(resolve("word", "../customXml/item1.xml"), "customXml/item1.xml");
        assert_eq!(resolve("word", "/word/styles.xml"), "word/styles.xml");
        assert_eq!(resolve("", "word/document.xml"), "word/document.xml");
        assert_eq!(resolve("word", "../../../x"), "x");
    }

    #[test]
    fn relative_targets_resolve_back() {
        for (from, to, want) in [
            ("word/document.xml", "word/charts/chart1.xml", "charts/chart1.xml"),
            ("word/charts/chart1.xml", "word/embeddings/book.xlsx", "../embeddings/book.xlsx"),
            ("word/charts/chart1.xml", "word/charts/colors1.xml", "colors1.xml"),
            ("word/document.xml", "customXml/item1.xml", "../customXml/item1.xml"),
            ("word/document.xml", "word/a:b.bin", "./a:b.bin"),
        ] {
            let r = relative(from, to);
            assert_eq!(r, want);
            assert_eq!(resolve(from.rsplit_once('/').map_or("", |(d, _)| d), &r), to);
        }
    }

    #[test]
    fn embedded_manifest_round_trips_and_ignores_junk() {
        let mut m = EmbeddedManifest::default();
        let rel = Rel { id: "rId1".into(), kind: "k".into(), target: "word/embeddings/x.xlsx".into(), external: false };
        let url = Rel { id: "rId2".into(), kind: "k".into(), target: "https://example.com/x".into(), external: true };
        m.parts.insert("word/charts/chart1.xml".into(), EmbeddedPart { content_type: "ct".into(), rels: vec![rel, url] });
        let back = EmbeddedManifest::parse(&m.to_bytes());
        let p = &back.parts["word/charts/chart1.xml"];
        assert_eq!((p.content_type.as_str(), p.rels.len(), p.rels[1].external), ("ct", 2, true));
        let junk = EmbeddedManifest::parse(b"R\tnope\trId1\tk\tt\tI\nP\tonly-two\n\t\t\n\xff\xfe");
        assert!(junk.parts.is_empty());
    }
}
