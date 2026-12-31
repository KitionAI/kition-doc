//! Office Math (OMML) in a DOCX → the [`kition_office_core::math`] tree, by the codec the Office
//! kits share ([`kition_office_core::math::omml`]), reading Doc's own XML tree.

use kition_office_core::math::{MNode, Math, MathJc, MathProps, omml};

use crate::xml::El;

/// An `m:oMath` element as an equation (structure plus its source XML). One of literal text alone
/// is an equation in its linear format, as Convert › Linear leaves it.
pub fn read_omath(e: &El, jc: MathJc) -> Math {
    let nodes = omml::read(e);
    let linear = !nodes.is_empty() && nodes.iter().all(|node| matches!(node, MNode::Run(run) if run.lit));
    Math { nodes, omml: e.to_xml(), jc, linear }
}

/// The marks equation `e` has as a whole, as a `w:rPr`: the colour of its brackets, roots and lines
/// (`m:ctrlPr`; its text's in an equation of text alone), and the lines and shading all its text has.
pub fn whole_marks(e: &El) -> El {
    fn collect<'a>(e: &'a El, text: &mut Vec<Option<&'a El>>, structures: &mut Vec<Option<&'a El>>, depth: usize) {
        for k in e.els() {
            match k.name.as_str() {
                "m:r" => text.push(k.child("w:rPr")),
                "m:ctrlPr" => structures.push(k.child("w:rPr")),
                _ if depth < crate::xml::MAX_DEPTH => collect(k, text, structures, depth + 1),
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
    crate::marks::element("w:rPr", &[], marks)
}

/// `m:oMathParaPr/m:jc`.
pub fn para_jc(para: &El) -> MathJc {
    omml::para_jc(para)
}

/// The settings part's `m:mathPr`: how display equations wrap.
pub fn read_math_pr(e: &El) -> MathProps {
    omml::read_math_pr(e)
}
