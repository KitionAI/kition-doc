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

/// The lists a drawing's new paragraphs are in, found one paragraph after another. A paragraph said
/// to be marked as it was stays in its list. One marked as the list before it goes on with that
/// list, as do its deeper levels; anything else starts a list, and so does a list after a paragraph
/// in none.
pub(super) struct Lists {
    before: Vec<Option<(Mark, u32)>>,
    /// The list that goes on at each level.
    open: [Option<List>; LEVELS],
    /// The lists to define: what each level a paragraph is on looks like.
    new: Vec<[Option<(Mark, Level)>; LEVELS]>,
    /// The paragraphs in a list: which, and its level.
    placed: Vec<(usize, List, u8)>,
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
        let same = self.before.get(i).and_then(Option::as_ref).filter(|(was, _)| *was == mark).map(|(_, num)| List::Held(*num));
        // The list open at this level, or the nearest one above.
        let goes_on = || self.open.iter().take(at + 1).rev().flatten().next().copied().filter(|list| self.takes(doc, *list, &mark, &level));
        let list = match same.or_else(goes_on) {
            Some(list) => list,
            None => {
                self.new.push(Default::default());
                List::New(self.new.len() - 1)
            }
        };
        if let List::New(k) = list
            && let Some(slot) = self.new.get_mut(k).and_then(|levels| levels.get_mut(at))
        {
            slot.get_or_insert((mark, level));
        }
        for (depth, open) in self.open.iter_mut().enumerate().skip(at) {
            *open = (depth == at).then_some(list);
        }
        self.placed.push((i, list, at as u8));
        Ok(())
    }

    /// Whether `list` marks a paragraph as `mark` asks, defined as `level`; a new list's level no
    /// paragraph is on yet can be made to.
    fn takes(&self, doc: &Document, list: List, mark: &Mark, level: &Level) -> bool {
        match list {
            List::New(k) => self
                .new
                .get(k)
                .and_then(|levels| levels.get(usize::from(mark.level)))
                .is_some_and(|slot| slot.as_ref().is_none_or(|(has, _)| has == mark)),
            List::Held(num) => doc.numbering.level(num, mark.level).is_some_and(|def| {
                let size = |level: &Level| level.chr.size.unwrap_or_default();
                bullet_of(&doc.numbering, NumRef { num, level: mark.level }, def).as_ref() == Some(&mark.bullet)
                    && def.chr.color == level.chr.color
                    && def.chr.size.is_some() == level.chr.size.is_some()
                    && (size(def) - size(level)).abs() <= 0.25
            }),
        }
    }

    /// Defines the new lists in `numbering` and answers the paragraphs that are in a list, each by
    /// its index.
    pub fn define(self, numbering: &mut Numbering) -> Vec<(usize, NumRef)> {
        let made: Vec<u32> = self
            .new
            .into_iter()
            .map(|marked| {
                let numbered = marked.iter().flatten().next().is_some_and(|(mark, _)| matches!(mark.bullet, Bullet::AutoNum { .. }));
                let rest = levels_for(if numbered { ListKind::Numbered } else { ListKind::Bullet });
                numbering.list_of(marked.into_iter().zip(rest).map(|(marked, rest)| marked.map_or(rest, |(_, level)| level)).collect())
            })
            .collect();
        let num = |list: List| match list {
            List::Held(num) => Some(num),
            List::New(k) => made.get(k).copied(),
        };
        self.placed.into_iter().filter_map(|(i, list, level)| Some((i, NumRef { num: num(list)?, level }))).collect()
    }
}
