//! Pictures with a 3-D rotation (`a:scene3d`): what a picture draws, seen through its camera
//! ([`kition_office_core::camera`]).

use kition_office_core::camera::Camera;
use kurbo::Vec2;

use crate::Rect;
use crate::display::{Draw, Seen};

/// What a camera in perspective takes in by the width of its field of view, points: 12.5 inches.
const FIELD: f64 = 900.0;

/// How far from where it is seen a point of a picture in perspective may be drawn, points.
const NEAR_ENOUGH: f64 = 0.15;

/// The most pieces a picture in perspective is drawn in, along each side.
const MOST_PIECES: usize = 16;

/// How far a piece is drawn into the next one, which covers it: no seam shows between them.
const OVERLAP: f32 = 0.5;

/// What a picture at `rect` draws, as the camera of its 3-D settings `raw` shows it. As it is without a
/// camera, and for one that would show it from its edge.
pub(crate) fn seen(draws: Vec<Draw>, rect: Rect, raw: Option<&str>) -> Vec<Draw> {
    let Some(camera) = raw.and_then(|raw| Camera::read(raw, FIELD)).filter(|camera| !camera.edge_on()) else { return draws };
    if draws.is_empty() || ![rect.x, rect.y, rect.w, rect.h].iter().all(|v| v.is_finite()) {
        return draws;
    }
    let pieces = pieces(&camera, rect);
    vec![Draw::Seen { pieces, items: draws }]
}

/// The pieces a picture at `rect` is drawn in, each with the affine map nearest to what the camera does
/// there: a single one where nothing is in perspective.
fn pieces(camera: &Camera, rect: Rect) -> Vec<Seen> {
    let centre = Vec2::new(f64::from(rect.x + rect.w / 2.0), f64::from(rect.y + rect.h / 2.0));
    let Some(eye) = camera.eye else {
        return vec![Seen { clip: None, place: affine(camera, centre, Vec2::ZERO) }];
    };
    // What is left out of a piece grows with the square of its size.
    let size = 2.0 * (NEAR_ENOUGH * eye).sqrt();
    let count = |length: f32| ((f64::from(length) / size).ceil() as usize).clamp(1, MOST_PIECES);
    let (columns, rows) = (count(rect.w), count(rect.h));
    let (w, h) = (rect.w / columns as f32, rect.h / rows as f32);
    // The pieces at the edge take in what is drawn around the picture: its line, its shadow.
    let around = rect.w + rect.h;
    let side = |index: usize, count: usize, from: f32, size: f32| {
        let start = if index == 0 { from - around } else { from + size * index as f32 };
        let end = if index + 1 == count { from + size * count as f32 + around } else { from + size * (index + 1) as f32 + OVERLAP };
        (start, end - start)
    };
    let mut out = Vec::with_capacity(columns * rows);
    for row in 0..rows {
        for column in 0..columns {
            let ((x, width), (y, height)) = (side(column, columns, rect.x, w), side(row, rows, rect.y, h));
            let at = Vec2::new(f64::from(rect.x + w * (column as f32 + 0.5)), f64::from(rect.y + h * (row as f32 + 0.5))) - centre;
            out.push(Seen { clip: Some(Rect { x, y, w: width, h: height }), place: affine(camera, centre, at) });
        }
    }
    out
}

/// The affine map nearest to what the camera does around `at`, a point from the picture's `centre`.
fn affine(camera: &Camera, centre: Vec2, at: Vec2) -> [f32; 6] {
    let (x, y) = (Vec2::new(0.5, 0.0), Vec2::new(0.0, 0.5));
    let (across, down) = (camera.seen(at + x) - camera.seen(at - x), camera.seen(at + y) - camera.seen(at - y));
    let from = centre + at;
    let to = centre + camera.seen(at) - across * from.x - down * from.y;
    [across.x, across.y, down.x, down.y, to.x, to.y].map(|v| v as f32)
}
