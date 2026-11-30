//! Where words are in text written without spaces (Chinese, Japanese, Thai…): a replaceable word
//! breaker. The word queries of
//! [`crate::Paragraph`] (`word_at`, `word_start`, `word_end`: a double click, a double click held
//! and dragged, Alt+←/→, Alt+Backspace and Alt+Delete) find a stretch of word characters by the
//! character rules of [`crate::bidi::is_word_char`]; a stretch holding such script is then cut
//! where the breaker says its words begin and end. The breaker only answers where words are: it
//! never changes the document.
//!
//! No breaker is set by default: a stretch of Chinese with no space or punctuation stays one word
//! (the headless and native builds). The web build sets one on the browser's own dictionary
//! (`Intl.Segmenter`, in `bindings/wasm`). The breaker is per thread, so a test can set its own.

use std::cell::RefCell;
use std::rc::Rc;

/// Answers where the words of a stretch of text begin and end.
pub trait WordBreaker {
    /// The byte offsets inside `run` (a stretch of word characters holding script written without
    /// spaces, never empty) where a word begins or ends, not counting `0` and `run.len()`. Offsets
    /// that are not character boundaries inside `run` are ignored.
    fn breaks(&self, run: &str) -> Vec<usize>;
}

thread_local! {
    static BREAKER: RefCell<Option<Rc<dyn WordBreaker>>> = const { RefCell::new(None) };
}

/// Sets this thread's word breaker (`None`: one word per stretch, the default); answers the one
/// it replaces.
pub fn set_word_breaker(breaker: Option<Rc<dyn WordBreaker>>) -> Option<Rc<dyn WordBreaker>> {
    BREAKER.with(|cell| cell.replace(breaker))
}

/// Whether this thread has a word breaker set.
pub fn has_word_breaker() -> bool {
    BREAKER.with(|cell| cell.borrow().is_some())
}

/// A character of a script written without spaces between its words: the CJK ideographs,
/// hiragana and katakana, Thai, Lao, Khmer and Myanmar.
pub fn needs_dictionary(c: char) -> bool {
    matches!(u32::from(c),
        0x0E00..=0x0EFF // Thai, Lao
        | 0x1000..=0x109F // Myanmar
        | 0x1780..=0x17FF // Khmer
        | 0x3040..=0x30FF // hiragana, katakana
        | 0x31F0..=0x31FF // katakana phonetic extensions
        | 0x3400..=0x4DBF // CJK extension A
        | 0x4E00..=0x9FFF // CJK unified ideographs
        | 0xF900..=0xFAFF // CJK compatibility ideographs
        | 0xFF66..=0xFF9F // halfwidth katakana
        | 0x20000..=0x3134F // CJK extensions B-G
    )
}

/// The word boundaries strictly inside `text[a..b]` (a stretch of word characters), as byte
/// offsets in `text`, ascending: empty unless the stretch holds script written without spaces and
/// a breaker is set.
pub(crate) fn inner_breaks(text: &str, a: usize, b: usize) -> Vec<usize> {
    let Some(run) = text.get(a..b) else { return Vec::new() };
    if run.is_empty() || !run.chars().any(needs_dictionary) {
        return Vec::new();
    }
    let Some(breaker) = BREAKER.with(|cell| cell.borrow().clone()) else { return Vec::new() };
    let mut out: Vec<usize> =
        breaker.breaks(run).into_iter().filter(|&at| at > 0 && at < run.len() && run.is_char_boundary(at)).map(|at| a + at).collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharProps, Paragraph};

    /// A breaker that cuts after every `n` characters of a stretch.
    pub(crate) struct Every(pub usize);
    impl WordBreaker for Every {
        fn breaks(&self, run: &str) -> Vec<usize> {
            run.char_indices().map(|(i, _)| i).enumerate().filter(|(k, _)| *k > 0 && k % self.0 == 0).map(|(_, i)| i).collect()
        }
    }

    /// A breaker that answers nonsense: offsets inside characters, out of range, repeated.
    struct Hostile;
    impl WordBreaker for Hostile {
        fn breaks(&self, run: &str) -> Vec<usize> {
            vec![usize::MAX, run.len(), 0, 1, 2, 4, 4, run.len() + 9]
        }
    }

    /// Runs `f` with `breaker` set, putting back what was there.
    fn with<T>(breaker: Option<Rc<dyn WordBreaker>>, f: impl FnOnce() -> T) -> T {
        let was = set_word_breaker(breaker);
        let out = f();
        set_word_breaker(was);
        out
    }

    const PARK: &str = "我们一起去公园散步的时候很开心。";
    /// Byte offset of character `ch` of `text`.
    fn at(text: &str, ch: usize) -> usize {
        text.char_indices().nth(ch).map(|(i, _)| i).unwrap_or(text.len())
    }

    #[test]
    fn without_a_breaker_a_stretch_of_chinese_is_one_word() {
        with(None, || {
            let p = Paragraph::with_text(PARK, CharProps::default());
            assert_eq!(p.word_at(at(PARK, 5)), (0, at(PARK, 15)), "up to the full stop");
            assert_eq!(p.word_end(0), at(PARK, 15));
            assert_eq!(p.word_start(at(PARK, 15)), 0);
        });
    }

    #[test]
    fn a_breaker_cuts_the_stretch_into_words_for_every_word_query() {
        with(Some(Rc::new(Every(2))), || {
            let p = Paragraph::with_text(PARK, CharProps::default());
            // 我们|一起|去公|园散|步的|时候|很开|心 。
            assert_eq!(p.word_at(at(PARK, 4)), (at(PARK, 4), at(PARK, 6)), "a double click: the pair it is in");
            assert_eq!(p.word_at(at(PARK, 0)), (0, at(PARK, 2)));
            assert_eq!(p.word_at(at(PARK, 14)), (at(PARK, 14), at(PARK, 15)), "the last one alone before the stop");
            assert_eq!(p.word_at(at(PARK, 15)), (at(PARK, 14), at(PARK, 15)), "at the stop's left edge: the word before, as without a breaker");
            assert_eq!(p.word_end(0), at(PARK, 2), "Alt+Right: one word");
            assert_eq!(p.word_end(at(PARK, 2)), at(PARK, 4));
            assert_eq!(p.word_end(at(PARK, 3)), at(PARK, 4), "from inside a word to its end");
            assert_eq!(p.word_end(at(PARK, 14)), at(PARK, 15));
            assert_eq!(p.word_start(at(PARK, 4)), at(PARK, 2), "Alt+Left: one word");
            assert_eq!(p.word_start(at(PARK, 5)), at(PARK, 4), "from inside a word to its start");
            assert_eq!(p.word_start(at(PARK, 16)), at(PARK, 14), "back over the stop to the last word");
            // Latin words are never cut.
            let q = Paragraph::with_text("The quick  brown fox.", CharProps::default());
            assert_eq!(q.word_at(5), (4, 11));
            assert_eq!(q.word_end(0), 4);
            assert_eq!(q.word_start(10), 4);
        });
    }

    #[test]
    fn a_breaker_cuts_between_chinese_and_latin_only_where_it_says() {
        let text = "我用Kition写";
        with(Some(Rc::new(Every(1))), || {
            let p = Paragraph::with_text(text, CharProps::default());
            assert_eq!(p.word_at(at(text, 2)), (at(text, 2), at(text, 3)), "Every(1) cuts the Latin too, inside the stretch");
            assert_eq!(p.word_at(at(text, 1)), (at(text, 1), at(text, 2)));
        });
        with(None, || {
            let p = Paragraph::with_text(text, CharProps::default());
            assert_eq!(p.word_at(0), (0, text.len()), "no breaker: one word");
        });
    }

    #[test]
    fn a_hostile_breaker_never_cuts_inside_a_character() {
        with(Some(Rc::new(Hostile)), || {
            let p = Paragraph::with_text(PARK, CharProps::default());
            for off in 0..=PARK.len() {
                let (a, b) = p.word_at(off);
                assert!(PARK.is_char_boundary(a) && PARK.is_char_boundary(b) && a <= b, "{off}: {a}..{b}");
                assert!(PARK.is_char_boundary(p.word_start(off)) && PARK.is_char_boundary(p.word_end(off)));
            }
        });
    }

    #[test]
    fn a_chinese_sentence_ends_at_its_full_stop() {
        let text = "我们一起去公园。今天的天气很好！明天呢？好";
        let p = Paragraph::with_text(text, CharProps::default());
        assert_eq!(p.sentence_at(at(text, 2)), (0, at(text, 8)), "up to and with 。");
        assert_eq!(p.sentence_at(at(text, 10)), (at(text, 8), at(text, 16)), "！ ends one");
        assert_eq!(p.sentence_at(at(text, 17)), (at(text, 16), at(text, 20)), "？ ends one");
        assert_eq!(p.sentence_at(text.len()), (at(text, 20), text.len()));
    }
}
