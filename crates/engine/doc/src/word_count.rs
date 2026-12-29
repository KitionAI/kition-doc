//! How many words the document has: `kition-word-count` over its stories, with the runs the
//! document marks as East Asian (`w:hint="eastAsia"`) counted as such.

use std::borrow::Borrow;

use kition_word_count::WordCounter;

use crate::edit::Fragment;
use crate::para::{OBJ, Paragraph};
use crate::{Block, Document, MAX_TABLE_DEPTH, StoryRef};

impl Document {
    /// The words of the body, as Word Count and the status bar show them unless they include the
    /// other stories ([`Self::word_count_including_notes`]).
    pub fn word_count(&self) -> usize {
        self.words_of(&[StoryRef::Body])
    }

    /// The words of the body plus its text boxes, footnotes and endnotes.
    pub fn word_count_including_notes(&self) -> usize {
        self.words_of(&self.counted_stories())
    }

    /// The words of `stories`.
    pub fn words_of(&self, stories: &[StoryRef]) -> usize {
        let mut counter = WordCounter::new();
        for blocks in stories.iter().filter_map(|story| self.story(*story)) {
            count_blocks(blocks, &mut counter, 0);
        }
        counter.words()
    }
}

impl Fragment {
    /// The words of the fragment's text, counted as a document's are.
    pub fn word_count(&self) -> usize {
        let mut counter = WordCounter::new();
        count_blocks(&self.blocks, &mut counter, 0);
        counter.words()
    }

    /// The words of the fragment's text plus the text boxes, footnotes and endnotes in it.
    pub fn word_count_including_notes(&self) -> usize {
        self.as_document().word_count_including_notes()
    }
}

/// The paragraphs of `blocks` and of the cells of its tables, each ending its last word.
fn count_blocks<B: Borrow<Block>>(blocks: &[B], counter: &mut WordCounter, depth: usize) {
    if depth > MAX_TABLE_DEPTH {
        return;
    }
    for block in blocks {
        match Borrow::<Block>::borrow(block) {
            Block::Para(paragraph) => count_paragraph(paragraph, counter),
            Block::Table(table) => {
                for cell in table.rows.iter().flat_map(|row| &row.cells) {
                    count_blocks(&cell.blocks, counter, depth + 1);
                }
            }
        }
    }
}

/// The text [`Paragraph::plain_text`] reads, run by run: an object counts as the text it shows, and
/// one that shows none does not end the word it stands in.
fn count_paragraph(paragraph: &Paragraph, counter: &mut WordCounter) {
    let mut objects = paragraph.objects.iter();
    for (range, props) in paragraph.run_ranges() {
        let marked = props.font_hint.as_deref() == Some("eastAsia");
        let mut push = |text: &str| if marked { counter.push_east_asian(text) } else { counter.push(text) };
        let mut pieces = paragraph.text.get(range).unwrap_or_default().split(OBJ);
        push(pieces.next().unwrap_or_default());
        for piece in pieces {
            if let Some(object) = objects.next() {
                push(object.plain_text());
            }
            push(piece);
        }
    }
    counter.end_word();
}
