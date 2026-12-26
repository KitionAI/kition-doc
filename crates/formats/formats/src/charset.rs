//! Text that is not Unicode: which encoding a file of plain text or a web page is in. A page says
//! so (`charset=`); a text file does not, so its bytes are read as each of the East Asian
//! encodings text files are commonly in, and the one that reads as that language is taken. What
//! reads as none is Windows-1252.

use encoding_rs::{BIG5, Encoding, GB18030, SHIFT_JIS, UTF_8, WINDOWS_1252};

use crate::txt::cp1252;

/// How much of a file its encoding is told by.
const SAMPLE: usize = 64 * 1024;

/// How much of a page its `charset` is looked for in.
const HEAD: usize = 2048;

/// `b`, which is not UTF-8, decoded.
pub fn decode(b: &[u8]) -> String {
    let sample = b.get(..SAMPLE).unwrap_or(b);
    let mut best = (0.5, WINDOWS_1252);
    for encoding in [GB18030, BIG5, SHIFT_JIS] {
        let share = reads_as(sample, encoding);
        if share > best.0 {
            best = (share, encoding);
        }
    }
    decode_as(b, best.1)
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
fn reads_as(b: &[u8], encoding: &'static Encoding) -> f32 {
    let (mut common, mut kana, mut all) = (0u32, 0u32, 0u32);
    let mut i = 0;
    // The character of two bytes before, or whether an ASCII letter is: an accented letter or two
    // within a Latin word are a pair of bytes between ASCII letters.
    let (mut before, mut letter) = (None, false);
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
        let alone = before.is_none() && next < 0x80 && (letter || next.is_ascii_alphabetic());
        let here = (lead, trail);
        let after = b.get(i + 3).filter(|trail| next >= 0x80 && **trail >= 0x40).map(|trail| (next, *trail));
        let touches = before.is_some_and(|before| !is_unit(before, here)) || after.is_some_and(|after| !is_unit(here, after));
        // (Japanese is told by its kana, below.)
        if pair && !alone && !touches && encoding != SHIFT_JIS && is_sign(here) {
            (before, letter) = (Some(here), false);
            i += 2;
            continue;
        }
        all += 1;
        common += u32::from(pair && !alone);
        kana += u32::from(pair && matches!((lead, trail), (0x82, 0x9F..=0xF1) | (0x83, 0x40..=0x96)));
        // A pair of any kind is one character; a byte that starts none stands for itself.
        let step = if trail >= 0x40 { 2 } else { 1 };
        (before, letter) = ((step == 2).then_some(here), false);
        i += step;
    }
    // Japanese is not written without kana; an English text's curly quotes read as ideographs.
    if all == 0 || (encoding == SHIFT_JIS && kana * 10 < all) {
        return 0.0;
    }
    common as f32 / all as f32
}

/// Whether the pair is also what Western text has: a sign or an accented capital before an ASCII
/// character (`°C`, `µm`, `½c`, `År`), or two signs (`§§`, `½°`). Not after `¤` (0xA4), which no
/// text puts before a letter: the most usual Chinese characters begin with it in Big5.
fn is_sign((lead, trail): (u8, u8)) -> bool {
    matches!(lead, 0xA5..=0xC6) && (trail < 0x80 || (lead < 0xC0 && matches!(trail, 0xA5..=0xBF)))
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
