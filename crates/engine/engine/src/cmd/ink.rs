//! `drawing.ink` and `drawing.erase`: the Kit Harness Protocol's `KitDrawing 1.2` ink over Word's
//! ink strokes (a floating freeform per stroke, `draw.rs`), through the ink contract Kition's kits
//! share (`kition_office_core::ink`). Points are in points on a page (`placement.page`, else the
//! caret's); each command is one undo step.

use kition_doc_doc::Pos;
use kition_doc_doc::para::OBJ;
use kition_office_core::ink::{self, InkStroke, InkTool};
use kition_office_core::model as dm;
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session};

/// How far around the eraser's path it takes ink, points.
pub const ERASER_RADIUS: f64 = 4.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("drawing.ink", "Draw Ink Strokes", "", add).params(
            r#"{"strokes": [{"tool"?: "pen"|"pencil"|"highlighter", "color"?, "width"?: pt, "points": [[x, y, pressure?], …]}], "placement"?: {"page": "page:<n>"}} (page points; members left out take the current pen)"#,
        ),
        CommandSpec::new("drawing.erase", "Erase Ink", "", erase)
            .params(r#"{"path"?: [[x, y], …], "x"?: pt, "y"?: pt, "radius"?: pt, "placement"?: {"page": "page:<n>"}} (deletes the strokes the path, or the circle about a point, touches)"#),
    ]
}

fn fail(cmd: &str, e: kition_office_core::ops::DrawingError) -> CmdError {
    let property = e.property.as_deref().map(|p| format!(" ({p})")).unwrap_or_default();
    let text = format!("{cmd}: {}{property}: {}", e.code, e.message);
    if e.code == "invalid" { CmdError::Params(text) } else { CmdError::Failed(text) }
}

/// Whether the command runs for anyone but a person (an agent, a script).
fn not_a_person(s: &Session) -> bool {
    s.origin.as_ref().is_some_and(|origin| origin.kind != kdm_model::kition_kit::kdm::OriginKind::Person)
}

/// The page a command names (`placement.page` or `page`), else the caret's. Anyone but a person
/// names it: the caret's page is the editor's, not the document's, and no premise
/// can hold it.
fn page_of(s: &mut Session, v: &Value, cmd: &str) -> Result<usize, CmdError> {
    // `placement.page` is the page's id (`page:<n>`, from 1); the editor's `ink.stroke` and
    // `ink.erase` name the page they draw on by its index (`page`, from 0).
    let count = s.layout().pages.len();
    let index = |page: &Value| page.as_u64().and_then(|page| usize::try_from(page).ok()).filter(|index| *index < count);
    let by_index = v.get("page").filter(|page| !page.is_null());
    let by_index = by_index.map(|page| index(page).ok_or_else(|| CmdError::Params(format!("{cmd}: no page {page}")))).transpose()?;
    let named = match (super::drawing::named_page(s, cmd, v)?, by_index) {
        (Some(named), Some(index)) if named != index => {
            let [named, index] = [named + 1, index + 1].map(kition_doc_doc::ids::page);
            return Err(CmdError::Params(format!(
                "{cmd}: `placement.page` is {named}, and `page` is {index}, counted from 0: give `placement.page` alone"
            )));
        }
        (named, by_index) => named.or(by_index),
    };
    if named.is_none() && not_a_person(s) {
        return Err(CmdError::Params(format!("{cmd}: give `placement.page` (the page the points are on, its id \"page:<n>\" counted from 1)")));
    }
    Ok(match named {
        Some(p) => p,
        None => {
            let layout = s.layout();
            layout.caret_on(&s.sel.focus, s.page_hint).map_or(s.page_hint, |c| c.page)
        }
    })
}

/// The ids of every ink stroke in the document.
fn ink_ids(s: &Session) -> Vec<u32> {
    s.doc.shapes().into_iter().filter(|(_, o)| o.ink().is_some()).filter_map(|(_, o)| o.object_uid()).collect()
}

/// The pen a stroke without its own members takes: the Draw tab's current one.
fn current_pen(s: &Session) -> InkStroke {
    let tool = s.view.draw.mode.pen().unwrap_or(InkTool::Pen);
    let set = s.view.draw.settings(tool);
    InkStroke {
        tool,
        color: Some(dm::Color::rgb(kition_kdm::color::Rgb(set.color.0, set.color.1, set.color.2))),
        width: f64::from(set.width),
        points: Vec::new(),
    }
}

fn add(s: &mut Session, v: &Value) -> CmdResult {
    // The Draw tab's current pen is the editor's: anyone but a person gives every stroke's own.
    if not_a_person(s)
        && v.get("strokes")
            .and_then(Value::as_array)
            .is_some_and(|strokes| strokes.iter().any(|st| ["tool", "color", "width"].iter().any(|m| st.get(*m).is_none())))
    {
        return Err(CmdError::Params("drawing.ink: give every stroke its `tool`, `color` and `width` (the current pen is the editor's)".into()));
    }
    let strokes = ink::parse_strokes(v, &current_pen(s)).map_err(|e| fail("drawing.ink", e))?;
    let page = page_of(s, v, "drawing.ink")?;
    let mut calls = Vec::with_capacity(strokes.len());
    for st in &strokes {
        let color = match &st.color {
            Some(c) => super::drawing::rgb_of(c, "color").map_err(|e| fail("drawing.ink", e))?,
            None => kition_doc_doc::drawing::ink_default_color(st.tool),
        };
        let points: Vec<Value> = st.points.iter().map(|p| json!(p)).collect();
        calls.push(json!({ "page": page, "tool": kition_doc_doc::drawing::ink_tool_name(st.tool), "color": { "rgb": format!("#{:02X}{:02X}{:02X}", color.0, color.1, color.2) }, "width": st.width, "points": points }));
    }
    let before = ink_ids(s);
    for call in calls {
        s.run("ink.stroke", &call)?;
    }
    s.doc.assign_object_ids();
    let ids: Vec<String> = ink_ids(s).into_iter().filter(|id| !before.contains(id)).map(kition_doc_doc::ids::shape).collect();
    Ok(json!({ "ids": ids }))
}

/// Word's ink strokes on `page`, described: (their id, the stroke in page points).
pub fn strokes_on(s: &mut Session, page: usize) -> Vec<(u32, InkStroke)> {
    let layout = s.layout();
    super::draw::ink_on(s, &layout, page)
        .into_iter()
        .filter_map(|(pos, _, stroke)| {
            let o = s.doc.para_at(&pos)?.object_at(pos.off)?;
            Some((o.object_uid()?, stroke))
        })
        .collect()
}

/// The ink strokes `drawing.erase` with `v` takes, by id, without taking them (what an eraser
/// path names now: the premise guard's place).
pub fn erase_hits(s: &mut Session, v: &Value) -> Result<Vec<u32>, CmdError> {
    let gesture = ink::parse_eraser(v, ERASER_RADIUS).map_err(|e| fail("drawing.erase", e))?;
    let page = page_of(s, v, "drawing.erase")?;
    if s.view.hide_ink {
        return Ok(Vec::new());
    }
    let on_page = strokes_on(s, page);
    let strokes: Vec<InkStroke> = on_page.iter().map(|(_, st)| st.clone()).collect();
    Ok(gesture.hits(&strokes).into_iter().filter_map(|i| on_page.get(i).map(|(id, _)| *id)).collect())
}

fn erase(s: &mut Session, v: &Value) -> CmdResult {
    let hit = erase_hits(s, v)?;
    for uid in &hit {
        let Some(pos) = s.doc.find_shape(*uid) else { continue };
        let end = Pos { off: pos.off + OBJ.len_utf8(), ..pos.clone() };
        s.doc.delete_range(&pos, &end)?;
        let len = OBJ.len_utf8();
        for at in [&mut s.sel.anchor, &mut s.sel.focus] {
            if at.story == pos.story && at.path == pos.path && at.off > pos.off {
                at.off = at.off.saturating_sub(len).max(pos.off);
            }
        }
    }
    Ok(json!({ "erased": hit.len(), "ids": hit.into_iter().map(kition_doc_doc::ids::shape).collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_office_core::model::DrawingObject;

    fn session() -> Session {
        let mut s = Session::new(kition_doc_doc::Document::new());
        s.run("file.setText", &json!({ "text": "First paragraph of text.\nSecond paragraph of text." })).unwrap();
        s
    }

    fn inks(s: &mut Session) -> Vec<DrawingObject> {
        let d = s.run("drawing.describe", &json!({})).unwrap();
        serde_json::from_value::<Vec<DrawingObject>>(d["objects"].clone()).unwrap().into_iter().filter(|o| o.kind == dm::ObjectKind::Ink).collect()
    }

    #[test]
    fn strokes_draw_describe_undo_erase_and_reopen() {
        let mut s = session();
        let undo = s.history.len();
        let r = s
            .run(
                "drawing.ink",
                &json!({ "placement": { "page": "page:1" }, "strokes": [
                    { "points": [[100, 100], [200, 100]], "color": { "rgb": "#C00000" }, "width": 2 },
                    { "tool": "highlighter", "points": [[100, 160], [200, 160]] },
                ] }),
            )
            .unwrap();
        assert_eq!(s.history.len(), undo + 1, "one undo step for both strokes");
        let ids: Vec<String> = serde_json::from_value(r["ids"].clone()).unwrap();
        assert_eq!(ids.len(), 2);
        let objects = inks(&mut s);
        assert_eq!(objects.len(), 2);
        let pen = objects.iter().find(|o| o.ink.as_ref().unwrap()[0].tool == InkTool::Pen).unwrap();
        let st = &pen.ink.as_ref().unwrap()[0];
        assert_eq!(st.width, 2.0);
        assert!(
            (st.points[0][0] - 100.0).abs() < 0.5 && (st.points[1][0] - 200.0).abs() < 0.5 && (st.points[0][1] - 100.0).abs() < 0.5,
            "{:?}",
            st.points
        );
        assert_eq!(st.color, Some(dm::Color::rgb(kition_kdm::color::Rgb(0xC0, 0, 0))));
        assert_eq!(objects.iter().filter(|o| o.ink.as_ref().unwrap()[0].tool == InkTool::Highlighter).count(), 1);
        // Ink keeps its pen's look.
        let e = s.run("drawing.format", &json!({ "ids": [pen.id], "fill": { "color": { "rgb": "#00FF00" } } })).unwrap_err();
        assert!(e.to_string().contains("unsupported"), "{e}");

        // The eraser takes the stroke its path crosses, and only it, in one step.
        let undo = s.history.len();
        let r = s.run("drawing.erase", &json!({ "placement": { "page": "page:1" }, "path": [[150, 80], [150, 120]] })).unwrap();
        assert_eq!(r["erased"], 1);
        assert_eq!(r["ids"], json!([pen.id]), "the id drawing.describe answered");
        assert_eq!(s.history.len(), undo + 1);
        let left = inks(&mut s);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].ink.as_ref().unwrap()[0].tool, InkTool::Highlighter);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(inks(&mut s).len(), 2, "undo brings the erased stroke back");

        // Save as DOCX and reopen: the strokes, their pens and their ids come back.
        let bytes = kition_doc_docx::write(&s.doc).unwrap();
        let mut back = Session::new(kition_doc_docx::read(&bytes).unwrap());
        let reopened = inks(&mut back);
        assert_eq!(reopened.len(), 2);
        let mut got: Vec<String> = reopened.iter().map(|o| o.id.clone()).collect();
        got.sort();
        let mut want = ids.clone();
        want.sort();
        assert_eq!(got, want);
        assert!(reopened.iter().any(|o| o.ink.as_ref().unwrap()[0].tool == InkTool::Highlighter));
    }

    #[test]
    fn bad_strokes_and_empty_erasers_change_nothing() {
        let mut s = session();
        assert!(s.run("drawing.ink", &json!({ "strokes": [{ "points": [] }] })).is_err());
        assert!(s.run("drawing.ink", &json!({ "strokes": [{ "tool": "brush", "points": [[1, 1]] }] })).is_err());
        assert!(inks(&mut s).is_empty());
        let r = s.run("drawing.erase", &json!({ "x": 10, "y": 10 })).unwrap();
        assert_eq!(r["erased"], 0);
    }
}
