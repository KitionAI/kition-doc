//! Text that is not Unicode: which encoding a file of plain text or a web page is in. A page says
//! so (`charset=`); a text file does not, so its bytes are read as each of the East Asian
//! encodings text files are commonly in, and the one that reads as that language is taken. What
//! reads as none is Windows-1252, and so is, still, the text of Central Europe and in Cyrillic
//! (Windows-1250 and 1251).

use encoding_rs::{BIG5, Encoding, GB18030, SHIFT_JIS, UTF_8, WINDOWS_1250, WINDOWS_1251, WINDOWS_1252};

use crate::txt::cp1252;

/// How much of a file its encoding is told by.
const SAMPLE: usize = 64 * 1024;

/// How much of a page its `charset` is looked for in.
const HEAD: usize = 2048;

/// The Chinese characters most used, and those of names, dates, tables and titles, in both scripts:
/// what a file of a few characters is told by, where their bytes are another encoding's too.
const COMMON: &str = "的一是不了在人有我他这个们中来上大为和国地到以说时要就出会可也你对生能而子那得于着下自之年过发后作里用道行所然家种事成方多经么去法学\
    如都同现当没动面起看定天分还进好小部其些主样理心她本前开但因只从想实日军者意无力它与长把机十民第公此已工使情明性知全三又关点正业外将\
    两高间由问很最重并物手应战向头文体政美相见被利什二等产或新己制身果加西斯月话合回特代内信表化老给世位次度门任常先海通教儿原东声提立及\
    比员解水名真论处走义各入几口认条平系气题活尔更别打女变四神总何电数安少报才结反受目太量再感建务做接必场件计管期市直德资命山金指克许统\
    区保至队形社便空决治展马科司五基眼书非则听白却界达光放强即像难且权思王象完设式色路记南品住告类求据程北边死张该交规万取拉格望觉术领共\
    确传师观清今切院让识候带导争运笔男字单号称码图录址甲乙丙丁附签备注价购买简历划案答李赵照片联票送货测试档料密户谢否左右错收支余额项标\
    元页章京节卷册版编写稿室班级组您吧吗呢啊每某周末季早晚午春夏秋冬红黄蓝绿黑银州江河湖田林木火土车船街楼房店厂校局课考父母兄弟姐妹爸妈\
    爷奶孙孩刘陈杨吴徐朱胡郭罗郑梁這個們來為國說時會對於著過發後裡種經麼學現當沒動還進樣開從實軍無與長機關點業將兩間問並應戰頭體見產話內\
    給門兒東聲員論處義幾認條氣題爾別變總電數報結務場計資許統區隊決馬書則聽卻達強難權設記類據邊張該規萬覺術領確傳師觀讓識帶導爭運筆單號稱\
    碼圖錄簽備註價購買簡歷劃趙聯繫貨測試檔戶謝錯餘額項標頁節冊編寫級組嗎紅黃藍綠銀車樓廠課媽爺孫劉陳楊吳羅鄭台灣";

/// `b`, which is not UTF-8, decoded.
pub fn decode(b: &[u8]) -> String {
    decode_as(b, told(b.get(..SAMPLE).unwrap_or(b)))
}

/// The encoding `b` is in.
fn told(b: &[u8]) -> &'static Encoding {
    let [gb, big5, japanese] = [GB18030, BIG5, SHIFT_JIS].map(|encoding| reads_as(b, encoding));
    let (chinese, share) = if big5 > gb || (big5 == gb && in_use(b, BIG5) > in_use(b, GB18030)) { (BIG5, big5) } else { (GB18030, gb) };
    if japanese > share.max(0.5) {
        SHIFT_JIS
    } else if share > 0.5 && !(in_use(b, chinese) < 0.5 && [WINDOWS_1250, WINDOWS_1251].into_iter().any(|encoding| in_words(b, encoding))) {
        chinese
    } else {
        WINDOWS_1252
    }
}

/// Which share of the ideographs of `b`, read as `encoding`, are common ones.
fn in_use(b: &[u8], encoding: &'static Encoding) -> f32 {
    let text = decode_as(b, encoding);
    let (mut common, mut all) = (0u32, 0u32);
    for c in text.chars().filter(|c| matches!(*c, '\u{3400}'..='\u{9fff}' | char::REPLACEMENT_CHARACTER)).take(1000) {
        all += 1;
        common += u32::from(COMMON.contains(c));
    }
    if all == 0 { 0.0 } else { common as f32 / all as f32 }
}

/// Whether what is above ASCII in `b`, read as `encoding`, are letters of its alphabet in words as
/// those are written: small, in capitals or with a first capital. The bytes of a Cyrillic word in
/// capitals, and of a Polish one with three accented letters in a row, are Chinese characters too,
/// but seldom common ones.
fn in_words(b: &[u8], encoding: &'static Encoding) -> bool {
    let text = decode_as(b, encoding);
    let signs = |c: char| {
        c.is_ascii()
            || c.is_alphabetic()
            || "\u{a0}\u{a7}\u{ab}\u{b0}\u{bb}\u{2013}\u{2014}\u{2018}\u{2019}\u{201c}\u{201d}\u{201e}\u{2022}\u{2026}\u{2116}".contains(c)
    };
    let word = |word: &str| {
        let small = |c: char| c.is_lowercase();
        let capital = |c: char| c.is_uppercase();
        let first_capital = word.chars().next().is_some_and(capital) && word.chars().skip(1).all(small);
        let of_one_alphabet = encoding != WINDOWS_1251 || !word.contains(|c: char| c.is_ascii());
        of_one_alphabet && (first_capital || word.chars().all(small) || word.chars().all(capital))
    };
    text.chars().all(signs) && text.split(|c: char| !c.is_alphabetic()).filter(|part| !part.is_ascii()).all(word)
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
        let alone =
            before.is_none() && next < 0x80 && (letter || next.is_ascii_alphabetic()) && !(encoding == BIG5 && matches!(lead, 0xA4 | 0xA6 | 0xAC));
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
/// character (`°C`, `µm`, `½c`, `År`), or two signs (`§§`, `½°`). Not after `¤`, `¦`, `¬` and a soft
/// hyphen (0xA4, 0xA6, 0xAC, 0xAD), nor `¥` and `¨` before a letter (0xA5, 0xA8), which no text
/// writes so: many of the most usual Chinese characters begin with these in Big5.
fn is_sign((lead, trail): (u8, u8)) -> bool {
    match lead {
        0xA4 | 0xA6 | 0xAC | 0xAD => false,
        0xA5 | 0xA8 => matches!(trail, 0xA5..=0xBF),
        0xA5..=0xC6 => trail < 0x80 || (lead < 0xC0 && matches!(trail, 0xA5..=0xBF)),
        _ => false,
    }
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

    /// One character that Western text has no use for the bytes of, and words of two characters that
    /// both Chinese encodings have.
    #[test]
    fn a_character_here_and_there_tells_the_encoding() {
        for text in [
            "\u{662f}",
            "1. \u{662f}\r\n2. \u{5426}\r\n",
            "\u{5e74}: 2026",
            "\u{7537}/F",
            "\u{53f3}",
            "Word\u{6587}",
            "Word\u{6709}, Excel\u{662f}",
            "\u{8b1d}\u{8b1d}",
            "\u{7b2c}1\u{7ae0}",
            "\u{5099}\u{8a3b}",
            "\u{5317}\u{4eac}",
        ] {
            assert_eq!(decode(&bytes(text, BIG5)), text);
        }
        for text in ["\u{8054}\u{901a}", "\u{8c22}\u{8c22}", "\u{7b2c}1\u{7ae0}", "\u{56fe}", "\u{8bb0}\u{5f55}", "\u{5426}", "\u{5907}\u{6ce8}: 5"] {
            assert_eq!(decode(&bytes(text, GB18030)), text);
        }
    }

    /// A word or two of Central Europe or in Cyrillic: read as Western letters, as a longer text of
    /// theirs is, and not as Chinese characters.
    #[test]
    fn a_short_word_of_another_alphabet_is_not_chinese() {
        let central = [
            "\u{17c}\u{f3}\u{142}ty",
            "\u{17b}\u{f3}\u{142}w",
            "1. \u{17c}\u{f3}\u{142}ty\r\n2. \u{17a}r\u{f3}d\u{142}o\r\n",
            "\u{c1}RV\u{cd}ZT\u{170}R\u{150}",
        ];
        // Yes, report number 5, Moscow, table of contents, abbreviation and a small word.
        let cyrillic = [
            "\u{414}\u{430}",
            "\u{417}\u{410}\u{41a}\u{410}\u{417} \u{2116} 5",
            "\u{41c}\u{41e}\u{421}\u{41a}\u{412}\u{410}",
            "\u{421}\u{41e}\u{414}\u{415}\u{420}\u{416}\u{410}\u{41d}\u{418}\u{415}\r\n",
            "\u{410}\u{412}\u{410}\u{420}\u{418}\u{42f}",
            "\u{415}\u{412}\u{410}, \u{434}\u{430}",
        ];
        for (encoding, texts) in [(WINDOWS_1250, &central[..]), (WINDOWS_1251, &cyrillic[..])] {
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
