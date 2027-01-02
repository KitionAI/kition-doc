//! Smart graphics: the ready-made drawing (`dsp:drawing`) Word keeps beside the diagram data,
//! drawn by the reader the Office kits share ([`kition_office_core::smartart`]) and kept as Doc's
//! [`GraphicItem`]s. This side finds the diagram's parts in the package and maps the items.

use kition_doc_doc::Palette;
use kition_doc_doc::drawing::{Effects, Fill, Geom, Line, resolved_rgb};
use kition_doc_doc::graphic::{GraphicItem, PathSeg, TextAlign};
use kition_doc_doc::props::Rgb;
use kition_office_core::preset::FillMode;
use kition_office_core::smartart::{self, Item, Seg, ShapeItem};

use super::Reader;
use super::theme_formats::{Look, ThemeFormats};
use crate::package::{Rel, Rels, rel_is, rt};
use crate::xml::El;

/// The items of a smart graphic's drawing, scaled so its extent fills the `w` × `h` (points) frame,
/// painted as their shapes and the theme's `formats` say, in the colours of `palette`. `data` is the
/// diagram's data model, for the prompts of empty placeholder nodes; `layout` its layout definition,
/// by which a frame of another size than the drawing's is laid out again. `image` maps a relationship
/// id of the drawing part to a `Document::media` key.
#[allow(clippy::too_many_arguments)]
pub(crate) fn diagram_items(
    drawing: &El,
    data: Option<&El>,
    layout: Option<&El>,
    palette: &Palette,
    formats: &ThemeFormats,
    w: f32,
    h: f32,
    image: &mut dyn FnMut(&str) -> Option<String>,
) -> Vec<GraphicItem> {
    let theme: Vec<kition_kdm::color::Rgb> = palette.scheme().iter().map(|c| (*c).into()).collect();
    let mut looks = Looks { palette, formats, last: None };
    smartart::shape_items(drawing, data, layout, &theme, w, h, image).into_iter().map(|drawn| item(drawn, &mut looks)).collect()
}

/// The looks of a drawing's shapes, whose items come one shape after another.
struct Looks<'a> {
    palette: &'a Palette,
    formats: &'a ThemeFormats,
    last: Option<(&'a El, Look)>,
}

impl<'a> Looks<'a> {
    /// How the item of `shape` filled by `mode`, which has the plain colours `fill` and `stroke` and a line
    /// of `width`, is painted. The first filled item of a shape casts its shadow.
    fn paint(&mut self, shape: &'a El, mode: FillMode, fill: Option<Rgb>, stroke: Option<Rgb>, width: f32) -> (Fill, Line, Effects) {
        if !self.last.as_ref().is_some_and(|(of, _)| std::ptr::eq(*of, shape)) {
            let mut look = self.formats.look(shape.child("dsp:spPr"), shape.child("dsp:style"));
            look.effects.raw3d = None;
            look.fill = self.plain(look.fill);
            look.stroke.fill = look.stroke.fill.map(|f| self.plain(f));
            self.last = Some((shape, look));
        }
        let Some((_, look)) = &mut self.last else { return (Fill::None, Line::default(), Effects::default()) };
        let fill = match (mode, fill) {
            (FillMode::None, _) => Fill::None,
            (FillMode::Norm, _) => look.fill.clone(),
            (_, shaded) => shaded.map_or(Fill::None, |c| Fill::Solid(c.into())),
        };
        let width = look.stroke.width.or(Some(f64::from(width)));
        let stroke = stroke.map_or_else(Line::default, |_| Line { width, ..look.stroke.clone() });
        let casts = fill != Fill::None || look.fill == Fill::None;
        let effects = if casts { std::mem::take(&mut look.effects) } else { Effects::default() };
        (fill, stroke, effects)
    }

    /// `fill` in the plain colour it has, where it is of one.
    fn plain(&self, fill: Fill) -> Fill {
        match fill {
            Fill::Solid(c) => self.palette.resolve(&c).map_or(Fill::None, |rgb| Fill::Solid(resolved_rgb(rgb, c.alpha))),
            fill => fill,
        }
    }
}

/// The preset Doc draws for one of [`smartart::SIMPLE_PRESETS`] (a rectangle for another).
fn kind_of(prst: &str) -> &'static str {
    match prst {
        "roundRect" => "roundRect",
        "ellipse" => "ellipse",
        "triangle" => "triangle",
        "diamond" => "diamond",
        "rightArrow" => "rightArrow",
        "star5" => "star5",
        "heart" => "heart",
        _ => "rect",
    }
}

fn item<'a>(drawn: ShapeItem<'a, El>, looks: &mut Looks<'a>) -> GraphicItem {
    let rgb = |c: Option<kition_kdm::color::Rgb>| c.map(Rgb::from);
    match drawn.item {
        Item::Preset { rect, prst, fill, stroke, stroke_width } => {
            let (fill, stroke, effects) = looks.paint(drawn.shape, drawn.fill, rgb(fill), rgb(stroke), stroke_width);
            GraphicItem::Shape { rect, geometry: Geom::preset(kind_of(&prst)), fill, stroke, effects }
        }
        Item::Path { segs, fill, stroke, stroke_width } => {
            let (fill, stroke, effects) = looks.paint(drawn.shape, drawn.fill, rgb(fill), rgb(stroke), stroke_width);
            let segs = segs
                .into_iter()
                .map(|s| match s {
                    Seg::Move(x, y) => PathSeg::Move(x, y),
                    Seg::Line(x, y) => PathSeg::Line(x, y),
                    Seg::Cubic(a, b, c, d, x, y) => PathSeg::Cubic(a, b, c, d, x, y),
                    Seg::Close => PathSeg::Close,
                })
                .collect();
            GraphicItem::Path { segs, fill, stroke, effects }
        }
        Item::Text { rect, text, size, color, bold, align, font, prompt, runs } => GraphicItem::Text {
            rect,
            text,
            size,
            color: color.into(),
            bold,
            align: match align {
                smartart::TextAlign::Left => TextAlign::Left,
                smartart::TextAlign::Center => TextAlign::Center,
                smartart::TextAlign::Right => TextAlign::Right,
            },
            font,
            prompt,
            runs,
        },
        Item::Image { rect, media } => GraphicItem::Image { rect, media },
    }
}

impl Reader<'_> {
    /// The drawing part of a smart graphic (`a:graphicData` with `dgm:relIds`): the one its
    /// data part names, else the drawing numbered like the data part. `None` when there's none.
    pub(super) fn diagram_part(&mut self, gd: &El, rels: &Rels) -> Option<String> {
        let data = self.diagram_data(gd, rels)?;
        let ext_id = self.graphic_part(&data).and_then(|d| d.find("dsp:dataModelExt").and_then(|e| e.attr("relId")).map(str::to_string));
        let is_drawing = |r: &&Rel| !r.external && rel_is(&r.kind, rt::DIAGRAM_DRAWING);
        let drawing = ext_id.as_deref().and_then(|id| rels.by_id(id)).filter(is_drawing).or_else(|| {
            // No usable relationship id: the drawing whose number matches the data part's.
            let num = |t: &str| t.rsplit('/').next().unwrap_or(t).chars().filter(char::is_ascii_digit).collect::<String>();
            let n = num(&data);
            rels.list.iter().filter(is_drawing).find(|r| !n.is_empty() && num(&r.target) == n)
        });
        drawing.map(|r| r.target.clone())
    }

    /// The id of the relationship to a smart graphic's drawing part, as its data part names it
    /// (`dsp:dataModelExt relId`): the id the parts use, not the markup, so it's kept with them.
    pub(super) fn diagram_drawing_rel(&mut self, gd: &El, rels: &Rels) -> Option<String> {
        let data = self.diagram_data(gd, rels)?;
        let id = self.graphic_part(&data)?.find("dsp:dataModelExt")?.attr("relId")?.to_string();
        rels.by_id(&id).is_some_and(|r| !r.external && rel_is(&r.kind, rt::DIAGRAM_DRAWING)).then_some(id)
    }

    /// The layout definition part of a smart graphic (`dgm:relIds r:lo`).
    pub(super) fn diagram_layout(&mut self, gd: &El, rels: &Rels) -> Option<String> {
        super::part_of(rels, gd.child("dgm:relIds")?.attr("r:lo")?, rt::DIAGRAM_LAYOUT)
    }

    /// The data model part of a smart graphic (`dgm:relIds r:dm`).
    pub(super) fn diagram_data(&mut self, gd: &El, rels: &Rels) -> Option<String> {
        super::part_of(rels, gd.child("dgm:relIds")?.attr("r:dm")?, rt::DIAGRAM_DATA)
    }

    /// The items of the smart graphic's drawing part at `path`, fitted to `w` × `h` points, with the
    /// prompts of the data model part at `data` and laid out by the layout definition part at
    /// `layout`.
    pub(super) fn diagram_drawing(&mut self, path: &str, data: Option<&str>, layout: Option<&str>, w: f32, h: f32) -> Vec<GraphicItem> {
        let Some(root) = self.graphic_part(path) else { return Vec::new() };
        let model = data.and_then(|d| self.graphic_part(d));
        let layout = layout.and_then(|l| self.graphic_part(l));
        let drels = self.pkg.rels(path);
        let palette = self.doc.palette();
        let formats = self.formats.clone();
        let mut image = |id: &str| self.media_for(&drels, id);
        diagram_items(&root, model.as_deref(), layout.as_deref(), &palette, &formats, w, h, &mut image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_items_become_docs_graphic_items() {
        // The shared reader's items in Doc's types: a rounded rectangle in the theme's accent with
        // its text, the theme passed through in Doc's colours.
        let x = r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr><dsp:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="2000"/><a:t>Foo</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let root = crate::xml::parse(x.as_bytes()).unwrap();
        let out = diagram_items(&root, None, None, &Palette::default(), &ThemeFormats::default(), 100.0, 50.0, &mut |_| None);
        assert!(
            matches!(&out[0], GraphicItem::Shape { geometry, fill: kition_doc_doc::drawing::Fill::Solid(c), .. } if geometry.preset_name() == Some("roundRect") && kition_doc_doc::drawing::rgb_of(c) == Rgb(0x15, 0x60, 0x82)),
            "{out:?}"
        );
        assert!(matches!(&out[1], GraphicItem::Text { text, size, .. } if text == "Foo" && *size == 20.0), "{out:?}");
    }

    #[test]
    fn a_diagrams_text_keeps_the_marks_of_its_runs() {
        let x = r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm></dsp:spPr><dsp:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="2000"/><a:t>m</a:t></a:r><a:r><a:rPr sz="2000" i="1" baseline="30000"/><a:t>2</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#;
        let root = crate::xml::parse(x.as_bytes()).unwrap();
        let out = diagram_items(&root, None, None, &Palette::default(), &ThemeFormats::default(), 100.0, 50.0, &mut |_| None);
        let GraphicItem::Text { text, runs, .. } = &out[1] else { panic!("text second: {out:?}") };
        assert_eq!(text, "m2");
        let marks: Vec<_> = runs.iter().map(|run| (run.text.as_str(), run.props.italic, run.props.baseline)).collect();
        assert_eq!(marks, [("m", None, None), ("2", Some(true), Some(0.3))]);
    }

    #[test]
    fn a_diagrams_text_without_spaces_goes_on_on_the_next_line() {
        let text = "\u{6587}".repeat(12);
        let x = format!(
            r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="635000" cy="635000"/></a:xfrm></dsp:spPr><dsp:txBody><a:bodyPr lIns="0" rIns="0"/><a:p><a:r><a:rPr sz="1000"/><a:t>{text}</a:t></a:r></a:p></dsp:txBody></dsp:sp></dsp:spTree></dsp:drawing>"#
        );
        let root = crate::xml::parse(x.as_bytes()).unwrap();
        let out = diagram_items(&root, None, None, &Palette::default(), &ThemeFormats::default(), 50.0, 50.0, &mut |_| None);
        let lines: Vec<usize> =
            out.iter().filter_map(|i| if let GraphicItem::Text { text, .. } = i { Some(text.chars().count()) } else { None }).collect();
        assert_eq!(lines, [5, 5, 2], "five letters of 10 pt fill 50 pt");
    }

    #[test]
    fn a_diagrams_shapes_are_painted_by_their_style_and_the_theme() {
        let theme = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme><a:fillStyleLst><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:lumOff val="17500"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"/></a:gs></a:gsLst><a:lin ang="0"/></a:gradFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="dash"/></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst><a:outerShdw blurRad="101600" dist="50800" dir="5400000"><a:schemeClr val="phClr"><a:alpha val="60000"/></a:schemeClr></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;
        let sp = |prst: &str| {
            format!(
                r#"<dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="635000" cy="381000"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom></dsp:spPr><dsp:style><a:lnRef idx="1"><a:schemeClr val="lt1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="1"><a:scrgbClr r="0" g="0" b="0"/></a:effectRef></dsp:style></dsp:sp>"#
            )
        };
        let x = format!(
            r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree>{}{}</dsp:spTree></dsp:drawing>"#,
            sp("rect"),
            sp("cube")
        );
        let (root, theme) = (crate::xml::parse(x.as_bytes()).unwrap(), crate::xml::parse(theme.as_bytes()).unwrap());
        let out = diagram_items(&root, None, None, &Palette::default(), &ThemeFormats::read(&theme), 50.0, 30.0, &mut |_| None);
        let GraphicItem::Shape { fill: Fill::Gradient(g), stroke, effects, .. } = &out[0] else { panic!("{out:?}") };
        let accent1 = kition_doc_doc::Color::theme(kition_doc_doc::color::SchemeSlot::Accent1);
        assert_eq!((g.stops.len(), &g.stops[1].color), (2, &accent1));
        assert!(stroke.dash.is_some() && stroke.width == Some(0.5), "{stroke:?}");
        assert_eq!(effects.shadow.as_ref().map(|s| s.color.clone()), Some(accent1.with_alpha(0.6)));
        // The faces of a cube: one is the gradient, the others its colour lighter and darker; one shadow.
        let faces: Vec<_> =
            out[1..].iter().filter_map(|i| if let GraphicItem::Path { fill, effects, .. } = i { Some((fill, effects)) } else { None }).collect();
        assert_eq!(faces.iter().filter(|(fill, _)| matches!(fill, Fill::Gradient(_))).count(), 1, "{faces:?}");
        assert!(faces.iter().filter(|(fill, _)| matches!(fill, Fill::Solid(_))).count() >= 2, "{faces:?}");
        assert_eq!(faces.iter().filter(|(_, effects)| effects.shadow.is_some()).count(), 1, "{faces:?}");
    }

    #[test]
    fn a_block_list_is_laid_out_for_its_frame_by_its_layout_definition() {
        // Two 50 x 30 pt boxes drawn one above the other (for a 50 x 70 pt frame), in a frame
        // 120 x 40 pt: the layout definition's snake puts them side by side.
        let sp = |y: u32| {
            format!(
                r#"<dsp:sp><dsp:spPr><a:xfrm><a:off x="0" y="{}"/><a:ext cx="635000" cy="381000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></dsp:spPr></dsp:sp>"#,
                y * 12700
            )
        };
        let x = format!(
            r#"<dsp:drawing xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="635000" cy="889000"/></a:xfrm></dsp:grpSpPr>{}{}</dsp:spTree></dsp:drawing>"#,
            sp(0),
            sp(40)
        );
        let layout = r#"<dgm:layoutDef xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:layoutNode name="diagram"><dgm:alg type="snake"><dgm:param type="flowDir" val="row"/></dgm:alg><dgm:constrLst><dgm:constr type="h" for="ch" forName="node" refType="w" refFor="ch" refForName="node" fact="0.6"/><dgm:constr type="w" for="ch" forName="sibTrans" refType="w" refFor="ch" refForName="node" fact="0.1"/></dgm:constrLst></dgm:layoutNode></dgm:layoutDef>"#;
        let (root, layout) = (crate::xml::parse(x.as_bytes()).unwrap(), crate::xml::parse(layout.as_bytes()).unwrap());
        let tops = |out: &[GraphicItem]| -> Vec<f32> {
            out.iter().filter_map(|i| if let GraphicItem::Shape { rect, .. } = i { Some(rect[1]) } else { None }).collect()
        };
        let laid = diagram_items(&root, None, Some(&layout), &Palette::default(), &ThemeFormats::default(), 120.0, 40.0, &mut |_| None);
        let t = tops(&laid);
        assert!(t.len() == 2 && (t[0] - t[1]).abs() < 0.01, "side by side: {laid:?}");
        // Without the layout definition the stored drawing keeps its arrangement.
        let stored = diagram_items(&root, None, None, &Palette::default(), &ThemeFormats::default(), 120.0, 40.0, &mut |_| None);
        let t = tops(&stored);
        assert!(t.len() == 2 && t[1] > t[0], "one above the other: {stored:?}");
    }
}
