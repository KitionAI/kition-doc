//! KDM state -> `Document`. First the objects every reference can name get their local ids — the
//! one [`Known`] remembers for each, else a fresh one — then the fields are read, translating every
//! reference stored as data. A list entry whose object is gone, and every object after its first
//! listing anywhere in the document, is skipped.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use kition_doc_doc::numbering::{AbstractNum, Num};
use kition_doc_doc::styles::{Style, StyleSheet};
use kition_doc_doc::table::{Cell, Row};
use kition_doc_doc::{Block, Blocks, Document, InlineObject, Numbering, Paragraph, Part, PartKind, Revision, Table};
use kition_kit::kdm::{KdmError, KdmState, ObjectId, TextRun};
use kition_kit::session::BlobSource;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::ids::{BlockIds, CellIds, Ids, Known, Minter, PartIds, RowIds, TableIds};
use crate::pieces::{Composition, compose, has_anchor, layout};
use crate::refs::{Locals, inline_from, para_from_meta};
use crate::text::{INLINE, ParaText, TEXT, merged, para_parts};
use crate::write::MAX_DEPTH;
use crate::{KdmResult, MediaCache, kdm_err, root_id};

/// The hash of no bytes at all.
const NO_BYTES: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Reads the whole document with fresh local ids. A blob `blobs` lacks (it has not arrived yet)
/// reads as empty bytes.
pub fn read_document(kdm_state: &KdmState, blobs: &dyn BlobSource) -> KdmResult<(Document, Ids)> {
    let (doc, ids, _) = read_with(kdm_state, blobs, &Known::default(), &MediaCache::new())?;
    Ok((doc, ids))
}

/// Reads the whole document, giving every object `known` remembers the local id it had.
pub fn read_document_known(kdm_state: &KdmState, blobs: &dyn BlobSource, known: &Known) -> KdmResult<(Document, Ids)> {
    let (doc, ids, _) = read_with(kdm_state, blobs, known, &MediaCache::new())?;
    Ok((doc, ids))
}

/// `null` (a field never written) reads as `T`'s default.
fn from<T: DeserializeOwned + Default>(value: Value) -> KdmResult<T> {
    if value.is_null() { Ok(T::default()) } else { serde_json::from_value(value).map_err(kdm_err) }
}

pub(crate) fn part_kind(name: &str) -> PartKind {
    match name {
        "footer" => PartKind::Footer,
        "footnote" => PartKind::Footnote,
        "endnote" => PartKind::Endnote,
        "textBox" => PartKind::TextBox,
        _ => PartKind::Header,
    }
}

/// `key`, or `stem_2.ext`, `stem_3.ext`… if `used` has it.
fn unique_key(key: &str, used: &HashSet<String>) -> String {
    if !used.contains(key) {
        return key.to_owned();
    }
    let (stem, ext) = key.rsplit_once('.').map_or((key, None), |(s, e)| (s, Some(e)));
    (2u32..)
        .map(|n| match ext {
            Some(ext) => format!("{stem}_{n}.{ext}"),
            None => format!("{stem}_{n}"),
        })
        .find(|k| !used.contains(k))
        .unwrap_or_else(|| format!("{key}_dup"))
}

/// A listed block, before the paragraphs' pieces are known.
enum Pending {
    Table(ObjectId),
    /// A table whose table object is gone.
    Empty,
    /// A paragraph: its register and its field's runs.
    Text(Value, Vec<TextRun>),
}

/// What a document names and has no bytes of ([`kition_doc_doc::NotHere`]): empty until they arrive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missing {
    /// The hashes of the blobs.
    pub blobs: BTreeSet<String>,
    /// The pictures they are, by their keys in [`Document::media`].
    pub media: BTreeSet<String>,
    /// The package parts they are, by their keys in [`Document::passthrough`].
    pub parts: BTreeSet<String>,
    /// The keys of the pictures and the parts each blob is, by its hash.
    pub keys: BTreeMap<String, BTreeSet<String>>,
}

impl Missing {
    pub(crate) fn of(document: &Document) -> Self {
        let not_here = &document.not_here;
        let mut out = Self {
            media: not_here.media.keys().filter(|key| document.picture_not_here(key).is_some()).cloned().collect(),
            parts: not_here.parts.keys().filter(|key| document.part_not_here(key).is_some()).cloned().collect(),
            ..Self::default()
        };
        let pictures = out.media.iter().filter_map(|key| Some((key, document.picture_not_here(key)?)));
        let parts = out.parts.iter().filter_map(|key| Some((key, document.part_not_here(key)?)));
        for (key, named) in pictures.chain(parts) {
            if let Some(hash) = named["asset"].as_str().and_then(kition_kit::kdm::asset::asset_hash_of) {
                out.blobs.insert(hash.to_owned());
                out.keys.entry(hash.to_owned()).or_default().insert(key.clone());
            }
        }
        out
    }
}

struct Reader<'r> {
    kdm_state: &'r KdmState,
    blobs: &'r dyn BlobSource,
    cache: &'r MediaCache,
    new_cache: MediaCache,
    seen: HashSet<ObjectId>,
    locals: Locals,
}

/// Also answers the media bytes read (a cache for the next read).
pub(crate) fn read_with(kdm_state: &KdmState, blobs: &dyn BlobSource, known: &Known, cache: &MediaCache) -> KdmResult<(Document, Ids, MediaCache)> {
    let root = root_id();
    if !kdm_state.exists(&root) {
        return Err(KdmError::NotFound(root.to_string()));
    }
    let mut r = Reader { kdm_state, blobs, cache, new_cache: MediaCache::new(), seen: HashSet::new(), locals: Locals::default() };
    let mut ids = Ids::default();

    // Local ids of everything a reference can name.
    for (i, object) in r.live(&root, "revisions")?.into_iter().enumerate() {
        r.locals.revisions.insert(object.as_str().to_owned(), u32::try_from(i).unwrap_or(u32::MAX));
        ids.revisions.push(object);
    }
    let mut part_minter = Minter::new(known.max_part);
    let mut parts = Vec::new();
    for object in r.live(&root, "parts")? {
        let id = part_minter.mint(known.parts.get(&object).copied());
        r.locals.parts.insert(object.as_str().to_owned(), id);
        parts.push((id, object));
    }
    let comment_minter = Minter::with_zero(known.max_comment);
    let mut media = Vec::new();
    let mut keys = HashSet::new();
    for object in r.live(&root, "media")? {
        let key = unique_key(kdm_state.get(&object, "key")?.as_str().unwrap_or("image"), &keys);
        keys.insert(key.clone());
        r.locals.media.insert(object.as_str().to_owned(), key.clone());
        media.push((key, object));
    }
    let numbering = r.lists(&root, known, &mut ids)?;

    // The document's own registers.
    let mut doc = Document {
        body: Vec::new(),
        last_section: from(r.translated(&root, "lastSection")?)?,
        parts: BTreeMap::new(),
        styles: r.styles(&root)?,
        numbering,
        comments: Default::default(),
        revisions: Vec::new(),
        settings: from(kdm_state.get(&root, "settings")?)?,
        properties: from(kdm_state.get(&root, "properties")?)?,
        sources: from(kdm_state.get(&root, "sources")?)?,
        custom_props_kept: from(kdm_state.get(&root, "customPropsKept")?)?,
        theme: match kdm_state.get(&root, "theme")? {
            Value::Null => kition_doc_doc::default_theme(),
            v => from(v)?,
        },
        color_map: from(kdm_state.get(&root, "colorMap")?)?,
        media: BTreeMap::new(),
        passthrough: BTreeMap::new(),
        not_here: Default::default(),
    };
    if let Value::Object(map) = kdm_state.get(&root, "passthrough")? {
        for (key, entry) in map {
            let bytes = r.bytes(&entry["asset"]).unwrap_or_else(|| {
                doc.not_here.parts.insert(key.clone(), entry.clone());
                Arc::default()
            });
            doc.passthrough.insert(key, bytes);
        }
    }
    doc.settings.font_panoses = kition_doc_docx::font_panoses(&doc);
    for (key, object) in media {
        let asset = kdm_state.get(&object, "asset")?;
        let bytes = match r.bytes(&asset) {
            Some(bytes) => bytes,
            None => {
                let named = serde_json::json!({ "asset": asset, "mime": kdm_state.get(&object, "mime")? });
                doc.not_here.media.insert(key.clone(), named);
                Arc::default()
            }
        };
        doc.media.insert(key.clone(), bytes);
        ids.media.insert(key, object);
    }
    for object in &ids.revisions {
        doc.revisions.push(from::<Revision>(kdm_state.get(object, "props")?)?);
    }

    // Blocks.
    let (body, body_ids) = r.blocks(&root, "body", 0)?;
    doc.body = body;
    ids.body = body_ids;
    for (id, object) in parts {
        let kind = part_kind(kdm_state.get(&object, "kind")?.as_str().unwrap_or("header"));
        let (blocks, block_ids) = r.blocks(&object, "blocks", 0)?;
        doc.parts.insert(id, Part { kind, blocks });
        ids.parts.insert(id, PartIds { object, blocks: block_ids });
    }

    // Comment threads (rule M23), and their anchors placed in the paragraphs.
    let mut minters = crate::comments::Minters { comments: comment_minter, parts: part_minter };
    crate::comments::read(kdm_state, &mut doc, &mut ids, &mut minters, known, &mut r.locals, &mut r.seen)?;
    crate::charts::redraw(&mut doc);
    Ok((doc, ids, r.new_cache))
}

impl Reader<'_> {
    /// The styles (see `Writer::write_styles`): the `styleDefaults` register, then the `styles`
    /// entries by their order (then key). A KDM state whose styles were never written (a script's)
    /// reads with the built-in styles.
    fn styles(&self, root: &ObjectId) -> KdmResult<StyleSheet> {
        let mut defaults = self.translated(root, "styleDefaults")?;
        let unwritten = defaults.is_null() && self.kdm_state.map_entries(root, "styles")?.is_empty();
        if unwritten {
            return Ok(StyleSheet::default());
        }
        let mut sheet = StyleSheet::empty();
        if let Some(map) = defaults.as_object_mut() {
            sheet.default_chr = from(map.remove("defaultMarks").unwrap_or(Value::Null))?;
            sheet.default_para = from(map.remove("defaultParagraph").unwrap_or(Value::Null))?;
        }
        let mut entries: Vec<(f64, String, Value)> = self
            .kdm_state
            .map_entries(root, "styles")?
            .into_iter()
            .filter_map(|(key, v)| {
                Some((v.get("order").and_then(Value::as_f64).unwrap_or(f64::MAX), key, v.get("style").filter(|s| s.is_object())?.clone()))
            })
            .collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, _, mut style) in entries {
            self.locals.translate(&mut style);
            sheet.styles.push(from::<Style>(style)?);
        }
        Ok(sheet)
    }

    /// The lists (see `Writer::write_lists`): the `lists` entries by their order (then key), then
    /// the `numbering` register's rest. An abstract list is read once, from the first entry that
    /// holds it; every list and abstract list gets its local id ([`Known`]), and the lists' ids go
    /// to `self.locals` for the paragraphs that name them.
    fn lists(&mut self, root: &ObjectId, known: &Known, ids: &mut Ids) -> KdmResult<Numbering> {
        let mut entries: Vec<(f64, String, Value)> = self
            .kdm_state
            .map_entries(root, "lists")?
            .into_iter()
            .filter(|(_, v)| v.is_object())
            .map(|(key, v)| (v.get("order").and_then(Value::as_f64).unwrap_or(f64::MAX), key, v))
            .collect();
        entries.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut rest = self.kdm_state.get(root, "numbering")?;
        self.locals.translate(&mut rest);

        // Abstract lists first, so every list finds its own.
        let mut minter = Minter::with_zero(known.max_abstract);
        let mut keys: HashMap<String, u32> = HashMap::new();
        let mut abstracts = Vec::new();
        let mut take = |mut v: Value, abstracts: &mut Vec<AbstractNum>| -> KdmResult<()> {
            let key = v.get("id").and_then(Value::as_str).map(str::to_owned);
            let id = match &key {
                Some(key) if keys.contains_key(key) => return Ok(()),
                Some(key) => {
                    let id = minter.mint(known.abstracts.get(key).copied());
                    keys.insert(key.clone(), id);
                    ids.abstracts.insert(id, key.clone());
                    id
                }
                None => minter.mint(None),
            };
            if let Some(map) = v.as_object_mut() {
                map.insert("id".into(), Value::from(id));
            }
            abstracts.push(from::<AbstractNum>(v)?);
            Ok(())
        };
        for (_, _, entry) in &mut entries {
            self.locals.translate(entry);
            if let Some(v) = entry.get("definition").filter(|v| v.is_object()) {
                take(v.clone(), &mut abstracts)?;
            }
        }
        if let Some(items) = rest.get("definitions").and_then(Value::as_array) {
            for v in items.iter().filter(|v| v.is_object()) {
                take(v.clone(), &mut abstracts)?;
            }
        }

        let mut minter = Minter::new(known.max_num);
        let abstract_id = |v: &mut Value| {
            if let Some(slot) = v.get_mut("definition")
                && let Some(key) = slot.as_str()
            {
                // An abstract list no entry holds names nothing.
                *slot = Value::from(keys.get(key).copied().unwrap_or(u32::MAX));
            }
        };
        let mut nums = Vec::new();
        for (_, key, entry) in entries {
            let Some(mut v) = entry.get("list").filter(|v| v.is_object()).cloned() else { continue };
            let id = match self.locals.nums.get(&key) {
                Some(id) => *id,
                None => {
                    let id = minter.mint(known.nums.get(&key).copied());
                    self.locals.nums.insert(key.clone(), id);
                    ids.nums.insert(id, key);
                    id
                }
            };
            if let Some(map) = v.as_object_mut() {
                map.insert("id".into(), Value::from(id));
            }
            abstract_id(&mut v);
            nums.push(from::<Num>(v)?);
        }
        if let Some(items) = rest.get("lists").and_then(Value::as_array) {
            for v in items.iter().filter(|v| v.is_object()) {
                let mut v = v.clone();
                abstract_id(&mut v);
                nums.push(from::<Num>(v)?);
            }
        }
        Ok(Numbering { abstracts, nums })
    }

    /// The list's objects that exist and were not listed before (anywhere in this read).
    fn live(&mut self, owner: &ObjectId, field: &str) -> KdmResult<Vec<ObjectId>> {
        let items = self.kdm_state.list(owner, field)?;
        Ok(items.into_iter().filter(|o| self.kdm_state.exists(o) && self.seen.insert(o.clone())).collect())
    }

    fn translated(&self, object: &ObjectId, field: &str) -> KdmResult<Value> {
        let mut v = self.kdm_state.get(object, field)?;
        self.locals.translate(&mut v);
        Ok(v)
    }

    /// The bytes an asset reference (`kition-asset:<sha256>`) names, from the session's store. No
    /// reference (or not one) reads as empty bytes, and so does the reference of a part that holds
    /// none (nobody has to keep nothing). `None`: an asset the editor has not handed over yet (it
    /// reads it from the host), not cached, so it is read again once it arrives.
    fn bytes(&mut self, reference: &Value) -> Option<Arc<Vec<u8>>> {
        let Some(hash) = reference.as_str().and_then(kition_kit::kdm::asset::asset_hash_of).map(str::to_owned) else {
            return Some(Arc::default());
        };
        let data = match self.cache.get(&hash).or_else(|| self.new_cache.get(&hash)) {
            Some(data) => data.clone(),
            None => match self.blobs.get(&hash) {
                Some(bytes) => Arc::new(bytes.to_vec()),
                None if hash == NO_BYTES => Arc::default(),
                None => return None,
            },
        };
        self.new_cache.insert(hash, data.clone());
        Some(data)
    }

    fn blocks(&mut self, owner: &ObjectId, field: &str, depth: usize) -> KdmResult<(Blocks, Vec<BlockIds>)> {
        if depth > MAX_DEPTH {
            return Ok((Vec::new(), Vec::new()));
        }
        let objects = self.live(owner, field)?;
        // First every block's kind, and each text paragraph's field: a split anchor's tail shows
        // in another paragraph of the list, and a merged paragraph in the one before it (`pieces`).
        let mut pending = Vec::with_capacity(objects.len());
        let mut list = Vec::new();
        let mut fields: HashMap<ObjectId, Composition> = HashMap::new();
        for object in objects {
            let is_table = self.kdm_state.get(&object, "kind")?.as_str() == Some("table");
            let table = if is_table {
                match self.kdm_state.get(&object, "table")? {
                    Value::String(t) if self.kdm_state.exists(&ObjectId::from_string(t.as_str())) => Some(ObjectId::from_string(t)),
                    _ => None,
                }
            } else {
                None
            };
            let entry = match table {
                Some(table) => Pending::Table(table),
                // A table whose table object is gone reads as an empty paragraph (written anew
                // when next written).
                None if is_table => Pending::Empty,
                None => {
                    // A register never written (a script's or another writer's paragraph made
                    // with only its text) reads as the default properties, and the text is kept.
                    let v = self.translated(&object, "paragraph")?;
                    let runs = self.kdm_state.text_delta(&object, TEXT)?;
                    if has_anchor(&runs) {
                        fields.insert(object.clone(), compose(&runs));
                    }
                    list.push((object.clone(), true));
                    Pending::Text(v, runs)
                }
            };
            if !matches!(entry, Pending::Text(..)) {
                list.push((object.clone(), false));
            }
            pending.push((object, entry));
        }
        let layout = layout(&list, &fields);
        if !layout.is_empty() {
            for (object, entry) in &pending {
                if let Pending::Text(_, runs) = entry {
                    fields.entry(object.clone()).or_insert_with(|| compose(runs));
                }
            }
        }

        let mut blocks = Vec::with_capacity(pending.len());
        let mut ids = Vec::with_capacity(pending.len());
        for (object, entry) in pending {
            match entry {
                Pending::Table(table) => {
                    let (mut t, table_ids) = self.table(table, depth)?;
                    t.wrap = crate::refs::wrap_from(&self.kdm_state.get(&object, "wrap")?);
                    // The block's id is the table's own (`table:…`).
                    t.id = self.kdm_state.get(&object, "id")?.as_str().and_then(kition_doc_doc::ids::parse_table);
                    blocks.push(Arc::new(Block::Table(t)));
                    ids.push(BlockIds::new(object, Some(table_ids), None));
                }
                Pending::Empty => {
                    blocks.push(Arc::new(Block::Para(Paragraph::new())));
                    ids.push(BlockIds::new(object, None, None));
                }
                Pending::Text(v, runs) => {
                    if layout.holder.contains_key(&object) {
                        // Merged: shown in its holder, the block before it.
                        let merged = BlockIds::new(object, None, Some(ParaText::new(runs)));
                        match ids.last_mut() {
                            Some(holder) => holder.merged.push(merged),
                            None => return Err(kdm_err("a merged paragraph without a holder")),
                        }
                        continue;
                    }
                    let mut p = match (layout.pieces.get(&object), fields.get(&object)) {
                        (Some(pieces), _) => {
                            let shown: Vec<TextRun> = pieces
                                .iter()
                                .flat_map(|piece| fields.get(&piece.object).map(|c| c.piece(piece.tail).to_vec()).unwrap_or_default())
                                .collect();
                            self.paragraph(&v, &merged(shown))?
                        }
                        (None, Some(c)) => self.paragraph(&v, &c.visible)?,
                        (None, None) => self.paragraph(&v, &runs)?,
                    };
                    p.wrap = crate::refs::wrap_from(&self.kdm_state.get(&object, "wrap")?);
                    blocks.push(Arc::new(Block::Para(p)));
                    ids.push(BlockIds::new(object, None, Some(ParaText::new(runs))));
                }
            }
        }
        Ok((blocks, ids))
    }

    /// A paragraph: its register (`meta`, translated) and its text field's runs.
    fn paragraph(&self, meta: &Value, runs: &[TextRun]) -> KdmResult<Paragraph> {
        paragraph_of(self.kdm_state, &self.locals, meta, runs)
    }

    fn table(&mut self, object: ObjectId, depth: usize) -> KdmResult<(Table, TableIds)> {
        let mut t = Table { id: None, props: from(self.translated(&object, "props")?)?, grid: Vec::new(), rows: Vec::new(), wrap: Vec::new() };
        let cols = self.live(&object, "columns")?;
        for col in &cols {
            // A width a merge left unreadable reads as 0 (the layout sizes such a column).
            t.grid.push(self.kdm_state.get(col, "width")?.as_f64().map_or(0.0, |w| w as f32));
        }
        let mut row_ids = Vec::new();
        for row in self.live(&object, "rows")? {
            let mut r = Row {
                props: from(self.translated(&row, "props")?)?,
                cells: Vec::new(),
                wrap: crate::refs::wrap_from(&self.kdm_state.get(&row, "wrap")?),
            };
            let mut cell_ids = Vec::new();
            for cell in self.live(&row, "cells")? {
                let props = from(self.translated(&cell, "props")?)?;
                let (blocks, block_ids) = self.blocks(&cell, "blocks", depth + 1)?;
                r.cells.push(Cell { props, blocks });
                cell_ids.push(CellIds { object: cell, blocks: block_ids });
            }
            t.rows.push(r);
            row_ids.push(RowIds { object: row, cells: cell_ids });
        }
        Ok((t, TableIds { object, cols, rows: row_ids }))
    }
}

/// A paragraph: its register (`meta`, translated) and its text field's runs, its inline objects
/// read from `kdm_state`.
fn paragraph_of(kdm_state: &KdmState, locals: &Locals, meta: &Value, runs: &[TextRun]) -> KdmResult<Paragraph> {
    let mut p = para_from_meta(meta)?;
    let mut inline = |id: &str| -> Option<InlineObject> {
        let object = ObjectId::from_string(id);
        if !kdm_state.exists(&object) || kdm_state.object_type(&object).ok()?.as_str() != INLINE {
            return None;
        }
        let v = kdm_state.get(&object, "value").ok()?;
        let v = crate::frames::join_members(v, kdm_state, &object);
        let v = crate::charts::join(kdm_state, &object, v);
        let mut v = crate::frames::join(v, &kdm_state.get(&object, "frame").unwrap_or(serde_json::Value::Null));
        locals.translate(&mut v);
        inline_from(&v).ok()
    };
    let (text, runs, objects) = para_parts(runs, locals, &mut inline);
    p.text = text;
    p.runs = runs;
    p.objects = objects;
    Ok(p)
}

/// Most paragraphs a change may name for [`patch_paragraphs`] to read them alone.
const MOST_PATCHED: usize = 64;

/// When a change the KDM state took (an undo, a redo, another writer's edit) changed only text
/// paragraphs, each still where it was in its list and holding no split or merged text (`pieces`),
/// and none of their comment ranges runs on into another paragraph: those paragraphs read again
/// into `doc` and `ids` (their comment ranges placed again from their threads), and `true`.
/// `false`, changing nothing, when the view is to be read whole.
pub(crate) fn patch_paragraphs(kdm_state: &KdmState, changed: &BTreeSet<ObjectId>, doc: &mut Document, ids: &mut Ids) -> KdmResult<bool> {
    if changed.is_empty() || changed.len() > MOST_PATCHED {
        return Ok(false);
    }
    let mut positions = crate::caret::Positions::new(ids);
    let mut found = Vec::new();
    for object in changed {
        if !kdm_state.exists(object) || kdm_state.object_type(object)? != "Block" || kdm_state.get(object, "kind")?.as_str() == Some("table") {
            return Ok(false);
        }
        let Some((part, path)) = positions.find_block(object) else { return Ok(false) };
        found.push((object.clone(), part, path));
    }
    let locals = Locals::of_ids(ids);
    let mut read = Vec::with_capacity(found.len());
    let mut anchors: Vec<(ObjectId, Value, Value, u32)> = Vec::new();
    for (object, part, path) in found {
        let story = part.map_or(kition_doc_doc::StoryRef::Body, kition_doc_doc::StoryRef::Part);
        let Some((blocks, index)) = ids.list_at(part, &path) else { return Ok(false) };
        let Some(was) = blocks.get(index) else { return Ok(false) };
        let composed = blocks.iter().any(|b| !b.merged.is_empty() || b.text.as_ref().is_some_and(|t| has_anchor(t.runs())));
        if was.object != object || was.table.is_some() || composed {
            return Ok(false);
        }
        let runs = kdm_state.text_delta(&object, TEXT)?;
        if has_anchor(&runs) {
            return Ok(false);
        }
        // Its comment ranges, both ends in it (else the view is read whole).
        let Some(old) = doc.para(story, &kition_doc_doc::Path(path.clone())) else { return Ok(false) };
        let mut ends: BTreeMap<u32, (bool, bool)> = BTreeMap::new();
        for o in &old.objects {
            match o {
                InlineObject::CommentStart { id } => ends.entry(*id).or_default().0 = true,
                InlineObject::CommentEnd { id } => ends.entry(*id).or_default().1 = true,
                _ => {}
            }
        }
        for (comment, (start, end)) in ends {
            let Some(item) = ids.comments.get(&comment) else { return Ok(false) };
            if !(start && end) || changed.contains(item) {
                return Ok(false);
            }
            let (anchor, details) = match ids.threads.get(&comment) {
                Some(thread) => (kdm_state.get(thread, "anchor")?, kdm_state.get(thread, "props")?),
                None => {
                    let props = kdm_state.get(item, "props")?;
                    (props.get("anchor").cloned().unwrap_or(Value::Null), props.get("anchorProps").cloned().unwrap_or(Value::Null))
                }
            };
            if anchor.is_object() {
                anchors.push((item.clone(), anchor, details, comment));
            }
        }
        let meta = {
            let mut v = kdm_state.get(&object, "paragraph")?;
            locals.translate(&mut v);
            v
        };
        let mut p = paragraph_of(kdm_state, &locals, &meta, &runs)?;
        p.wrap = crate::refs::wrap_from(&kdm_state.get(&object, "wrap")?);
        read.push((story, part, path, object, p, runs));
    }
    // Every paragraph read: the view takes them (nothing above can fail any more).
    for (story, part, path, object, p, runs) in read {
        if let Some(b) = ids.block_ids_mut(part, &path) {
            *b = BlockIds::new(object, None, Some(ParaText::new(runs)));
        }
        if let Ok(slot) = doc.para_mut(story, &kition_doc_doc::Path(path)) {
            *slot = p;
        }
    }
    crate::comments::place(doc, ids, &anchors, &locals);
    Ok(true)
}
