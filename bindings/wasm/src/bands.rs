//! The pages drawn at the editor's zoom in bands: at a zoom that is not
//! 1 : 1 (the editor's usual 133 %, any zoom on a 2x screen) each page is drawn in bands of
//! [`BAND_ROWS`] screen pixels, on the pixel grid kit-editor's canvas uses (whole pixels from the
//! canvas origin at that zoom), and the bands are kept until the document, the zoom or the fonts
//! change.
//! A scroll then draws only the bands it uncovers, and typing only the bands its damaged area
//! reaches ([`DocDocument::carry_bands`]): the others are the same pixels. A band is always drawn
//! the same way, whatever area asked for it, so a repaint of a part of the view is pixel for pixel
//! the whole view drawn again.

use std::collections::HashMap;

use kition_kit::KitDocument;
use kition_kit::tools::ToolDamage;

use crate::DocDocument;

/// A band's height in screen pixels.
pub(crate) const BAND_ROWS: i64 = 128;
/// The widest band (a page wider than this at its zoom is drawn as before, piece by piece).
const WIDEST: i64 = 4096;
/// The bands kept, at most, in bytes.
const KEPT_BYTES: usize = 48 << 20;

/// One band of a page: premultiplied RGBA, `w` × `h`, at (`x`, `y`) on the zoom's pixel grid.
struct Band {
    x: i64,
    y: i64,
    w: u32,
    h: u32,
    pixels: Vec<u8>,
}

/// The bands drawn, for one revision of the pages, one zoom and one set of fonts.
#[derive(Default)]
pub(crate) struct Bands {
    /// The revision and the zoom (its bits) they were drawn for, and the font database's revision:
    /// a face added since (a font the host lent, one of the package) changes them.
    key: Option<(u64, u64, u64)>,
    /// By page and band number.
    map: HashMap<(usize, i64), Band>,
    bytes: usize,
}

impl Bands {
    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
        self.key = None;
    }
}

/// `value` as a whole number when it is one (within rounding), else `None`.
fn whole(value: f64) -> Option<i64> {
    let rounded = value.round();
    ((value - rounded).abs() < 1e-4 && rounded.abs() < 1e12).then_some(rounded as i64)
}

impl DocDocument {
    /// Premultiplied RGBA of the canvas area at (`x`, `y`) at `scale` pixels per point, from the
    /// bands; `None` when the area is not on the zoom's pixel grid (or a page is too wide), which
    /// [`DocDocument::compose`] then draws.
    pub(crate) fn banded(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Option<Vec<u8>> {
        let (gx, gy) = (whole(x * scale)?, whole(y * scale)?);
        let revision = self.revision();
        let layout = self.drawn_layout();
        let areas = Self::areas(&layout);
        let key = (revision, scale.to_bits(), kition_doc_fonts::FontDb::global().revision());
        let mut bands = self.bands.borrow_mut();
        if bands.key != Some(key) {
            bands.clear();
            bands.key = Some(key);
        }
        let mut out = self.pasteboard.repeat(width as usize * height as usize);
        let (ox1, oy1) = (gx + i64::from(width), gy + i64::from(height));
        let session = self.session.borrow();
        let doc = self.shown_preedit().map_or(&session.doc, |preedit| &preedit.doc);
        let options = self.render_options();
        for (index, area) in areas.iter().enumerate() {
            let Some(page) = layout.pages.get(index) else { continue };
            let (px, py) = (area.x * scale, area.y * scale);
            let (i0, j0) = (px.floor() as i64, py.floor() as i64);
            let (i1, j1) = (((area.x + area.w) * scale).ceil() as i64, ((area.y + area.h) * scale).ceil() as i64);
            if i1 <= gx || i0 >= ox1 || j1 <= gy || j0 >= oy1 {
                continue;
            }
            if i1 - i0 > WIDEST {
                return None;
            }
            let first = (j0.max(gy) - j0) / BAND_ROWS;
            let last = (j1.min(oy1) - 1 - j0) / BAND_ROWS;
            for number in first..=last {
                if !bands.map.contains_key(&(index, number)) {
                    let top = j0 + number * BAND_ROWS;
                    let (w, h) = ((i1 - i0) as u32, BAND_ROWS.min(j1 - top).max(1) as u32);
                    // Page points → this band's pixels, the same for every area that needs it.
                    let view = kurbo::Affine::translate((px - i0 as f64, py - top as f64)) * kurbo::Affine::scale(scale);
                    let rendered = kition_doc_render::render_region(doc, page, w, h, view, &options);
                    if rendered.width != w || rendered.height != h {
                        return None;
                    }
                    if bands.bytes > KEPT_BYTES {
                        let key = bands.key;
                        bands.clear();
                        bands.key = key;
                    }
                    bands.bytes += rendered.pixels.len();
                    bands.map.insert((index, number), Band { x: i0, y: top, w, h, pixels: rendered.pixels });
                }
                let Some(band) = bands.map.get(&(index, number)) else { continue };
                blit_part(&mut out, (gx, gy, width), band);
            }
        }
        Some(out)
    }

    /// After typed text changed only `damage` (canvas points): the bands drawn before it that it
    /// does not reach are the pages' pixels at the new revision too.
    pub(crate) fn carry_bands(&self, before: u64, damage: &ToolDamage) {
        let revision = self.revision();
        let mut bands = self.bands.borrow_mut();
        let Some((drawn, zoom, fonts)) = bands.key else { return };
        if drawn != before {
            return;
        }
        let scale = f64::from_bits(zoom);
        let (x0, y0) = ((damage.x0 * scale).floor() as i64 - 1, (damage.y0 * scale).floor() as i64 - 1);
        let (x1, y1) = ((damage.x1 * scale).ceil() as i64 + 1, (damage.y1 * scale).ceil() as i64 + 1);
        let empty = damage.x1 <= damage.x0 || damage.y1 <= damage.y0;
        bands.map.retain(|_, band| empty || band.x + i64::from(band.w) <= x0 || band.x >= x1 || band.y + i64::from(band.h) <= y0 || band.y >= y1);
        bands.bytes = bands.map.values().map(|band| band.pixels.len()).sum();
        bands.key = Some((revision, zoom, fonts));
    }
}

/// Copies the part of `band` inside the output (`gx`, `gy` its origin on the grid, `width` wide).
fn blit_part(out: &mut [u8], (gx, gy, width): (i64, i64, u32), band: &Band) {
    let height = out.len() as i64 / 4 / i64::from(width.max(1));
    let (x0, x1) = (band.x.max(gx), (band.x + i64::from(band.w)).min(gx + i64::from(width)));
    let (y0, y1) = (band.y.max(gy), (band.y + i64::from(band.h)).min(gy + height));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let len = ((x1 - x0) * 4) as usize;
    for row in y0..y1 {
        let from = (((row - band.y) * i64::from(band.w) + (x0 - band.x)) * 4) as usize;
        let to = (((row - gy) * i64::from(width) + (x0 - gx)) * 4) as usize;
        if let (Some(source), Some(target)) = (band.pixels.get(from..from + len), out.get_mut(to..to + len)) {
            target.copy_from_slice(source);
        }
    }
}
