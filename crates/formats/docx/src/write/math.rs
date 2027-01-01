//! The [`kition_office_core::math`] tree → Office Math (OMML) in a DOCX, by the codec the Office
//! kits share ([`kition_office_core::math::omml`]).

use std::borrow::Cow;

use kition_doc_doc::CharProps;
use kition_office_core::math::{Arg, Math, MathProps, omml, parse_linear};

use crate::read::{math as read, props::PropCtx};
use crate::xml::{self, W};

/// Write an equation: `m:oMath`, inside `m:oMathPara` for a display equation. The source OMML
/// is written back unchanged when the equation came from a file, but for the colour when `props`
/// has another.
pub fn write_equation(w: &mut W, linear: &str, display: bool, math: &Math, props: &CharProps) {
    if display {
        w.open("m:oMathPara", &[]);
        w.raw(&omml::para_pr(math.jc));
    }
    let kept = math.omml.starts_with("<m:oMath").then(|| xml::parse(wrap_ns(&math.omml).as_bytes()).ok()).flatten();
    let marks = kept.as_ref().map(read::whole_marks).unwrap_or_default();
    let source = if kept.is_some() {
        Cow::Borrowed(&*math.omml)
    } else {
        let parsed;
        let nodes: &Arg = if math.nodes.is_empty() {
            parsed = parse_linear(linear);
            &parsed
        } else {
            &math.nodes
        };
        Cow::Owned(omml::write(nodes))
    };
    let same = PropCtx::default().rpr(&marks).color == props.color;
    match kept.or_else(|| xml::parse(wrap_ns(&source).as_bytes()).ok()).filter(|_| !same) {
        Some(mut e) => {
            read::recolour(&mut e, marks.child("w:color"), super::props::colour(props).as_ref());
            e.els().for_each(|e| w.raw(&e.to_xml()));
        }
        None => w.raw(&source),
    }
    if display {
        w.close("m:oMathPara");
    }
}

/// The kept XML with namespace declarations, for validating it on its own.
fn wrap_ns(xml: &str) -> String {
    let decl: String = crate::xml::body_ns().iter().filter(|(k, _)| k.starts_with("xmlns:")).map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
    format!("<w:x{decl}>{xml}</w:x>")
}

/// The settings part's `m:mathPr`.
pub fn math_pr(w: &mut W, m: &MathProps) {
    w.raw(&omml::math_pr(m));
}
