//! What a person types in an equation, from the caret going in until it leaves, and how that is
//! built up (`x^2`, `a/b`, `\alpha`).
//!
//! Only what was typed since the caret went in is ever built up, and with it at most the operand it
//! takes from the left (`/2` typed after `a+b` puts the `b` over the 2). Everything else in the
//! equation stands as it is: the text `km/h` and plain brackets of a file stay text, and what the
//! linear form has no words for (a bold letter, where a sum has its limits, a line break put in by
//! hand) is never written out and read back. So each part that is not typed text goes through the
//! linear reader as one letter that stands for it, and takes the letter's place again in what comes out.

use std::collections::HashMap;

use kition_office_core::math::edit::{self as me, MathPos, TypeStyle};
use kition_office_core::math::linear::{FUNCTION_NAMES, closer, is_combining};
use kition_office_core::math::{Arg, MClass, MNode, MRun, MSty, Math, ScriptKind, math_class, to_linear};
use serde::{Deserialize, Serialize};

use crate::MathEdit;

/// Where an argument of an equation is: a node and its child argument, from the top down.
type Place = Vec<(usize, usize)>;

/// What was typed since the caret went into the equation: for each argument from the top down to the
/// one typed in, the part that is new (units from, to). It is about the equation as it stood after the
/// last of that typing; one changed since (an undo, another editor) has nothing typed in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Typed {
    nodes: Arg,
    path: Place,
    parts: Vec<Option<(usize, usize)>>,
}

impl Typed {
    pub fn is_empty(&self) -> bool {
        self.parts.iter().all(Option::is_none)
    }
}

/// An equation while a command works in it.
pub(super) struct Typing<'a> {
    math: &'a mut Math,
    pub pos: MathPos,
    parts: Vec<Option<(usize, usize)>>,
    latex: bool,
    /// The equation as it was, and as it was when the work on it began (its runs merged, its breaks
    /// marked): nothing changed when it still is the second, and then it stays the first.
    source: Arg,
    start: Arg,
}

impl<'a> Typing<'a> {
    pub fn of(math: &'a mut Math, edit: &MathEdit, latex: bool) -> Typing<'a> {
        let source = math.nodes.clone();
        let pos = me::clamp(&source, &edit.pos);
        let typed = (edit.typed.nodes == source).then_some(&edit.typed);
        mark_breaks(&mut math.nodes);
        me::tidy(&mut math.nodes);
        let pos = MathPos { path: same_place(&source, &math.nodes, &pos.path), off: pos.off };
        let before = typed.map(|typed| same_place(&source, &math.nodes, &typed.path)).unwrap_or_default();
        let same = shared(&pos.path, &before);
        let part = |depth: usize| typed.filter(|_| depth <= same).and_then(|typed| typed.parts.get(depth).copied().flatten());
        let parts = (0..=pos.path.len()).map(part).collect();
        let start = math.nodes.clone();
        Typing { math, pos, parts, latex, source, start }
    }

    /// The caret and what is typed so far, the equation as it is now.
    pub fn end(self) -> (MathPos, Typed) {
        let MathPos { mut path, off } = self.pos;
        if self.math.nodes == self.start {
            path = same_place(&self.start, &self.source, &path);
            self.math.nodes = self.source;
        } else {
            unmark_breaks(&mut self.math.nodes);
        }
        let typed = Typed { nodes: Vec::new(), path: path.clone(), parts: self.parts };
        let typed = if typed.is_empty() { Typed::default() } else { Typed { nodes: self.math.nodes.clone(), ..typed } };
        (MathPos { path, off }, typed)
    }

    /// Types `text` as keys do: a space, and a relation such as `=`, first finish what stands before
    /// them (and the space is used up by that).
    pub fn type_text(&mut self, text: &str, style: TypeStyle) {
        if self.math.linear {
            // Linear form is plain text: no build-up.
            self.insert_text(text, TypeStyle::default());
            return;
        }
        for c in text.chars() {
            let finishes = matches!(c, ' ' | '\t') || math_class(c) == MClass::Rel;
            if !style.nor && finishes && self.finish() && c == ' ' {
                continue;
            }
            self.insert_text(c.encode_utf8(&mut [0; 4]), style);
        }
    }

    pub fn insert_text(&mut self, text: &str, style: TypeStyle) {
        let (off, count) = (self.pos.off, text.chars().count());
        let nodes = &mut self.math.nodes;
        // A function's name that was built up is complete: what follows it is no part of it.
        let named = !style.nor
            && self.parts.last().copied().flatten().is_some_and(|(from, to)| from < off && off <= to)
            && me::arg_at(nodes, &self.pos.path).is_some_and(|arg| after_function_name(arg, off));
        self.pos = if named {
            me::insert_nodes(nodes, &self.pos, vec![MNode::Run(MRun::new(text))])
        } else {
            me::insert_text(nodes, &self.pos, text, style)
        };
        if self.math.linear {
            set_literal(nodes);
        }
        self.grow(off, count);
    }

    /// Puts structures in at the caret, which goes to their first empty slot.
    pub fn insert_nodes(&mut self, nodes: Arg) {
        if self.math.linear {
            self.insert_text(&to_linear(&nodes), TypeStyle::default());
            return;
        }
        let (off, count) = (self.pos.off, me::units(&nodes));
        let to = me::insert_nodes(&mut self.math.nodes, &self.pos, nodes);
        self.grow(off, count);
        self.go_to(to);
    }

    pub fn delete(&mut self, back: bool) {
        let before = self.math.nodes.clone();
        let from = self.pos.clone();
        let nodes = &mut self.math.nodes;
        let to = if back { me::delete_back(nodes, &from) } else { me::delete_forward(nodes, &from) };
        self.go_to(to);
        if self.math.nodes == before {
            return;
        }
        // One unit is gone: a character, or a structure whose contents (none, when it was empty) stand there now.
        let path = &self.pos.path;
        let units = |nodes: &Arg| me::arg_at(nodes, path).map_or(0, |arg| me::units(arg));
        let instead = (units(&self.math.nodes) + 1).saturating_sub(units(&before));
        let at = match (from.path.get(path.len()), me::arg_at(&before, path)) {
            (Some((node, _)), Some(arg)) => me::node_start(arg, *node),
            _ => self.pos.off,
        };
        let moved = |unit: usize| if unit <= at { unit } else { unit - 1 + instead };
        if let Some(part) = self.parts.last_mut() {
            *part = part.map(|(from, to)| (moved(from), moved(to))).filter(|(from, to)| from < to);
        }
    }

    /// Enter: what was typed is built up, and a `#` typed in it numbers the equation. Answers whether
    /// anything was there to do.
    pub fn enter(&mut self) -> bool {
        let finished = self.finish();
        let typed = self.parts.first().copied().flatten();
        let mark = |unit: &Unit| matches!(unit, Unit::Char('#', run) if !run.lit);
        let marked = typed.is_some_and(|(from, to)| units(&self.math.nodes).get(from..to).is_some_and(|typed| typed.iter().any(mark)));
        if !self.math.linear && marked && me::number_equation(&mut self.math.nodes) {
            self.pos = MathPos::new(Vec::new(), me::units(&self.math.nodes));
            self.parts = vec![None];
            return true;
        }
        finished
    }

    /// Finishes what was typed before the caret: a name AutoCorrect knows (`\alpha`), then what stands
    /// linear there is built up (`x^2`, `a/b`). Answers whether there was anything.
    pub fn finish(&mut self) -> bool {
        if self.math.linear {
            return false;
        }
        let corrected = self.autocorrect();
        self.build_up() || corrected
    }

    fn autocorrect(&mut self) -> bool {
        let Some((from, to)) = self.parts.last().copied().flatten().filter(|(_, to)| self.pos.off <= *to) else { return false };
        let mut nodes = self.math.nodes.clone();
        // The character is where the name's `\` was, which was typed.
        let Some(pos) = me::autocorrect(&mut nodes, &self.pos).filter(|pos| pos.off > from) else { return false };
        let shorter = self.pos.off.saturating_sub(pos.off);
        self.math.nodes = nodes;
        self.pos = pos;
        self.set_part(from, to.saturating_sub(shorter));
        true
    }

    fn build_up(&mut self) -> bool {
        let off = self.pos.off;
        let Some((from, to)) = self.parts.last().copied().flatten().filter(|(from, to)| *from < off && off <= *to) else { return false };
        let Some(arg) = me::arg_at(&self.math.nodes, &self.pos.path) else { return false };
        // An operator typed first takes its operand from what stands before it.
        let (all, mut written) = (units(arg), Written::new(arg, self.latex));
        let first = match all.get(from) {
            Some(Unit::Char(c, run)) if !run.nor && !run.lit => Some(*c),
            _ => None,
        };
        let fraction = first.is_some_and(|c| !self.latex && matches!(c, '/' | '⁄' | '∕' | '¦'));
        let binds = fraction || first.is_some_and(|c| matches!(c, '^' | '_') || !self.latex && (matches!(c, '┬' | '┴') || is_combining(c)));
        let operand = if binds { operand_before(&all, from, fraction) } else { from };
        let mut nodes = arg.clone();
        let (operand_node, typed_node, caret_node) = (split(&mut nodes, operand), split(&mut nodes, from), split(&mut nodes, off));
        let taken = nodes.get(operand_node..typed_node).unwrap_or_default();
        match taken {
            [] => {}
            _ if fraction => written.stands_for(without_brackets(taken)),
            [node @ (MNode::Script { .. } | MNode::Delim { .. })] => written.node(node),
            _ => written.stands_for(taken.to_vec()),
        }
        written.typed(nodes.get(typed_node..caret_node).unwrap_or_default());
        let Some(built) = written.build() else { return false };
        let at = operand + me::units(&built);
        nodes.splice(operand_node..caret_node, built);
        let mut root = self.math.nodes.clone();
        if let Some(arg) = me::arg_at_mut(&mut root, &self.pos.path) {
            *arg = nodes;
        }
        me::tidy(&mut root);
        if root == self.math.nodes {
            return false;
        }
        self.math.nodes = root;
        self.pos.off = at;
        self.set_part(operand, at + (to - off));
        true
    }

    /// `count` units were put in at `off`, the caret's argument.
    fn grow(&mut self, off: usize, count: usize) {
        let part = self.parts.get(self.pos.path.len()).copied().flatten();
        let (from, to) = part.filter(|(from, to)| *from <= off && off <= *to).unwrap_or((off, off));
        self.set_part(from, to + count);
    }

    fn set_part(&mut self, from: usize, to: usize) {
        if let Some(part) = self.parts.get_mut(self.pos.path.len()) {
            *part = (from < to).then_some((from, to));
        }
    }

    fn go_to(&mut self, to: MathPos) {
        self.parts.truncate(shared(&self.pos.path, &to.path) + 1);
        self.parts.resize(to.path.len() + 1, None);
        self.pos = to;
    }
}

/// How many steps from the top two places share.
fn shared(a: &Place, b: &Place) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a == b).count()
}

/// The place `path` of `from` in `to`, the same equation with its runs divided another way.
fn same_place(from: &Arg, to: &Arg, path: &Place) -> Place {
    let (mut from, mut to, mut out) = (from, to, Vec::with_capacity(path.len()));
    for &(node, child) in path {
        let at = me::node_start(from, node);
        let there = (0..to.len()).find(|n| me::node_start(to, *n) == at && !matches!(to.get(*n), Some(MNode::Run(_))));
        let (Some(there), Some(inner)) = (there, from.get(node).and_then(|node| me::child(node, child))) else { break };
        let Some(other) = to.get(there).and_then(|node| me::child(node, child)) else { break };
        out.push((there, child));
        (from, to) = (inner, other);
    }
    out
}

/// A unit of an argument: a character of a run, or a structure.
enum Unit<'a> {
    Char(char, &'a MRun),
    Node,
}

fn units(arg: &Arg) -> Vec<Unit<'_>> {
    arg.iter()
        .flat_map(|node| match node {
            MNode::Run(run) => run.text.chars().map(|c| Unit::Char(c, run)).collect(),
            _ => vec![Unit::Node],
        })
        .collect()
}

/// Whether an operand ends before `c`.
fn ends_operand(c: char) -> bool {
    matches!(c, ' ' | '&' | '@' | '#' | '▒' | '│' | '/' | '⁄' | '∕' | '¦' | '\u{2061}')
        || matches!(math_class(c), MClass::Bin | MClass::Rel | MClass::Punct)
}

/// Where the operand that ends at `end` starts: for a fraction everything up to an operator or a space,
/// else one letter, structure or bracketed part. `end`, when there is none.
fn operand_before(units: &[Unit], end: usize, whole: bool) -> usize {
    let atom = |end: usize| -> Option<usize> {
        let last = end.checked_sub(1)?;
        let close = match units.get(last)? {
            Unit::Node => return Some(last),
            Unit::Char(c, _) if matches!(c, ')' | ']' | '}' | '⟩' | '〉' | '⌉' | '⌋' | '⟧') => *c,
            Unit::Char(c, _) => return (!ends_operand(*c)).then_some(last),
        };
        // Brackets that are plain text: from the one that opens.
        let mut level = 0usize;
        (0..end).rev().find(|k| {
            match units.get(*k) {
                Some(Unit::Char(c, _)) if *c == close => level += 1,
                Some(Unit::Char(c, _)) if closer(*c) == Some(close) => level = level.saturating_sub(1),
                _ => return false,
            }
            level == 0
        })
    };
    let mut from = end;
    while let Some(start) = atom(from) {
        from = start;
        if !whole {
            break;
        }
    }
    from
}

/// An operand in round brackets loses them over and under a fraction's line.
fn without_brackets(operand: &[MNode]) -> Arg {
    if let [MNode::Delim { beg: Some('('), end: Some(')'), elems, .. }] = operand
        && let [inner] = elems.as_slice()
    {
        return inner.clone();
    }
    let mut nodes = operand.to_vec();
    let all = units(&nodes);
    let end = all.len();
    if matches!(all.first(), Some(Unit::Char('(', _))) && matches!(all.last(), Some(Unit::Char(')', _))) && operand_before(&all, end, false) == 0 {
        let (first, last) = (split(&mut nodes, 1), split(&mut nodes, end - 1));
        return nodes.get(first..last).unwrap_or_default().to_vec();
    }
    nodes
}

/// The node that starts at `unit`, the run there divided in two.
fn split(arg: &mut Arg, unit: usize) -> usize {
    let mut at = 0;
    for node in 0..arg.len() {
        if at >= unit {
            return node;
        }
        let count = arg.get(node).map_or(0, |node| me::units(std::slice::from_ref(node)));
        if let Some(MNode::Run(run)) = arg.get_mut(node)
            && unit < at + count
        {
            let byte = run.text.char_indices().nth(unit - at).map_or(run.text.len(), |(byte, _)| byte);
            let rest = MRun { text: run.text.split_off(byte), ..run.clone() };
            arg.insert(node + 1, MNode::Run(rest));
            return node + 1;
        }
        at += count;
    }
    arg.len()
}

/// A run that is a function's name as the reader sets it: upright, and nothing else.
fn is_function_name(run: &MRun) -> bool {
    *run == MRun::plain(run.text.clone()) && FUNCTION_NAMES.contains(&run.text.as_str())
}

fn after_function_name(arg: &Arg, off: usize) -> bool {
    arg.iter().enumerate().any(|(i, node)| matches!(node, MNode::Run(run) if is_function_name(run)) && me::node_start(arg, i + 1) == off)
}

/// Runs of a linear-form equation are literal text.
fn set_literal(nodes: &mut Arg) {
    for node in nodes.iter_mut() {
        if let MNode::Run(run) = node {
            run.lit = true;
        }
    }
}

/// Letters that stand for a part of the equation in the text that is read: none of them means anything
/// to the reader, which takes each for a letter.
const LETTERS: std::ops::RangeInclusive<char> = '\u{F0000}'..='\u{FFFFD}';

/// The same for an operator, which ends an operand: relations hardly anyone writes.
const OPERATORS: [char; 20] = ['⋤', '⋥', '⋦', '⋧', '⋨', '⋩', '⋪', '⋫', '⋬', '⋭', '⊀', '⊁', '⋠', '⋡', '⊲', '⊳', '⊴', '⊵', '≏', '≎'];

/// Typed text in linear form, with a letter for every part that is not text typed in one format.
struct Written {
    text: String,
    parts: HashMap<char, Arg>,
    letters: Box<dyn Iterator<Item = char>>,
    operators: Box<dyn Iterator<Item = char>>,
    /// The format of the text that is written out; what comes out as text gets it again.
    format: MRun,
    latex: bool,
    /// More parts than there are letters: nothing is built.
    full: bool,
}

impl Written {
    fn new(arg: &Arg, latex: bool) -> Written {
        let used: std::collections::HashSet<char> =
            units(arg).into_iter().filter_map(|unit| if let Unit::Char(c, _) = unit { Some(c) } else { None }).collect();
        let free = used.clone();
        Written {
            text: String::new(),
            parts: HashMap::new(),
            letters: Box::new(LETTERS.filter(move |c| !free.contains(c))),
            operators: Box::new(OPERATORS.into_iter().filter(move |c| math_class(*c) == MClass::Rel && !used.contains(c))),
            format: MRun::default(),
            latex,
            full: false,
        }
    }

    fn put(&mut self, letter: Option<char>, part: Arg) {
        match letter {
            Some(letter) => {
                self.text.push(letter);
                self.parts.insert(letter, part);
            }
            None => self.full = true,
        }
    }

    fn stands_for(&mut self, part: Arg) {
        if !part.is_empty() {
            let letter = self.letters.next();
            self.put(letter, part);
        }
    }

    /// A structure. One that what follows may go into keeps its form: `x_1` takes a superscript, and
    /// brackets go when a fraction's line takes their place.
    fn node(&mut self, node: &MNode) {
        match node {
            MNode::Script { kind: kind @ (ScriptKind::Sub | ScriptKind::Sup), base, sub, sup } => {
                let (sign, script) = if *kind == ScriptKind::Sub { ('_', sub) } else { ('^', sup) };
                if !base.is_empty() && !script.is_empty() {
                    self.stands_for(base.clone());
                    self.text.push(sign);
                    return self.stands_for(script.clone());
                }
            }
            MNode::Delim { beg: Some('('), end: Some(')'), sep: None, grow: true, shp_match: false, elems } if !self.latex => {
                if let [inner] = elems.as_slice()
                    && !inner.is_empty()
                {
                    self.text.push('(');
                    self.stands_for(inner.clone());
                    return self.text.push(')');
                }
            }
            _ => {}
        }
        self.stands_for(vec![node.clone()]);
    }

    fn typed(&mut self, nodes: &[MNode]) {
        let plain = |run: &MRun| MRun { text: String::new(), ..run.clone() };
        let text = nodes.iter().rev().find_map(|node| if let MNode::Run(run) = node { Some(run).filter(|r| !r.nor && !r.lit) } else { None });
        self.format = text.filter(|run| !is_function_name(run)).map(plain).unwrap_or_default();
        let mut after_name = false;
        for node in nodes {
            let MNode::Run(run) = node else {
                self.apply(std::mem::take(&mut after_name));
                self.node(node);
                continue;
            };
            if run.text.starts_with(['^', '_', '┬', '┴']) {
                after_name = false;
            }
            self.apply(std::mem::take(&mut after_name));
            if is_function_name(run) && !self.latex {
                self.text.push_str(&run.text);
                after_name = true;
            } else if !run.nor && !run.lit && plain(run) == self.format {
                self.text.push_str(&run.text);
            } else {
                self.formatted(run);
            }
        }
    }

    /// A function's name applies to what follows it.
    fn apply(&mut self, after_name: bool) {
        if after_name {
            self.text.push('\u{2061}');
        }
    }

    /// Text in another format than the rest: its characters keep it, apart from those that build.
    fn formatted(&mut self, run: &MRun) {
        for c in run.text.chars() {
            let one = vec![MNode::Run(MRun { text: c.to_string(), ..run.clone() })];
            if ends_operand(c) && (run.nor || run.lit || !matches!(c, '&' | '@' | '#' | '▒' | '│' | '/' | '⁄' | '∕' | '¦' | '\u{2061}')) {
                let letter = self.operators.next();
                self.put(letter, one);
            } else if run.nor || run.lit || c.is_alphanumeric() {
                self.stands_for(one);
            } else {
                self.text.push(c);
            }
        }
    }

    /// What the text builds up to, if it builds anything.
    fn build(self) -> Option<Arg> {
        if self.full {
            return None;
        }
        let mut read = vec![MNode::Run(MRun::new(self.text.clone()))];
        me::build_up(&mut read, &MathPos::new(Vec::new(), self.text.chars().count()), self.latex)?;
        Some(self.put_back(read))
    }

    /// The parts in the places of the letters that stood for them, and the text in its format.
    fn put_back(&self, arg: Arg) -> Arg {
        let mut out = Vec::with_capacity(arg.len());
        for mut node in arg {
            let MNode::Run(run) = node else {
                for child in 0..me::child_count(&node) {
                    if let Some(arg) = me::child_mut(&mut node, child) {
                        *arg = self.put_back(std::mem::take(arg));
                    }
                }
                out.push(node);
                continue;
            };
            let name = is_function_name(&run);
            for c in run.text.chars() {
                if let Some(part) = self.parts.get(&c) {
                    out.extend(part.iter().cloned());
                    continue;
                }
                let text = MRun { text: c.to_string(), ..self.in_format(&run, name) };
                out.push(MNode::Run(text));
            }
        }
        merged(out)
    }

    fn in_format(&self, run: &MRun, name: bool) -> MRun {
        let format = &self.format;
        MRun {
            text: String::new(),
            sty: if name { Some(MSty::Plain) } else { run.sty.or(format.sty) },
            scr: if run.scr == Default::default() { format.scr } else { run.scr },
            size: run.size.or(format.size),
            color: run.color.clone().or_else(|| format.color.clone()),
            font: run.font.clone().or_else(|| format.font.clone()),
            ..run.clone()
        }
    }
}

/// Neighbouring runs of one format as one.
fn merged(mut arg: Arg) -> Arg {
    me::tidy(&mut arg);
    arg
}

/// A line break put in by hand is a member of the run after it, which the equation's own editing drops
/// when it merges runs. While a command works, each such run is told from its neighbours by its font's
/// name, and afterwards the break stands before the first of what became of the run.
fn mark_breaks(arg: &mut Arg) {
    let mut count = 0;
    each_run(arg, &mut |run| {
        if run.brk.is_some() {
            count += 1;
            run.font = Some(format!("{MARK}{count}{MARK}{}", run.font.as_ref().map(|font| format!("{MARK}{font}")).unwrap_or_default()));
        }
    });
}

const MARK: char = '\u{1}';

fn unmark_breaks(arg: &mut Arg) {
    let mut seen = std::collections::HashSet::new();
    each_run(arg, &mut |run| {
        let Some((mark, font)) = run.font.as_ref().and_then(|font| font.strip_prefix(MARK)?.split_once(MARK)) else { return };
        let (mark, font) = (mark.to_owned(), font.strip_prefix(MARK).map(str::to_owned));
        run.font = font;
        if !seen.insert(mark) {
            run.brk = None;
        }
    });
}

fn each_run(arg: &mut Arg, f: &mut dyn FnMut(&mut MRun)) {
    for node in arg.iter_mut() {
        if let MNode::Run(run) = node {
            f(run);
        }
        for child in 0..me::child_count(node) {
            if let Some(arg) = me::child_mut(node, child) {
                each_run(arg, f);
            }
        }
    }
}
