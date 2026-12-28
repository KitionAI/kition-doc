//! Content controls bound to other data of the file (`w:dataBinding`, ECMA-376 §17.5.2.6): one of the
//! document's properties, or an element of a custom XML part. An office program shows such a control
//! with that data, whatever its text says. What was filled in is written there too ([`settle`]), but
//! only where all of it is sure: which element that is, that nothing else would be written over, and
//! what the control says. Otherwise the data is left alone, and the control is not bound any more and
//! shows its text ([`unbound`]).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::Arc;

use kition_doc_doc::controls::{check_symbol, format_date, iso_date};
use kition_doc_doc::para::OBJ;
use kition_doc_doc::props::{CellProps, RowProps, TableProps};
use kition_doc_doc::{Block, Blocks, CharProps, ContentControl, ControlKind, Document, InlineObject, ParaProps, Paragraph, PartKind, Wrapper};
use kition_office_core::original::Parts;
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{PrefixDeclaration, ResolveResult};
use quick_xml::reader::NsReader;

use crate::doc_id::{CUSTOM_XML, CUSTOM_XML_PROPS};
use crate::package::{Rels, rel_is, rels_part, rt};
use crate::xml::{self, El, esc, xml_char_ok};

/// What `w:storeItemID` says of the document's properties.
const CORE: &str = "{6c3c8bc8-f283-45ae-878a-bab7291924a1}";
const EXTENDED: &str = "{6668398d-a668-4e3e-a5eb-62b293d839f1}";
/// The properties of the core part that are words, and there once at the most (ECMA-376 part 2, §11):
/// one that is not there is made.
const SINGLE: &[(&str, &str)] =
    &[(DC, "title"), (DC, "subject"), (DC, "creator"), (DC, "description"), (CP, "keywords"), (CP, "category"), (CP, "contentStatus")];
const DC: &str = "http://purl.org/dc/elements/1.1/";
const CP: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
/// The namespaces of the parts that say which custom XML part is which.
const DATASTORE: [&str; 2] =
    ["http://schemas.openxmlformats.org/officeDocument/2006/customXml", "http://purl.oclc.org/ooxml/officeDocument/customXml"];
const SIGNED: &str = "http://www.w3.org/2000/09/xmldsig#";
const INSTANCE: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// Deepest nesting of tables followed.
const MAX_DEPTH: usize = kition_doc_doc::MAX_TABLE_DEPTH;
/// Between the paragraphs of a control.
const PARAGRAPH: char = '\u{2029}';

/// The parts of a package, by their names.
pub(crate) trait Package {
    fn part(&self, name: &str) -> Option<&[u8]>;
}

impl Package for Parts {
    fn part(&self, name: &str) -> Option<&[u8]> {
        self.get(name).map(|bytes| bytes.as_slice())
    }
}

impl Package for Vec<(String, Vec<u8>)> {
    fn part(&self, name: &str) -> Option<&[u8]> {
        self.iter().find(|(own, _)| own.eq_ignore_ascii_case(name)).map(|(_, bytes)| bytes.as_slice())
    }
}

/// The document as its file was read or last written, and that file.
pub(crate) struct Was<'a> {
    pub(crate) doc: &'a Document,
    pub(crate) file: &'a Parts,
    /// The controls filled in since the file was opened, whose data was written then.
    pub(crate) filled: &'a BTreeSet<u32>,
}

/// What is to become of the bound controls of a document.
#[derive(Default)]
pub(crate) struct Settled {
    /// The parts with data that change, as they are to be.
    pub(crate) data: Vec<(String, Vec<u8>)>,
    /// The controls that were filled in, and whose data says so.
    pub(crate) filled: BTreeSet<u32>,
    /// Those that are to be bound no more ([`unbound`]).
    pub(crate) left: BTreeSet<u32>,
}

/// Sees to the bound controls of `now`, which is written as `package`. One that says what it did in the
/// file (`was`) is left alone, also where the data is not what it shows. With no such file it is not
/// known which of the two is newer: a control that shows its data is left alone, every other is `left`,
/// and no data is written.
pub(crate) fn settle(package: &impl Package, now: &Document, was: Option<&Was<'_>>) -> Settled {
    let mut settled = Settled::default();
    let shown = shown(now);
    if shown.is_empty() {
        return settled;
    }
    let before = was.map(|was| self::shown(was.doc)).unwrap_or_default();
    let stores = Stores::of(package);
    // What each element is to say, by the controls that were filled in.
    // One of them that cannot be told, `None`, speaks for the others there too.
    let mut said: BTreeMap<(&str, Place), Vec<(u32, Option<String>)>> = BTreeMap::new();
    for (id, one) in &shown {
        let found = stores.find(package, one.binding.as_ref());
        let (Some(was), Some(before)) = (was, before.get(id)) else {
            if !one.shows(&found) {
                settled.left.insert(*id);
            }
            continue;
        };
        let same = before.same(one);
        if same && !was.filled.contains(id) {
            continue;
        }
        // Words in the place of a hint that still count as one are not told from it.
        let hint = !same && before.control.showing_placeholder && one.control.showing_placeholder;
        let Lead::There(part, place) = found else {
            settled.left.insert(*id);
            continue;
        };
        let value = if hint { None } else { one.value(&place.data, before) };
        let value = value.filter(|value| place.writable || *value == place.data);
        said.entry((part, place)).or_default().push((*id, value));
    }
    let file = was.map(|was| (was.file, Stores::of(was.file)));
    let mut values: BTreeMap<&str, Vec<(Place, String)>> = BTreeMap::new();
    for ((part, place), controls) in said {
        let ids: Vec<u32> = controls.iter().map(|(id, _)| *id).collect();
        let value = controls.first().and_then(|(_, value)| value.clone());
        let value = value.filter(|value| controls.iter().all(|(_, other)| other.as_ref() == Some(value)));
        // The document says something else of itself than its file did: that was set on its own.
        let set = || {
            let binding = ids.first().and_then(|id| shown.get(id)?.binding.as_ref());
            file.as_ref().is_some_and(|(file, stores)| match stores.find(*file, binding) {
                Lead::There(_, was) => was.data != place.data,
                _ => !place.data.is_empty(),
            })
        };
        match value {
            Some(value) if value == place.data => settled.filled.extend(ids),
            Some(value) if !set() => {
                settled.filled.extend(ids);
                values.entry(part).or_default().push((place, value));
            }
            _ => settled.left.extend(ids),
        }
    }
    settled.data = values.into_iter().filter_map(|(part, values)| Some((part.to_owned(), with_values(package.part(part)?, &values)?))).collect();
    // Repeated rows are made anew from their data, so they stand for themselves once one of them does.
    let inside = |one: &Shown<'_>| one.nested.iter().any(|id| settled.left.contains(id));
    let around: Vec<u32> =
        shown.iter().filter(|(_, one)| one.control.kind == ControlKind::RepeatingSection && inside(one)).map(|(id, _)| *id).collect();
    settled.left.extend(around);
    settled
}

/// `doc` with the controls `ids` bound to nothing.
pub(crate) fn unbound<'a>(doc: &'a Document, ids: &BTreeSet<u32>) -> Cow<'a, Document> {
    fn free(wrappers: &mut [Wrapper], ids: &BTreeSet<u32>) {
        for wrapper in wrappers.iter_mut().filter(|wrapper| ids.contains(&wrapper.id)) {
            // From the last to the first, so that the places before stay.
            for binding in bindings(&wrapper.xml).into_iter().rev() {
                wrapper.xml.replace_range(binding, "");
            }
        }
    }
    fn holds(block: &Block, ids: &BTreeSet<u32>, depth: usize) -> bool {
        let any = |wrappers: &[Wrapper]| wrappers.iter().any(|wrapper| ids.contains(&wrapper.id));
        match block {
            Block::Para(p) => any(&p.wrap) || any(&p.mark.sdt) || p.runs.iter().any(|run| any(&run.props.sdt)),
            Block::Table(t) => {
                any(&t.wrap)
                    || (depth < MAX_DEPTH
                        && t.rows
                            .iter()
                            .any(|row| any(&row.wrap) || row.cells.iter().any(|cell| cell.blocks.iter().any(|block| holds(block, ids, depth + 1)))))
            }
        }
    }
    fn clear(blocks: &mut Blocks, ids: &BTreeSet<u32>, depth: usize) {
        // The others stay shared.
        for block in blocks.iter_mut().filter(|block| holds(block, ids, depth)) {
            match Arc::make_mut(block) {
                Block::Para(p) => {
                    free(&mut p.wrap, ids);
                    free(&mut p.mark.sdt, ids);
                    p.runs.iter_mut().for_each(|run| free(&mut run.props.sdt, ids));
                    p.touch();
                }
                Block::Table(t) => {
                    free(&mut t.wrap, ids);
                    for row in &mut t.rows {
                        free(&mut row.wrap, ids);
                        row.cells.iter_mut().for_each(|cell| clear(&mut cell.blocks, ids, depth + 1));
                    }
                }
            }
        }
    }
    if ids.is_empty() {
        return Cow::Borrowed(doc);
    }
    let mut doc = doc.clone();
    clear(&mut doc.body, ids, 0);
    doc.parts.values_mut().for_each(|part| clear(&mut part.blocks, ids, 0));
    Cow::Owned(doc)
}

/// Where the bindings are in the XML of a content control, in their order.
fn bindings(control: &str) -> Vec<Range<usize>> {
    let mut reader = NsReader::from_str(control);
    let (mut out, mut depth, mut open) = (Vec::new(), 0usize, None);
    while let Some((from, event)) = read(&mut reader) {
        let to = position(&reader);
        // In the control's properties, which are in the control.
        let is = |start: &BytesStart<'_>| depth == 2 && start.local_name().as_ref() == b"dataBinding";
        match &event {
            Event::Empty(start) if is(start) => out.push(from..to),
            Event::Start(start) => {
                open = open.or(is(start).then_some(from));
                depth += 1;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 2
                    && let Some(from) = open.take()
                {
                    out.push(from..to);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

/// What is next in a text, and where that begins; `None` where the text cannot be read on.
fn read<'a>(reader: &mut NsReader<&'a [u8]>) -> Option<(usize, Event<'a>)> {
    let from = position(reader);
    reader.read_event().ok().map(|event| (from, event))
}

fn position(reader: &NsReader<&[u8]>) -> usize {
    usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
}

/// Whether a name is `local` in the namespace `space`.
fn is_named((space, name): (ResolveResult<'_>, quick_xml::name::LocalName<'_>), spaces: &[&str], local: &str) -> bool {
    let space = match &space {
        ResolveResult::Bound(space) => space.as_ref(),
        ResolveResult::Unbound => &[],
        ResolveResult::Unknown(_) => return false,
    };
    name.as_ref() == local.as_bytes() && spaces.iter().any(|one| one.as_bytes() == space)
}

/// Where the data of a control is.
struct Binding {
    /// The id of the part (`w:storeItemID`), in lower case; empty where it says none.
    store: String,
    steps: Vec<Step>,
}

/// A step to an element: its namespace and name, and which of those it is. `None` where the path does
/// not say: there may be one alone.
struct Step {
    space: String,
    name: String,
    nth: Option<usize>,
}

impl Binding {
    /// `None` where the way to the data is not from element to element.
    fn of(e: &El) -> Option<Binding> {
        let path = e.attr("w:xpath")?.trim();
        // The text of an element that holds nothing else is the element's.
        let path = ["/text()[1]", "/text()"].iter().find_map(|end| path.strip_suffix(end)).unwrap_or(path);
        let spaces = prefixes(e.attr("w:prefixMappings").unwrap_or_default());
        let step = |step: &str| {
            let (name, nth) = match step.split_once('[') {
                Some((name, nth)) => (name, Some(nth.strip_suffix(']')?.trim().parse().ok().filter(|nth| *nth > 0)?)),
                None => (step, None),
            };
            let (prefix, name) = name.split_once(':').unwrap_or(("", name));
            let plain = |name: &str| {
                name.starts_with(|c: char| c.is_alphabetic() || c == '_') && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            };
            let space = if prefix.is_empty() { String::new() } else { spaces.get(prefix)?.clone() };
            plain(name).then(|| Step { space, name: name.to_owned(), nth })
        };
        let steps: Vec<Step> = path.strip_prefix('/')?.split('/').map(step).collect::<Option<_>>()?;
        Some(Binding { store: e.attr("w:storeItemID").unwrap_or_default().trim().to_ascii_lowercase(), steps })
    }
}

/// The namespaces of `xmlns:ns0='urn:one' xmlns:ns1="urn:two"`, by their prefixes.
fn prefixes(mappings: &str) -> HashMap<String, String> {
    let text = format!("<x {mappings}/>");
    let Ok(Event::Empty(tag)) = NsReader::from_str(&text).read_event() else { return HashMap::new() };
    let mapping = |attribute: quick_xml::events::attributes::Attribute<'_>| {
        let Some(PrefixDeclaration::Named(prefix)) = attribute.key.as_namespace_binding() else { return None };
        Some((String::from_utf8_lossy(prefix).into_owned(), attribute.normalized_value(XmlVersion::Implicit1_0).ok()?.into_owned()))
    };
    tag.attributes().flatten().filter_map(mapping).collect()
}

/// The parts with data, by what a binding calls them.
struct Stores {
    core: Option<String>,
    extended: Option<String>,
    /// The custom XML parts the document leads to, each with its id in lower case: empty for one that
    /// has none, `None` where that cannot be told.
    custom: Vec<(String, Option<String>)>,
}

/// Where a binding leads.
enum Lead<'a> {
    /// To this place of this part.
    There(&'a str, Place),
    /// To nothing: there is no such part, or no such element in it.
    Nothing,
    /// That is not sure.
    Unsure,
}

/// The place of an element's text in a part. What is written there is `open`, the text and `close`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    start: usize,
    end: usize,
    /// The tags around the text where the part has no such element, or it is one tag.
    open: String,
    close: String,
    /// What the element says.
    data: String,
    /// Nothing else is changed when it says something else.
    writable: bool,
}

impl Stores {
    fn of(package: &impl Package) -> Stores {
        // `None` where the part that says so cannot be read.
        let leads = |name: &str| match package.part(&rels_part(name)) {
            Some(bytes) => xml::parse(bytes).ok().map(|root| Rels::of(&root, name)),
            None => Some(Rels::default()),
        };
        let inside = |name: &str, kind: &str| {
            let mut parts: Vec<String> = Vec::new();
            for lead in leads(name)?.list.into_iter().filter(|lead| !lead.external && rel_is(&lead.kind, kind)) {
                if !parts.iter().any(|part| part.eq_ignore_ascii_case(&lead.target)) {
                    parts.push(lead.target);
                }
            }
            Some(parts)
        };
        let with_id = |part: String| {
            let id = match inside(&part, CUSTOM_XML_PROPS).as_deref() {
                Some([]) => Some(String::new()),
                Some([properties]) => package.part(properties).and_then(store_id),
                _ => None,
            };
            (part, id)
        };
        let root = leads("").unwrap_or_default();
        let single = |kind: &str| root.by_type(kind).filter(|lead| !lead.external).map(|lead| lead.target.clone());
        let custom = single(rt::OFFICE_DOC).and_then(|main| inside(&main, CUSTOM_XML)).unwrap_or_default();
        Stores { core: single(rt::CORE), extended: single(rt::APP), custom: custom.into_iter().map(with_id).collect() }
    }

    /// Where `binding` leads in `package`, whose parts these are.
    fn find(&self, package: &impl Package, binding: Option<&Binding>) -> Lead<'_> {
        let Some(binding) = binding.filter(|binding| !binding.store.is_empty()) else { return Lead::Unsure };
        let parts: Vec<&str> = match binding.store.as_str() {
            CORE => self.core.as_deref().into_iter().collect(),
            EXTENDED => self.extended.as_deref().into_iter().collect(),
            // One whose id cannot be told may have this one.
            _ if self.custom.iter().any(|(_, id)| id.is_none()) => return Lead::Unsure,
            store => self.custom.iter().filter(|(_, id)| id.as_deref() == Some(store)).map(|(part, _)| part.as_str()).collect(),
        };
        let part = match parts.as_slice() {
            [] => return Lead::Nothing,
            [part] => *part,
            _ => return Lead::Unsure,
        };
        let text = package.part(part).and_then(|bytes| std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).ok());
        let Some(way) = text.and_then(|text| Way::through(text, &binding.steps)) else { return Lead::Unsure };
        match way.to {
            Some(place) => Lead::There(part, Place { writable: place.writable && !way.signed, ..place }),
            // A property that is not there says nothing.
            None if binding.store == CORE => Lead::There(part, way.property(&binding.steps)),
            None if binding.store == EXTENDED => Lead::There(part, Place::none()),
            None => Lead::Nothing,
        }
    }
}

/// The id a custom XML part has by its properties part (`ds:itemID`), in lower case; empty where that
/// says none, `None` where it cannot be read.
pub(crate) fn store_id(bytes: &[u8]) -> Option<String> {
    let text = xml::decoded(bytes)?;
    let mut reader = NsReader::from_str(&text);
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) | Event::Empty(start) => {
                let names = reader.resolver();
                if !is_named(names.resolve_element(start.name()), &DATASTORE, "datastoreItem") {
                    return None;
                }
                let id = start.attributes().flatten().find(|own| is_named(names.resolve_attribute(own.key), &DATASTORE, "itemID"));
                let Some(id) = id else { return Some(String::new()) };
                return Some(id.normalized_value(XmlVersion::Implicit1_0).ok()?.trim().to_ascii_lowercase());
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// The way of some steps through a part.
struct Way {
    /// The element it ends in; `None` where there is none.
    to: Option<Place>,
    /// Something in the part is signed.
    signed: bool,
    /// The place before the end of the first element, where that is the way's and holds none of the
    /// second step's name.
    end: Option<usize>,
}

impl Way {
    /// `None` where the text cannot be read, the steps lead to more than one element, or the one they
    /// lead to holds something else than text.
    fn through(text: &str, steps: &[Step]) -> Option<Way> {
        let mut reader = NsReader::from_str(text);
        let mut way = Way { to: None, signed: false, end: None };
        // How deep it is, how many of the elements it is in are the way's, and how many of each step's
        // name were there.
        let (mut depth, mut gone, mut seen) = (0usize, 0usize, vec![0usize; steps.len()]);
        // The element it ends in, while that is open.
        let mut inside: Option<Place> = None;
        loop {
            let (from, event) = read(&mut reader)?;
            let to = position(&reader);
            if let Some(place) = &mut inside {
                match &event {
                    Event::Text(words) => place.data.push_str(&words.xml_content(XmlVersion::Implicit1_0).ok()?),
                    Event::GeneralRef(name) => match name.resolve_char_ref().ok()? {
                        Some(c) => place.data.push(c),
                        None => place.data.push_str(resolve_predefined_entity(&name.decode().ok()?)?),
                    },
                    Event::End(_) => {
                        place.end = from;
                        way.to = inside.take();
                    }
                    _ => return None,
                }
            }
            match &event {
                Event::Decl(says) => {
                    let utf8 = |name: &[u8]| name.eq_ignore_ascii_case(b"utf-8") || name.eq_ignore_ascii_case(b"us-ascii");
                    if says.encoding().is_some_and(|name| !name.is_ok_and(|name| utf8(&name))) {
                        return None;
                    }
                }
                Event::DocType(_) => return None,
                Event::Start(start) | Event::Empty(start) => {
                    let closed = matches!(event, Event::Empty(_));
                    let names = reader.resolver();
                    way.signed |= is_named(names.resolve_element(start.name()), &[SIGNED], "Signature");
                    let step = steps
                        .get(gone)
                        .filter(|step| depth == gone && is_named(names.resolve_element(start.name()), &[step.space.as_str()], &step.name));
                    if let (Some(step), Some(seen)) = (step, seen.get_mut(gone)) {
                        *seen += 1;
                        if step.nth.is_none() && *seen > 1 {
                            return None;
                        }
                        if step.nth.is_none_or(|nth| nth == *seen) {
                            if gone + 1 == steps.len() {
                                let mut place = Place { start: to, end: to, writable: true, ..Place::none() };
                                for own in start.attributes() {
                                    // It says of itself that it has no value.
                                    place.writable &= !is_named(names.resolve_attribute(own.ok()?.key), &[INSTANCE], "nil");
                                }
                                if closed {
                                    let tag = text.get(from..to)?.strip_suffix("/>")?.trim_end();
                                    let name = std::str::from_utf8(start.name().as_ref()).ok()?.to_owned();
                                    way.to = Some(Place { start: from, open: format!("{tag}>"), close: format!("</{name}>"), ..place });
                                } else {
                                    inside = Some(place);
                                }
                            }
                            gone += usize::from(!closed);
                        }
                    }
                    depth += usize::from(!closed);
                    if depth > xml::MAX_DEPTH {
                        return None;
                    }
                }
                Event::End(_) => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        way.end = (gone == 1 && seen.get(1) == Some(&0)).then_some(from);
                    }
                    if gone > depth {
                        gone = depth;
                        seen.iter_mut().skip(gone + 1).for_each(|seen| *seen = 0);
                    }
                }
                Event::Eof => return (depth == 0 && !text.trim().is_empty()).then_some(way),
                _ => {}
            }
        }
    }

    /// Where the property that is not there can be made; nowhere, unless it is one of [`SINGLE`].
    fn property(&self, steps: &[Step]) -> Place {
        let first = |step: &Step| step.nth.is_none_or(|nth| nth == 1);
        match (steps, self.end) {
            ([root, step], Some(end))
                if first(root) && first(step) && !self.signed && SINGLE.contains(&(step.space.as_str(), step.name.as_str())) =>
            {
                let (open, close) = (format!("<{} xmlns=\"{}\">", step.name, step.space), format!("</{}>", step.name));
                Place { start: end, end, open, close, writable: true, ..Place::none() }
            }
            _ => Place::none(),
        }
    }
}

impl Place {
    /// No element, and nowhere to make one.
    fn none() -> Place {
        Place { start: 0, end: 0, open: String::new(), close: String::new(), data: String::new(), writable: false }
    }
}

/// The part with each of the `values`, which are in their order, in its place.
fn with_values(bytes: &[u8], values: &[(Place, String)]) -> Option<Vec<u8>> {
    let mark = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
    let ascii = in_ascii(bytes.get(mark..)?);
    let esc = |value: &str| {
        let value = esc(value);
        let named = |c: char| if c.is_ascii() { c.to_string() } else { format!("&#{};", u32::from(c)) };
        if ascii { value.chars().map(named).collect() } else { value }
    };
    let mut out = bytes.to_vec();
    for (place, value) in values.iter().rev() {
        let range = place.start + mark..place.end + mark;
        out.get(range.clone())?;
        out.splice(range, format!("{}{}{}", place.open, esc(value), place.close).into_bytes());
    }
    Some(out)
}

/// Whether a part says that it is in ASCII, where every other character is written by its number.
fn in_ascii(bytes: &[u8]) -> bool {
    let mut reader = NsReader::from_reader(bytes);
    matches!(reader.read_event(), Ok(Event::Decl(says)) if says.encoding().is_some_and(|name| name.is_ok_and(|name| name.eq_ignore_ascii_case(b"us-ascii"))))
}

/// What a bound control shows.
struct Shown<'a> {
    control: &'a ContentControl,
    /// `None` where the way to its data is not one that is followed here.
    binding: Option<Binding>,
    /// How its data says a date (`w:storeMappedDataAs`).
    date_as: String,
    /// What a check box shows as it is.
    symbol: char,
    /// Its text without what is deleted in it, and with a sign ([`OBJ`]) for each thing between the
    /// words that is on the page.
    text: String,
    /// The same without the text of the bound controls in it.
    own: String,
    /// It is around whole paragraphs, the last of which ends its text.
    paragraphs: bool,
    /// It is around a table, or rows of one.
    cells: bool,
    /// The controls in it.
    nested: Vec<u32>,
    pictures: Vec<&'a [u8]>,
    /// It holds something else than words: a field, a note.
    other: bool,
    /// Something in it is inserted or deleted, which nobody accepted yet.
    tracked: bool,
    /// How it looks, for one that is not of words alone.
    look: Vec<Look<'a>>,
}

/// A piece of what a control shows, with its formatting.
#[derive(PartialEq)]
enum Look<'a> {
    Words(String, Box<CharProps>),
    Object(&'a InlineObject),
    Paragraph(Box<ParaProps>),
    Cell(&'a CellProps),
    Row(&'a RowProps),
    Table(&'a TableProps, &'a [f32]),
}

impl<'a> Shown<'a> {
    /// `None` for one that is not bound.
    fn of(wrapper: &'a Wrapper) -> Option<Shown<'a>> {
        let control = wrapper.content_control.as_deref().filter(|_| wrapper.xml.contains("dataBinding"))?;
        let root = xml::parse(wrapper.xml.as_bytes()).ok()?;
        let pr = root.child("w:sdtPr")?;
        let binding = Binding::of(pr.els().find(|e| matches!(e.name.as_str(), "w:dataBinding" | "w15:dataBinding"))?);
        let date_as = pr.child("w:date").and_then(|date| date.child_val("w:storeMappedDataAs")).unwrap_or("dateTime").to_owned();
        Some(Shown {
            control,
            binding,
            date_as,
            symbol: check_symbol(&wrapper.xml, control.checked),
            text: String::new(),
            own: String::new(),
            paragraphs: false,
            cells: false,
            nested: Vec::new(),
            pictures: Vec::new(),
            other: false,
            tracked: false,
            look: Vec::new(),
        })
    }

    /// Whether this shows what `is` does.
    fn same(&self, is: &Shown<'_>) -> bool {
        if is.control.kind == ControlKind::RepeatingSection {
            // What is in the bound controls in it is theirs.
            return self.own == is.own && self.nested == is.nested;
        }
        let of = |one: &Shown<'_>| (one.control.showing_placeholder, one.control.checked, one.control.date.clone());
        of(self) == of(is) && self.text == is.text && self.pictures == is.pictures && self.look == is.look
    }

    /// Its text, where that is words, tabs and line breaks alone. The paragraphs of a control that takes
    /// several lines are its lines.
    fn words(&self) -> Option<Cow<'_, str>> {
        let lines = self.control.kind == ControlKind::Text && self.control.multiline && !self.cells;
        let is_word = |c: char| if c == PARAGRAPH { lines } else { xml_char_ok(c) && c != '\r' };
        if self.other || self.tracked || !self.pictures.is_empty() || !self.text.chars().all(is_word) {
            return None;
        }
        Some(if self.text.contains(PARAGRAPH) { Cow::Owned(self.text.replace(PARAGRAPH, "\n")) } else { Cow::Borrowed(&self.text) })
    }

    /// The day a date control shows, where its whole text is that day in its own format, which says no time.
    fn day(&self) -> Option<(i32, u32, u32)> {
        let day = iso_date(self.control.date.as_deref()?.get(..10)?)?;
        (format_date(day, self.control.date_format.as_deref()) == self.words()?).then_some(day)
    }

    /// What the one item of a list says whose name is shown, where no other says the same.
    fn item(&self) -> Option<&str> {
        let words = self.words()?;
        let one = |of: &dyn Fn(&kition_doc_doc::ControlOption) -> bool| {
            let mut items = self.control.options.iter().filter(|item| of(item));
            items.next().filter(|_| items.next().is_none())
        };
        let item = one(&|item| item.label == words)?;
        one(&|other| other.value == item.value).filter(|item| !item.value.is_empty()).map(|item| item.value.as_str())
    }

    /// Whether `data` is what it shows, for sure.
    fn says(&self, data: &str) -> bool {
        if self.control.showing_placeholder {
            return data.is_empty();
        }
        match self.control.kind {
            ControlKind::Text => self.words().as_deref() == Some(data),
            ControlKind::ComboBox | ControlKind::ListBox => match self.item() {
                Some(value) => value == data,
                None => self.words().as_deref() == Some(data) && !self.control.options.iter().any(|item| item.label == data),
            },
            ControlKind::Date if self.date_as == "text" => self.words().as_deref() == Some(data),
            ControlKind::Date => self.day().is_some_and(|is| day(data) == Some(is)),
            ControlKind::Checkbox => {
                let is = if self.control.checked { ["1", "true"] } else { ["0", "false"] };
                self.words().as_deref() == Some(self.symbol.to_string().as_str()) && is.contains(&data)
            }
            ControlKind::Image | ControlKind::RichText | ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => false,
        }
    }

    /// What its data is to say, where it says `data` now and this showed what `before` does. `None` where
    /// that cannot be told for sure.
    fn value(&self, data: &str, before: &Shown<'_>) -> Option<String> {
        if self.says(data) {
            return Some(data.to_owned());
        }
        if self.control.showing_placeholder {
            // It was emptied: the data goes with what it showed, where that was all the data says.
            return (self.control.kind != ControlKind::Checkbox && before.says(data)).then(String::new);
        }
        match self.control.kind {
            ControlKind::Text => self.words().map(Cow::into_owned),
            ControlKind::ComboBox | ControlKind::ListBox => self.item().map(str::to_owned),
            ControlKind::Date => {
                let (year, month, day) = self.day()?;
                if self.date_as == "text" {
                    return self.words().map(Cow::into_owned);
                }
                // It shows a day: the time the data says beside one stays, and what is no day at all is
                // not written over.
                let time = match data.split_at_checked(10) {
                    Some((day, time)) if iso_date(day).is_some() && is_time(time) => time,
                    _ if data.trim().is_empty() || self::day(data).is_some() => {
                        if self.date_as == "date" {
                            ""
                        } else {
                            "T00:00:00"
                        }
                    }
                    _ => return None,
                };
                Some(format!("{year:04}-{month:02}-{day:02}{time}"))
            }
            ControlKind::Checkbox => {
                self.words().filter(|words| **words == *self.symbol.to_string())?;
                let other = match data {
                    "0" => "1",
                    "1" => "0",
                    "false" => "true",
                    "true" => "false",
                    _ => return None,
                };
                Some(other.to_owned())
            }
            ControlKind::Image | ControlKind::RichText | ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => None,
        }
    }

    /// Whether it is sure that the data this is led to is what it shows. Where there is none, no one can
    /// tell what the text was taken from.
    fn shows(&self, lead: &Lead<'_>) -> bool {
        matches!(lead, Lead::There(_, place) if self.says(&place.data))
    }

    /// Whether its data would have to say how it looks.
    fn has_look(&self) -> bool {
        matches!(self.control.kind, ControlKind::RichText | ControlKind::Group | ControlKind::Other)
    }
}

/// The day of `2026-12-18` or `2026-12-18T00:00:00Z`.
fn day(date: &str) -> Option<(i32, u32, u32)> {
    let (day, time) = date.split_at_checked(10)?;
    matches!(time.strip_suffix('Z').unwrap_or(time), "" | "T00:00:00").then(|| iso_date(day))?
}

/// Whether `text` is what stands behind the day in `2026-12-18T10:30:00Z`.
fn is_time(text: &str) -> bool {
    text.strip_prefix('T').is_some_and(|time| {
        time.starts_with(|c: char| c.is_ascii_digit()) && time.chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | '+' | '-' | 'Z'))
    })
}

/// How many content controls of `doc` show data of the file, one of its properties or an element of a
/// custom XML part.
pub fn bound_controls(doc: &Document) -> usize {
    shown(doc).len()
}

/// The bound controls of `doc` by their ids, with what they show.
fn shown(doc: &Document) -> BTreeMap<u32, Shown<'_>> {
    let mut found = Found { doc, all: BTreeMap::new() };
    for blocks in std::iter::once(&doc.body).chain(doc.parts.values().filter(|part| part.kind != PartKind::Comment).map(|part| &part.blocks)) {
        found.blocks(blocks, &mut Vec::new(), 0);
    }
    let mut all: BTreeMap<u32, Shown<'_>> = found.all.into_iter().filter_map(|(id, one)| Some((id, one?))).collect();
    for one in all.values_mut().filter(|one| one.paragraphs) {
        // The end of the last paragraph, which nobody wrote.
        for text in [&mut one.text, &mut one.own] {
            if text.ends_with(PARAGRAPH) {
                text.pop();
            }
        }
    }
    all
}

struct Found<'a> {
    doc: &'a Document,
    /// Every control there is; `None` for one that is not bound.
    all: BTreeMap<u32, Option<Shown<'a>>>,
}

impl<'a> Found<'a> {
    fn blocks(&mut self, blocks: &'a Blocks, around: &mut Vec<&'a Wrapper>, depth: usize) {
        for block in blocks {
            let outside = around.len();
            match &**block {
                Block::Para(p) => {
                    around.extend(&p.wrap);
                    self.paragraph(p, around);
                }
                Block::Table(t) if depth < MAX_DEPTH => {
                    around.extend(&t.wrap);
                    self.enter(around);
                    self.each(around, |one| one.cells = true);
                    self.look(around, || Look::Table(&t.props, &t.grid));
                    for row in &t.rows {
                        let table = around.len();
                        around.extend(&row.wrap);
                        self.enter(around);
                        self.each(around, |one| one.cells = true);
                        self.look(around, || Look::Row(&row.props));
                        for cell in &row.cells {
                            self.look(around, || Look::Cell(&cell.props));
                            self.blocks(&cell.blocks, around, depth + 1);
                        }
                        around.truncate(table);
                    }
                }
                Block::Table(_) => {}
            }
            around.truncate(outside);
        }
    }

    fn paragraph(&mut self, p: &'a Paragraph, around: &mut Vec<&'a Wrapper>) {
        let mut objects = p.objects.iter();
        self.enter(around);
        for (range, props) in p.run_ranges() {
            let outside = around.len();
            around.extend(&props.sdt);
            let text = p.text.get(range).unwrap_or_default();
            if !props.sdt.is_empty() {
                self.enter(around);
            }
            let held: Vec<&InlineObject> = objects.by_ref().take(text.matches(OBJ).count()).collect();
            if props.ins.is_some() || props.del.is_some() {
                self.each(around, |one| one.tracked = true);
            }
            if !around.is_empty() && props.del.is_none() {
                let look = CharProps { sdt: Vec::new(), control: None, ins: None, del: None, fmt_change: None, ..props.clone() };
                // Each thing between the words is where it is.
                let mut held = held.into_iter();
                for (at, words) in text.split(OBJ).enumerate() {
                    if let Some(object) = (at > 0).then(|| held.next()).flatten() {
                        self.object(around, object);
                    }
                    self.say(around, words);
                    self.look(around, || Look::Words(words.to_owned(), Box::new(look.clone())));
                }
            }
            around.truncate(outside);
        }
        if !around.is_empty() {
            self.say(around, &PARAGRAPH.to_string());
            self.each(around, |one| one.paragraphs = true);
            self.look(around, || Look::Paragraph(Box::new(ParaProps { para_id: None, control: None, fmt_change: None, ..p.props.clone() })));
        }
    }

    /// The controls `around` a place are there, each in those before it.
    fn enter(&mut self, around: &[&'a Wrapper]) {
        for (at, wrapper) in around.iter().enumerate().filter(|(_, wrapper)| wrapper.content_control.is_some()) {
            self.all.entry(wrapper.id).or_insert_with(|| Shown::of(wrapper));
            for outer in around.iter().take(at) {
                if let Some(Some(outer)) = self.all.get_mut(&outer.id)
                    && !outer.nested.contains(&wrapper.id)
                {
                    outer.nested.push(wrapper.id);
                }
            }
        }
    }

    fn each(&mut self, around: &[&Wrapper], f: impl Fn(&mut Shown<'a>)) {
        for wrapper in around {
            if let Some(Some(one)) = self.all.get_mut(&wrapper.id) {
                f(one);
            }
        }
    }

    fn say(&mut self, around: &[&Wrapper], text: &str) {
        // What is in a bound control is no one's own around it.
        let mut own = true;
        for wrapper in around.iter().rev() {
            if let Some(Some(one)) = self.all.get_mut(&wrapper.id) {
                one.text.push_str(text);
                if own {
                    one.own.push_str(text);
                }
                own = false;
            }
        }
    }

    fn look(&mut self, around: &[&Wrapper], look: impl Fn() -> Look<'a>) {
        self.each(around, |one| {
            if !one.has_look() {
                return;
            }
            match (one.look.last_mut(), look()) {
                // Two runs that look alike are one.
                (Some(Look::Words(words, of)), Look::Words(more, is)) if *of == is => words.push_str(&more),
                (_, look) => one.look.push(look),
            }
        });
    }

    fn object(&mut self, around: &[&Wrapper], object: &'a InlineObject) {
        let picture = match object {
            InlineObject::Image { media, .. } => self.doc.media.get(media).map(|bytes| bytes.as_slice()),
            _ => None,
        };
        let mark = match object {
            InlineObject::Opaque { xml, text, .. } => xml.is_empty() && text.is_empty(),
            object => object.is_range_end() || matches!(object, InlineObject::BookmarkStart { .. } | InlineObject::CommentStart { .. }),
        };
        self.each(around, |one| match picture {
            Some(picture) => one.pictures.push(picture),
            None => one.other |= !mark,
        });
        if !mark {
            self.say(around, &OBJ.to_string());
            self.look(around, || Look::Object(object));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn steps(path: &str) -> Option<Vec<Step>> {
        let mappings = "xmlns:ns0='urn:one' xmlns:ns1=\"urn:two\"";
        let binding = format!("<w:dataBinding w:prefixMappings=\"{}\" w:xpath=\"{}\" w:storeItemID=\"{{A}}\"/>", esc(mappings), esc(path));
        Binding::of(&xml::parse(binding.as_bytes()).unwrap()).map(|binding| binding.steps)
    }

    /// The path of a bound control leads from element to element, or nowhere.
    #[test]
    fn a_path_to_anything_but_an_element_is_none() {
        let said = |path: &str| steps(path).map(|steps| steps.into_iter().map(|step| (step.space, step.name, step.nth)).collect::<Vec<_>>());
        let step = |space: &str, name: &str, nth| (space.to_owned(), name.to_owned(), nth);
        let own = vec![step("urn:one", "form", Some(1)), step("urn:two", "last-name", None)];
        for path in ["/ns0:form[1]/ns1:last-name", " /ns0:form[1]/ns1:last-name/text() ", "/ns0:form[1]/ns1:last-name/text()[1]"] {
            assert_eq!(said(path), Some(own.clone()), "{path}");
        }
        assert_eq!(said("/form"), Some(vec![step("", "form", None)]));
        for path in [
            "",
            "/",
            "form",
            "//form",
            "/form/@id",
            "/form/*",
            "/form[@id='1']",
            "/form[0]",
            "/form[last()]",
            "/form/text()[2]",
            "/form/name/..",
            "/form/name | /form/title",
            "/ns2:form",
        ] {
            assert_eq!(said(path), None, "{path}");
        }
    }

    /// An element is written over where it is the one the path leads to and holds nothing but its text.
    #[test]
    fn the_place_of_the_data_is_one_element_with_text_alone() {
        let place = |text: &str, path: &str| {
            Way::through(text, &steps(path).unwrap()).map(|way| way.to.map(|to| (text[to.start..to.end].to_owned(), to.data)))
        };
        let says = |own: &str, data: &str| Some(Some((own.to_owned(), data.to_owned())));
        let form = "<form xmlns='urn:one'><n>a &amp; b</n><n>c</n><o/></form>";
        for (path, is) in [
            ("/ns0:form/ns0:n[1]", says("a &amp; b", "a & b")),
            ("/ns0:form/ns0:n[2]", says("c", "c")),
            ("/ns0:form/ns0:o", says("<o/>", "")),
            ("/ns0:form/ns0:n[3]", Some(None)),
            ("/ns0:form/ns0:m", Some(None)),
            ("/ns1:form/ns0:o", Some(None)),
            // Which of the two is not said, and the form is no text.
            ("/ns0:form/ns0:n", None),
            ("/ns0:form", None),
        ] {
            assert_eq!(place(form, path), is, "{path}");
        }
        for text in [
            "<form><n>a<b/></n></form>",
            "<form><n>a<!-- b --></n></form>",
            "<form><n><![CDATA[a]]></n></form>",
            "<form><n>a</n>",
            "<!DOCTYPE form><form><n>a</n></form>",
        ] {
            assert_eq!(place(text, "/form/n"), None, "{text}");
        }
    }
}
