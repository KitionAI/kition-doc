//! A drawing object's frame as its own register of its `Inline` object, beside the `value`
//! register holding the rest of the object, so one person moving or resizing a shape or chart and
//! another formatting or editing it both keep their change (Kit Harness Protocol `KitDrawing` DR14).
//! The frame is its size and turn in the shared frame's members (`office.Xfrm`: `w`, `h`, `rot`,
//! `flipH`, `flipV`) and its placement on the page, the kit's own `float` (wrap, anchors,
//! distances). Charts and diagrams split the same way. A shape's, text box's or ink stroke's
//! other members are entries of its `look` map ([`write_look`]).

use kition_kit::kdm::Tx;
use serde_json::{Map, Value};

use crate::KdmResult;

/// The members of a serialized shape that make its frame.
const FRAME: [&str; 3] = ["w", "h", "float"];
/// The members of its placement (`float`) that are the shared frame's turn, kept at the frame's
/// top level.
const TURN: [&str; 3] = ["rot", "flipH", "flipV"];

/// A shape, text box or ink stroke, or a chart or diagram (`graphic`): the objects with a frame of
/// their own.
fn is_shape(v: &Value) -> bool {
    matches!(v.get("kind").and_then(Value::as_str), Some("shape" | "textBox" | "ink" | "graphic"))
}

/// A serialized inline object split into the register `value` holds and, for a shape or graphic,
/// its frame.
pub(crate) fn split(mut value: Value) -> (Value, Option<Value>) {
    if !is_shape(&value) {
        return (value, None);
    }
    let mut frame = Map::new();
    if let Some(map) = value.as_object_mut() {
        for key in FRAME {
            if let Some(v) = map.remove(key) {
                frame.insert(key.to_owned(), v);
            }
        }
    }
    if let Some(float) = frame.get_mut("float").and_then(Value::as_object_mut) {
        let turn: Vec<(String, Value)> = TURN.iter().filter_map(|k| float.remove(*k).map(|v| ((*k).to_owned(), v))).collect();
        frame.extend(turn);
    }
    (value, Some(Value::Object(frame)))
}

/// The serialized inline object from its two registers (a `frame` that is not an object, as an
/// object without a frame has, leaves `value` as it is).
pub(crate) fn join(mut value: Value, frame: &Value) -> Value {
    if let (Some(map), Some(frame)) = (value.as_object_mut(), frame.as_object()) {
        for key in FRAME {
            if let Some(v) = frame.get(key) {
                map.insert(key.to_owned(), v.clone());
            }
        }
        if let Some(float) = map.get_mut("float").and_then(Value::as_object_mut) {
            for key in TURN {
                if let Some(v) = frame.get(key) {
                    float.insert(key.to_owned(), v.clone());
                }
            }
        }
    }
    value
}

/// A shape's members other than its frame as entries of its `look` map, one per member, so two
/// people changing two different ones of one shape at once both keep theirs (DR14); its `value`
/// register keeps only its kind. `true` when it wrote.
pub(crate) fn write_look(tx: &mut Tx, inline: &kition_kit::kdm::ObjectId, value: &Value) -> KdmResult<bool> {
    let Some(members) = value.as_object() else { return Ok(false) };
    let kept = tx.get(inline, "value")?;
    let now: Map<String, Value> = tx.map_entries(inline, "look").unwrap_or_default().into_iter().collect();
    let mut wrote = false;
    // A map holds no `null` (data model C5): a `null` member is no entry.
    for (k, v) in members.iter().filter(|(k, v)| k.as_str() != "kind" && !v.is_null()) {
        if !now.get(k.as_str()).is_some_and(|h| crate::write::same_json(h, v)) {
            tx.map_set(inline, "look", k, v.clone())?;
            wrote = true;
        }
    }
    for k in now.keys().filter(|k| members.get(k.as_str()).is_none_or(Value::is_null)) {
        tx.map_delete(inline, "look", k)?;
        wrote = true;
    }
    let marker = marker(value);
    if !crate::write::same_json(&kept, &marker) {
        tx.set(inline, "value", marker)?;
        wrote = true;
    }
    Ok(wrote)
}

/// Clears the `look` map of an object that is not a plain shape (one that was a shape before).
/// `true` when it wrote.
pub(crate) fn clear_look(tx: &mut Tx, inline: &kition_kit::kdm::ObjectId) -> KdmResult<bool> {
    let keys: Vec<String> = tx.map_entries(inline, "look").unwrap_or_default().into_iter().map(|(k, _)| k).collect();
    for k in &keys {
        tx.map_delete(inline, "look", k)?;
    }
    Ok(!keys.is_empty())
}

/// A shape's `value` with its `look` entries over it.
pub(crate) fn join_look(mut value: Value, look: Vec<(String, Value)>) -> Value {
    if !is_plain_shape(&value) {
        return value;
    }
    if let Some(map) = value.as_object_mut() {
        for (k, v) in look {
            map.insert(k, v);
        }
    }
    value
}

/// Whether a serialized object is a shape, a text box or an ink stroke (its members go in `look`).
pub(crate) fn is_plain_shape(v: &Value) -> bool {
    matches!(v.get("kind").and_then(Value::as_str), Some("shape" | "textBox" | "ink"))
}

/// What the `value` register of a shape holds: its kind alone.
pub(crate) fn marker(value: &Value) -> Value {
    serde_json::json!({ "kind": value.get("kind").cloned().unwrap_or_else(|| Value::from("shape")) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shape_splits_and_joins_back() {
        let v = json!({
            "kind": "shape", "geometry": { "preset": "ellipse", "adjust": {} }, "w": 10.0, "h": 5.0,
            "float": { "wrap": "square", "rot": 30.0, "flipH": true }, "fill": { "color": { "rgb": "#FF0000" } }
        });
        let (rest, frame) = split(v.clone());
        assert_eq!(rest, json!({ "kind": "shape", "geometry": { "preset": "ellipse", "adjust": {} }, "fill": { "color": { "rgb": "#FF0000" } } }));
        // The frame: the shared frame's size and turn, and the kit's placement.
        let frame = frame.unwrap();
        assert_eq!(frame, json!({ "w": 10.0, "h": 5.0, "rot": 30.0, "flipH": true, "float": { "wrap": "square" } }));
        assert_eq!(join(rest, &frame), v);
        // Other objects stay whole; a missing frame leaves the value as it is.
        let img = json!({ "kind": "image", "w": 1.0 });
        assert_eq!(split(img.clone()), (img.clone(), None));
        assert_eq!(join(img.clone(), &Value::Null), img);
    }
}
