//! The formulas of a Markdown text: LaTeX between dollar signs, read and written with the shared
//! converter.

use kition_office_core::math::latex::{parse_latex, to_latex};
use kition_office_core::math::{Arg, MNode, to_linear};

/// Environments whose rows and columns the shared parser keeps.
const ENVIRONMENTS: &[&str] = &[
    "matrix",
    "pmatrix",
    "bmatrix",
    "Bmatrix",
    "vmatrix",
    "Vmatrix",
    "smallmatrix",
    "cases",
    "dcases",
    "rcases",
    "aligned",
    "align",
    "gathered",
    "gather",
    "split",
];
/// Commands whose argument is words.
const WORDS: &[&str] = &["text", "textrm", "textnormal", "textbf", "textit", "mbox", "operatorname"];
/// The shared parser reads this many characters, and groups about this deep.
const MAX_CHARS: usize = 20_000;
const MAX_GROUPS: usize = 20;

/// The formula `src` says in LaTeX; nothing when a part of it is not understood: it would be lost, or
/// stand in the formula as a command.
pub fn read(src: &str) -> Option<Arg> {
    let nodes = parse_latex(&whole(src)?);
    let said = to_linear(&nodes);
    (!said.trim().is_empty() && !said.contains('\\')).then_some(nodes)
}

/// `src` with the blanks between its words as `~`, since the shared parser drops blanks; nothing when it
/// has what that parser drops or takes for something else.
fn whole(src: &str) -> Option<String> {
    if src.chars().count() > MAX_CHARS {
        return None;
    }
    let mut out = String::with_capacity(src.len());
    let (mut groups, mut environments) = (0usize, 0usize);
    let mut rest = src;
    while let Some(c) = rest.chars().next() {
        let mut taken = c.len_utf8();
        match c {
            '{' if groups == MAX_GROUPS => return None,
            '{' => groups += 1,
            '}' => groups = groups.checked_sub(1)?,
            // It would number the equation.
            '#' => return None,
            '&' if environments == 0 => return None,
            '\\' => {
                let after = rest.get(taken..)?;
                let name = after.get(..after.bytes().take_while(u8::is_ascii_alphabetic).count())?;
                if name.is_empty() {
                    let sign = after.chars().next()?;
                    if sign == '\\' && environments == 0 {
                        return None;
                    }
                    taken += sign.len_utf8();
                } else {
                    taken += name.len();
                }
                if WORDS.contains(&name) || matches!(name, "begin" | "end") {
                    let (words, end) = words(rest.get(taken..)?)?;
                    match name {
                        "begin" if !ENVIRONMENTS.contains(&words.trim_end_matches('*')) => return None,
                        "begin" => environments += 1,
                        "end" => environments = environments.checked_sub(1)?,
                        _ => {}
                    }
                    out.push_str(&format!("\\{name}{{{}}}", words.replace(' ', "~")));
                    rest = rest.get(taken + end..)?;
                    continue;
                }
            }
            _ => {}
        }
        out.push_str(rest.get(..taken)?);
        rest = rest.get(taken..)?;
    }
    (groups == 0 && environments == 0).then_some(out)
}

/// The words in braces at the start of `s`, and where the text goes on after them; nothing when there is
/// a command or a group among them.
fn words(s: &str) -> Option<(&str, usize)> {
    let open = s.len() - s.trim_start().len() + 1;
    let inner = s.trim_start().strip_prefix('{')?;
    let mut escaped = false;
    for (at, c) in inner.char_indices() {
        match c {
            '%' | '&' | '_' | '$' if escaped => escaped = false,
            _ if escaped => return None,
            '\\' => escaped = true,
            '{' => return None,
            '}' => return Some((inner.get(..at)?, open + at + 1)),
            _ => {}
        }
    }
    None
}

/// The formula in LaTeX, with braces only where they say something.
pub fn write(nodes: &[MNode]) -> String {
    let full = to_latex(nodes);
    let short = without_braces(&full);
    let tex = if parse_latex(&short) == parse_latex(&full) { short } else { full };
    tex.replace(['\u{A0}', '\n'], " ")
}

/// `tex`, which has every part of a formula in braces, without those around a single sign (`{c}^{2}` is
/// `c^2`) and around what an operator stands before.
fn without_braces(tex: &str) -> String {
    let chars: Vec<char> = tex.chars().collect();
    let mut out = String::with_capacity(tex.len());
    // Of each group that is open: whether its braces stay, and whether it is a command's argument.
    let mut groups: Vec<(bool, bool)> = Vec::new();
    // Where `out` ends when it ends with a command's name.
    let mut named = 0;
    let (mut argument, mut operand) = (false, false);
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        i += 1;
        let (is_argument, is_operand) = (std::mem::take(&mut argument), std::mem::take(&mut operand));
        match c {
            '\\' => {
                let name: String = chars.iter().skip(i).take_while(|c| c.is_ascii_alphabetic()).collect();
                out.push('\\');
                if name.is_empty() {
                    out.extend(chars.get(i));
                    i += 1;
                    continue;
                }
                out.push_str(&name);
                i += name.len();
                if name == "text" {
                    while let Some(&word) = chars.get(i) {
                        out.push(word);
                        i += 1;
                        if word == '}' {
                            break;
                        }
                    }
                    continue;
                }
                named = out.len();
                // A symbol has a blank after it, and any other command its argument.
                if chars.get(i) == Some(&' ') {
                    i += 1;
                } else {
                    argument = true;
                }
            }
            '{' => {
                let stays = is_argument || !(is_operand || is_one_sign(&chars, i));
                groups.push((stays, is_argument));
                if stays {
                    out.push('{');
                }
            }
            '}' => {
                let (stays, was_argument) = groups.pop().unwrap_or((true, false));
                if stays {
                    out.push('}');
                }
                argument = was_argument;
            }
            _ => {
                if c.is_ascii_alphabetic() && named == out.len() && named > 0 {
                    out.push(' ');
                }
                out.push(c);
                argument = c == ']';
                operand = c == ' ';
            }
        }
    }
    out
}

/// Whether the group that starts at `at` is one character or one symbol (`\alpha `).
fn is_one_sign(chars: &[char], at: usize) -> bool {
    let len = match chars.get(at) {
        Some('\\') => {
            let name = chars.iter().skip(at + 1).take_while(|c| c.is_ascii_alphabetic()).count();
            if name == 0 || chars.get(at + 1 + name) != Some(&' ') {
                return false;
            }
            name + 2
        }
        Some('{' | '}' | ' ') | None => return false,
        Some(_) => 1,
    };
    chars.get(at + len) == Some(&'}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula comes back the way it was written, blanks aside; one that is not understood is none.
    #[test]
    fn formulas_are_read_and_written() {
        for tex in [
            "E=mc^2",
            r"x=\frac{-b\pm\sqrt{b^2-4ac}}{2a}",
            r"\int_0^1 x^2dx",
            r"\sum_{i=1}^n i^2",
            r"\sqrt[3]{x}+\alpha^2\beta",
            r"x_{\text{true positive}}",
            r"\begin{matrix}a&b\\c&d\end{matrix}",
            r"\mathbb{R}",
        ] {
            assert_eq!(read(tex).map(|nodes| write(&nodes)).as_deref(), Some(tex));
        }
        assert_eq!(read(r"\text{a b}").map(|nodes| to_linear(&nodes)).as_deref(), Some("a\u{A0}b"));
        for tex in [
            r"\foo{x}",
            r"a \\ b",
            "a & b",
            "{x",
            "x}",
            r"\frac{a}{b",
            r"\begin{array}{cc}a&b\end{array}",
            r"\begin{cases}a",
            r"\operatorname{arg\,max}",
            r"x \tag{1}",
            "\\",
            "#1",
            " ",
            "{}",
        ] {
            assert!(read(tex).is_none(), "{tex}");
        }
        assert!(read(&"{".repeat(30_000)).is_none());
        assert!(read(&format!("{}x{}", "{".repeat(40), "}".repeat(40))).is_none());
    }
}
