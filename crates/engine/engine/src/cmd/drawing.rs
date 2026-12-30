//! `drawing.*`: the Kit Harness Protocol's `KitDrawing 1.0` commands over the document's shapes and
//! text boxes, through the drawing model Kition's kits share (`kition-office-core`). A shape is named
//! by its id in the document (`uid`, kept in DOCX as its drawing id); its frame is where layout puts
//! it, in points on its page (`placement.page`), and a changed frame goes through `arrange.bounds`,
//! so a moved object floats and anchors to the paragraph under it as a drag does. Each command is
//! one undo step (the commands it runs push none of their own).
//!
//! Charts (`KitDrawing 1.1`) are stored as the shared stored chart (`Graphic::chart`) and described
//! through its conversion to the description; `drawing.chart` patches the chart's part to the new
//! description, so what the description leaves out stays, stores the patched part read again, and
//! draws it again.

use std::collections::{HashMap, HashSet};

use kition_doc_doc::drawing::{DrawingKind, Fill, Geom, Line};
use kition_doc_doc::graphic::{Graphic, GraphicKind, TextFrame, VerticalAlign};
use kition_doc_doc::para::{Float, InlineObject, Wrap};
use kition_doc_doc::{Block, CharProps, Document, Paragraph, PartKind, Pos, Rgb, StoryRef, para_block};
use kition_office_core::Xfrm;
use kition_office_core::chart::{ChartSpec, codec};
use kition_office_core::model::{self as dm, DrawingObject};
use kition_office_core::ops::{DrawingError, DrawingOp};
use serde_json::{Value, json};

use super::drawing_lists::Lists;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("drawing.describe", "Describe Drawing Objects", "", describe)
            .params(r#"{"ids"?: [id]} (default: the selected objects, else (a caret, not a selection) every object in the document)"#)
            .pure(),
        CommandSpec::new("drawing.insert", "Insert Drawing Object", "", |s, v| {
            let r = insert(s, v)?;
            on_top(s, &r)?;
            Ok(r)
        })
        .params(
            r#"{"kind"?: "shape"|"textBox"|"chart"|"picture", "picture"?: {path, description?} (an image file of the workspace, for a picture), "geometry"?: {"preset", "adjust"?}, "frame"?: {x,y,width,height,rotation?,flipH?,flipV?} (points on page "placement.page"; without x/y the object goes in line at the caret, or at the top left of the text of "placement.page" when the caret is on another page), "placement"?: {"page"?: "page:<n>" (the page's id, from 1), "wrap"?: "inline"|"square"|"tight"|"through"|"topAndBottom"|"behindText"|"inFrontOfText"}, "fill"?, "stroke"?, "text"?, "chart"?: {kind?, grouping?, title?, categories? (a scatter chart's X values, numbers as texts), series?: [{name, values, color?}], legend?, labels?: {value?, position?, numberFormat?}, axes?: [{id (1 the category axis, 2 the value axis), title?, majorGridlines?, min?, max?, major?}]}}"#,
        ),
        CommandSpec::new("drawing.delete", "Delete Drawing Objects", "", |s, v| apply(s, "drawing.delete", v)).params(r#"{"ids": [id]}"#),
        CommandSpec::new("drawing.transform", "Transform Drawing Objects", "", |s, v| apply(s, "drawing.transform", v))
            .params(r#"{"ids": [id], "frame"? | "dx"?, "dy"?, "rotateBy"?, "flipH"?, "flipV"?}"#),
        CommandSpec::new("drawing.format", "Format Drawing Objects", "", |s, v| apply(s, "drawing.format", v)).params(r#"{"ids": [id], "fill"?, "stroke"?, "geometry"?, "effects"?, "placement"?, "picture"?: {description} (a picture's alternative text)}"#),
        CommandSpec::new("drawing.text", "Set Drawing Object Text", "", |s, v| apply(s, "drawing.text", v)).params(r#"{"ids": [id], "text"?: string | {"paragraphs", "verticalAlign"?, "insets"?, …}, "warp"?}"#),
        CommandSpec::new("drawing.reconnect", "Reconnect Connector", "", |s, v| apply(s, "drawing.reconnect", v))
            .params(r#"{"ids": [one id], "end": "start" | "end", "to"?: id, "site"?: n, "point"?: [x, y]}"#),
        CommandSpec::new("drawing.connect", "Connect Drawing Objects", "", connect)
            .params(r#"{"from": id, "to": id, "fromSite"?, "toSite"?, "geometry"?: {"preset": "straightConnector1"|"bentConnector3"|"curvedConnector3"}} (floating shapes)"#),
        CommandSpec::new("drawing.group", "Group Drawing Objects", "", group)
            .params(r#"{"ids": [id]} (two or more floating shapes and pictures in the body, on one page)"#),
        CommandSpec::new("drawing.ungroup", "Ungroup Drawing Objects", "", ungroup).params(r#"{"ids": [id]} (groups)"#),
        CommandSpec::new("drawing.arrange", "Arrange Drawing Objects", "", arrange)
            .params(r#"{"ids": [id], "order": "front"|"back"|"forward"|"backward"} (floating objects; an inline one has no place in the stack)"#),
        // Insert › Chart: `drawing.insert` of a chart of a type, with its data when given.
        CommandSpec::new("chart.insert", "Chart", "Insert › Illustrations", |s, v| insert(s, &chart_insert(v)?))
            .params(r#"{"kind"?: "column"|"stackedColumn"|"percentColumn"|"bar"|"stackedBar"|"percentBar"|"line"|"lineMarkers"|"stackedLine"|"area"|"stackedArea"|"pie"|"doughnut"|"scatter"|"radar", "title"?: text|null, "categories"?, "series"?: [{name, values, color?}], "legend"?, "labels"?: {value?, position?, numberFormat?}, "axes"?: [{id (1 the category axis, 2 the value axis), title?, majorGridlines?, min?, max?, major?}], "width"?: pt, "height"?: pt} (in line at the caret, which stays after it; without data, two sample series over three categories)"#),
        CommandSpec::new("drawing.chart", "Change Chart", "", |s, v| apply(s, "drawing.chart", v)).params(
            r#"{"ids": [id], "kind"?, "title"?: text|null, "legend"?: "top"|"bottom"|"left"|"right"|"topRight"|null, "grouping"?, "labels"?: {value?, position?, numberFormat?}, "axes"?: [{id (1 the category axis, 2 the value axis, 4 the secondary value axis: there once a series is secondary, in this call too), title?, majorGridlines?, min?, max?, major?, numberFormat?, hidden?}], "categories"? (a scatter chart's X values, numbers as texts), "series"?: [{name, values, color?}], "seriesFormat"?: [{index, color?, lineWidth?, marker?, smooth?, kind?, secondary? (true: drawn against axis 4), trendline?: {kind: "linear"|"exponential"|"logarithmic"|"polynomial"|"power"|"movingAverage", order?, period?, forward?, backward?}|null, errorBars?: {kind: "fixedValue"|"percentage"|"standardDeviation"|"standardError", value?}|null}]}"#,
        ),
    ]
}

/// `chart.insert`'s parameters as `drawing.insert`'s: `kind` is the chart's kind, `width` and
/// `height` its frame, and the rest its description (`drawing.chart`'s members).
fn chart_insert(v: &Value) -> Result<Value, CmdError> {
    let mut chart = match v {
        Value::Object(m) => m.clone(),
        Value::Null => serde_json::Map::new(),
        _ => return Err(CmdError::Params("chart.insert: parameters are an object".into())),
    };
    if chart.contains_key("type") {
        return Err(CmdError::Params("chart.insert: the chart's kind is `kind` (column, bar, line, pie…), not `type`".into()));
    }
    let kind = chart.remove("kind").unwrap_or_else(|| json!("column"));
    chart.insert("kind".into(), kind);
    let (w, h) = (chart.remove("width"), chart.remove("height"));
    let mut out = json!({ "kind": "chart", "chart": chart });
    if w.is_some() || h.is_some() {
        let num = |x: Option<Value>, name: &str, default: f64| match x {
            None => Ok(default),
            Some(x) => x.as_f64().ok_or_else(|| CmdError::Params(format!("chart.insert: `{name}` is a number of points"))),
        };
        out["frame"] = json!({ "width": num(w, "width", 432.0)?, "height": num(h, "height", 252.0)? });
    }
    Ok(out)
}

fn fail(cmd: &str, e: DrawingError) -> CmdError {
    let property = e.property.as_deref().map(|p| format!(" ({p})")).unwrap_or_default();
    let text = format!("{cmd}: {}{property}: {}", e.code, e.message);
    match e.code {
        "invalid" => CmdError::Params(text),
        _ => CmdError::Failed(text),
    }
}

/// Objects `KitDrawing` describes: shapes and text boxes, ink (1.2), not shapes of custom paths
/// (freeforms), charts (1.1), and pictures.
fn is_drawing(o: &InlineObject) -> bool {
    match o {
        InlineObject::Image { .. } => true,
        InlineObject::Shape { kind, geometry, .. } => *kind == DrawingKind::Ink || !matches!(geometry, Geom::Custom { .. }),
        InlineObject::Graphic { graphic, .. } => graphic.kind == GraphicKind::Chart,
        InlineObject::Group { .. } => true,
        _ => false,
    }
}

/// Whether `o` is a group with a member whose id `is` holds true of.
fn has_member(o: &InlineObject, is: impl Fn(u32) -> bool) -> bool {
    matches!(o, InlineObject::Group { children, .. } if children.iter().any(|c| c.obj.tool_uid().is_some_and(&is)))
}

/// The objects of `uids` that are members of groups, by id, each described where its group shows it.
/// A group is looked through once, however many of its members are asked for.
fn members_described(s: &mut Session, uids: &[u32]) -> HashMap<u32, DrawingObject> {
    let mut wanted: HashSet<u32> = uids.iter().copied().filter(|uid| *uid > 0).collect();
    let groups: Vec<Pos> = {
        let numbered = s.doc.numbered();
        // An object in the text goes before a member with its id.
        for (_, o) in numbered.iter().filter(|(_, o)| !matches!(o, InlineObject::Equation { .. })) {
            wanted.remove(&uid_of(o));
        }
        numbered.into_iter().filter(|(_, o)| has_member(o, |uid| wanted.contains(&uid))).map(|(pos, _)| pos).collect()
    };
    let mut out = HashMap::new();
    for pos in groups {
        let Some(group) = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned() else { continue };
        let Some((w, h, float)) = group.frame() else { continue };
        let (at, placement) = frame_of(s, &pos, w, h, float);
        for ([x, y, w, h], member) in group.group_rects(at.x as f32, at.y as f32, w, h) {
            let uid = uid_of(member);
            let Some((_, _, float)) = member.frame().filter(|_| wanted.remove(&uid)) else { continue };
            out.insert(uid, described(s, member, spun(f64::from(x), f64::from(y), w, h, float), placement.clone()));
        }
    }
    out
}

fn uid_of(o: &InlineObject) -> u32 {
    o.tool_uid().unwrap_or(0)
}

/// Where drawing object or picture `uid` is (a picture is numbered among the drawing objects).
fn place_of(s: &Session, uid: u32) -> Option<Pos> {
    s.doc.find_shape(uid).or_else(|| {
        (uid > 0).then_some(())?;
        s.doc.numbered().into_iter().find(|(_, o)| matches!(o, InlineObject::Image { .. }) && o.tool_uid() == Some(uid)).map(|(p, _)| p)
    })
}

/// A chart's description: what its stored chart describes, else what its part says.
fn chart_spec(s: &Session, g: &Graphic) -> Option<ChartSpec> {
    match g.chart.as_deref().map(ChartSpec::try_from) {
        Some(Ok(spec)) => Some(spec),
        _ => codec::read(&kition_doc_docx::chart_part(&s.doc, g)?).ok(),
    }
}

/// The stored chart of chart part `xml` (as made or patched), keeping `kept` (the part as made).
fn stored_chart(xml: &str, kept: Option<&kition_office_core::stored::ChartKept>) -> Result<Box<kition_office_core::stored::Chart>, DrawingError> {
    let mut chart = kition_doc_docx::stored_chart(xml).ok_or_else(|| DrawingError::invalid("the chart part could not be read"))?;
    chart.kept = kept.cloned().unwrap_or_default();
    Ok(Box::new(chart))
}

/// Chart `g` described as `spec` (its part stays as made or read; its stored chart is the part
/// patched to `spec`, read again, so what the description leaves out stays), drawn at `w` × `h`.
fn chart_changed(s: &Session, g: &Graphic, spec: &ChartSpec, w: f32, h: f32) -> Result<Graphic, DrawingError> {
    let part = kition_doc_docx::chart_part(&s.doc, g).ok_or_else(|| DrawingError::unsupported("chart", "this chart's part was not kept"))?;
    let patched = codec::patch(&part, spec).map_err(|e| DrawingError::invalid(format!("the chart part: {}", e.0)))?;
    let chart = stored_chart(&patched, g.chart.as_ref().map(|c| &c.kept))?;
    Ok(chart_drawn(s, Graphic { chart: Some(chart), ..g.clone() }, w, h))
}

/// Chart `g` drawn again from its part at `w` × `h`.
fn chart_drawn(s: &Session, mut g: Graphic, w: f32, h: f32) -> Graphic {
    if let Some(part) = kition_doc_docx::chart_part(&s.doc, &g) {
        g.items = kition_doc_docx::chart_part_items(&s.doc, &g, &part, w, h);
        (g.w, g.h) = (w, h);
    }
    g
}

fn object_ids(v: &Value) -> Result<Option<Vec<u32>>, DrawingError> {
    let list: Vec<&Value> = match (v.get("ids"), v.get("id")) {
        (Some(Value::Array(a)), None) => a.iter().collect(),
        (_, Some(id)) => {
            return Err(DrawingError::invalid(format!("a `drawing.*` command names its objects in `ids`, a list, not `id`: `ids: [{id}]`")));
        }
        (None, None) => return Ok(None),
        _ => return Err(DrawingError::invalid("`ids` is a list of ids")),
    };
    list.into_iter().map(uid_named).collect::<Result<Vec<_>, _>>().map(Some)
}

/// The number of the drawing object id `id` names, `"shape:<n>"`: a number, or a number in a
/// string, is refused naming the id to write.
fn uid_named(id: &Value) -> Result<u32, DrawingError> {
    match id {
        Value::String(text) => match kition_doc_doc::ids::parse_shape(text) {
            Some(uid) => Ok(uid),
            None if text.parse::<u32>().is_ok() => {
                Err(DrawingError::invalid(format!("`{text}` is no id: a drawing object's id is \"shape:{text}\", as drawing.describe answers it")))
            }
            None => Err(DrawingError::not_found(text)),
        },
        Value::Number(n) => {
            Err(DrawingError::invalid(format!("{n} is no id: a drawing object's id is the string \"shape:{n}\", as drawing.describe answers it")))
        }
        _ => Err(DrawingError::invalid("an id is a string, \"shape:<n>\"")),
    }
}

/// The number of drawing object id `text` (`shape:<n>`), or why it names none.
fn uid_of_id(text: &str) -> Result<u32, DrawingError> {
    uid_named(&Value::String(text.to_owned()))
}

/// The id of drawing object `uid`, `shape:<n>`.
pub(crate) fn id_of(uid: u32) -> String {
    kition_doc_doc::ids::shape(uid)
}

fn find(s: &Session, cmd: &str, uid: u32) -> Result<(Pos, InlineObject), CmdError> {
    if uid > 0 && place_of(s, uid).is_none() && s.doc.any_object(|o| has_member(o, |member| member == uid)) {
        return Err(fail(cmd, DrawingError::unsupported("ids", format!("object {uid} is in a group: change the group, or ungroup it"))));
    }
    let pos = place_of(s, uid).ok_or_else(|| fail(cmd, DrawingError::not_found(&id_of(uid))))?;
    let o = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).cloned().ok_or_else(|| fail(cmd, DrawingError::not_found(&id_of(uid))))?;
    if !is_drawing(&o) {
        return Err(fail(cmd, DrawingError::unsupported("kind", format!("object {uid} is a freeform drawn as a path, not a shape or ink"))));
    }
    if cmd == "drawing.chart" && !matches!(o, InlineObject::Graphic { .. }) {
        return Err(fail(cmd, DrawingError::unsupported("kind", format!("object {uid} is not a chart"))));
    }
    Ok((pos, o))
}

fn describe(s: &mut Session, v: &Value) -> CmdResult {
    let ids = match object_ids(v).map_err(|e| fail("drawing.describe", e))? {
        Some(ids) => ids,
        None => {
            // The objects the person selected (DR9); a caret beside an object is not a selection
            // of it, so then every object is described.
            let selected: Vec<u32> = if s.sel.anchor == s.sel.focus {
                Vec::new()
            } else {
                super::objects::selected_all(s, 64).iter().filter(|(_, o)| is_drawing(o)).map(|(_, o)| uid_of(o)).collect()
            };
            if selected.is_empty() { stacked(s).into_iter().map(|(uid, _)| uid).collect() } else { selected }
        }
    };
    let members = members_described(s, &ids);
    let mut objects = Vec::new();
    for uid in ids {
        if let Some(member) = members.get(&uid) {
            objects.push(member.clone());
            continue;
        }
        let (pos, o) = find(s, "drawing.describe", uid)?;
        objects.push(to_drawing(s, &pos, &o));
    }
    let mut out = json!({ "objects": objects });
    if objects.len() > 1 {
        out["selection"] = dm::describe_many(&objects);
    }
    Ok(out)
}

/// Where an object is drawn: 0 behind the text, 1 in the text (inline), 2 in front of it.
fn layer(o: &InlineObject) -> u8 {
    match o.frame().map(|(_, _, f)| f.wrap) {
        Some(Wrap::BehindText) => 0,
        Some(Wrap::Inline) | None => 1,
        Some(_) => 2,
    }
}

/// Every drawing object, bottom to top as layout draws them: behind the text, inline, then in
/// front, each floating layer by its place in the stack (`Float::z`), else in document order;
/// with whether it floats.
fn stacked(s: &Session) -> Vec<(u32, bool)> {
    let mut all: Vec<(u8, i64, usize, u32)> = s
        .doc
        .numbered()
        .iter()
        .filter(|(_, o)| is_drawing(o))
        .enumerate()
        .map(|(i, (_, o))| (layer(o), o.frame().and_then(|(_, _, f)| f.z).unwrap_or(i64::MIN), i, uid_of(o)))
        .collect();
    all.sort();
    all.into_iter().map(|(l, _, _, uid)| (uid, l != 1)).collect()
}

/// Spacing between the places `drawing.arrange` gives floating objects, over the usual base.
const Z_BASE: i64 = 251_658_240;
const Z_STEP: i64 = 1024;

/// A new floating object goes on top of the others.
fn on_top(s: &mut Session, result: &Value) -> Result<(), CmdError> {
    let Some(uid) = result.get("id").and_then(Value::as_str).and_then(kition_doc_doc::ids::parse_shape) else { return Ok(()) };
    let Some(pos) = place_of(s, uid) else { return Ok(()) };
    let floats: Vec<i64> = s
        .doc
        .numbered()
        .iter()
        .filter(|(_, o)| is_drawing(o) && uid_of(o) != uid)
        .filter_map(|(_, o)| o.frame().filter(|(_, _, f)| f.wrap != Wrap::Inline).map(|(_, _, f)| f.z.unwrap_or(0)))
        .collect();
    let mine = s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)).and_then(|o| o.frame()).is_some_and(|(_, _, f)| f.wrap != Wrap::Inline);
    if !mine || floats.is_empty() {
        return Ok(());
    }
    let top = floats.iter().copied().max().unwrap_or(0).max(Z_BASE + Z_STEP * floats.len() as i64) + Z_STEP;
    edit(s, &pos, |o| {
        if let Some(f) = o.float_mut() {
            f.z = Some(top);
        }
    })
}

/// `drawing.arrange` (`KitDrawing 1.4`, DR21): floating objects move in the stack, one undo step.
/// Every floating object gets its place anew, in steps of [`Z_STEP`].
fn arrange(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "drawing.arrange";
    let (named, order) = kition_office_core::arrange::Order::parse(v).map_err(|e| fail(CMD, e))?;
    let all = stacked(s);
    for id in &named {
        match kition_doc_doc::ids::parse_shape(id).and_then(|uid| all.iter().find(|(u, _)| *u == uid)) {
            None => return Err(fail(CMD, DrawingError::not_found(id))),
            Some((_, false)) => {
                return Err(fail(
                    CMD,
                    DrawingError::unsupported("placement", format!("object {id} is in line with the text: it has no place in the stack")),
                ));
            }
            Some(_) => {}
        }
    }
    // The stack: the floating objects, bottom to top (those behind the text below the others).
    let stack: Vec<String> = all.iter().filter(|(_, floats)| *floats).map(|(uid, _)| id_of(*uid)).collect();
    let next = kition_office_core::arrange::arrange(&stack, &named, order).map_err(|e| fail(CMD, e))?;
    if next == stack {
        return Ok(json!({}));
    }
    for (i, id) in next.iter().enumerate() {
        let uid: u32 = kition_doc_doc::ids::parse_shape(id).unwrap_or(0);
        let Some(pos) = place_of(s, uid) else { continue };
        let z = Z_BASE + Z_STEP * (i as i64 + 1);
        edit(s, &pos, |o| {
            if let Some(f) = o.float_mut() {
                f.z = Some(z);
            }
        })?;
    }
    Ok(json!({}))
}

/// `drawing.group` (`KitDrawing 1.4`, DR22): Layout › Arrange › Group on the objects named.
fn group(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "drawing.group";
    let named = kition_office_core::arrange::group_ids(v, 2).map_err(|e| fail(CMD, e))?;
    let mut picks = Vec::new();
    for id in &named {
        let uid: u32 = uid_of_id(id).map_err(|e| fail(CMD, e))?;
        let (pos, o) = find(s, CMD, uid)?;
        if matches!(o, InlineObject::Graphic { .. }) {
            return Err(fail(CMD, DrawingError::unsupported("kind", format!("object {id} is a chart: charts are not grouped yet"))));
        }
        if !o.is_floating() {
            return Err(fail(CMD, DrawingError::unsupported("placement", format!("object {id} is in line with the text: give it a wrapping first"))));
        }
        picks.push(pos);
    }
    let first = picks.remove(0);
    let len = kition_doc_doc::para::OBJ.len_utf8();
    s.sel = Selection { anchor: first.clone(), focus: Pos { off: first.off + len, ..first } };
    s.also_selected = picks;
    s.run("arrange.group", &json!({})).map_err(|e| fail(CMD, DrawingError::unsupported("ids", e.to_string())))?;
    s.doc.assign_object_ids();
    let (a, _) = s.sel.ordered();
    let uid = s.doc.para_at(&a).and_then(|p| p.object_at(a.off)).and_then(InlineObject::object_uid).unwrap_or(0);
    Ok(json!({ "id": id_of(uid) }))
}

/// `drawing.ungroup` (DR22): Layout › Arrange › Ungroup on each group named; answers the objects that were
/// in it, by the ids they have now.
fn ungroup(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "drawing.ungroup";
    let named = kition_office_core::arrange::group_ids(v, 1).map_err(|e| fail(CMD, e))?;
    let mut members = Vec::new();
    for id in &named {
        let uid: u32 = uid_of_id(id).map_err(|e| fail(CMD, e))?;
        let (pos, o) = find(s, CMD, uid)?;
        if !matches!(o, InlineObject::Group { .. }) {
            return Err(fail(CMD, DrawingError::unsupported("kind", format!("object {id} is not a group"))));
        }
        let len = kition_doc_doc::para::OBJ.len_utf8();
        s.sel = Selection { anchor: pos.clone(), focus: Pos { off: pos.off + len, ..pos } };
        s.also_selected.clear();
        s.run("arrange.ungroup", &json!({}))?;
        // They are selected. A chart has its id only now.
        s.doc.assign_object_ids();
        let freed: HashSet<&Pos> = std::iter::once(&s.sel.anchor).chain(&s.also_selected).collect();
        members.extend(s.doc.numbered().into_iter().filter(|(pos, _)| freed.contains(pos)).map(|(_, o)| uid_of(o)));
    }
    Ok(json!({ "ids": members.into_iter().map(id_of).collect::<Vec<_>>() }))
}

/// A Word shape, described: its frame where layout puts it on its page.
pub fn to_drawing(s: &mut Session, pos: &Pos, o: &InlineObject) -> DrawingObject {
    let Some((w, h, float)) = o.frame() else { return DrawingObject::default() };
    let (frame, placement) = frame_of(s, pos, w, h, float);
    described(s, o, frame, placement)
}

/// Drawing object `o`, described in `frame`.
fn described(s: &Session, o: &InlineObject, frame: Xfrm, placement: dm::Placement) -> DrawingObject {
    if let InlineObject::Image { media, alt, uid, .. } = o {
        return DrawingObject {
            id: id_of(*uid),
            kind: dm::ObjectKind::Picture,
            frame,
            placement,
            picture: Some(dm::PictureSpec { media: Some(media.clone()), description: (!alt.is_empty()).then(|| alt.clone()), ..Default::default() }),
            ..Default::default()
        };
    }
    if let InlineObject::Group { children, uid, .. } = o {
        return DrawingObject {
            id: id_of(*uid),
            kind: dm::ObjectKind::Group,
            frame,
            placement,
            members: Some(children.iter().filter_map(|c| c.obj.tool_uid()).filter(|u| *u > 0).map(id_of).collect()),
            ..Default::default()
        };
    }
    if let InlineObject::Graphic { graphic, .. } = o {
        return DrawingObject {
            id: id_of(graphic.uid),
            kind: dm::ObjectKind::Chart,
            frame,
            placement,
            chart: chart_spec(s, graphic),
            ..Default::default()
        };
    }
    if let InlineObject::Shape { kind: DrawingKind::Ink, uid, .. } = o {
        // The stored points are the object's own, which its group may scale; described, the page's.
        let mut ink = kition_doc_layout::display::ink_in(o, kition_doc_geom::Rect::new(0.0, 0.0, frame.width as f32, frame.height as f32));
        for p in ink.iter_mut().flat_map(|stroke| &mut stroke.points) {
            (p[0], p[1]) = (p[0] + frame.x, p[1] + frame.y);
        }
        return DrawingObject { id: id_of(*uid), kind: dm::ObjectKind::Ink, frame, placement, ink: Some(ink), ..Default::default() };
    }
    let InlineObject::Shape { kind, story, geometry, fill, stroke, effects, uid, connection, warp, text: body, .. } = o else {
        return DrawingObject::default();
    };
    // The frame's stored members and the story's paragraphs as the shared text body, described
    // through its conversion.
    let text = story.map(|id| {
        let mut stored = kition_office_core::stored::TextBody::from(body.unwrap_or_default());
        stored.warp = match warp {
            Some(Geom::Preset { preset, adjust }) => Some(dm::Warp { preset: preset.clone(), adjust: adjust.clone() }),
            _ => None,
        };
        stored.paragraphs = story_paragraphs(s, id);
        dm::TextBody::try_from(&stored).unwrap_or_else(|_| dm::TextBody::plain(&stored.text()))
    });
    // The stored values described by the shared conversions: what the description cannot say
    // (an automatic colour, a picture fill's picture) is left out.
    DrawingObject {
        id: id_of(*uid),
        kind: if *kind == DrawingKind::TextBox { dm::ObjectKind::TextBox } else { dm::ObjectKind::Shape },
        frame,
        placement,
        geometry: dm::Geometry::from(geometry),
        fill: dm::Fill::try_from(fill).ok(),
        stroke: dm::Stroke::try_from(stroke).ok(),
        text,
        chart: None,
        ink: None,
        members: None,
        effects: dm::Effects::try_from(effects).ok().filter(|e| !e.is_empty()),
        picture: None,
        table: None,
        connection: connection.map(|c| kition_office_core::connect::Connection {
            start: c.start.map(|(id, site)| kition_office_core::connect::End { id: id_of(id), site: site as usize }),
            end: c.end.map(|(id, site)| kition_office_core::connect::End { id: id_of(id), site: site as usize }),
        }),
    }
}

/// Connectors glued to objects that moved, put back on their ends' sites (`KitDrawing 1.4`,
/// DR25), in the command that moved them: `drawing.*` commands, and (from the session) every
/// other edit, such as a drag with the pointer or text that pushes a floating shape down.
pub(crate) fn reroute_connectors(s: &mut Session) -> Result<(), CmdError> {
    let connectors: Vec<u32> =
        s.doc.shapes().iter().filter(|(_, o)| matches!(o, InlineObject::Shape { connection: Some(_), .. })).map(|(_, o)| uid_of(o)).collect();
    for uid in connectors {
        let Ok((pos, o)) = find(s, "drawing.connect", uid) else { continue };
        let before = to_drawing(s, &pos, &o);
        let Some(conn) = before.connection.clone() else { continue };
        let mut ends = Vec::new();
        for e in [&conn.start, &conn.end].into_iter().flatten() {
            if let Some(end_uid) = kition_doc_doc::ids::parse_shape(&e.id)
                && let Some(p) = s.doc.find_shape(end_uid)
                && let Some(obj) = s.doc.para_at(&p).and_then(|q| q.object_at(p.off)).cloned()
            {
                ends.push(to_drawing(s, &p, &obj));
            }
        }
        let Some(f) = kition_office_core::connect::reroute(&before, &conn, &ends) else { continue };
        let same = (f.x - before.frame.x).abs() < 0.01
            && (f.y - before.frame.y).abs() < 0.01
            && (f.width - before.frame.width).abs() < 0.01
            && (f.height - before.frame.height).abs() < 0.01;
        if same && (f.flip_h, f.flip_v) == (before.frame.flip_h, before.frame.flip_v) {
            continue;
        }
        let after = DrawingObject { frame: f, ..before.clone() };
        write_back(s, "drawing.connect", uid, &before, &after, true)?;
    }
    Ok(())
}

/// `drawing.connect` (`KitDrawing 1.4`, DR25): a floating connector glued to two shapes' sites
/// (named, or the nearest pair), one undo step.
fn connect(s: &mut Session, v: &Value) -> CmdResult {
    const CMD: &str = "drawing.connect";
    let c = kition_office_core::connect::Connect::parse(v).map_err(|e| fail(CMD, e))?;
    let end = |s: &mut Session, text: &str| -> Result<(u32, DrawingObject), CmdError> {
        let uid: u32 = uid_of_id(text).map_err(|e| fail(CMD, e))?;
        let (pos, o) = find(s, CMD, uid)?;
        if !matches!(o, InlineObject::Shape { .. }) || !o.is_floating() {
            return Err(fail(CMD, DrawingError::unsupported("from", format!("object {uid} is not a floating shape"))));
        }
        Ok((uid, to_drawing(s, &pos, &o)))
    };
    let (from, a) = end(s, &c.from)?;
    let (to, b) = end(s, &c.to)?;
    let (i, j, p0, p1) = c.sites(&a, &b).map_err(|e| fail(CMD, e))?;
    let page = a.placement.extra.get("page").cloned().unwrap_or_else(|| json!(kition_doc_doc::ids::page(1)));
    let frame = kition_office_core::connect::line_frame(p0, p1);
    // A new object takes the selection's place: put it at the caret instead.
    s.sel = Selection::caret(s.sel.focus.clone());
    let r = insert(
        s,
        &json!({ "geometry": { "preset": c.preset }, "frame": frame, "placement": { "page": page }, "fill": { "none": true }, "stroke": { "color": { "rgb": "#4472C4" }, "width": 1.5 } }),
    )?;
    let uid: u32 = r
        .get("id")
        .and_then(Value::as_str)
        .and_then(kition_doc_doc::ids::parse_shape)
        .ok_or_else(|| CmdError::Failed("drawing.connect: the connector was not made".into()))?;
    let pos = s.doc.find_shape(uid).ok_or_else(|| CmdError::Failed("drawing.connect: the connector vanished".into()))?;
    edit(s, &pos, |o| {
        if let InlineObject::Shape { connection, .. } = o {
            *connection = Some(kition_doc_doc::graphic::Connection { start: Some((from, i as u32)), end: Some((to, j as u32)) });
        }
    })?;
    on_top(s, &r)?;
    Ok(json!({ "id": id_of(uid) }))
}

/// A text box's story as the shared description's text (DR8): its paragraphs' alignment, indents,
/// spacing and lists and their runs' font, size, weight, slant, underline and colour.
fn story_paragraphs(s: &Session, id: u32) -> Vec<kition_office_core::stored::Paragraph> {
    use kition_doc_doc::props::{LineSpacing, ThemeFont};
    use kition_office_core::stored::{Align, ParaProps, Paragraph, Run, RunProps, Spacing, Underline};
    let blocks = s.doc.parts.get(&id).map(|p| p.blocks.clone()).unwrap_or_default();
    let mut paragraphs = Vec::new();
    for b in &blocks {
        // A table in the box is not text the description holds.
        let Some(p) = b.as_para() else { continue };
        let mut runs = Vec::new();
        let mut at = 0usize;
        for r in &p.runs {
            let end = (at + r.len).min(p.text.len());
            let text: String = p.text.get(at..end).unwrap_or("").chars().filter(|c| *c != kition_doc_doc::para::OBJ).collect();
            at = end;
            if text.is_empty() {
                continue;
            }
            let pr = &r.props;
            // Each script's font: a theme font that holds as its code (the shared conversion
            // describes it as `themeFont…`, never beside the family), else the family.
            let held = pr.font_theme.as_deref().map(|t| t.holding(pr)).unwrap_or_default();
            let code =
                |theme: Option<ThemeFont>, script: &str| theme.map(|t| format!("{}-{script}", if t == ThemeFont::Major { "+mj" } else { "+mn" }));
            let mut props = RunProps {
                font_family: code(held.latin, "lt").or_else(|| pr.font.clone()),
                font_family_east_asian: code(held.east_asian, "ea").or_else(|| pr.font_ea.clone()),
                font_family_complex_script: code(held.complex_script, "cs").or_else(|| pr.font_cs.clone()),
                font_size: pr.size.map(f64::from),
                bold: pr.bold,
                italic: pr.italic,
                underline: pr.underline.map(|u| if u == kition_doc_doc::props::Underline::None { Underline::None } else { Underline::Single }),
                fill: pr.color.clone().map(Fill::Solid),
                link: pr.link.as_deref().map(kition_office_core::stored::Hyperlink::url),
                ..RunProps::default()
            };
            stored_marks(pr, &mut props);
            runs.push(Run::with(&text, props));
        }
        let align = p.props.align.map(|a| match a {
            kition_doc_doc::props::Align::Left => Align::Left,
            kition_doc_doc::props::Align::Center => Align::Center,
            kition_doc_doc::props::Align::Right => Align::Right,
            kition_doc_doc::props::Align::Justify => Align::Justify,
        });
        let own = &p.props;
        let mark = super::drawing_lists::Mark::of(&s.doc, p);
        let level = mark.as_ref().map_or(0, |mark| mark.level);
        let (bullet, bullet_color, bullet_size) = mark.map_or((None, None, None), |mark| (Some(mark.bullet), mark.color, mark.size));
        let props = ParaProps {
            align,
            align_last: own.align_last,
            justify_by: own.justify_by,
            rtl: own.bidi,
            margin_left: own.indent_left.map(written),
            margin_right: own.indent_right.map(written),
            indent: own.indent_first.map(written),
            line_spacing: own.line_spacing.map(|spacing| match spacing {
                LineSpacing::Multiple(n) => Spacing::Lines { value: written(n) },
                LineSpacing::Exactly(n) => Spacing::Points { value: written(n) },
                LineSpacing::AtLeast(n) => Spacing::AtLeast { value: written(n) },
            }),
            space_before: described_gap(own.space_before, own.space_before_lines, own.space_before_auto),
            space_after: described_gap(own.space_after, own.space_after_lines, own.space_after_auto),
            bullet,
            bullet_color,
            bullet_size,
            ..ParaProps::default()
        };
        paragraphs.push(Paragraph { props, level, runs, ..Paragraph::default() });
    }
    paragraphs
}

/// The document's theme colour `i` (0 dk1, 1 lt1, …), or the default theme's.
fn theme_slot(s: &Session, i: usize) -> Rgb {
    s.doc.theme_colors().get(i).or_else(|| kition_doc_doc::THEME_COLORS.get(i)).copied().unwrap_or(Rgb::BLACK)
}

/// A written run's font for one script (`own`: `lt`, `ea` or `cs`): its family, or the theme font
/// it names, the document's theme's `major` or `minor` font of that script (the theme font is kept
/// beside it, as a document stores one). A family and a theme font together, or a theme font's code
/// as a family, are refused by the shared rule; another script's theme font (`minorEastAsian` for
/// Latin text) is refused, as a document holds a script's own theme font only.
fn run_font(
    family: Option<String>,
    word: Option<kition_office_core::stored::ThemeFontWord>,
    own: &str,
    member: &str,
    font_of: impl Fn(&kition_office_core::stored::FontSet) -> &String,
    theme: &kition_office_core::stored::Theme,
) -> Result<(Option<String>, Option<kition_doc_doc::props::ThemeFont>), DrawingError> {
    use kition_doc_doc::props::ThemeFont;
    use kition_office_core::stored::ThemeFontWord;
    kition_office_core::stored::join_theme_font(family.clone(), word, own, member).map_err(DrawingError::invalid)?;
    let theme_font = match word {
        None => return Ok((family, None)),
        Some(ThemeFontWord::Major) => ThemeFont::Major,
        Some(ThemeFontWord::Minor) => ThemeFont::Minor,
        Some(_) => {
            let theme_member = format!("themeFont{}", member.trim_start_matches("fontFamily"));
            return Err(DrawingError::unsupported(
                &format!("text.{theme_member}"),
                format!("a document's text takes its own script's theme font in `{theme_member}`: `major` or `minor`"),
            ));
        }
    };
    let set = if theme_font == ThemeFont::Major { &theme.fonts.major } else { &theme.fonts.minor };
    let font = font_of(set);
    Ok(((!font.is_empty()).then(|| font.clone()), Some(theme_font)))
}

/// The shared description's text as the text box story `story` of `doc`: a paragraph per
/// paragraph, a run per run, and the lists the paragraphs are in; a theme font is the font the
/// document's theme gives it.
fn story_blocks(t: &dm::TextBody, doc: &Document, story: Option<u32>) -> Result<(kition_doc_doc::Blocks, Lists), DrawingError> {
    use kition_doc_doc::props::ThemeFonts;
    let (theme, styles) = (&doc.theme, &doc.styles);
    let mut lists = Lists::after(doc, story);
    if t.text_direction.is_some() || t.columns.is_some_and(|n| n > 1) || t.column_spacing.is_some() {
        return Err(DrawingError::unsupported(
            if t.text_direction.is_some() { "text.textDirection" } else { "text.columns" },
            "a text box's text runs across in one column",
        ));
    }
    let mut blocks = Vec::new();
    for p in &t.paragraphs {
        let mut para = Paragraph::new();
        for r in &p.runs {
            let text: String = r.text.chars().filter(|c| *c != kition_doc_doc::para::OBJ && *c != '\n').collect();
            if text.is_empty() {
                continue;
            }
            if r.stroke.is_some() || r.effects.is_some() {
                return Err(DrawingError::unsupported(
                    if r.stroke.is_some() { "text.stroke" } else { "text.effects" },
                    "a text box's text takes no outline pen or effects of its own",
                ));
            }
            let marks = run_marks(r)?;
            let (font, latin) = run_font(r.font_family.clone(), r.theme_font, "lt", "fontFamily", |set| &set.latin, theme)?;
            let (font_ea, east_asian) =
                run_font(r.font_family_east_asian.clone(), r.theme_font_east_asian, "ea", "fontFamilyEastAsian", |set| &set.east_asian, theme)?;
            let (font_cs, complex_script) = run_font(
                r.font_family_complex_script.clone(),
                r.theme_font_complex_script,
                "cs",
                "fontFamilyComplexScript",
                |set| &set.complex_script,
                theme,
            )?;
            let fonts = ThemeFonts { latin, east_asian, complex_script, font: font.clone(), font_ea: font_ea.clone(), font_cs: font_cs.clone() };
            let link = match &r.link {
                None => None,
                Some(kition_office_core::stored::Hyperlink { action: kition_office_core::stored::Action::Url { url }, tooltip, highlight_click })
                    if tooltip.is_empty() && !highlight_click =>
                {
                    Some(url.clone())
                }
                Some(_) => {
                    return Err(DrawingError::unsupported(
                        "text.link",
                        "a link in a document opens a web address or a place in it, `{\"kind\": \"url\", \"url\": \"#bookmark\"}`, with no tooltip",
                    ));
                }
            };
            let props = CharProps {
                link,
                font,
                font_ea,
                font_cs,
                font_theme: (!fonts.is_empty()).then(|| Box::new(fonts)),
                size: r.font_size.map(|v| v as f32),
                bold: r.bold,
                italic: r.italic,
                underline: r.underline.map(doc_underline),
                color: r
                    .color
                    .as_ref()
                    .map(kition_office_core::stored::stored_colour)
                    .transpose()
                    .map_err(|e| DrawingError::unsupported("text.color", &e.0))?,
                strike: marks.strike,
                vert_align: marks.vert_align,
                highlight: marks.highlight,
                caps: marks.caps,
                spacing: r.spacing.map(|v| v as f32),
                ..CharProps::default()
            };
            if para.runs.is_empty() {
                para.mark = props.clone();
            }
            para.runs.push(kition_doc_doc::para::Run { len: text.len(), props });
            para.text.push_str(&text);
        }
        // `auto` is the paragraph direction's start: the document's `left`.
        para.props.align = p.align.map(|a| match a {
            dm::Align::Auto | dm::Align::Left => kition_doc_doc::props::Align::Left,
            dm::Align::Center => kition_doc_doc::props::Align::Center,
            dm::Align::Right => kition_doc_doc::props::Align::Right,
            dm::Align::Justify => kition_doc_doc::props::Align::Justify,
        });
        para.props.align_last = p.align_last;
        para.props.justify_by = p.justify_by;
        para.props.bidi = p.right_to_left;
        indents_and_spacing(p, styles, &mut para.props)?;
        lists.place(doc, blocks.len(), p, &para)?;
        para.normalize();
        blocks.push(para_block(para));
    }
    if blocks.is_empty() {
        blocks.push(para_block(Paragraph::new()));
    }
    Ok((blocks, lists))
}

/// The largest indent or space a paragraph takes, points (22 inches), and in lines.
const MAX_INDENT: f64 = 1584.0;
const MAX_LINES: f64 = 132.0;

/// A described paragraph's indents and spacing as the document's paragraph properties. A space in
/// points or lines is the paragraph's own: the other forms its style gives are put out of force.
fn indents_and_spacing(
    p: &dm::Paragraph,
    styles: &kition_doc_doc::styles::StyleSheet,
    props: &mut kition_doc_doc::props::ParaProps,
) -> Result<(), DrawingError> {
    use kition_doc_doc::props::LineSpacing;
    use kition_office_core::stored::Spacing;
    let within = |member: &str, v: f64, low: f64, high: f64| {
        if v.is_finite() && (low..=high).contains(&v) {
            return Ok(v as f32);
        }
        Err(DrawingError::unsupported(&format!("text.{member}"), format!("`{member}` is {v}: it is from {low} to {high}")))
    };
    let indent = |member: &str, v: Option<f64>| v.map(|v| within(member, v, -MAX_INDENT, MAX_INDENT)).transpose();
    props.indent_left = indent("indentLeft", p.indent_left)?;
    props.indent_right = indent("indentRight", p.indent_right)?;
    props.indent_first = indent("indentFirstLine", p.indent_first_line)?;
    props.line_spacing = match p.line_spacing {
        None => None,
        Some(Spacing::Lines { value }) => Some(LineSpacing::Multiple(within("lineSpacing", value, 0.01, MAX_LINES)?)),
        Some(Spacing::Points { value }) => Some(LineSpacing::Exactly(within("lineSpacing", value, 0.01, MAX_INDENT)?)),
        Some(Spacing::AtLeast { value }) => Some(LineSpacing::AtLeast(within("lineSpacing", value, 0.0, MAX_INDENT)?)),
        Some(Spacing::Auto) => return Err(DrawingError::unsupported("text.lineSpacing", LineSpacing::FORMS)),
    };
    let inherited = styles.resolve_para(props);
    // Points, hundredths of a line, automatic: what the paragraph sets of each.
    type Gap = (Option<f32>, Option<u32>, Option<bool>);
    let gap = |member: &str, v: Option<Spacing>, (lines, auto): (Option<u32>, bool)| -> Result<Gap, DrawingError> {
        let no_auto = auto.then_some(false);
        Ok(match v {
            None => (None, None, None),
            Some(Spacing::Points { value }) => (Some(within(member, value, 0.0, MAX_INDENT)?), lines.filter(|lines| *lines > 0).map(|_| 0), no_auto),
            Some(Spacing::Lines { value: 0.0 }) => (Some(0.0), Some(0), no_auto),
            Some(Spacing::Lines { value }) => (None, Some((within(member, value, 0.01, MAX_LINES)? * 100.0).round() as u32), no_auto),
            Some(Spacing::Auto) => (None, None, Some(true)),
            Some(Spacing::AtLeast { .. }) => {
                return Err(DrawingError::unsupported(&format!("text.{member}"), kition_office_core::stored::GAP_FORMS));
            }
        })
    };
    let before = gap("spaceBefore", p.space_before, (inherited.space_before_lines, inherited.space_before_auto))?;
    let after = gap("spaceAfter", p.space_after, (inherited.space_after_lines, inherited.space_after_auto))?;
    (props.space_before, props.space_before_lines, props.space_before_auto) = before;
    (props.space_after, props.space_after_lines, props.space_after_auto) = after;
    Ok(())
}

/// A stored `f32` as the number it was written as (`1.2`, not `1.2000000476837158`).
fn written(v: f32) -> f64 {
    v.to_string().parse().unwrap_or_else(|_| f64::from(v))
}

/// A paragraph's own space before or after as the description writes it: automatic, in lines, or in
/// points, in the order the layout reads them.
fn described_gap(points: Option<f32>, lines: Option<u32>, auto: Option<bool>) -> Option<kition_office_core::stored::Spacing> {
    use kition_office_core::stored::Spacing;
    match (points, lines, auto) {
        (_, _, Some(true)) => Some(Spacing::Auto),
        (_, Some(lines), _) if lines > 0 => Some(Spacing::Lines { value: f64::from(lines) / 100.0 }),
        (Some(points), _, _) => Some(Spacing::Points { value: written(points) }),
        (None, Some(_), _) => Some(Spacing::Lines { value: 0.0 }),
        _ => None,
    }
}

/// A described run's strikethrough, baseline, highlight and capitals as a document's character
/// marks: read through their stored form (the same words and numbers), so a value a document does
/// not hold (a baseline other than superscript, subscript or none) is refused.
fn run_marks(r: &dm::Run) -> Result<CharProps, DrawingError> {
    let mut marks = serde_json::Map::new();
    if let Some(v) = r.strikethrough {
        marks.insert("strikethrough".into(), serde_json::to_value(v).unwrap_or(Value::Null));
    }
    if let Some(v) = r.caps {
        marks.insert("caps".into(), serde_json::to_value(v).unwrap_or(Value::Null));
    }
    if let Some(v) = r.baseline {
        marks.insert("baseline".into(), json!(v));
    }
    if let Some(c) = &r.highlight {
        let stored = kition_office_core::stored::stored_colour(c).map_err(|e| DrawingError::unsupported("text.highlight", &e.0))?;
        marks.insert("highlight".into(), serde_json::to_value(stored).unwrap_or(Value::Null));
    }
    serde_json::from_value(Value::Object(marks)).map_err(|e| DrawingError::unsupported("text", e.to_string()))
}

/// A document's character marks as a stored run's strikethrough, baseline, highlight and
/// capitals: read through their stored form, the same words and numbers.
fn stored_marks(pr: &CharProps, props: &mut kition_office_core::stored::RunProps) {
    let Ok(Value::Object(marks)) = serde_json::to_value(pr) else { return };
    let get = |name: &str| marks.get(name).cloned().filter(|v| !v.is_null());
    props.strikethrough = get("strikethrough").and_then(|v| serde_json::from_value(v).ok());
    props.caps = get("caps").and_then(|v| serde_json::from_value(v).ok());
    props.baseline = get("baseline").and_then(|v| v.as_f64());
    props.highlight = get("highlight").and_then(|v| serde_json::from_value(v).ok());
    props.spacing = pr.spacing.map(f64::from);
}

/// The underline a document draws for a shared underline word: a thick or long line it does not
/// draw is the line it draws for it (as the `.docx` reader reads `w:u`).
fn doc_underline(u: kition_office_core::stored::Underline) -> kition_doc_doc::props::Underline {
    use kition_doc_doc::props::Underline as Doc;
    use kition_office_core::stored::Underline as Shared;
    match u {
        Shared::None => Doc::None,
        Shared::Single => Doc::Single,
        Shared::Words => Doc::Words,
        Shared::Double => Doc::Double,
        Shared::Thick => Doc::Thick,
        Shared::Dotted | Shared::DottedThick => Doc::Dotted,
        Shared::Dashed | Shared::DashedThick | Shared::LongDashed | Shared::LongDashedThick => Doc::Dashed,
        Shared::DotDash | Shared::DotDashThick => Doc::DotDash,
        Shared::DotDotDash | Shared::DotDotDashThick => Doc::DotDotDash,
        Shared::Wavy | Shared::WavyThick => Doc::Wavy,
        Shared::WavyDouble => Doc::WavyDouble,
    }
}

/// How `placement.page` is written: the page's id.
const PAGE_FORM: &str =
    "`placement.page` is the page's id, \"page:<n>\" counted from 1 (as `drawing.describe` and `doc_inspect` give it), not a number";

/// How an object that is in the document goes to another page.
const TO_ANOTHER_PAGE: &str = "an object goes to another page with the character that anchors it in the text: in one call, edit.cut `on` that character ({\"para\", \"start\", \"end\"}: `doc_inspect` gives its `off` in the paragraph's `objects`), then edit.paste `on` a place in a paragraph of that page";

/// The page (counted from 0, as layout counts) that `placement.page` names: the page's id,
/// `page:<n>` counted from 1. A number names no page.
pub fn placement_page(v: &Value) -> Option<usize> {
    kition_doc_doc::ids::parse_page(v.as_str()?).map(|n| n - 1)
}

/// The page (counted from 0) `placement.page` of `cmd`'s parameters `v` names, if it names one: a
/// page the document has.
pub(super) fn named_page(s: &mut Session, cmd: &str, v: &Value) -> Result<Option<usize>, CmdError> {
    let Some(given) = v.get("placement").and_then(|p| p.get("page")) else { return Ok(None) };
    let index = placement_page(given).ok_or_else(|| fail(cmd, DrawingError::invalid(PAGE_FORM)))?;
    let count = s.layout().pages.len();
    if index >= count {
        let [id, last] = [index + 1, count].map(kition_doc_doc::ids::page);
        return Err(fail(cmd, DrawingError::invalid(format!("`placement.page` is {id}, and the document's last page is {last}"))));
    }
    Ok(Some(index))
}

/// The frame of an object of `w` × `h` at (`x`, `y`), turned and flipped as its placement `float` says.
fn spun(x: f64, y: f64, w: f32, h: f32, float: &Float) -> Xfrm {
    let spin = float.spin();
    Xfrm { x, y, width: f64::from(w), height: f64::from(h), rotation: f64::from(spin.deg), flip_h: spin.flip_h, flip_v: spin.flip_v }
}

/// The page `placement.page` sends a new object to.
struct NamedPage {
    /// Its id, as `placement.page` gives it.
    id: String,
    /// Where an object with no place of its own on it goes: the top left corner of its text.
    corner: (f64, f64),
    /// The object was to go in on another page.
    elsewhere: bool,
}

impl NamedPage {
    /// The page `drawing.insert`'s parameters `v` name, if they name one. `y`: how far down the page
    /// the object goes, when it has a place of its own. When the selection is on another page, it
    /// goes to the paragraph the object will be anchored to there: put in where the selection was
    /// and moved, it would push text from one page to the other, and that text go back without it.
    fn of(s: &mut Session, v: &Value, y: Option<f64>) -> Result<Option<Self>, CmdError> {
        let Some(index) = named_page(s, "drawing.insert", v)? else { return Ok(None) };
        let layout = s.layout();
        let Some(page) = layout.pages.get(index) else { return Ok(None) };
        let id = kition_doc_doc::ids::page(index + 1);
        let corner = (f64::from(page.body.x), f64::from(page.body.y));
        let elsewhere = layout.caret_on(&s.sel.ordered().0, s.page_hint).is_none_or(|caret| caret.page != index);
        if elsewhere {
            let y = y.unwrap_or(corner.1) as f32;
            let paragraph = super::objects::anchor_paragraph(&layout, index, y).map(|path| Pos::new(StoryRef::Body, path, 0));
            let at = paragraph.or_else(|| super::objects::nearest_line(&layout, index, y));
            let at = at.ok_or_else(|| fail("drawing.insert", DrawingError::invalid(format!("{id} has no text to anchor an object to"))))?;
            s.sel = Selection::caret(at);
        }
        Ok(Some(Self { id, corner, elsewhere }))
    }

    /// Sends `object`, as it went in, to this page: at the place it was given (`placed`), else at
    /// the corner of the page's text, unless it is in line at the caret there. Answers whether it moves.
    fn send(&self, object: &mut DrawingObject, placed: bool) -> bool {
        object.placement.extra.insert("page".into(), json!(self.id));
        if !placed && self.elsewhere {
            (object.frame.x, object.frame.y) = self.corner;
        }
        placed || self.elsewhere
    }
}

/// Refuses an object that is not on the page `drawing.insert`'s parameters `v` name now that it has its
/// size and its wrap: one in line goes where its line has room for it, and text goes around another.
fn stays_on_its_page(s: &mut Session, v: &Value, made: &Value) -> Result<(), CmdError> {
    let Some(named) = v.get("placement").and_then(|p| p.get("page")).and_then(placement_page) else { return Ok(()) };
    let at = made.get("id").and_then(Value::as_str).and_then(kition_doc_doc::ids::parse_shape).and_then(|uid| place_of(s, uid));
    let Some(at) = at else { return Ok(()) };
    s.touch();
    let Some(page) = s.layout().object(&at, s.page_hint).map(|hit| hit.page).filter(|page| *page != named) else { return Ok(()) };
    let [named, page] = [named + 1, page + 1].map(kition_doc_doc::ids::page);
    let why = format!(
        "`placement.page` is {named}, and with this size and place the object goes to {page}: give it a smaller `frame`, or the `x` and `y` of a place on {named}"
    );
    Err(fail("drawing.insert", DrawingError::invalid(why)))
}

/// Where layout puts an object: its frame in points on its page, and its placement.
fn frame_of(s: &mut Session, pos: &Pos, w: f32, h: f32, float: &Float) -> (Xfrm, dm::Placement) {
    let hit = s.layout().object(pos, s.page_hint);
    let (page, x, y) = hit.as_ref().map_or((0, 0.0, 0.0), |h| (h.page, f64::from(h.rect.x), f64::from(h.rect.y)));
    let frame = spun(x, y, w, h, float);
    let mut placement =
        dm::Placement { kind: if float.wrap == Wrap::Inline { dm::PlacementKind::Inline } else { dm::PlacementKind::Float }, ..Default::default() };
    placement.extra.insert("page".into(), json!(kition_doc_doc::ids::page(page + 1)));
    placement.extra.insert("wrap".into(), serde_json::to_value(float.wrap).unwrap_or(Value::Null));
    (frame, placement)
}

pub(super) fn rgb_of(c: &dm::Color, property: &str) -> Result<Rgb, DrawingError> {
    match &c.base {
        dm::ColorBase::Rgb(rgb) if c.mods.is_empty() && c.alpha.is_none_or(|a| a >= 1.0) => Ok(Rgb(rgb.0, rgb.1, rgb.2)),
        dm::ColorBase::Rgb(_) => {
            Err(DrawingError::unsupported(property, "a shape of a .docx document takes an opaque RGB colour without transforms"))
        }
        dm::ColorBase::Theme(_) => Err(DrawingError::unsupported(property, "a shape of a .docx document takes an RGB colour, not a theme colour")),
        _ => Err(DrawingError::unsupported(property, "a shape of a .docx document takes an RGB colour (`{\"rgb\": \"#RRGGBB\"}`)")),
    }
}

fn insert(s: &mut Session, v: &Value) -> CmdResult {
    let made = put_in(s, v)?;
    stays_on_its_page(s, v, &made)?;
    Ok(made)
}

fn put_in(s: &mut Session, v: &Value) -> CmdResult {
    // A document's table is a block of its text, no drawing object.
    if v.get("kind").and_then(Value::as_str) == Some("table") {
        let form = r#"a table in a document is table.insert {"cells": [["Region", "Sales"], ["North", "1.2M"]]}"#;
        return Err(fail("drawing.insert", DrawingError::unsupported("kind", form)));
    }
    let DrawingOp::Insert(o) = DrawingOp::parse("drawing.insert", v).map_err(|e| fail("drawing.insert", e))? else {
        return Err(CmdError::Params("drawing.insert: not an insert".into()));
    };
    // How text wraps around it (Wrap Text, as `drawing.describe` gives it), checked first.
    let wrap = match v.get("placement").and_then(|p| p.get("wrap")).filter(|w| !w.is_null()) {
        None => None,
        Some(w) => Some(serde_json::from_value::<Wrap>(w.clone()).map_err(|_| {
            fail(
                "drawing.insert",
                DrawingError::invalid("placement.wrap is inline, square, tight, through, topAndBottom, behindText or inFrontOfText"),
            )
        })?),
    };
    // A selected object stays: the new one goes beside it (not over the selection).
    if super::objects::selected(s).is_some() {
        s.sel = Selection::caret(s.sel.ordered().1);
    }
    // A floating object (placed at a point of a page, or wrapped) is anchored, not typed: it
    // replaces no selected text; its anchor goes at the selection's start.
    let placed = v.get("frame").is_some_and(|frame| frame.get("x").is_some_and(|x| !x.is_null()) || frame.get("y").is_some_and(|y| !y.is_null()));
    if (placed || wrap.is_some_and(|wrap| wrap != Wrap::Inline)) && s.sel.anchor != s.sel.focus {
        s.sel = Selection::caret(s.sel.ordered().0);
    }
    let page = NamedPage::of(s, v, placed.then_some(o.frame.y))?;
    let has_frame = v.get("frame").is_some();
    let (w, h) = if has_frame {
        (o.frame.width, o.frame.height)
    } else {
        match o.kind {
            dm::ObjectKind::TextBox => (144.0, 72.0),
            // A new one is 6 by 3.5 inches, narrowed to fit the column later by layout.
            dm::ObjectKind::Chart => (432.0, 252.0),
            dm::ObjectKind::Shape | dm::ObjectKind::Ink | dm::ObjectKind::Group | dm::ObjectKind::Picture | dm::ObjectKind::Table => (108.0, 72.0),
        }
    };
    if o.kind == dm::ObjectKind::Ink {
        return Err(fail("drawing.insert", DrawingError::unsupported("kind", "ink is drawn with drawing.ink")));
    }
    if o.kind == dm::ObjectKind::Picture {
        return insert_picture(s, &o, v, wrap, page.as_ref());
    }
    let created = if let Some(spec) = o.chart.as_ref().filter(|_| o.kind == dm::ObjectKind::Chart) {
        if o.frame.rotation != 0.0 || o.frame.flip_h || o.frame.flip_v {
            return Err(fail("drawing.insert", DrawingError::unsupported("frame.rotation", "a chart does not turn")));
        }
        kition_office_core::ops::check_frame(&o.frame).map_err(|e| fail("drawing.insert", e))?;
        if !(4.0..=2000.0).contains(&w) || !(4.0..=2000.0).contains(&h) {
            return Err(fail("drawing.insert", DrawingError::invalid("a chart is 4 to 2000 pt wide and high")));
        }
        let made = codec::write(spec);
        let kept = kition_office_core::stored::ChartKept { xml: Some(made.clone()), rels: Vec::new() };
        let chart = stored_chart(&made, Some(&kept)).map_err(|e| fail("drawing.insert", e))?;
        let graphic = Graphic { kind: GraphicKind::Chart, chart: Some(chart), ..Default::default() };
        let graphic = chart_drawn(s, graphic, w as f32, h as f32);
        let props = s.typing_props();
        let at = super::delete_selection(s)?;
        let obj = InlineObject::Graphic {
            w: w as f32,
            h: h as f32,
            alt: String::new(),
            float: Float { wrap: Wrap::Inline, ..Default::default() },
            graphic: std::sync::Arc::new(graphic),
        };
        let end = s.doc.insert_object(&at, obj, &props)?;
        s.sel = Selection { anchor: at.clone(), focus: end };
        Some(at)
    } else if o.kind == dm::ObjectKind::TextBox {
        s.run("textBox.insert", &json!({ "width": w, "height": h }))?;
        // `textBox.insert` puts the caret in the box; the new object is its anchor's.
        let part = s.sel.focus.story;
        s.doc
            .shapes()
            .into_iter()
            .find(|(_, x)| matches!(x, InlineObject::Shape { story: Some(id), .. } if StoryRef::Part(*id) == part))
            .map(|(p, _)| p)
    } else {
        s.run("shape.insert", &json!({ "kind": "rectangle", "width": w, "height": h }))?;
        super::objects::selected(s).map(|(p, _)| p)
    };
    let pos = created.ok_or_else(|| CmdError::Failed("drawing.insert: the new shape was not found".into()))?;
    s.doc.assign_object_ids();
    let obj = s
        .doc
        .para_at(&pos)
        .and_then(|p| p.object_at(pos.off))
        .cloned()
        .ok_or_else(|| CmdError::Failed("drawing.insert: the new shape vanished".into()))?;
    let uid = uid_of(&obj);
    if placed || page.is_some() {
        s.touch(); // lay out the object just put in: its place is measured from there
    }
    let before = to_drawing(s, &pos, &obj);
    let mut after = before.clone();
    if o.kind == dm::ObjectKind::Chart {
        if placed {
            after.frame = o.frame;
        }
        if page.map_or(placed, |page| page.send(&mut after, placed)) {
            write_back(s, "drawing.insert", uid, &before, &after, true)?;
        }
        if let Some(wrap) = wrap {
            set_wrap(s, uid, wrap)?;
        }
        // The caret stays after the chart, so what is typed next (a new paragraph) follows it
        // rather than replacing it; the chart is still the object at the caret.
        if let Some(pos) = s.doc.find_shape(uid) {
            s.sel = Selection::caret(Pos { off: pos.off + kition_doc_doc::para::OBJ.len_utf8(), ..pos });
        }
        return Ok(json!({ "id": id_of(uid) }));
    }
    after.geometry = o.geometry.clone();
    if v.get("fill").is_some() {
        after.fill.clone_from(&o.fill);
    }
    if v.get("stroke").is_some() {
        after.stroke = o
            .stroke
            .clone()
            .map(|st| kition_office_core::ops::DrawingOp::Format {
                ids: vec![],
                format: kition_office_core::ops::Format { stroke: Some(st), ..Default::default() },
            })
            .and_then(|op| {
                let mut x = before.clone();
                op.apply(&mut x).ok()?;
                x.stroke
            });
    }
    if o.text.is_some() {
        after.text.clone_from(&o.text);
    }
    if has_frame {
        after.frame = o.frame;
        after.frame.rotation = o.frame.rotation;
    }
    let moves = page.map_or(has_frame, |page| page.send(&mut after, has_frame));
    write_back(s, "drawing.insert", uid, &before, &after, moves)?;
    if let Some(wrap) = wrap {
        set_wrap(s, uid, wrap)?;
    }
    Ok(json!({ "id": id_of(uid) }))
}

/// Object `uid` wrapped `wrap`: a floating one keeps its place, an inline one starts floating at
/// its anchor (or a floating one goes in line).
/// `drawing.insert {kind: "picture", picture: {path, description?}, frame?, placement?}`: the
/// image file of the workspace (through the host in a hosted session, KHP A29) as a picture at
/// the selection, as wide as `frame.width` (its own size fitted to the column without one), then
/// placed and sized as the frame says.
fn insert_picture(s: &mut Session, o: &DrawingObject, v: &Value, wrap: Option<Wrap>, page: Option<&NamedPage>) -> CmdResult {
    const CMD: &str = "drawing.insert";
    let picture = o.picture.clone().unwrap_or_default();
    let path = picture.path.as_deref().map(str::trim).unwrap_or_default();
    let bytes = crate::disk::read_lent(path).map_err(|e| CmdError::Failed(format!("{CMD}: picture.path `{path}`: {e}")))?;
    let frame = v.get("frame");
    let given = |name: &str| frame.and_then(|f| f.get(name)).is_some_and(|x| !x.is_null());
    let width = given("width").then_some(o.frame.width as f32);
    let made = super::insert::picture_from(s, bytes, width, picture.description.as_deref().unwrap_or(""))?;
    s.touch(); // lay out the picture just put in: its place is measured from there
    let uid = made.get("id").and_then(Value::as_str).and_then(kition_doc_doc::ids::parse_shape).unwrap_or(0);
    let pos = place_of(s, uid).ok_or_else(|| CmdError::Failed(format!("{CMD}: the new picture was not found")))?;
    let obj = s
        .doc
        .para_at(&pos)
        .and_then(|p| p.object_at(pos.off))
        .cloned()
        .ok_or_else(|| CmdError::Failed(format!("{CMD}: the new picture vanished")))?;
    let before = to_drawing(s, &pos, &obj);
    let mut after = before.clone();
    let placed = given("x") || given("y");
    if placed {
        after.frame.x = o.frame.x;
        after.frame.y = o.frame.y;
    }
    let moved = page.map_or(placed, |page| page.send(&mut after, placed));
    if given("height") {
        after.frame.height = o.frame.height;
    }
    after.frame.rotation = o.frame.rotation;
    after.frame.flip_h = o.frame.flip_h;
    after.frame.flip_v = o.frame.flip_v;
    if after != before {
        write_back(s, CMD, uid, &before, &after, moved)?;
    }
    if let Some(wrap) = wrap {
        set_wrap(s, uid, wrap)?;
    }
    Ok(json!({ "id": id_of(uid) }))
}

fn set_wrap(s: &mut Session, uid: u32, wrap: Wrap) -> Result<(), CmdError> {
    let pos = place_of(s, uid).ok_or_else(|| fail("drawing.insert", DrawingError::not_found(&id_of(uid))))?;
    edit(s, &pos, |o| {
        if let Some(f) = o.float_mut() {
            f.set_wrap(wrap);
        }
    })
}

fn apply(s: &mut Session, cmd: &str, v: &Value) -> CmdResult {
    let op = DrawingOp::parse(cmd, v).map_err(|e| fail(cmd, e))?;
    let ids: Vec<u32> = op.ids().iter().map(|id| uid_of_id(id).map_err(|e| fail(cmd, e))).collect::<Result<_, _>>()?;
    // Every object first, so a bad id or value changes nothing.
    let mut changes = Vec::new();
    for uid in &ids {
        let (pos, o) = find(s, cmd, *uid)?;
        let before = to_drawing(s, &pos, &o);
        let mut after = before.clone();
        op.apply(&mut after).map_err(|e| fail(cmd, e))?;
        // Its page is that of its anchor, the character it has in the text.
        let page = |o: &DrawingObject| o.placement.extra.get("page").cloned();
        if page(&after).is_some_and(|page_named| Some(page_named) != page(&before)) {
            return Err(fail(cmd, DrawingError::unsupported("placement.page", TO_ANOTHER_PAGE)));
        }
        changes.push((*uid, before, after));
    }
    if let DrawingOp::Delete(_) = op {
        for uid in &ids {
            let (pos, _) = find(s, cmd, *uid)?;
            let end = Pos { off: pos.off + kition_doc_doc::para::OBJ.len_utf8(), ..pos.clone() };
            s.doc.delete_range(&pos, &end)?;
        }
        s.doc.prune_text_boxes();
        s.sel = Selection::caret(s.doc.clamp(&s.sel.focus));
        return Ok(json!({ "deleted": ids.len() }));
    }
    let mut frames = Vec::new();
    for (uid, before, after) in &changes {
        let moved = after.frame.x != before.frame.x || after.frame.y != before.frame.y;
        write_back(s, cmd, *uid, before, after, moved)?;
        let (pos, o) = find(s, cmd, *uid)?;
        frames.push(json!(to_drawing(s, &pos, &o).frame));
    }
    reroute_connectors(s)?;
    Ok(json!({ "frames": frames }))
}

/// Writes what differs between `before` and `after` into shape `uid`. `moved`: put it where the
/// frame says (it floats, as a drag makes it).
fn write_back(s: &mut Session, cmd: &str, uid: u32, before: &DrawingObject, after: &DrawingObject, moved: bool) -> Result<(), CmdError> {
    kition_office_core::ops::check_frame(&after.frame).map_err(|e| fail(cmd, e))?;
    if before.kind == dm::ObjectKind::Chart {
        return chart_back(s, cmd, uid, before, after, moved);
    }
    // A group moves, resizes and turns with its members; its members keep their own looks.
    if before.kind == dm::ObjectKind::Group
        && (DrawingObject { frame: before.frame, placement: before.placement.clone(), ..after.clone() }) != *before
    {
        return Err(fail(cmd, DrawingError::unsupported("kind", "a group's members are formatted one by one")));
    }
    // A picture moves, resizes and turns like a shape, and takes its alternative text
    // (`picture.description`); its image and its look are the picture's (the image commands).
    if before.kind == dm::ObjectKind::Picture {
        for (property, changed) in [
            ("fill", after.fill != before.fill),
            ("stroke", after.stroke != before.stroke),
            ("geometry", after.geometry != before.geometry),
            ("text", after.text != before.text),
            ("effects", after.effects != before.effects),
            ("picture.media", after.picture.as_ref().map(|p| &p.media) != before.picture.as_ref().map(|p| &p.media)),
        ] {
            if changed {
                return Err(fail(cmd, DrawingError::unsupported(property, "a picture's image and look are changed with the image commands")));
            }
        }
    }
    let description = (after.picture.as_ref().map(|p| &p.description) != before.picture.as_ref().map(|p| &p.description))
        .then(|| after.picture.as_ref().and_then(|p| p.description.clone()).unwrap_or_default());
    // Ink moves and resizes like a shape; its look is its pen's (`drawing.ink`).
    if before.kind == dm::ObjectKind::Ink {
        for (property, changed) in [
            ("fill", after.fill != before.fill),
            ("stroke", after.stroke != before.stroke),
            ("geometry", after.geometry != before.geometry),
            ("text", after.text != before.text),
        ] {
            if changed {
                return Err(fail(cmd, DrawingError::unsupported(property, "ink keeps its pen's look")));
            }
        }
    }
    // Check every value before changing anything: the description converted to the stored values
    // by the shared conversions.
    let unsupported = |property: &str, e: kition_office_core::stored::ConvertError| fail(cmd, DrawingError::unsupported(property, &e.0));
    let fill = match (&after.fill, after.fill != before.fill) {
        (_, false) => None,
        (Some(f), true) => Some(Fill::try_from(f).map_err(|e| unsupported("fill", e))?),
        (None, true) => Some(Fill::None),
    };
    // The outline: its paint, width and dash, and the ends, cap and join it gives; the pen's other
    // members stay.
    let stroke = match (&after.stroke, after.stroke != before.stroke) {
        (Some(st), true) => {
            let line = Line::try_from(st).map_err(|e| unsupported("stroke.dash", e))?;
            let paint = if st.none { Fill::None } else { line.fill.unwrap_or_else(|| Fill::Solid(Rgb::BLACK.into())) };
            let dash = line.dash.filter(|d| !matches!(d, kition_doc_doc::drawing::Dash::Preset(kition_doc_doc::drawing::DashPreset::Solid)));
            let width = line.width.map(|w| kition_doc_doc::drawing::quant::extent(w.clamp(0.0, 72.0)));
            Some(Line { fill: Some(paint), width, dash, ..line })
        }
        _ => None,
    };
    let geom = match (&after.geometry, after.geometry != before.geometry) {
        (dm::Geometry::Preset { preset, .. }, true) => {
            if kition_office_core::preset::info(preset).is_none() {
                return Err(fail(cmd, DrawingError::unsupported("geometry.preset", format!("preset `{preset}` is not drawn"))));
            }
            Some(Geom::from(&after.geometry))
        }
        (dm::Geometry::Custom { .. }, true) => {
            return Err(fail(cmd, DrawingError::unsupported("geometry.paths", "custom geometry is drawn with the Draw tab")));
        }
        _ => None,
    };
    // The words, the warp (art text, DR26) and the frame (anchor, margins, wrapping, autofit)
    // change apart: a new warp or frame keeps the text's formatting.
    let unbent = |t: &Option<dm::TextBody>| {
        t.clone().map(|t| {
            let d = dm::TextBody::default();
            dm::TextBody { warp: None, vertical_align: d.vertical_align, insets: d.insets, wrap: d.wrap, autofit: d.autofit, ..t }
        })
    };
    let text = match (&after.text, unbent(&after.text) != unbent(&before.text)) {
        (Some(t), true) => {
            let shape = s.doc.find_shape(uid).and_then(|pos| s.doc.para_at(&pos)?.object_at(pos.off));
            let story = if let Some(InlineObject::Shape { story, .. }) = shape { *story } else { None };
            Some(story_blocks(t, &s.doc, story).map_err(|e| fail(cmd, e))?)
        }
        _ => None,
    };
    let warp_of = |t: &Option<dm::TextBody>| t.as_ref().and_then(|t| t.warp.clone());
    let warp =
        (warp_of(&after.text) != warp_of(&before.text)).then(|| warp_of(&after.text).map(|w| Geom::Preset { preset: w.preset, adjust: w.adjust }));
    let frame_of_text = |t: &Option<dm::TextBody>| t.as_ref().map(|t| (t.vertical_align, t.insets, t.wrap, t.autofit));
    let text_frame = (frame_of_text(&after.text) != frame_of_text(&before.text)).then(|| {
        after.text.as_ref().and_then(|t| {
            let frame = TextFrame {
                direction: None,
                vertical_align: match t.vertical_align {
                    dm::VerticalAlign::Top => VerticalAlign::Top,
                    dm::VerticalAlign::Center => VerticalAlign::Center,
                    dm::VerticalAlign::Bottom => VerticalAlign::Bottom,
                },
                insets: t.insets.map(|v| v.clamp(0.0, 1584.0) as f32),
                wrap: t.wrap,
                // A word processor's text box does not shrink its text: a shrink is none.
                resize: t.autofit == dm::Autofit::Resize,
            };
            (frame != TextFrame::default()).then_some(frame)
        })
    });
    // Shadow, glow, soft edges and reflection, converted; a shadow keeps the members the
    // description does not hold.
    let effects = if after.effects != before.effects {
        let e = after.effects.clone().unwrap_or_default();
        let shadow = e
            .shadow
            .as_ref()
            .map(|sh| kition_doc_doc::effects::Shadow::try_from(sh).map(|x| kition_doc_doc::effects::Shadow { rotate_with_shape: false, ..x }))
            .transpose()
            .map_err(|e| unsupported("effects.shadow.color", e))?;
        let glow = e.glow.as_ref().map(kition_doc_doc::effects::Glow::try_from).transpose().map_err(|e| unsupported("effects.glow.color", e))?;
        Some((shadow, glow, e.soft_edge, e.reflection))
    } else {
        None
    };
    // A connector's glued ends (`drawing.reconnect`): to shapes that are there.
    let connection = if after.connection != before.connection {
        let end = |e: &Option<kition_office_core::connect::End>| -> Result<Option<(u32, u32)>, CmdError> {
            let Some(e) = e else { return Ok(None) };
            let uid = kition_doc_doc::ids::parse_shape(&e.id)
                .filter(|u| s.doc.find_shape(*u).is_some())
                .ok_or_else(|| fail(cmd, DrawingError::not_found(&e.id)))?;
            Ok(Some((uid, u32::try_from(e.site).unwrap_or(0))))
        };
        let c = after.connection.clone().unwrap_or_default();
        let (start, end) = (end(&c.start)?, end(&c.end)?);
        Some((start.is_some() || end.is_some()).then_some(kition_doc_doc::graphic::Connection { start, end }))
    } else {
        None
    };
    let spun = (after.frame.rotation, after.frame.flip_h, after.frame.flip_v) != (before.frame.rotation, before.frame.flip_h, before.frame.flip_v);
    let sized = (after.frame.width, after.frame.height) != (before.frame.width, before.frame.height);
    let (pos, _) = find(s, cmd, uid)?;
    // Text into the shape's story (a story made for it when it has none).
    let mut first_text = false;
    if let Some((mut text, lists)) = text {
        for (i, list) in lists.define(&mut s.doc.numbering) {
            if let Some(Block::Para(p)) = text.get_mut(i).map(std::sync::Arc::make_mut) {
                p.props.numbering = Some(list);
            }
        }
        let story = match s.doc.para_at(&pos).and_then(|p| p.object_at(pos.off)) {
            Some(InlineObject::Shape { story: Some(id), .. }) => *id,
            shape => {
                // A shape's first text looks as in a newly inserted shape: centred, in white (its
                // style's font colour, lt1); a text box's is plain.
                if matches!(shape, Some(InlineObject::Shape { kind, .. }) if *kind != DrawingKind::TextBox) {
                    first_text = true;
                    let white = kition_doc_doc::Color::from(theme_slot(s, 1));
                    for block in &mut text {
                        let Block::Para(p) = std::sync::Arc::make_mut(block) else { continue };
                        p.props.align.get_or_insert(kition_doc_doc::props::Align::Center);
                        for props in p.runs.iter_mut().map(|r| &mut r.props).chain(std::iter::once(&mut p.mark)) {
                            props.color.get_or_insert_with(|| white.clone());
                        }
                    }
                }
                let id = s.doc.add_part(PartKind::TextBox, vec![para_block(Paragraph::new())]);
                edit(s, &pos, |o| {
                    if let InlineObject::Shape { story, .. } = o {
                        *story = Some(id);
                    }
                })?;
                id
            }
        };
        if let Some(part) = s.doc.parts.get_mut(&story) {
            part.blocks = text;
        }
    }
    edit(s, &pos, |o| {
        if let InlineObject::Shape { kind, fill: f, stroke: st, geometry: g, float, effects: fx, warp: wp, connection: cn, text: bd, .. } = o {
            if let Some(next) = text_frame {
                let direction = bd.and_then(|b| b.direction);
                // A box that fits its text, or doesn't wrap it, keeps doing so when the change
                // leaves its wrapping and autofit at their defaults (a new anchor or margins).
                let unwrapped = bd.filter(|b| !b.wrap);
                *bd = match (next, unwrapped) {
                    (Some(f), Some(b)) if f.wrap && !f.resize => Some(TextFrame { wrap: false, resize: b.resize, ..f }),
                    (None, Some(b)) => Some(TextFrame { wrap: false, resize: b.resize, ..TextFrame::default() }),
                    (next, _) => next,
                };
                // The command has no word for the way the lines run: the box keeps its own.
                if direction.is_some() {
                    *bd = Some(TextFrame { direction, ..bd.unwrap_or_default() });
                }
            }
            // ...and sits in the middle, unless the text came with a frame of its own.
            if first_text && bd.is_none() {
                *bd = Some(TextFrame { vertical_align: VerticalAlign::Center, ..TextFrame::default() });
            }
            if let Some(c) = fill.clone() {
                *f = c;
            }
            if let Some(next) = warp.clone() {
                *wp = next;
            }
            if let Some(next) = connection {
                *cn = next;
            }
            if let Some((shadow, glow, soft_edge, reflection)) = effects.clone() {
                // A shadow that only changed what the description holds keeps the rest of its own.
                fx.shadow = match (shadow, fx.shadow.take()) {
                    (Some(new), Some(old)) => {
                        Some(kition_doc_doc::effects::Shadow { color: new.color, blur: new.blur, distance: new.distance, angle: new.angle, ..old })
                    }
                    (new, _) => new,
                };
                fx.glow = glow;
                fx.soft_edge = soft_edge;
                fx.reflection = reflection;
                *fx = kition_doc_doc::effects::sanitized(fx);
                // The room the effects take around the shape, as Shape Effects gives them.
                float.effect = kition_doc_doc::effects::extent(fx);
            }
            if let Some(line) = stroke.clone() {
                st.fill = line.fill;
                st.dash = line.dash;
                st.width = line.width.or(st.width);
                st.cap = line.cap.or(st.cap);
                st.join = line.join.or(st.join);
                st.head = line.head.or(st.head);
                st.tail = line.tail.or(st.tail);
            }
            if let Some(next) = &geom
                && *kind != DrawingKind::Ink
            {
                *g = next.clone();
            }
            if spun {
                float.set_spin(kition_doc_geom::Spin::new(after.frame.rotation as f32, after.frame.flip_h, after.frame.flip_v));
            }
        }
        if let InlineObject::Image { float, alt, .. } = o {
            if spun {
                float.set_spin(kition_doc_geom::Spin::new(after.frame.rotation as f32, after.frame.flip_h, after.frame.flip_v));
            }
            if let Some(text) = &description {
                text.clone_into(alt);
            }
        }
        if let InlineObject::Group { float, .. } = o
            && spun
        {
            float.set_spin(kition_doc_geom::Spin::new(after.frame.rotation as f32, after.frame.flip_h, after.frame.flip_v));
        }
    })?;
    // Size and place through the editor's own Move or Resize, on the object selected.
    if sized || moved {
        let end = Pos { off: pos.off + kition_doc_doc::para::OBJ.len_utf8(), ..pos.clone() };
        s.sel = Selection { anchor: pos.clone(), focus: end };
        let mut params = json!({ "frame": { "width": after.frame.width, "height": after.frame.height } });
        if moved {
            let page = after
                .placement
                .extra
                .get("page")
                .and_then(placement_page)
                .or_else(|| before.placement.extra.get("page").and_then(placement_page))
                .unwrap_or(0);
            params["frame"]["x"] = json!(after.frame.x);
            params["frame"]["y"] = json!(after.frame.y);
            params["page"] = json!(page);
        }
        s.run("arrange.bounds", &params)?;
    }
    wrap_back(s, cmd, uid, before, after)
}

/// How text wraps around object `uid` (`drawing.format {placement}`), when it differs: through the
/// editor's Wrap Text, on the object selected.
fn wrap_back(s: &mut Session, cmd: &str, uid: u32, before: &DrawingObject, after: &DrawingObject) -> Result<(), CmdError> {
    let wrap_of = |o: &DrawingObject| o.placement.extra.get("wrap").cloned();
    if wrap_of(after) == wrap_of(before) {
        return Ok(());
    }
    let Some(wrap) = wrap_of(after) else {
        return Err(fail(
            cmd,
            DrawingError::invalid(
                "`placement.wrap` is how text wraps around it: inline, square, tight, through, topAndBottom, behindText or inFrontOfText",
            ),
        ));
    };
    let (pos, _) = find(s, cmd, uid)?;
    let end = Pos { off: pos.off + kition_doc_doc::para::OBJ.len_utf8(), ..pos.clone() };
    s.sel = Selection { anchor: pos, focus: end };
    s.run("arrange.wrap", &json!({ "wrap": wrap }))?;
    Ok(())
}

/// Writes what differs between `before` and `after` into chart `uid`: its frame (a chart does not
/// turn, and has no fill, outline, outline shape, text or effects of a shape's), how text wraps
/// around it, and its part.
fn chart_back(s: &mut Session, cmd: &str, uid: u32, before: &DrawingObject, after: &DrawingObject, moved: bool) -> Result<(), CmdError> {
    if (after.frame.rotation, after.frame.flip_h, after.frame.flip_v) != (before.frame.rotation, before.frame.flip_h, before.frame.flip_v) {
        return Err(fail(cmd, DrawingError::unsupported("frame.rotation", "a chart does not turn")));
    }
    for (property, changed) in [
        ("fill", after.fill != before.fill),
        ("stroke", after.stroke != before.stroke),
        ("geometry", after.geometry != before.geometry),
        ("text", after.text != before.text),
    ] {
        if changed {
            return Err(fail(cmd, DrawingError::unsupported(property, "a chart's look is changed with drawing.chart")));
        }
    }
    if after.effects != before.effects {
        return Err(fail(cmd, DrawingError::unsupported("effects", "a chart takes no effects: its look is changed with drawing.chart")));
    }
    let (pos, o) = find(s, cmd, uid)?;
    let InlineObject::Graphic { graphic, .. } = &o else { return Err(fail(cmd, DrawingError::not_found(&id_of(uid)))) };
    if after.chart != before.chart {
        let spec = after.chart.as_ref().ok_or_else(|| fail(cmd, DrawingError::unsupported("chart", "this chart's part could not be read")))?;
        let new = chart_changed(s, graphic, spec, before.frame.width as f32, before.frame.height as f32).map_err(|e| fail(cmd, e))?;
        edit(s, &pos, |o| {
            if let InlineObject::Graphic { graphic, .. } = o {
                *graphic = std::sync::Arc::new(new);
            }
        })?;
    }
    let sized = (after.frame.width, after.frame.height) != (before.frame.width, before.frame.height);
    if sized || moved {
        let end = Pos { off: pos.off + kition_doc_doc::para::OBJ.len_utf8(), ..pos.clone() };
        s.sel = Selection { anchor: pos.clone(), focus: end };
        let mut params = json!({ "frame": { "width": after.frame.width, "height": after.frame.height } });
        if moved {
            let page = after
                .placement
                .extra
                .get("page")
                .and_then(placement_page)
                .or_else(|| before.placement.extra.get("page").and_then(placement_page))
                .unwrap_or(0);
            params["frame"]["x"] = json!(after.frame.x);
            params["frame"]["y"] = json!(after.frame.y);
            params["page"] = json!(page);
        }
        s.run("arrange.bounds", &params)?;
    }
    // A chart made or edited here is drawn at its size, not scaled (its text keeps its size).
    if sized
        && let Ok((pos, InlineObject::Graphic { w, h, graphic, .. })) = find(s, cmd, uid)
        && kition_doc_docx::chart_edited(&s.doc, &graphic)
    {
        let redrawn = chart_drawn(s, (*graphic).clone(), w, h);
        edit(s, &pos, |o| {
            if let InlineObject::Graphic { graphic, .. } = o {
                *graphic = std::sync::Arc::new(redrawn);
            }
        })?;
    }
    wrap_back(s, cmd, uid, before, after)
}

fn edit(s: &mut Session, pos: &Pos, f: impl FnOnce(&mut InlineObject)) -> Result<(), CmdError> {
    let para = s.doc.para_mut(pos.story, &pos.path)?;
    let o = para.object_at_mut(pos.off).ok_or_else(|| CmdError::Failed("the shape vanished".into()))?;
    f(o);
    para.touch();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_doc_doc::Document;

    fn session() -> Session {
        let mut s = Session::new(Document::new());
        s.run("text.insert", &json!({ "text": "Some text before the shapes. " })).unwrap();
        s
    }

    /// A floating shape inserted while text is selected is anchored at the selection's start and
    /// takes no text away; an inline one replaces the selection as typing does.
    #[test]
    fn a_floating_object_replaces_no_selected_text() {
        let mut s = session();
        let text = |s: &Session| s.doc.para_at(&Pos::body(0, 0)).map(|p| p.plain_text().to_string()).unwrap_or_default();
        let before = text(&s);
        for params in [
            json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "x": 72, "y": 400, "width": 100, "height": 50 }, "placement": { "page": "page:1" } }),
            json!({ "kind": "shape", "geometry": { "preset": "rect" }, "frame": { "width": 100, "height": 50 }, "placement": { "wrap": "square" } }),
        ] {
            s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, 4) };
            s.run("drawing.insert", &params).unwrap();
            assert!(text(&s).contains(before.trim()), "{params}: {}", text(&s));
        }
    }

    #[test]
    fn floating_objects_move_in_the_stack_in_one_step_and_reopen() {
        let mut s = session();
        // Each insert selects the new object; the next goes in after it, not over it.
        let ins = |s: &mut Session, preset: &str, x: f64| -> String {
            let id = s
                .run("drawing.insert", &json!({ "geometry": { "preset": preset }, "frame": { "x": x, "y": 300, "width": 120, "height": 80 } }))
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            s.run("select.collapse", &json!({ "end": true })).unwrap();
            id
        };
        let (a, b, c) = (ins(&mut s, "rect", 100.0), ins(&mut s, "ellipse", 140.0), ins(&mut s, "triangle", 180.0));
        let order = |s: &mut Session| -> Vec<String> {
            s.sel = Selection::caret(Pos::body(0, 0));
            let d = s.run("drawing.describe", &json!({})).unwrap();
            d["objects"].as_array().unwrap().iter().map(|o| o["id"].as_str().unwrap().to_string()).collect()
        };
        // Each new one goes on top.
        assert_eq!(order(&mut s), [a.clone(), b.clone(), c.clone()]);
        s.run("drawing.arrange", &json!({ "ids": [a], "order": "front" })).unwrap();
        assert_eq!(order(&mut s), [b.clone(), c.clone(), a.clone()]);
        s.run("drawing.arrange", &json!({ "ids": [a], "order": "backward" })).unwrap();
        assert_eq!(order(&mut s), [b.clone(), a.clone(), c.clone()]);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(order(&mut s), [b.clone(), c.clone(), a.clone()]);
        // Layout draws them in that order: the rectangle's outline last.
        let layout = kition_doc_layout::layout(&s.doc, &mut kition_doc_layout::LayoutCache::default(), &kition_doc_layout::LayoutOptions::default());
        let shapes: Vec<u32> = layout.pages[0]
            .items
            .iter()
            .filter_map(|it| {
                if let kition_doc_layout::Placed::Object { story, path, off, .. } = it {
                    s.doc.para(*story, path).and_then(|p| p.object_at(*off)).and_then(InlineObject::object_uid)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(shapes.iter().map(|u| kition_doc_doc::ids::shape(*u)).collect::<Vec<_>>(), [b.clone(), c.clone(), a.clone()]);
        // An inline object has no place in the stack; an unknown id changes nothing.
        s.run("select.collapse", &json!({ "end": true })).unwrap();
        let inline = s.run("drawing.insert", &json!({ "geometry": { "preset": "rect" } })).unwrap()["id"].as_str().unwrap().to_string();
        let e = s.run("drawing.arrange", &json!({ "ids": [inline], "order": "front" })).unwrap_err();
        assert!(e.to_string().contains("unsupported"), "{e}");
        assert!(s.run("drawing.arrange", &json!({ "ids": ["shape:999"], "order": "front" })).is_err());
        s.run("drawing.delete", &json!({ "ids": [inline] })).unwrap();
        // Saved and reopened, the stack stays.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        assert_eq!(order(&mut back), [b, c, a]);
    }

    #[test]
    fn a_grouped_picture_keeps_its_id_in_the_file() {
        let mut s = session();
        let shape = s
            .run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": { "x": 300, "y": 300, "width": 80, "height": 60 } }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let key = s.doc.add_media(b"\x89PNG\r\n\x1a\n".to_vec(), "png");
        let mut picture = InlineObject::new_image(&key, 40.0, 30.0);
        if let Some(float) = picture.float_mut() {
            float.wrap = kition_doc_doc::para::Wrap::Square;
        }
        s.doc.insert_object(&Pos::body(0, 0), picture, &Default::default()).unwrap();
        s.doc.assign_object_ids();
        let picture = s.doc.para_at(&Pos::body(0, 0)).and_then(|p| p.object_at(0)).and_then(InlineObject::tool_uid).map(id_of).unwrap();
        let g = s.run("drawing.group", &json!({ "ids": [picture, shape] })).unwrap()["id"].as_str().unwrap().to_string();
        let members = |s: &mut Session, g: &str| {
            let mut ids = obj(s, g).members.unwrap();
            ids.sort();
            ids
        };
        let mut both = vec![picture.clone(), shape];
        both.sort();
        assert_eq!(members(&mut s, &g), both);
        let mut back = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
        assert_eq!(members(&mut back, &g), both);
        assert_eq!(obj(&mut back, &picture).kind, dm::ObjectKind::Picture);
        // Pictures without a number, or with another one's, get one of their own.
        for number in [0, kition_doc_doc::ids::parse_shape(&g).unwrap()] {
            let pos = back.doc.find_shape(kition_doc_doc::ids::parse_shape(&g).unwrap()).unwrap();
            let Some(InlineObject::Group { children, .. }) = back.doc.para_mut(pos.story, &pos.path).unwrap().object_at_mut(pos.off) else {
                panic!()
            };
            children.iter_mut().filter(|c| matches!(c.obj, InlineObject::Image { .. })).for_each(|c| c.obj.set_tool_uid(number));
            assert!(back.doc.assign_object_ids());
            let ids = members(&mut back, &g);
            assert!(ids.len() == 2 && ids[0] != ids[1] && !ids.contains(&g), "{ids:?}");
            assert!(!back.doc.assign_object_ids(), "numbered once");
        }
        let mut freed: Vec<String> = serde_json::from_value(s.run("drawing.ungroup", &json!({ "ids": [g] })).unwrap()["ids"].clone()).unwrap();
        freed.sort();
        assert_eq!(freed, both);
    }

    #[test]
    fn floating_objects_group_move_together_ungroup_and_reopen() {
        let mut s = session();
        let ins = |s: &mut Session, preset: &str, x: f64| -> String {
            let id = s
                .run("drawing.insert", &json!({ "geometry": { "preset": preset }, "frame": { "x": x, "y": 300, "width": 80, "height": 60 } }))
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            s.run("select.collapse", &json!({ "end": true })).unwrap();
            id
        };
        let (a, b, c) = (ins(&mut s, "rect", 100.0), ins(&mut s, "ellipse", 300.0), ins(&mut s, "triangle", 450.0));
        let g = s.run("drawing.group", &json!({ "ids": [a, b] })).unwrap()["id"].as_str().unwrap().to_string();
        let group = obj(&mut s, &g);
        assert_eq!(group.kind, dm::ObjectKind::Group);
        assert_eq!(group.members.as_deref(), Some(&[a.clone(), b.clone()][..]), "members keep their ids");
        assert!((group.frame.x - 100.0).abs() < 0.5 && (group.frame.width - 280.0).abs() < 0.5, "{:?}", group.frame);
        // A member is still described, where the group shows it.
        let m = obj(&mut s, &b);
        assert!((m.frame.x - 300.0).abs() < 0.5 && m.geometry == dm::Geometry::preset("ellipse"), "{:?}", m.frame);
        // Moving the group carries its members; a member is changed through its group.
        s.run("drawing.transform", &json!({ "ids": [g], "dx": 40 })).unwrap();
        assert!((obj(&mut s, &b).frame.x - 340.0).abs() < 0.5);
        assert!(
            s.run("drawing.format", &json!({ "ids": [g], "fill": { "color": { "rgb": "#FF0000" } } }))
                .unwrap_err()
                .to_string()
                .contains("unsupported")
        );
        assert!(s.run("drawing.transform", &json!({ "ids": [a], "dx": 5 })).unwrap_err().to_string().contains("unsupported"));
        assert!(s.run("drawing.group", &json!({ "ids": [c] })).is_err());
        assert!(s.run("drawing.ungroup", &json!({ "ids": [c] })).unwrap_err().to_string().contains("unsupported"));
        // Saved and reopened: the group and its members keep their ids.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let reopened = obj(&mut back, &g);
        assert_eq!((reopened.kind, reopened.members.clone()), (dm::ObjectKind::Group, Some(vec![a.clone(), b.clone()])));
        // Ungrouping puts the members back where they appear, in one step.
        let r = s.run("drawing.ungroup", &json!({ "ids": [g] })).unwrap();
        assert_eq!(r["ids"], json!([a, b]));
        assert!((obj(&mut s, &b).frame.x - 340.0).abs() < 0.5);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(obj(&mut s, &g).kind, dm::ObjectKind::Group);
    }

    /// A document of a floating group (`shape:1`) of `members` shapes, a hundred to a row, a point
    /// apart, turned by 30 degrees; each with the id `id` gives it (0: none, as a file may leave it).
    /// It is opened as a file is ([`Session::set_document`]), which is when objects get their ids.
    fn grouped(members: usize, id: impl Fn(usize) -> u32) -> Session {
        use kition_doc_doc::para::{Anchor, GroupChild};
        let member = |i: usize| {
            let mut obj = InlineObject::new_shape(DrawingKind::Shape, kition_doc_doc::drawing::rect(), 1.0, 1.0);
            obj.set_object_uid(id(i));
            if let Some(float) = obj.float_mut() {
                float.rot = 30.0;
            }
            GroupChild { x: (i % 100) as f32, y: (i / 100) as f32, obj }
        };
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 100.0, y: 200.0, ..Default::default() };
        let children = (0..members).map(member).collect();
        let group = InlineObject::Group { w: 200.0, h: 200.0, float, ch_w: 200.0, ch_h: 200.0, children, uid: 1 };
        let mut doc = Document::new();
        doc.insert_object(&Pos::body(0, 0), group, &CharProps::default()).unwrap();
        let mut s = Session::new(Document::new());
        s.set_document(doc);
        s
    }

    /// The members of the largest group a file has, described in one call: the group was looked
    /// through and copied once for each of them.
    #[test]
    fn a_large_groups_members_are_described_in_one_pass() {
        let mut s = grouped(kition_doc_doc::para::MAX_GROUP_CHILDREN, |i| i as u32 + 2);
        let mut members = obj(&mut s, "shape:1").members.unwrap();
        assert_eq!(members.len(), kition_doc_doc::para::MAX_GROUP_CHILDREN);
        // Answered in the order asked, the group among them.
        members.reverse();
        members.push("shape:1".into());
        let started = std::time::Instant::now();
        let d = s.run("drawing.describe", &json!({ "ids": members })).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "{:?}", started.elapsed());
        let objects = d["objects"].as_array().unwrap();
        assert!(objects.iter().map(|o| &o["id"]).eq(members.iter()));
        // Each where the group shows it, turned as it is.
        for (o, i) in objects.iter().zip((0..members.len() - 1).rev()) {
            let near = |member: &str, at: f64| (o["frame"][member].as_f64().unwrap() - at).abs() < 0.01;
            assert!(near("x", 100.0 + (i % 100) as f64) && near("y", 200.0 + (i / 100) as f64), "{i}: {}", o["frame"]);
            assert!(near("width", 1.0) && near("rotation", 30.0), "{i}: {}", o["frame"]);
        }
        assert!(s.run("drawing.describe", &json!({ "ids": ["shape:2", "shape:99999"] })).is_err());
    }

    /// Ink in a group drawn at half its width: its points are where the group shows them. They were the
    /// stored ones, from the scaled frame's corner.
    #[test]
    fn a_grouped_ink_strokes_points_are_where_it_is_drawn() {
        use kition_doc_doc::para::{Anchor, GroupChild};
        let mut ink = InlineObject::new_shape(DrawingKind::Ink, kition_doc_doc::drawing::rect(), 40.0, 40.0);
        ink.set_object_uid(2);
        if let InlineObject::Shape { ink, .. } = &mut ink {
            ink.push(kition_office_core::ink::InkStroke { width: 1.0, points: vec![[10.0, 10.0, 0.5], [30.0, 20.0, 0.5]], ..Default::default() });
        }
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 100.0, y: 200.0, ..Default::default() };
        let children = vec![GroupChild { x: 10.0, y: 10.0, obj: ink }];
        let group = InlineObject::Group { w: 100.0, h: 200.0, float, ch_w: 200.0, ch_h: 200.0, children, uid: 1 };
        let mut doc = Document::new();
        doc.insert_object(&Pos::body(0, 0), group, &CharProps::default()).unwrap();
        let mut s = Session::new(Document::new());
        s.set_document(doc);
        let points: Vec<[i64; 2]> =
            obj(&mut s, "shape:2").ink.unwrap()[0].points.iter().map(|p| [p[0], p[1]].map(|v| (v * 100.0).round() as i64)).collect();
        assert_eq!(points, [[11_000, 22_000], [12_000, 23_000]]);
    }

    /// The shapes of a group a file gives no ids: ungrouping answered none of them.
    #[test]
    fn ungrouping_a_files_unnumbered_shapes_answers_each() {
        let mut s = grouped(2001, |_| 0);
        let members = obj(&mut s, "shape:1").members.unwrap();
        assert_eq!(members.len(), 2001);
        let freed: Vec<String> = serde_json::from_value(s.run("drawing.ungroup", &json!({ "ids": ["shape:1"] })).unwrap()["ids"].clone()).unwrap();
        assert_eq!(freed, members, "as the group listed them");
        // Each of them names one shape of the document.
        let placed: std::collections::BTreeSet<String> = s.doc.shapes().iter().map(|(_, o)| id_of(uid_of(o))).collect();
        assert_eq!((placed.len(), placed), (2001, freed.into_iter().collect()));
    }

    #[test]
    fn gradient_fills_format_describe_undo_and_reopen() {
        let mut s = session();
        let id = s
            .run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": { "x": 100, "y": 300, "width": 200, "height": 100 } }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let gradient = json!({ "gradient": { "stops": [{ "position": 0, "color": { "rgb": "#204080" } }, { "position": 1, "color": { "rgb": "#C7CFDF" } }], "angle": 90 } });
        s.run("drawing.format", &json!({ "ids": [id], "fill": gradient })).unwrap();
        let expected: dm::Fill = serde_json::from_value(gradient).unwrap();
        assert_eq!(obj(&mut s, &id).fill.as_ref(), Some(&expected));
        let radial = json!({ "gradient": { "stops": [{ "position": 0, "color": { "rgb": "#FFFFFF" } }, { "position": 1, "color": { "rgb": "#000000" } }], "path": "circle" } });
        s.run("drawing.format", &json!({ "ids": [id], "fill": radial })).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(obj(&mut s, &id).fill.as_ref(), Some(&expected));
        // A theme colour is kept as the theme colour (the stored colour is the shared one); undo
        // puts the gradient back. A solid fill replaces the gradient.
        s.run("drawing.format", &json!({ "ids": [id], "fill": { "gradient": { "stops": [{ "position": 0, "color": { "theme": "accent1" } }, { "position": 1, "color": { "rgb": "#000000" } }] } } }))
            .unwrap();
        assert!(
            matches!(obj(&mut s, &id).fill, Some(dm::Fill::Gradient(g)) if g.stops[0].color.base == dm::ColorBase::Theme(kition_doc_doc::SchemeSlot::Accent1))
        );
        s.run("edit.undo", &json!({})).unwrap();
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        assert_eq!(obj(&mut back, &id).fill, Some(expected));
        s.run("drawing.format", &json!({ "ids": [id], "fill": { "color": { "rgb": "#FF0000" } } })).unwrap();
        assert_eq!(obj(&mut s, &id).fill, Some(dm::Fill::Solid(dm::Color::rgb(kition_kdm::color::Rgb(255, 0, 0)))));
    }

    #[test]
    fn shadows_and_glows_format_describe_undo_and_reopen() {
        let mut s = session();
        let id = s
            .run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": { "x": 100, "y": 300, "width": 200, "height": 100 } }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        s.run(
            "drawing.format",
            &json!({ "ids": [id], "effects": { "shadow": { "color": { "rgb": "#000000", "alpha": 0.4 }, "blur": 4, "distance": 3, "angle": 45 }, "glow": { "color": { "rgb": "#5645D4", "alpha": 0.6 }, "size": 6 } } }),
        )
        .unwrap();
        let e = obj(&mut s, &id).effects.unwrap();
        let shadow = e.shadow.clone().unwrap();
        assert_eq!((shadow.blur, shadow.distance, shadow.angle, shadow.color.alpha), (4.0, 3.0, 45.0, Some(0.4)));
        assert_eq!(e.glow.as_ref().map(|g| (g.size, g.color.alpha)), Some((6.0, Some(0.6))));
        s.run("drawing.format", &json!({ "ids": [id], "effects": { "shadow": null } })).unwrap();
        assert!(obj(&mut s, &id).effects.is_some_and(|e| e.shadow.is_none() && e.glow.is_some()));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(obj(&mut s, &id).effects, Some(e.clone()));
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        assert_eq!(obj(&mut back, &id).effects, Some(e));
        // A glow in a theme colour is kept as the theme colour.
        s.run("drawing.format", &json!({ "ids": [id], "effects": { "glow": { "color": { "theme": "accent1" }, "size": 4 } } })).unwrap();
        let glow = obj(&mut s, &id).effects.and_then(|e| e.glow).unwrap();
        assert_eq!(glow.color.base, dm::ColorBase::Theme(kition_doc_doc::SchemeSlot::Accent1));
    }

    #[test]
    fn shape_text_alignment_reads_back_as_written() {
        let mut s = session();
        let id = s
            .run(
                "drawing.insert",
                &json!({ "geometry": { "preset": "rect" }, "frame": { "x": 100, "y": 300, "width": 240, "height": 120 }, "text": "x" }),
            )
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let paragraphs = json!([
            { "align": "justify", "alignLast": "justify", "justifyBy": "character", "runs": [{ "text": "spread" }] },
            { "align": "justify", "justifyBy": "kashida", "runs": [{ "text": "kashida" }] },
            { "align": "right", "runs": [{ "text": "end" }] }
        ]);
        s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": paragraphs } })).unwrap();
        let read = |s: &mut Session| {
            let t = obj(s, &id).text.unwrap();
            t.paragraphs.iter().map(|p| (p.align, p.align_last, p.justify_by)).collect::<Vec<_>>()
        };
        let want = vec![
            (Some(dm::Align::Justify), Some(dm::AlignLast::Justify), Some(dm::JustifyBy::Character)),
            (Some(dm::Align::Justify), None, Some(dm::JustifyBy::Kashida)),
            (Some(dm::Align::Right), None, None),
        ];
        assert_eq!(read(&mut s), want);
        // The description written back changes nothing, and a saved file keeps it.
        let described = serde_json::to_value(obj(&mut s, &id).text.unwrap()).unwrap();
        s.run("drawing.text", &json!({ "ids": [id], "text": described })).unwrap();
        assert_eq!(read(&mut s), want);
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        assert_eq!(read(&mut back), want);
    }

    #[test]
    fn shape_text_takes_runs_and_alignment_and_reopens() {
        let mut s = session();
        let id = s
            .run(
                "drawing.insert",
                &json!({ "geometry": { "preset": "rect" }, "frame": { "x": 100, "y": 300, "width": 240, "height": 120 }, "text": "x" }),
            )
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let paragraphs = json!([
            { "align": "center", "runs": [{ "text": "Q3 " }, { "text": "results", "bold": true, "fontSize": 18, "color": { "rgb": "#C00000" } }] },
            { "runs": [{ "text": "up 12%", "italic": true, "underline": "single", "fontFamily": "Arial" }] }
        ]);
        s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": paragraphs } })).unwrap();
        let t = obj(&mut s, &id).text.unwrap();
        assert_eq!(t.paragraphs.len(), 2);
        assert_eq!(t.paragraphs[0].align, Some(dm::Align::Center));
        let r = &t.paragraphs[0].runs[1];
        assert_eq!(
            (r.text.as_str(), r.bold, r.font_size, r.color.clone()),
            ("results", Some(true), Some(18.0), Some(dm::Color::rgb(kition_kdm::color::Rgb(0xC0, 0, 0))))
        );
        let r = &t.paragraphs[1].runs[0];
        assert_eq!(
            (r.italic, r.underline, r.font_family.as_deref()),
            (Some(true), Some(kition_office_core::stored::Underline::Single), Some("Arial"))
        );
        assert_eq!(t.text(), "Q3 results\nup 12%");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(obj(&mut s, &id).text.unwrap().text(), "x");
        s.run("edit.redo", &json!({})).unwrap();
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let again = obj(&mut back, &id).text.unwrap();
        assert_eq!(
            (again.paragraphs[0].align, again.paragraphs[0].runs[1].bold, again.paragraphs[1].runs[0].italic),
            (Some(dm::Align::Center), Some(true), Some(true))
        );
        // A run takes a theme colour too: it is stored as the shared colour.
        s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": [{ "runs": [{ "text": "a", "color": { "theme": "accent1" } }] }] } }))
            .unwrap();
        let run = &obj(&mut s, &id).text.unwrap().paragraphs[0].runs[0];
        assert_eq!(run.color.as_ref().map(|c| c.base.clone()), Some(dm::ColorBase::Theme(kition_doc_doc::SchemeSlot::Accent1)));
    }

    /// A run written to a text box takes the fonts of every script and a link as drawing.describe
    /// reads them back: East Asian and complex script families, a theme font by its word (the
    /// theme's font of that script), a web link; it reopens the same. Another script's theme font,
    /// a family beside a theme font, a theme font's code as a family and a link with a tooltip are
    /// refused.
    #[test]
    fn a_text_box_run_takes_every_scripts_font_and_a_link_as_described() {
        let mut s = session();
        let id = s
            .run("drawing.insert", &json!({ "kind": "textBox", "frame": { "x": 100, "y": 300, "width": 240, "height": 120 }, "text": "x" }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let runs = json!([
            { "text": "Body ", "themeFont": "minor", "themeFontEastAsian": "major" },
            { "text": "标题", "fontFamily": "Arial", "fontFamilyEastAsian": "SimSun", "fontFamilyComplexScript": "Arial Unicode MS" },
            { "text": "link", "link": { "kind": "url", "url": "https://example.com/" } }
        ]);
        s.run("drawing.text", &json!({ "ids": [id], "text": { "paragraphs": [{ "runs": runs }] } })).unwrap();
        let read = |s: &mut Session| obj(s, &id).text.unwrap().paragraphs[0].runs.clone();
        let runs = read(&mut s);
        assert_eq!(
            (runs[0].theme_font, runs[0].theme_font_east_asian, runs[0].font_family.as_deref()),
            (Some(kition_office_core::stored::ThemeFontWord::Minor), Some(kition_office_core::stored::ThemeFontWord::Major), None)
        );
        assert_eq!(
            (runs[1].font_family.as_deref(), runs[1].font_family_east_asian.as_deref(), runs[1].font_family_complex_script.as_deref()),
            (Some("Arial"), Some("SimSun"), Some("Arial Unicode MS"))
        );
        assert_eq!(runs[2].link, Some(kition_office_core::stored::Hyperlink::url("https://example.com/")));
        // The theme font is the theme's body font, kept beside it as the document stores it.
        let story = s.doc.parts.values().find_map(|p| p.blocks.iter().find_map(|b| b.as_para().filter(|p| p.text.starts_with("Body")).cloned()));
        let minor = s.doc.minor_font().to_owned();
        assert_eq!(story.and_then(|p| p.runs.first().and_then(|r| r.props.font.clone())), Some(minor));
        // Written back as read, it reads the same; saved and reopened, too.
        let described = serde_json::to_value(obj(&mut s, &id).text.unwrap()).unwrap();
        s.run("drawing.text", &json!({ "ids": [id], "text": described })).unwrap();
        assert_eq!(read(&mut s), runs);
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let again = obj(&mut back, &id).text.unwrap().paragraphs[0].runs.clone();
        assert_eq!(again, runs);
        for refused in [
            json!({ "text": "a", "themeFont": "minorEastAsian" }),
            json!({ "text": "a", "fontFamily": "Arial", "themeFont": "minor" }),
            json!({ "text": "a", "fontFamily": "+mn-lt" }),
            json!({ "text": "a", "link": { "kind": "url", "url": "https://example.com/", "tooltip": "Example" } }),
        ] {
            let params = json!({ "ids": [id], "text": { "paragraphs": [{ "runs": [refused] }] } });
            assert!(s.run("drawing.text", &params).is_err(), "{params}");
        }
        assert_eq!(read(&mut s), runs, "a refused text changes nothing");
    }

    #[test]
    fn a_connector_joins_two_shapes_follows_them_and_reopens() {
        let mut s = session();
        let ins = |s: &mut Session, x: f64, y: f64| -> String {
            let id = s
                .run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": { "x": x, "y": y, "width": 100, "height": 50 } }))
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            s.run("select.collapse", &json!({ "end": true })).unwrap();
            id
        };
        let (a, b) = (ins(&mut s, 100.0, 300.0), ins(&mut s, 400.0, 450.0));
        let c = s.run("drawing.connect", &json!({ "from": a, "to": b })).unwrap()["id"].as_str().unwrap().to_string();
        let o = obj(&mut s, &c);
        let conn = o.connection.clone().unwrap();
        assert_eq!((conn.start.as_ref().unwrap().id.as_str(), conn.end.as_ref().unwrap().id.as_str()), (a.as_str(), b.as_str()));
        let site = |s: &mut Session, id: &str, k: usize| kition_office_core::connect::sites(&obj(s, id))[k];
        let near = |p: kition_office_core::Point, q: kition_office_core::Point| (p - q).hypot() < 1.5;
        let (sa, sb) = (conn.start.as_ref().unwrap().site, conn.end.as_ref().unwrap().site);
        let (p0, p1) = kition_office_core::connect::line_ends(&o.frame);
        assert!(near(p0, site(&mut s, &a, sa)) && near(p1, site(&mut s, &b, sb)), "{p0:?} {p1:?} {:?}", o.frame);
        // b moves: the end follows in the same step; undo puts it back.
        s.run("drawing.transform", &json!({ "ids": [b], "dx": 60, "dy": 80 })).unwrap();
        let (q0, q1) = kition_office_core::connect::line_ends(&obj(&mut s, &c).frame);
        assert!(near(q0, p0) && near(q1, site(&mut s, &b, sb)), "{q0:?} {q1:?}");
        s.run("edit.undo", &json!({})).unwrap();
        let (r0, r1) = kition_office_core::connect::line_ends(&obj(&mut s, &c).frame);
        assert!(near(r0, p0) && near(r1, p1), "{r0:?} {r1:?}");
        // Saved and reopened, it is still glued to the same shapes.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let again = obj(&mut back, &c).connection.unwrap();
        assert_eq!((again.start.unwrap().id, again.end.unwrap().id), (a.clone(), b.clone()));
        assert!(s.run("drawing.connect", &json!({ "from": a, "to": a })).is_err());
    }

    #[test]
    fn a_shapes_first_text_is_centred_white_and_in_the_middle_as_in_word() {
        let mut s = session();
        let frame = |y: i32| json!({ "x": 100, "y": y, "width": 200, "height": 100 });
        let shape = s.run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": frame(100), "text": "Shape" })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        s.run("select.collapse", &json!({ "end": true })).unwrap();
        let boxed =
            s.run("drawing.insert", &json!({ "kind": "textBox", "frame": frame(300), "text": "Box" })).unwrap()["id"].as_str().unwrap().to_string();
        s.run("select.collapse", &json!({ "end": true })).unwrap();
        let red = s
            .run("drawing.insert", &json!({ "geometry": { "preset": "ellipse" }, "frame": frame(500), "text": { "paragraphs": [{ "align": "left", "runs": [{ "text": "Red", "color": { "rgb": "#C00000" } }] }] } }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let look = |s: &mut Session, id: &str| {
            let t = obj(s, id).text.unwrap();
            (t.vertical_align, t.paragraphs[0].align, t.paragraphs[0].runs[0].color.clone())
        };
        let white = Some(dm::Color::rgb(kition_kdm::color::Rgb(0xFF, 0xFF, 0xFF)));
        assert_eq!(look(&mut s, &shape), (dm::VerticalAlign::Center, Some(dm::Align::Center), white));
        // A text box's text is plain; what the text says itself wins.
        assert_eq!(look(&mut s, &boxed), (dm::VerticalAlign::Top, None, None));
        assert_eq!(look(&mut s, &red), (dm::VerticalAlign::Center, Some(dm::Align::Left), Some(dm::Color::rgb(kition_kdm::color::Rgb(0xC0, 0, 0)))));
        // Saved and reopened, the shape keeps its look.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        assert_eq!(look(&mut back, &shape).0, dm::VerticalAlign::Center);
    }

    #[test]
    fn a_shapes_text_frame_is_described_set_undone_and_saved() {
        let mut s = session();
        let frame = json!({ "x": 100, "y": 200, "width": 200, "height": 120 });
        let id = s.run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": frame, "text": "Bottom" })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let body = |s: &mut Session, id: &str| obj(s, id).text.map(|t| (t.vertical_align, t.insets, t.text())).unwrap();
        // A shape's first text sits in the middle.
        assert_eq!(body(&mut s, &id), (dm::VerticalAlign::Center, [7.2, 3.6, 7.2, 3.6], "Bottom".to_string()));
        // The frame changes and the words stay.
        s.run(
            "drawing.text",
            &json!({ "ids": [id], "text": { "paragraphs": [{ "runs": [{ "text": "Bottom" }] }], "verticalAlign": "bottom", "insets": { "left": 0, "top": 0, "right": 0, "bottom": 0 } } }),
        )
        .unwrap();
        assert_eq!(body(&mut s, &id), (dm::VerticalAlign::Bottom, [0.0; 4], "Bottom".to_string()));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(body(&mut s, &id).0, dm::VerticalAlign::Center);
        s.run("edit.redo", &json!({})).unwrap();
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        assert_eq!(body(&mut back, &id), (dm::VerticalAlign::Bottom, [0.0; 4], "Bottom".to_string()));
    }

    #[test]
    fn art_text_bends_its_text_saves_and_comes_off() {
        use kition_doc_layout::display::{Draw, page_display};
        let mut s = session();
        let frame = json!({ "x": 100, "y": 200, "width": 300, "height": 120 });
        let id = s.run("drawing.insert", &json!({ "kind": "textBox", "frame": frame, "text": "Art text", "warp": "textArchUp" })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let warp = |s: &mut Session, id: &str| obj(s, id).text.and_then(|t| t.warp).map(|w| w.preset);
        assert_eq!(warp(&mut s, &id).as_deref(), Some("textArchUp"));
        // Its text is drawn as bent outlines, not glyphs.
        let draws = |s: &Session| {
            let l = kition_doc_layout::layout(&s.doc, &mut kition_doc_layout::LayoutCache::new(), &Default::default());
            page_display(&s.doc, &l.pages[0], &Default::default())
        };
        let glyphs = |d: &[Draw]| d.iter().filter(|d| matches!(d, Draw::Glyphs { text, .. } if text.contains("Art"))).count();
        let d = draws(&s);
        assert!(glyphs(&d) == 0 && d.iter().any(|d| matches!(d, Draw::Path { segs, .. } if segs.len() > 50)));
        // A new warp keeps the words and their formatting.
        s.run(
            "drawing.text",
            &json!({ "ids": [id], "text": { "paragraphs": [{ "runs": [{ "text": "Art ", "bold": true }, { "text": "text" }] }] } }),
        )
        .unwrap();
        s.run("drawing.text", &json!({ "ids": [id], "warp": { "preset": "textWave1", "adjust": { "adj1": 15000 } } })).unwrap();
        let t = obj(&mut s, &id).text.unwrap();
        assert_eq!((t.text().as_str(), t.paragraphs[0].runs[0].bold, t.warp.as_ref().unwrap().adjust["adj1"]), ("Art text", Some(true), 15000.0));
        // The adjust value is drawn: a smaller wave bends the outlines less.
        let paths = |d: Vec<Draw>| {
            d.into_iter().filter_map(|d| if let Draw::Path { segs, .. } = d { Some(format!("{segs:?}")) } else { None }).collect::<Vec<_>>()
        };
        let deep = paths(draws(&s));
        s.run("drawing.text", &json!({ "ids": [id], "warp": { "preset": "textWave1", "adjust": { "adj1": 2000 } } })).unwrap();
        assert_ne!(paths(draws(&s)), deep);
        s.run("drawing.text", &json!({ "ids": [id], "warp": { "preset": "textWave1", "adjust": { "adj1": 15000 } } })).unwrap();
        // Saved and reopened, it keeps its warp and adjust values.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let again = obj(&mut back, &id).text.unwrap().warp.unwrap();
        assert_eq!((again.preset.as_str(), again.adjust["adj1"]), ("textWave1", 15000.0));
        // Removed, the text is flat glyphs again; undo bends it back.
        s.run("drawing.text", &json!({ "ids": [id], "warp": null })).unwrap();
        assert_eq!(warp(&mut s, &id), None);
        assert!(glyphs(&draws(&s)) > 0);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(warp(&mut s, &id).as_deref(), Some("textWave1"));
        assert!(s.run("drawing.text", &json!({ "ids": [id], "warp": "textSpiral" })).is_err());
    }

    #[test]
    fn connectors_follow_a_shape_moved_by_the_editors_own_move() {
        let mut s = session();
        let ins = |s: &mut Session, x: f64, y: f64| -> String {
            let id = s
                .run("drawing.insert", &json!({ "geometry": { "preset": "rect" }, "frame": { "x": x, "y": y, "width": 100, "height": 50 } }))
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            s.run("select.collapse", &json!({ "end": true })).unwrap();
            id
        };
        let (a, b) = (ins(&mut s, 100.0, 300.0), ins(&mut s, 400.0, 450.0));
        let c = s.run("drawing.connect", &json!({ "from": a, "to": b })).unwrap()["id"].as_str().unwrap().to_string();
        let before = obj(&mut s, &c).frame;
        // Layout › Arrange's Move (what a drag with the pointer runs) on b alone.
        let (pos, _) = find(&s, "test", kition_doc_doc::ids::parse_shape(&b).unwrap()).unwrap();
        let end = Pos { off: pos.off + kition_doc_doc::para::OBJ.len_utf8(), ..pos.clone() };
        s.sel = Selection { anchor: pos, focus: end };
        s.run("arrange.bounds", &json!({ "frame": { "x": 460, "y": 530, "width": 100, "height": 50 }, "page": 0 })).unwrap();
        let sb = obj(&mut s, &b);
        let conn = obj(&mut s, &c);
        let site = kition_office_core::connect::sites(&sb)[conn.connection.as_ref().unwrap().end.as_ref().unwrap().site];
        let (_, p1) = kition_office_core::connect::line_ends(&conn.frame);
        assert!((p1 - site).hypot() < 1.5, "{p1:?} {site:?}");
        // One step: undo puts the connector back with the shape.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(obj(&mut s, &c).frame, before);
    }

    #[test]
    fn a_plain_line_glued_at_both_ends_is_a_connector_that_saves() {
        let mut s = session();
        let ins = |s: &mut Session, preset: &str, x: f64, y: f64| -> String {
            let id = s
                .run("drawing.insert", &json!({ "geometry": { "preset": preset }, "frame": { "x": x, "y": y, "width": 100, "height": 50 } }))
                .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            s.run("select.collapse", &json!({ "end": true })).unwrap();
            id
        };
        let (a, b, line) = (ins(&mut s, "rect", 100.0, 300.0), ins(&mut s, "rect", 400.0, 450.0), ins(&mut s, "line", 250.0, 380.0));
        s.run("drawing.reconnect", &json!({ "ids": [line], "end": "start", "to": a, "site": 3 })).unwrap();
        s.run("drawing.reconnect", &json!({ "ids": [line], "end": "end", "to": b, "site": 1 })).unwrap();
        let o = obj(&mut s, &line);
        let conn = o.connection.clone().unwrap();
        assert_eq!((conn.start.unwrap().id, conn.end.unwrap().id), (a.clone(), b.clone()));
        let (p0, p1) = kition_office_core::connect::line_ends(&o.frame);
        assert!((p0 - kition_office_core::connect::sites(&obj(&mut s, &a))[3]).hypot() < 1.5, "{p0:?}");
        assert!((p1 - kition_office_core::connect::sites(&obj(&mut s, &b))[1]).hypot() < 1.5, "{p1:?}");
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let again = obj(&mut back, &line).connection.unwrap();
        assert_eq!((again.start.unwrap().id, again.end.unwrap().id), (a, b));
    }

    #[test]
    fn insert_art_text_makes_a_drawing_object_with_its_warp() {
        let mut s = session();
        let id = s.run("artText.insert", &json!({ "text": "Kition", "warp": "textWave1" })).unwrap()["id"].as_str().unwrap().to_string();
        let o = obj(&mut s, &id);
        let t = o.text.clone().unwrap();
        assert_eq!(
            (o.kind, t.text().as_str(), t.paragraphs[0].runs[0].font_size, t.paragraphs[0].runs[0].bold),
            (dm::ObjectKind::TextBox, "Kition", Some(36.0), Some(true))
        );
        assert_eq!((t.warp.unwrap().preset.as_str(), o.fill, o.stroke.map(|st| st.none)), ("textWave1", Some(dm::Fill::None), Some(true)));
        // One step: undo takes it away.
        s.run("edit.undo", &json!({})).unwrap();
        assert!(
            s.run("drawing.describe", &json!({ "ids": [id] })).is_err()
                || s.run("drawing.describe", &json!({ "ids": [id] })).unwrap()["objects"].as_array().unwrap().is_empty()
        );
        // Without a warp it is flat art text.
        let id = s.run("artText.insert", &json!({})).unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(obj(&mut s, &id).text.unwrap().warp, None);
    }

    fn obj(s: &mut Session, id: &str) -> DrawingObject {
        let d = s.run("drawing.describe", &json!({ "ids": [id] })).unwrap();
        serde_json::from_value(d["objects"][0].clone()).unwrap()
    }

    /// A picture is a drawing object: `drawing.insert {kind: "picture"}` makes it from an image
    /// file, `drawing.describe` gives it by its media, `drawing.transform` sizes, turns and
    /// stacks it, its alternative text is `picture.description`, and its look is refused to the
    /// shape commands.
    #[test]
    fn a_picture_is_inserted_described_moved_and_deleted_as_a_drawing_object() {
        let mut s = session();
        let dir = std::env::temp_dir().join(format!("kition-doc-picture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("logo.png");
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
        img.save(&path).unwrap();
        let path = path.to_string_lossy().into_owned();
        let made = s
            .run("drawing.insert", &json!({ "kind": "picture", "picture": { "path": path, "description": "Logo" }, "frame": { "width": 80 } }))
            .unwrap();
        let id = made["id"].as_str().unwrap().to_string();
        let o = obj(&mut s, &id);
        assert_eq!(o.kind, dm::ObjectKind::Picture);
        let picture = o.picture.clone().unwrap();
        assert!(picture.media.is_some() && picture.path.is_none(), "{picture:?}");
        assert_eq!(picture.description.as_deref(), Some("Logo"));
        assert_eq!((o.frame.width, o.frame.height), (80.0, 40.0));
        // Listed with every drawing object, and sized and turned by drawing.transform.
        let all = s.run("drawing.describe", &json!({})).unwrap();
        assert!(all["objects"].as_array().unwrap().iter().any(|o| o["id"] == id.as_str() && o["kind"] == "picture"), "{all}");
        s.run("drawing.transform", &json!({ "ids": [id], "frame": { "width": 120, "height": 60, "rotation": 90 } })).unwrap();
        let o = obj(&mut s, &id);
        assert_eq!((o.frame.width, o.frame.height, o.frame.rotation), (120.0, 60.0, 90.0));
        // Its look is the picture's: a fill is refused, and nothing changes.
        let refused = s.run("drawing.format", &json!({ "ids": [id], "fill": { "color": { "rgb": "#FF0000" } } })).unwrap_err().to_string();
        assert!(refused.contains("fill") && refused.contains("image commands"), "{refused}");
        // Saved and reopened, it is the same picture.
        let mut back = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
        let r = obj(&mut back, &id);
        assert_eq!(
            (r.kind, r.frame.width, r.frame.height, r.picture.unwrap().description),
            (dm::ObjectKind::Picture, 120.0, 60.0, Some("Logo".into()))
        );
        s.run("drawing.delete", &json!({ "ids": [id] })).unwrap();
        assert!(s.run("drawing.describe", &json!({ "ids": [id] })).is_err());
        // A picture without a file to make it from is refused.
        assert!(s.run("drawing.insert", &json!({ "kind": "picture" })).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn insert_edit_undo_save_and_reopen() {
        let mut s = session();
        let id = s
            .run("drawing.insert", &json!({ "geometry": { "preset": "ellipse" }, "frame": { "x": 200, "y": 300, "width": 150, "height": 80 }, "fill": { "color": { "rgb": "#5645D4" } }, "stroke": { "color": { "rgb": "#000000" }, "width": 2 } }))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let o = obj(&mut s, &id);
        assert_eq!(o.geometry, dm::Geometry::preset("ellipse"));
        assert_eq!((o.frame.x, o.frame.y, o.frame.width, o.frame.height), (200.0, 300.0, 150.0, 80.0));
        assert_eq!(o.placement.kind, dm::PlacementKind::Float);
        assert_eq!(o.fill, Some(dm::Fill::Solid(dm::Color::rgb(kition_kdm::color::Rgb(0x56, 0x45, 0xD4)))));

        let undo = s.history.len();
        s.run("drawing.transform", &json!({ "ids": [id], "dx": 20, "dy": 10, "rotateBy": 30 })).unwrap();
        assert_eq!(s.history.len(), undo + 1, "one undo step");
        s.run("drawing.format", &json!({ "ids": [id], "geometry": { "preset": "hexagon" }, "stroke": { "none": true } })).unwrap();
        s.run("drawing.text", &json!({ "ids": [id], "text": "Plan\nAhead" })).unwrap();
        let o = obj(&mut s, &id);
        assert!((o.frame.x - 220.0).abs() < 0.01 && (o.frame.y - 310.0).abs() < 0.01 && (o.frame.rotation - 30.0).abs() < 0.01, "{:?}", o.frame);
        assert_eq!(o.geometry, dm::Geometry::preset("hexagon"));
        assert!(o.stroke.unwrap().none);
        assert_eq!(o.text.unwrap().text(), "Plan\nAhead");
        s.run("edit.undo", &json!({})).unwrap();
        assert!(obj(&mut s, &id).text.is_none_or(|t| t.text().is_empty()));
        s.run("edit.redo", &json!({})).unwrap();

        // Save as DOCX, reopen, and edit again: the id, preset, place and text come back.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let o = obj(&mut back, &id);
        assert_eq!(o.geometry, dm::Geometry::preset("hexagon"));
        assert!((o.frame.x - 220.0).abs() < 0.5 && (o.frame.rotation - 30.0).abs() < 0.01, "{:?}", o.frame);
        assert_eq!(o.text.unwrap().text(), "Plan\nAhead");
        back.run("drawing.transform", &json!({ "ids": [id], "frame": { "x": 100, "y": 120, "width": 60, "height": 60 } })).unwrap();
        let o = obj(&mut back, &id);
        assert_eq!((o.frame.x, o.frame.y, o.frame.width), (100.0, 120.0, 60.0));
    }

    #[test]
    fn charts_insert_change_undo_save_and_reopen() {
        let mut s = session();
        let id = s.run("drawing.insert", &json!({ "kind": "chart", "chart": { "kind": "line", "title": "Trend" } })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let o = obj(&mut s, &id);
        assert_eq!((o.kind, o.placement.kind), (dm::ObjectKind::Chart, dm::PlacementKind::Inline));
        let c = o.chart.unwrap();
        assert_eq!((c.kind, c.title.as_deref(), c.series.len()), (kition_office_core::chart::ChartKind::Line, Some("Trend"), 2));
        let drawn = |s: &Session| {
            s.doc
                .shapes()
                .into_iter()
                .find_map(|(_, o)| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.items.len()) } else { None })
                .unwrap()
        };
        assert!(drawn(&s) > 0, "the new chart is drawn");

        let undo = s.history.len();
        s.run(
            "drawing.chart",
            &json!({ "ids": [id], "kind": "column", "categories": ["A", "B"], "series": [{ "name": "Sales", "values": [3, 4] }], "labels": { "value": true } }),
        )
        .unwrap();
        assert_eq!(s.history.len(), undo + 1, "one undo step");
        let c = obj(&mut s, &id).chart.unwrap();
        assert_eq!((c.categories.len(), c.series.len(), c.labels.value), (2, 1, true));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(obj(&mut s, &id).chart.unwrap().kind, kition_office_core::chart::ChartKind::Line);
        s.run("edit.redo", &json!({})).unwrap();
        // A chart's frame resizes; it does not turn, and it has no shape's look.
        s.run("drawing.transform", &json!({ "ids": [id], "frame": { "x": 0, "y": 0, "width": 300, "height": 200 } })).unwrap();
        assert_eq!(obj(&mut s, &id).frame.width, 300.0);
        let e = s.run("drawing.transform", &json!({ "ids": [id], "rotateBy": 90 })).unwrap_err();
        assert!(e.to_string().contains("unsupported"), "{e}");
        let e = s.run("drawing.format", &json!({ "ids": [id], "fill": { "color": { "rgb": "#FF0000" } } })).unwrap_err();
        assert!(e.to_string().contains("unsupported"), "{e}");
        let before = obj(&mut s, &id).chart.unwrap();

        // Save as DOCX, reopen, and edit again: the id and the chart come back.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let o = obj(&mut back, &id);
        assert_eq!(o.chart.as_ref(), Some(&before));
        assert_eq!(o.frame.width, 300.0);
        back.run("drawing.chart", &json!({ "ids": [id], "title": null, "legend": "top" })).unwrap();
        let c = obj(&mut back, &id).chart.unwrap();
        assert_eq!((c.title, c.legend), (None, Some(kition_office_core::chart::LegendPos::Top)));
        let again = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&back.doc).unwrap()).unwrap());
        let mut again = again;
        assert_eq!(obj(&mut again, &id).chart.unwrap().legend, Some(kition_office_core::chart::LegendPos::Top));
    }

    /// The parts of a saved package whose names contain `like`, with their text.
    fn parts_like(bytes: &[u8], like: &str) -> Vec<(String, Vec<u8>)> {
        use std::io::Read;
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
        let names: Vec<String> = z.file_names().filter(|n| n.contains(like)).map(str::to_string).collect();
        names
            .into_iter()
            .map(|n| {
                let mut b = Vec::new();
                z.by_name(&n).unwrap().read_to_end(&mut b).unwrap();
                (n, b)
            })
            .collect()
    }

    #[test]
    fn a_new_or_edited_chart_is_saved_with_a_workbook_of_its_data() {
        let mut s = session();
        let id = s.run("drawing.insert", &json!({ "kind": "chart", "chart": { "kind": "column", "categories": ["North", "South"], "series": [{ "name": "Sales", "values": [3, 4] }] } })).unwrap()["id"].as_str().unwrap().to_string();
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let chart = String::from_utf8(parts_like(&bytes, "word/charts/chart").into_iter().find(|(n, _)| n.ends_with(".xml")).unwrap().1).unwrap();
        assert!(chart.contains(r#"<c:externalData r:id="rIdKitionData">"#) && chart.contains("<c:f>Sheet1!$B$2:$B$3</c:f>"), "{chart}");
        let rels = String::from_utf8(parts_like(&bytes, "word/charts/_rels/").remove(0).1).unwrap();
        assert!(rels.contains("rIdKitionData") && rels.contains("relationships/package") && rels.contains("../embeddings/"), "{rels}");
        let books = parts_like(&bytes, "word/embeddings/");
        assert_eq!(books.len(), 1);
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(books[0].1.clone())).unwrap();
        let mut sheet = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut sheet).unwrap();
        assert!(sheet.contains("North") && sheet.contains("Sales") && sheet.contains("<v>4</v>"), "{sheet}");
        let types = String::from_utf8(parts_like(&bytes, "[Content_Types].xml").remove(0).1).unwrap();
        assert!(types.contains("spreadsheetml.sheet"), "the workbook part has its content type");

        // Reopened and edited again: the chart gets a new workbook of its new data, and the old one goes.
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        back.run("drawing.chart", &json!({ "ids": [id], "series": [{ "name": "Sales", "values": [30, 40] }] })).unwrap();
        let again = kition_doc_docx::write(&back.doc).unwrap();
        let books = parts_like(&again, "word/embeddings/");
        assert_eq!(books.len(), 1, "one workbook: {:?}", books.iter().map(|b| &b.0).collect::<Vec<_>>());
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(books[0].1.clone())).unwrap();
        let mut sheet = String::new();
        std::io::Read::read_to_string(&mut z.by_name("xl/worksheets/sheet1.xml").unwrap(), &mut sheet).unwrap();
        assert!(sheet.contains("<v>40</v>") && !sheet.contains("<v>4</v>"), "{sheet}");
        let rels = String::from_utf8(parts_like(&again, "word/charts/_rels/").remove(0).1).unwrap();
        assert_eq!(rels.matches("relationships/package").count(), 1, "{rels}");
        // A format-only change keeps the workbook it has.
        let mut third = Session::new(kition_doc_docx::read(&again).unwrap());
        third.run("drawing.chart", &json!({ "ids": [id], "title": "Kept data" })).unwrap();
        let kept = kition_doc_docx::write(&third.doc).unwrap();
        let chart = String::from_utf8(parts_like(&kept, "word/charts/chart").into_iter().find(|(n, _)| n.ends_with(".xml")).unwrap().1).unwrap();
        assert!(chart.contains("Kept data") && chart.contains("c:externalData"), "{chart}");
        assert_eq!(parts_like(&kept, "word/embeddings/").len(), 1);
    }

    #[test]
    fn chart_axes_labels_and_series_looks_change_draw_and_reopen() {
        let mut s = session();
        let id =
            s.run("drawing.insert", &json!({ "kind": "chart", "chart": { "kind": "lineMarkers" } })).unwrap()["id"].as_str().unwrap().to_string();
        let items = |s: &Session| {
            s.doc
                .shapes()
                .into_iter()
                .find_map(|(_, o)| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.items.clone()) } else { None })
                .unwrap()
        };
        let before = items(&s);
        // The value axis by the id `drawing.describe` gives it (0 is the type's own, 2).
        let value_axis = match obj(&mut s, &id).chart.unwrap().y_axis.id {
            0 => 2,
            id => id,
        };
        s.run(
            "drawing.chart",
            &json!({ "ids": [id], "axes": [{ "id": value_axis, "min": 0, "max": 8, "major": 4 }], "labels": { "value": true, "position": "top" }, "seriesFormat": [{ "index": 0, "marker": "square", "smooth": true }] }),
        )
        .unwrap();
        let c = obj(&mut s, &id).chart.unwrap();
        assert_eq!((c.y_axis.max, c.y_axis.major, c.labels.position.as_deref()), (Some(8.0), Some(4.0), Some("top")));
        assert_eq!((c.series[0].marker.as_deref(), c.series[0].smooth), (Some("square"), true));
        // Drawn again from the change: its labels and its fixed ticks show.
        let after = items(&s);
        assert_ne!(after, before);
        let texts: Vec<String> = after
            .iter()
            .filter_map(|i| if let kition_doc_doc::graphic::GraphicItem::Text { text, .. } = i { Some(text.clone()) } else { None })
            .collect();
        assert!(texts.iter().any(|t| t == "8") && texts.iter().any(|t| t == "4.3"), "{texts:?}");
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let r = obj(&mut back, &id).chart.unwrap();
        assert_eq!(
            (r.y_axis, r.labels.position, r.series[0].marker.clone(), r.series[0].smooth),
            (c.y_axis, c.labels.position, c.series[0].marker.clone(), true)
        );
    }

    #[test]
    fn a_series_becomes_a_line_on_the_secondary_axis_draws_and_reopens() {
        use kition_doc_doc::graphic::GraphicItem;
        let mut s = session();
        let chart = json!({ "kind": "column", "categories": ["A", "B", "C"], "series": [{ "name": "Sales", "values": [100, 300, 200] }, { "name": "Share", "values": [0.2, 0.5, 0.3] }] });
        let id = s.run("drawing.insert", &json!({ "kind": "chart", "chart": chart })).unwrap()["id"].as_str().unwrap().to_string();
        let items = |s: &Session| {
            s.doc
                .shapes()
                .into_iter()
                .find_map(|(_, o)| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.items.clone()) } else { None })
                .unwrap()
        };
        let texts = |items: &[GraphicItem]| {
            items.iter().filter_map(|i| if let GraphicItem::Text { text, .. } = i { Some(text.clone()) } else { None }).collect::<Vec<_>>()
        };
        let lines = |items: &[GraphicItem]| {
            items
                .iter()
                .filter(|i| matches!(i, GraphicItem::Path { fill: kition_doc_doc::drawing::Fill::None, stroke, .. } if stroke.fill.is_some()))
                .count()
        };
        let before = items(&s);
        s.run("drawing.chart", &json!({ "ids": [id], "seriesFormat": [{ "index": 1, "kind": "line", "secondary": true }] })).unwrap();
        let c = obj(&mut s, &id).chart.unwrap();
        assert_eq!(
            (c.series[1].kind.clone(), c.series[1].secondary, c.series[0].name.as_str()),
            (Some(kition_office_core::chart::ChartKind::Line), true, "Sales")
        );
        // Drawn: a line for the share, and its own axis's labels (fractions) on the right.
        let after = items(&s);
        assert!(lines(&after) > lines(&before));
        assert!(
            texts(&after).iter().any(|t| t == "0.5" || t == "0.6") && !texts(&before).iter().any(|t| t == "0.5" || t == "0.6"),
            "{:?}",
            texts(&after)
        );
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let r = obj(&mut back, &id).chart.unwrap();
        assert_eq!((r.series[1].kind.clone(), r.series[1].secondary), (Some(kition_office_core::chart::ChartKind::Line), true));
        s.run("edit.undo", &json!({})).unwrap();
        assert!(!obj(&mut s, &id).chart.unwrap().series[1].secondary);
    }

    #[test]
    fn trendlines_and_error_bars_draw_save_and_reopen() {
        use kition_doc_doc::graphic::GraphicItem;
        let mut s = session();
        let chart = json!({ "kind": "column", "categories": ["A", "B", "C", "D"], "series": [{ "name": "S", "values": [1, 3, 2, 5] }] });
        let id = s.run("drawing.insert", &json!({ "kind": "chart", "chart": chart })).unwrap()["id"].as_str().unwrap().to_string();
        let strokes = |s: &Session| {
            s.doc
                .shapes()
                .into_iter()
                .find_map(|(_, o)| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.items.clone()) } else { None })
                .unwrap()
                .iter()
                .filter(|i| matches!(i, GraphicItem::Path { fill: kition_doc_doc::drawing::Fill::None, stroke, .. } if stroke.fill.is_some()))
                .count()
        };
        let before = strokes(&s);
        let change = json!({ "ids": [id], "seriesFormat": [{ "index": 0, "trendline": { "kind": "linear" }, "errorBars": { "kind": "fixedValue", "value": 0.5 } }] });
        s.run("drawing.chart", &change).unwrap();
        let c = obj(&mut s, &id).chart.unwrap();
        assert_eq!((c.series[0].trendline.as_ref().unwrap().kind.as_str(), c.series[0].error_bars.as_ref().unwrap().value), ("linear", Some(0.5)));
        // The kinds read as the words taken, and a file's code is refused with the words.
        assert_eq!(c.series[0].error_bars.as_ref().unwrap().kind, "fixedValue");
        let old = json!({ "ids": [id], "seriesFormat": [{ "index": 0, "trendline": { "kind": "movingAvg" } }] });
        let e = s.run("drawing.chart", &old).unwrap_err().to_string();
        assert!(e.contains("movingAverage") && e.contains("`movingAvg`"), "{e}");
        // One trendline and four error bars are drawn.
        assert_eq!(strokes(&s), before + 5);
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let r = obj(&mut back, &id).chart.unwrap();
        assert_eq!((r.series[0].trendline.clone(), r.series[0].error_bars.clone()), (c.series[0].trendline.clone(), c.series[0].error_bars.clone()));
        s.run("drawing.chart", &json!({ "ids": [id], "seriesFormat": [{ "index": 0, "trendline": null, "errorBars": null }] })).unwrap();
        assert_eq!(strokes(&s), before);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(strokes(&s), before + 5);
    }

    /// 5% is 0.05 to a command and in the model, and 5 in the file.
    #[test]
    fn error_bars_of_5_percent_are_drawn_alike_before_and_after_a_save() {
        let mut s = session();
        let chart = json!({ "kind": "column", "categories": ["A", "B"], "series": [{ "name": "S", "values": [40, 40] }] });
        let id = s.run("drawing.insert", &json!({ "kind": "chart", "chart": chart })).unwrap()["id"].as_str().unwrap().to_string();
        let drawn = |s: &Session| {
            s.doc
                .shapes()
                .into_iter()
                .find_map(|(_, o)| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.items.clone()) } else { None })
                .unwrap()
        };
        let mut set = |kind: &str, value: f64| {
            s.run("drawing.chart", &json!({ "ids": [&id], "seriesFormat": [{ "index": 0, "errorBars": { "kind": kind, "value": value } }] }))
                .unwrap();
            let mut back = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
            let bars = obj(&mut back, &id).chart.unwrap().series[0].error_bars.clone().unwrap();
            assert_eq!((bars.kind.as_str(), bars.value), (kind, Some(value)));
            (drawn(&s), drawn(&back))
        };
        let (none, _) = set("percentage", 0.0);
        let (five, reopened) = set("percentage", 0.05);
        assert_ne!(five, none);
        assert_eq!(five, reopened);
        // Both values are 40, so 5% of each is 2.
        assert_eq!(five, set("fixedValue", 2.0).0);
    }

    #[test]
    fn an_edited_chart_from_a_file_keeps_what_the_description_leaves_out() {
        let mut s = session();
        let id = s.run("drawing.insert", &json!({ "kind": "chart" })).unwrap()["id"].as_str().unwrap().to_string();
        let mut back = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
        // The reopened chart is read from its part; mark the part with something Kition does not model.
        let part = back
            .doc
            .shapes()
            .into_iter()
            .find_map(|(_, o)| {
                if let InlineObject::Graphic { graphic, .. } = o { graphic.source.as_ref()?.refs.first().map(|r| r.target.clone()) } else { None }
            })
            .expect("the chart is read with its part");
        let marked = String::from_utf8_lossy(&back.doc.passthrough[&part]).replacen(
            "</c:plotArea>",
            "<c:extLst><c:ext uri=\"{K}\"><kept/></c:ext></c:extLst></c:plotArea>",
            1,
        );
        back.doc.passthrough.insert(part, std::sync::Arc::new(marked.into_bytes()));
        back.run("drawing.chart", &json!({ "ids": [id], "title": "Revenue" })).unwrap();
        let reread = kition_doc_docx::read(&kition_doc_docx::write(&back.doc).unwrap()).unwrap();
        let graphic = reread
            .shapes()
            .into_iter()
            .find_map(|(_, o)| if let InlineObject::Graphic { graphic, .. } = o { Some(graphic.clone()) } else { None })
            .unwrap();
        let xml = kition_doc_docx::chart_part(&reread, &graphic).unwrap();
        assert!(xml.contains("Revenue") && xml.contains("<kept/>"), "the edited part keeps what it was not told about");
    }

    #[test]
    fn an_inline_shape_and_a_text_box_and_errors() {
        let mut s = session();
        let tb = s.run("drawing.insert", &json!({ "kind": "textBox", "text": "Inside" })).unwrap()["id"].as_str().unwrap().to_string();
        let o = obj(&mut s, &tb);
        assert_eq!((o.kind, o.placement.kind), (dm::ObjectKind::TextBox, dm::PlacementKind::Inline));
        assert_eq!(o.text.unwrap().text(), "Inside");
        // A theme colour is kept as the theme colour (a shape's fill is the shared colour).
        s.run("drawing.format", &json!({ "ids": [tb], "fill": { "color": { "theme": "accent1" } } })).unwrap();
        assert!(matches!(obj(&mut s, &tb).fill, Some(dm::Fill::Solid(c)) if c.base == dm::ColorBase::Theme(kition_doc_doc::SchemeSlot::Accent1)));
        let before = s.doc.clone();
        let e = s.run("drawing.transform", &json!({ "ids": [tb, "shape:999"], "dx": 1 })).unwrap_err();
        assert!(e.to_string().contains("not-found"), "{e}");
        assert_eq!(s.doc.plain_text(StoryRef::Body), before.plain_text(StoryRef::Body));
        // Sizing an inline shape keeps it in line.
        s.run("drawing.transform", &json!({ "ids": [tb], "frame": { "x": o.frame.x, "y": o.frame.y, "width": 200, "height": 90 } })).unwrap();
        let o = obj(&mut s, &tb);
        assert_eq!((o.frame.width, o.placement.kind), (200.0, dm::PlacementKind::Inline));
        s.run("drawing.delete", &json!({ "ids": [tb] })).unwrap();
        assert!(s.run("drawing.describe", &json!({})).unwrap()["objects"].as_array().unwrap().is_empty());
    }

    #[test]
    fn copies_get_new_ids() {
        let mut s = session();
        let a = s.run("drawing.insert", &json!({})).unwrap()["id"].as_str().unwrap().to_string();
        let (pos, o) = find(&s, "t", kition_doc_doc::ids::parse_shape(&a).unwrap()).unwrap();
        // A copy of the shape (as paste makes) gets an id of its own.
        s.doc.insert_object(&pos, o, &CharProps::default()).unwrap();
        s.doc.assign_object_ids();
        let ids: Vec<u32> = s.doc.shapes().iter().map(|(_, o)| uid_of(o)).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn a_floating_shape_moves_with_its_paragraph_when_text_reflows() {
        let mut s = session();
        let id = s.run("drawing.insert", &json!({ "frame": { "x": 200, "y": 150, "width": 80, "height": 40 } })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let before = obj(&mut s, &id).frame;
        // Paragraphs typed above its anchor paragraph push it down the page with its text.
        s.run("select.collapse", &json!({})).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        for _ in 0..6 {
            s.run("text.insert", &json!({ "text": "A new paragraph above the shape's paragraph." })).unwrap();
            s.run("text.newParagraph", &json!({})).unwrap();
        }
        let after = obj(&mut s, &id).frame;
        assert!(after.y > before.y + 30.0, "the shape follows its paragraph: {before:?} → {after:?}");
        assert_eq!(after.x, before.x);
    }

    /// A chart given a place goes there, as a shape does; it was refused as not laid out.
    #[test]
    fn insert_chart_at_a_place() {
        let mut s = session();
        let frame = json!({ "x": 60, "y": 200, "width": 300, "height": 150 });
        let id = s.run("drawing.insert", &json!({ "kind": "chart", "chart": { "kind": "column" }, "frame": frame })).unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let placed = obj(&mut s, &id).frame;
        assert!((placed.x - 60.0).abs() < 0.5 && (placed.y - 200.0).abs() < 0.5, "{placed:?}");
        assert_eq!((placed.width, placed.height), (300.0, 150.0));
    }
}
