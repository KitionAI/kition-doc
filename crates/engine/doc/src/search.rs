//! A paragraph's text as a search reads it, and where a match in it is in the paragraph.

use crate::para::{OBJ, Paragraph};

/// A paragraph's text as a search reads it ([`Paragraph::searched`]).
pub struct Searched {
    pub text: String,
    pieces: Vec<Piece>,
}

/// A piece of the paragraph's text in [`Searched::text`].
struct Piece {
    /// Where it starts in the text searched, and in the paragraph.
    at: usize,
    off: usize,
    /// Whether deleted text stands before it (or nothing): no match runs across.
    after_cut: bool,
}

impl Searched {
    /// The stretches of the text a match lies within.
    pub fn stretches(&self) -> Vec<std::ops::Range<usize>> {
        let mut starts: Vec<usize> = self.pieces.iter().filter(|p| p.after_cut).map(|p| p.at).collect();
        starts.push(self.text.len());
        starts.windows(2).filter_map(|w| Some(*w.first()?..*w.get(1)?)).collect()
    }
    /// Where `from..to` of the text (not empty) is in the paragraph: from its first character to
    /// after its last, with the markers between them and none beside them.
    pub fn place(&self, from: usize, to: usize) -> (usize, usize) {
        let piece = |i: usize| self.pieces.get(i.saturating_sub(1)).map_or((0, 0), |p| (p.at, p.off));
        let (at, off) = piece(self.pieces.partition_point(|p| p.at <= from));
        let (at_end, off_end) = piece(self.pieces.partition_point(|p| p.at < to));
        (off + from.saturating_sub(at), off_end + to.saturating_sub(at_end))
    }
}

impl Paragraph {
    /// The text a search reads: without the markers of comments and bookmarks, which no reader sees,
    /// so a phrase is found whichever end of one is inside it; with `live`, without tracked
    /// deletions too.
    pub fn searched(&self, live: bool) -> Searched {
        let mut out = Searched { text: String::with_capacity(self.text.len()), pieces: Vec::new() };
        let mut k = 0usize;
        // Whether the piece being read goes on, and whether a deletion stands before the next one.
        let (mut open, mut cut) = (false, true);
        for (r, c) in self.run_ranges() {
            let deleted = live && c.del.is_some();
            for (i, ch) in self.text.get(r.clone()).unwrap_or_default().char_indices() {
                let object = (ch == OBJ).then(|| self.objects.get(k)).flatten();
                k += usize::from(ch == OBJ);
                if deleted {
                    (open, cut) = (false, true);
                } else if object.is_some_and(|o| o.is_comment_marker() || o.bookmark().is_some()) {
                    open = false;
                } else {
                    if !open {
                        out.pieces.push(Piece { at: out.text.len(), off: r.start + i, after_cut: cut });
                        (open, cut) = (true, false);
                    }
                    out.text.push(ch);
                }
            }
        }
        out
    }
}
