//! A drawing object's frame as its own register of its `Inline` object, beside the `value`
//! register holding the rest of the object, so one person moving or resizing a shape or chart and
//! another formatting or editing it both keep their change (Kit Harness Protocol `KitDrawing` DR14).
//! The frame is its size and turn in the shared frame's members (`office.Frame`: `width`,
//! `height`, `rotation`, `flipH`, `flipV`) and its placement on the page, the kit's own `float`
//! (wrap, anchors, distances). Charts and diagrams split the same way. A shape's, text box's or
//! ink stroke's other members are each a field of their own on the `Inline` object
//! ([`write_members`]).

use kition_kit::kdm::Tx;
use serde_json::{Map, Value};

use crate::KdmResult;

/// The members of a serialized shape that make its frame.
const FRAME: [&str; 3] = ["width", "height", "float"];
/// The members of its placement (`float`) that are the shared frame's turn, kept at the frame's
/// top level.
const TURN: [&str; 3] = ["rotation", "flipH", "flipV"];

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

/// A shape's, text box's or ink drawing's member fields on its `Inline` object (every member but
/// its kind, its frame and its tool id, which are fields of their own), as the schema declares
/// them. Each is named as the member is (read name = write name: `inline:….fill` is what
/// `drawing.describe` calls `fill`).
pub const MEMBERS: [&str; 10] = ["geometry", "fill", "stroke", "effects", "warp", "text", "story", "ink", "connection", "vml"];

/// A shape's members other than its frame as fields of their own, one per member, so two people
/// changing two different ones of one shape at once both keep theirs (DR14); its `value` register
/// keeps only its kind. `true` when it wrote.
pub(crate) fn write_members(tx: &mut Tx, inline: &kition_kit::kdm::ObjectId, value: &Value) -> KdmResult<bool> {
    let Some(members) = value.as_object() else { return Ok(false) };
    let kept = tx.get(inline, "value")?;
    let mut wrote = false;
    // A field holds no `null` (data model C5): a `null` member is a field left out.
    for name in MEMBERS {
        let now = tx.get(inline, name)?;
        let next = members.get(name).filter(|v| !v.is_null()).cloned().unwrap_or(Value::Null);
        if !crate::write::same_json(&now, &next) {
            tx.set(inline, name, next)?;
            wrote = true;
        }
    }
    let marker = marker(value);
    if !crate::write::same_json(&kept, &marker) {
        tx.set(inline, "value", marker)?;
        wrote = true;
    }
    Ok(wrote)
}

/// Clears the member fields of an object that is not a plain shape (one that was a shape before).
/// `true` when it wrote.
pub(crate) fn clear_members(tx: &mut Tx, inline: &kition_kit::kdm::ObjectId) -> KdmResult<bool> {
    let mut wrote = false;
    for name in MEMBERS {
        if !tx.get(inline, name)?.is_null() {
            tx.set(inline, name, Value::Null)?;
            wrote = true;
        }
    }
    Ok(wrote)
}

/// A shape's `value` with its member fields (and its tool id) over it.
pub(crate) fn join_members(mut value: Value, kdm_state: &kition_kit::kdm::KdmState, inline: &kition_kit::kdm::ObjectId) -> Value {
    if !is_plain_shape(&value) {
        return value;
    }
    if let Some(map) = value.as_object_mut() {
        for name in MEMBERS.into_iter().chain(["uid"]) {
            match kdm_state.get(inline, name) {
                Ok(v) if !v.is_null() => {
                    map.insert(name.to_owned(), v);
                }
                _ => {}
            }
        }
    }
    value
}

/// Whether a serialized object is a shape, a text box or an ink stroke (its members are fields of
/// their own).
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
            "kind": "shape", "geometry": { "preset": "ellipse", "adjust": {} }, "width": 10.0, "height": 5.0,
            "float": { "wrap": "square", "rotation": 30.0, "flipH": true }, "fill": { "color": { "rgb": "#FF0000" } }
        });
        let (rest, frame) = split(v.clone());
        assert_eq!(rest, json!({ "kind": "shape", "geometry": { "preset": "ellipse", "adjust": {} }, "fill": { "color": { "rgb": "#FF0000" } } }));
        // The frame: the shared frame's size and turn, and the kit's placement.
        let frame = frame.unwrap();
        assert_eq!(frame, json!({ "width": 10.0, "height": 5.0, "rotation": 30.0, "flipH": true, "float": { "wrap": "square" } }));
        assert_eq!(join(rest, &frame), v);
        // Other objects stay whole; a missing frame leaves the value as it is.
        let img = json!({ "kind": "image", "width": 1.0 });
        assert_eq!(split(img.clone()), (img.clone(), None));
        assert_eq!(join(img.clone(), &Value::Null), img);
    }
}
