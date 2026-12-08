//! View tab and status bar: views, zoom, show/hide, panes.

use kition_doc_layout::ViewMode;
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

fn toggle(s: &mut Session, v: &Value, f: fn(&mut crate::ViewState) -> &mut bool) -> CmdResult {
    let cur = *f(&mut s.view);
    *f(&mut s.view) = p::bool(v, "value").unwrap_or(!cur);
    Ok(json!({"value": *f(&mut s.view)}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("view.marks", "Show/Hide ¶", "Home › Paragraph", |s, v| {
            let r = toggle(s, v, |x| &mut x.marks);
            s.relayout();
            r
        })
        .key("Mod+Shift+8 / Mod+8")
        .pure(),
        CommandSpec::new("view.printLayout", "Print Layout", "View › Views", |s, _| mode(s, ViewMode::Print, false)).pure(),
        CommandSpec::new("view.webLayout", "Web Layout", "View › Views", |s, _| mode(s, ViewMode::Web, false)).pure(),
        CommandSpec::new("view.draft", "Draft", "View › Views", |s, _| mode(s, ViewMode::Draft, false)).pure(),
        CommandSpec::new("view.outline", "Outline", "View › Views", |s, _| {
            mode(s, ViewMode::Draft, false)?;
            s.view.nav_pane = true;
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("view.readMode", "Read Mode", "View › Views", |s, _| mode(s, ViewMode::Print, true)).pure(),
        CommandSpec::new("view.focus", "Focus", "View › Immersive", |s, v| toggle(s, v, |x| &mut x.focus_mode)).pure(),
        CommandSpec::new("view.ruler", "Ruler", "View › Show", |s, v| toggle(s, v, |x| &mut x.ruler)).pure(),
        // The drawing grid over the page (screen only; never printed or exported).
        CommandSpec::new("view.gridlines", "Gridlines", "View › Show", |s, v| toggle(s, v, |x| &mut x.gridlines))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        // Outlines of table cells (screen only; never printed or exported).
        CommandSpec::new("table.viewGridlines", "View Gridlines", "Table Layout › Table", |s, v| toggle(s, v, |x| &mut x.table_gridlines))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.navigationPane", "Navigation Pane", "View › Show", |s, v| toggle(s, v, |x| &mut x.nav_pane)).pure(),
        CommandSpec::new("view.zoom", "Zoom", "View › Zoom", zoom)
            .params(r#"{"zoom"?: ratio (0.1 to 5; 1 is actual size), "fit"?: "pageWidth" | "onePage" | "multiplePages"} → {zoom, fit}"#)
            .pure(),
        CommandSpec::new("view.zoomToActual", "100%", "View › Zoom", |s, _| zoom(s, &json!({"zoom": 1}))).pure(),
        CommandSpec::new("view.zoomIn", "Zoom In", "View › Zoom", |s, _| {
            let z = ((s.view.zoom * 10.0).round() / 10.0 + 0.1).min(5.0);
            zoom(s, &json!({"zoom": z}))
        })
        .pure(),
        CommandSpec::new("view.zoomOut", "Zoom Out", "View › Zoom", |s, _| {
            let z = ((s.view.zoom * 10.0).round() / 10.0 - 0.1).max(0.1);
            zoom(s, &json!({"zoom": z}))
        })
        .pure(),
        CommandSpec::new("view.zoomToFit", "One Page", "View › Zoom", |s, _| zoom(s, &json!({"fit": "onePage"}))).pure(),
        CommandSpec::new("view.multiplePages", "Multiple Pages", "View › Zoom", |s, _| zoom(s, &json!({"fit": "multiplePages"}))).pure(),
        CommandSpec::new("view.pageWidth", "Page Width", "View › Zoom", |s, _| zoom(s, &json!({"fit": "pageWidth"}))).pure(),
        CommandSpec::new("view.darkMode", "Switch Modes", "View › Dark Mode", |s, v| toggle(s, v, |x| &mut x.dark_mode)).pure(),
        CommandSpec::new("view.stylesPane", "Styles Pane", "Home › Styles", |s, v| toggle(s, v, |x| &mut x.styles_pane)).pure(),
        CommandSpec::new("view.newWindow", "New Window", "View › Window", |s, _| {
            s.ui_requests.push(json!({"open": "newWindow"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("view.split", "Split", "View › Window", |s, _| {
            s.ui_requests.push(json!({"toggle": "split"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("view.state", "View State", "View", |s, _| serde_json::to_value(&s.view).map_err(|e| CmdError::Failed(e.to_string())))
            .pure(),
    ]
}

fn mode(s: &mut Session, m: ViewMode, read: bool) -> CmdResult {
    s.view.mode = m;
    s.view.read_mode = read;
    s.relayout();
    Ok(json!({"mode": m, "readMode": read}))
}

/// `view.zoom`: a percentage, or a fit (`pageWidth`, `onePage`, `multiplePages`); neither asks the
/// editor for its zoom choices.
fn zoom(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("percent").is_some() {
        return Err(CmdError::Params("view.zoom: the zoom is `zoom`, a ratio from 0.1 to 5 (1 is 100%, 1.5 is 150%), not `percent`".into()));
    }
    if let Some(f) = p::str(v, "fit") {
        if !["pageWidth", "onePage", "multiplePages", "textWidth"].contains(&f) {
            return Err(CmdError::Params(format!("view.zoom: `fit` is pageWidth, onePage or multiplePages; got `{f}`")));
        }
        s.view.fit = f.to_owned();
        s.view.multi_page = f == "multiplePages";
    } else if let Some(x) = v.get("zoom").filter(|x| !x.is_null()) {
        let ratio = x.as_f64().ok_or_else(|| CmdError::Params(format!("view.zoom: `zoom` is a ratio from 0.1 to 5 (1 is 100%); got {x}")))?;
        // A ten-thousandth of slack, so a ratio read back from the f32 zoom is taken again.
        if !(0.1 - 1e-4..=5.0 + 1e-4).contains(&ratio) {
            return Err(CmdError::Params(format!("view.zoom: `zoom` is a ratio from 0.1 to 5 (1 is 100%); got {ratio}")));
        }
        s.view.zoom = (ratio as f32).clamp(0.1, 5.0);
        s.view.fit.clear();
        s.view.multi_page = false;
    } else {
        s.ui_requests.push(json!({"open": "zoom"}));
    }
    Ok(json!({"zoom": s.view.zoom, "fit": s.view.fit}))
}
