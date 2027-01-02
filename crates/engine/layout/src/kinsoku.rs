//! Asian typography line-breaking rules (the paragraph's `kinsoku` and `word_wrap` flags), applied
//! on top of the Unicode line-break opportunities (UAX #14).
//!
//! - Kinsoku on (the default): no line starts with closing East Asian punctuation (、。，）」…)
//!   and none ends with opening punctuation (（「【…) or a currency sign, spaces after it or not. UAX #14 already forbids most of these
//!   breaks; the lists make sure of it for the standard Japanese/Chinese sets.
//! - Kinsoku off: a line may break between any two East Asian characters, punctuation included.
//! - Word wrap off: Latin words may break at any character.
//!
//! The rules about half-width marks a line may not start with are for paragraphs with East Asian
//! characters, and the extra breaks need letters on both sides, so text with no East Asian characters
//! breaks as UAX #14 says, but after the marks a line may not end with, unless word wrap is off.

use unicode_segmentation::UnicodeSegmentation;

/// East Asian characters a line may not start with: closing brackets and quotes, the
/// ideographic comma and full stop, fullwidth and halfwidth punctuation, the middle dot,
/// iteration and sound marks.
const NO_START: &str = "、。，．・：；？！゛゜ヽヾゝゞ々〻〉》」』】〕〗〙〛〞〟）］｝｠｡｣､･ﾞﾟ％￠";

/// East Asian characters a line may not end with: opening brackets and quotes, currency signs.
const NO_END: &str = "〈《「『【〔〖〘〚〝（［｛｟｢＄￡￥";

/// Half-width marks a line may not end with: opening brackets and quotes, currency signs.
const NO_END_HALF_WIDTH: &str = "([{“‘$£¥₩";

/// Half-width marks and symbols a line of East Asian text may not start with, whatever comes
/// before them (UAX #14 keeps the closing marks and `/` from it; `/` may start one after a space).
const NO_START_HALF_WIDTH: &str = "%>…·";

/// Half-width marks a line may start at, or start after, where an East Asian character is beside
/// them (UAX #14 keeps some of them with the text before or after).
const ALONE: &str = "\"'/|\\+-–";

/// Half-width marks a line may start after where an East Asian character follows.
const ENDS: &str = "!?";

/// What a closing quotation mark keeps on its line besides [`NO_START`] and [`NO_START_HALF_WIDTH`].
const NO_START_AFTER_QUOTE: &str = "”’—·.,!?)]}:; \u{3000}";

/// Whether `c` is East Asian text: CJK ideographs, kana, bopomofo, CJK punctuation, and
/// fullwidth/halfwidth forms (not spaces, not combining sound marks).
pub fn is_east_asian(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x2FFF          // radicals, ideographic description
        | 0x3001..=0x303F        // CJK symbols and punctuation (not the ideographic space)
        | 0x3040..=0x3098        // hiragana
        | 0x309B..=0x30FF        // sound marks, katakana
        | 0x3100..=0x312F        // bopomofo
        | 0x3190..=0x31FF        // kanbun, CJK strokes, katakana extensions
        | 0x3400..=0x4DBF        // CJK extension A
        | 0x4E00..=0x9FFF        // CJK unified ideographs
        | 0xF900..=0xFAFF        // compatibility ideographs
        | 0xFE30..=0xFE4F        // CJK compatibility forms
        | 0xFF01..=0xFFEF        // fullwidth and halfwidth forms
        | 0x20000..=0x3FFFF) // supplementary ideographs
}

/// Where a line of `text` may end (byte offsets: the next starts there) by the Unicode rules, except
/// that words of Latin text stay whole: "and/or", a web address, "a?b", "a-b", "a|b". They part after a
/// dash, and not before it. The last is the end of the text.
pub fn opportunities(text: &str) -> Vec<usize> {
    let inside = |i: usize| {
        let (Some(before), Some(after)) = (text.get(..i).and_then(|t| t.chars().next_back()), text.get(i..).and_then(|t| t.chars().next())) else {
            return false;
        };
        let latin = |c: char| c.is_alphanumeric() && !is_east_asian(c);
        match before {
            '/' => after.is_alphanumeric() || after == '@',
            '?' | '!' | '-' => after.is_alphanumeric(),
            '|' | '}' | '…' | '\u{2010}' => latin(after),
            _ => after == '—' && latin(before),
        }
    };
    unicode_linebreak::linebreaks(text).map(|(i, _)| i).filter(|i| !inside(*i)).collect()
}

/// Adjust the break opportunities `opps` (byte offsets into `text`: a line may start there) for
/// the paragraph's kinsoku and word-wrap settings. The result is sorted and has no duplicates.
pub fn apply(text: &str, opps: &mut Vec<usize>, kinsoku: bool, word_wrap: bool) {
    let next_char = |i: usize| text.get(i..).and_then(|t| t.chars().next());
    let prev_char = |i: usize| text.get(..i).and_then(|t| t.chars().next_back());
    if kinsoku {
        // What may not end a line holds on to what comes after the spaces behind it too.
        let held = |i: usize| {
            let Some(t) = text.get(..i).map(|t| t.trim_end_matches(' ')) else { return false };
            let mut back = t.chars().rev();
            let Some(c) = back.next() else { return false };
            // „Wort“ ends with the mark others open with: one right after a word or its full stop closes.
            let closes =
                matches!(c, '“' | '‘') && back.next().is_some_and(|b| !b.is_whitespace() && !is_east_asian(b) && !NO_END_HALF_WIDTH.contains(b));
            !closes && (NO_END.contains(c) || NO_END_HALF_WIDTH.contains(c))
        };
        opps.retain(|&i| !next_char(i).is_some_and(|c| NO_START.contains(c)) && !held(i));
        if text.chars().any(is_east_asian) {
            opps.retain(|&i| !next_char(i).is_some_and(|c| NO_START_HALF_WIDTH.contains(c)));
            // A middle dot keeps the names it joins on one line.
            let joined = |i: usize| text.get(..i).and_then(|t| t.strip_suffix('·')).and_then(|t| t.chars().next_back()).is_some_and(is_east_asian);
            opps.retain(|&i| !joined(i));
            opps.extend(text.match_indices(" /").map(|(i, _)| i + 1));
            // A half-width mark between words of Latin text stands on its own beside an East Asian
            // character: a line may start at it and after it; only after an exclamation or question mark.
            for (i, c) in text.char_indices().filter(|(_, c)| ALONE.contains(*c) || ENDS.contains(*c)) {
                if ALONE.contains(c) && prev_char(i).is_some_and(|c| is_east_asian(c) && !NO_END.contains(c)) {
                    opps.push(i);
                }
                let after = i + c.len_utf8();
                if next_char(after).is_some_and(|c| is_east_asian(c) && !NO_START.contains(c)) {
                    opps.push(after);
                }
            }
            // UAX #14 keeps quotation marks with the text on both sides, not knowing which way they
            // face. Here a line may start at an opening one and after a closing one, except between
            // two opening or two closing marks and inside a Latin word (an apostrophe).
            let (starts, ends) = (|c: char| matches!(c, '“' | '‘'), |c: char| matches!(c, '”' | '’'));
            opps.extend(text.char_indices().skip(1).map(|(i, _)| i).filter(|&i| {
                let (Some(before), Some(after)) = (prev_char(i), next_char(i)) else { return false };
                let next = text.get(i..).and_then(|t| t.chars().nth(1));
                let last = text.get(..i).and_then(|t| t.chars().rev().nth(1));
                let latin = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
                let in_word = starts(after) && latin(Some(before)) && latin(next) || ends(before) && latin(last) && latin(Some(after));
                !in_word
                    && (starts(after) && !starts(before) && !NO_END.contains(before) && !"([{".contains(before)
                        || ends(before) && !NO_START.contains(after) && !NO_START_HALF_WIDTH.contains(after) && !NO_START_AFTER_QUOTE.contains(after))
            }));
        }
    } else {
        // Between any two East Asian characters.
        for (i, c) in text.char_indices().skip(1) {
            if is_east_asian(c) && prev_char(i).is_some_and(is_east_asian) {
                opps.push(i);
            }
        }
    }
    if !word_wrap {
        // Between any two letters or digits that are not East Asian (whole graphemes, so accents
        // stay with their letters).
        let latin = |g: &str| g.chars().next().is_some_and(|c| c.is_alphanumeric() && !is_east_asian(c));
        let mut prev: Option<&str> = None;
        for (i, g) in text.grapheme_indices(true) {
            if prev.is_some_and(latin) && latin(g) {
                opps.push(i);
            }
            prev = Some(g);
        }
    }
    opps.sort_unstable();
    opps.dedup();
}

#[cfg(test)]
mod tests {
    use super::{apply, opportunities};

    /// Where a line may start, as the text from there to the next opportunity.
    fn breaks(text: &str, kinsoku: bool, word_wrap: bool) -> Vec<String> {
        let mut opps: Vec<usize> = unicode_linebreak::linebreaks(text).map(|(i, _)| i).filter(|&i| i < text.len()).collect();
        apply(text, &mut opps, kinsoku, word_wrap);
        opps.iter().map(|&i| text.get(i..).and_then(|t| t.chars().next()).map(String::from).unwrap_or_default()).collect()
    }

    #[test]
    fn kinsoku_and_word_wrap_break_opportunities() {
        let ja = "日本語、「漢字」。テスト";
        let on = breaks(ja, true, true);
        for c in ["、", "」", "。", "漢"] {
            assert!(!on.iter().any(|s| s == c), "kinsoku: no line starts with {c}: {on:?}");
        }
        assert!(on.iter().any(|s| s == "「"), "a line may start at an opening bracket: {on:?}");
        assert!(on.iter().any(|s| s == "テ"), "{on:?}");
        let off = breaks(ja, false, true);
        for c in ["、", "」", "。", "漢"] {
            assert!(off.iter().any(|s| s == c), "kinsoku off: a line may start with {c}: {off:?}");
        }
        // Latin text: unchanged by kinsoku, broken anywhere without word wrap.
        let en = "Hello wonderful (world), 50%.";
        assert_eq!(breaks(en, true, true), breaks(en, false, true));
        assert_eq!(breaks(en, true, true), ["w", "(", "5"]);
        let any = breaks("Hello café", true, false);
        assert_eq!(any, ["e", "l", "l", "o", "c", "a", "f", "é"]);
    }

    #[test]
    fn half_width_marks_after_a_space_start_a_line_or_not() {
        let mixed = "\u{4e00} a %b >c …d /e -f";
        assert_eq!(breaks(mixed, true, true), ["a", "d", "/", "e", "-", "f"]);
        assert_eq!(breaks("\u{4e00}a%%b", true, true), ["a"]);
        // Text with no East Asian characters keeps the Unicode rules.
        assert_eq!(breaks("a %b >c", true, true), ["%", ">"]);
    }

    #[test]
    fn half_width_marks_beside_east_asian_text_part_from_it() {
        for mark in ["\"", "'", "/", "|", "\\", "+", "-", "\u{2013}"] {
            assert_eq!(breaks(&format!("\u{4e00}{mark}\u{4e8c}"), true, true), [mark, "\u{4e8c}"], "{mark}");
            // Not after a bracket that opens there, nor before one that closes there.
            assert_eq!(breaks(&format!("（{mark}）"), true, true), Vec::<String>::new(), "{mark}");
        }
        for mark in ["!", "?"] {
            assert_eq!(breaks(&format!("\u{4e00}{mark}\u{4e8c}"), true, true), ["\u{4e8c}"], "{mark}");
        }
        assert_eq!(breaks("\u{4e00}·\u{4e8c}\u{4e09}", true, true), ["\u{4e09}"]);
        // Text with no East Asian characters keeps the Unicode rules.
        assert_eq!(breaks("a\"b+c", true, true), Vec::<String>::new());
    }

    #[test]
    fn a_line_starts_at_an_opening_quote_and_after_a_closing_one() {
        assert_eq!(breaks("\u{4e00}：“\u{4e8c}”\u{4e00}‘\u{4e8c}’（\u{4e8c}", true, true), ["“", "\u{4e00}", "‘", "（"]);
        assert_eq!(breaks("\u{4e00}a“\u{4e8c}”1”“\u{4e8c}", true, true), ["a", "“", "1", "“"]);
        // Not between a bracket and the quote it opens with, nor before what closes a quote.
        assert_eq!(breaks("\u{4e00}（“\u{4e8c}”）《‘\u{4e8c}’》。“‘\u{4e8c}’”，\u{4e00}", true, true), ["（", "《", "“", "\u{4e00}"]);
        assert_eq!(breaks("“\u{4e8c}”——“\u{4e8c}”……\u{4e00}", true, true), ["“", "\u{4e00}"]);
        // An apostrophe and a quote inside a Latin word stay there, and Latin text keeps the
        // Unicode rules.
        assert_eq!(breaks("\u{4e00} don’t say“so”now", true, true), ["d", "s"]);
        assert_eq!(breaks("say“so”now", true, true), Vec::<String>::new());
    }

    /// The pieces of `text` a line may end after.
    fn pieces(text: &str) -> Vec<&str> {
        let mut found = opportunities(text);
        apply(text, &mut found, true, true);
        let mut from = 0;
        found.iter().map(|&i| text.get(std::mem::replace(&mut from, i)..i).unwrap_or_default()).collect()
    }

    #[test]
    fn a_word_parts_after_a_dash_and_nowhere_else() {
        assert_eq!(pieces("a–b c—d"), ["a–", "b ", "c—", "d"]);
        for whole in ["and/or", "x.aspx?sid=75", "hello!world", "a|b", "{a}b", "a…b", "a\u{2010}b", "a\u{2011}b", "a+b", "a=b", "a@b.com"] {
            assert_eq!(pieces(whole), [whole]);
        }
    }

    #[test]
    fn a_line_may_end_after_the_quotation_mark_that_closes_a_word() {
        // German and Czech close with the mark others open with.
        assert_eq!(pieces("das „Wort“ und"), ["das ", "„Wort“ ", "und"]);
        assert_eq!(pieces("er kam.“ Und ‚so‘ fort"), ["er ", "kam.“ ", "Und ", "‚so‘ ", "fort"]);
        // After a space, a bracket or Chinese text it opens.
        for held in ["“ b", "(“ b", "‘ b"] {
            assert_eq!(pieces(&format!("a {held}")), ["a ", held], "{held}");
        }
        assert_eq!(pieces("\u{4e00}“ b").last(), Some(&"“ b"));
    }

    #[test]
    fn an_opening_mark_or_a_currency_sign_holds_what_follows_its_spaces() {
        for mark in ["$", "£", "¥", "₩", "US$", "(", "[", "{", "“", "‘", "＄", "￥", "￡", "〈"] {
            let held = format!("{mark}   1,234 ");
            assert_eq!(pieces(&format!("a {held}b")), ["a ", &held, "b"], "{mark}");
        }
        for mark in ["€", "¢", "%", "#", "@", "&", "+", "a"] {
            assert_eq!(pieces(&format!("{mark}   1,234")), [&format!("{mark}   "), "1,234"], "{mark}");
        }
    }
}
