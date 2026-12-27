//! Text that is not Unicode: which encoding a file of plain text or a web page is in. A page says
//! so (`charset=`); a text file does not, so its bytes are read as each of the East Asian
//! encodings text files are commonly in, and the one that reads as that language is taken. What
//! reads as none is Windows-1252. The bytes of a few characters may be text in more than one: such a
//! file is in GB 18030 where it reads as that, and in Windows-1252 where Western text has them too.

use encoding_rs::{BIG5, Encoding, GB18030, SHIFT_JIS, UTF_8, WINDOWS_1252};

use crate::txt::cp1252;

/// How much of a file its encoding is told by.
const SAMPLE: usize = 64 * 1024;

/// How much of a page its `charset` is looked for in.
const HEAD: usize = 2048;

/// `b`, which is not UTF-8, decoded.
pub fn decode(b: &[u8]) -> String {
    decode_as(b, told(b.get(..SAMPLE).unwrap_or(b)))
}

/// The encoding `b` is in.
fn told(b: &[u8]) -> &'static Encoding {
    let mut best = (0.5, WINDOWS_1252);
    for encoding in [GB18030, BIG5, SHIFT_JIS] {
        let share = reads_as(b, encoding, false);
        if share > best.0 {
            best = (share, encoding);
        }
    }
    // Chinese characters beside Latin words, which read as none of them.
    if best.1 == WINDOWS_1252 && reads_as(b, BIG5, true) > 0.5 { BIG5 } else { best.1 }
}

/// `b` decoded as `encoding`, without a byte order mark.
pub fn decode_as(b: &[u8], encoding: &'static Encoding) -> String {
    if encoding == WINDOWS_1252 {
        return b.iter().map(|c| cp1252(*c)).collect();
    }
    encoding.decode_without_bom_handling(b).0.into_owned()
}

/// The encoding other than UTF-8 a web page declares in its first 2 KB (`<meta charset="gbk">`, or
/// the `content` of its `Content-Type`). One that could not have been read there (UTF-16) is none.
pub fn declared(b: &[u8]) -> Option<&'static Encoding> {
    let head = String::from_utf8_lossy(b.get(..HEAD).unwrap_or(b)).to_ascii_lowercase();
    head.match_indices("charset")
        .find_map(|(at, word)| {
            let value = head.get(at + word.len()..)?.trim_start().strip_prefix('=')?.trim_start().trim_start_matches(['"', '\'']);
            let end = value.find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | ':' | '.')).unwrap_or(value.len());
            Encoding::for_label(value.get(..end)?.as_bytes())
        })
        .filter(|encoding| encoding.is_ascii_compatible() && *encoding != UTF_8)
}

/// Which share of the bytes above ASCII in `b` are characters `encoding`'s language is written in:
/// the commonly used ideographs (each standard lists them first, in one range of lead bytes), the
/// punctuation, kana. Text of another encoding falls on unassigned pairs and rare characters.
/// A pair Western text has as well ([`is_sign`]) with no other beside it is left out of the count.
///
/// One alone beside an ASCII letter is taken for accented letters. `mixed`: not one that begins as the
/// most usual Chinese characters do in Big5, where Western text has a sign (`¤`, `¦`, `¬`); but then
/// some pair has to be one that no Western text has ([`is_western`]), or nothing is told by them.
///
/// In Big5 one pair alone in the text tells nothing either when it is a currency sign and a letter (`¤A`).
fn reads_as(b: &[u8], encoding: &'static Encoding, mixed: bool) -> f32 {
    let (mut common, mut kana, mut all, mut sure) = (0u32, 0u32, 0u32, !mixed);
    let mut i = 0;
    // The character of two bytes before, or whether an ASCII letter is: an accented letter or two
    // within a Latin word are a pair of bytes between ASCII letters.
    let (mut before, mut letter) = (None, false);
    // The one pair there is, or whether there are several.
    let (mut one, mut several) = (None, false);
    while let Some(&lead) = b.get(i) {
        if lead < 0x80 {
            (before, letter) = (None, lead.is_ascii_alphabetic());
            i += 1;
            continue;
        }
        let trail = b.get(i + 1).copied().unwrap_or(0);
        let pair = if encoding == GB18030 {
            matches!(lead, 0xA1 | 0xA3 | 0xB0..=0xD7) && trail >= 0xA1
        } else if encoding == BIG5 {
            matches!(lead, 0xA1 | 0xA4..=0xC6) && matches!(trail, 0x40..=0x7E | 0xA1..=0xFE)
        } else {
            matches!(lead, 0x81..=0x83 | 0x88..=0x98) && matches!(trail, 0x40..=0x7E | 0x80..=0xFC)
        };
        let next = b.get(i + 2).copied().unwrap_or(0);
        let usual = mixed && matches!(lead, 0xA4 | 0xA6 | 0xAC);
        let alone = before.is_none() && next < 0x80 && (letter || next.is_ascii_alphabetic()) && !usual;
        let here = (lead, trail);
        several |= one.replace(here).is_some_and(|other| other != here);
        let after = b.get(i + 3).filter(|trail| next >= 0x80 && **trail >= 0x40).map(|trail| (next, *trail));
        let touches = before.is_some_and(|before| !is_unit(before, here)) || after.is_some_and(|after| !is_unit(here, after));
        let sign = if mixed { is_western(here) } else { is_sign(here) };
        // (Japanese is told by its kana, below.)
        if pair && !alone && !touches && encoding != SHIFT_JIS && sign {
            (before, letter) = (Some(here), false);
            i += 2;
            continue;
        }
        all += 1;
        common += u32::from(pair && !alone);
        sure |= pair && !alone && !is_western(here);
        kana += u32::from(pair && matches!((lead, trail), (0x82, 0x9F..=0xF1) | (0x83, 0x40..=0x96)));
        // A pair of any kind is one character; a byte that starts none stands for itself.
        let step = if trail >= 0x40 { 2 } else { 1 };
        (before, letter) = ((step == 2).then_some(here), false);
        i += step;
    }
    let currency = encoding == BIG5 && !several && one.is_some_and(|(lead, trail)| lead == 0xA4 && trail.is_ascii_alphabetic());
    // Japanese is not written without kana; an English text's curly quotes read as ideographs.
    if all == 0 || !sure || currency || (encoding == SHIFT_JIS && kana * 10 < all) {
        return 0.0;
    }
    common as f32 / all as f32
}

/// Whether the pair is also what Western text has: a sign or an accented capital before an ASCII
/// character (`°C`, `µm`, `½c`, `År`), or two signs (`§§`, `½°`). Not after `¤` (0xA4), which hardly a
/// text puts before a letter: the most usual Chinese characters begin with it in Big5.
fn is_sign((lead, trail): (u8, u8)) -> bool {
    matches!(lead, 0xA5..=0xC6) && (trail < 0x80 || (lead < 0xC0 && matches!(trail, 0xA5..=0xBF)))
}

/// Whether Western text has the pair in some place: before an ASCII character any sign (`¬p`, `a¦b`,
/// `¤a`), two signs only where [`is_sign`] says so and the first is none of those three. No text has a yen
/// sign or a diaeresis before a letter (`¥k`, `¨k`), nor `¦` or `§` before a line or a wave (`¦~`, `§_`).
fn is_western((lead, trail): (u8, u8)) -> bool {
    if matches!((lead, trail), (0xA5 | 0xA8, b'A'..=b'Z' | b'a'..=b'z') | (0xA6 | 0xA7, b'_' | b'~')) {
        return false;
    }
    trail < 0x80 || (is_sign((lead, trail)) && !matches!(lead, 0xA4 | 0xA6 | 0xAC))
}

/// Whether the two pairs are a unit with a middle dot between (`µg·h`, `m²·°C`): two signs, not two
/// characters beside each other.
fn is_unit(first: (u8, u8), second: (u8, u8)) -> bool {
    let named = |(_, trail): (u8, u8)| trail.is_ascii_alphabetic() || trail >= 0x80;
    let dot = first.1 == 0xB7 || second.0 == 0xB7;
    dot && matches!(first.0, 0xB0 | 0xB2 | 0xB3 | 0xB5) && [first, second].into_iter().all(|pair| is_sign(pair) && named(pair))
}

#[cfg(test)]
mod tests {
    use encoding_rs::{WINDOWS_1250, WINDOWS_1251};

    use super::*;

    fn bytes(text: &str, encoding: &'static Encoding) -> Vec<u8> {
        let (bytes, _, lost) = encoding.encode(text);
        assert!(!lost, "{text} is not all in {}", encoding.name());
        bytes.into_owned()
    }

    /// Text files of Chinese and Japanese Windows open as what they say; those of Western Europe,
    /// accented words, capitals and curly quotes included, open as they did.
    #[test]
    fn a_text_file_is_read_in_the_encoding_it_is_in() {
        let of = [
            (GB18030, "合同编号：2026-001\r\n甲方：北京某某科技有限公司\r\n"),
            (GB18030, "你好"),
            (GB18030, "第1章 Word 文档，“引号”、《书名》。"),
            (BIG5, "會議記錄：請各部門於週五前提交報告。\r\n"),
            (BIG5, "臺灣的中文文件"),
            (SHIFT_JIS, "お世話になっております。会議の資料を送ります。\r\n"),
            (SHIFT_JIS, "カタログ"),
            (WINDOWS_1252, "R\u{e9}sum\u{e9} du caf\u{e9} \u{e0} Paris : \u{ab}\u{a0}\u{c7}a marche\u{a0}\u{bb}"),
            (WINDOWS_1252, "M\u{fc}ller, Gr\u{f6}\u{df}e, \u{c4}\u{d6}\u{dc}, \u{e4}\u{f6}\u{fc}\u{df}"),
            (WINDOWS_1252, "DECLARA\u{c7}\u{c3}O DE SITUA\u{c7}\u{c3}O"),
            (WINDOWS_1252, "I don\u{2019}t know; \u{201c}we\u{2019}ll see\u{201d} \u{2014} \u{20ac}5, 25 \u{b0}C, \u{bd}"),
        ];
        for (encoding, text) in of {
            assert_eq!(decode(&bytes(text, encoding)), text, "{}", encoding.name());
        }
        // The bytes of one encoding are not another's text.
        assert_eq!(decode(&[0xFF, 0x20, 0xE9]), "\u{ff} \u{e9}");
    }

    /// A sign of Western Europe before a letter has the two bytes of a Chinese character: degrees,
    /// micrometres and paragraph signs stay what they are in a file that has nothing else above ASCII.
    #[test]
    fn a_sign_and_a_letter_are_not_a_chinese_character() {
        for bytes in [&b"180 \xB0C\r\n"[..], b"Temp (\xB0C)", b"5 \xB5m ", b"\xBAC", b"\xB0F"] {
            let read: String = bytes.iter().map(|b| char::from(*b)).collect();
            assert_eq!(decode(bytes), read);
        }
        for text in [
            "20 \u{b0}C \u{2013} 30 \u{b0}C, 68\u{b0}F",
            "20\u{b0}~30",
            "AUC 5.2 \u{b5}g\u{b7}h/mL",
            "2 W/(m\u{b2}\u{b7}\u{b0}C)",
            "See \u{a7}\u{a7} 12 and 13, \u{b6}\u{b6} 3-4",
            "a 22\u{bd}\u{b0} angle, 5 \u{b1}\u{bd} mm",
            "\u{bf}Y ahora?",
            "\u{c5}r 2024",
            "\u{c4}r du d\u{e4}r?",
            "Rock \u{b4}n Roll",
        ] {
            assert_eq!(decode(&bytes(text, WINDOWS_1252)), text);
        }
        // Words of Central Europe (Windows-1250) and Russian (1251), which are read as 1252.
        for bytes in [&b"\xBFe to jest"[..], b"\xAAi, \xBAi", b"Jestem \xBFon\xB9.", b"\xCF\xF0\xE8\xE2\xE5\xF2, \xEC\xE8\xF0"] {
            assert_eq!(decode(bytes), bytes.iter().map(|b| cp1252(*b)).collect::<String>());
        }
    }

    /// A few characters are enough: names of files, single characters between commas and digits.
    #[test]
    fn a_few_characters_tell_the_encoding() {
        let of = [
            (GB18030, "\u{5408}\u{540c}.docx\r\n\u{7167}\u{7247}.jpg\r\n"),
            (GB18030, "\u{7537},1\r\n\u{5973},2\r\n"),
            (GB18030, "Word\u{6587}\u{6863}"),
            (BIG5, "\u{6703}\u{8b70}.txt\r\n\u{540d}\u{55ae}.txt\r\n"),
            (BIG5, "\u{7532},1\r\n\u{4e59},2\r\n\u{4e19},3\r\n\u{4e01},4\r\n"),
            (BIG5, "\u{7537},1\r\n\u{5973},2\r\n"),
            // Both bytes of each second one are letters or signs of ASCII.
            (BIG5, "\u{4e0a}\u{4e0b}"),
            (BIG5, "\u{958b}\u{6703}"),
            (BIG5, "\u{65b0}\u{805e}"),
            (BIG5, "\u{611f}\u{60f3}Word"),
            (SHIFT_JIS, "\u{4f1a}\u{8b70}\u{306e}\u{30e1}\u{30e2}.txt\r\n"),
            (SHIFT_JIS, "\u{30a2},1\r\n\u{30a4},2\r\n"),
        ];
        for (encoding, text) in of {
            assert_eq!(decode(&bytes(text, encoding)), text, "{}", encoding.name());
        }
    }

    /// A Chinese character here and there between Latin words, or by itself, where one of them has bytes
    /// that no Western text has.
    #[test]
    fn a_character_here_and_there_tells_the_encoding() {
        for text in [
            "Word\u{6587}",
            "Word\u{6709}, Excel\u{662f}",
            "Word \u{6587}, Excel\u{662f}, \u{5e74}: 2026",
            "\u{5317}\u{4eac}",
            "1. \u{662f}\r\n2. \u{5426}\r\n",
            "\u{5e74}: 2026",
            "\u{7537}/F",
            "\u{53f3}",
        ] {
            assert_eq!(decode(&bytes(text, BIG5)), text);
        }
        for text in ["\u{8054}\u{901a}", "\u{8c22}\u{8c22}", "\u{7b2c}1\u{7ae0}", "\u{56fe}", "\u{8bb0}\u{5f55}", "\u{5426}", "\u{5907}\u{6ce8}: 5"] {
            assert_eq!(decode(&bytes(text, GB18030)), text);
        }
    }

    /// Short words in GB 18030 whose bytes are words of another alphabet, or characters in Big5, too:
    /// delete, cache, screen, restore, template, stock, consult, two names, bear, button.
    #[test]
    fn a_short_word_in_gb_18030_stays_one() {
        for text in [
            "\u{5220}\u{9664}",
            "\u{7f13}\u{5b58}",
            "\u{5c4f}\u{5e55}",
            "\u{6062}\u{590d}",
            "\u{6a21}\u{677f}",
            "\u{5e93}\u{5b58}",
            "\u{54a8}\u{8be2}",
            "\u{66f9}\u{64cd}",
            "\u{963f}\u{575d}",
            "\u{7f13}\u{5b58} cache",
            "\u{718a}",
            "\u{6309}\u{94ae}",
            "\u{6309}\u{94ae}: OK",
        ] {
            assert_eq!(decode(&bytes(text, GB18030)), text);
        }
    }

    /// A sign before a letter is no Chinese character either: `not p`, a broken bar, a currency.
    #[test]
    fn a_sign_before_a_letter_is_none() {
        for text in ["\u{ac}p v q", "x = \u{ac}y", "\u{ac}A and B", "a\u{a6}b", "\u{ac}P v \u{ac}O", "\u{a4}uro", "\u{a4}A", "5 \u{a4}A\r\n"] {
            assert_eq!(decode(&bytes(text, WINDOWS_1252)), text);
        }
    }

    /// The bytes of a few characters are those of two texts, and nothing in them says which. Where they
    /// are words in GB 18030 they are read so; a yes in Big5 is a `not` and a letter; and words of another
    /// alphabet that are Chinese characters too are read as those. Each is asked for by its encoding.
    #[test]
    fn what_is_text_in_two_encodings_is_read_in_the_first_of_them() {
        // Thanks, chapter 1 and remarks; yes. A short word, a noun and two words in Polish. Yes, Moscow,
        // table of contents and abbreviation in Russian.
        let of = [
            (BIG5, "\u{8b1d}\u{8b1d}", GB18030),
            (BIG5, "\u{7b2c}1\u{7ae0}", GB18030),
            (BIG5, "\u{5099}\u{8a3b}", GB18030),
            (BIG5, "\u{662f}", WINDOWS_1252),
            (WINDOWS_1250, "\u{17c}\u{f3}\u{142}ty", BIG5),
            (WINDOWS_1250, "\u{17b}\u{f3}\u{142}w", BIG5),
            (WINDOWS_1250, "1. \u{17c}\u{f3}\u{142}ty\r\n2. \u{17a}r\u{f3}d\u{142}o\r\n", BIG5),
            (WINDOWS_1251, "\u{414}\u{430}", GB18030),
            (WINDOWS_1251, "\u{41c}\u{41e}\u{421}\u{41a}\u{412}\u{410}", GB18030),
            (WINDOWS_1251, "\u{421}\u{41e}\u{414}\u{415}\u{420}\u{416}\u{410}\u{41d}\u{418}\u{415}\r\n", GB18030),
            (WINDOWS_1251, "\u{410}\u{412}\u{410}\u{420}\u{418}\u{42f}", GB18030),
        ];
        for (encoding, text, read) in of {
            let bytes = bytes(text, encoding);
            assert_eq!(decode(&bytes), decode_as(&bytes, read), "{text}");
        }
    }

    /// Words of Central Europe or in Cyrillic: read as Western letters, as a longer text of theirs is.
    #[test]
    fn a_short_word_of_another_alphabet_is_not_chinese() {
        // Report number 5; a name and a small word.
        let cyrillic = ["\u{417}\u{410}\u{41a}\u{410}\u{417} \u{2116} 5", "\u{415}\u{412}\u{410}, \u{434}\u{430}"];
        for (encoding, texts) in [(WINDOWS_1250, &["\u{c1}RV\u{cd}ZT\u{170}R\u{150}"][..]), (WINDOWS_1251, &cyrillic[..])] {
            for text in texts {
                let bytes = bytes(text, encoding);
                assert_eq!(decode(&bytes), decode_as(&bytes, WINDOWS_1252), "{text}");
            }
        }
    }

    #[test]
    fn a_page_names_its_encoding() {
        let of = |head: &str| declared(head.as_bytes()).map(Encoding::name);
        assert_eq!(of("<meta charset=\"GB2312\">"), Some("GBK"));
        assert_eq!(of("<meta http-equiv=\"Content-Type\" content=\"text/html; charset=big5\">"), Some("Big5"));
        assert_eq!(of("<META CHARSET = 'Shift_JIS'>"), Some("Shift_JIS"));
        assert_eq!(of("<meta charset=iso-8859-1>"), Some("windows-1252"));
        assert_eq!(of("<meta charset=\"utf-8\">"), None);
        assert_eq!(of("<meta charset=\"utf-16\">"), None);
        assert_eq!(of("<p>the charset of this page</p>"), None);
    }
}
