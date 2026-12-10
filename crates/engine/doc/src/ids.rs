//! The ids an agent names a paragraph, a table and a page by: `<type>:<identity>`, the one
//! spelling every answer gives and every command, `on`, `target` and position takes.
//!
//! - A paragraph: `para:` and its eight hexadecimal digits (`para:1F3542F4`).
//! - A table: `table:` and its eight hexadecimal digits; a row of it `row:` and its own.
//! - A page: `page:` and its number, counted from 1 (`page:3`). A page is laid out, not stored,
//!   so its number is all that names it.
//! - A drawing object (a shape, a text box, a picture, a chart, an ink drawing, a group):
//!   `shape:` and its number (`shape:5`), the number a `.docx` keeps as `wp:docPr/@id`; an
//!   equation `equation:` and its number. A bare number names nothing.

/// A paragraph's id.
pub fn paragraph(id: u32) -> String {
    format!("para:{id:08X}")
}

/// A table's id.
pub fn table(id: u32) -> String {
    format!("table:{id:08X}")
}

/// A table row's id (in the object model).
pub fn row(id: u32) -> String {
    format!("row:{id:08X}")
}

/// A page's id (`number` counted from 1).
pub fn page(number: usize) -> String {
    format!("page:{number}")
}

/// A drawing object's id (`uid` > 0).
pub fn shape(uid: u32) -> String {
    format!("shape:{uid}")
}

/// An equation's id.
pub fn equation(uid: u32) -> String {
    format!("equation:{uid}")
}

/// The id of a numbered object ([`crate::InlineObject::tool_uid`]): an equation's, or a drawing
/// object's.
pub fn object(uid: u32, equation: bool) -> String {
    if equation { self::equation(uid) } else { shape(uid) }
}

fn number(id: &str, prefix: &str) -> Option<u32> {
    let digits = id.strip_prefix(prefix)?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The number drawing object id `id` (`shape:5`) holds.
pub fn parse_shape(id: &str) -> Option<u32> {
    number(id, "shape:")
}

/// The number equation id `id` (`equation:1000001`) holds.
pub fn parse_equation(id: &str) -> Option<u32> {
    number(id, "equation:")
}

/// The number a numbered object's id (`shape:5`, `equation:1000001`) holds.
pub fn parse_object(id: &str) -> Option<u32> {
    parse_shape(id).or_else(|| parse_equation(id))
}

fn hex(id: &str, prefix: &str) -> Option<u32> {
    let digits = id.strip_prefix(prefix)?;
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

/// The number paragraph id `id` (`para:1F3542F4`) holds.
pub fn parse_paragraph(id: &str) -> Option<u32> {
    hex(id, "para:")
}

/// The number table id `id` (`table:1F3542F4`) holds.
pub fn parse_table(id: &str) -> Option<u32> {
    hex(id, "table:")
}

/// The page number (from 1) page id `id` (`page:3`) holds.
pub fn parse_page(id: &str) -> Option<usize> {
    id.strip_prefix("page:")?.parse().ok().filter(|n| *n >= 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_id_has_one_spelling() {
        assert_eq!(paragraph(0x1F35_42F4), "para:1F3542F4");
        assert_eq!(parse_paragraph("para:1F3542F4"), Some(0x1F35_42F4));
        // The spellings an id had before are no id.
        assert_eq!(parse_paragraph("p1F3542F4"), None);
        assert_eq!(parse_paragraph("1F3542F4"), None);
        assert_eq!(parse_table("t1F3542F4"), None);
        assert_eq!(parse_table(&table(7)), Some(7));
        assert_eq!((parse_page("page:3"), parse_page("page:0"), parse_page("3")), (Some(3), None, None));
        assert_eq!((shape(5), parse_shape("shape:5")), ("shape:5".to_owned(), Some(5)));
        assert_eq!((parse_shape("5"), parse_shape("shape:05"), parse_shape("shape:0"), parse_shape("equation:5")), (None, None, None, None));
        assert_eq!(parse_equation(&equation(1_000_001)), Some(1_000_001));
    }
}
