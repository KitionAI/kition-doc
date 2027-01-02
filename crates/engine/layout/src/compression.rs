//! Whitespace capacity of full-width punctuation and of the automatic gaps between East Asian
//! and Latin text when character compression is enabled, and the marks that may hang past the
//! right edge at a line end (`overflowPunct`).

use std::ops::Range;

use unicode_script::{Script, UnicodeScript};

use crate::para::{ClKind, Cluster, StyleRun};

/// The share of a full-width mark's size it gives up to fit a line: half. What they give up it for,
/// the character that doesn't fit, says how much of it a line takes ([`Marks::bound`],
/// [`Marks::reach_past`]).
const SQUEEZE: f32 = 0.5;

/// Full-width marks that give up the blank half after their ink.
const GIVES_AFTER: &str = "、。，．：；！）》〉」』】〕］｝〗";

/// Full-width marks that give up the blank half before their ink, so they move closer to the text
/// before them themselves. Quotation marks and the question mark keep their width.
const GIVES_BEFORE: &str = "（《〈「『【〔［｛〖";

/// What each cluster gives up to fit a line ([`SQUEEZE`]). Empty without character compression.
pub(super) fn capacities(clusters: &[Cluster], styles: &[StyleRun], text: &str, mode: Option<&str>) -> Vec<f32> {
    if !matches!(mode, Some("compressPunctuation" | "compressPunctuationAndJapaneseKana")) {
        return Vec::new();
    }
    clusters
        .iter()
        .map(|cluster| {
            let character = text.get(cluster.start..cluster.end).and_then(|text| text.chars().next());
            if cluster.kind != ClKind::Text || !character.is_some_and(|c| GIVES_AFTER.contains(c) || GIVES_BEFORE.contains(c)) {
                return 0.0;
            }
            let size = styles.get(cluster.style as usize).map_or(0.0, |style| style.size);
            if cluster.adv.is_finite() && size.is_finite() { cluster.adv.min(size).max(0.0) * SQUEEZE } else { 0.0 }
        })
        .collect()
}

/// The narrowest a space gets to fit a line, in em.
const SPACE_LEAST: f32 = 0.25;

/// What each space gives up to fit a line with single-byte and double-byte widths `balanced` and
/// character compression on, in any font: what it has above a quarter of an em, and half the letter
/// spacing after it. The spaces in `firm` keep their width, and so do ideographic ones, which are
/// double-byte. Empty when none gives up anything.
pub(super) fn spaces(clusters: &[Cluster], styles: &[StyleRun], text: &str, firm: &[u32], balanced: bool, mode: Option<&str>) -> Vec<f32> {
    if !balanced || !matches!(mode, Some("compressPunctuation" | "compressPunctuationAndJapaneseKana")) {
        return Vec::new();
    }
    let give = |(index, cluster): (usize, &Cluster)| {
        let narrows =
            cluster.kind == ClKind::Space && text.get(cluster.start..cluster.end) != Some("\u{3000}") && firm.binary_search(&(index as u32)).is_err();
        let style = styles.get(cluster.style as usize).filter(|_| narrows);
        let give = style.map_or(0.0, |style| cluster.adv - style.rc.spacing / 2.0 - style.size * style.width_scale * SPACE_LEAST);
        if give.is_finite() { give.max(0.0) } else { 0.0 }
    };
    let give: Vec<f32> = clusters.iter().enumerate().map(give).collect();
    if give.iter().any(|give| *give > 0.0) { give } else { Vec::new() }
}

/// Take the overflow of the clusters in `range`, whose text ends at `end`, back from the spaces
/// from `from` on, in proportion to what each gives up, as far as it goes; the marks ([`apply`])
/// take what is left. The `last` of it is the blank half of a mark that ends the text, which goes
/// before the spaces give up anything. Spaces after the text hang past the line and are left alone.
pub(super) fn apply_spaces(
    marks: &Marks,
    range: Range<usize>,
    from: Option<usize>,
    positions: &mut [f32],
    end: f32,
    overflow: f32,
    last: f32,
) -> f32 {
    let overflow = overflow - last;
    let Some(from) = from.filter(|_| overflow.is_finite() && overflow > 0.0) else { return 0.0 };
    let give = |index: usize, position: f32| marks.spaces.get(index).copied().filter(|_| index >= from && position < end - 0.01).unwrap_or(0.0);
    let total: f32 = range.clone().zip(positions.iter()).map(|(index, position)| give(index, *position)).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let ratio = (overflow / total).min(1.0);
    let mut removed = 0.0;
    for (index, position) in range.zip(positions.iter_mut()) {
        let own = give(index, *position) * ratio;
        *position -= removed;
        removed += own;
    }
    if let Some(position) = positions.last_mut() {
        *position -= removed;
    }
    removed
}

/// The share of an automatic East Asian–Latin gap it gives up to fit a line, with character
/// compression on (calibrated at 10.5 pt: lines with one to three
/// quarter-em gaps take back 1.25 pt per gap; without compression they take back none).
const GAP_SQUEEZE: f32 = 0.48;

/// How far past the right edge an ideograph may reach for the gaps before it to bring it back,
/// as a share of its advance; another character comes back only if it starts inside the line
/// (same calibration: a final 10.5 pt ideograph takes back 3.2 to 4.7 pt, a final digit as much
/// as its advance).
const IDEOGRAPH_REACH: f32 = 0.35;

/// What each cluster's automatic gap before it gives up, and how much overflow the gaps may take
/// back when the cluster ends a line ([`GAP_SQUEEZE`], [`IDEOGRAPH_REACH`]). Empty without
/// character compression.
pub(super) fn gaps(clusters: &[Cluster], text: &str, spacing: &[f32], mode: Option<&str>) -> (Vec<f32>, Vec<f32>) {
    if !matches!(mode, Some("compressPunctuation" | "compressPunctuationAndJapaneseKana")) || spacing.iter().all(|gap| *gap <= 0.0) {
        return (Vec::new(), Vec::new());
    }
    let squeeze = clusters
        .iter()
        .enumerate()
        .map(|(index, _)| spacing.get(index).copied().filter(|gap| gap.is_finite()).unwrap_or(0.0).max(0.0) * GAP_SQUEEZE)
        .collect();
    let reach = clusters
        .iter()
        .map(|cluster| {
            let ideograph = text
                .get(cluster.start..cluster.end)
                .and_then(|text| text.chars().next())
                .is_some_and(|c| matches!(c.script(), Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul | Script::Bopomofo));
            let advance = if cluster.adv.is_finite() { cluster.adv.max(0.0) } else { 0.0 };
            if ideograph { advance * IDEOGRAPH_REACH } else { advance }
        })
        .collect();
    (squeeze, reach)
}

/// Take the overflow back from the line's automatic gaps (`(cluster, capacity)`, in order),
/// in proportion to their capacities; the gap before a cluster moves it and everything after.
pub(super) fn apply_gaps(gaps: &[(usize, f32)], first: usize, positions: &mut [f32], overflow: f32) -> f32 {
    if !overflow.is_finite() || overflow <= 0.0 {
        return 0.0;
    }
    let total: f32 = gaps.iter().map(|(_, capacity)| capacity).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let ratio = (overflow / total).min(1.0);
    let mut removed = 0.0;
    let mut next = gaps.iter().peekable();
    for (offset, position) in positions.iter_mut().enumerate() {
        while let Some((_, capacity)) = next.next_if(|(cluster, _)| *cluster <= first + offset) {
            removed += capacity * ratio;
        }
        *position -= removed;
    }
    removed
}

/// Remove only the overflow, distributed proportionally across punctuation whitespace, as far as it
/// goes. Glyph advances stay intact; line positions carry the reduced character boxes. An opening
/// mark moves itself. The mark `last` that ends the line gives up all it can before the others do.
pub(super) fn apply(marks: &Marks, range: Range<usize>, last: Option<usize>, positions: &mut [f32], overflow: f32) -> f32 {
    if !overflow.is_finite() || overflow <= 0.0 {
        return 0.0;
    }
    let before = marks.before.get(range.clone()).unwrap_or(&[]);
    let last = last.and_then(|last| last.checked_sub(range.start));
    let capacities = marks.squeeze.get(range).unwrap_or(&[]);
    let most = last.and_then(|last| capacities.get(last)).copied().unwrap_or(0.0);
    let others = capacities.iter().sum::<f32>() - most;
    let at_end = overflow.min(most);
    let ratio = if others > 0.0 { ((overflow - at_end) / others).min(1.0) } else { 0.0 };
    let mut removed = 0.0;
    for (index, capacity) in capacities.iter().enumerate() {
        let given = if Some(index) == last { at_end } else { capacity * ratio };
        let own = if before.get(index) == Some(&true) { given } else { 0.0 };
        if let Some(position) = positions.get_mut(index) {
            *position -= removed + own;
        }
        removed += given;
    }
    if let Some(position) = positions.last_mut() {
        *position -= removed;
    }
    removed
}

/// Which clusters give up the blank half before their ink. Empty when nothing is squeezed.
pub(super) fn give_before(clusters: &[Cluster], text: &str, squeeze: &[f32]) -> Vec<bool> {
    if squeeze.is_empty() {
        return Vec::new();
    }
    let mark = |cluster: &Cluster| text.get(cluster.start..cluster.end).and_then(|text| text.chars().next());
    clusters.iter().map(|cluster| mark(cluster).is_some_and(|c| GIVES_BEFORE.contains(c))).collect()
}

/// What full-width punctuation does at a line's end: how much each cluster can give up
/// ([`capacities`]) and whether it may hang past the right edge.
pub(super) struct Marks {
    pub squeeze: Vec<f32>,
    /// Whether each cluster gives up the blank half before its ink ([`give_before`]).
    pub before: Vec<bool>,
    pub hang: Vec<bool>,
    /// What the automatic gap before each cluster gives up, and how far past the edge the
    /// cluster may reach for the gaps to bring it back ([`gaps`]).
    pub gaps: Vec<f32>,
    pub reach: Vec<f32>,
    /// What each space gives up, before the marks inside the line do ([`spaces`]).
    pub spaces: Vec<f32>,
    /// Whether each cluster spreads on a justified line ([`spreads`]).
    pub spread: Vec<bool>,
    /// Whether each cluster gives up its blank left half at a line's start ([`openers`]).
    pub open: Vec<bool>,
    /// The last cluster before each one that is no marker ([`previous`]).
    pub previous: Vec<Option<usize>>,
    /// The first cluster of the paragraph's blank end ([`blank_end`]).
    pub blank_from: usize,
    /// Whether each cluster is a mark set closer to the next one ([`tighten`]). Empty when no
    /// text is kerned.
    pub tight: Vec<bool>,
}

impl Marks {
    /// Whether cluster `k` can't be parted from the text before it on the line from `c0` on: a letter
    /// inside a word, a closing mark, the character after an opening one.
    pub(super) fn bound(&self, clusters: &[Cluster], c0: usize, k: usize) -> bool {
        if clusters.get(k).is_none_or(|cluster| cluster.kind == ClKind::Marker) {
            return false;
        }
        let before = clusters.get(c0..k).unwrap_or(&[]);
        // Markers between the two take no room, but a line may end at one.
        let parted = before.iter().rev().find_map(|cluster| (cluster.break_after || cluster.kind != ClKind::Marker).then_some(cluster.break_after));
        parted == Some(false)
    }

    /// The first letter of the word (not an East Asian one) cluster `k` is a letter of, on the line from
    /// `c0` on.
    pub(super) fn word_start(&self, clusters: &[Cluster], c0: usize, k: usize) -> Option<usize> {
        let letter = |k: &usize| {
            clusters.get(*k).is_some_and(|cluster| cluster.kind == ClKind::Text)
                && self.spread.get(*k) != Some(&true)
                && self.squeeze.get(*k).is_none_or(|squeeze| *squeeze <= 0.0)
                && self.hang.get(*k) != Some(&true)
        };
        (c0..=k).rev().take_while(letter).last()
    }

    /// How far past the right edge cluster `k`, which a line may start with, may reach for the marks
    /// before it to bring it back: half the width of the character before it with the automatic gap
    /// after that, and no further than it is wide itself. After a space they give all they can for it.
    pub(super) fn reach_past(&self, clusters: &[Cluster], c0: usize, k: usize) -> f32 {
        let advance = |cluster: &Cluster| if cluster.adv.is_finite() { cluster.adv.max(0.0) } else { 0.0 };
        let gap = self.gaps.get(k).map_or(0.0, |squeeze| squeeze / GAP_SQUEEZE);
        match clusters.get(k).zip(self.text_before(clusters, c0, k)) {
            Some((_, before)) if before.kind == ClKind::Space => f32::INFINITY,
            Some((cluster, before)) if cluster.kind == ClKind::Text => ((advance(before) + gap) * SQUEEZE).min(advance(cluster)),
            _ => 0.0,
        }
    }

    /// Whether a space is before cluster `k` on the line from `c0` on.
    pub(super) fn after_space(&self, clusters: &[Cluster], c0: usize, k: usize) -> bool {
        self.text_before(clusters, c0, k).is_some_and(|before| before.kind == ClKind::Space)
    }

    /// The first of the spaces before cluster `k` on the line from `c0` on.
    pub(super) fn space_start(&self, clusters: &[Cluster], c0: usize, k: usize) -> Option<usize> {
        (c0..k)
            .rev()
            .take_while(|k| clusters.get(*k).is_some_and(|cluster| matches!(cluster.kind, ClKind::Space | ClKind::Marker)))
            .filter(|k| clusters.get(*k).is_some_and(|cluster| cluster.kind == ClKind::Space))
            .last()
    }

    /// The cluster before `k` on the line from `c0` on that is no marker.
    fn text_before<'a>(&self, clusters: &'a [Cluster], c0: usize, k: usize) -> Option<&'a Cluster> {
        clusters.get((*self.previous.get(k)?).filter(|before| *before >= c0)?)
    }
}

/// The last cluster before each one that is no marker.
pub(super) fn previous(clusters: &[Cluster]) -> Vec<Option<usize>> {
    let mut last = None;
    (clusters.iter().enumerate())
        .map(|(k, cluster)| {
            let before = last;
            if cluster.kind != ClKind::Marker {
                last = Some(k);
            }
            before
        })
        .collect()
}

/// Full-width marks whose blank half comes after their ink.
const BLANK_AFTER: &str = "、。，．：；！”’）》〉」』】〕］｝·";

/// Whether text of `cluster` is kerned (`w:kern`).
fn is_kerned(cluster: &Cluster, styles: &[StyleRun]) -> bool {
    styles.get(cluster.style as usize).is_some_and(|st| st.rc.kern > 0.0 && st.size > 0.0 && st.rc.size >= st.rc.kern)
}

/// Full-width marks whose blank half comes before their ink.
const BLANK_BEFORE: &str = "“‘（《〈「『【〔［｛";

/// Sets neighbouring full-width marks closer where both are kerned (`w:kern`): the blank half
/// between a closing mark and the mark after it goes, and so does the one between two opening
/// marks. Between a closing and an opening mark, each with a blank half there, the closing one's
/// goes. The first mark's advance carries the change; question marks, dashes and ellipses take no part,
/// nor does one that isn't `double_byte` (a quotation mark of the Latin font). Returns which marks
/// were set closer.
pub(super) fn tighten(clusters: &mut [Cluster], styles: &[StyleRun], text: &str, double_byte: &[bool]) -> Vec<bool> {
    // Each mark's advance, and whether its blank half comes after its ink.
    let marks: Vec<Option<(f32, bool)>> = clusters
        .iter()
        .enumerate()
        .map(|(k, c)| {
            if c.kind != ClKind::Text || !double_byte.get(k).copied().unwrap_or(false) || !is_kerned(c, styles) {
                return None;
            }
            let mark = text.get(c.start..c.end)?.chars().next()?;
            let after = BLANK_AFTER.contains(mark);
            (after || BLANK_BEFORE.contains(mark)).then_some((c.adv, after))
        })
        .collect();
    let mut tight = vec![false; clusters.len()];
    let mut before: Option<(usize, f32, bool)> = None;
    for (k, mark) in marks.iter().enumerate() {
        if clusters.get(k).is_some_and(|c| c.kind == ClKind::Marker) {
            continue;
        }
        if let (Some((first, advance, after)), Some((next, next_after))) = (before, *mark) {
            let blank = match (after, next_after) {
                (true, _) => advance / 2.0,
                (false, false) => next / 2.0,
                // An opening mark and the closing one it goes with: no blank between them.
                (false, true) => 0.0,
            };
            if blank > 0.0
                && let Some(c) = clusters.get_mut(first)
                && let Some(set) = tight.get_mut(first)
            {
                c.adv = (advance - blank).max(0.0);
                *set = true;
            }
        }
        before = mark.map(|(advance, after)| (k, advance, after));
    }
    tight
}

/// Where the paragraph's blank end starts: nothing but spaces, ideographic spaces and tabs from
/// there on.
pub(super) fn blank_end(clusters: &[Cluster], text: &str) -> usize {
    let blank = |c: &Cluster| match c.kind {
        ClKind::Space | ClKind::Tab | ClKind::Marker => true,
        ClKind::Text => text.get(c.start..c.end) == Some("\u{3000}"),
        _ => false,
    };
    clusters.iter().rposition(|c| !blank(c)).map_or(0, |last| last + 1)
}

/// Whether each cluster is a full-width opening mark that gives up its blank left half at a
/// line's start (`w:topLinePunct`). Empty when the paragraph doesn't compress such marks.
pub(super) fn openers(clusters: &[Cluster], styles: &[StyleRun], text: &str, compress: bool) -> Vec<bool> {
    if !compress {
        return Vec::new();
    }
    let opening = |cluster: &Cluster, c: char| match c {
        '（' | '〔' | '［' | '｛' | '《' | '〈' | '「' | '『' | '【' | '〖' => true,
        // A quotation mark of the Latin font has no blank half.
        '“' | '‘' => styles.get(cluster.style as usize).is_some_and(|style| style.rc.uses_east_asian(c)),
        _ => false,
    };
    clusters
        .iter()
        .map(|c| c.kind == ClKind::Text && text.get(c.start..c.end).and_then(|s| s.chars().next()).is_some_and(|mark| opening(c, mark)))
        .collect()
}

/// Whether each cluster takes part in spreading a justified line: East Asian text, ideographic
/// spaces and inline objects do, as East Asian justification shares the slack between them; Latin
/// letters, digits and other text keep together, so a word is never pulled apart.
pub(super) fn spreads(clusters: &[Cluster], styles: &[StyleRun], text: &str) -> Vec<bool> {
    clusters
        .iter()
        .map(|cluster| match cluster.kind {
            ClKind::Object(_) => true,
            ClKind::Space => text.get(cluster.start..cluster.end) == Some("\u{3000}"),
            ClKind::Text => text.get(cluster.start..cluster.end).and_then(|s| s.chars().next()).is_some_and(|c| {
                crate::kinsoku::is_east_asian(c) || styles.get(cluster.style as usize).is_some_and(|style| style.rc.uses_east_asian(c))
            }),
            _ => false,
        })
        .collect()
}

/// Closing marks a line may end with past its right edge: full-width ones, except a question mark,
/// whose ink fills it, and a full-width full stop, and half-width ones, straight quotation marks not.
const HANGS: &str = "、。，：；！）》〉」』】〕］｝〗”’.,:;!?)]}";

/// Whether each cluster is a closing mark that may hang past the right edge at a line's end
/// ([`HANGS`]), when the paragraph lets punctuation overflow (`overflow`) and the mark's East Asian
/// language is Chinese, Japanese or Korean (nothing hangs in text of another East Asian language,
/// or none). Empty when the paragraph doesn't let punctuation overflow.
pub(super) fn hangers(clusters: &[Cluster], styles: &[StyleRun], text: &str, overflow: bool) -> Vec<bool> {
    if !overflow {
        return Vec::new();
    }
    clusters
        .iter()
        .map(|cluster| {
            let character = text.get(cluster.start..cluster.end).and_then(|text| text.chars().next());
            let east_asian = styles.get(cluster.style as usize).and_then(|style| style.rc.lang_ea.as_deref()).is_some_and(|lang| {
                let lang = lang.get(..2).unwrap_or("");
                lang.eq_ignore_ascii_case("zh") || lang.eq_ignore_ascii_case("ja") || lang.eq_ignore_ascii_case("ko")
            });
            east_asian && cluster.kind == ClKind::Text && character.is_some_and(|c| HANGS.contains(c))
        })
        .collect()
}
