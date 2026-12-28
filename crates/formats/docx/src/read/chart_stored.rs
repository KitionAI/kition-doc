//! A chart part (`c:chartSpace`, ECMA-376 Part 1 §21.2) read into the shared stored chart
//! (`kition_office_core::stored::Chart`, `KitDrawing` 10.9) with its values inline.
//!
//! The members the description names (`KitDrawing` section 6) are what the shared chart codec
//! reads (`chart::codec::read`), so a chart read here describes exactly as its part does and a
//! chart left alone is written back as read. The other members a chart part holds are added from
//! the part, wherever they leave the description unchanged: series paints other than one colour,
//! pens, effects, markers, data labels, data points, trendlines after the first, error bars that
//! are not described and every further set of error bars, X values and sizes; every axis in full;
//! the title's, the legend's, the chart area's and the plot area's formats; whether stacked line
//! and area plots are stacked to 100%; gaps, overlap, holes, slice angles, styles and the rest.

use kition_doc_doc::drawing::{Effects, Fill, Line, quant};
use kition_office_core::chart::{ChartSpec, codec};
use kition_office_core::stored::{
    Area, Axis, AxisKind, AxisPos, BarType, Chart, ChartText, CrossBetween, Crosses, DataLabels, DataPoint, DataTable, ElementFormat, ErrorBars,
    LabelFormat, LabelPos, ManualLayout, NumberData, PointLabels, RunProps, Series, Strikethrough, TickLabelPos, TickMark, Trendline, Underline,
    UpDownBars, View3d,
};

use super::dml;
use crate::xml::El;

/// The chart-type elements of a plot area (as the shared codec lists them).
const TYPES: [&str; 16] = [
    "c:barChart",
    "c:bar3DChart",
    "c:lineChart",
    "c:line3DChart",
    "c:areaChart",
    "c:area3DChart",
    "c:pieChart",
    "c:pie3DChart",
    "c:doughnutChart",
    "c:ofPieChart",
    "c:scatterChart",
    "c:radarChart",
    "c:bubbleChart",
    "c:stockChart",
    "c:surfaceChart",
    "c:surface3DChart",
];

/// Most series read (the shared codec's limit).
const MAX_SERIES: usize = kition_office_core::chart::MAX_SERIES;
/// Most points of a series read.
const MAX_POINTS: usize = kition_office_core::chart::MAX_POINTS;

/// Chart part `xml` as the stored chart (its trendline and error-bar kinds in words); `None` when
/// the codec cannot read it.
pub fn stored_chart(xml: &str) -> Option<Chart> {
    let spec = codec::read(xml).ok()?;
    let mut chart = Chart::try_from(&spec).ok().or_else(|| {
        Chart::try_from(&ChartSpec { labels: kition_office_core::chart::LabelsSpec { position: None, ..spec.labels.clone() }, ..spec.clone() }).ok()
    })?;
    if let Ok(space) = crate::xml::parse(xml.as_bytes()) {
        more(&mut chart, &space);
        shared_axis_ids(&mut chart);
    }
    Some(chart)
}

/// Names `c`'s axes as a described chart names them, not by the part's numbers (which stay in the
/// part): the category (or X) axis 1, the value axis 2, any further axis the next free number;
/// the axes they cross and the axes each series is plotted against follow.
fn shared_axis_ids(c: &mut Chart) {
    let (x, y) = c.main_axes();
    let mut map: Vec<(u32, u32)> = Vec::with_capacity(c.axes.len());
    let mut next = 3;
    for (i, a) in c.axes.iter().enumerate() {
        let id = if Some(i) == x {
            1
        } else if Some(i) == y {
            2
        } else {
            next += 1;
            next - 1
        };
        map.push((a.id, id));
    }
    let renamed = |id: u32| map.iter().find(|(from, _)| *from == id).map_or(0, |(_, to)| *to);
    let crosses: Vec<u32> = c.axes.iter().map(|a| renamed(a.cross_axis)).collect();
    for ((a, (_, id)), cross) in c.axes.iter_mut().zip(&map).zip(crosses) {
        a.id = *id;
        a.cross_axis = cross;
    }
    for s in &mut c.series {
        s.axes = s.axes.iter().map(|id| renamed(*id)).collect();
    }
}

fn val<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.child(name).and_then(|c| c.attr("val"))
}

fn num(e: &El, name: &str) -> Option<f64> {
    val(e, name).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
}

fn flag(e: &El, name: &str) -> Option<bool> {
    // An element without `val` is true (`CT_Boolean`'s default).
    e.child(name).map(|c| c.attr("val").is_none_or(|v| matches!(v.trim(), "1" | "true")))
}

/// A percent (`c:gapWidth` 150) as a fraction.
fn percent(e: &El, name: &str) -> Option<f64> {
    num(e, name).map(|v| quant::fraction(v / 100.0))
}

fn sppr_fill(sppr: Option<&El>) -> Option<Fill> {
    sppr.and_then(|p| p.els().find(|c| dml::is_fill(c))).and_then(dml::fill)
}

fn sppr_line(sppr: Option<&El>) -> Option<Line> {
    sppr.and_then(|p| p.child("a:ln")).map(dml::line)
}

fn sppr_effects(sppr: Option<&El>) -> Effects {
    sppr.and_then(|p| p.child("a:effectLst")).map(dml::effects).unwrap_or_default()
}

/// A manual layout (`c:layout/c:manualLayout`).
fn layout(e: &El) -> Option<ManualLayout> {
    let m = e.child("c:layout")?.child("c:manualLayout")?;
    let edge = |n: &str| val(m, n) == Some("edge");
    Some(ManualLayout {
        inner: val(m, "c:layoutTarget") == Some("inner"),
        x: num(m, "c:x"),
        y: num(m, "c:y"),
        width: num(m, "c:w"),
        height: num(m, "c:h"),
        x_edge: edge("c:xMode"),
        y_edge: edge("c:yMode"),
    })
}

/// The run properties a DrawingML `a:rPr` or `a:defRPr` gives.
fn run_props(r: &El) -> RunProps {
    let bool_attr = |n: &str| r.attr(n).map(|v| matches!(v.trim(), "1" | "true"));
    RunProps {
        font_family: r.child("a:latin").and_then(|f| f.attr("typeface")).filter(|f| !f.is_empty()).map(str::to_string),
        font_family_east_asian: r.child("a:ea").and_then(|f| f.attr("typeface")).filter(|f| !f.is_empty()).map(str::to_string),
        font_family_complex_script: r.child("a:cs").and_then(|f| f.attr("typeface")).filter(|f| !f.is_empty()).map(str::to_string),
        font_size: r.attr("sz").and_then(crate::units::int).filter(|v| *v > 0).map(|v| v as f64 / 100.0),
        bold: bool_attr("b"),
        italic: bool_attr("i"),
        underline: r.attr("u").and_then(Underline::from_ooxml),
        strikethrough: r.attr("strike").and_then(Strikethrough::from_ooxml),
        baseline: r.attr("baseline").and_then(crate::units::int).map(|v| quant::fraction(v as f64 / 100_000.0)),
        fill: r.els().find(|c| dml::is_fill(c)).and_then(dml::fill),
        lang: r.attr("lang").filter(|l| !l.is_empty()).map(str::to_string),
        ..Default::default()
    }
}

/// The text of a chart element (`c:txPr`): its first paragraph's default run properties, the
/// text's rotation and whether it runs vertically.
fn chart_text(e: &El) -> ChartText {
    let Some(tx) = e.child("c:txPr") else { return ChartText::default() };
    let props = tx.child("a:p").and_then(|p| p.child("a:pPr")).and_then(|p| p.child("a:defRPr")).map(run_props).unwrap_or_default();
    let body = tx.child("a:bodyPr");
    ChartText {
        props,
        rotation: body.and_then(|b| b.attr("rot")).and_then(crate::units::int).map(|v| quant::angle_offset(v as f64 / 60_000.0)),
        text_direction: body
            .and_then(|b| b.attr("vert"))
            .and_then(kition_office_core::stored::TextDirection::from_ooxml)
            .filter(|d| *d != kition_office_core::stored::TextDirection::Horizontal),
    }
}

/// A title's or a legend's box.
fn element_format(e: &El) -> ElementFormat {
    let sppr = e.child("c:spPr");
    ElementFormat {
        text: chart_text(e),
        fill: sppr_fill(sppr),
        stroke: sppr_line(sppr).unwrap_or_default(),
        effects: sppr_effects(sppr),
        layout: layout(e),
        overlay: flag(e, "c:overlay").unwrap_or(false),
    }
}

fn area(e: Option<&El>) -> Area {
    let Some(e) = e else { return Area::default() };
    let sppr = e.child("c:spPr");
    Area { fill: sppr_fill(sppr), stroke: sppr_line(sppr).unwrap_or_default(), effects: sppr_effects(sppr), layout: layout(e) }
}

/// The text of the `c:pt`s of a cache, by index.
fn points(cache: &El) -> Vec<Option<String>> {
    let n = num(cache, "c:ptCount").map_or(0, |v| v.max(0.0) as usize).min(MAX_POINTS);
    let mut out = vec![None; n];
    for pt in cache.children("c:pt") {
        let Some(i) = pt.attr("idx").and_then(|v| v.trim().parse::<usize>().ok()).filter(|i| *i < MAX_POINTS) else { continue };
        if out.len() <= i {
            out.resize(i + 1, None);
        }
        out[i] = pt.child("c:v").map(El::text);
    }
    out
}

/// The numbers of a data source (`c:numRef/c:numCache` or `c:numLit`).
fn numbers(src: &El) -> Option<Vec<Option<f64>>> {
    let cache = src.child("c:numRef").and_then(|r| r.child("c:numCache")).or_else(|| src.child("c:numLit"))?;
    Some(points(cache).into_iter().map(|v| v.and_then(|t| t.trim().parse::<f64>().ok()).filter(|n| n.is_finite())).collect())
}

fn number_format(src: &El) -> Option<String> {
    let cache = src.child("c:numRef").and_then(|r| r.child("c:numCache")).or_else(|| src.child("c:numLit"))?;
    cache.child("c:formatCode").map(El::text).filter(|f| !f.is_empty() && f != "General")
}

fn label_pos(e: &El) -> Option<LabelPos> {
    val(e, "c:dLblPos").and_then(LabelPos::from_ooxml)
}

/// The settings a `c:dLbls` or `c:dLbl` gives, apart from whether it shows the value and where.
fn label_format(e: &El) -> LabelFormat {
    let sppr = e.child("c:spPr");
    let mut f = LabelFormat {
        category: flag(e, "c:showCatName").unwrap_or(false),
        series: flag(e, "c:showSerName").unwrap_or(false),
        percent: flag(e, "c:showPercent").unwrap_or(false),
        bubble_size: flag(e, "c:showBubbleSize").unwrap_or(false),
        legend_key: flag(e, "c:showLegendKey").unwrap_or(false),
        number_format: e.child("c:numFmt").and_then(|n| n.attr("formatCode")).filter(|f| !f.is_empty() && *f != "General").map(str::to_string),
        separator: e.child("c:separator").map(El::text),
        text: chart_text(e),
        fill: sppr_fill(sppr),
        stroke: sppr_line(sppr).unwrap_or_default(),
        layout: layout(e),
        ..Default::default()
    };
    for one in e.children("c:dLbl") {
        let Some(index) = num(one, "c:idx").map(|v| v.max(0.0) as usize) else { continue };
        if flag(one, "c:delete") == Some(true) {
            f.deleted.push(index);
        } else {
            f.points.push(PointLabels { index, labels: data_labels(one) });
        }
    }
    f
}

fn data_labels(e: &El) -> DataLabels {
    DataLabels { value: flag(e, "c:showVal").unwrap_or(false), position: label_pos(e), format: label_format(e) }
}

fn trendline(t: &El) -> Trendline {
    let sppr = t.child("c:spPr");
    Trendline {
        kind: kition_office_core::chart::trendline_from_ooxml(val(t, "c:trendlineType").unwrap_or("linear"))
            .map_or_else(|| val(t, "c:trendlineType").unwrap_or_default().to_string(), str::to_string),
        order: num(t, "c:order").map(|v| v.max(0.0) as u32),
        period: num(t, "c:period").map(|v| v.max(0.0) as u32),
        forward: num(t, "c:forward").filter(|v| *v > 0.0),
        backward: num(t, "c:backward").filter(|v| *v > 0.0),
        intercept: num(t, "c:intercept"),
        name: t.child("c:name").map(El::text),
        stroke: sppr_line(sppr).unwrap_or_default(),
    }
}

fn error_bars(e: &El) -> ErrorBars {
    let kind = kition_office_core::chart::error_bars_from_ooxml(val(e, "c:errValType").unwrap_or("fixedVal"))
        .map_or_else(|| val(e, "c:errValType").unwrap_or_default().to_string(), str::to_string);
    ErrorBars {
        value: num(e, "c:val").map(|v| kition_office_core::chart::error_amount_from_ooxml(&kind, v)),
        kind,
        bar_type: match val(e, "c:errBarType") {
            Some("plus") => BarType::Plus,
            Some("minus") => BarType::Minus,
            _ => BarType::Both,
        },
        no_end_cap: flag(e, "c:noEndCap").unwrap_or(false),
        stroke: sppr_line(e.child("c:spPr")).unwrap_or_default(),
        plus: e.child("c:plus").and_then(numbers).map(NumberData::Values),
        minus: e.child("c:minus").and_then(numbers).map(NumberData::Values),
    }
}

/// Whether the codec describes error bars `e` (both ways, an amount it names).
fn described_bars(e: &ErrorBars) -> bool {
    e.bar_type == BarType::Both && e.kind != "custom"
}

fn marker(s: &mut Series, ser: &El) {
    let Some(m) = ser.child("c:marker") else { return };
    s.marker_size = num(m, "c:size");
    let sppr = m.child("c:spPr");
    s.marker_fill = sppr_fill(sppr);
    s.marker_stroke = sppr_line(sppr);
    s.marker_effects = sppr.and_then(|p| p.child("a:effectLst")).map(dml::effects);
}

fn data_point(p: &El) -> Option<DataPoint> {
    let index = num(p, "c:idx")?.max(0.0) as usize;
    let sppr = p.child("c:spPr");
    let m = p.child("c:marker");
    let msppr = m.and_then(|m| m.child("c:spPr"));
    Some(DataPoint {
        index,
        fill: sppr_fill(sppr),
        stroke: sppr_line(sppr).unwrap_or_default(),
        effects: sppr_effects(sppr),
        marker: m.and_then(|m| val(m, "c:symbol")).map(str::to_string),
        marker_size: m.and_then(|m| num(m, "c:size")),
        marker_fill: sppr_fill(msppr),
        marker_stroke: sppr_line(msppr),
        marker_effects: msppr.and_then(|p| p.child("a:effectLst")).map(dml::effects),
        explosion: num(p, "c:explosion").map(|v| quant::fraction(v / 100.0)),
        invert_if_negative: flag(p, "c:invertIfNegative"),
    })
}

/// Adds to series `s` (as the codec described it) what its `c:ser` holds beyond that. `axes`: the
/// ids of the axes its chart type is plotted against.
fn series(s: &mut Series, ser: &El, axes: &[u32]) {
    s.index = num(ser, "c:idx").map(|v| v.max(0.0) as u32);
    let sppr = ser.child("c:spPr");
    // One colour stays the described one; another paint is the series' fill.
    if s.fill.is_none()
        && let Some(f) = sppr_fill(sppr).filter(|f| !matches!(f, Fill::Solid(_)))
    {
        s.fill = Some(f);
    }
    if let Some(mut line) = sppr_line(sppr) {
        line.width = s.stroke.width;
        s.stroke = line;
    }
    s.effects = sppr_effects(sppr);
    marker(s, ser);
    let trendlines: Vec<&El> = ser.children("c:trendline").collect();
    if let Some(first) = s.trendline.as_mut()
        && let Some(t) = trendlines.first()
    {
        let full = trendline(t);
        (first.intercept, first.name, first.stroke) = (full.intercept, full.name, full.stroke);
    }
    s.more_trendlines = trendlines.iter().skip(1).map(|t| trendline(t)).collect();
    // Every set of error bars, in the part's order: the first in each direction is `errorBars`
    // or `xErrorBars`, the sets after it go to `moreErrorBars` or `moreXErrorBars`.
    let (along_x, along_values): (Vec<&El>, Vec<&El>) = ser.children("c:errBars").partition(|e| val(e, "c:errDir") == Some("x"));
    let mut along_x = along_x.into_iter().map(error_bars);
    s.x_error_bars = along_x.next();
    s.more_x_error_bars = along_x.collect();
    let mut along_values = along_values.into_iter().map(error_bars);
    if let Some(bars) = along_values.next() {
        if let Some(described) = s.error_bars.as_mut() {
            (described.no_end_cap, described.stroke) = (bars.no_end_cap, bars.stroke);
        } else if !described_bars(&bars) {
            s.error_bars = Some(bars);
        }
    }
    // A first set the codec cannot describe (an amount out of range) is dropped; the sets after
    // it are kept only beside a first.
    s.more_error_bars = if s.error_bars.is_some() { along_values.collect() } else { Vec::new() };
    s.axes = axes.to_vec();
    s.labels = ser.child("c:dLbls").map(data_labels);
    s.points = ser.children("c:dPt").filter_map(data_point).collect();
    s.explosion = num(ser, "c:explosion").map_or(0.0, |v| quant::fraction(v / 100.0));
    s.invert_if_negative = flag(ser, "c:invertIfNegative").unwrap_or(false);
    s.number_format = ser.child("c:val").or_else(|| ser.child("c:yVal")).and_then(number_format);
    s.x_values = ser.child("c:xVal").and_then(numbers).map(NumberData::Values);
    s.sizes = ser.child("c:bubbleSize").and_then(numbers).map(NumberData::Values);
}

fn axis(a: &El) -> Option<Axis> {
    let kind = match a.name.as_str() {
        "c:catAx" => AxisKind::Category,
        "c:valAx" => AxisKind::Value,
        "c:dateAx" => AxisKind::Date,
        "c:serAx" => AxisKind::Series,
        _ => return None,
    };
    let scaling = a.child("c:scaling");
    let scale = |n: &str| scaling.and_then(|s| num(s, n));
    let tick = |n: &str| {
        val(a, n).and_then(|v| match v {
            "none" => Some(TickMark::None),
            "in" => Some(TickMark::In),
            "out" => Some(TickMark::Out),
            "cross" => Some(TickMark::Cross),
            _ => None,
        })
    };
    let gridlines = |n: &str| a.child(n).map(|g| sppr_line(g.child("c:spPr")).unwrap_or_default());
    let title = a.child("c:title");
    Some(Axis {
        id: num(a, "c:axId").map_or(0, |v| v.max(0.0) as u32),
        kind,
        position: match val(a, "c:axPos") {
            Some("l") => AxisPos::Left,
            Some("r") => AxisPos::Right,
            Some("t") => AxisPos::Top,
            _ => AxisPos::Bottom,
        },
        hidden: flag(a, "c:delete").unwrap_or(false),
        reversed: scaling.and_then(|s| val(s, "c:orientation")) == Some("maxMin"),
        min: scale("c:min"),
        max: scale("c:max"),
        major: num(a, "c:majorUnit"),
        minor: num(a, "c:minorUnit"),
        log_base: scale("c:logBase"),
        number_format: a.child("c:numFmt").and_then(|n| n.attr("formatCode")).filter(|f| !f.is_empty()).map(str::to_string),
        major_tick: tick("c:majorTickMark"),
        minor_tick: tick("c:minorTickMark"),
        label_position: val(a, "c:tickLblPos").and_then(|v| match v {
            "nextTo" => Some(TickLabelPos::NextTo),
            "low" => Some(TickLabelPos::Low),
            "high" => Some(TickLabelPos::High),
            "none" => Some(TickLabelPos::None),
            _ => None,
        }),
        stroke: sppr_line(a.child("c:spPr")),
        major_gridlines: gridlines("c:majorGridlines"),
        minor_gridlines: gridlines("c:minorGridlines"),
        text: chart_text(a),
        title: title.and_then(super::chart::title_text),
        title_format: title.map(element_format).unwrap_or_default(),
        cross_axis: num(a, "c:crossAx").map_or(0, |v| v.max(0.0) as u32),
        crosses: val(a, "c:crosses").and_then(|v| match v {
            "autoZero" => Some(Crosses::AutoZero),
            "min" => Some(Crosses::Min),
            "max" => Some(Crosses::Max),
            _ => None,
        }),
        crosses_at: num(a, "c:crossesAt"),
        cross_between: val(a, "c:crossBetween").and_then(|v| match v {
            "between" => Some(CrossBetween::Between),
            "midCat" => Some(CrossBetween::MidCat),
            _ => None,
        }),
        label_skip: num(a, "c:tickLblSkip").map(|v| v.max(0.0) as u32),
        label_offset: percent(a, "c:lblOffset"),
    })
}

/// The ids of the axes a chart-type element is plotted against.
fn axis_ids(t: &El) -> Vec<u32> {
    t.children("c:axId").filter_map(|e| e.attr("val")).filter_map(|v| v.trim().parse::<u32>().ok()).collect()
}

/// Adds what the part holds beyond the description to `chart`.
fn more(c: &mut Chart, space: &El) {
    let Some(chart) = space.child("c:chart") else { return };
    let Some(plot) = chart.child("c:plotArea") else { return };
    c.rounded_corners = flag(space, "c:roundedCorners").unwrap_or(false);
    c.style = num(space, "c:style").map(|v| v.max(0.0) as u32);
    c.text = chart_text(space);
    c.chart_area = area(Some(space));
    c.chart_area.layout = None;
    c.plot_area = area(Some(plot));
    c.title_format = chart.child("c:title").map(element_format).unwrap_or_default();
    if let Some(legend) = chart.child("c:legend") {
        c.legend_format = element_format(legend);
        c.legend_deleted = legend
            .children("c:legendEntry")
            .filter(|e| flag(e, "c:delete") == Some(true))
            .filter_map(|e| num(e, "c:idx"))
            .map(|v| v.max(0.0) as usize)
            .collect();
    }
    c.blanks_as = val(chart, "c:dispBlanksAs").map(str::to_string);
    if let Some(v) = chart.child("c:view3D") {
        c.view3d = Some(View3d {
            rotation_x: num(v, "c:rotX").unwrap_or(0.0),
            rotation_y: num(v, "c:rotY").unwrap_or(0.0),
            depth: percent(v, "c:depthPercent"),
        });
    }
    c.axes = plot.els().filter_map(axis).collect();
    if let Some(t) = plot.child("c:dTable") {
        let sppr = t.child("c:spPr");
        c.data_table = Some(DataTable {
            horizontal: flag(t, "c:showHorzBorder").unwrap_or(false),
            vertical: flag(t, "c:showVertBorder").unwrap_or(false),
            outline: flag(t, "c:showOutline").unwrap_or(false),
            keys: flag(t, "c:showKeys").unwrap_or(false),
            stroke: sppr_line(sppr).unwrap_or_default(),
            text: chart_text(t),
        });
    }
    let types: Vec<&El> = plot.els().filter(|e| TYPES.contains(&e.name.as_str())).collect();
    c.three_d = types.iter().any(|t| t.name.contains("3D"));
    // A stacked line or area plot stacked to 100%.
    if types.iter().any(|t| matches!(t.name.as_str(), "c:lineChart" | "c:areaChart") && val(t, "c:grouping") == Some("percentStacked")) {
        c.grouping = kition_office_core::chart::Grouping::PercentStacked;
    }
    if let Some(first) = types.first() {
        let t = *first;
        c.vary_colors = flag(t, "c:varyColors").unwrap_or(false);
        c.gap_width = percent(t, "c:gapWidth");
        c.overlap = percent(t, "c:overlap");
        c.hole_size = percent(t, "c:holeSize");
        c.first_slice_angle = num(t, "c:firstSliceAng").unwrap_or(0.0);
        c.bubble_scale = percent(t, "c:bubbleScale");
        c.scatter_style = val(t, "c:scatterStyle").map(str::to_string);
        c.radar_style = val(t, "c:radarStyle").map(str::to_string);
        c.of_pie = val(t, "c:ofPieType").map(str::to_string);
        c.second_pie_size = percent(t, "c:secondPieSize");
        c.split_type = val(t, "c:splitType").map(str::to_string);
        c.split_pos = num(t, "c:splitPos");
        if let Some(l) = t.child("c:dLbls") {
            c.labels.format = label_format(l);
        }
    }
    let line_of = |n: &str| types.iter().find_map(|t| t.child(n)).map(|e| sppr_line(e.child("c:spPr")).unwrap_or_default());
    c.drop_lines = line_of("c:dropLines");
    c.hi_low_lines = line_of("c:hiLowLines");
    c.series_lines = line_of("c:serLines");
    if let Some(b) = types.iter().find_map(|t| t.child("c:upDownBars")) {
        let (up, down) = (b.child("c:upBars").map(|e| e.child("c:spPr")), b.child("c:downBars").map(|e| e.child("c:spPr")));
        c.up_down_bars = Some(UpDownBars {
            gap_width: percent(b, "c:gapWidth"),
            up: up.and_then(sppr_fill),
            down: down.and_then(sppr_fill),
            up_stroke: up.and_then(sppr_line).unwrap_or_default(),
            down_stroke: down.and_then(sppr_line).unwrap_or_default(),
        });
    }
    if let Some(cat) = types.iter().find_map(|t| t.child("c:ser")).and_then(|s| s.child("c:cat")) {
        c.category_format = number_format(cat);
    }
    // The series in the order the codec gives them (by `c:order`).
    let sers: Vec<(&El, Vec<u32>)> = types.iter().flat_map(|t| t.children("c:ser").take(MAX_SERIES).map(|s| (s, axis_ids(t)))).collect();
    let order = |s: &El| num(s, "c:order").map_or(usize::MAX, |v| v.max(0.0) as usize);
    let mut by: Vec<usize> = (0..sers.len()).collect();
    by.sort_by_key(|&k| (order(sers[k].0), k));
    let in_order: Vec<&(&El, Vec<u32>)> =
        if by.len() == c.series.len() { by.iter().map(|&k| &sers[k]).collect() } else { sers.iter().take(c.series.len()).collect() };
    for (s, (ser, axes)) in c.series.iter_mut().zip(in_order) {
        series(s, ser, axes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_office_core::chart::{ChartKind, ChartSpec};

    #[test]
    fn a_chart_part_reads_into_the_stored_chart_and_describes_as_the_codec_reads_it() {
        let spec = ChartSpec::sample(ChartKind::Column);
        let part = codec::write(&spec);
        let chart = stored_chart(&part).unwrap_or_else(|| panic!("read"));
        assert_eq!(ChartSpec::try_from(&chart).ok(), codec::read(&part).ok());
        // The axes in full: a category axis at the bottom and a value axis at the left.
        let kinds: Vec<(AxisKind, AxisPos)> = chart.axes.iter().map(|a| (a.kind, a.position)).collect();
        assert_eq!(kinds, vec![(AxisKind::Category, AxisPos::Bottom), (AxisKind::Value, AxisPos::Left)], "{:?}", chart.axes);
        assert!(chart.series.iter().all(|s| s.axes.len() == 2), "{:?}", chart.series);
    }

    #[test]
    fn what_the_description_has_no_member_for_is_read_into_the_stored_members() {
        let xml = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:roundedCorners val="0"/><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Sales</c:v></c:tx><c:spPr><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="100000"><a:srgbClr val="4472C4"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill></c:spPr><c:invertIfNegative val="0"/><c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></c:spPr></c:dPt><c:dLbls><c:showVal val="1"/><c:showCatName val="1"/></c:dLbls><c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:val></c:ser><c:gapWidth val="150"/><c:overlap val="-10"/><c:axId val="7"/><c:axId val="8"/></c:barChart><c:catAx><c:axId val="7"/><c:scaling><c:orientation val="maxMin"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="8"/></c:catAx><c:valAx><c:axId val="8"/><c:scaling><c:orientation val="minMax"/><c:max val="10"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="7"/><c:crossBetween val="between"/></c:valAx></c:plotArea></c:chart></c:chartSpace>"#;
        let chart = stored_chart(xml).unwrap_or_else(|| panic!("read"));
        assert_eq!(ChartSpec::try_from(&chart).ok(), codec::read(xml).ok());
        let s = &chart.series[0];
        assert!(matches!(s.fill, Some(Fill::Gradient(_))), "{:?}", s.fill);
        assert_eq!((s.index, s.points.len(), s.points[0].index, s.axes.clone()), (Some(0), 1, 1, vec![1, 2]));
        // The part's axis numbers (7, 8) stay in the part: the stored axes are 1 and 2, crossing each other.
        assert_eq!(chart.axes.iter().map(|a| (a.id, a.cross_axis)).collect::<Vec<_>>(), vec![(1, 2), (2, 1)]);
        assert!(s.labels.as_ref().is_some_and(|l| l.value && l.format.category), "{:?}", s.labels);
        assert_eq!((chart.gap_width, chart.overlap), (Some(1.5), Some(-0.1)));
        assert!(chart.axes[0].reversed && chart.axes[1].major_gridlines.is_some() && chart.axes[1].max == Some(10.0), "{:?}", chart.axes);
        assert_eq!(chart.axes[1].cross_between, Some(CrossBetween::Between));
    }

    const C: &str =
        r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

    /// A chart part whose plot area holds `plot`.
    fn part(plot: &str) -> String {
        format!(r#"<c:chartSpace {C}><c:chart><c:plotArea>{plot}</c:plotArea></c:chart></c:chartSpace>"#)
    }

    const SER: &str = r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>S</c:v></c:tx><c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>A</c:v></c:pt><c:pt idx="1"><c:v>B</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:val></c:ser>"#;

    #[test]
    fn a_line_or_area_plot_stacked_to_100_percent_is_percent_stacked() {
        let chart = |ty: &str, grouping: &str| {
            let xml = part(&format!(r#"<c:{ty}><c:grouping val="{grouping}"/>{SER}<c:axId val="1"/><c:axId val="2"/></c:{ty}>"#));
            let chart = stored_chart(&xml).unwrap_or_else(|| panic!("read {xml}"));
            assert_eq!(ChartSpec::try_from(&chart).ok(), codec::read(&xml).ok(), "{xml}");
            chart
        };
        let area = chart("areaChart", "percentStacked");
        assert!(area.grouping == kition_office_core::chart::Grouping::PercentStacked && area.kind == ChartKind::Area, "{area:?}");
        let line = chart("lineChart", "percentStacked");
        assert!(line.grouping == kition_office_core::chart::Grouping::PercentStacked && line.kind == ChartKind::LineMarkers, "{line:?}");
        assert_ne!(chart("areaChart", "stacked").grouping, kition_office_core::chart::Grouping::PercentStacked);
        assert_ne!(chart("lineChart", "standard").grouping, kition_office_core::chart::Grouping::PercentStacked);
        // A column chart says it in its grouping as well.
        let columns = part(&format!(
            r#"<c:barChart><c:barDir val="col"/><c:grouping val="percentStacked"/>{SER}<c:axId val="1"/><c:axId val="2"/></c:barChart>"#
        ));
        let columns = stored_chart(&columns).unwrap_or_else(|| panic!("read"));
        assert!(columns.grouping == kition_office_core::chart::Grouping::PercentStacked && columns.kind == ChartKind::Column, "{columns:?}");
    }

    #[test]
    fn every_set_of_error_bars_is_read_in_the_parts_order() {
        let set = |dir: &str, ty: &str, kind: &str, v: &str| {
            format!(r#"<c:errBars><c:errDir val="{dir}"/><c:errBarType val="{ty}"/><c:errValType val="{kind}"/><c:val val="{v}"/></c:errBars>"#)
        };
        let sets = [
            set("y", "both", "fixedVal", "1"),
            set("x", "both", "stdErr", "1"),
            set("y", "plus", "percentage", "5"),
            set("x", "minus", "fixedVal", "2"),
            set("y", "both", "stdDev", "2"),
        ]
        .concat();
        let ser = r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>S</c:v></c:tx>SETS<c:xVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1</c:v></c:pt><c:pt idx="1"><c:v>2</c:v></c:pt></c:numLit></c:xVal><c:yVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>4</c:v></c:pt></c:numLit></c:yVal></c:ser>"#
            .replace("SETS", &sets);
        let xml = part(&format!(r#"<c:scatterChart><c:scatterStyle val="lineMarker"/>{ser}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>"#));
        let chart = stored_chart(&xml).unwrap_or_else(|| panic!("read"));
        assert_eq!(ChartSpec::try_from(&chart).ok(), codec::read(&xml).ok());
        let s = &chart.series[0];
        let brief = |e: &ErrorBars| (e.kind.clone(), e.value, e.bar_type);
        assert_eq!(s.error_bars.as_ref().map(brief), Some(("fixedValue".into(), Some(1.0), BarType::Both)));
        assert_eq!(
            s.more_error_bars.iter().map(brief).collect::<Vec<_>>(),
            [("percentage".into(), Some(0.05), BarType::Plus), ("standardDeviation".into(), Some(2.0), BarType::Both)]
        );
        assert_eq!(s.x_error_bars.as_ref().map(brief), Some(("standardError".into(), Some(1.0), BarType::Both)));
        assert_eq!(s.more_x_error_bars.iter().map(brief).collect::<Vec<_>>(), [("fixedValue".into(), Some(2.0), BarType::Minus)]);
        assert_eq!(s.all_error_bars().count(), 5);
    }
}
