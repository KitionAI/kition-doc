//! Document properties: the shared `stored::DocProps` (KitCommon CM-P1) the editor and agents
//! read, and the typed custom properties a `.docx` had (`docProps/custom.xml`) kept only to write
//! it back unchanged.
//!
//! `properties.custom` holds each custom property's value as text, a number, a boolean or a date.
//! OOXML types them more finely (`i4` or `r8`, `lpwstr` or `bstr`, vectors and blobs kept as their
//! XML): the list as the file had it is `custom_props_kept` (stored as `customPropsKept`), kept only
//! while it differs from what `properties.custom` writes and still agrees with it. Changing a
//! custom property replaces its kept entry.

use std::collections::BTreeMap;

use kition_office_core::stored::PropValue;

use crate::{CustomProp, Document};

/// What a person or agent reads of a custom property the file types `p.kind`; `None` for what has
/// no such value (vectors, blobs kept as XML).
pub fn custom_value(p: &CustomProp) -> Option<PropValue> {
    let text = p.value.trim();
    Some(match p.kind.as_str() {
        "lpwstr" | "lpstr" | "bstr" => PropValue::Text(p.value.clone()),
        "i1" | "i2" | "i4" | "i8" | "int" | "ui1" | "ui2" | "ui4" | "ui8" | "uint" | "r4" | "r8" | "decimal" => {
            PropValue::Number(text.parse::<f64>().ok().filter(|x| x.is_finite())?)
        }
        "bool" => PropValue::Bool(matches!(text, "true" | "1")),
        "date" | "filetime" => PropValue::Date(text.to_owned()),
        _ => return None,
    })
}

/// The custom property a `.docx` writes for `value`: text as `lpwstr`, a whole number as `i4`,
/// another number as `r8`, a boolean as `bool`, a date as `filetime`.
pub fn custom_written(name: &str, value: &PropValue) -> CustomProp {
    let (kind, value) = match value {
        PropValue::Text(t) => ("lpwstr", t.clone()),
        PropValue::Number(n) if n.fract() == 0.0 && n.abs() <= f64::from(i32::MAX) => ("i4", format!("{n:.0}")),
        PropValue::Number(n) => ("r8", n.to_string()),
        PropValue::Bool(b) => ("bool", b.to_string()),
        PropValue::Date(d) => ("filetime", d.clone()),
    };
    CustomProp { name: name.to_owned(), kind: kind.to_owned(), value }
}

fn readable(props: &[CustomProp]) -> BTreeMap<String, PropValue> {
    props.iter().filter_map(|p| Some((p.name.clone(), custom_value(p)?))).collect()
}

impl Document {
    /// The custom properties as a `.docx` writes them: the file's own list while it still says
    /// what `properties.custom` says, else written from `properties.custom`.
    pub fn custom_props(&self) -> Vec<CustomProp> {
        if !self.custom_props_kept.is_empty() && readable(&self.custom_props_kept) == self.properties.custom {
            return self.custom_props_kept.clone();
        }
        self.properties.custom.iter().map(|(name, value)| custom_written(name, value)).collect()
    }

    /// Sets the custom properties from a file's list: their values in `properties.custom`, the
    /// list itself kept when `properties.custom` would not write it back the same.
    pub fn set_custom_props(&mut self, list: Vec<CustomProp>) {
        self.properties.custom = readable(&list);
        let written: Vec<CustomProp> = self.properties.custom.iter().map(|(name, value)| custom_written(name, value)).collect();
        self.custom_props_kept = if written == list { Vec::new() } else { list };
    }

    /// A custom property's value as text (a number, boolean or date as written), by name,
    /// ignoring case.
    pub fn custom_prop(&self, name: &str) -> Option<&str> {
        self.properties.custom.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).and_then(|(_, v)| match v {
            PropValue::Text(t) | PropValue::Date(t) => Some(t.as_str()),
            PropValue::Number(_) | PropValue::Bool(_) => None,
        })
    }

    /// Set (or add) a text custom property, replacing one of the same name in any case.
    pub fn set_custom_prop(&mut self, name: &str, value: &str) {
        let existing = self.properties.custom.keys().find(|k| k.eq_ignore_ascii_case(name)).cloned();
        let name = existing.unwrap_or_else(|| name.to_owned());
        let value = PropValue::Text(value.to_owned());
        if !self.custom_props_kept.is_empty() {
            let written = custom_written(&name, &value);
            match self.custom_props_kept.iter_mut().find(|p| p.name.eq_ignore_ascii_case(&name)) {
                Some(p) => *p = written,
                None => self.custom_props_kept.push(written),
            }
        }
        self.properties.custom.insert(name, value);
    }

    /// Remove a custom property. Returns whether it existed.
    pub fn remove_custom_prop(&mut self, name: &str) -> bool {
        self.custom_props_kept.retain(|p| !p.name.eq_ignore_ascii_case(name));
        let n = self.properties.custom.len();
        self.properties.custom.retain(|k, _| !k.eq_ignore_ascii_case(name));
        self.properties.custom.len() != n
    }
}
