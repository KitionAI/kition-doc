//! Whole pages against measured places: every character of `input/*.docx` stands where
//! `expected/*.json` says, in the lines it says, and every border line runs as far as it says. A
//! page mixes several layout rules, so that one rule's change to another shows. The pages hold a
//! placeholder ideograph, full-width marks and Latin text in a fixed-width font on lines of exact
//! heights, and the test reads the bundled fonts only: the places do not depend on the machine.
use std::path::PathBuf;

use kition_doc_engine::{
    io,
    layout::{
        self,
        display::{DisplayOptions, Draw, page_display},
    },
};
use serde_json::Value;

/// How far a character or a line may stand from its measured place, points.
const NEAR: f32 = 0.5;
/// How far a border line's end may: inside the line it meets, whichever of the two fills the corner.
const CORNER: f32 = 1.0;
/// Marks whose glyph stands elsewhere in its character's width in each font: the next character's
/// place tells their width.
const ADRIFT: [char; 6] = ['\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2026}', '\u{2014}'];

/// The characters of a page's upright text with their origins, spaces left out, and its border
/// lines as boxes.
fn places(draws: &[Draw], characters: &mut Vec<(char, f32, f32)>, rules: &mut Vec<[f32; 4]>) {
    for draw in draws {
        match draw {
            Draw::Glyphs { glyphs, text, ranges, .. } => {
                // (A number's glyphs come without their ranges: one each for its characters.)
                let shown: Vec<&str> = if ranges.is_empty() {
                    text.char_indices().map(|(at, c)| &text[at..at + c.len_utf8()]).collect()
                } else {
                    ranges.iter().map(|range| &text[range.clone()]).collect()
                };
                assert_eq!(glyphs.len(), shown.len(), "{text}");
                for ((_, x, y), shown) in glyphs.iter().zip(shown) {
                    characters.extend(shown.chars().filter(|c| !c.is_whitespace()).map(|c| (c, *x, *y)));
                }
            }
            Draw::Line { x0, y0, x1, y1, width, .. } => {
                let half = width / 2.0;
                rules.push(if y0 == y1 { [*x0, y0 - half, *x1, y1 + half] } else { [x0 - half, *y0, x1 + half, *y1] });
            }
            Draw::Figure { draws: items, .. } | Draw::Clipped { items, .. } => places(items, characters, rules),
            _ => {}
        }
    }
}

/// Characters as lines, top to bottom and left to right: (baseline, characters and their origins).
fn lines(mut characters: Vec<(char, f32, f32)>) -> Vec<(f32, Vec<(char, f32)>)> {
    characters.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut lines: Vec<(f32, Vec<(char, f32)>)> = Vec::new();
    for (c, x, y) in characters {
        match lines.last_mut() {
            Some((baseline, line)) if (y - *baseline).abs() < 1.0 => line.push((c, x)),
            _ => lines.push((y, vec![(c, x)])),
        }
    }
    for (_, line) in &mut lines {
        line.sort_by(|a, b| a.1.total_cmp(&b.1));
    }
    lines
}

/// Whether some of `rules` cover the measured one from end to end, and reach no farther.
fn drawn(rule: [f32; 4], rules: &[[f32; 4]]) -> bool {
    let across = usize::from(rule[2] - rule[0] < rule[3] - rule[1]);
    let same = |r: &&[f32; 4]| (r[1 - across] - rule[1 - across]).abs() < NEAR && (r[3 - across] - rule[3 - across]).abs() < NEAR;
    let mut parts: Vec<(f32, f32)> = rules.iter().filter(same).map(|r| (r[across], r[across + 2])).collect();
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut spans: Vec<(f32, f32)> = Vec::new();
    for (from, to) in parts {
        match spans.last_mut() {
            Some(span) if from - span.1 < CORNER => span.1 = span.1.max(to),
            _ => spans.push((from, to)),
        }
    }
    spans.iter().any(|(from, to)| (from - rule[across]).abs() < CORNER && (to - rule[across + 2]).abs() < CORNER)
}

fn number(value: &Value) -> f32 {
    value.as_f64().unwrap() as f32
}

/// Lays out `input/<name>.docx` of a case and lists what stands elsewhere than measured.
fn check(case: &str, name: &str) {
    kition_doc_fonts::no_system_fonts();
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../cases").join(case);
    let input = std::fs::read(folder.join(format!("input/{name}.docx"))).unwrap();
    let measured: Value = serde_json::from_slice(&std::fs::read(folder.join(format!("expected/{name}.json"))).unwrap()).unwrap();
    let doc = io::open_bytes(&format!("{name}.docx"), &input).unwrap();
    let laid = layout::layout(&doc, &mut layout::LayoutCache::new(), &Default::default());
    let pages = measured["pages"].as_array().unwrap();
    let mut wrong = Vec::new();
    if laid.pages.len() != pages.len() {
        wrong.push(format!("{} pages, not {}", laid.pages.len(), pages.len()));
    }
    for (index, (page, measured)) in laid.pages.iter().zip(pages).enumerate() {
        let (mut characters, mut rules) = (Vec::new(), Vec::new());
        places(&page_display(&doc, page, &DisplayOptions::default()), &mut characters, &mut rules);
        let laid = lines(characters);
        let expected = measured["lines"].as_array().unwrap();
        if laid.len() != expected.len() {
            wrong.push(format!("page {}: {} lines, not {}", index + 1, laid.len(), expected.len()));
        }
        for ((baseline, line), measured) in laid.iter().zip(expected) {
            let text: String = line.iter().map(|(c, _)| c).collect();
            let at = format!("page {}, line at {}", index + 1, measured["y"]);
            if text != measured["text"].as_str().unwrap() {
                wrong.push(format!("{at}: {text:?}, not {}", measured["text"]));
                continue;
            }
            if (baseline - number(&measured["y"])).abs() >= NEAR {
                wrong.push(format!("{at}: baseline {baseline}"));
            }
            let mut each = line.iter().zip(measured["x"].as_array().unwrap()).enumerate();
            let far = each.find(|(_, ((c, x), measured))| !ADRIFT.contains(c) && (x - number(measured)).abs() >= NEAR);
            if let Some((k, ((c, x), measured))) = far {
                wrong.push(format!("{at}: character {k} {c:?} at {x}, not {measured}"));
            }
        }
        for rule in measured["rules"].as_array().into_iter().flatten() {
            let rule: Vec<f32> = rule.as_array().unwrap().iter().map(number).collect();
            if !drawn([rule[0], rule[1], rule[2], rule[3]], &rules) {
                wrong.push(format!("page {}: no border line {rule:?}", index + 1));
            }
        }
    }
    assert!(wrong.is_empty(), "{name}: {} differences\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn grid_page_of_balanced_widths() {
    check("doc.layout.document-grid/grid-page", "balanced");
}

#[test]
fn grid_page_of_plain_widths() {
    check("doc.layout.document-grid/grid-page", "plain");
}

#[test]
fn marks_page_of_kerned_text() {
    check("doc.layout.punctuation-compression/marks-page", "kerned");
}

#[test]
fn marks_page_of_text_whose_marks_are_not_kerned() {
    check("doc.layout.punctuation-compression/marks-page", "unkerned");
}

#[test]
fn mixed_lines_page() {
    check("doc.layout.line-break-opportunities/mixed-lines-page", "mixed");
}

#[test]
fn labels_page() {
    check("doc.lists.bullets-numbering/labels-page", "labels");
}

#[test]
fn tables_page() {
    check("doc.layout.table-position/tables-page", "tables");
}

#[test]
fn blank_lines_page() {
    check("doc.layout.east-asian-line-height/blank-lines-page", "blank-lines");
}
