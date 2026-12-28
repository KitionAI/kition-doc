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

/// `m:oMathParaPr/m:jc`.
pub fn para_jc(para: &El) -> MathJc {
    omml::para_jc(para)
}

/// The settings part's `m:mathPr`: how display equations wrap.
pub fn read_math_pr(e: &El) -> MathProps {
    omml::read_math_pr(e)
}
