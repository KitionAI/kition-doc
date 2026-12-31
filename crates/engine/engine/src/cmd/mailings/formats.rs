//! The look that the codes of fields in the text of a letter ask for. A merge shows a value as the list has it, and its
//! answer names the fields for which that is not the look.

use std::collections::{BTreeSet, HashSet};

use kition_doc_doc::para::InlineObject;

use super::beside::{called, name, objects, of_recipient, shown_with};
use super::{argument, eval, has_column, mergefield_name, whole_code};
use crate::Session;

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum Look {
    Upper,
    Lower,
    /// A capital at the start, or at that of every word, and no other.
    First,
    Words,
    /// A number with so many decimals.
    Decimals(usize),
    /// One that no value is known to have.
    Other,
}

impl Look {
    fn is_in(&self, value: &str) -> bool {
        match self {
            Look::Upper => value.chars().all(|c| c.to_uppercase().eq([c])),
            Look::Lower => value.chars().all(|c| c.to_lowercase().eq([c])),
            Look::First => has_capitals(value, false),
            Look::Words => has_capitals(value, true),
            Look::Decimals(places) => has_decimals(value, *places),
            Look::Other => false,
        }
    }
}

/// Whether `value` has a capital at its start, or at that of `every` word, and no other. A mark may end a word or not:
/// with one it cannot be told.
fn has_capitals(value: &str, every: bool) -> bool {
    let mut starts = true;
    value.chars().all(|c| {
        if c.is_whitespace() {
            starts |= every;
            return true;
        }
        let start = std::mem::take(&mut starts);
        c.is_alphanumeric() && if start { c.to_uppercase().eq([c]) } else { !c.is_uppercase() }
    })
}

/// Whether `value` is a number with so many decimal `places`. One below zero has a minus before it.
fn has_decimals(value: &str, places: usize) -> bool {
    let value = value.strip_prefix('-').filter(|value| value.bytes().any(|b| matches!(b, b'1'..=b'9'))).unwrap_or(value);
    let (whole, part) = value.split_once('.').unwrap_or((value, ""));
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    (value.contains('.') == (places > 0) && part.len() == places && digits(part))
        && (whole == "0" || (!whole.is_empty() && !whole.starts_with('0') && digits(whole)))
}

/// What the switches of a code ask for, each look once, and the letters of these switches.
fn switches(code: &str) -> (BTreeSet<Look>, Vec<char>) {
    let (mut looks, mut letters) = (BTreeSet::new(), Vec::new());
    let has_column = name(code).eq_ignore_ascii_case("MERGEFIELD");
    let mut rest = code.trim().get(name(code).len()..).unwrap_or_default().trim_start();
    if has_column {
        rest = argument(rest).map_or("", |(_, tail)| tail);
    }
    while let Some(switch) = rest.strip_prefix('\\') {
        let letter = switch.chars().next().unwrap_or_default().to_ascii_lowercase();
        rest = switch.get(letter.len_utf8()..).unwrap_or_default().trim_start();
        if has_column && matches!(letter, 'm' | 'v') {
            continue;
        }
        // A switch may have no word. One whose word cannot be read asks for a look that no value is known to have.
        let bare = rest.is_empty() || rest.starts_with('\\');
        let (word, tail) = if bare { (String::new(), rest) } else { argument(rest).unwrap_or(("?".into(), "")) };
        rest = tail;
        let look = match (letter, word.to_ascii_uppercase().as_str()) {
            ('*', "MERGEFORMAT" | "ARABIC") => continue,
            ('*', "UPPER") => Look::Upper,
            ('*', "LOWER") => Look::Lower,
            ('*', "FIRSTCAP") => Look::First,
            ('*', "CAPS") => Look::Words,
            ('#', "0") => Look::Decimals(0),
            ('#', picture) => match picture.strip_prefix("0.") {
                Some(zeros) if !zeros.is_empty() && zeros.bytes().all(|b| b == b'0') => Look::Decimals(zeros.len()),
                _ => Look::Other,
            },
            // No text goes before the value, or after it.
            ('b' | 'f', "") if has_column => continue,
            // The language of an address or a greeting.
            ('l', _) if !has_column => continue,
            _ => Look::Other,
        };
        looks.insert(look);
        if !letters.contains(&letter) && (letter.is_ascii_alphanumeric() || matches!(letter, '*' | '#' | '@')) {
            letters.push(letter);
        }
    }
    if !rest.is_empty() {
        looks.insert(Look::Other);
    }
    (looks, letters)
}

/// Names up to three fields in the text that ask for a look which a value of `rows` has not, and counts the others. What
/// a page does not show is not among them, nor are the texts in a code.
pub(super) fn note(s: &Session, rows: &[usize]) -> Option<String> {
    let (mut read, mut named, mut first) = (HashSet::new(), HashSet::new(), Vec::new());
    let (boxes, _) = shown_with(&s.doc, &s.doc.body);
    let boxes = boxes.iter().filter_map(|id| s.doc.parts.get(id)).flat_map(|part| objects(&part.blocks));
    for (at, boxed) in objects(&s.doc.body).map(|at| (at, false)).chain(boxes.map(|at| (at, true))) {
        let InlineObject::Field { instr, code_fields, .. } = at.object else { continue };
        let Some(name) = of_recipient(instr).filter(|_| at.shows(&s.doc)) else { continue };
        let Some(code) = whole_code(instr, code_fields).filter(|code| !boxed || has_column(s, code)) else { continue };
        if read.contains(&code) {
            continue;
        }
        let (looks, letters) = switches(&code);
        // The names in an address that `\f` asks for may be all of it: they are missed where it is empty.
        let of_empty = name == "ADDRESSBLOCK" && letters.contains(&'f');
        let missing = |value: String| if value.is_empty() { of_empty } else { !looks.iter().all(|look| look.is_in(&value)) };
        if !looks.is_empty() && rows.iter().any(|&row| eval(s, &code, row).is_some_and(missing)) {
            let column = mergefield_name(&code).filter(|_| code_fields.is_empty());
            let field = letters.iter().fold(format!("{name}{}", called(column.as_deref())), |field, letter| format!("{field} \\{letter}"));
            if named.insert(field.clone()) && first.len() < 3 {
                first.push(field);
            }
        }
        read.insert(code);
    }
    let more = if named.len() > first.len() { format!(" and {} more", named.len() - first.len()) } else { String::new() };
    let said = || format!("Some fields ask for a format that the letters do not show: {}{more}. Check them in the letters.", first.join(", "));
    (!first.is_empty()).then(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However often a code asks for a look, a value is looked over once for it.
    #[test]
    fn a_look_is_asked_of_a_value_once() {
        let code = format!("MERGEFIELD Name {}", "\\* Upper ".repeat(100_000));
        assert!(switches(&code) == (BTreeSet::from([Look::Upper]), vec!['*']));
        let code = format!("{code} \\# 0.0 \\# 0.00 \\# 0.0 \\* MERGEFORMAT");
        assert!(switches(&code) == (BTreeSet::from([Look::Upper, Look::Decimals(1), Look::Decimals(2)]), vec!['*', '#']));
    }
}
