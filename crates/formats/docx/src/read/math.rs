//! Office Math (OMML) in a DOCX → the [`kition_office_core::math`] tree, by the codec the Office
//! kits share ([`kition_office_core::math::omml`]), reading Doc's own XML tree.

use kition_doc_doc::props::Rgb;
use kition_office_core::math::{MNode, Math, MathJc, MathProps, omml};

use crate::xml::{El, MAX_DEPTH, Node};

/// An `m:oMath` element as an equation (structure plus its source XML). One of literal text alone
/// is an equation in its linear format, as Convert › Linear leaves it. Text in the colour the
/// equation has as a whole has none of its own, so it follows when the equation gets another.
pub fn read_omath(e: &El, jc: MathJc) -> Math {
    let mut own = e.clone();
    if let Some(whole) = whole_marks(e).child("w:color") {
        recolour(&mut own, Some(whole), None);
    }
    let nodes = omml::read(&own);
    let linear = !nodes.is_empty() && nodes.iter().all(|node| matches!(node, MNode::Run(run) if run.lit));
    Math { nodes, omml: e.to_xml(), jc, linear }
}

/// The marks equation `e` has as a whole, as a `w:rPr`: the colour of its brackets, roots and lines
/// (`m:ctrlPr`; its text's in an equation of text alone), their size when all its text says its own, and
/// the lines and shading all its text has.
pub fn whole_marks(e: &El) -> El {
    fn collect<'a>(e: &'a El, text: &mut Vec<Option<&'a El>>, structures: &mut Vec<Option<&'a El>>, depth: usize) {
        for k in e.els() {
            match k.name.as_str() {
                "m:r" => text.push(k.child("w:rPr")),
                "m:ctrlPr" => structures.push(tracked(k).child("w:rPr")),
                _ if depth < MAX_DEPTH => collect(k, text, structures, depth + 1),
                _ => {}
            }
        }
    }
    let (mut text, mut structures) = (Vec::new(), Vec::new());
    collect(e, &mut text, &mut structures, 0);
    // What all of `of` say alike of `name`.
    let common = |of: &[Option<&El>], name: &str| {
        let said = |pr: &Option<&El>| pr.and_then(|pr| pr.child(name)).map(El::to_xml);
        let first = of.first().and_then(said)?;
        of.iter().all(|pr| said(pr).as_ref() == Some(&first)).then(|| of.first().copied().flatten()?.child(name).cloned())?
    };
    let mut marks: Vec<El> = common(if structures.is_empty() { &text } else { &structures }, "w:color").into_iter().collect();
    marks.extend(["w:strike", "w:dstrike", "w:highlight", "w:u", "w:shd"].into_iter().filter_map(|name| common(&text, name)));
    if text.iter().all(|pr| pr.is_some_and(|pr| pr.child("w:sz").is_some())) {
        marks.extend(common(&structures, "w:sz"));
    }
    crate::marks::element("w:rPr", &[], marks)
}

/// What holds the formatting of `m:ctrlPr` `e`: itself, or the tracked change it is part of.
fn tracked(e: &El) -> &El {
    e.els().find(|k| matches!(k.name.as_str(), "w:ins" | "w:del")).map_or(e, tracked)
}

/// The structures of OMML: each has its properties, `<name>Pr`, first, with `m:ctrlPr` last in them.
const STRUCTURES: [&str; 19] = [
    "m:acc",
    "m:bar",
    "m:borderBox",
    "m:box",
    "m:d",
    "m:eqArr",
    "m:f",
    "m:func",
    "m:groupChr",
    "m:limLow",
    "m:limUpp",
    "m:m",
    "m:nary",
    "m:phant",
    "m:rad",
    "m:sPre",
    "m:sSub",
    "m:sSubSup",
    "m:sSup",
];

/// What stands before `w:color` in a `w:rPr`.
const BEFORE_COLOUR: [&str; 18] = [
    "w:rStyle",
    "w:rFonts",
    "w:b",
    "w:bCs",
    "w:i",
    "w:iCs",
    "w:caps",
    "w:smallCaps",
    "w:strike",
    "w:dstrike",
    "w:outline",
    "w:shadow",
    "w:emboss",
    "w:imprint",
    "w:noProof",
    "w:snapToGrid",
    "w:vanish",
    "w:webHidden",
];

/// Equation `e`, whose colour as a whole is `from` (a `w:color`), in the colour `to`: its brackets,
/// roots and lines, and its text but for what has a colour of its own.
pub fn recolour(e: &mut El, from: Option<&El>, to: Option<&El>) {
    fn go(e: &mut El, from: Option<&El>, to: Option<&El>, depth: usize) {
        if to.is_some() && STRUCTURES.contains(&e.name.as_str()) {
            let properties = format!("{}Pr", e.name);
            child(e, &properties, |_| false, |held| child(held, "m:ctrlPr", |_| true, |_| {}));
        }
        for k in e.kids.iter_mut().filter_map(|k| if let Node::El(k) = k { Some(k) } else { None }) {
            match k.name.as_str() {
                "m:r" => {
                    let own = k.child("w:rPr").and_then(|pr| pr.child("w:color"));
                    if own.is_none_or(|own| Some(own) == from || own.attr("w:val").and_then(Rgb::parse).is_none()) {
                        set(k, to);
                    }
                }
                "m:ctrlPr" => set(k, to),
                _ if depth < MAX_DEPTH => go(k, from, to, depth + 1),
                _ => {}
            }
        }
    }
    /// Gives what `e` formats the colour `to`.
    fn set(e: &mut El, to: Option<&El>) {
        let change = |k: &Node| matches!(k, Node::El(k) if matches!(k.name.as_str(), "w:ins" | "w:del"));
        if let Some(Node::El(change)) = e.kids.iter_mut().find(|k| change(k)) {
            return set(change, to);
        }
        if to.is_none() && e.child("w:rPr").is_none() {
            return;
        }
        child(
            e,
            "w:rPr",
            |k| k == "m:rPr",
            |pr| {
                pr.kids.retain(|k| !matches!(k, Node::El(k) if k.name == "w:color"));
                if let Some(to) = to {
                    child(pr, "w:color", |k| BEFORE_COLOUR.contains(&k), |colour| *colour = to.clone());
                }
            },
        );
    }
    /// Changes the child `name` of `e`, put after the last that stands `before` it when there is none.
    fn child(e: &mut El, name: &str, before: impl Fn(&str) -> bool, change: impl FnOnce(&mut El)) {
        let last = |found: &dyn Fn(&str) -> bool| e.kids.iter().rposition(|k| matches!(k, Node::El(k) if found(&k.name)));
        let (held, after) = (last(&|k| k == name), last(&before).map_or(0, |at| at + 1));
        if held.is_none() {
            e.kids.insert(after, Node::El(El { name: name.into(), ..Default::default() }));
        }
        if let Some(Node::El(child)) = e.kids.get_mut(held.unwrap_or(after)) {
            change(child);
        }
    }
    go(e, from, to, 0);
}

/// `m:oMathParaPr/m:jc`.
pub fn para_jc(para: &El) -> MathJc {
    omml::para_jc(para)
}

/// The settings part's `m:mathPr`: how display equations wrap.
pub fn read_math_pr(e: &El) -> MathProps {
    omml::read_math_pr(e)
}
