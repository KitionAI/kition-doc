//! A chart's trendline and error-bar kinds. The stored chart, the commands and what they read name
//! them in plain words (`exponential`, `standardError`); a chart part names them in DrawingML's
//! codes (`ST_TrendlineType`, `ST_ErrValType`), and so do the shared chart codec and its
//! description, which the engine uses inside. This module is the one place the two meet: a part's
//! codes become words as it is read into the stored chart, and words become codes only on the way
//! to the codec.

use kition_office_core::chart::ChartSpec;
use kition_office_core::stored::{Chart, ConvertError};
use serde_json::Value;

/// Trendline kinds: the word, and the code a chart part writes.
pub const TRENDLINES: [(&str, &str); 6] = [
    ("linear", "linear"),
    ("exponential", "exp"),
    ("logarithmic", "log"),
    ("polynomial", "poly"),
    ("power", "power"),
    ("movingAverage", "movingAvg"),
];

/// Error-bar amounts: the word, and the code a chart part writes. `custom` (amounts given per
/// point) is read and stored, not set by a command.
pub const ERROR_BARS: [(&str, &str); 5] =
    [("fixedValue", "fixedVal"), ("percentage", "percentage"), ("standardDeviation", "stdDev"), ("standardError", "stdErr"), ("custom", "cust")];

fn code_of(table: &[(&'static str, &'static str)], word: &str) -> Option<&'static str> {
    table.iter().find(|(w, _)| *w == word).map(|(_, c)| *c)
}

fn word_of(table: &[(&'static str, &'static str)], code: &str) -> Option<&'static str> {
    table.iter().find(|(_, c)| *c == code).map(|(w, _)| *w)
}

/// `kind` as its word; a code this kit does not know stays as the part writes it.
fn to_word(table: &[(&'static str, &'static str)], kind: &mut String) {
    if let Some(w) = word_of(table, kind) {
        *kind = w.to_string();
    }
}

/// `kind` as its code; anything else stays (the codec refuses it).
fn to_code(table: &[(&'static str, &'static str)], kind: &mut String) {
    if let Some(c) = code_of(table, kind) {
        *kind = c.to_string();
    }
}

/// Every trendline's and every set of error bars' kind of `chart`, through `trend` and `bars`.
fn each_kind(chart: &mut Chart, trend: impl Fn(&mut String), bars: impl Fn(&mut String)) {
    for s in &mut chart.series {
        for t in s.trendline.iter_mut().chain(s.more_trendlines.iter_mut()) {
            trend(&mut t.kind);
        }
        let more = s.more_error_bars.iter_mut().chain(s.more_x_error_bars.iter_mut());
        for e in s.error_bars.iter_mut().chain(s.x_error_bars.iter_mut()).chain(more) {
            bars(&mut e.kind);
        }
    }
}

/// A stored chart read from a part, its kinds in words.
pub(crate) fn stored_words(chart: &mut Chart) {
    each_kind(chart, |k| to_word(&TRENDLINES, k), |k| to_word(&ERROR_BARS, k));
}

/// What stored chart `chart` describes, as the shared codec takes it (its kinds in codes).
pub fn chart_spec(chart: &Chart) -> Result<ChartSpec, ConvertError> {
    let mut coded = chart.clone();
    each_kind(&mut coded, |k| to_code(&TRENDLINES, k), |k| to_code(&ERROR_BARS, k));
    ChartSpec::try_from(&coded)
}

/// The words a command takes: those the shared description can say.
fn taken(table: &[(&'static str, &'static str)], described: &[&str]) -> Vec<&'static str> {
    table.iter().filter(|(_, c)| described.contains(c)).map(|(w, _)| *w).collect()
}

/// Chart description `v` (`drawing.describe`'s `chart`) with its trendline and error-bar kinds in
/// words.
pub fn described_words(v: &mut Value) {
    for s in v.get_mut("series").and_then(Value::as_array_mut).into_iter().flatten() {
        for (member, table) in [("trendline", &TRENDLINES[..]), ("errorBars", &ERROR_BARS[..])] {
            if let Some(kind) = s.get_mut(member).and_then(|m| m.get_mut("kind"))
                && let Some(w) = kind.as_str().and_then(|c| word_of(table, c))
            {
                *kind = Value::from(w);
            }
        }
    }
}

/// Chart parameters `v` (a description, or `drawing.chart`'s change) with the trendline and
/// error-bar kinds of its `series` and `seriesFormat` entries, given in words (`"exponential"` or
/// `{"kind": "exponential", …}`), as the codes the shared description takes. `at`: where `v` is in
/// the command's parameters (`""`, or `"chart."`). An unknown word is refused with the words
/// taken.
pub fn taken_codes(v: &mut Value, at: &str) -> Result<(), String> {
    let described = [
        ("trendline", &TRENDLINES[..], taken(&TRENDLINES, &kition_office_core::chart::TRENDLINES)),
        ("errorBars", &ERROR_BARS[..], taken(&ERROR_BARS, &kition_office_core::chart::ERROR_BARS)),
    ];
    for list in ["series", "seriesFormat"] {
        let Some(entries) = v.get_mut(list).and_then(Value::as_array_mut) else { continue };
        for (i, s) in entries.iter_mut().enumerate() {
            for (member, table, words) in &described {
                let (kind, place) = match s.get_mut(*member) {
                    Some(Value::String(k)) => (k, format!("{at}{list}[{i}].{member}")),
                    Some(Value::Object(o)) => match o.get_mut("kind") {
                        Some(Value::String(k)) => (k, format!("{at}{list}[{i}].{member}.kind")),
                        _ => continue,
                    },
                    _ => continue,
                };
                match code_of(table, kind).filter(|_| words.contains(&kind.as_str())) {
                    Some(c) => *kind = c.to_string(),
                    None => return Err(format!("`{place}` is one of {}; got `{kind}`", words.join(", "))),
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn words_are_taken_as_codes_and_described_back_as_words() {
        let mut v = json!({ "seriesFormat": [{ "index": 0, "trendline": "movingAverage", "errorBars": { "kind": "standardError" } }] });
        assert_eq!(taken_codes(&mut v, ""), Ok(()));
        assert_eq!(v["seriesFormat"][0]["trendline"], "movingAvg");
        assert_eq!(v["seriesFormat"][0]["errorBars"]["kind"], "stdErr");
        let mut d = json!({ "series": [{ "trendline": { "kind": "poly", "order": 2 }, "errorBars": { "kind": "fixedVal", "value": 1 } }] });
        described_words(&mut d);
        assert_eq!(
            (d["series"][0]["trendline"]["kind"].clone(), d["series"][0]["errorBars"]["kind"].clone()),
            (json!("polynomial"), json!("fixedValue"))
        );
    }

    #[test]
    fn a_code_or_an_unknown_word_is_refused_with_the_words_taken() {
        let mut v = json!({ "series": [{ "name": "S", "values": [1], "trendline": "exp" }] });
        assert_eq!(
            taken_codes(&mut v, "chart."),
            Err("`chart.series[0].trendline` is one of linear, exponential, logarithmic, polynomial, power, movingAverage; got `exp`".to_string())
        );
        let mut v = json!({ "seriesFormat": [{ "index": 0, "errorBars": { "kind": "custom" } }] });
        assert_eq!(
            taken_codes(&mut v, ""),
            Err("`seriesFormat[0].errorBars.kind` is one of fixedValue, percentage, standardDeviation, standardError; got `custom`".to_string())
        );
    }
}
