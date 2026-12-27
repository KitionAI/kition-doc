//! Content controls bound to other data of the file (`w:dataBinding`, ECMA-376 §17.5.2.6): one of the
//! document's properties, or an element of a custom XML part. An office program shows such a control
//! with that data, whatever its text says, so what was filled in is written there too ([`settle`]).
//! A control this cannot be done for is not bound any more, and shows its text ([`unbound`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use base64::Engine;
use kition_doc_doc::{Block, Blocks, ContentControl, ControlKind, Document, InlineObject, Paragraph, PartKind, Wrapper};
use kition_office_core::original::Parts;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;

use crate::package::{Rels, rels_part, rt};
use crate::read::embed::standalone_xml;
use crate::xml::{self, El, Node, esc};

/// What `w:storeItemID` says of the document's properties, and of what a cover page asks for.
const CORE: &str = "{6c3c8bc8-f283-45ae-878a-bab7291924a1}";
const EXTENDED: &str = "{6668398d-a668-4e3e-a5eb-62b293d839f1}";
const COVER_PAGE: &str = "{55af091b-3c7a-41e3-b477-f2fdaa23cfda}";
/// Deepest nesting of tables followed.
const MAX_DEPTH: usize = 16;

/// The parts of a package, by their names.
pub(crate) trait Package {
    fn list(&self) -> Vec<String>;
    fn part(&self, name: &str) -> Option<&[u8]>;
    fn give(&mut self, name: &str, bytes: Vec<u8>);
}

impl Package for Parts {
    fn list(&self) -> Vec<String> {
        self.names().map(str::to_owned).collect()
    }
    fn part(&self, name: &str) -> Option<&[u8]> {
        self.get(name).map(|bytes| bytes.as_slice())
    }
    fn give(&mut self, name: &str, bytes: Vec<u8>) {
        self.put(name, bytes);
    }
}

impl Package for Vec<(String, Vec<u8>)> {
    fn list(&self) -> Vec<String> {
        self.iter().map(|(name, _)| name.clone()).collect()
    }
    fn part(&self, name: &str) -> Option<&[u8]> {
        self.iter().find(|(own, _)| own.eq_ignore_ascii_case(name)).map(|(_, bytes)| bytes.as_slice())
    }
    fn give(&mut self, name: &str, bytes: Vec<u8>) {
        if let Some((_, own)) = self.iter_mut().find(|(own, _)| own.eq_ignore_ascii_case(name)) {
            *own = bytes;
        }
    }
}

/// The document as its file was read, and that file.
pub(crate) struct Was<'a> {
    pub(crate) doc: &'a Document,
    pub(crate) file: &'a Parts,
    /// The new file has properties of its own, none of this one's.
    pub(crate) own_properties: bool,
}

/// Writes what the bound controls of `now` were filled in with to where `package`, the document as it
/// is written, has the data they are bound to. A control that is as it was in the file (`was`) is left
/// alone, also where the data is not what it shows; with no such file, one that shows the data is.
/// Answers the controls that would show something else than they do here: this cannot be done for them.
pub(crate) fn settle(package: &mut impl Package, now: &Document, was: Option<&Was<'_>>) -> HashSet<u32> {
    let mut left = HashSet::new();
    let shown = shown(now);
    if shown.is_empty() {
        return left;
    }
    let before = was.map(|was| self::shown(was.doc)).unwrap_or_default();
    let stores = Stores::of(package);
    // What each element is to hold, and the controls that say so.
    let mut wanted: BTreeMap<(String, Vec<Step>), Vec<(u32, Option<String>)>> = BTreeMap::new();
    // The elements that a control shows as they are, where it is not known what was changed.
    let mut shows: BTreeSet<(String, Vec<Step>)> = BTreeSet::new();
    for (id, one) in &shown {
        let Some(binding) = &one.binding else {
            // The way to its data is not one that is followed here.
            if before.get(id).is_some_and(|before| !before.same(one)) {
                left.insert(*id);
            }
            continue;
        };
        let part = stores.part(package, binding);
        // Without that data there is nothing it is shown with but its text. An office program makes
        // that of a cover page itself.
        if part.is_none() && binding.store != COVER_PAGE {
            continue;
        }
        let data = part.as_deref().and_then(|part| value(package.part(part)?, &binding.steps));
        let properties = [CORE, EXTENDED].contains(&binding.store.as_str());
        let known = before.get(id);
        let before = known.filter(|_| !(properties && was.is_some_and(|was| was.own_properties)));
        let stays = match before {
            Some(before) => before.same(one),
            None => one.agrees(data.as_deref(), properties),
        };
        let part = part.filter(|_| was.is_none() || known.is_some());
        match part {
            _ if stays && before.is_some() => {}
            Some(part) if stays && data.is_some() && !one.control.showing_placeholder => _ = shows.insert((part, binding.steps.clone())),
            _ if stays => {}
            Some(part) => wanted.entry((part, binding.steps.clone())).or_default().push((*id, one.value(before, data.as_deref()))),
            // The file has no such data, or no such control: a copy of one, whose data this is.
            None => _ = left.insert(*id),
        }
    }
    for ((part, steps), said) in wanted {
        // One value, and none that another shows already and did not change.
        let alone =
            !shows.contains(&(part.clone(), steps.clone())) && said.iter().all(|(_, value)| said.first().is_some_and(|(_, first)| value == first));
        let first = said.first().and_then(|(_, value)| value.clone()).filter(|_| alone);
        // The document says otherwise what this is, in its properties: both stay as they are said.
        let is = |bytes: Option<&[u8]>| bytes.and_then(|bytes| value(bytes, &steps)).unwrap_or_default();
        let other = was.filter(|was| !was.own_properties).is_some_and(|was| {
            let written = is(package.part(&part));
            first.as_ref() != Some(&written) && was.file.get(&part).is_some() && is(was.file.part(&part)) != written
        });
        let properties = stores.is_properties(&part);
        let set = first.filter(|_| !other).and_then(|first| with_value(package.part(&part)?, &steps, &first, properties));
        match set {
            Some(bytes) => package.give(&part, bytes),
            None => left.extend(said.iter().map(|(id, _)| *id)),
        }
    }
    // Repeated rows are made anew from their data, so they stand for themselves once one of them does.
    let inside = |one: &Shown| one.nested.iter().any(|id| left.contains(id));
    let around: Vec<u32> =
        shown.iter().filter(|(_, one)| one.control.kind == ControlKind::RepeatingSection && inside(one)).map(|(id, _)| *id).collect();
    left.extend(around);
    left
}

/// `doc` with the controls `ids` bound to nothing. What says that such a control shows a hint goes too:
/// it was filled in.
pub(crate) fn unbound(doc: &Document, ids: &HashSet<u32>) -> Document {
    fn free(wrappers: &mut [Wrapper], ids: &HashSet<u32>) {
        for wrapper in wrappers.iter_mut().filter(|wrapper| ids.contains(&wrapper.id)) {
            let Ok(mut root) = xml::parse(wrapper.xml.as_bytes()) else { continue };
            for pr in root.kids.iter_mut() {
                if let Node::El(pr) = pr
                    && pr.name == "w:sdtPr"
                {
                    pr.kids.retain(|kid| !matches!(kid, Node::El(kid) if is_binding(kid)));
                }
            }
            let Some(free) = standalone_xml(&root) else { continue };
            wrapper.xml = free;
            if let Some(control) = &mut wrapper.content_control {
                control.showing_placeholder = false;
            }
        }
    }
    fn holds(block: &Block, ids: &HashSet<u32>, depth: usize) -> bool {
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
    fn clear(blocks: &mut Blocks, ids: &HashSet<u32>, depth: usize) {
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
    let mut doc = doc.clone();
    clear(&mut doc.body, ids, 0);
    doc.parts.values_mut().for_each(|part| clear(&mut part.blocks, ids, 0));
    doc
}

fn is_binding(e: &El) -> bool {
    matches!(e.name.as_str(), "w:dataBinding" | "w15:dataBinding")
}

/// Where the data of a control is.
struct Binding {
    /// The id of the part (`w:storeItemID`), in lower case; empty where any part may have it.
    store: String,
    steps: Vec<Step>,
}

/// A step to an element: its namespace and name, and which of those it is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Step {
    space: String,
    name: String,
    nth: usize,
}

impl Binding {
    /// `None` where the way to the data is not from element to element.
    fn of(e: &El) -> Option<Binding> {
        let path = e.attr("w:xpath")?.trim();
        let path = ["/text()[1]", "/text()"].iter().find_map(|end| path.strip_suffix(end)).unwrap_or(path);
        let spaces = prefixes(e.attr("w:prefixMappings").unwrap_or_default());
        let step = |step: &str| {
            let (name, nth) = match step.split_once('[') {
                Some((name, nth)) => (name, nth.strip_suffix(']')?.trim().parse().ok().filter(|nth| *nth > 0)?),
                None => (step, 1),
            };
            let (prefix, name) = name.split_once(':').unwrap_or(("", name));
            let plain = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
            let space = if prefix.is_empty() { String::new() } else { spaces.get(prefix)?.clone() };
            plain(name).then(|| Step { space, name: name.to_owned(), nth })
        };
        let steps: Vec<Step> = path.strip_prefix('/')?.split('/').map(step).collect::<Option<_>>()?;
        Some(Binding { store: e.attr("w:storeItemID").unwrap_or_default().trim().to_ascii_lowercase(), steps })
    }
}

/// The namespaces of `xmlns:ns0='urn:one' xmlns:ns1="urn:two"`, by their prefixes.
fn prefixes(mappings: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for one in mappings.split("xmlns:").skip(1) {
        let Some((prefix, rest)) = one.split_once('=') else { continue };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '\'' | '"')) else { continue };
        if let Some(space) = rest.get(1..).and_then(|rest| rest.split(quote).next()) {
            out.insert(prefix.trim().to_owned(), space.to_owned());
        }
    }
    out
}

/// The parts with data, by what a binding calls them.
struct Stores {
    core: Option<String>,
    extended: Option<String>,
    /// The custom XML parts, each with its id in lower case.
    custom: Vec<(String, String)>,
}

impl Stores {
    fn of(package: &impl Package) -> Stores {
        let leads = |name: &str| {
            let root = package.part(&rels_part(name)).and_then(|bytes| xml::parse(bytes).ok());
            root.map(|root| Rels::of(&root, name)).unwrap_or_default()
        };
        let root = leads("");
        let single = |kind: &str| root.by_type(kind).filter(|lead| !lead.external).map(|lead| lead.target.clone());
        let mut custom = Vec::new();
        for name in package.list().into_iter().filter(|name| !name.ends_with(".rels") && name != "[Content_Types].xml") {
            let Some(props) = leads(&name).by_type(crate::doc_id::CUSTOM_XML_PROPS).filter(|lead| !lead.external).map(|lead| lead.target.clone())
            else {
                continue;
            };
            let item = package.part(&props).and_then(|bytes| xml::parse(bytes).ok());
            let id = item.and_then(|item| item.attrs.into_iter().find(|(name, _)| name.rsplit(':').next() == Some("itemID")));
            custom.push((name, id.map(|(_, id)| id.trim().to_ascii_lowercase()).unwrap_or_default()));
        }
        Stores { core: single(rt::CORE), extended: single(rt::APP), custom }
    }

    /// The part `binding` leads to.
    fn part(&self, package: &impl Package, binding: &Binding) -> Option<String> {
        match binding.store.as_str() {
            CORE => self.core.clone(),
            EXTENDED => self.extended.clone(),
            // Any part that has such an element.
            "" => self
                .custom
                .iter()
                .map(|(name, _)| name)
                .find(|name| package.part(name).and_then(|bytes| value(bytes, &binding.steps)).is_some())
                .cloned(),
            store => self.custom.iter().find(|(_, id)| id == store).map(|(name, _)| name.clone()),
        }
    }

    fn is_properties(&self, part: &str) -> bool {
        [&self.core, &self.extended].into_iter().flatten().any(|name| name == part)
    }
}

/// What a bound control shows.
struct Shown {
    control: ContentControl,
    binding: Option<Binding>,
    /// How its data says a date (`w:storeMappedDataAs`).
    date_as: String,
    /// Its text without what is deleted in it, a line for each paragraph.
    text: String,
    /// The same without the text of the bound controls in it.
    own: String,
    /// The controls in it.
    nested: Vec<u32>,
    pictures: Vec<Arc<Vec<u8>>>,
    /// It holds something else than words: a field, a note.
    other: bool,
}

impl Shown {
    /// `None` for one that is not bound.
    fn of(wrapper: &Wrapper) -> Option<Shown> {
        let control = wrapper.content_control.as_deref().filter(|_| wrapper.xml.contains("dataBinding"))?;
        let root = xml::parse(wrapper.xml.as_bytes()).ok()?;
        let pr = root.child("w:sdtPr")?;
        let binding = Binding::of(pr.els().find(|e| is_binding(e))?);
        let date_as = pr.child("w:date").and_then(|date| date.child_val("w:storeMappedDataAs")).unwrap_or("dateTime").to_owned();
        let control = control.clone();
        Some(Shown { control, binding, date_as, text: String::new(), own: String::new(), nested: Vec::new(), pictures: Vec::new(), other: false })
    }

    /// Whether this shows what `is` does.
    fn same(&self, is: &Shown) -> bool {
        let of = |one: &Shown| (one.control.checked, one.control.date.clone());
        if is.control.kind == ControlKind::RepeatingSection {
            // What is in the bound controls in it is theirs.
            return self.own == is.own && self.nested == is.nested;
        }
        let hint = self.control.showing_placeholder == is.control.showing_placeholder;
        hint && self.text == is.text && self.pictures == is.pictures && of(self) == of(is)
    }

    /// Its text where that is one line of words.
    fn line(&self) -> Option<&str> {
        (!self.other && self.pictures.is_empty() && !self.text.contains(char::is_control)).then_some(self.text.as_str())
    }

    /// The item of a list whose name is shown.
    fn item(&self) -> Option<&str> {
        let item = self.control.options.iter().find(|item| item.label == self.text)?;
        Some(if item.value.is_empty() { &item.label } else { &item.value })
    }

    /// What its data is to say; `before`, what it showed in the file. `None` where that cannot be told.
    fn value(&self, before: Option<&Shown>, data: Option<&str>) -> Option<String> {
        // One that still says that it shows a hint, with other words than the hint's, was typed in.
        if self.control.showing_placeholder && before.is_none_or(|before| !before.control.showing_placeholder || before.text == self.text) {
            return Some(String::new());
        }
        match self.control.kind {
            ControlKind::Text => self.line().map(str::to_owned),
            ControlKind::ComboBox => self.item().or(self.line()).map(str::to_owned),
            ControlKind::ListBox => self.item().map(str::to_owned),
            ControlKind::Date if self.date_as == "text" => self.line().map(str::to_owned),
            ControlKind::Date => {
                let day = self.control.date.as_deref().and_then(|date| date.get(..10))?;
                let given = before.is_none_or(|before| before.control.date != self.control.date);
                let time = if self.date_as == "date" { "" } else { "T00:00:00" };
                (given && self.says(day)).then(|| format!("{day}{time}"))
            }
            ControlKind::Checkbox => {
                let given = before.is_none_or(|before| before.control.checked != self.control.checked);
                let digit = data.is_some_and(|data| matches!(data.trim(), "0" | "1"));
                let said = match (self.control.checked, digit) {
                    (true, true) => "1",
                    (false, true) => "0",
                    (true, false) => "true",
                    (false, false) => "false",
                };
                given.then(|| said.to_owned())
            }
            ControlKind::Image => match self.pictures.as_slice() {
                [picture] => Some(base64::engine::general_purpose::STANDARD.encode(picture.as_slice())),
                _ => None,
            },
            ControlKind::RichText | ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => None,
        }
    }

    /// Whether the text has the year and the day of `day` (`2026-12-18`) in it.
    fn says(&self, day: &str) -> bool {
        let numbers: Vec<u32> = self.text.split(|c: char| !c.is_ascii_digit()).filter_map(|number| number.parse().ok()).collect();
        let mut parts = day.split('-').map(|part| part.parse::<u32>().ok());
        let (Some(Some(year)), Some(Some(_)), Some(Some(day)), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        (numbers.contains(&year) || numbers.contains(&(year % 100))) && numbers.contains(&day)
    }

    /// Whether it shows what `data` says, as far as can be told. Properties that say nothing are the
    /// same as none.
    fn agrees(&self, data: Option<&str>, properties: bool) -> bool {
        let data = match data {
            Some(data) => data,
            None if properties => "",
            // An element that is not there is no data.
            None => return true,
        };
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.control.showing_placeholder {
            return true;
        }
        match self.control.kind {
            ControlKind::Text => self.line().is_some_and(|line| words(line) == words(data)),
            ControlKind::ComboBox | ControlKind::ListBox => self.item() == Some(data.trim()) || words(&self.text) == words(data),
            ControlKind::Date => words(&self.text) == words(data) || data.trim().get(..10).is_some_and(|day| self.says(day)),
            ControlKind::Checkbox => matches!(data.trim(), "1" | "true") == self.control.checked,
            ControlKind::Image => self.value(None, None).is_some_and(|is| is == data.split_whitespace().collect::<String>()),
            ControlKind::RepeatingSection => true,
            // Its data is a document of its own.
            ControlKind::RichText | ControlKind::Group | ControlKind::Other => {
                let letters = |text: &str| text.split_whitespace().collect::<String>();
                let said = xml::parse(data.as_bytes()).ok().and_then(|root| root.find("w:body").map(El::deep_text));
                letters(said.as_deref().unwrap_or(data)) == letters(&self.text)
            }
        }
    }
}

/// The bound controls of `doc` by their ids, with what they show.
fn shown(doc: &Document) -> BTreeMap<u32, Shown> {
    let mut found = Found { doc, all: BTreeMap::new() };
    for blocks in std::iter::once(&doc.body).chain(doc.parts.values().filter(|part| part.kind != PartKind::Comment).map(|part| &part.blocks)) {
        found.blocks(blocks, &mut Vec::new(), 0);
    }
    let mut all: BTreeMap<u32, Shown> = found.all.into_iter().filter_map(|(id, one)| Some((id, one?))).collect();
    for one in all.values_mut() {
        for text in [&mut one.text, &mut one.own] {
            text.truncate(text.trim_end_matches('\n').len());
        }
    }
    all
}

struct Found<'a> {
    doc: &'a Document,
    /// Every control there is; `None` for one that is not bound.
    all: BTreeMap<u32, Option<Shown>>,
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
                    for row in &t.rows {
                        let table = around.len();
                        around.extend(&row.wrap);
                        row.cells.iter().for_each(|cell| self.blocks(&cell.blocks, around, depth + 1));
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
            let held: Vec<&InlineObject> = objects.by_ref().take(text.matches(kition_doc_doc::para::OBJ).count()).collect();
            if !around.is_empty() && props.del.is_none() {
                self.say(around, &text.replace(kition_doc_doc::para::OBJ, ""));
                held.into_iter().for_each(|object| self.object(around, object));
            }
            around.truncate(outside);
        }
        if !around.is_empty() {
            self.say(around, "\n");
        }
    }

    /// The controls `around` a place are there, each in those before it.
    fn enter(&mut self, around: &[&Wrapper]) {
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

    fn object(&mut self, around: &[&Wrapper], object: &InlineObject) {
        let picture = match object {
            InlineObject::Image { media, .. } => self.doc.media.get(media).cloned(),
            _ => None,
        };
        let mark = match object {
            InlineObject::Opaque { xml, text, .. } => xml.is_empty() && text.is_empty(),
            object => object.is_range_end() || matches!(object, InlineObject::BookmarkStart { .. } | InlineObject::CommentStart { .. }),
        };
        for wrapper in around {
            if let Some(Some(one)) = self.all.get_mut(&wrapper.id) {
                match &picture {
                    Some(picture) => one.pictures.push(Arc::clone(picture)),
                    None => one.other |= !mark,
                }
            }
        }
    }
}

/// Where an element is in a text: its start tag, what is in it, and whether it is one tag.
struct Place {
    tag: Range<usize>,
    inside: Range<usize>,
    closed: bool,
}

/// Where the way to an element ends.
enum End {
    There(Place),
    /// What it would be in is there: the place before the end of that.
    In(usize),
}

/// The element `steps` lead to. `None` where they lead to none, or the text cannot be read.
fn find(text: &str, steps: &[Step]) -> Option<End> {
    let mut reader = NsReader::from_str(text);
    // How deep it is, how many of the steps are gone, and how many elements of the next one were there.
    let (mut depth, mut gone, mut seen) = (0usize, 0usize, 0usize);
    let mut tag: Option<Range<usize>> = None;
    loop {
        let from = usize::try_from(reader.buffer_position()).ok()?;
        let (space, event) = reader.read_resolved_event().ok()?;
        let (start, closed) = match &event {
            Event::Start(start) => (Some(start), false),
            Event::Empty(start) => (Some(start), true),
            _ => (None, false),
        };
        let is_next = start.is_some_and(|start| {
            let space = match &space {
                ResolveResult::Bound(space) => space.as_ref(),
                _ => &[],
            };
            depth == gone && steps.get(gone).is_some_and(|step| step.space.as_bytes() == space && start.local_name().as_ref() == step.name.as_bytes())
        });
        let done = matches!(event, Event::Eof);
        let ends = matches!(event, Event::End(_));
        let starts = start.is_some();
        let to = usize::try_from(reader.buffer_position()).ok()?;
        if done {
            return None;
        }
        if is_next {
            seen += 1;
            if steps.get(gone).is_some_and(|step| step.nth == seen) {
                let last = gone + 1 == steps.len();
                match (last, closed) {
                    (true, true) => return Some(End::There(Place { tag: from..to, inside: to..to, closed: true })),
                    (false, true) => return None,
                    (last, false) => {
                        (gone, seen) = (gone + 1, 0);
                        if last {
                            tag = Some(from..to);
                        }
                    }
                }
            }
        }
        if starts && !closed {
            depth += 1;
        } else if ends {
            depth = depth.checked_sub(1)?;
            if depth < gone {
                return match tag {
                    Some(tag) => Some(End::There(Place { inside: tag.end..from, tag, closed: false })),
                    None => (gone + 1 == steps.len()).then_some(End::In(from)),
                };
            }
        }
    }
}

fn utf8(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).ok()
}

/// The text of the element `steps` lead to; `None` where there is none, or it holds others.
fn value(bytes: &[u8], steps: &[Step]) -> Option<String> {
    let text = utf8(bytes)?;
    let Some(End::There(place)) = find(text, steps) else { return None };
    let inside = xml::parse(format!("<text>{}</text>", text.get(place.inside)?).as_bytes()).ok()?;
    inside.els().next().is_none().then(|| inside.text())
}

/// The part with `value` in the element `steps` lead to; one of the document's `properties` that is not
/// there is made.
fn with_value(bytes: &[u8], steps: &[Step], value: &str, properties: bool) -> Option<Vec<u8>> {
    let text = utf8(bytes)?;
    let mut out = text.to_owned();
    match find(text, steps)? {
        End::There(place) => {
            self::value(bytes, steps)?;
            let mut tag = text.get(place.tag.clone())?.to_owned();
            // It says of itself that it has none.
            for nil in ["nil=\"true\"", "nil=\"1\"", "nil='true'", "nil='1'"] {
                if let Some(at) = tag.find(&format!(":{nil}"))
                    && let Some(from) = tag.get(..at).and_then(|before| before.rfind(char::is_whitespace))
                {
                    tag.replace_range(from..at + 1 + nil.len(), "");
                }
            }
            let name = tag.strip_prefix('<')?.split(|c: char| c.is_whitespace() || matches!(c, '/' | '>')).next()?.to_owned();
            if place.closed {
                let open = tag.strip_suffix("/>")?.trim_end().to_owned();
                out.replace_range(place.tag, &format!("{open}>{}</{name}>", esc(value)));
            } else {
                out.replace_range(place.inside, &esc(value));
                out.replace_range(place.tag, &tag);
            }
        }
        End::In(at) if properties => {
            let step = steps.last()?;
            out.insert_str(at, &format!("<{0} xmlns=\"{1}\">{2}</{0}>", step.name, esc(&step.space), esc(value)));
        }
        End::In(_) => return None,
    }
    Some(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(path: &str) -> Option<Binding> {
        let e = El {
            name: "w:dataBinding".into(),
            attrs: vec![
                ("w:prefixMappings".into(), "xmlns:a='urn:a' xmlns:b=\"urn:b\"".into()),
                ("w:xpath".into(), path.into()),
                ("w:storeItemID".into(), "{ABC}".into()),
            ],
            kids: Vec::new(),
        };
        Binding::of(&e)
    }

    fn set(text: &str, path: &str, value: &str, properties: bool) -> Option<String> {
        with_value(text.as_bytes(), &binding(path).unwrap().steps, value, properties).map(|bytes| String::from_utf8(bytes).unwrap())
    }

    /// The element a path leads to is found by the namespaces, whatever the part calls them, and by
    /// which of its name it is; nothing beside it changes.
    #[test]
    fn a_value_is_set_where_the_path_leads() {
        let part = r#"<?xml version="1.0"?><!-- kept --><x:form xmlns:x="urn:a" xmlns="urn:b"><row><name>One</name></row><row n='2'><name >Two</name><name/></row><other xmlns=""/></x:form>"#;
        let at = |path: &str| value(part.as_bytes(), &binding(path).unwrap().steps);
        assert_eq!(at("/a:form[1]/b:row[1]/b:name[1]").as_deref(), Some("One"));
        assert_eq!(at("/a:form/b:row[2]/b:name/text()[1]").as_deref(), Some("Two"));
        assert_eq!(at("/a:form[1]/other[1]").as_deref(), Some(""));
        assert_eq!(at("/a:form[1]/b:row[1]"), None, "it holds others");
        assert_eq!(at("/a:form[1]/b:row[3]/b:name[1]"), None);
        assert_eq!(at("/a:form[1]/a:row[1]/b:name[1]"), None);
        assert_eq!(set(part, "/a:form[1]/b:row[2]/b:name[1]", "Q & A", false).unwrap(), part.replace(">Two<", ">Q &amp; A<"));
        assert_eq!(set(part, "/a:form[1]/b:row[2]/b:name[2]", "New", false).unwrap(), part.replace("<name/>", "<name>New</name>"));
        assert_eq!(set(part, "/a:form[1]/b:row[1]/b:name[2]", "New", false), None, "only a property is made");
    }

    #[test]
    fn an_element_without_a_value_gets_one() {
        let part = r#"<f xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><s xsi:nil="true" kind="x"/></f>"#;
        let is = set(part, "/f[1]/s[1]", "Done", false).unwrap();
        assert_eq!(is, r#"<f xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><s kind="x">Done</s></f>"#);
        let made = set(r#"<x:p xmlns:x="urn:a"><x:q/></x:p>"#, "/a:p[1]/b:title[1]", "New", true).unwrap();
        assert_eq!(made, r#"<x:p xmlns:x="urn:a"><x:q/><title xmlns="urn:b">New</title></x:p>"#);
        assert_eq!(value(made.as_bytes(), &binding("/a:p[1]/b:title[1]").unwrap().steps).as_deref(), Some("New"));
    }

    #[test]
    fn a_path_that_is_no_way_from_element_to_element_is_none() {
        for path in ["", "a:form", "//a:form", "/a:form/@n", "/c:form", "/a:form[last()]", "/a:form[0]", "/*[1]"] {
            assert!(binding(path).is_none(), "{path}");
        }
        assert_eq!(binding("/a:form").unwrap().store, "{abc}");
        for broken in ["", "<a", "<f><s></f>", "text"] {
            assert_eq!(value(broken.as_bytes(), &binding("/f[1]/s[1]").unwrap().steps), None, "{broken}");
        }
    }
}
