//! Ownership of coordinated edits and their locations in the current layout.
use std::collections::{BTreeMap, BTreeSet};

use kdm_model::{BlockIds, DocSession};
use kition_doc_engine::doc::{PartKind, Path, Pos, StoryRef};
use kition_doc_engine::{Session, layout::DocLayout};
use kition_kit::KitDocument;
use kition_kit::kdm::{KdmState, ObjectId};
use kition_kit::tools::{KitTools, ToolMods};
use serde_json::{Value, json};

use crate::DocDocument;

#[derive(Default)]
struct Owners {
    scopes: BTreeMap<String, String>,
    stories: BTreeMap<String, String>,
    blocks: BTreeMap<String, (StoryRef, Path)>,
}

impl Owners {
    fn new(session: &Session, kdm: &DocSession) -> Self {
        let mut result = Self::default();
        let ids = kdm.model().ids();
        result.blocks(&ids.body, StoryRef::Body, &[], None);
        for (&id, part) in &ids.parts {
            let scope = format!("part:{}", part.object);
            result.scopes.insert(part.object.to_string(), scope.clone());
            let coordinated = session
                .doc
                .parts
                .get(&id)
                .is_some_and(|p| matches!(p.kind, PartKind::Header | PartKind::Footer | PartKind::Footnote | PartKind::Endnote));
            if coordinated {
                result.stories.insert(part.object.to_string(), scope.clone());
            }
            result.blocks(&part.blocks, StoryRef::Part(id), &[], coordinated.then_some(scope.as_str()));
        }
        let kdm_state = kdm.kdm_state();
        for id in kdm_state.objects_of_type("Inline") {
            let scope = format!("frame:{id}");
            if let Ok(Some(chart)) = kdm_state.get(&id, "chart").map(|v| v.as_str().map(str::to_owned)) {
                if let Some(part) = result.stories.get(id.as_str()).cloned() {
                    result.stories.insert(chart.clone(), part);
                }
                result.scopes.insert(chart, scope.clone());
            }
            result.scopes.insert(id.to_string(), scope);
        }
        for id in ids.threads.values() {
            let scope = format!("thread:{id}");
            result.scopes.insert(id.to_string(), scope.clone());
            for child in kdm_state.list(id, "comments").unwrap_or_default() {
                result.scopes.insert(child.to_string(), scope.clone());
            }
        }
        for id in ids.media.values().chain(&ids.revisions) {
            result.scopes.insert(id.to_string(), format!("item:{id}"));
        }
        result
    }

    fn blocks(&mut self, blocks: &[BlockIds], story: StoryRef, prefix: &[u32], part: Option<&str>) {
        for (i, block) in blocks.iter().enumerate() {
            let mut path = prefix.to_vec();
            path.push(i as u32);
            let id = block.object.to_string();
            self.blocks.insert(id.clone(), (story, Path(path.clone())));
            if let Some(scope) = part {
                for field in std::iter::once(block).chain(&block.merged) {
                    self.stories.insert(field.object.to_string(), scope.to_owned());
                    if let Some(text) = &field.text {
                        for inline in text.inlines() {
                            self.stories.insert(inline.to_string(), scope.to_owned());
                        }
                    }
                }
            }
            let Some(table) = &block.table else { continue };
            let scope = format!("table:{}", table.object);
            for owner in std::iter::once(&block.object).chain(std::iter::once(&table.object)).chain(&table.cols) {
                if let Some(part) = part {
                    self.stories.insert(owner.to_string(), part.to_owned());
                }
                self.scopes.insert(owner.to_string(), scope.clone());
                self.blocks.insert(owner.to_string(), (story, Path(path.clone())));
            }
            for (ri, row) in table.rows.iter().enumerate() {
                if let Some(part) = part {
                    self.stories.insert(row.object.to_string(), part.to_owned());
                }
                self.scopes.insert(row.object.to_string(), scope.clone());
                self.blocks.insert(row.object.to_string(), (story, Path(path.clone())));
                for (ci, cell) in row.cells.iter().enumerate() {
                    if let Some(part) = part {
                        self.stories.insert(cell.object.to_string(), part.to_owned());
                    }
                    self.scopes.insert(cell.object.to_string(), scope.clone());
                    self.blocks.insert(cell.object.to_string(), (story, Path(path.clone())));
                    let mut inside = path.clone();
                    inside.extend([ri as u32, ci as u32]);
                    self.blocks(&cell.blocks, story, &inside, part);
                }
            }
        }
    }

    fn edit_scopes(&self, id: &str) -> Vec<String> {
        let mut scopes = BTreeSet::new();
        self.edit(id, &mut scopes);
        scopes.into_iter().collect()
    }

    fn edit(&self, id: &str, scopes: &mut BTreeSet<String>) {
        scopes.extend(self.scopes.get(id).cloned());
        scopes.extend(self.stories.get(id).cloned());
    }
}

fn root_scopes(before: &KdmState, after: &KdmState, id: &ObjectId, field: &str, scopes: &mut BTreeSet<String>) {
    match field {
        "body" | "parts" | "media" | "revisions" | "passthrough" => {}
        "styles" | "lists" => {
            let entries = |r: &KdmState| r.map_entries(id, field).unwrap_or_default().into_iter().collect::<BTreeMap<_, _>>();
            let (left, right) = (entries(before), entries(after));
            for key in left.keys().chain(right.keys()) {
                if left.get(key) != right.get(key) {
                    scopes.insert(format!("document:{field}:{key}"));
                }
            }
        }
        _ => {
            scopes.insert(format!("document:{field}"));
        }
    }
}

impl DocDocument {
    /// Plan the actual command on an isolated session. Only existing coordinated objects can be held by a peer.
    pub fn command_scopes(&mut self, command: &str, params: Value) -> Result<Vec<String>, String> {
        if !self.session.borrow().registry.get(command).is_some_and(|spec| spec.mutates) {
            return Ok(Vec::new());
        }
        self.plan_scopes(|trial| trial.execute(command, params).map(drop))
    }

    /// [`DocDocument::command_scopes`] of an agent's command: what it pastes is what its own call
    /// copied, never the person's clipboard. A lease is asked for between the steps of a call, with
    /// the person's state in place, so the copy is the last one an agent made.
    pub fn agent_command_scopes(&mut self, command: &str, params: Value) -> Result<Vec<String>, String> {
        if !self.session.borrow().registry.get(command).is_some_and(|spec| spec.mutates) {
            return Ok(Vec::new());
        }
        let own = self.own_clipboard.last();
        self.plan_scopes(|trial| {
            trial.session().swap_copied(own);
            trial.execute(command, params).map(drop)
        })
    }

    pub fn input_scopes(&mut self, name: &str, args: &[Value]) -> Result<Vec<String>, String> {
        let key = args.first().and_then(Value::as_str).unwrap_or_default();
        if name == "toolPreedit" || (name == "toolKey" && matches!(key, "Escape" | "Shift" | "Control" | "Meta" | "Alt")) {
            return Ok(Vec::new());
        }
        self.plan_scopes(|trial| {
            if name == "toolText" {
                return trial.typed(key);
            }
            let mods: ToolMods = serde_json::from_str(args.get(1).and_then(Value::as_str).unwrap_or("{}")).map_err(|e| e.to_string())?;
            trial.key(key, mods, args.get(2).and_then(Value::as_f64).unwrap_or(1.0)).map(drop)
        })
    }

    fn plan_scopes(&mut self, edit: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<Vec<String>, String> {
        self.version()?;
        let mut trial = self.fork_for_premises()?;
        trial.platform = self.platform;
        trial.editing = self.editing;
        let version = trial.session().version().map_err(|e| e.to_string())?;
        edit(&mut trial)?;
        trial.version()?;
        let old = self.session.borrow();
        let new = trial.session.borrow();
        let (Some(before), Some(after)) = (old.kdm(), new.kdm()) else { return Err("The document has no KDM state".into()) };
        // Leases and presence name KDM state objects. A command receipt can collapse a
        // table into its paragraph's tool ID and expand a JSON register into paths.
        let diff = after.kdm_state().diff_since(&version).map_err(|e| e.to_string())?;
        let owners = Owners::new(&old, before);
        let mut scopes = BTreeSet::new();
        // Creation and removal in an owned list report the child's position.
        // Inserting a row or a reply must acquire the existing owner.
        for child in diff.created.iter().chain(&diff.deleted) {
            if let Some(place) = &child.at {
                if matches!(child.ty.as_str(), "Row" | "Column" | "Cell" | "Comment") {
                    owners.edit(&place.parent, &mut scopes);
                } else if child.ty == "Block" {
                    scopes.extend(owners.stories.get(&place.parent).cloned());
                }
            }
        }
        for obj in diff.changed.iter().chain(&diff.deleted) {
            owners.edit(&obj.id, &mut scopes);
            if obj.ty == "Document" {
                let id = ObjectId::from_string(&obj.id);
                for field in &obj.fields {
                    root_scopes(before.kdm_state(), after.kdm_state(), &id, field, &mut scopes);
                }
            } else if obj.ty == "Block" && obj.fields.iter().any(|f| f == "paragraph") {
                scopes.insert(format!("paragraph:{}", obj.id));
            }
        }
        for m in diff.moved {
            owners.edit(&m.id, &mut scopes);
            for place in m.from.iter().chain(&m.to) {
                owners.edit(&place.parent, &mut scopes);
            }
        }
        Ok(scopes.into_iter().collect())
    }

    pub fn pointer_scopes(&self, x: f64, y: f64, zoom: f64) -> Vec<String> {
        let layout = self.layout();
        let areas = Self::areas(&layout);
        let page = Self::page_at(&areas, y);
        let Some(area) = areas.get(page) else { return Vec::new() };
        let (x, y) = (x - area.x, y - area.y);
        let hit = self.object_press_hit(page, x, y, zoom);
        let session = self.session.borrow();
        let Some(kdm) = session.kdm() else { return Vec::new() };
        if let Some(hit) = hit {
            let uid = session.doc.para_at(&hit.pos()).and_then(|p| p.object_at(hit.off)).and_then(|o| o.tool_uid());
            if let Some(id) = uid.and_then(|uid| {
                kdm.kdm_state().objects_of_type("Inline").into_iter().find(|id| {
                    kdm.kdm_state().get(id, "uid").ok().and_then(|v| v.as_str().and_then(kition_doc_engine::doc::ids::parse_object)) == Some(uid)
                })
            }) {
                return Owners::new(&session, kdm).edit_scopes(id.as_str());
            }
        }
        use kition_doc_engine::layout::TableZone;
        if let Some(TableZone::ColumnBorder { story, table, .. } | TableZone::RowBorder { story, table, .. }) =
            layout.table_zone(page, x as f32, y as f32, (4.0 / zoom.max(0.05)) as f32, session.sel.focus.story)
        {
            let part = match story {
                StoryRef::Body => None,
                StoryRef::Part(id) => Some(id),
            };
            if let Some(block) = kdm.model().ids().block_at(part, &table.0)
                && let Some(id) = kdm.kdm_state().get(block, "table").ok().and_then(|v| v.as_str().map(str::to_owned))
            {
                return Owners::new(&session, kdm).edit_scopes(&id);
            }
        }
        Vec::new()
    }

    pub fn object_places(&self, targets: &[String]) -> Vec<Vec<Value>> {
        let layout = self.layout();
        let session = self.session.borrow();
        let Some(kdm) = session.kdm() else { return vec![Vec::new(); targets.len()] };
        let owners = Owners::new(&session, kdm);
        let ids = kdm.model().ids();
        let revisions = std::cell::OnceCell::new();
        targets
            .iter()
            .map(|target| {
                let (kind, raw) = target.split_once(':').unwrap_or(("", target));
                let id = ObjectId::from_string(raw);
                if let Some((story, path)) = owners.blocks.get(raw) {
                    if session.doc.table(*story, path).is_some() {
                        return layout
                            .table_cells(*story, path, 0..=layout.pages.len())
                            .into_iter()
                            .map(|(page, _, _, r)| rect(page, r.x, r.y, r.w, r.h))
                            .collect();
                    }
                    if let Some(para) = session.doc.para(*story, path) {
                        let a = Pos::new(*story, path.clone(), 0);
                        return range(&layout, &session, &a, &Pos { off: para.text.len(), ..a.clone() });
                    }
                }
                if let Some(index) = ids.revisions.iter().position(|rev| rev == &id) {
                    let spans = revisions.get_or_init(|| kition_doc_engine::cmd::review::revision_ranges(&session));
                    return spans.iter().filter(|(rev, _, _)| *rev as usize == index).flat_map(|(_, a, b)| range(&layout, &session, a, b)).collect();
                }
                if let Some((key, _)) = ids.media.iter().find(|(_, media)| **media == id) {
                    return picture_places(&layout, &session, key);
                }
                if let Some(part) = kdm.model().ids().part_of(&id) {
                    let story = StoryRef::Part(part);
                    return range(&layout, &session, &session.doc.start_of(story), &session.doc.end_of(story));
                }
                if let Some(frame) = owners.scopes.get(raw).and_then(|s| s.strip_prefix("frame:")) {
                    let uid = kdm
                        .kdm_state()
                        .get(&ObjectId::from_string(frame), "uid")
                        .ok()
                        .and_then(|v| v.as_str().and_then(kition_doc_engine::doc::ids::parse_object));
                    if let Some((p, _)) = session.doc.numbered().into_iter().find(|(_, o)| o.tool_uid() == uid)
                        && let Some(hit) = layout.object(&p, session.page_hint)
                    {
                        let r = hit.bounds();
                        return vec![rect(hit.page, r.x, r.y, r.w, r.h)];
                    }
                }
                if let Some(thread) = owners.scopes.get(raw).and_then(|s| s.strip_prefix("thread:"))
                    && let Ok(anchor) = kdm.kdm_state().get(&ObjectId::from_string(thread), "anchor")
                    && let Some(object) = anchor["ids"][0].as_str()
                {
                    let resolve =
                        |id, offset: &Value| kition_doc_engine::cmd::presence::local_position(&session, id, offset.as_u64()?.try_into().ok()?);
                    // A range across paragraphs ends `props.end` characters into the last one.
                    let details = kdm.kdm_state().get(&ObjectId::from_string(thread), "props").unwrap_or(Value::Null);
                    let last = anchor["ids"].as_array().filter(|ids| ids.len() > 1).and_then(|ids| ids.last()?.as_str());
                    let end_object = last.unwrap_or(object);
                    let end_offset = details.get("end").filter(|_| last.is_some()).unwrap_or(&anchor["range"]["end"]);
                    if let (Some(a), Some(b)) = (resolve(object, &anchor["range"]["start"]), resolve(end_object, end_offset)) {
                        return range(&layout, &session, &a, &b);
                    }
                }
                if kind == "document" || kdm.kdm_state().root_id().as_ref() == Some(&id) {
                    return layout.pages.iter().enumerate().map(|(page, p)| rect(page, 0.0, 0.0, p.w, p.h)).collect();
                }
                Vec::new()
            })
            .collect()
    }
}

/// A media record can appear in several frames, including a repeated header or footer.
fn picture_places(layout: &DocLayout, session: &Session, key: &str) -> Vec<Value> {
    use kition_doc_engine::{doc::InlineObject, layout::Placed};

    let mut places = Vec::new();
    for (page, p) in layout.pages.iter().enumerate() {
        for item in p.items.iter().chain(&p.header).chain(&p.footer) {
            if let Placed::Object { story, path, off, rect: frame, spin, .. } = item
                && let Some(InlineObject::Image { media, .. }) = session.doc.para(*story, path).and_then(|p| p.object_at(*off))
                && media == key
            {
                let r = spin.bounds(*frame);
                places.push(rect(page, r.x, r.y, r.w, r.h));
            }
        }
    }
    places
}

fn rect(page: usize, x: f32, y: f32, width: f32, height: f32) -> Value {
    json!({ "page": page, "x": x, "y": y, "width": width, "height": height })
}

fn range(layout: &DocLayout, session: &Session, a: &Pos, b: &Pos) -> Vec<Value> {
    if a == b {
        return layout.caret_on(a, session.page_hint).map(|c| rect(c.page, c.x, c.top, 2.0, c.height)).into_iter().collect();
    }
    layout.selection_rects(&session.doc, a, b, session.page_hint).into_iter().map(|(page, r)| rect(page, r.x, r.y, r.w, r.h)).collect()
}
