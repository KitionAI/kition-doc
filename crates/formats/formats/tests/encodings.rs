//! Text files and web pages that are not Unicode, as Chinese and Japanese Windows save them.
#![allow(clippy::unwrap_used, clippy::panic)]

use kition_doc_doc::StoryRef;

const GBK: (&[u8], &str) = (b"\xBA\xCF\xCD\xAC\xB1\xE0\xBA\xC5\xA3\xBA\xBC\xD7\xB7\xBD\xA1\xA2\xD2\xD2\xB7\xBD", "合同编号：甲方、乙方");
const BIG5: (&[u8], &str) = (b"\xB7|\xC4\xB3\xB0O\xBF\xFD\xA1G\xBD\xD0\xA9\xF3\xB6g\xA4\xAD\xABe\xB4\xA3\xA5\xE6", "會議記錄：請於週五前提交");
const SHIFT_JIS: (&[u8], &str) =
    (b"\x82\xA8\x90\xA2\x98b\x82\xC9\x82\xC8\x82\xC1\x82\xC4\x82\xA8\x82\xE8\x82\xDC\x82\xB7\x81B", "お世話になっております。");

/// The first paragraph with text of `bytes` opened as `ext`.
fn text(ext: &str, bytes: &[u8]) -> String {
    let doc = kition_doc_formats::import(ext, bytes).unwrap().unwrap();
    doc.plain_text(StoryRef::Body).lines().find(|line| !line.trim().is_empty()).unwrap_or_default().trim().to_owned()
}

#[test]
fn a_text_file_opens_as_the_text_it_holds() {
    for (bytes, holds) in [GBK, BIG5, SHIFT_JIS] {
        for ext in ["txt", "md"] {
            assert_eq!(text(ext, bytes), holds, "{ext}");
        }
    }
}

/// A file of Western Europe whose only bytes above ASCII are signs before a letter.
#[test]
fn degrees_and_micrometres_stay_what_they_are() {
    for (bytes, holds) in [
        (&b"180 \xB0C\r\n"[..], "180 \u{b0}C"),
        (b"Temp (\xB0C)", "Temp (\u{b0}C)"),
        (b"5 \xB5m ", "5 \u{b5}m"),
        (b"\xBAC", "\u{ba}C"),
        (b"\xB0F", "\u{b0}F"),
    ] {
        for ext in ["txt", "md", "html"] {
            assert_eq!(text(ext, bytes), holds, "{ext}");
        }
    }
}

#[test]
fn a_page_opens_in_the_encoding_it_declares() {
    for ((bytes, holds), names) in
        [(GBK, ["gb2312", "GBK", "gb18030"]), (BIG5, ["big5", "Big5", "big5-hkscs"]), (SHIFT_JIS, ["shift_jis", "Shift_JIS", "x-sjis"])]
    {
        for name in names {
            for meta in [format!("<meta charset=\"{name}\">"), format!("<meta http-equiv='Content-Type' content='text/html; charset={name}'>")] {
                let page = [format!("<html><head>{meta}</head><body><p>").as_bytes(), bytes, b"</p></body></html>"].concat();
                assert_eq!(text("html", &page), holds, "{meta}");
            }
        }
        // One that declares none is read as a text file is.
        assert_eq!(text("html", &[b"<p>", bytes, b"</p>"].concat()), holds);
    }
    // Saved again as UTF-8, a page may keep the charset it had.
    let page = format!("<meta charset=gbk><p>{}</p>", GBK.1);
    assert_eq!(text("html", page.as_bytes()), GBK.1);
    let korean = b"<meta charset=euc-kr><p>\xBE\xC8\xB3\xE7\xC7\xCF\xBC\xBC\xBF\xE4</p>";
    assert_eq!(text("html", korean), "\u{c548}\u{b155}\u{d558}\u{c138}\u{c694}");
    assert_eq!(text("html", b"<meta charset=iso-8859-1><p>caf\xE9 \x93x\x94</p>"), "caf\u{e9} \u{201c}x\u{201d}");
}
