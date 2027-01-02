//! The words of a cross-reference that says whether its place is above or below it (`REF … \p`), in the
//! language of the text it stands in.

use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Document, Paragraph, Pos};

/// Per language the word for a place above, and for one below. A tag with a script comes before its
/// language alone.
const WORDS: [(&str, &str, &str); 17] = [
    ("sr-latn", "iznad", "ispod"),
    ("sr", "изнад", "испод"),
    ("zh", "上方", "下方"),
    ("ja", "上", "下"),
    ("ko", "위", "아래"),
    ("es", "más arriba", "más abajo"),
    ("pt", "acima", "abaixo"),
    ("et", "ülal", "allpool"),
    ("uk", "вище", "нижче"),
    ("ru", "выше", "ниже"),
    ("de", "oben", "unten"),
    ("fr", "ci-dessus", "ci-dessous"),
    ("it", "sopra", "sotto"),
    ("nl", "hierboven", "hieronder"),
    ("pl", "powyżej", "poniżej"),
    ("cs", "výše", "níže"),
    ("en", "above", "below"),
];

/// Whether a field's code asks for above or below alone (`\p`): with a paragraph's number (`\n`, `\r`,
/// `\w`) the words stand after the number.
pub fn asks(instr: &str) -> bool {
    let has = |switch: &str| instr.split_whitespace().skip(2).any(|word| word.eq_ignore_ascii_case(switch));
    has("\\p") && !["\\n", "\\r", "\\w"].into_iter().any(has)
}

/// What a reference at `at`, its letters with `props`, says of a `target` before it or after it.
pub fn word(doc: &Document, at: &Pos, props: &CharProps, target: &Pos) -> &'static str {
    let language = doc.para_at(at).map_or_else(|| "en".into(), |para| language(doc, para, props));
    let named = |(tag, ..): &&(&str, &str, &str)| language.strip_prefix(tag).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'));
    let (_, above, below) = WORDS.iter().find(named).copied().unwrap_or(("en", "above", "below"));
    if target < at { above } else { below }
}

/// The language of a paragraph's text at letters with `props`, in lower case: a text in Chinese, Japanese
/// or Korean letters says so itself, as its runs mostly name a Latin language first.
fn language(doc: &Document, para: &Paragraph, props: &CharProps) -> String {
    let resolved = doc.styles.resolve_char(para.props.style.as_deref(), props);
    let text = || para.text.chars();
    let kana = text().filter(|c| matches!(c, '\u{3040}'..='\u{30FF}')).count();
    let hangul = text().filter(|c| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{AC00}'..='\u{D7AF}')).count();
    let han = text().filter(|c| matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{20000}'..='\u{2A6DF}')).count();
    let words = para.text.split(|c: char| !c.is_alphabetic()).filter(|word| word.chars().any(|c| c < '\u{1100}')).count();
    let east_asian = resolved.lang_ea.as_deref().unwrap_or("zh").to_ascii_lowercase();
    match (kana + hangul + han > words, kana, hangul) {
        (false, ..) => resolved.lang.as_deref().unwrap_or("en").to_ascii_lowercase(),
        (true, 0, 0) if ["zh", "ja", "ko"].iter().any(|tag| east_asian.starts_with(tag)) => east_asian,
        (true, 0, 0) => "zh".into(),
        (true, 1.., _) => "ja".into(),
        (true, 0, _) => "ko".into(),
    }
}
