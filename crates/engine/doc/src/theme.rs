//! Theme font references kept next to the fonts they stand for ([`ThemeFonts`]) and their
//! re-resolution when the document's theme changes. (A theme colour needs none: it is stored as
//! the shared colour, `{"theme":"accent1",…}`, and resolved where it is drawn.)
//!
//! The model keeps the resolved font (layout reads it) and, beside it, the theme reference it
//! came from with the font it stood for. A reference holds while its font is unchanged, so
//! editing a font needs no bookkeeping: the stale reference is neither stored, written nor
//! re-resolved. [`Document::retheme`] walks every place a reference can sit by its stored name
//! (`themeFont` beside `fontFamily`), which keeps it in step with the model without a typed
//! visitor per structure.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::props::ThemeFont;
use crate::{Block, Blocks, Document};

/// The stored run property naming the Latin theme font (stored only where it holds).
const THEME_FONT: &str = "themeFont";

struct Theme<'a> {
    major: &'a str,
    minor: &'a str,
}

impl Document {
    /// Re-resolve every theme font reference that still holds against the current theme fonts:
    /// call after changing them. Returns whether anything changed. (Theme colours resolve where
    /// they are drawn, so a change of the theme's colours needs no call.)
    pub fn retheme(&mut self) -> bool {
        let (major, minor) = (self.major_font().to_owned(), self.minor_font().to_owned());
        let theme = Theme { major: &major, minor: &minor };
        let mut changed = false;
        if let Ok(mut v) = serde_json::to_value(&self.styles)
            && walk(&mut v, &theme, 0)
            && let Ok(styles) = serde_json::from_value(v)
        {
            self.styles = styles;
            changed = true;
        }
        if let Ok(mut v) = serde_json::to_value(&self.last_section)
            && walk(&mut v, &theme, 0)
            && let Ok(section) = serde_json::from_value(v)
        {
            self.last_section = section;
            changed = true;
        }
        changed |= retheme_blocks(&mut self.body, &theme);
        for part in self.parts.values_mut() {
            changed |= retheme_blocks(&mut part.blocks, &theme);
        }
        changed
    }
}

/// Re-resolve the blocks of one story; only blocks holding a reference that moved are replaced.
fn retheme_blocks(blocks: &mut Blocks, theme: &Theme) -> bool {
    let mut changed = false;
    for b in blocks.iter_mut() {
        let Ok(mut v) = serde_json::to_value(&**b) else { continue };
        if walk(&mut v, theme, 0)
            && let Ok(block) = serde_json::from_value::<Block>(v)
        {
            *b = Arc::new(block);
            changed = true;
        }
    }
    changed
}

/// The stored name of a run's or style's Latin font (`CharProps::font`).
const FONT_FAMILY: &str = "fontFamily";

/// Nesting deeper than any document the reader accepts.
const MAX_DEPTH: usize = 256;

fn walk(v: &mut Value, theme: &Theme, depth: usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    match v {
        Value::Array(items) => items.iter_mut().fold(false, |acc, item| walk(item, theme, depth + 1) | acc),
        Value::Object(map) => {
            let mut changed = retheme_fonts(map, theme);
            for child in map.values_mut() {
                changed |= walk(child, theme, depth + 1);
            }
            changed
        }
        _ => false,
    }
}

/// Re-resolve a run's Latin font from its theme font reference (stored, so one that holds).
fn retheme_fonts(map: &mut Map<String, Value>, theme: &Theme) -> bool {
    let Some(Ok(slot)) = map.get(THEME_FONT).map(|v| serde_json::from_value::<ThemeFont>(v.clone())) else { return false };
    // The run's or style's Latin font, under its stored name.
    let font = map.get(FONT_FAMILY).and_then(Value::as_str).map(str::to_string);
    let new = slot.latin(theme.major, theme.minor);
    if new == font {
        return false;
    }
    match new {
        Some(f) => map.insert(FONT_FAMILY.into(), Value::String(f)),
        None => map.remove(FONT_FAMILY),
    };
    true
}
