//! The lists of a drawing's text. The shared text describes a list paragraph by paragraph: its
//! `bullet`, `level`, `bulletColor` and `bulletSize` (`office.Paragraph`). A document's paragraphs
//! name a list instead, whose definition says how each of nine levels is marked and numbered. This
//! reads the one from the other, and finds or defines the list a described paragraph is in.

use kition_doc_doc::numbering::{Level, levels_for};
use kition_doc_doc::props::NumRef;
use kition_doc_doc::section::NumFormat;
use kition_doc_doc::{Document, ListKind, Numbering, Paragraph, StyleSheet};
use kition_kdm::color::Color;
use kition_office_core::model as dm;
use kition_office_core::ops::DrawingError;
use kition_office_core::stored::{Bullet, described_colour, stored_colour};

const LEVELS: usize = 9;

/// The shared numbering styles a document has the numerals of: the number's format, and what
/// stands before and after it.
const NUMBERED: [(&str, NumFormat, &str, &str); 19] = [
    ("arabicPeriod", NumFormat::Decimal, "", "."),
    ("arabicParenRight", NumFormat::Decimal, "", ")"),
    ("arabicParenBoth", NumFormat::Decimal, "(", ")"),
    ("arabicPlain", NumFormat::Decimal, "", ""),
    ("lowerLetterPeriod", NumFormat::LowerLetter, "", "."),
    ("lowerLetterParenRight", NumFormat::LowerLetter, "", ")"),
    ("lowerLetterParenBoth", NumFormat::LowerLetter, "(", ")"),
    ("upperLetterPeriod", NumFormat::UpperLetter, "", "."),
    ("upperLetterParenRight", NumFormat::UpperLetter, "", ")"),
    ("upperLetterParenBoth", NumFormat::UpperLetter, "(", ")"),
    ("lowerRomanPeriod", NumFormat::LowerRoman, "", "."),
    ("lowerRomanParenRight", NumFormat::LowerRoman, "", ")"),
    ("lowerRomanParenBoth", NumFormat::LowerRoman, "(", ")"),
    ("upperRomanPeriod", NumFormat::UpperRoman, "", "."),
    ("upperRomanParenRight", NumFormat::UpperRoman, "", ")"),
    ("upperRomanParenBoth", NumFormat::UpperRoman, "(", ")"),
    ("circledNumberDoubleBytePlain", NumFormat::DecimalEnclosedCircle, "", ""),
    ("simplifiedChinesePeriod", NumFormat::ChineseCounting, "", "."),
    ("simplifiedChinesePlain", NumFormat::ChineseCounting, "", ""),
];

/// The formats a file has two names for, by one of them.
fn numerals(format: NumFormat) -> NumFormat {
    match format {
        NumFormat::ChineseCountingThousand => NumFormat::ChineseCounting,
        NumFormat::DecimalEnclosedCircleChinese => NumFormat::DecimalEnclosedCircle,
        other => other,
    }
}

/// What the shared text says of the list a paragraph is in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    pub bullet: Bullet,
    pub level: u8,
    pub color: Option<Color>,
    pub size: Option<f64>,
}

impl Mark {
    /// Of the list `p` is in. `None` when it is in none, and when the shared text has no word for
    /// its numbers (`1.1`, a comma after the number).
    pub fn of(doc: &Document, p: &Paragraph) -> Option<Mark> {
        let n = p.props.numbering.filter(|n| n.num != 0)?;
        let def = doc.numbering.level(n.num, n.level)?;
        Some(Mark {
            bullet: bullet_of(&doc.numbering, n, def)?,
            level: n.level,
            color: def.chr.color.as_ref().and_then(|color| described_colour(color).ok()),
            size: def.chr.size.map(|size| (f64::from(size / text_size(&doc.styles, p)) * 1000.0).round() / 1000.0),
        })
    }

    /// Of a described paragraph. A level, a colour or a size with no bullet is a mistake: it would
    /// be lost.
    fn asked(p: &dm::Paragraph) -> Result<Option<Mark>, DrawingError> {
        let bullet = match &p.bullet {
            Some(Bullet::None) => return Ok(None),
            Some(bullet) => bullet.clone(),
            None => {
                let given = [
                    ("level", p.level.is_some_and(|level| level > 0)),
                    ("bulletColor", p.bullet_color.is_some()),
                    ("bulletSize", p.bullet_size.is_some()),
                ];
                return match given.iter().find(|(_, given)| *given) {
                    Some((member, _)) => Err(DrawingError::unsupported(
                        &format!("text.{member}"),
                        format!(
                            "`{member}` is a list's: give the paragraph its `bullet` too, {{\"kind\": \"character\", \"character\": \"\u{2022}\"}} or {{\"kind\": \"numbered\", \"scheme\": \"arabicPeriod\"}}"
                        ),
                    )),
                    None => Ok(None),
                };
            }
        };
        let color = p.bullet_color.as_ref().map(stored_colour).transpose().map_err(|e| DrawingError::unsupported("text.bulletColor", &e.0))?;
        Ok(Some(Mark { bullet, level: p.level.unwrap_or(0).min(LEVELS as u8 - 1), color, size: p.bullet_size }))
    }

    /// The level of a list that marks its paragraphs so, over text of `size` points.
    fn definition(&self, size: f32) -> Result<Level, DrawingError> {
        let mut level = match &self.bullet {
            Bullet::Char { char } => {
                let mut chars = char.chars();
                let one = chars.next().filter(|c| chars.next().is_none() && *c != kition_doc_doc::para::OBJ && !c.is_whitespace() && !c.is_control());
                let Some(c) = one else {
                    return Err(DrawingError::unsupported("text.bullet", format!("a document's bullet is one visible character, not {char:?}")));
                };
                levels_for(ListKind::BulletChar(c)).into_iter().next().unwrap_or_default()
            }
            Bullet::AutoNum { scheme, start_at } => {
                let Some((_, format, before, after)) = NUMBERED.iter().find(|(word, ..)| word == scheme) else {
                    let words: Vec<&str> = NUMBERED.iter().map(|(word, ..)| *word).collect();
                    return Err(DrawingError::unsupported(
                        "text.bullet",
                        format!("a document has no numbers in the style `{scheme}`: the ones it has are {}", words.join(", ")),
                    ));
                };
                Level { start: *start_at, format: *format, text: format!("{before}%{}{after}", self.level + 1), ..Level::default() }
            }
            Bullet::None | Bullet::Picture { .. } => {
                return Err(DrawingError::unsupported("text.bullet", "a document's list is marked by a character or a number, not a picture"));
            }
        };
        level.indent = 36.0 * (f32::from(self.level) + 1.0);
        level.chr.color.clone_from(&self.color);
        level.chr.size = self.size.map(|factor| (f64::from(size) * factor) as f32);
        Ok(level)
    }
}

/// The bullet or the number of the level `n` names, defined as `def`.
fn bullet_of(numbering: &Numbering, n: NumRef, def: &Level) -> Option<Bullet> {
    if def.format == NumFormat::Bullet {
        // A symbol font's own code as the character it draws.
        let font = def.chr.font.as_deref().unwrap_or_default();
        let char: String = def.text.chars().map(|c| kition_doc_fonts::word::symbol_font_char(font, c).unwrap_or(c)).collect();
        return (!char.is_empty()).then_some(Bullet::Char { char });
    }
    let (scheme, ..) = NUMBERED
        .iter()
        .find(|(_, format, before, after)| *format == numerals(def.format) && def.text == format!("{before}%{}{after}", n.level + 1))?;
    let own = numbering.num(n.num).and_then(|num| num.start_overrides.iter().find(|(level, _)| *level == n.level));
    Some(Bullet::AutoNum { scheme: (*scheme).to_owned(), start_at: own.map_or(def.start, |(_, start)| *start) })
}

/// The size of a paragraph's text, points: its first run's.
fn text_size(styles: &StyleSheet, p: &Paragraph) -> f32 {
    let props = p.runs.first().map_or(&p.mark, |run| &run.props);
    styles.resolve_char(p.props.style.as_deref(), props).size.max(1.0)
}

/// A list of the new text: one the document has, or one to define.
#[derive(Clone, Copy, Debug, PartialEq)]
enum List {
    Held(u32),
    New(usize),
}

/// A list to define.
struct Made {
    /// The list it counts with. A document's list gives the size of its mark in points, so a
    /// paragraph marked as the one before it in another size, or over text of another size, is in a
    /// list of its own, and its number is still the next. `None` for a list that counts alone.
    with: Option<List>,
    /// What each level a paragraph is on looks like.
    levels: [Option<(Mark, Level)>; LEVELS],
}

/// The lists a drawing's new paragraphs are in, found one paragraph after another. A paragraph said
/// to be marked as it was stays in its list. One marked as the list before it goes on with that
/// list, as do its deeper levels; anything else starts a list, and so does a list after a paragraph
/// in none.
pub(super) struct Lists {
    before: Vec<Option<(Mark, u32)>>,
    /// The list that goes on at each level.
    open: [Option<List>; LEVELS],
    new: Vec<Made>,
    /// The paragraphs in a list: which list, and how the paragraph is marked.
    placed: Vec<(usize, List, Mark)>,
}

impl Lists {
    /// For the text that takes the place of `story`'s.
    pub fn after(doc: &Document, story: Option<u32>) -> Lists {
        let blocks = story.and_then(|id| doc.parts.get(&id)).map(|part| &part.blocks);
        let marked = |p: &Paragraph| Some((Mark::of(doc, p)?, p.props.numbering?.num));
        let before = blocks.into_iter().flatten().filter_map(|block| block.as_para()).map(marked).collect();
        Lists { before, open: [None; LEVELS], new: Vec::new(), placed: Vec::new() }
    }

    /// Finds the list of paragraph `i`, described as `p` and written as `para`.
    pub fn place(&mut self, doc: &Document, i: usize, p: &dm::Paragraph, para: &Paragraph) -> Result<(), DrawingError> {
        let Some(mark) = Mark::asked(p)? else {
            self.open = [None; LEVELS];
            return Ok(());
        };
        let level = mark.definition(text_size(&doc.styles, para))?;
        let at = usize::from(mark.level);
        let list = self.find(doc, i, &mark, &level).unwrap_or_else(|| self.define_later(None));
        if let List::New(k) = list
            && let Some(slot) = self.new.get_mut(k).and_then(|made| made.levels.get_mut(at))
        {
            slot.get_or_insert_with(|| (mark.clone(), level));
        }
        for (depth, open) in self.open.iter_mut().enumerate().skip(at) {
            *open = (depth == at).then_some(list);
        }
        self.placed.push((i, list, mark));
        Ok(())
    }

    /// The list paragraph `i` goes on in; `None` when it starts one.
    fn find(&mut self, doc: &Document, i: usize, mark: &Mark, level: &Level) -> Option<List> {
        // The list open at this level, or the nearest one above.
        let open = self.open.iter().take(usize::from(mark.level) + 1).rev().flatten().next().copied();
        let Some(num) = self.before.get(i).and_then(Option::as_ref).filter(|(was, _)| was == mark).map(|(_, num)| *num) else {
            let list = open?;
            return self.goes_on(doc, list, mark, level, self.marked_alike(doc, list, mark));
        };
        // It is marked as it was, and stays in its list while that has the size its text asks for.
        let its_own = doc.numbering.level(num, mark.level).is_some_and(|def| same_size(def, level)).then_some(List::Held(num));
        // Whether a paragraph in another list has a number before this one's. A list with a start of
        // its own counts from there.
        let starts = doc.numbering.num(num).is_some_and(|num| num.start_overrides.iter().any(|(level, _)| *level == mark.level));
        let counted = |list: List| if starts { list == List::Held(num) } else { self.count_together(doc, list, List::Held(num)) };
        if !self.before.iter().take(i).flatten().any(|(_, num)| counted(List::Held(*num))) {
            return its_own;
        }
        if self.placed.iter().any(|(_, list, _)| counted(*list)) {
            return its_own.or_else(|| self.goes_on(doc, List::Held(num), mark, level, true));
        }
        // The paragraphs before it left that list: it follows them when they are still marked alike.
        open.filter(|list| self.marked_alike(doc, *list, mark)).and_then(|list| self.goes_on(doc, list, mark, level, true)).or(its_own)
    }

    /// The list that counts with `list` and looks as `level`: one there is, or, for a paragraph marked
    /// `alike`, one to define.
    fn goes_on(&mut self, doc: &Document, list: List, mark: &Mark, level: &Level, alike: bool) -> Option<List> {
        let counted = self.placed.iter().rev().map(|(_, other, _)| *other).filter(|other| self.count_together(doc, *other, list));
        let there = std::iter::once(list).chain(counted).find(|list| self.looks(doc, *list, mark, level));
        there.or_else(|| alike.then(|| self.define_later(Some(self.counted_by(list)))))
    }

    /// Whether the last paragraph on this level that counts with `list` is marked so, in any size.
    fn marked_alike(&self, doc: &Document, list: List, mark: &Mark) -> bool {
        let on_level = |(_, other, m): &&(usize, List, Mark)| m.level == mark.level && self.count_together(doc, *other, list);
        self.placed.iter().rev().find(on_level).is_some_and(|(_, _, last)| last.bullet == mark.bullet && last.color == mark.color)
    }

    fn define_later(&mut self, with: Option<List>) -> List {
        self.new.push(Made { with, levels: Default::default() });
        List::New(self.new.len() - 1)
    }

    /// The list `list` counts with; itself when it counts alone.
    fn counted_by(&self, list: List) -> List {
        match list {
            List::New(k) => self.new.get(k).and_then(|made| made.with).unwrap_or(list),
            List::Held(_) => list,
        }
    }

    /// Whether a paragraph in one list is counted in the other: lists of one definition are.
    fn count_together(&self, doc: &Document, a: List, b: List) -> bool {
        match (self.counted_by(a), self.counted_by(b)) {
            (List::Held(a), List::Held(b)) => {
                let definition = |num: u32| doc.numbering.num(num).map(|num| num.abstract_id);
                a == b || definition(a).is_some_and(|id| definition(b) == Some(id))
            }
            (a, b) => a == b,
        }
    }

    /// Whether `list` marks a paragraph as `mark` asks, defined as `level`; the level of a list that
    /// counts alone can be made to while no paragraph is on it.
    fn looks(&self, doc: &Document, list: List, mark: &Mark, level: &Level) -> bool {
        match list {
            List::New(k) => self.new.get(k).is_some_and(|made| match made.levels.get(usize::from(mark.level)).and_then(Option::as_ref) {
                Some((has, def)) => has.bullet == mark.bullet && def.chr.color == level.chr.color && same_size(def, level),
                None => made.with.is_none(),
            }),
            List::Held(num) => doc.numbering.level(num, mark.level).is_some_and(|def| {
                bullet_of(&doc.numbering, NumRef { num, level: mark.level }, def).as_ref() == Some(&mark.bullet)
                    && def.chr.color == level.chr.color
                    && same_size(def, level)
            }),
        }
    }

    /// Defines the new lists in `numbering` and answers the paragraphs that are in a list, each by
    /// its index.
    pub fn define(self, numbering: &mut Numbering) -> Vec<(usize, NumRef)> {
        let mut made: Vec<u32> = Vec::new();
        let num = |made: &[u32], list: List| match list {
            List::Held(num) => Some(num),
            List::New(k) => made.get(k).copied(),
        };
        // One that counts with another comes after it.
        for Made { with, levels } in self.new {
            let own = with.and_then(|list| {
                let (at, (_, level)) = levels.iter().enumerate().find_map(|(at, level)| Some((at, level.as_ref()?)))?;
                numbering.with_level(num(&made, list)?, at as u8, level.clone())
            });
            made.push(own.unwrap_or_else(|| {
                let numbered = levels.iter().flatten().next().is_some_and(|(mark, _)| matches!(mark.bullet, Bullet::AutoNum { .. }));
                let rest = levels_for(if numbered { ListKind::Numbered } else { ListKind::Bullet });
                numbering.list_of(levels.into_iter().zip(rest).map(|(marked, rest)| marked.map_or(rest, |(_, level)| level)).collect())
            }));
        }
        self.placed.into_iter().filter_map(|(i, list, mark)| Some((i, NumRef { num: num(&made, list)?, level: mark.level }))).collect()
    }
}

/// Whether two levels' marks have one size in a file, which keeps it in half points.
fn same_size(a: &Level, b: &Level) -> bool {
    let half_points = |level: &Level| level.chr.size.map(kition_doc_geom::to_half_points);
    half_points(a) == half_points(b)
}
