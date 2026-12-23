//! Whitespace capacity of full-width punctuation and of the automatic gaps between East Asian
//! and Latin text when character compression is enabled, and the marks that may hang past the
//! right edge at a line end (`overflowPunct`).

use std::ops::Range;

use unicode_script::{Script, UnicodeScript};

use crate::para::{ClKind, Cluster, StyleRun};

/// The share of a full-width mark's size it gives up to fit a line: half, and a line gives up no
/// more than its largest mark's half in all ([`apply`]) (calibrated: one 10.5 pt comma absorbs
/// 4.7 pt, four absorb 4.7 pt but not 5.7 pt, two 20 pt marks absorb 10 pt but not 11 pt).
const SQUEEZE: f32 = 0.5;

pub(super) fn capacities(clusters: &[Cluster], styles: &[StyleRun], text: &str, mode: Option<&str>) -> Vec<f32> {
    if !matches!(mode, Some("compressPunctuation" | "compressPunctuationAndJapaneseKana")) {
        return Vec::new();
    }
    clusters
        .iter()
        .map(|cluster| {
            let character = text.get(cluster.start..cluster.end).and_then(|text| text.chars().next());
            if cluster.kind != ClKind::Text
                || !character.is_some_and(|c| matches!(c as u32, 0x3001 | 0x3002 | 0xff01 | 0xff0c | 0xff0e | 0xff1a | 0xff1b | 0xff1f))
            {
                return 0.0;
            }
            let size = styles.get(cluster.style as usize).map_or(0.0, |style| style.size);
            if cluster.adv.is_finite() && size.is_finite() { cluster.adv.min(size).max(0.0) * SQUEEZE } else { 0.0 }
        })
        .collect()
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

/// Remove only the overflow, distributed proportionally across punctuation whitespace, up to the
/// largest mark's capacity in all. Glyph advances stay intact; line positions carry the reduced
/// character boxes.
pub(super) fn apply(capacities: &[f32], range: Range<usize>, positions: &mut [f32], overflow: f32) -> f32 {
    if !overflow.is_finite() || overflow <= 0.0 {
        return 0.0;
    }
    let capacities = capacities.get(range).unwrap_or(&[]);
    let total: f32 = capacities.iter().sum();
    if total <= 0.0 {
        return 0.0;
    }
    let cap = capacities.iter().copied().fold(0.0f32, f32::max);
    let ratio = (overflow.min(cap) / total).min(1.0);
    let mut removed = 0.0;
    for (index, capacity) in capacities.iter().enumerate() {
        if let Some(position) = positions.get_mut(index) {
            *position -= removed;
        }
        removed += capacity * ratio;
    }
    if let Some(position) = positions.last_mut() {
        *position -= removed;
    }
    removed
}

/// What full-width punctuation does at a line's end: how much each cluster can give up
/// ([`capacities`]) and whether it may hang past the right edge.
pub(super) struct Marks {
    pub squeeze: Vec<f32>,
    pub hang: Vec<bool>,
    /// What the automatic gap before each cluster gives up, and how far past the edge the
    /// cluster may reach for the gaps to bring it back ([`gaps`]).
    pub gaps: Vec<f32>,
    pub reach: Vec<f32>,
    /// Whether each cluster spreads on a justified line ([`spreads`]).
    pub spread: Vec<bool>,
    /// Whether each cluster gives up its blank left half at a line's start ([`openers`]).
    pub open: Vec<bool>,
    /// The first cluster of the paragraph's blank end ([`blank_end`]).
    pub blank_from: usize,
    /// Whether each cluster is a mark set closer to the next one ([`tighten`]). Empty when no
    /// text is kerned.
    pub tight: Vec<bool>,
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

/// Whether each cluster is a closing mark that may hang past the right edge at a line's end
/// (ideographic comma and full stop, full-width comma and full stop), when the paragraph lets
/// punctuation overflow and the mark's East Asian language is Chinese, Japanese or Korean (nothing
/// hangs in text of another East Asian language, or none). Where marks are kerned (`kerned`: which
/// clusters are double-byte), every closing mark whose blank half comes after its ink hangs:
/// brackets, quotation marks, colons and exclamation marks too, a question mark not. Empty when the
/// paragraph doesn't let punctuation overflow.
pub(super) fn hangers(clusters: &[Cluster], styles: &[StyleRun], text: &str, overflow: bool, kerned: Option<&[bool]>) -> Vec<bool> {
    if !overflow {
        return Vec::new();
    }
    let closes = |k: usize, cluster: &Cluster, mark: char| {
        mark != '·' && BLANK_AFTER.contains(mark) && kerned.is_some_and(|wide| wide.get(k) == Some(&true)) && is_kerned(cluster, styles)
    };
    clusters
        .iter()
        .enumerate()
        .map(|(k, cluster)| {
            let character = text.get(cluster.start..cluster.end).and_then(|text| text.chars().next());
            let east_asian = styles.get(cluster.style as usize).and_then(|style| style.rc.lang_ea.as_deref()).is_some_and(|lang| {
                let lang = lang.get(..2).unwrap_or("");
                lang.eq_ignore_ascii_case("zh") || lang.eq_ignore_ascii_case("ja") || lang.eq_ignore_ascii_case("ko")
            });
            east_asian
                && cluster.kind == ClKind::Text
                && character.is_some_and(|c| matches!(c as u32, 0x3001 | 0x3002 | 0xff0c | 0xff0e) || closes(k, cluster, c))
        })
        .collect()
}
