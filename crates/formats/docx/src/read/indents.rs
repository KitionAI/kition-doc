//! Paragraph indents given in characters (`w:leftChars`, `w:rightChars`, `w:firstLineChars`,
//! `w:hangingChars`, ECMA-376 Part 1 §17.3.1.12) beside or in place of those in twips.
//!
//! The two are inherited apart, each from the paragraph, the level of its list or its style, and an
//! indent in characters wins over one in twips wherever that one is given. A left indent in
//! characters is that of the first line of a paragraph that hangs: the other lines are indented by
//! the hanging too. The document holds indents in points, so what the characters come to is set
//! where the points would say something else.

use std::collections::{HashMap, VecDeque};

use kition_doc_doc::props::{CharProps, NumRef, ParaProps};
use kition_doc_doc::styles::{StyleKind, StyleSheet};
use kition_doc_doc::{Document, Paragraph};

use crate::units::int;
use crate::xml::El;

/// The indents one `w:ind` gives: in points those in twips, and those in characters. 0 characters
/// turn inherited ones off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Indents {
    left: Option<f32>,
    right: Option<f32>,
    /// The first line's; negative: hanging.
    first: Option<f32>,
    left_chars: Option<f32>,
    right_chars: Option<f32>,
    first_chars: Option<f32>,
}

impl Indents {
    /// Of the `w:pPr` that `props` was read from.
    pub(super) fn of(ppr: &El, props: &ParaProps) -> Self {
        Self::in_chars(ppr.child("w:ind"), [props.indent_left, props.indent_right, props.indent_first])
    }

    /// Of a `w:ind` whose twips are these points.
    pub(super) fn in_chars(ind: Option<&El>, [left, right, first]: [Option<f32>; 3]) -> Self {
        let chars = |names: [&str; 2]| {
            let value = names.iter().find_map(|name| ind?.attr(name)).and_then(int)?;
            Some(value.clamp(-100_000, 100_000) as f32 / 100.0)
        };
        let hanging = chars(["w:hangingChars"; 2]);
        Indents {
            left,
            right,
            first,
            left_chars: chars(["w:leftChars", "w:startChars"]),
            right_chars: chars(["w:rightChars", "w:endChars"]),
            first_chars: hanging.filter(|v| *v != 0.0).map(|v| -v).or_else(|| chars(["w:firstLineChars"; 2])).or(hanging),
        }
    }

    /// A list level nothing says the indents of.
    pub(super) fn of_level(left: f32, hanging: f32) -> Self {
        Indents { left: Some(left), first: Some(-hanging), ..Indents::default() }
    }

    /// These, with `by` what they leave out.
    fn or(self, by: Indents) -> Indents {
        Indents {
            left: self.left.or(by.left),
            right: self.right.or(by.right),
            first: self.first.or(by.first),
            left_chars: self.left_chars.or(by.left_chars),
            right_chars: self.right_chars.or(by.right_chars),
            first_chars: self.first_chars.or(by.first_chars),
        }
    }

    fn has_chars(&self) -> bool {
        [self.left_chars, self.right_chars, self.first_chars].iter().any(|chars| chars.is_some_and(|v| v != 0.0))
    }

    /// The left, right and first-line indent in points. A character of the left and right indents is
    /// `normal` points wide, the size of the default paragraph style; one of the first line's is
    /// `size`, the size of the paragraph's text.
    pub(super) fn points(&self, normal: f32, size: f32) -> [f32; 3] {
        let given = |chars: Option<f32>| chars.filter(|v| *v != 0.0);
        let first_chars = given(self.first_chars);
        let first = first_chars.map(|v| v * size).or(self.first).unwrap_or(0.0);
        let hanging = (-first).max(0.0);
        let left = match given(self.left_chars) {
            Some(chars) => chars * normal + hanging,
            None if first_chars.is_some_and(|v| v < 0.0) => hanging,
            None => self.left.unwrap_or(0.0),
        };
        let right = given(self.right_chars).map(|v| v * normal).or(self.right).unwrap_or(0.0);
        [left, right, first].map(|v| if v.is_finite() { v.clamp(-crate::units::MAX_LEN_PT, crate::units::MAX_LEN_PT) } else { 0.0 })
    }
}

/// Whether two indents are the same but for the rounding of twips.
fn same(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

/// What a document's styles and lists say of indents, for the paragraphs that take them.
#[derive(Debug, Default)]
pub(super) struct Inherited {
    styles: HashMap<String, Indents>,
    /// Of each level of each list definition, and of the levels a list has of its own.
    pub(super) levels: HashMap<u32, Vec<Indents>>,
    pub(super) own_levels: HashMap<(u32, u8), Indents>,
    /// What the character grid of each section adds to a character, from the section being read on.
    spaces: VecDeque<f32>,
}

impl Inherited {
    /// Sets the indents of the styles of `sheet` that come to other points than their twips.
    /// `defaults`: of the document's paragraph defaults; `own`: of each style, by its id.
    pub(super) fn styles(&mut self, sheet: &mut StyleSheet, defaults: Indents, own: &HashMap<String, Indents>) {
        let size = |sheet: &StyleSheet, id: Option<&str>| sheet.resolve_char(id, &CharProps::default()).size;
        let normal = size(sheet, None);
        let of = |id: &String| own.get(id).copied().unwrap_or_default();
        let mut changed: Vec<(String, [Option<f32>; 3])> = Vec::new();
        for style in sheet.styles.iter().filter(|style| style.kind != StyleKind::Character) {
            let chain = sheet.chain(&style.id);
            let Some((_, based_on)) = chain.split_last() else { continue };
            let below = based_on.iter().fold(defaults, |below, style| of(&style.id).or(below));
            let mine = of(&style.id);
            let all = mine.or(below);
            if all.has_chars() || below.has_chars() {
                let parent = below.points(normal, size(sheet, based_on.last().map(|style| style.id.as_str())));
                let points = all.points(normal, size(sheet, Some(&style.id)));
                let given = [mine.left, mine.right, mine.first];
                let set = [0, 1, 2].map(|i| (given[i].is_some() || !same(points[i], parent[i])).then_some(points[i]));
                changed.push((style.id.clone(), set));
            }
            self.styles.insert(style.id.clone(), all);
        }
        if defaults.has_chars() {
            let [left, right, first] = defaults.points(normal, normal);
            let para = &mut sheet.default_para;
            (para.indent_left, para.indent_right, para.indent_first) = (Some(left), Some(right), Some(first));
        }
        for (id, [left, right, first]) in changed {
            if let Some(style) = sheet.styles.iter_mut().find(|style| style.id == id) {
                (style.para.indent_left, style.para.indent_right, style.para.indent_first) = (left, right, first);
            }
        }
    }

    /// The character grids of the sections of `body`, in order.
    pub(super) fn grids(&mut self, body: &El) {
        let space = |section: &El| {
            let grid = section.child("w:docGrid")?;
            matches!(grid.attr("w:type"), Some("linesAndChars" | "snapToChars")).then(|| grid.attr("w:charSpace").and_then(int))?
        };
        let paragraphs = body.children("w:p").filter_map(|p| p.child("w:pPr")?.child("w:sectPr"));
        let sections = paragraphs.chain(body.child("w:sectPr"));
        self.spaces = sections.map(|section| space(section).unwrap_or(0).clamp(-6_488_064, 6_488_064) as f32 / 4096.0).collect();
    }

    /// The next section begins.
    pub(super) fn next_section(&mut self) {
        if self.spaces.len() > 1 {
            self.spaces.pop_front();
        }
    }

    fn level(&self, doc: &Document, list: NumRef) -> Option<Indents> {
        doc.numbering.level(list.num, list.level)?;
        if let Some(own) = self.own_levels.get(&(list.num, list.level)) {
            return Some(*own);
        }
        let definition = doc.numbering.abstract_of(list.num)?;
        self.levels.get(&definition.id)?.get(usize::from(list.level)).copied()
    }

    /// Sets the indents `para` has in `doc` to what `own`, those of its `w:pPr`, its list and its
    /// style come to, where its points say something else.
    pub(super) fn apply(&self, doc: &Document, para: &mut Paragraph, own: Indents) {
        let style = self.styles.get(para.props.style.as_deref().unwrap_or("Normal")).copied().unwrap_or_default();
        if para.props.numbering.is_none() && !own.or(style).has_chars() && !style.has_chars() {
            return;
        }
        let now = doc.styles.resolve_para(&para.props);
        let level = now.numbering.and_then(|list| self.level(doc, list));
        let all = own.or(level.unwrap_or_default()).or(style);
        if !all.has_chars() && !style.has_chars() && level.is_none() {
            return;
        }
        let text = para.runs.first().filter(|_| !para.text.is_empty()).map_or(&para.mark, |run| &run.props);
        let size = doc.styles.resolve_char(para.props.style.as_deref(), text).size;
        let space = if now.snap_to_grid { self.spaces.front().copied().unwrap_or(0.0) } else { 0.0 };
        let normal = doc.styles.resolve_char(None, &CharProps::default()).size;
        let [left, right, first] = all.points((normal + space).max(0.0), (size + space).max(0.0));
        let shown = level.map(|level| level.points(normal, normal));
        let was = |own: Option<f32>, level: Option<f32>, style: f32| own.or(level).unwrap_or(style);
        let props = &mut para.props;
        if !same(left, was(props.indent_left, shown.map(|level| level[0]), now.indent_left)) {
            props.indent_left = Some(left);
        }
        if !same(right, was(props.indent_right, None, now.indent_right)) {
            props.indent_right = Some(right);
        }
        if !same(first, was(props.indent_first, shown.map(|level| level[2]), now.indent_first)) {
            props.indent_first = Some(first);
        }
    }
}
