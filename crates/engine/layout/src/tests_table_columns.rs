//! The widths of a table's columns: what their cells ask for, what the table asks for, and what
//! their text needs.
use super::*;
use kition_doc_doc::Table;

/// A cell: the width it asks for, its text, how many columns it spans, and whether its text keeps to
/// one line.
type Cell = (Option<f32>, &'static str, u32, bool);

fn cell(width: f32, text: &'static str) -> Cell {
    (Some(width), text, 1, false)
}

/// A table whose grid is `grid` and whose cells are `rows`, without cell margins, asking for `width`.
fn table(width: Option<f32>, grid: &[f32], rows: &[&[Cell]]) -> Table {
    let mut table = Table::new(rows.len(), grid.len(), 400.0);
    table.grid = grid.to_vec();
    table.props.cell_insets = Some([0.0; 4]);
    table.props.width = width;
    for (row, cells) in table.rows.iter_mut().zip(rows) {
        row.cells.truncate(cells.len());
        for (cell, (width, text, span, no_wrap)) in row.cells.iter_mut().zip(*cells) {
            cell.props.width = *width;
            cell.props.span = *span;
            cell.props.no_wrap = *no_wrap;
            cell.blocks = vec![kition_doc_doc::para_block(Paragraph::with_text(text, Default::default()))];
        }
    }
    table
}

/// The widths of the cells of the last row of `table`, in a column of 468 points.
fn widths(table: Table) -> Vec<f32> {
    let last = table.rows.len() - 1;
    let mut doc = Document::new();
    doc.body = vec![Arc::new(Block::Table(table)), kition_doc_doc::para_block(Paragraph::default())];
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let cells = laid.pages[0].items.iter().filter_map(|item| match item {
        Placed::Cell { rect, row, .. } if *row == last => Some(rect.w),
        _ => None,
    });
    cells.collect()
}

#[track_caller]
fn assert_widths(table: Table, expected: &[f32]) {
    let widths = widths(table);
    assert!(widths.len() == expected.len() && widths.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.05), "{widths:?}, not {expected:?}");
}

/// How wide `text` is on one line.
fn text_width(text: &'static str) -> f32 {
    widths(table(None, &[10.0], &[&[(None, text, 1, false)]]))[0]
}

#[test]
fn columns_take_the_widths_their_cells_ask_for() {
    // The grid of a table that is not fixed has no say.
    assert_widths(table(None, &[300.0, 100.0], &[&[cell(100.0, "x"), cell(150.0, "y")]]), &[100.0, 150.0]);
    // The rows need not agree: the widest cell of a column counts.
    let rows: &[&[Cell]] = &[&[cell(150.0, "x"), cell(50.0, "y")], &[cell(100.0, "x"), cell(100.0, "y")]];
    assert_widths(table(None, &[100.0, 100.0], rows), &[150.0, 100.0]);
    // A column nobody asks a width for is as wide as its widest line.
    let words = "some words on a line";
    let automatic = table(None, &[200.0, 200.0], &[&[cell(100.0, "x"), (None, words, 1, false)]]);
    assert_widths(automatic, &[100.0, text_width(words)]);
    // A column is never narrower than its longest word.
    let word = "Incomprehensibilities";
    assert_widths(table(None, &[40.0, 100.0], &[&[cell(40.0, word), cell(100.0, "y")]]), &[text_width(word), 100.0]);
}

#[test]
fn a_tables_own_width_is_what_its_columns_add_up_to() {
    let asked: &[&[Cell]] = &[&[cell(50.0, "x"), cell(100.0, "y")]];
    assert_widths(table(Some(300.0), &[50.0, 100.0], asked), &[100.0, 200.0]);
    // What is left goes to the columns nobody asks a width for.
    let open: &[&[Cell]] = &[&[cell(100.0, "x"), (None, "y", 1, false)]];
    assert_widths(table(Some(300.0), &[150.0, 150.0], open), &[100.0, 200.0]);
    // A narrower table takes the excess from what each column has over its longest word.
    let word = "Incomprehensibilities";
    let (need, letter) = (text_width(word), text_width("x"));
    let excess = need + 20.0 + 200.0 - 200.0;
    let (spare, other) = (20.0, 200.0 - letter);
    let share = excess / (spare + other);
    let narrowed = table(Some(200.0), &[100.0, 100.0], &[&[(Some(need + 20.0), word, 1, false), cell(200.0, "x")]]);
    assert_widths(narrowed, &[need + 20.0 - spare * share, 200.0 - other * share]);
    // A word too long for the table widens it, but not past its room.
    let long: &'static str = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz";
    let wide = widths(table(Some(200.0), &[100.0, 100.0], &[&[cell(100.0, long), cell(100.0, "x")]]));
    assert!((wide.iter().sum::<f32>() - 468.0).abs() < 0.05, "{wide:?}");
}

#[test]
fn a_fixed_tables_columns_are_its_grid() {
    for width in [None, Some(250.0), Some(600.0)] {
        let mut fixed = table(width, &[80.0, 170.0], &[&[cell(50.0, "Incomprehensibilities"), cell(100.0, "y")]]);
        fixed.props.fixed = true;
        assert_widths(fixed, &[80.0, 170.0]);
    }
    // A share of the page's width still scales it.
    let mut fixed = table(None, &[100.0, 200.0], &[&[cell(50.0, "x"), cell(100.0, "y")]]);
    (fixed.props.fixed, fixed.props.width_pct) = (true, Some(50.0));
    assert_widths(fixed, &[78.0, 156.0]);
}

#[test]
fn a_cell_kept_to_one_line_keeps_the_width_it_asks_for() {
    let firm = (Some(200.0), "x", 1, true);
    assert_widths(table(Some(300.0), &[150.0, 150.0], &[&[firm, cell(200.0, "y")]]), &[200.0, 100.0]);
}

#[test]
fn a_cell_over_several_columns_widens_the_last_of_them() {
    // The title asks for more than the columns below it have.
    let title = |width: f32, text: &'static str| (Some(width), text, 2, false);
    let below: &[Cell] = &[cell(120.0, "x"), cell(80.0, "y")];
    assert_widths(table(None, &[100.0, 100.0], &[&[title(200.0, "t")], below]), &[120.0, 80.0]);
    assert_widths(table(None, &[100.0, 100.0], &[&[title(260.0, "t")], below]), &[120.0, 140.0]);
    // The first column nobody asks a width for takes it instead.
    let open: &[Cell] = &[(None, "x", 1, false), cell(80.0, "y")];
    assert_widths(table(None, &[100.0, 100.0], &[&[title(260.0, "t")], open]), &[180.0, 80.0]);
}

#[test]
fn cells_over_different_columns_say_how_wide_each_is() {
    let over = |width: f32| -> Cell { (Some(width), "x", 2, false) };
    let each: &[Cell] = &[(None, "x", 1, false); 5];
    // A column is as wide as the sides of the cells over it stand apart, whichever row comes first.
    let (three, two): (&[Cell], &[Cell]) = (&[cell(144.0, "x"), over(144.0), cell(144.0, "x")], &[over(216.0), over(216.0)]);
    for rows in [[three, two, &each[..4]], [two, three, &each[..4]]] {
        assert_widths(table(None, &[108.0; 4], &rows), &[144.0, 72.0, 72.0, 144.0]);
    }
    let (first, second): (&[Cell], &[Cell]) = (&[cell(50.0, "x"), over(100.0), over(130.0)], &[over(110.0), over(120.0), cell(45.0, "x")]);
    assert_widths(table(None, &[50.0; 5], &[first, second, each]), &[50.0, 60.0, 40.0, 80.0, 50.0]);
}

#[test]
fn a_title_too_long_for_its_columns_widens_them_by_what_they_ask_for() {
    let word = "Incomprehensibilities";
    let below: &[Cell] = &[cell(20.0, "x"), cell(40.0, "x")];
    let (need, letter) = (text_width(word), text_width("x"));
    let lacking = need - 2.0 * letter;
    let expected = [letter + lacking / 3.0, letter + lacking * 2.0 / 3.0];
    assert_widths(table(None, &[20.0, 40.0], &[&[(None, word, 2, false)], below]), &expected);
}

#[test]
fn columns_narrowed_to_the_page_keep_their_cells_margins() {
    // Two words wider than the page together: what is between the margins of each column shrinks
    // alike.
    let (short, long): (&'static str, &'static str) =
        ("abcdefghijklmnopqrstuvwxyzabcdefghijklmnopq", "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz");
    let mut narrowed = table(None, &[300.0, 300.0], &[&[cell(100.0, short), cell(100.0, long)]]);
    narrowed.props.cell_insets = Some([0.0, 20.0, 0.0, 20.0]);
    let found = widths(narrowed);
    let (a, b) = (text_width(short), text_width(long));
    assert!(a + b > 468.0 && found.iter().sum::<f32>() < 510.0, "{found:?}");
    assert!(((found[0] - 40.0) / (found[1] - 40.0) - a / b).abs() < 0.005, "{found:?} for {a} and {b}");
}

#[test]
fn columns_stored_for_words_too_wide_for_the_page_are_kept_under_a_title() {
    let (short, long): (&'static str, &'static str) =
        ("abcdefghijklmnopqrstuvwxyzabcdefghijklmnopq", "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz");
    let below: &[Cell] = &[cell(100.0, short), cell(100.0, long)];
    let over: &[Cell] = &[(Some(200.0), "t", 2, false)];
    assert_widths(table(None, &[168.0, 300.0], &[over, below]), &[168.0, 300.0]);
    // Columns that do not add up to the page's width are worked out, and so are those of a table without a
    // cell over several of them.
    let found = widths(table(None, &[168.0, 200.0], &[over, below]));
    assert!((found[0] - 168.0).abs() > 1.0, "{found:?}");
    let found = widths(table(None, &[168.0, 300.0], &[below]));
    assert!((found[0] - 168.0).abs() > 1.0, "{found:?}");
}

#[test]
fn a_table_set_wider_than_its_room_is_as_wide_as_its_columns_need() {
    let word: &'static str = "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz";
    let need = text_width(word);
    let rows: &[&[Cell]] = &[&[cell(150.0, word), (Some(200.0), "x", 1, true), (Some(200.0), "y", 1, true)]];
    assert!(need > 200.0 && need < 468.0, "{need}");
    assert_widths(table(Some(550.0), &[150.0, 200.0, 200.0], rows), &[need, 200.0, 200.0]);
    // One set no wider than its room stays in it.
    let found = widths(table(Some(460.0), &[150.0, 200.0, 200.0], rows));
    assert!((found.iter().sum::<f32>() - 468.0).abs() < 0.05, "{found:?}");
}

#[test]
fn a_cell_over_several_columns_kept_to_one_line_keeps_them_as_wide_together() {
    let below: &[Cell] = &[cell(200.0, "x"), cell(200.0, "y"), cell(200.0, "z")];
    let over = |width: f32, whole: bool| {
        let title: &[Cell] = &[(Some(width), "t", 2, whole), cell(200.0, "u")];
        widths(table(None, &[200.0; 3], &[title, below]))
    };
    let even = over(400.0, false);
    assert!(even.iter().all(|w| (w - 156.0).abs() < 0.5), "{even:?}");
    // The two under it keep what it asks for; the third gives all there is to give.
    let found = over(400.0, true);
    assert!((found[0] - 200.0).abs() < 0.05 && (found[1] - 200.0).abs() < 0.05 && (found[2] - 68.0).abs() < 0.05, "{found:?}");
    // Asking for less, it lets them give some of it.
    let found = over(300.0, true);
    assert!((found[0] - found[1]).abs() < 0.5 && found[0] > 156.5 && found[0] < 199.0, "{found:?}");
    assert!((found.iter().sum::<f32>() - 468.0).abs() < 0.05, "{found:?}");
}

#[test]
fn a_currency_sign_and_its_amount_are_one_word_of_a_column() {
    let amount: &'static str = "$            1,234";
    let found = widths(table(Some(300.0), &[40.0, 260.0], &[&[cell(40.0, amount), cell(260.0, "x")]]));
    assert!((found[0] - text_width(amount)).abs() < 0.05, "{found:?}");
    // Other text parts at its spaces.
    let found = widths(table(Some(300.0), &[40.0, 260.0], &[&[cell(40.0, "a            1,234"), cell(260.0, "x")]]));
    assert!((found[0] - 40.0).abs() < 0.05, "{found:?}");
}
