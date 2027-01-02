//! The shapes of VML drawings that hold text: their outline and the frame of their text.

use kition_doc_doc::drawing::{CustomPath, Geom};
use kition_doc_doc::graphic::{TextFrame, VerticalAlign};
use kition_office_core::stored::TextDirection;

use super::story::{vml_fraction, vml_frame, vml_style};
use crate::units::{MAX_LEN_PT, measure};
use crate::xml::El;

/// The adjust values of a VML shape are in parts of its width or height, this many to the whole.
const UNITS: f64 = 21_600.0;

/// An adjust value further out than this many times the shape's size is none.
const MAX_ADJUST: f64 = 1_000.0;

/// As many outlines are read from one path.
const MAX_PATHS: usize = 1_000;

/// The outline of a VML shape `w` x `h` points in size: of its element (`v:roundrect`, `v:oval`), its own
/// path, or the shape type it is of (`o:spt`, or the type it names). A rectangle otherwise.
pub(crate) fn geometry(shape: &El, w: f32, h: f32) -> Geom {
    match shape.local() {
        "roundrect" => return preset("roundRect", &[shape.attr("arcsize").map_or(0.2, vml_fraction).min(0.5)]),
        "oval" => return Geom::preset("ellipse"),
        "shape" => {}
        _ => return kition_doc_doc::drawing::rect(),
    }
    if let Some(paths) = own_path(shape) {
        return Geom::Custom { paths, source: None };
    }
    let adjust: Vec<Option<f64>> =
        shape.attr("adj").unwrap_or("").split(',').map(|v| v.trim().parse::<f64>().ok().filter(|v| v.is_finite())).collect();
    let given = |i: usize| adjust.get(i).copied().flatten();
    let at = |i: usize, default: f64| given(i).unwrap_or(default) / UNITS;
    // DrawingML measures most of them along the shorter side.
    let (w, h) = (f64::from(w).max(1.0), f64::from(h).max(1.0));
    let (across, down) = (w / w.min(h), h / w.min(h));
    match shape_type(shape) {
        2 => preset("roundRect", &[at(0, 3_600.0)]),
        5 => preset("triangle", &[at(0, 10_800.0)]),
        7 => preset("parallelogram", &[at(0, 5_400.0) * across]),
        // This one is as wide as its box at the top.
        8 => {
            let side = (at(0, 5_400.0) * UNITS).clamp(0.0, UNITS / 2.0);
            let d = format!("M 0 0 L {UNITS} 0 L {} {UNITS} L {side} {UNITS} Z", UNITS - side);
            Geom::Custom { paths: vec![CustomPath { width: UNITS, height: UNITS, d, filled: true, stroked: true, shade: None }], source: None }
        }
        9 => preset("hexagon", &[at(0, 5_400.0) * across]),
        10 => preset("octagon", &[at(0, 6_326.0)]),
        11 => preset("plus", &[at(0, 5_400.0)]),
        13 => preset("rightArrow", &[1.0 - 2.0 * at(1, 5_400.0), (1.0 - at(0, 16_200.0)) * across]),
        15 => preset("homePlate", &[(1.0 - at(0, 16_200.0)) * across]),
        16 => preset("cube", &[at(0, 5_400.0)]),
        21 => preset("plaque", &[at(0, 3_600.0)]),
        22 => preset("can", &[at(0, 5_400.0) * down]),
        55 => preset("chevron", &[(1.0 - at(0, 16_200.0)) * across]),
        65 => preset("foldedCorner", &[1.0 - at(0, 18_900.0)]),
        66 => preset("leftArrow", &[1.0 - 2.0 * at(1, 5_400.0), at(0, 5_400.0) * across]),
        67 => preset("downArrow", &[1.0 - 2.0 * at(1, 5_400.0), (1.0 - at(0, 16_200.0)) * down]),
        68 => preset("upArrow", &[1.0 - 2.0 * at(1, 5_400.0), at(0, 5_400.0) * down]),
        69 => preset("leftRightArrow", &[1.0 - 2.0 * at(1, 5_400.0), at(0, 4_320.0) * across]),
        70 => preset("upDownArrow", &[1.0 - 2.0 * at(0, 5_400.0), at(1, 4_320.0) * down]),
        // Where a callout points to, from its middle.
        number @ (61..=63 | 106) => {
            let name = type_name(number).unwrap_or("rect");
            match (given(0), given(1)) {
                (Some(x), Some(y)) => preset(name, &[x / UNITS - 0.5, y / UNITS - 0.5]),
                _ => Geom::preset(name),
            }
        }
        number => type_name(number).map_or_else(kition_doc_doc::drawing::rect, Geom::preset),
    }
}

/// Preset `name` with its adjust values, given as fractions.
fn preset(name: &str, values: &[f64]) -> Geom {
    let guide = |i: usize| if values.len() == 1 { "adj".to_string() } else { format!("adj{}", i + 1) };
    let adjust = values.iter().enumerate().filter(|(_, v)| v.abs() <= MAX_ADJUST).map(|(i, v)| (guide(i), (v * 100_000.0).round())).collect();
    Geom::Preset { preset: name.to_string(), adjust }
}

/// The number of the shape type a shape is of (0: none).
fn shape_type(shape: &El) -> u32 {
    let named = || shape.attr("type").and_then(|t| t.rsplit_once("_t")).map(|(_, number)| number);
    shape.attr("o:spt").or_else(named).and_then(|v| v.trim().parse::<f32>().ok()).map_or(0, |v| v as u32)
}

/// The preset shape type `number` is.
fn type_name(number: u32) -> Option<&'static str> {
    Some(match number {
        3 => "ellipse",
        4 => "diamond",
        6 => "rtTriangle",
        12 => "star5",
        19 => "arc",
        23 => "donut",
        53 => "ribbon",
        54 => "ribbon2",
        56 => "pentagon",
        57 => "noSmoking",
        58 => "star8",
        59 => "star16",
        60 => "star32",
        61 => "wedgeRectCallout",
        62 => "wedgeRoundRectCallout",
        63 => "wedgeEllipseCallout",
        64 => "wave",
        71 => "irregularSeal1",
        72 => "irregularSeal2",
        73 => "lightningBolt",
        74 => "heart",
        76 => "quadArrow",
        77 => "leftArrowCallout",
        78 => "rightArrowCallout",
        79 => "upArrowCallout",
        80 => "downArrowCallout",
        81 => "leftRightArrowCallout",
        82 => "upDownArrowCallout",
        83 => "quadArrowCallout",
        84 => "bevel",
        85 => "leftBracket",
        86 => "rightBracket",
        87 => "leftBrace",
        88 => "rightBrace",
        89 => "leftUpArrow",
        90 => "bentUpArrow",
        91 => "bentArrow",
        92 => "star24",
        93 => "stripedRightArrow",
        94 => "notchedRightArrow",
        95 => "blockArc",
        96 => "smileyFace",
        97 => "verticalScroll",
        98 => "horizontalScroll",
        99 => "circularArrow",
        101 => "uturnArrow",
        102 => "curvedRightArrow",
        103 => "curvedLeftArrow",
        104 => "curvedUpArrow",
        105 => "curvedDownArrow",
        106 => "cloudCallout",
        107 => "ellipseRibbon",
        108 => "ellipseRibbon2",
        109 => "flowChartProcess",
        110 => "flowChartDecision",
        111 => "flowChartInputOutput",
        112 => "flowChartPredefinedProcess",
        113 => "flowChartInternalStorage",
        114 => "flowChartDocument",
        115 => "flowChartMultidocument",
        116 => "flowChartTerminator",
        117 => "flowChartPreparation",
        118 => "flowChartManualInput",
        119 => "flowChartManualOperation",
        120 => "flowChartConnector",
        121 => "flowChartPunchedCard",
        122 => "flowChartPunchedTape",
        123 => "flowChartSummingJunction",
        124 => "flowChartOr",
        125 => "flowChartCollate",
        126 => "flowChartSort",
        127 => "flowChartExtract",
        128 => "flowChartMerge",
        130 => "flowChartOnlineStorage",
        131 => "flowChartMagneticTape",
        132 => "flowChartMagneticDisk",
        133 => "flowChartMagneticDrum",
        134 => "flowChartDisplay",
        135 => "flowChartDelay",
        176 => "flowChartAlternateProcess",
        177 => "flowChartOffpageConnector",
        182 => "leftRightUpArrow",
        183 => "sun",
        184 => "moon",
        185 => "bracketPair",
        186 => "bracePair",
        187 => "star4",
        188 => "doubleWave",
        _ => return None,
    })
}

/// A shape's own path (`path`) in the space its `coordsize` and `coordorigin` give it. `None`: it has none,
/// or one with guides or arcs.
fn own_path(shape: &El) -> Option<Vec<CustomPath>> {
    let pair = |name: &str| {
        let (x, y) = shape.attr(name)?.split_once(',')?;
        Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?)).filter(|(x, y)| x.is_finite() && y.is_finite())
    };
    let (width, height) = pair("coordsize").unwrap_or((1_000.0, 1_000.0));
    let origin = pair("coordorigin").unwrap_or((0.0, 0.0));
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let blank = CustomPath { width, height, d: String::new(), filled: true, stroked: true, shade: None };
    let mut paths = vec![blank.clone()];
    let (mut at, mut start) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64));
    let mut rest = shape.attr("path")?.trim();
    while !rest.is_empty() {
        let command = if rest.get(..2).is_some_and(|two| matches!(two, "nf" | "ns")) { rest.get(..2)? } else { rest.get(..1)? };
        rest = rest.get(command.len()..)?;
        let end = rest.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let points = points(rest.get(..end)?)?;
        rest = rest.get(end..)?;
        let full = paths.len() >= MAX_PATHS;
        let path = paths.last_mut()?;
        let mut add = |name: &str, points: &[(f64, f64)]| {
            if !path.d.is_empty() {
                path.d.push(' ');
            }
            path.d.push_str(name);
            for (x, y) in points {
                path.d.push_str(&format!(" {} {}", x - origin.0, y - origin.1));
            }
        };
        let from = |at: (f64, f64), p: &(f64, f64)| (at.0 + p.0, at.1 + p.1);
        match command {
            "m" | "t" => {
                let to = points.first().copied().unwrap_or_default();
                at = if command == "t" { from(at, &to) } else { to };
                start = at;
                add("M", &[at]);
            }
            "l" | "r" => {
                for p in &points {
                    at = if command == "r" { from(at, p) } else { *p };
                    add("L", &[at]);
                }
            }
            "c" | "v" => {
                for curve in points.as_chunks::<3>().0 {
                    let curve: Vec<_> = curve.iter().map(|p| if command == "v" { from(at, p) } else { *p }).collect();
                    at = curve.last().copied().unwrap_or(at);
                    add("C", &curve);
                }
            }
            "x" => {
                add("Z", &[]);
                at = start;
            }
            "e" if path.d.is_empty() => {}
            "e" if full => break,
            "e" => paths.push(blank.clone()),
            "nf" => path.filled = false,
            "ns" => path.stroked = false,
            _ => return None,
        }
    }
    paths.retain(|path| path.d.starts_with('M') && path.d.len() > 1 && path.d.contains(['L', 'C']));
    (!paths.is_empty()).then_some(paths)
}

/// The points in a VML path between two commands; a coordinate left out is 0.
fn points(text: &str) -> Option<Vec<(f64, f64)>> {
    let mut values = Vec::new();
    if !text.trim().is_empty() {
        for part in text.split(',') {
            if part.trim().is_empty() {
                values.push(0.0);
            }
            for word in part.split_whitespace() {
                values.push(word.parse::<f64>().ok().filter(|v| v.is_finite())?);
            }
        }
    }
    Some(values.chunks(2).map(|p| (p.first().copied().unwrap_or(0.0), p.get(1).copied().unwrap_or(0.0))).collect())
}

/// The frame of the text in a VML shape: its insets, where the text stands, whether it wraps
/// (`mso-wrap-style`), and whether the shape takes its height (`mso-fit-shape-to-text`). `None`: all as
/// usual.
pub(crate) fn text_frame(shape: &El) -> Option<TextFrame> {
    let style = shape.attr("style").unwrap_or("");
    let text = shape.child("v:textbox");
    let inner = text.and_then(|t| t.attr("style")).unwrap_or("");
    let is = |style: &str, key: &str, value: &str| vml_style(style, key).is_some_and(|v| v.eq_ignore_ascii_case(value));
    let mut frame = TextFrame::default();
    for (inset, value) in frame.insets.iter_mut().zip(text.and_then(|t| t.attr("inset")).unwrap_or("").split(',')) {
        *inset = measure(value, 12_700.0).map_or(*inset, |v| v.clamp(0.0, MAX_LEN_PT));
    }
    frame.wrap = !is(style, "mso-wrap-style", "none");
    frame.resize = ["t", "true"].iter().any(|on| is(inner, "mso-fit-shape-to-text", on));
    frame.vertical_align = match vml_style(style, "v-text-anchor").unwrap_or("") {
        v if v.starts_with("middle") => VerticalAlign::Center,
        v if v.starts_with("bottom") => VerticalAlign::Bottom,
        _ => VerticalAlign::Top,
    };
    frame.direction = match vml_style(inner, "layout-flow").unwrap_or("") {
        "vertical-ideographic" => Some(TextDirection::EastAsianVertical),
        "vertical" if is(inner, "mso-layout-flow-alt", "bottom-to-top") => Some(TextDirection::Vertical270),
        "vertical" => Some(TextDirection::Vertical),
        _ => None,
    };
    // The text of an old drawing stays level, whichever way the shape is turned.
    let spin = vml_frame(shape).2.spin();
    frame.upright = spin.deg != 0.0 || spin.flip_v;
    (frame != TextFrame::default()).then_some(frame)
}
