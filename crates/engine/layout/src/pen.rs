//! How an outline is drawn, besides its colour and its width: its ends and corners, its dashes, its
//! opacity and its gradient.

use std::sync::Arc;

use kition_doc_doc::Palette;
use kition_doc_doc::drawing::{Line, fill_gradient, line_alpha, line_dash};
use kition_doc_geom::Rect;
use kition_office_core::stored::{LineCap, LineJoin};

use crate::display::PathGradient;

/// The pen an outline is drawn with.
#[derive(Clone, Debug)]
pub struct Pen {
    /// The opacity.
    pub alpha: f32,
    /// How the ends of an open line, and of its dashes, are cut.
    pub cap: kurbo::Cap,
    pub join: kurbo::Join,
    /// How far a miter join may reach, as a multiple of the width; a sharper corner is cut.
    pub miter_limit: f64,
    /// Dashes and gaps, as multiples of the width; none for a solid line.
    pub dashes: Vec<f64>,
    /// A gradient over the shape the line outlines (the line's colour is its first, for what draws one).
    pub gradient: Option<Arc<PathGradient>>,
}

impl Default for Pen {
    fn default() -> Pen {
        Pen { alpha: 1.0, cap: kurbo::Cap::Butt, join: kurbo::Join::Round, miter_limit: 8.0, dashes: Vec::new(), gradient: None }
    }
}

impl Pen {
    /// The pen of `line`, the outline of a shape at `rect`. A line that does not say how ends flat and
    /// has round corners.
    pub fn of(line: &Line, rect: Rect, palette: &Palette) -> Pen {
        let gradient = line.fill.as_ref().and_then(|fill| fill_gradient(fill, palette));
        Pen {
            alpha: line_alpha(line),
            cap: match line.cap {
                None | Some(LineCap::Flat) => kurbo::Cap::Butt,
                Some(LineCap::Round) => kurbo::Cap::Round,
                Some(LineCap::Square) => kurbo::Cap::Square,
            },
            join: match line.join {
                None | Some(LineJoin::Round) => kurbo::Join::Round,
                Some(LineJoin::Bevel) => kurbo::Join::Bevel,
                Some(LineJoin::Miter) => kurbo::Join::Miter,
            },
            miter_limit: line.miter_limit.filter(|limit| limit.is_finite()).map_or(8.0, |limit| limit.clamp(1.0, 1000.0)),
            dashes: line_dash(line).map(|dash| dash.pattern()).unwrap_or_default(),
            gradient: gradient.map(|gradient| Arc::new(PathGradient { gradient, rect })),
        }
    }

    /// The stroke of a line `width` points wide.
    pub fn stroke(&self, width: f64) -> kurbo::Stroke {
        let stroke = kurbo::Stroke::new(width).with_caps(self.cap).with_join(self.join).with_miter_limit(self.miter_limit);
        if self.dashes.is_empty() { stroke } else { stroke.with_dashes(0.0, self.dashes.iter().map(|d| d * width)) }
    }

    /// The gradient to draw with, one of two colours or more.
    pub fn gradient(&self) -> Option<&PathGradient> {
        self.gradient.as_deref().filter(|g| g.gradient.stops.len() >= 2)
    }
}
