//! A content control's properties (`w:sdtPr`, ECMA-376 §17.5.2) as the model holds them
//! ([`ContentControl`]), and the rest kept as markup.
//!
//! [`split`] takes from a `w:sdtPr` the values the model holds and leaves every element in its
//! place: an element whose value went to the model stays as an empty slot (`<w:alias/>`), so
//! [`merge`] writes the value back where the file had it, and whatever the model does not hold
//! (`w:id`, `w:rPr`, `w:dataBinding`, extension elements, a date's `w:lid`) stays as the file had
//! it. A value the model has and the markup has no slot for is inserted in the order of the
//! schema. A value that is the model's default is left in the markup as it is (a lock of
//! `unlocked`, a check box's `w14:checked` of `0`), so it is written back as the file spelled it.

use kition_doc_doc::{ContentControl, ControlKind, ControlOption};

use crate::xml::{El, Node};

const W_VAL: &str = "w:val";
const W14_VAL: &str = "w14:val";

/// The type element of a kind the model holds; `None` for rich text (which may have none) and
/// for `other` (whose element is kept).
fn kind_element(kind: ControlKind) -> Option<&'static str> {
    Some(match kind {
        ControlKind::Text => "w:text",
        ControlKind::RichText => "w:richText",
        ControlKind::Checkbox => "w14:checkbox",
        ControlKind::ComboBox => "w:comboBox",
        ControlKind::ListBox => "w:dropDownList",
        ControlKind::Date => "w:date",
        ControlKind::Image => "w:picture",
        ControlKind::Group => "w:group",
        ControlKind::RepeatingSection => "w15:repeatingSection",
        ControlKind::Other => return None,
    })
}

/// The kind a type element is, for the kinds the model holds.
fn element_kind(name: &str) -> Option<ControlKind> {
    Some(match name {
        "w:text" => ControlKind::Text,
        "w:richText" => ControlKind::RichText,
        "w14:checkbox" => ControlKind::Checkbox,
        "w:comboBox" => ControlKind::ComboBox,
        "w:dropDownList" => ControlKind::ListBox,
        "w:date" => ControlKind::Date,
        "w:picture" => ControlKind::Image,
        "w:group" => ControlKind::Group,
        "w15:repeatingSection" => ControlKind::RepeatingSection,
        _ => return None,
    })
}

/// Type elements of the kinds the model does not hold.
const OTHER_TYPES: &[&str] = &[
    "w:equation",
    "w:docPartObj",
    "w:docPartList",
    "w:citation",
    "w:bibliography",
    "w15:repeatingSectionItem",
    "w15:webExtensionLinked",
    "w15:webExtensionCreated",
];

/// Where an element goes in `w:sdtPr` when it is inserted: the schema's order, extension elements
/// before the type element.
fn rank(name: &str) -> u8 {
    match name {
        "w:rPr" => 0,
        "w:alias" => 1,
        "w:tag" => 2,
        "w:id" => 3,
        "w:lock" => 4,
        "w:placeholder" => 5,
        "w:temporary" => 6,
        "w:showingPlcHdr" => 7,
        "w:dataBinding" => 8,
        "w:label" => 9,
        "w:tabIndex" => 10,
        n if element_kind(n).is_some() || OTHER_TYPES.contains(&n) => 30,
        _ => 20,
    }
}

/// Removes attribute `name` (or its unprefixed spelling, as [`El::attr`] reads it) and gives its value.
fn take_attr(e: &mut El, name: &str) -> Option<String> {
    let local = name.rsplit(':').next().unwrap_or(name);
    let at = e.attrs.iter().position(|(k, _)| k == name).or_else(|| e.attrs.iter().position(|(k, _)| k == local))?;
    Some(e.attrs.remove(at).1)
}

/// Sets attribute `name` (replacing it, or its unprefixed spelling).
fn set_attr(e: &mut El, name: &str, value: &str) {
    let local = name.rsplit(':').next().unwrap_or(name);
    e.attrs.retain(|(k, _)| k != name && k != local);
    e.attrs.push((name.to_owned(), value.to_owned()));
}

fn is_on(v: &str) -> bool {
    !matches!(v.trim(), "0" | "false" | "off" | "False" | "FALSE")
}

fn empty(name: &str) -> El {
    El { name: name.to_owned(), attrs: Vec::new(), kids: Vec::new() }
}

/// The lock a pair of flags is, and back.
fn lock_value(locked: bool, read_only: bool) -> &'static str {
    match (locked, read_only) {
        (false, false) => "unlocked",
        (true, false) => "sdtLocked",
        (false, true) => "contentLocked",
        (true, true) => "sdtContentLocked",
    }
}

/// The content control a `w:sdtPr` gives, and the `w:sdtPr` left: the values taken out, every
/// element still in its place.
pub(crate) fn split(pr: &El) -> (El, ContentControl) {
    let mut c = ContentControl::default();
    let mut kept = El { name: pr.name.clone(), attrs: pr.attrs.clone(), kids: Vec::with_capacity(pr.kids.len()) };
    let mut seen: Vec<String> = Vec::new();
    let mut kind: Option<ControlKind> = None;
    let mut other = false;
    for n in &pr.kids {
        let Node::El(e) = n else {
            kept.kids.push(n.clone());
            continue;
        };
        let mut e = e.clone();
        // Only the first element of a name is the model's; a second one is kept as it is.
        let first = !seen.contains(&e.name);
        seen.push(e.name.clone());
        match e.name.as_str() {
            _ if !first => {}
            "w:alias" => c.label = take_attr(&mut e, W_VAL),
            "w:tag" => c.name = take_attr(&mut e, W_VAL),
            "w:lock" => {
                let flags = match e.attr(W_VAL) {
                    Some("sdtLocked") => Some((true, false)),
                    Some("contentLocked") => Some((false, true)),
                    Some("sdtContentLocked") => Some((true, true)),
                    _ => None,
                };
                if let Some((locked, read_only)) = flags {
                    take_attr(&mut e, W_VAL);
                    c.locked = locked;
                    c.read_only = read_only;
                }
            }
            "w:placeholder" => {
                if let Some(Node::El(part)) = e.kids.iter_mut().find(|k| matches!(k, Node::El(k) if k.name == "w:docPart")) {
                    c.placeholder = take_attr(part, W_VAL);
                }
            }
            "w:showingPlcHdr" => {
                if e.attr(W_VAL).is_none_or(is_on) {
                    take_attr(&mut e, W_VAL);
                    c.showing_placeholder = true;
                }
            }
            name => {
                if kind.is_none()
                    && let Some(k) = element_kind(name)
                {
                    kind = Some(k);
                    split_type(&mut e, k, &mut c);
                } else if OTHER_TYPES.contains(&name) {
                    other = true;
                }
            }
        }
        kept.kids.push(Node::El(e));
    }
    c.kind = kind.unwrap_or(if other { ControlKind::Other } else { ControlKind::RichText });
    (kept, c)
}

/// Takes the values of a type element: a plain text control's `w:multiLine`, a date control's
/// date and format, a list's items, a check box's state.
fn split_type(e: &mut El, kind: ControlKind, c: &mut ContentControl) {
    match kind {
        ControlKind::Text => {
            if e.attr("w:multiLine").is_some_and(is_on) {
                take_attr(e, "w:multiLine");
                c.multiline = true;
            }
        }
        ControlKind::Date => {
            c.date = take_attr(e, "w:fullDate");
            if let Some(Node::El(f)) = e.kids.iter_mut().find(|k| matches!(k, Node::El(k) if k.name == "w:dateFormat")) {
                c.date_format = take_attr(f, W_VAL);
            }
        }
        ControlKind::ComboBox | ControlKind::ListBox => {
            e.kids.retain(|k| match k {
                Node::El(item) if item.name == "w:listItem" => {
                    let value = item.attr("w:value").unwrap_or_default().to_owned();
                    let label = item.attr("w:displayText").map_or_else(|| value.clone(), str::to_owned);
                    c.options.push(ControlOption { value, label });
                    false
                }
                _ => true,
            });
        }
        ControlKind::Checkbox => {
            if let Some(Node::El(state)) = e.kids.iter_mut().find(|k| matches!(k, Node::El(k) if k.name == "w14:checked"))
                && state.attr(W14_VAL).is_none_or(is_on)
            {
                take_attr(state, W14_VAL);
                c.checked = true;
            }
        }
        ControlKind::RichText | ControlKind::Image | ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => {}
    }
}

/// Puts `el` among `kids` before the first element that comes after it in the schema's order.
fn insert(kids: &mut Vec<Node>, el: El) {
    let r = rank(&el.name);
    let at = kids.iter().position(|k| matches!(k, Node::El(k) if rank(&k.name) > r)).unwrap_or(kids.len());
    kids.insert(at, Node::El(el));
}

/// The index of the first element named `name` among `kids`.
fn slot(kids: &[Node], name: &str) -> Option<usize> {
    kids.iter().position(|k| matches!(k, Node::El(k) if k.name == name))
}

fn slot_mut<'a>(kids: &'a mut [Node], name: &str) -> Option<&'a mut El> {
    kids.iter_mut().find_map(|k| match k {
        Node::El(k) if k.name == name => Some(k),
        _ => None,
    })
}

/// Writes `value` as the `w:val` of the element `name`, inserting it where there is none.
fn set_val(kids: &mut Vec<Node>, name: &str, value: Option<&str>) {
    let Some(v) = value else { return };
    match slot_mut(kids, name) {
        Some(e) => set_attr(e, W_VAL, v),
        None => {
            let mut e = empty(name);
            set_attr(&mut e, W_VAL, v);
            insert(kids, e);
        }
    }
}

/// [`split`] back: the `w:sdtPr` `kept` with the values of `c` written in their slots, and
/// inserted where it has none.
pub(crate) fn merge(kept: &El, c: &ContentControl) -> El {
    let mut pr = kept.clone();
    let kids = &mut pr.kids;
    set_val(kids, "w:alias", c.label.as_deref());
    set_val(kids, "w:tag", c.name.as_deref());
    let lock = lock_value(c.locked, c.read_only);
    match slot_mut(kids, "w:lock") {
        Some(e) if c.locked || c.read_only || e.attr(W_VAL).is_none() => set_attr(e, W_VAL, lock),
        Some(_) => {}
        None if c.locked || c.read_only => {
            let mut e = empty("w:lock");
            set_attr(&mut e, W_VAL, lock);
            insert(kids, e);
        }
        None => {}
    }
    if let Some(name) = &c.placeholder {
        let holder = match slot(kids, "w:placeholder") {
            Some(at) => at,
            None => {
                insert(kids, empty("w:placeholder"));
                slot(kids, "w:placeholder").unwrap_or_default()
            }
        };
        if let Some(Node::El(holder)) = kids.get_mut(holder) {
            match slot_mut(&mut holder.kids, "w:docPart") {
                Some(part) => set_attr(part, W_VAL, name),
                None => {
                    let mut part = empty("w:docPart");
                    set_attr(&mut part, W_VAL, name);
                    holder.kids.push(Node::El(part));
                }
            }
        }
    }
    match slot_mut(kids, "w:showingPlcHdr") {
        Some(e) if c.showing_placeholder => {
            e.attrs.retain(|(k, _)| k != W_VAL && k != "val");
        }
        Some(e) if e.attr(W_VAL).is_none() => set_attr(e, W_VAL, "0"),
        Some(_) => {}
        None if c.showing_placeholder => insert(kids, empty("w:showingPlcHdr")),
        None => {}
    }
    if let Some(name) = kind_element(c.kind) {
        if slot(kids, name).is_none() {
            // The kind changed: the type element of the kind it was goes.
            kids.retain(|k| !matches!(k, Node::El(k) if element_kind(&k.name).is_some()));
            if c.kind != ControlKind::RichText {
                insert(kids, empty(name));
            }
        }
        if let Some(e) = slot_mut(kids, name) {
            merge_type(e, c);
        }
    }
    pr
}

/// [`split_type`] back.
fn merge_type(e: &mut El, c: &ContentControl) {
    match c.kind {
        ControlKind::Text => {
            if c.multiline {
                set_attr(e, "w:multiLine", "1");
            }
        }
        ControlKind::Date => {
            if let Some(date) = &c.date {
                set_attr(e, "w:fullDate", date);
            }
            if let Some(format) = &c.date_format {
                match slot_mut(&mut e.kids, "w:dateFormat") {
                    Some(f) => set_attr(f, W_VAL, format),
                    None => {
                        let mut f = empty("w:dateFormat");
                        set_attr(&mut f, W_VAL, format);
                        e.kids.insert(0, Node::El(f));
                    }
                }
            }
        }
        ControlKind::ComboBox | ControlKind::ListBox => {
            for o in &c.options {
                let mut item = empty("w:listItem");
                item.attrs.push(("w:displayText".into(), o.label.clone()));
                item.attrs.push(("w:value".into(), o.value.clone()));
                e.kids.push(Node::El(item));
            }
        }
        ControlKind::Checkbox => match slot_mut(&mut e.kids, "w14:checked") {
            Some(state) if c.checked || state.attr(W14_VAL).is_none() => set_attr(state, W14_VAL, if c.checked { "1" } else { "0" }),
            Some(_) => {}
            None if c.checked => {
                let mut state = empty("w14:checked");
                set_attr(&mut state, W14_VAL, "1");
                e.kids.insert(0, Node::El(state));
            }
            None => {}
        },
        ControlKind::RichText | ControlKind::Image | ControlKind::Group | ControlKind::RepeatingSection | ControlKind::Other => {}
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn pr(inner: &str) -> El {
        let xml = format!(
            r#"<w:sdtPr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">{inner}</w:sdtPr>"#
        );
        crate::xml::parse(xml.as_bytes()).unwrap()
    }

    fn inner(e: &El) -> String {
        e.els().map(El::to_xml).collect()
    }

    /// Every kind's properties are taken and written back as the file had them.
    #[test]
    fn each_kind_splits_and_merges_back_to_the_same_markup() {
        let cases = [
            (r#"<w:alias w:val="Client"/><w:tag w:val="client"/><w:id w:val="101"/><w:lock w:val="sdtLocked"/><w:text/>"#, ControlKind::Text),
            (r#"<w:tag w:val="notes"/><w:id w:val="1"/><w:text w:multiLine="1"/>"#, ControlKind::Text),
            (r#"<w:rPr><w:b/></w:rPr><w:alias w:val="Body"/><w:id w:val="2"/><w:lock w:val="contentLocked"/><w:richText/>"#, ControlKind::RichText),
            (r#"<w:id w:val="3"/><w:placeholder><w:docPart w:val="DefaultPlaceholder_1"/></w:placeholder><w:showingPlcHdr/>"#, ControlKind::RichText),
            (
                r#"<w:tag w:val="agree"/><w:id w:val="4"/><w14:checkbox><w14:checked w14:val="1"/><w14:checkedState w14:val="2612" w14:font="Segoe UI Symbol"/><w14:uncheckedState w14:val="2610" w14:font="Segoe UI Symbol"/></w14:checkbox>"#,
                ControlKind::Checkbox,
            ),
            (r#"<w:tag w:val="off"/><w14:checkbox><w14:checked w14:val="0"/></w14:checkbox>"#, ControlKind::Checkbox),
            (
                r#"<w:tag w:val="city"/><w:comboBox w:lastValue="b"><w:listItem w:displayText="Alpha" w:value="a"/><w:listItem w:displayText="Beta" w:value="b"/></w:comboBox>"#,
                ControlKind::ComboBox,
            ),
            (
                r#"<w:tag w:val="size"/><w:lock w:val="sdtContentLocked"/><w:dropDownList><w:listItem w:displayText="Small" w:value="s"/></w:dropDownList>"#,
                ControlKind::ListBox,
            ),
            (
                r#"<w:tag w:val="signed"/><w:date w:fullDate="2026-12-18T00:00:00Z"><w:dateFormat w:val="yyyy-MM-dd"/><w:lid w:val="en-US"/><w:storeMappedDataAs w:val="dateTime"/><w:calendar w:val="gregorian"/></w:date>"#,
                ControlKind::Date,
            ),
            (r#"<w:tag w:val="logo"/><w:id w:val="5"/><w:picture/>"#, ControlKind::Image),
            (r#"<w:id w:val="6"/><w:group/>"#, ControlKind::Group),
            (r#"<w:id w:val="7"/><w15:repeatingSection><w15:sectionTitle w:val="Row"/></w15:repeatingSection>"#, ControlKind::RepeatingSection),
            (r#"<w:id w:val="8"/><w:docPartObj><w:docPartGallery w:val="Cover Pages"/><w:docPartUnique/></w:docPartObj>"#, ControlKind::Other),
            (
                r#"<w:alias w:val="X"/><w:lock w:val="unlocked"/><w:showingPlcHdr w:val="0"/><w15:appearance w15:val="hidden"/><w:text/>"#,
                ControlKind::Text,
            ),
            ("", ControlKind::RichText),
        ];
        for (markup, kind) in cases {
            let source = pr(markup);
            let (kept, c) = split(&source);
            assert_eq!(c.kind, kind, "{markup}");
            assert_eq!(inner(&merge(&kept, &c)), inner(&source), "{markup}");
            // Splitting what was merged gives the same again.
            let (again, c2) = split(&merge(&kept, &c));
            assert_eq!((inner(&again), c2), (inner(&kept), c), "{markup}");
        }
    }

    #[test]
    fn the_model_holds_the_values_and_the_markup_keeps_empty_slots() {
        let (kept, c) = split(&pr(
            r#"<w:alias w:val="Signed on"/><w:tag w:val="signed"/><w:id w:val="9"/><w:lock w:val="sdtContentLocked"/><w:placeholder><w:docPart w:val="P1"/></w:placeholder><w:showingPlcHdr/><w:date w:fullDate="2026-12-18T00:00:00Z"><w:dateFormat w:val="d MMMM yyyy"/><w:lid w:val="en-GB"/></w:date>"#,
        ));
        assert_eq!(c.name.as_deref(), Some("signed"));
        assert_eq!(c.label.as_deref(), Some("Signed on"));
        assert_eq!(c.kind, ControlKind::Date);
        assert!(c.locked && c.read_only && c.showing_placeholder);
        assert_eq!(c.placeholder.as_deref(), Some("P1"));
        assert_eq!(c.date.as_deref(), Some("2026-12-18T00:00:00Z"));
        assert_eq!(c.date_format.as_deref(), Some("d MMMM yyyy"));
        assert_eq!(
            inner(&kept),
            r#"<w:alias/><w:tag/><w:id w:val="9"/><w:lock/><w:placeholder><w:docPart/></w:placeholder><w:showingPlcHdr/><w:date><w:dateFormat/><w:lid w:val="en-GB"/></w:date>"#
        );
        let (_, list) = split(&pr(r#"<w:dropDownList><w:listItem w:displayText="One" w:value="1"/><w:listItem w:value="2"/></w:dropDownList>"#));
        assert_eq!(list.options, [ControlOption { value: "1".into(), label: "One".into() }, ControlOption { value: "2".into(), label: "2".into() }]);
        let (_, check) = split(&pr(r#"<w14:checkbox><w14:checked w14:val="1"/></w14:checkbox>"#));
        assert!(check.checked);
    }

    /// A value the markup has no slot for goes where the schema puts it; a kind changed replaces
    /// the type element.
    #[test]
    fn values_without_a_slot_are_inserted_in_the_schema_order() {
        let (kept, mut c) = split(&pr(r#"<w:id w:val="10"/><w:text/>"#));
        c.label = Some("Name".into());
        c.name = Some("name".into());
        c.locked = true;
        assert_eq!(inner(&merge(&kept, &c)), r#"<w:alias w:val="Name"/><w:tag w:val="name"/><w:id w:val="10"/><w:lock w:val="sdtLocked"/><w:text/>"#);
        c.kind = ControlKind::Checkbox;
        c.checked = true;
        assert_eq!(
            inner(&merge(&kept, &c)),
            r#"<w:alias w:val="Name"/><w:tag w:val="name"/><w:id w:val="10"/><w:lock w:val="sdtLocked"/><w14:checkbox><w14:checked w14:val="1"/></w14:checkbox>"#
        );
        let (kept, mut c) = split(&pr(r#"<w14:checkbox><w14:checked w14:val="1"/></w14:checkbox>"#));
        c.checked = false;
        assert_eq!(inner(&merge(&kept, &c)), r#"<w14:checkbox><w14:checked w14:val="0"/></w14:checkbox>"#);
    }
}
