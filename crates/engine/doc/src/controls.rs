//! How a content control shows its value: a date in the control's picture, a check box as one of its
//! two symbols. What fills a control in writes it so, and what writes a file tells by it whether the
//! text a control shows is its value.

use crate::ControlKind;

/// The namespace of a file's markup.
pub const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordml";

/// The `w:sdt` of a new control of `kind`; `id` is its wrapper's.
pub fn control_xml(kind: ControlKind, id: u32) -> String {
    let namespaces = if kind == ControlKind::Checkbox { format!(" xmlns:w14=\"{W14_NS}\"") } else { String::new() };
    format!("<w:sdt xmlns:w=\"{W_NS}\"{namespaces}><w:sdtPr><w:id w:val=\"{}\"/></w:sdtPr></w:sdt>", 0x4B00_0000u32.saturating_add(id))
}

/// An ISO 8601 date (`2026-12-18`) as year, month and day, when it is one.
pub fn iso_date(text: &str) -> Option<(i32, u32, u32)> {
    let b = text.as_bytes();
    if b.len() != 10 || b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let digits = |r: std::ops::Range<usize>| text.get(r).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<u32>().ok());
    let (y, m, d) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    ((1..=12).contains(&m) && d >= 1 && d <= days_in(y as i32, m)).then_some((y as i32, m, d))
}

fn days_in(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The day of the week, 0 for Sunday.
fn weekday(y: i32, m: u32, d: u32) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let t = T.get(m as usize - 1).copied().unwrap_or(0);
    (y + y / 4 - y / 100 + y / 400 + t + d as i32).rem_euclid(7) as usize
}

/// A date shown in a date control's picture (`w:dateFormat`): `yyyy`, `yy`, `MMMM`, `MMM`, `MM`,
/// `M`, `dddd`, `ddd`, `dd`, `d`, text in single quotes, every other character as it is. Without
/// a picture, the ISO date.
pub fn format_date((y, m, d): (i32, u32, u32), picture: Option<&str>) -> String {
    let Some(picture) = picture.filter(|p| !p.is_empty()) else { return format!("{y:04}-{m:02}-{d:02}") };
    let chars: Vec<char> = picture.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '\'' {
            i += 1;
            while let Some(&q) = chars.get(i) {
                i += 1;
                if q == '\'' {
                    break;
                }
                out.push(q);
            }
            continue;
        }
        let run = chars.get(i..).map_or(0, |rest| rest.iter().take_while(|x| **x == c).count());
        let month = MONTHS.get(m as usize - 1).copied().unwrap_or_default();
        let day = DAYS.get(weekday(y, m, d)).copied().unwrap_or_default();
        match (c, run) {
            ('y', n) if n >= 3 => out.push_str(&format!("{y:04}")),
            ('y', _) => out.push_str(&format!("{:02}", y.rem_euclid(100))),
            ('M', n) if n >= 4 => out.push_str(month),
            ('M', 3) => out.extend(month.chars().take(3)),
            ('M', 2) => out.push_str(&format!("{m:02}")),
            ('M', _) => out.push_str(&m.to_string()),
            ('d', n) if n >= 4 => out.push_str(day),
            ('d', 3) => out.extend(day.chars().take(3)),
            ('d', 2) => out.push_str(&format!("{d:02}")),
            ('d', _) => out.push_str(&d.to_string()),
            _ => {
                out.extend(std::iter::repeat_n(c, run));
            }
        }
        i += run.max(1);
    }
    out
}

/// The symbol a check box shows checked or not: its `w14:checkedState` / `w14:uncheckedState`,
/// ☒ and ☐ without one.
pub fn check_symbol(xml: &str, checked: bool) -> char {
    let element = if checked { "<w14:checkedState" } else { "<w14:uncheckedState" };
    xml.find(element)
        .and_then(|at| xml.get(at..))
        .and_then(|rest| rest.get(..rest.find('>')?))
        .and_then(|tag| tag.split("w14:val=\"").nth(1))
        .and_then(|v| v.split('"').next())
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .and_then(char::from_u32)
        .unwrap_or(if checked { '\u{2612}' } else { '\u{2610}' })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn dates_show_in_their_picture() {
        let d = (2026, 12, 18);
        assert_eq!(format_date(d, Some("yyyy-MM-dd")), "2026-12-18");
        assert_eq!(format_date(d, Some("d MMMM yyyy")), "18 December 2026");
        assert_eq!(format_date(d, Some("dddd, MMM d, yy")), "Friday, Dec 18, 26");
        assert_eq!(format_date(d, Some("M/d/yyyy")), "12/18/2026");
        assert_eq!(format_date(d, Some("yyyy'年'M'月'd'日'")), "2026年12月18日");
        assert_eq!(format_date(d, None), "2026-12-18");
        assert_eq!(iso_date("2026-02-29"), None);
        assert_eq!(iso_date("2028-02-29"), Some((2028, 2, 29)));
        assert_eq!(iso_date("2026-12-1"), None);
    }

    #[test]
    fn a_check_box_shows_its_own_symbols() {
        let xml = r#"<w:sdt><w:sdtPr><w14:checkbox><w14:checked/><w14:checkedState w14:val="2611" w14:font="X"/><w14:uncheckedState w14:val="25A1" w14:font="X"/></w14:checkbox></w:sdtPr></w:sdt>"#;
        assert_eq!(check_symbol(xml, true), '\u{2611}');
        assert_eq!(check_symbol(xml, false), '\u{25A1}');
        assert_eq!(check_symbol("<w:sdt/>", true), '\u{2612}');
    }
}
