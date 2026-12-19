//! A chart as its own `Chart` object (`KitDrawing` DR14): an `Inline` holding a chart names it in
//! its `chart` ref, and each member of the shared stored chart (`office.Chart`, `KitDrawing` 10.9:
//! `kind`, `title`, `categories`, `series`, `axes`, `kept`…) is an entry of its `parts` map, so two
//! people changing different members of one chart at once both keep their change. A read chart's
//! part stays in the package (`passthrough`); a chart made in Kition Doc keeps its part in `kept`.
//! Its drawing is not stored: every read draws the chart again from its part and stored chart
//! ([`redraw`]).

use kition_doc_doc::{Document, InlineObject};
use kition_kit::kdm::{KdmState, ObjectId, Tx};
use serde_json::{Map, Value};

use crate::KdmResult;

/// The object type.
const CHART: &str = "Chart";

/// A serialized inline object split into its `value` and, for a chart, its stored chart's members
/// (the drawing, made from them, is left out).
pub(crate) fn split(mut value: Value) -> (Value, Option<Map<String, Value>>) {
    let Some(graphic) = value.get_mut("graphic").and_then(Value::as_object_mut) else { return (value, None) };
    let Some(Value::Object(parts)) = graphic.remove("chart") else { return (value, None) };
    graphic.remove("items");
    (value, Some(parts))
}

/// The id an inline's chart object is made under: the same in every KDM state.
fn chart_id(inline: &ObjectId) -> ObjectId {
    let base: String = inline.as_str().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-')).take(120).collect();
    ObjectId::from_string(format!("{base}-chart"))
}

/// Makes inline `inline`'s chart object hold `parts` (none: no object), writing only the members
/// that differ. Answers whether it wrote.
pub(crate) fn write(tx: &mut Tx<'_>, inline: &ObjectId, parts: Option<&Map<String, Value>>) -> KdmResult<bool> {
    let stored = match tx.get(inline, "chart")? {
        Value::String(s) => Some(ObjectId::from_string(s)).filter(|o| tx.exists(o)),
        _ => None,
    };
    let Some(parts) = parts else {
        let Some(object) = stored else { return Ok(false) };
        tx.delete(&object)?;
        tx.set(inline, "chart", Value::Null)?;
        return Ok(true);
    };
    let Some(object) = stored else {
        let object = match tx.create_with_id(CHART, &chart_id(inline), Map::new()) {
            Ok(id) => id,
            Err(_) => tx.create(CHART, Map::new())?,
        };
        for (k, v) in parts.iter().filter(|(_, v)| !v.is_null()) {
            tx.map_set(&object, "parts", k, v.clone())?;
        }
        tx.set(inline, "chart", Value::String(object.as_str().to_owned()))?;
        return Ok(true);
    };
    let have: Map<String, Value> = tx.map_entries(&object, "parts")?.into_iter().collect();
    let mut wrote = false;
    // A map holds no `null` (data model C5): a `null` part is no entry.
    for (k, v) in parts.iter().filter(|(_, v)| !v.is_null()) {
        if !have.get(k).is_some_and(|had| crate::write::same_json(had, v)) {
            tx.map_set(&object, "parts", k, v.clone())?;
            wrote = true;
        }
    }
    for k in have.keys().filter(|k| parts.get(*k).is_none_or(Value::is_null)) {
        tx.map_delete(&object, "parts", k)?;
        wrote = true;
    }
    Ok(wrote)
}

/// Deletes inline `inline`'s chart object, if it has one.
pub(crate) fn delete(tx: &mut Tx<'_>, inline: &ObjectId) -> KdmResult<()> {
    if let Value::String(object) = tx.get(inline, "chart")? {
        let object = ObjectId::from_string(object);
        if tx.exists(&object) {
            tx.delete(&object)?;
        }
    }
    Ok(())
}

/// Inline `inline`'s serialized value with its stored chart put back.
pub(crate) fn join(kdm_state: &KdmState, inline: &ObjectId, mut value: Value) -> Value {
    let Ok(Value::String(object)) = kdm_state.get(inline, "chart") else { return value };
    let object = ObjectId::from_string(object);
    let Ok(entries) = kdm_state.map_entries(&object, "parts") else { return value };
    if let Some(graphic) = value.get_mut("graphic").and_then(Value::as_object_mut) {
        graphic.insert("chart".into(), Value::Object(entries.into_iter().collect()));
    }
    value
}

/// Draws every chart of `doc` again from its part and stored chart (the KDM state stores no drawing
/// for them).
pub(crate) fn redraw(doc: &mut Document) {
    let theme = doc.theme_colors();
    let mut todo = Vec::new();
    for (pos, o) in doc.shapes() {
        if let InlineObject::Graphic { w, h, graphic, .. } = o
            && graphic.chart.is_some()
        {
            let items = kition_doc_docx::chart_part(doc, graphic)
                .map(|part| kition_doc_docx::chart_part_items(&part, graphic.chart.as_deref(), &theme, *w, *h))
                .unwrap_or_default();
            todo.push((pos, items, *w, *h));
        }
    }
    for (pos, items, w, h) in todo {
        if let Ok(para) = doc.para_mut(pos.story, &pos.path)
            && let Some(InlineObject::Graphic { graphic, .. }) = para.object_at_mut(pos.off)
        {
            let g = std::sync::Arc::make_mut(graphic);
            g.items = items;
            (g.w, g.h) = (w, h);
        }
    }
}
