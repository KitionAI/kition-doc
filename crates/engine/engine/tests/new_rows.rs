//! A list grows as it was made (`regressions/issue-new-row-look`): a new row of a table, or a new
//! column, looks as the one beside it, its words included, and the words of new rows are written with
//! them in one step.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_doc::{Block, Cell, Paragraph, Path, Pos, StoryRef, Table};
use kition_doc_engine::{Selection, Session};
use serde_json::json;

#[path = "../../../formats/docx/tests/sources/template_fields.rs"]
mod sources;

/// A table of two columns: a plain first row, and a second with a look of its own: a shaded, centred
/// cell in red with a note's raised mark at its end, and a numbered one that begins with a break.
fn session() -> Session {
    let cell = |props: &str, paragraph: &str| format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{props}</w:tcPr>{paragraph}</w:tc>");
    let plain = |text: &str| cell("", &format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"));
    let red = cell(
        r#"<w:shd w:val="clear" w:color="auto" w:fill="FFF2CC"/>"#,
        r#"<w:p><w:pPr><w:spacing w:line="360" w:lineRule="auto"/><w:jc w:val="center"/></w:pPr><w:r><w:rPr><w:rFonts w:eastAsia="SimSun"/><w:b/><w:color w:val="C00000"/><w:sz w:val="28"/></w:rPr><w:t>Chair</w:t></w:r><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:t>1</w:t></w:r></w:p>"#,
    );
    let broken = cell("", r#"<w:p><w:pPr><w:pageBreakBefore/><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:i/></w:rPr><w:t>40.00</w:t></w:r></w:p>"#);
    let body = format!(
        "<w:tbl><w:tblPr><w:tblW w:w=\"4000\" w:type=\"dxa\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{red}{broken}</w:tr></w:tbl><w:p/>",
        plain("Item"),
        plain("Price"),
    );
    let mut doc = kition_doc_docx::read(&sources::docx(&body)).unwrap();
    doc.ensure_para_ids();
    Session::new(doc)
}

fn at(s: &mut Session, row: u32, column: u32) {
    s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path(vec![0, row, column, 0]), off: 0 });
}

fn table(s: &Session) -> &Table {
    let Block::Table(table) = &*s.doc.body[0] else { panic!("the table") };
    table
}

fn paragraph(cell: &Cell) -> &Paragraph {
    cell.blocks[0].as_para().unwrap()
}

fn texts(s: &Session) -> Vec<Vec<String>> {
    table(s).rows.iter().map(|row| row.cells.iter().map(|cell| paragraph(cell).plain_text()).collect()).collect()
}

#[test]
fn new_rows_look_as_the_one_beside_them_and_hold_their_words() {
    let mut s = session();
    at(&mut s, 1, 0);
    let answer = s.run("table.insertRowBelow", &json!({ "cells": [["Desk", "120.00"], ["Lamp", ""]] })).unwrap();
    assert_eq!(answer["rows"], 2);
    assert_eq!(texts(&s), [["Item", "Price"], ["Chair1", "40.00"], ["Desk", "120.00"], ["Lamp", ""]]);
    let rows = &table(&s).rows;
    let (chair, desk) = (&rows[1].cells[0], &rows[2].cells[0]);
    assert_eq!(desk.props, chair.props, "the cell's shading and width");
    let like = |p: &Paragraph| (p.props.formatting(), p.run_ranges().next().map(|(_, look)| look.clone()));
    assert_eq!(like(paragraph(desk)), like(paragraph(chair)), "centred, in its red bold words, not in the raised mark");
    // A break before a page is that paragraph's own; the rest of it goes on.
    let price = paragraph(&rows[2].cells[1]);
    assert_eq!((price.props.align, price.props.page_break_before), (paragraph(&rows[1].cells[1]).props.align, None));
    // The empty cell waits with the look of its column.
    let empty = paragraph(&rows[3].cells[1]);
    assert_eq!((empty.mark.italic, empty.props.align), (Some(true), price.props.align));
    let ids: std::collections::BTreeSet<_> = rows.iter().flat_map(|row| &row.cells).map(|cell| paragraph(cell).props.para_id).collect();
    assert!(ids.len() >= 4, "{ids:?}");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(texts(&s), [["Item", "Price"], ["Chair1", "40.00"]], "one step to undo");
}

#[test]
fn a_row_above_and_a_column_look_as_the_one_they_go_beside() {
    let mut s = session();
    at(&mut s, 1, 0);
    s.run("table.insertRowAbove", &json!({})).unwrap();
    assert_eq!(texts(&s), [["Item", "Price"], ["", ""], ["Chair1", "40.00"]]);
    assert_eq!(paragraph(&table(&s).rows[1].cells[0]).mark.bold, Some(true));
    s.run("edit.undo", &json!({})).unwrap();
    for (command, new, like) in [("table.insertColumnRight", 1, 0), ("table.insertColumnLeft", 0, 1)] {
        at(&mut s, 1, 0);
        s.run(command, &json!({})).unwrap();
        let cells = &table(&s).rows[1].cells;
        let (new, like) = (&cells[new], &cells[like]);
        assert_eq!((&new.props.shading, paragraph(new).plain_text().as_str()), (&like.props.shading, ""), "{command}");
        assert_eq!(paragraph(new).props.align, paragraph(like).props.align, "{command}");
        let words = paragraph(like).run_ranges().next().map(|(_, look)| look.clone()).unwrap();
        assert_eq!(paragraph(new).mark, words, "{command}: what is written there looks as the words beside it");
        s.run("edit.undo", &json!({})).unwrap();
    }
}

#[test]
fn a_new_column_leaves_every_cell_the_width_of_its_columns() {
    for command in ["table.insertColumnRight", "table.insertColumnLeft"] {
        let mut s = session();
        at(&mut s, 1, 0);
        let before: f32 = table(&s).grid.iter().sum();
        s.run(command, &json!({})).unwrap();
        let table = table(&s);
        assert!(table.grid.len() == 3 && (table.grid.iter().sum::<f32>() - before).abs() < 0.01, "{command}: {:?}", table.grid);
        for row in &table.rows {
            let widths: Vec<f32> = row.cells.iter().map(|cell| cell.props.width.unwrap()).collect();
            assert!(widths.iter().zip(&table.grid).all(|(width, column)| (width - column).abs() < 0.01), "{command}: {widths:?} on {:?}", table.grid);
        }
    }
}

#[test]
fn words_that_do_not_fit_the_row_are_refused_and_nothing_is_added() {
    let mut s = session();
    at(&mut s, 1, 0);
    for (cells, says) in [
        (json!([["Desk"]]), "`cells[0]` has 1 texts, and the row at the caret has 2 cells"),
        (json!([["Desk", "1"], ["Lamp", 5]]), "`cells[1][1]` is 5: a cell's text is a string"),
        (json!([["Desk\nLamp", "1"]]), "line break"),
        (json!(["Desk"]), "`cells[0]` is \"Desk\": `cells` is the new rows' texts"),
        (json!([]), "`cells` is the new rows' texts"),
    ] {
        let error = s.run("table.insertRowBelow", &json!({ "cells": cells })).unwrap_err().to_string();
        assert!(error.contains(says) && error.contains("table.insertRowBelow"), "{error}");
    }
    assert_eq!(table(&s).rows.len(), 2);
}

/// A row added with the keyboard at the end of a table is made the same way.
#[test]
fn a_row_that_tab_adds_looks_as_the_last_one() {
    let mut s = session();
    at(&mut s, 1, 1);
    s.run("text.tab", &json!({})).unwrap();
    s.run("text.insert", &json!({ "text": "Vice chair" })).unwrap();
    assert_eq!(texts(&s)[2], ["Vice chair", ""]);
    let cells = &table(&s).rows[2].cells;
    let look = paragraph(&cells[0]).run_ranges().next().map(|(_, look)| (look.bold, look.size)).unwrap();
    assert_eq!((look, paragraph(&cells[0]).props.align), ((Some(true), Some(14.0)), paragraph(&table(&s).rows[1].cells[0]).props.align));
}

/// Rows added below the first row of a cell merged down are part of the merge, which goes on below
/// them; its words are in its first cell and are not written in the new rows.
#[test]
fn rows_added_inside_a_cell_merged_down_are_part_of_it() {
    let cell = |merge: &str, text: &str| {
        format!("<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/>{merge}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>")
    };
    let row = |merge: &str, a: &str, b: &str| format!("<w:tr>{}{}</w:tr>", cell(merge, a), cell("", b));
    let body = format!(
        "<w:tbl><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid>{}{}{}</w:tbl><w:p/>",
        row(r#"<w:vMerge w:val="restart"/>"#, "Works", "Quay"),
        row("<w:vMerge/>", "", "Wall"),
        row("", "Other", "Sign"),
    );
    let mut s = Session::new(kition_doc_docx::read(&sources::docx(&body)).unwrap());
    let merges = |s: &Session| table(s).rows.iter().map(|row| row.cells[0].props.vmerge).collect::<Vec<_>>();
    use kition_doc_doc::props::VMerge::{Continue, None as Alone, Restart};

    at(&mut s, 0, 1);
    let error = s.run("table.insertRowBelow", &json!({ "cells": [["", "Gate"], ["More", "Rail"]] })).unwrap_err().to_string();
    assert!(error.contains("`cells[1][0]` is part of the merged cell above it"), "{error}");
    assert_eq!(merges(&s), [Restart, Continue, Alone]);
    s.run("table.insertRowBelow", &json!({ "cells": [["", "Gate"], ["", "Rail"]] })).unwrap();
    assert_eq!(merges(&s), [Restart, Continue, Continue, Continue, Alone]);
    assert_eq!(texts(&s)[1..3], [["", "Gate"], ["", "Rail"]]);

    // Above the merge a new row is not in it, nor is one below a cell that is not merged.
    at(&mut s, 0, 1);
    s.run("table.insertRowAbove", &json!({ "cells": [["Plan", "Pier"]] })).unwrap();
    at(&mut s, 5, 1);
    s.run("table.insertRowBelow", &json!({ "cells": [["Last", "Lamp"]] })).unwrap();
    assert_eq!(merges(&s), [Alone, Restart, Continue, Continue, Continue, Alone, Alone]);
}

/// The words of a cell that is all a link leave neither the link nor its look to the new row's.
#[test]
fn a_row_below_a_link_has_no_link() {
    let mut s = session();
    at(&mut s, 0, 0);
    s.run("select.paragraph", &json!({})).unwrap();
    s.run("link.insert", &json!({ "url": "https://example.com/" })).unwrap();
    at(&mut s, 0, 1);
    s.run("table.insertRowBelow", &json!({ "cells": [["Desk", "1.00"]] })).unwrap();
    let look = |s: &Session, row: usize| {
        paragraph(&table(s).rows[row].cells[0]).run_ranges().next().map(|(_, look)| (look.link.is_some(), look.style.clone())).unwrap()
    };
    assert_eq!(look(&s, 0), (true, Some("Hyperlink".to_owned())));
    assert_eq!(look(&s, 1), (false, None));
}
