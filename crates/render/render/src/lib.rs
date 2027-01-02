//! Kition Doc rasteriser: draws a page's display list with vello_cpu.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use kition_doc_doc::Document;
use kition_doc_doc::drawing::{Effects, Geom, Gradient, PictureAdjust, rgb_of};
use kition_doc_doc::outline::{self, FillMode, shaded, shaded_gradient};
use kition_doc_doc::props::Rgb;
use kition_doc_fonts::FontDb;
use kition_doc_layout::Page;
use kition_doc_layout::display::{DisplayOptions, Draw, PathGradient, Pen, Stroke, page_display};
use kition_doc_metafile::{Item, Picture, PlacedItem, Seg};
use vello_cpu::kurbo::{self, Affine, BezPath, Shape};
use vello_cpu::peniko;
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Worker threads for rasterising (0 on the web, where there are no threads).
pub fn default_threads() -> u16 {
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::available_parallelism().map(|n| (n.get().saturating_sub(1)).clamp(1, 8) as u16).unwrap_or(2)
    }
}

/// Largest raster side vello_cpu handles comfortably.
pub const MAX_SIDE: u32 = 16_000;

/// A rendered image (premultiplied RGBA8, row-major).
#[derive(Clone, Default)]
pub struct Rendered {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Rendered {
    /// The `w` × `h` pixels at (`x`, `y`), as far as the picture reaches.
    pub fn cropped(&self, x: u32, y: u32, w: u32, h: u32) -> Rendered {
        let (x, y) = (x.min(self.width), y.min(self.height));
        let (w, h) = (w.min(self.width - x), h.min(self.height - y));
        let stride = self.width as usize * 4;
        let (from, to) = (x as usize * 4, (x + w) as usize * 4);
        let rows = self.pixels.chunks_exact(stride.max(1)).skip(y as usize).take(h as usize);
        let pixels = rows.flat_map(|row| row.get(from..to).unwrap_or(&[])).copied().collect();
        Rendered { width: w, height: h, pixels }
    }
    pub fn to_straight(&self) -> Vec<u8> {
        let mut out = self.pixels.clone();
        for px in out.as_chunks_mut::<4>().0 {
            let a = px[3] as u32;
            if a != 0 && a != 255 {
                for c in px.iter_mut().take(3) {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }
    /// PNG bytes (empty on failure, logged).
    pub fn to_png(&self) -> Vec<u8> {
        let mut px = self.to_straight();
        px.resize(self.width as usize * self.height as usize * 4, 0);
        let Some(img) = image::RgbaImage::from_raw(self.width, self.height, px) else {
            log::error!("PNG encode: bad size {}×{}", self.width, self.height);
            return Vec::new();
        };
        let mut buf = Vec::new();
        if let Err(e) = img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png) {
            log::error!("PNG encode: {e}");
            return Vec::new();
        }
        buf
    }
    pub fn to_jpeg(&self, quality: u8) -> Vec<u8> {
        let rgba = self.to_straight();
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = p[3] as u32;
                let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                [mix(p[0]), mix(p[1]), mix(p[2])]
            })
            .collect();
        let mut buf = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100));
        let _ = image::ImageEncoder::write_image(enc, &rgb, self.width, self.height, image::ExtendedColorType::Rgb8);
        buf
    }
    /// Straight RGBA at (x, y) (transparent outside).
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0; 4];
        }
        let i = ((y as usize * self.width as usize) + x as usize) * 4;
        let Some(p) = self.pixels.get(i..i + 4) else { return [0; 4] };
        let a = p[3] as u32;
        if a == 0 {
            return [0; 4];
        }
        let un = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
        [un(p[0]), un(p[1]), un(p[2]), p[3]]
    }
}

/// The gradient of a path, over the shape it is part of.
fn path_gradient_paint(g: &PathGradient, opts: &RenderOptions) -> peniko::Gradient {
    let r = &g.rect;
    gradient_paint(&g.gradient, kurbo::Rect::new(r.x as f64, r.y as f64, r.right() as f64, r.bottom() as f64), opts)
}

/// Sets the stroke and the paint of an outline `width` points wide in `ink`, drawn with `pen`.
fn set_pen(ctx: &mut RenderContext, pen: &Pen, ink: Rgb, width: f64, opts: &RenderOptions) {
    match pen.gradient() {
        Some(g) => ctx.set_paint(path_gradient_paint(g, opts)),
        None => ctx.set_paint(color(opts.ink(ink), pen.alpha)),
    }
    ctx.set_stroke(pen.stroke(width));
}

/// A shape's gradient over its box `r`: linear along its angle (from the box's first corner it
/// meets to the last, as DrawingML's unscaled gradients run), or from the centre to the corners.
fn gradient_paint(g: &Gradient, r: kurbo::Rect, opts: &RenderOptions) -> peniko::Gradient {
    let stops: Vec<peniko::ColorStop> = g
        .stops
        .iter()
        .map(|s| peniko::ColorStop {
            offset: (s.pos as f32).clamp(0.0, 1.0),
            color: color(opts.ink(rgb_of(&s.color)), kition_doc_doc::effects::opacity(&s.color)).into(),
        })
        .collect();
    let c = r.center();
    if g.path.is_some() {
        let radius = (r.width().hypot(r.height()) / 2.0).max(1e-6);
        return peniko::Gradient::new_radial(c, radius as f32).with_stops(stops.as_slice());
    }
    let a = g.angle.to_radians();
    let d = kurbo::Vec2::new(a.cos(), a.sin());
    let reach = [r.origin(), kurbo::Point::new(r.x1, r.y0), kurbo::Point::new(r.x0, r.y1), kurbo::Point::new(r.x1, r.y1)]
        .iter()
        .map(|p| (*p - c).dot(d))
        .fold(0.0f64, f64::max);
    peniko::Gradient::new_linear(c - d * reach, c + d * reach).with_stops(stops.as_slice())
}

fn color(c: Rgb, alpha: f32) -> peniko::Color {
    peniko::Color::from_rgba8(c.0, c.1, c.2, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Upper bound on the bytes the two decoded-media caches keep together (about 256 MB), half each;
/// past its half a cache starts over.
const CACHE_BYTES: usize = 256 * 1024 * 1024 / 2;
/// Upper bound on cached entries per cache.
const CACHE_ENTRIES: usize = 256;

/// Decoded media by media key, shared across renders, with an approximate byte budget. An entry holds
/// the source bytes it was decoded from, so a hit needs the same allocation (`Arc::ptr_eq`), and that
/// allocation cannot be freed and its address reused while the entry lives.
struct MediaCache<T> {
    map: HashMap<String, Entry<T>>,
    bytes: usize,
}

struct Entry<T> {
    src: Arc<Vec<u8>>,
    val: T,
    size: usize,
}

impl<T: Clone> MediaCache<T> {
    fn get(&self, key: &str, src: &Arc<Vec<u8>>) -> Option<T> {
        let e = self.map.get(key)?;
        Arc::ptr_eq(&e.src, src).then(|| e.val.clone())
    }

    /// Stores `val` (about `size` bytes) with its source, whose bytes the entry keeps alive and so counts
    /// too. Clears the cache first when the budget or entry cap is hit; an entry larger than the whole
    /// budget is not kept.
    fn insert(&mut self, key: &str, src: &Arc<Vec<u8>>, val: T, size: usize) {
        let size = size.saturating_add(src.len());
        if size > CACHE_BYTES {
            return;
        }
        if let Some(old) = self.map.remove(key) {
            self.bytes = self.bytes.saturating_sub(old.size);
        }
        if self.map.len() >= CACHE_ENTRIES || self.bytes.saturating_add(size) > CACHE_BYTES {
            self.map.clear();
            self.bytes = 0;
        }
        self.map.insert(key.to_string(), Entry { src: src.clone(), val, size });
        self.bytes = self.bytes.saturating_add(size);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn images() -> &'static Mutex<MediaCache<Option<Arc<Pixmap>>>> {
    static C: std::sync::OnceLock<Mutex<MediaCache<Option<Arc<Pixmap>>>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(MediaCache { map: HashMap::new(), bytes: 0 }))
}

fn vectors() -> &'static Mutex<MediaCache<Option<Arc<Vector>>>> {
    static C: std::sync::OnceLock<Mutex<MediaCache<Option<Arc<Vector>>>>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(MediaCache { map: HashMap::new(), bytes: 0 }))
}

/// Decode an encoded image to a premultiplied pixmap. A photo is in memory as decoded and as the
/// pixmap, never a third time: in a page, memory the engine is not given ends it.
pub fn decode_pixmap(bytes: &[u8]) -> Option<Pixmap> {
    // The size first: a picture no pixmap can hold is not decoded to find that out.
    if image_size(bytes).is_some_and(|(w, h)| !fits_pixmap(w, h)) {
        return None;
    }
    match image::load_from_memory(bytes).ok()? {
        image::DynamicImage::ImageRgb8(img) => {
            let (w, h) = img.dimensions();
            let opaque = |p: &[u8; 3]| vello_cpu::color::PremulRgba8 { r: p[0], g: p[1], b: p[2], a: 255 };
            fits_pixmap(w, h).then(|| Pixmap::from_parts(img.as_raw().as_chunks::<3>().0.iter().map(opaque).collect(), w as u16, h as u16))
        }
        img => {
            let img = img.into_rgba8();
            premul_pixmap(img.width(), img.height(), img.as_raw())
        }
    }
}

/// Whether a pixmap can be `w` × `h`: not empty, nor longer than its sides count.
fn fits_pixmap(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= u16::MAX as u32 && h <= u16::MAX as u32
}

/// A premultiplied pixmap from straight RGBA8 rows. None for empty, oversized or mis-sized input
/// (the pixmap constructor asserts the length).
fn premul_pixmap(w: u32, h: u32, rgba: &[u8]) -> Option<Pixmap> {
    if !fits_pixmap(w, h) {
        return None;
    }
    if rgba.len() != (w as usize * h as usize).saturating_mul(4) {
        return None;
    }
    let data: Vec<vello_cpu::color::PremulRgba8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = p[3] as u16;
            let m = |c: u8| ((c as u16 * a + 127) / 255) as u8;
            vello_cpu::color::PremulRgba8 { r: m(p[0]), g: m(p[1]), b: m(p[2]), a: p[3] }
        })
        .collect();
    Some(Pixmap::from_parts(data, w as u16, h as u16))
}

/// Pixel size of an encoded image.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_dimensions().ok()
}

/// A metafile (WMF/EMF) picture, parsed once. The geometry comes placed by the metafile crate; the
/// bitmaps are pixmaps, one per picture item (None for paths and undecodable bitmaps).
struct Vector {
    pic: Picture,
    pixmaps: Vec<Option<Arc<Pixmap>>>,
}

impl Vector {
    /// Approximate memory held: pixels, path segments and text.
    fn bytes(&self) -> usize {
        let px: usize = self.pixmaps.iter().flatten().map(|p| p.width() as usize * p.height() as usize * 4).sum();
        let segs: usize = self
            .pic
            .items
            .iter()
            .map(|it| match it {
                Item::Path { segs, .. } => segs.len() * std::mem::size_of::<Seg>(),
                Item::Bitmap { .. } => 0,
                Item::Text(t) => t.text.len() + t.family.len(),
            })
            .sum();
        px + segs
    }
}

/// The metafile picture for a media key. None when the bytes are not a metafile or do not parse, so
/// the caller falls back to the raster path (and the grey box).
fn vector_for(doc: &Document, key: &str) -> Option<Arc<Vector>> {
    let bytes = doc.media.get(key)?;
    if !kition_doc_metafile::is_metafile(bytes) {
        return None;
    }
    if let Some(v) = lock(vectors()).get(key, bytes) {
        return v;
    }
    let v = build_vector(bytes).map(Arc::new);
    if v.is_none() {
        log::warn!("picture `{key}` is a metafile that could not be read");
    }
    let size = v.as_ref().map_or(0, |v| v.bytes());
    lock(vectors()).insert(key, bytes, v.clone(), size);
    v
}

/// Parses a metafile and decodes its bitmaps. None when the picture has no usable size.
fn build_vector(bytes: &[u8]) -> Option<Vector> {
    let mut pic = kition_doc_metafile::parse(bytes).ok()?;
    if !pic.has_size() {
        return None;
    }
    // The pixels move into the pixmaps; the picture keeps only the geometry.
    let pixmaps = pic.items.iter_mut().map(|it| it.take_pixels().and_then(|(w, h, px)| premul_pixmap(w, h, &px)).map(Arc::new)).collect();
    Some(Vector { pic, pixmaps })
}

fn rgba_color(c: [u8; 4]) -> peniko::Color {
    peniko::Color::from_rgba8(c[0], c[1], c[2], c[3])
}

/// Draws a metafile picture into `r` (page points): fills and strokes in page space (so strokes keep
/// their width under non-uniform scaling), bitmaps stretched, all clipped to `r` and faded by `alpha`.
/// Strokes have round caps and joins, as GDI draws them, and are at least one device pixel wide, so
/// cosmetic (width 0) pens show as hairlines at any zoom.
fn draw_vector(ctx: &mut RenderContext, v: &Vector, r: &kurbo::Rect, crop: &[f32; 4], alpha: f32, view: Affine) {
    ctx.set_transform(view);
    let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
    let faded = alpha < 1.0;
    if faded {
        ctx.push_opacity_layer(alpha);
    }
    ctx.push_clip_layer(&r.to_path(0.1));
    let pixel = device_pixel(view);
    for it in v.pic.place(*r, *crop) {
        match it {
            PlacedItem::Path { path, fill, stroke, even_odd } => {
                if let Some(f) = fill {
                    ctx.set_paint(rgba_color(f));
                    ctx.set_fill_rule(if even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
                    ctx.fill_path(&path);
                }
                if let Some((s, w)) = stroke {
                    ctx.set_paint(rgba_color(s));
                    ctx.set_stroke(kurbo::Stroke::new(w.max(pixel)).with_caps(kurbo::Cap::Round).with_join(kurbo::Join::Round));
                    ctx.stroke_path(&path);
                }
            }
            PlacedItem::Bitmap { index, rect } => {
                let Some(Some(pm)) = v.pixmaps.get(index) else { continue };
                let (pw, ph) = (pm.width().max(1) as f64, pm.height().max(1) as f64);
                ctx.set_paint(vello_cpu::Image {
                    image: vello_cpu::ImageSource::Pixmap(pm.clone()),
                    sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium),
                });
                ctx.set_paint_transform(Affine::translate((rect.x0, rect.y0)) * Affine::scale_non_uniform(rect.width() / pw, rect.height() / ph));
                ctx.fill_rect(&rect);
                ctx.reset_paint_transform();
            }
        }
    }
    ctx.set_fill_rule(peniko::Fill::NonZero);
    ctx.pop_layer();
    if faded {
        ctx.pop_layer();
    }
}

/// One device pixel in page points under `view` (its mean axis scale); 1 for a degenerate transform.
fn device_pixel(view: Affine) -> f64 {
    let c = view.as_coeffs();
    let scale = (c[0].hypot(c[1]) + c[2].hypot(c[3])) / 2.0;
    if scale.is_finite() && scale > 1e-9 { 1.0 / scale } else { 1.0 }
}

/// The pixmap of picture `key` with its colour adjustments applied (cached apart from the
/// picture as it is).
fn adjusted_pixmap_for(doc: &Document, key: &str, adjust: &PictureAdjust) -> Option<Arc<Pixmap>> {
    if !kition_doc_doc::drawing::changes_colours(adjust) {
        return pixmap_for(doc, key);
    }
    let bytes = doc.media.get(key)?;
    let cache_key = format!("{key}#{adjust:?}");
    if let Some(v) = lock(images()).get(&cache_key, bytes) {
        return v;
    }
    let pm = image::load_from_memory(bytes).ok().and_then(|img| {
        let mut img = img.into_rgba8();
        kition_doc_doc::drawing::apply_adjust(adjust, &mut img);
        let (w, h) = img.dimensions();
        premul_pixmap(w, h, img.as_raw()).map(Arc::new)
    });
    let size = pm.as_ref().map_or(0, |p| p.width() as usize * p.height() as usize * 4);
    lock(images()).insert(&cache_key, bytes, pm.clone(), size);
    pm
}

fn pixmap_for(doc: &Document, key: &str) -> Option<Arc<Pixmap>> {
    let bytes = doc.media.get(key)?;
    if let Some(v) = lock(images()).get(key, bytes) {
        return v;
    }
    let pm = decode_pixmap(bytes).map(Arc::new);
    let size = pm.as_ref().map_or(0, |p| p.width() as usize * p.height() as usize * 4);
    lock(images()).insert(key, bytes, pm.clone(), size);
    pm
}

/// Options for a page raster.
#[derive(Clone, Debug)]
pub struct RenderOptions {
    pub display: DisplayOptions,
    /// Paper colour (page colour from Design › Page Color, else white).
    pub paper: Rgb,
    /// Colour for formatting marks.
    pub mark_color: Rgb,
    /// Thicken glyphs slightly the way macOS draws text on screen ("font smoothing"), so pages
    /// look like they do in other Mac apps. For on-screen rasters only: exports stay exact.
    pub text_darkening: bool,
    /// Dark page (View › Switch Modes): every colour but pictures has its lightness inverted, so
    /// white paper turns black and black text white while hues stay the same. Screen only.
    pub dark: bool,
    /// The grey that black becomes on a dark page (white paper turns this, not pure black).
    pub dark_paper: u8,
}

/// Default grey for a dark page's paper.
pub const DARK_PAPER: u8 = 0x33;

impl RenderOptions {
    /// The on-screen colour for a document colour (see [`RenderOptions::dark`]).
    pub fn ink(&self, c: Rgb) -> Rgb {
        if !self.dark {
            return c;
        }
        // Invert, then lift the blacks to the paper grey so the page isn't a black hole.
        let Rgb(r, g, b) = invert_lightness(c);
        let p = self.dark_paper as u32;
        let lift = |v: u8| (p + v as u32 * (255 - p) / 255).min(255) as u8;
        Rgb(lift(r), lift(g), lift(b))
    }
}

/// Invert HSL lightness, keeping hue and saturation: shifting every channel by
/// `255 - max - min` maps the lightest channel to `255 - min` and the darkest to `255 - max`.
pub fn invert_lightness(c: Rgb) -> Rgb {
    let (r, g, b) = (c.0 as i32, c.1 as i32, c.2 as i32);
    let d = 255 - r.max(g).max(b) - r.min(g).min(b);
    let f = |v: i32| (v + d).clamp(0, 255) as u8;
    Rgb(f(r), f(g), f(b))
}

impl Default for RenderOptions {
    fn default() -> Self {
        RenderOptions {
            display: DisplayOptions::default(),
            paper: Rgb::WHITE,
            mark_color: Rgb(0x2B, 0x57, 0x9A),
            text_darkening: false,
            dark: false,
            dark_paper: DARK_PAPER,
        }
    }
}

/// Render a whole page at `scale` pixels per point.
pub fn render_page(doc: &Document, page: &Page, scale: f32, opts: &RenderOptions) -> Rendered {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let w = ((page.w * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let h = ((page.h.min(1e6) * scale).ceil() as u32).clamp(1, MAX_SIDE);
    render_region(doc, page, w, h, Affine::scale(scale as f64), opts)
}

/// Render a page into a `w`×`h` raster with `view` (page points → pixels).
pub fn render_region(doc: &Document, page: &Page, w: u32, h: u32, view: Affine, opts: &RenderOptions) -> Rendered {
    let (w16, h16) = (w.clamp(1, MAX_SIDE) as u16, h.clamp(1, MAX_SIDE) as u16);
    let mut ctx = RenderContext::new_with(w16, h16, vello_cpu::RenderSettings { num_threads: default_threads(), ..Default::default() });
    ctx.set_transform(Affine::IDENTITY);
    let pal = doc.palette();
    ctx.set_paint(color(opts.ink(pal.opt(doc.settings.page_color.as_ref()).unwrap_or(opts.paper)), 1.0));
    ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64));
    // A gradient background runs across the page itself.
    if let (Some(g), Some(base)) = (&doc.settings.page_gradient, pal.opt(doc.settings.page_color.as_ref())) {
        let g = g.over(base, page.w, page.h);
        ctx.set_transform(view);
        ctx.set_paint(gradient_paint(&g, kurbo::Rect::new(0.0, 0.0, f64::from(page.w), f64::from(page.h)), opts));
        ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, f64::from(page.w), f64::from(page.h)));
        ctx.set_transform(Affine::IDENTITY);
    }
    let items = page_display(doc, page, &opts.display);
    let visible = view.inverse().transform_rect_bbox(kurbo::Rect::new(0.0, 0.0, w16 as f64, h16 as f64)).inflate(40.0, 40.0);
    if let Some(watermark) = kition_doc_layout::display::watermark(doc, page) {
        draw_watermark(&mut ctx, view, &watermark, opts);
    }
    for it in &items {
        draw(&mut ctx, doc, it, view, &visible, opts);
    }
    ctx.flush();
    let mut pixels = vec![0u8; w16 as usize * h16 as usize * 4];
    let mut res = Resources::new();
    if let Some(pm) = vello_cpu::PixmapMut::new(w16, h16, &mut pixels) {
        ctx.render(pm, &mut res);
    }
    Rendered { width: w16 as u32, height: h16 as u32, pixels }
}

/// Draws glyph `gid` of `face`, `size` units large with its origin at `at`, when it is a picture in
/// colours of its own (an emoji). The paint stays as it was.
fn colour_glyph(ctx: &mut RenderContext, face: kition_doc_fonts::FaceRef, gid: u32, size: f32, at: Affine, alpha: f32) {
    if !face.is_in_colour(gid) {
        return;
    }
    let data: &'static [u8] = face.get().data();
    let font = peniko::FontData::new(peniko::Blob::new(std::sync::Arc::new(data)), face.index());
    let faded = alpha < 1.0;
    if faded {
        ctx.push_opacity_layer(alpha.max(0.0));
    }
    ctx.set_transform(at);
    ctx.glyph_run(&mut Resources::new(), &font).font_size(size).hint(false).fill_glyphs(std::iter::once(vello_cpu::Glyph {
        id: gid,
        x: 0.0,
        y: 0.0,
    }));
    if faded {
        ctx.pop_layer();
    }
}

fn draw_watermark(ctx: &mut RenderContext, view: Affine, watermark: &kition_doc_layout::display::WatermarkDraw, opts: &RenderOptions) {
    ctx.set_paint(color(opts.ink(watermark.color), watermark.alpha));
    let db = FontDb::global();
    let mut x = 0.0;
    for (face, _, glyphs) in &watermark.parts {
        let k = 1.0 / face.upem.max(1.0);
        for g in glyphs {
            let o = db.outline(face, g.gid);
            let at = Affine::translate((x + f64::from(g.x_offset) * k, -f64::from(g.y_offset) * k));
            ctx.set_transform(view * watermark.place * at * Affine::scale(k));
            ctx.fill_path(&o);
            x += f64::from(g.x_advance) * k;
        }
    }
}

/// How far, in device pixels, macOS-style font smoothing pushes each side of a glyph outline out
/// at `ppem` device pixels per em. Values from Pathfinder (MIT/Apache-2.0), which measured them
/// against macOS: 1.21% of the pixel size horizontally and 1.25 times that vertically, each
/// capped at 0.3 px, and no darkening past 72 px per em. We stroke the outline, which grows it
/// evenly, so this is the mean of the two.
pub fn stem_darkening(ppem: f64) -> f64 {
    const FACTOR: [f64; 2] = [0.0121, 0.0121 * 1.25];
    const MAX_PX: f64 = 0.3;
    const MAX_PPEM: f64 = 72.0;
    if !ppem.is_finite() || ppem <= 0.0 || ppem > MAX_PPEM {
        return 0.0;
    }
    FACTOR.iter().map(|f| (ppem * f).min(MAX_PX)).sum::<f64>() / 2.0
}

/// A wavy line from `a` to `b` at height `y`; at most 20 000 units long, so a huge extent can't make it endless.
fn wave_path(a: f64, b: f64, y: f64, amp: f64) -> BezPath {
    let step = amp * 2.0;
    let mut p = BezPath::new();
    p.move_to((a, y));
    let mut x = a;
    let mut up = true;
    while x < b && x - a < 20_000.0 {
        let nx = (x + step).min(b);
        // Past about 1e16 a step no longer changes `x`: stop instead of pushing curves forever.
        if nx <= x {
            break;
        }
        p.quad_to(((x + nx) / 2.0, if up { y - amp } else { y + amp }), (nx, y));
        x = nx;
        up = !up;
    }
    p
}

fn draw(ctx: &mut RenderContext, doc: &Document, it: &Draw, view: Affine, visible: &kurbo::Rect, opts: &RenderOptions) {
    match it {
        Draw::Figure { draws, .. } => {
            for d in draws {
                draw(ctx, doc, d, view, visible, opts);
            }
        }
        Draw::Fill { rect, color: c, alpha } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            if !r.overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            ctx.set_paint(color(opts.ink(*c), *alpha));
            ctx.fill_rect(&r);
        }
        Draw::Line { x0, y0, x1, y1, width, color: c, stroke, alpha } => {
            ctx.set_transform(view);
            ctx.set_paint(color(opts.ink(*c), *alpha));
            let w = *width as f64;
            // Lines end where they are said to, as in the exported PDF.
            let mut st = kurbo::Stroke::new(w).with_caps(kurbo::Cap::Butt);
            if let Some(dashes) = stroke.dashes(*width) {
                st = st.with_dashes(0.0, dashes.into_iter().map(f64::from));
            }
            // `off` points beside the line said, to its side.
            let line = |ctx: &mut RenderContext, off: f64| {
                let (from, to) = (kurbo::Point::new(*x0 as f64, *y0 as f64), kurbo::Point::new(*x1 as f64, *y1 as f64));
                let along = to - from;
                let aside = kurbo::Vec2::new(-along.y, along.x) * (off / along.hypot().max(1e-3));
                let mut p = BezPath::new();
                p.move_to(from + aside);
                p.line_to(to + aside);
                ctx.stroke_path(&p);
            };
            if matches!(stroke, Stroke::Wave | Stroke::DoubleWave) {
                let (a, b) = ((*x0).min(*x1) as f64, (*x0).max(*x1) as f64);
                let amp = (w * 1.2).max(0.8);
                ctx.set_stroke(kurbo::Stroke::new(w * 0.8));
                ctx.stroke_path(&wave_path(a, b, *y0 as f64, amp));
                if *stroke == Stroke::DoubleWave {
                    ctx.stroke_path(&wave_path(a, b, *y0 as f64 + f64::from(Stroke::wave_gap(*width)), amp));
                }
                return;
            }
            if *stroke == Stroke::Double {
                ctx.set_stroke(kurbo::Stroke::new(w * 0.6).with_caps(kurbo::Cap::Butt));
                line(ctx, -w * 0.9);
                line(ctx, w * 0.9);
                return;
            }
            ctx.set_stroke(st);
            line(ctx, 0.0);
        }
        Draw::Glyphs { face, size, horizontal_scale, glyphs, color: c, alpha, synth_bold, synth_italic, .. } => {
            let db = FontDb::global();
            let k = *size as f64 / face.upem.max(1.0);
            let stretch = Affine::scale_non_uniform(f64::from(kition_doc_layout::display::glyph_width_scale(*horizontal_scale)), 1.0);
            ctx.set_paint(color(opts.ink(*c), *alpha));
            let skew = if *synth_italic { Affine::new([1.0, 0.0, -0.21, 1.0, 0.0, 0.0]) } else { Affine::IDENTITY };
            // Outline strokes, in font units: synthetic bold, then on-screen stem darkening (a
            // stroke grows the outline by half its width on each side). Darkening is skipped for
            // translucent text, where the stroke overlapping the fill would show as a darker rim.
            let px_per_pt = view.determinant().abs().sqrt();
            let darken_px = if opts.text_darkening && *alpha >= 1.0 { stem_darkening(*size as f64 * px_per_pt) } else { 0.0 };
            let darken = if darken_px > 0.0 && k * px_per_pt > 0.0 { 2.0 * darken_px / (k * px_per_pt) } else { 0.0 };
            let outline_stroke = if *synth_bold { face.upem * kition_doc_layout::display::SYNTHETIC_BOLD } else { 0.0 } + darken;
            if outline_stroke > 0.0 {
                let join = if darken > 0.0 { kurbo::Join::Round } else { kurbo::Join::Miter };
                ctx.set_stroke(kurbo::Stroke::new(outline_stroke).with_join(join));
            }
            for (gid, x, y) in glyphs {
                let (gx, gy) = (*x as f64, *y as f64);
                // Written so a NaN position is skipped too.
                let near = gx >= visible.x0 - 100.0 && gx <= visible.x1 && gy >= visible.y0 && gy <= visible.y1 + 200.0;
                if !near {
                    continue;
                }
                let o = db.outline(face, *gid);
                if o.elements().is_empty() {
                    colour_glyph(ctx, *face, *gid, *size, view * Affine::translate((gx, gy)) * stretch, *alpha);
                    continue;
                }
                ctx.set_transform(view * Affine::translate((gx, gy)) * stretch * skew * Affine::scale(k));
                ctx.fill_path(&o);
                if outline_stroke > 0.0 {
                    ctx.stroke_path(&o);
                }
            }
        }
        Draw::Mark { x, baseline, size, ch, color: mark } => {
            let face = kition_doc_fonts::word::resolve("Source Sans 3", false, false).face;
            let gid = face.glyph_for(*ch);
            let face = if gid == 0 {
                match FontDb::global().fallback_for(*ch, face.id()) {
                    Some(f) => kition_doc_fonts::FaceRef::of(&f),
                    None => return,
                }
            } else {
                face
            };
            let gid = face.glyph_for(*ch);
            let o = FontDb::global().outline(&face, gid);
            let k = *size as f64 / face.upem.max(1.0);
            ctx.set_paint(color(opts.ink(mark.unwrap_or(opts.mark_color)), 0.9));
            ctx.set_transform(view * Affine::translate((*x as f64, *baseline as f64)) * Affine::scale(k));
            ctx.fill_path(&o);
        }
        Draw::MarkText { x, baseline, size, text } => {
            let base_face = kition_doc_fonts::word::resolve("Source Sans 3", false, false).face;
            ctx.set_paint(color(opts.ink(opts.mark_color), 0.9));
            let mut gx = *x as f64;
            for ch in text.chars() {
                let mut face = base_face;
                if face.glyph_for(ch) == 0
                    && let Some(f) = FontDb::global().fallback_for(ch, face.id())
                {
                    face = kition_doc_fonts::FaceRef::of(&f);
                }
                let gid = face.glyph_for(ch);
                let k = *size as f64 / face.upem.max(1.0);
                let o = FontDb::global().outline(&face, gid);
                ctx.set_transform(view * Affine::translate((gx, *baseline as f64)) * Affine::scale(k));
                ctx.fill_path(&o);
                gx += face.advance(gid) * k;
            }
        }
        Draw::Image { rect, media, crop, alpha, adjust, geometry, line, effects } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            let fx = kition_doc_doc::effects::sanitized(effects);
            let line_width = line.map_or(0.0, |l| l.1);
            let reach = fx.shadow.as_ref().map_or(0.0, |s| s.blur) + fx.glow.as_ref().map_or(0.0, |g| g.size) + f64::from(line_width);
            let shadow = fx.shadow.as_ref().map_or(r, |s| kition_doc_layout::display::shadow_look(s, *rect, true).0.transform_rect_bbox(r));
            if !r.union(shadow).inflate(reach, reach).overlaps(*visible) {
                return;
            }
            // Its shadow and glow behind it (from its silhouette), the picture, then its line.
            ctx.set_transform(view);
            if kition_doc_doc::effects::drawn(&fx) {
                shape_effects(ctx, geometry, r, &fx, true, line.is_some(), line_width, opts);
            }
            // A reflection straight down: the picture mirrored below it, fading out over its height.
            if let Some(rf) = fx.reflection.as_ref().filter(|rf| rf.sy < 0.0 && (rf.angle - 90.0).abs() < 1.0) {
                let h = r.height() * rf.sy.abs();
                let top = r.y1 + rf.distance.max(0.0);
                // Mirror about the line halfway between the picture's bottom and the reflection's top.
                let mirror =
                    view * Affine::translate((0.0, r.y1 + top)) * Affine::scale_non_uniform(1.0, -rf.sy) * Affine::scale_non_uniform(1.0, -1.0);
                let (from, to) = (rf.start_pos.clamp(0.0, 1.0), rf.end_pos.clamp(0.0, 1.0).max(rf.start_pos.clamp(0.0, 1.0)));
                let strips = 24;
                for i in 0..strips {
                    let (t0, t1) = (to * f64::from(i) / f64::from(strips), to * f64::from(i + 1) / f64::from(strips));
                    let t = (t0 + t1) / 2.0;
                    let k = if to > from { ((t - from) / (to - from)).clamp(0.0, 1.0) } else { 1.0 };
                    let a = (rf.start_alpha + (rf.end_alpha - rf.start_alpha) * k).clamp(0.0, 1.0) as f32 * *alpha;
                    if a < 0.004 {
                        continue;
                    }
                    ctx.set_transform(view);
                    ctx.push_clip_layer(&kurbo::Rect::new(r.x0, top + h * t0, r.x1, top + h * t1).to_path(0.1));
                    picture(ctx, doc, r, media, crop, a, adjust, geometry, mirror, opts);
                    ctx.pop_layer();
                }
            }
            match fx.soft_edge {
                // Soft edges: the picture fades out toward its outline, drawn in bands that each
                // keep less of its edge.
                Some(rad) if rad > 0.0 => {
                    for (g, a) in kition_doc_doc::effects::soft_edge_bands((rect.w, rect.h), rad as f32) {
                        let rr = r.inflate(f64::from(g), f64::from(g));
                        if rr.width() > 0.0 && rr.height() > 0.0 {
                            ctx.set_transform(view);
                            ctx.push_clip_layer(&shape_path(geometry, rr));
                            picture(ctx, doc, r, media, crop, *alpha * a, adjust, geometry, view, opts);
                            ctx.pop_layer();
                        }
                    }
                }
                _ => picture(ctx, doc, r, media, crop, *alpha, adjust, geometry, view, opts),
            }
            if let Some((c, w)) = line {
                ctx.set_transform(view);
                ctx.set_paint(color(opts.ink(*c), *alpha));
                ctx.set_stroke(kurbo::Stroke::new(w.max(0.25) as f64));
                ctx.stroke_path(&shape_path(geometry, r));
            }
        }
        Draw::Path { segs, fill, fill_alpha, gradient, stroke, stroke_width, pen } => {
            let path = kition_doc_layout::display::seg_path(segs);
            if path.elements().is_empty() {
                return;
            }
            ctx.set_transform(view);
            match (gradient.as_deref().filter(|g| g.gradient.stops.len() >= 2), fill) {
                (Some(g), _) => {
                    ctx.set_paint(path_gradient_paint(g, opts));
                    ctx.fill_path(&path);
                }
                (None, Some(f)) => {
                    ctx.set_paint(color(opts.ink(*f), *fill_alpha));
                    ctx.fill_path(&path);
                }
                _ => {}
            }
            if let Some(s) = stroke {
                // Width 0 (or none) is a hairline.
                let w = if stroke_width.is_finite() && *stroke_width > 0.0 { stroke_width.clamp(0.1, 200.0) } else { 0.75 };
                set_pen(ctx, pen, *s, f64::from(w), opts);
                ctx.stroke_path(&path);
            }
        }
        Draw::Ink { pts, color: c, width, alpha } => {
            let Some(path) = ink_path(pts) else { return };
            if !path.bounding_box().inflate(*width as f64, *width as f64).overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            ctx.set_paint(color(opts.ink(*c), *alpha));
            let w = if width.is_finite() { width.clamp(0.25, 200.0) } else { 1.0 };
            ctx.set_stroke(kurbo::Stroke::new(w as f64).with_caps(kurbo::Cap::Round).with_join(kurbo::Join::Round));
            ctx.stroke_path(&path);
        }
        Draw::Shape { rect, geometry, fill, fill_alpha, stroke, stroke_width, effects, gradient, pen, ends } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            let parts = outline::shape_parts(geometry, r.x0, r.y0, r.width(), r.height());
            ctx.set_transform(view);
            let fx = kition_doc_doc::effects::sanitized(effects);
            let can_fill = fill.is_some() && parts.iter().any(|p| p.fill != FillMode::None);
            if kition_doc_doc::effects::drawn(&fx) && (can_fill || stroke.is_some()) {
                shape_effects(ctx, geometry, r, &fx, can_fill, stroke.is_some(), *stroke_width, opts);
            }
            // Soft edges: the fill fades out toward the outline (which fades with it).
            if let (Some(rad), Some(f), true) = (fx.soft_edge, fill, can_fill) {
                for (g, a) in kition_doc_doc::effects::soft_edge_bands((rect.w, rect.h), rad as f32) {
                    let rr = r.inflate(g as f64, g as f64);
                    if rr.width() > 0.0 && rr.height() > 0.0 {
                        ctx.set_paint(color(opts.ink(*f), a * *fill_alpha));
                        ctx.fill_path(&shape_path(geometry, rr));
                    }
                }
                return;
            }
            for part in parts.iter().filter(|p| p.fill != FillMode::None) {
                match (gradient.as_deref().filter(|g| g.stops.len() >= 2), fill) {
                    (Some(g), _) => ctx.set_paint(gradient_paint(&shaded_gradient(g, part.fill), r, opts)),
                    (None, Some(f)) => ctx.set_paint(color(opts.ink(shaded(*f, part.fill)), *fill_alpha)),
                    (None, None) => break,
                }
                // A shape with holes (a donut, a frame) leaves them open.
                ctx.set_fill_rule(if part.even_odd { peniko::Fill::EvenOdd } else { peniko::Fill::NonZero });
                ctx.fill_path(&part.path);
            }
            ctx.set_fill_rule(peniko::Fill::NonZero);
            if let Some(s) = stroke {
                let w = stroke_width.max(0.25) as f64;
                set_pen(ctx, pen, *s, w, opts);
                for part in parts.iter().filter(|p| p.stroke) {
                    let (line, heads) = outline::with_ends(&part.path, w, ends[0], ends[1]);
                    ctx.stroke_path(&line);
                    for head in &heads {
                        ctx.fill_path(head);
                    }
                }
            }
        }
        Draw::Turned { x, y, turn, items } => {
            let m = Affine::new(Draw::turn_matrix(*turn, *x, *y).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                draw(ctx, doc, it, view * m, &local, opts);
            }
        }
        Draw::Rotated { cx, cy, spin, items } => {
            let m = Affine::new(spin.matrix(*cx, *cy).map(f64::from));
            let local = m.inverse().transform_rect_bbox(*visible);
            for it in items {
                draw(ctx, doc, it, view * m, &local, opts);
            }
        }
        Draw::Seen { pieces, items } => {
            for piece in pieces {
                let m = Affine::new(piece.place.map(f64::from));
                let clip = piece.clip.map(|r| kurbo::Rect::new(r.x as f64, r.y as f64, r.right() as f64, r.bottom() as f64));
                let mut local = m.inverse().transform_rect_bbox(*visible);
                if let Some(clip) = clip {
                    local = local.intersect(clip);
                    ctx.set_transform(view * m);
                    ctx.push_clip_layer(&clip.to_path(0.1));
                }
                for it in items {
                    draw(ctx, doc, it, view * m, &local, opts);
                }
                if clip.is_some() {
                    ctx.pop_layer();
                }
            }
        }
        Draw::Clipped { rect, items } => {
            let r = kurbo::Rect::new(rect.x as f64, rect.y as f64, rect.right() as f64, rect.bottom() as f64);
            if !r.overlaps(*visible) {
                return;
            }
            ctx.set_transform(view);
            ctx.push_clip_layer(&r.to_path(0.1));
            let inside = r.intersect(*visible);
            for it in items {
                draw(ctx, doc, it, view, &inside, opts);
            }
            ctx.pop_layer();
        }
    }
}

/// A picture in `r`, cropped by `crop`, faded to `alpha`, its colours adjusted, cut to `geom`.
#[allow(clippy::too_many_arguments)]
fn picture(
    ctx: &mut RenderContext,
    doc: &Document,
    r: kurbo::Rect,
    media: &str,
    crop: &kition_doc_doc::drawing::Crop,
    alpha: f32,
    adjust: &PictureAdjust,
    geometry: &Geom,
    view: Affine,
    opts: &RenderOptions,
) {
    if let Some(v) = vector_for(doc, media) {
        draw_vector(ctx, &v, &r, &crop.map(|v| v as f32), alpha, view);
        return;
    }
    let Some(pm) = adjusted_pixmap_for(doc, media, adjust) else {
        // A picture whose data is missing from the file draws nothing; one that is there but
        // does not decode shows a grey box.
        if !doc.media.contains_key(media) {
            return;
        }
        ctx.set_transform(view);
        ctx.set_paint(color(opts.ink(Rgb(0xD0, 0xD0, 0xD0)), 1.0));
        ctx.fill_rect(&r);
        return;
    };
    let (pw, ph) = (pm.width().max(1) as f64, pm.height().max(1) as f64);
    let [cl, ct, cr, cb] = crop.map(|v| if v.is_finite() { v.clamp(0.0, 0.95) } else { 0.0 });
    let vis_w = (1.0 - cl - cr).max(0.05);
    let vis_h = (1.0 - ct - cb).max(0.05);
    let sx = r.width() / (pw * vis_w);
    let sy = r.height() / (ph * vis_h);
    ctx.set_transform(view);
    // vello_cpu panics on image paints with sampler alpha != 1, so fade through a layer.
    let alpha = if alpha.is_finite() { alpha.clamp(0.0, 1.0) } else { 1.0 };
    let faded = alpha < 1.0;
    if faded {
        ctx.push_opacity_layer(alpha);
    }
    ctx.set_paint(vello_cpu::Image {
        image: vello_cpu::ImageSource::Pixmap(pm),
        sampler: peniko::ImageSampler::default().with_quality(peniko::ImageQuality::Medium),
    });
    ctx.set_paint_transform(Affine::translate((r.x0 - cl * pw * sx, r.y0 - ct * ph * sy)) * Affine::scale_non_uniform(sx, sy));
    // Cut to its outline, if it has one.
    if kition_doc_doc::drawing::is_rect(geometry) {
        ctx.fill_rect(&r);
    } else {
        ctx.fill_path(&shape_path(geometry, r));
    }
    ctx.reset_paint_transform();
    if faded {
        ctx.pop_layer();
    }
}

/// A shape's shadow and glow, behind it: bands of its silhouette in `r` (filled, or its outline
/// `stroke_width` wide), see [`kition_doc_doc::effects::bands`].
#[allow(clippy::too_many_arguments)]
fn shape_effects(
    ctx: &mut RenderContext,
    geometry: &Geom,
    r: kurbo::Rect,
    fx: &Effects,
    filled: bool,
    stroked: bool,
    stroke_width: f32,
    opts: &RenderOptions,
) {
    let sw = if stroke_width.is_finite() { stroke_width.clamp(0.25, 200.0) as f64 } else { 0.75 };
    // The silhouette grown by `g` points and moved by `d`, in the current paint.
    let silhouette = |ctx: &mut RenderContext, g: f32, (gx, gy): (f64, f64)| {
        let g = g as f64;
        if filled {
            let rim = if stroked { sw / 2.0 } else { 0.0 };
            let rr = r.inflate(rim + g * gx, rim + g * gy);
            if rr.width() > 0.0 && rr.height() > 0.0 {
                ctx.fill_path(&shape_path(geometry, rr));
            }
        } else if sw + 2.0 * g > 0.05 {
            ctx.set_stroke(kurbo::Stroke::new(sw + 2.0 * g));
            ctx.stroke_path(&shape_path(geometry, r));
        }
    };
    if let Some(sh) = &fx.shadow {
        let rect = kition_doc_geom::Rect { x: r.x0 as f32, y: r.y0 as f32, w: r.width() as f32, h: r.height() as f32 };
        let (place, bands, grow) = kition_doc_layout::display::shadow_look(sh, rect, filled);
        let view = *ctx.transform();
        ctx.set_transform(view * place);
        for (g, a) in bands {
            ctx.set_paint(color(opts.ink(rgb_of(&sh.color)), a));
            silhouette(ctx, g, grow);
        }
        ctx.set_transform(view);
    }
    if let Some(gl) = &fx.glow {
        for (g, a) in kition_doc_doc::effects::bands(0.0, gl.size as f32, kition_doc_doc::effects::opacity(&gl.color)) {
            ctx.set_paint(color(opts.ink(rgb_of(&gl.color)), a));
            silhouette(ctx, g, (1.0, 1.0));
        }
    }
}

/// The line through an ink stroke's points (finite ones only); a single point is a dot.
fn ink_path(pts: &[(f32, f32)]) -> Option<BezPath> {
    let mut p = BezPath::new();
    let mut last = None;
    for &(x, y) in pts.iter().filter(|(x, y)| x.is_finite() && y.is_finite() && x.abs() < 1e6 && y.abs() < 1e6) {
        let pt = (x as f64, y as f64);
        if last.is_none() {
            p.move_to(pt);
        } else {
            p.line_to(pt);
        }
        last = Some(pt);
    }
    // Only sanitized points reach the path: a tap is drawn at the one usable point.
    let only = last?;
    if p.elements().len() == 1 {
        // A tap: a zero-length line, which round caps draw as a dot.
        p.line_to(only);
    }
    Some(p)
}

/// Outline of a shape in a rectangle ([`kition_doc_doc::outline`]), or the rectangle where it has none.
pub fn shape_path(geometry: &Geom, r: kurbo::Rect) -> BezPath {
    if let Some(p) = kition_doc_doc::outline::shape_outline(geometry, r.x0, r.y0, r.width(), r.height()) {
        return p;
    }
    r.to_path(0.1)
}

/// Render the page area (`x`, `y`, `w`×`h` points) at `scale` px/pt — for previews and thumbnails.
pub fn render_area(doc: &Document, page: &Page, x: f32, y: f32, w: f32, h: f32, scale: f32, opts: &RenderOptions) -> Rendered {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let pw = ((w * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let ph = ((h * scale).ceil() as u32).clamp(1, MAX_SIDE);
    let view = Affine::scale(scale as f64) * Affine::translate((-x as f64, -y as f64));
    render_region(doc, page, pw, ph, view, opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_doc_layout::{LayoutCache, LayoutOptions, layout};

    #[test]
    fn renders_text_dark_pixels() {
        let d = Document::from_text("Hello Kition Doc");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
        assert_eq!((img.width, img.height), (612, 792));
        // Somewhere in the first text line there are dark pixels; the margins are white.
        let dark = (72..300).flat_map(|x| (72..100).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] < 128).count();
        assert!(dark > 30, "dark {dark}");
        assert_eq!(img.pixel(5, 5), [255, 255, 255, 255]);
        assert!(!img.to_png().is_empty());
    }

    /// Bold text in a font without a bold face has its stems wider by a twentieth of its size.
    #[test]
    fn bold_without_a_bold_face_widens_the_stems() {
        use kition_doc_doc::props::CharProps;
        let ink = |bold: bool| {
            let mut d = Document::new();
            let props = CharProps { font: Some("JetBrains Mono".into()), size: Some(40.0), bold: Some(bold), ..Default::default() };
            d.body = vec![std::sync::Arc::new(kition_doc_doc::Block::Para(kition_doc_doc::Paragraph::with_text("HHHH", props)))];
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 4.0, &RenderOptions { text_darkening: false, ..Default::default() });
            let row = |y: u32| (0..img.width).map(|x| 1.0 - f64::from(img.pixel(x, y)[0]) / 255.0).sum::<f64>();
            let rows: Vec<u32> = (0..img.height).filter(|y| row(*y) > 1.0).collect();
            // A quarter of the way down the letters: their eight stems and nothing else.
            row(rows[0] + (rows[rows.len() - 1] - rows[0]) / 4)
        };
        let wider = (ink(true) - ink(false)) / 8.0;
        assert!((wider - 0.05 * 40.0 * 4.0).abs() < 0.5, "{wider}");
    }

    /// A watermark fills its box in the middle of the text area, turned or level, and what is
    /// under it shows through as the watermark says.
    #[test]
    fn a_watermark_fills_its_box_in_the_text_area() {
        for (diagonal, semitransparent, shade) in [(true, true, 224u8), (false, true, 224), (false, false, 192)] {
            let mut d = Document::new();
            // Letters with ink in every corner of their box.
            let watermark = kition_doc_doc::Watermark { text: "HHHHH".into(), diagonal, semitransparent, ..Default::default() };
            let (w, h) = watermark.frame(468.0, 648.0);
            d.settings.watermark = Some(watermark);
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            let inked = |x: u32, y: u32| img.pixel(x, y)[0] < 245;
            let columns: Vec<u32> = (0..img.width).filter(|x| (0..img.height).any(|y| inked(*x, y))).collect();
            let rows: Vec<u32> = (0..img.height).filter(|y| (0..img.width).any(|x| inked(x, *y))).collect();
            let (half_w, half_h) = if diagonal { ((w + h) / 8f32.sqrt(), (w + h) / 8f32.sqrt()) } else { (w / 2.0, h / 2.0) };
            let found = [columns[0], columns[columns.len() - 1], rows[0], rows[rows.len() - 1]].map(|v| v as f32);
            let wanted = [306.0 - half_w, 306.0 + half_w, 396.0 - half_h, 396.0 + half_h];
            assert!(found.iter().zip(wanted).all(|(f, w)| (f - w).abs() < 3.0), "diagonal {diagonal}: {found:?}, not {wanted:?}");
            let darkest = (0..img.width).flat_map(|x| (0..img.height).map(move |y| (x, y))).map(|(x, y)| img.pixel(x, y)[0]).min().unwrap();
            assert!(darkest.abs_diff(shade) <= 1, "diagonal {diagonal}: {darkest}, not {shade}");
        }
    }

    /// A line's box gives its direction: from the top left corner, and up from the bottom left
    /// one where the shape is flipped. A line of no height is level.
    #[test]
    fn a_line_runs_from_the_top_left_corner_of_its_box() {
        use kition_doc_doc::drawing::{DrawingKind, Geom, solid_line};
        use kition_doc_doc::para::{Float, InlineObject, Wrap};
        // Whether the box at (100, 100), 60 pt wide, is inked near its four corners.
        let corners = |preset: &str, h: f32, flip_v: bool| {
            let mut d = Document::from_text("");
            let mut line = InlineObject::new_shape(DrawingKind::Shape, Geom::preset(preset), 60.0, h);
            if let InlineObject::Shape { fill, stroke, float, .. } = &mut line {
                *fill = kition_doc_doc::drawing::Fill::None;
                *stroke = solid_line(Rgb::BLACK.into(), 2.0);
                *float = Float { wrap: Wrap::InFrontOfText, flip_v, ..Default::default() };
            }
            if let Some(kition_doc_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
                p.insert_object(0, line, &Default::default()).unwrap();
            }
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            let inked = |x: f32, y: f32| {
                let near = |c: f32, r: std::ops::Range<u32>| r.map(move |i| (c as u32 + i).saturating_sub(4));
                near(x, 0..8).any(|x| near(y, 0..8).any(|y| img.pixel(x, y)[0] < 128))
            };
            let (x, y) = (72.0, 72.0);
            [inked(x + 4.0, y + 4.0), inked(x + 56.0, y + h - 4.0), inked(x + 4.0, y + h - 4.0), inked(x + 56.0, y + 4.0)]
        };
        for preset in ["line", "straightConnector1"] {
            assert_eq!(corners(preset, 60.0, false), [true, true, false, false], "{preset} runs down");
            assert_eq!(corners(preset, 60.0, true), [false, false, true, true], "{preset} flipped runs up");
        }
    }

    /// An open line 20 pt wide, from (30, 30) to (90, 30) of its box: where it ends, and its colours
    /// along it, drawn as its outline says.
    #[test]
    fn a_line_ends_and_is_painted_as_its_outline_says() {
        use kition_doc_doc::drawing::{CustomPath, Dash, DashPreset, DrawingKind, Fill, Geom, Gradient, GradientStop, Line, LineCap, solid_line};
        use kition_doc_doc::para::{Float, InlineObject, Wrap};
        let row = |stroke: Line| {
            let mut d = Document::from_text("");
            let path = CustomPath { width: 120.0, height: 60.0, d: "M 30 30 L 90 30".into(), filled: false, stroked: true, ..Default::default() };
            let mut line = InlineObject::new_shape(DrawingKind::Shape, Geom::Custom { paths: vec![path], source: None }, 120.0, 60.0);
            if let InlineObject::Shape { fill, stroke: s, float, .. } = &mut line {
                *fill = Fill::None;
                *s = stroke;
                *float = Float { wrap: Wrap::InFrontOfText, ..Default::default() };
            }
            d.para_mut(kition_doc_doc::StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap().insert_object(0, line, &Default::default()).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            (0..120).map(|x| img.pixel(72 + x, 72 + 30)).collect::<Vec<_>>()
        };
        let black = || solid_line(Rgb::BLACK.into(), 20.0);
        let inked = |row: &[[u8; 4]]| {
            let at: Vec<usize> = (0..row.len()).filter(|x| row[*x][1] < 128).collect();
            (at[0], at[at.len() - 1] + 1, at.len())
        };
        // Flat where it does not say; square and round ends reach half its width further.
        assert_eq!(inked(&row(black())), (30, 90, 60));
        for cap in [LineCap::Square, LineCap::Round] {
            assert_eq!(inked(&row(Line { cap: Some(cap), ..black() })), (20, 100, 80), "{cap:?}");
        }
        // Dots as long as it is wide, and gaps as long as them.
        assert_eq!(inked(&row(Line { dash: Some(Dash::Preset(DashPreset::ShortDot)), ..black() })), (30, 90, 40));
        let stop = |pos: f64, rgb: Rgb| GradientStop { pos, color: rgb.into() };
        let gradient = Gradient::linear(vec![stop(0.0, Rgb(255, 0, 0)), stop(1.0, Rgb(0, 0, 255))], 0.0);
        let painted = row(Line { fill: Some(Fill::Gradient(gradient)), ..black() });
        // Across the shape's box, not along the line.
        assert!(painted[31][0].abs_diff(189) <= 4 && painted[89][2].abs_diff(190) <= 4, "{:?} {:?}", painted[31], painted[89]);
        let faint = row(solid_line(kition_doc_doc::Color::from(Rgb::BLACK).with_alpha(0.4), 20.0));
        assert!(faint[60][0].abs_diff(153) <= 1, "{:?}", faint[60]);
    }

    /// An emoji is the same picture in text with an outline, with a gradient and with no fill.
    #[test]
    fn an_emoji_keeps_its_colours_whatever_the_text_is_painted_with() {
        if !FontDb::global().has_family(kition_doc_fonts::EMOJI_FAMILY) {
            eprintln!("skipped: no kition-resources checkout next to the repository");
            return;
        }
        let drawn = |effects: Option<&str>| {
            let mut d = Document::from_text("");
            let props = kition_doc_doc::CharProps { text_effects: effects.map(str::to_owned), size: Some(40.0), ..Default::default() };
            d.body = vec![kition_doc_doc::para_block(kition_doc_doc::Paragraph::with_text("\u{1f680}", props))];
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            render_page(&d, &l.pages[0], 1.0, &RenderOptions::default()).pixels
        };
        let plain = drawn(None);
        assert!(plain.as_chunks::<4>().0.iter().filter(|px| px[0].abs_diff(px[2]) > 80).count() > 20, "a rocket in its colours");
        let stop = |pos: u32, rgb: &str| format!(r#"<w14:gs w14:pos="{pos}"><w14:srgbClr w14:val="{rgb}"/></w14:gs>"#);
        let (from, to) = (stop(0, "00FF00"), stop(100_000, "0000FF"));
        let gradient = format!(r#"<w14:gradFill><w14:gsLst>{from}{to}</w14:gsLst><w14:lin w14:ang="5400000"/></w14:gradFill>"#);
        for fill in [gradient.as_str(), "<w14:noFill/>"] {
            assert!(drawn(Some(&format!("<w14:textFill>{fill}</w14:textFill>"))) == plain, "{fill}");
        }
    }

    /// A thick rule ends where it is said to end: nothing is painted past its ends.
    #[test]
    fn a_thick_rule_has_flat_ends() {
        use kition_doc_doc::props::{Border, BorderStyle, Borders};
        for style in [BorderStyle::Single, BorderStyle::Dashed, BorderStyle::Double] {
            let mut d = Document::from_text("");
            let border = Border { style, width: 12.0, color: None, space: 1.0, color_kept: None };
            d.para_mut(kition_doc_doc::StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap().props.borders =
                Some(Borders { bottom: Some(border), ..Default::default() });
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let lines = kition_doc_layout::display::page_display(&d, &l.pages[0], &Default::default());
            let ends: Vec<(f32, f32)> =
                lines.iter().filter_map(|it| if let Draw::Line { x0, x1, .. } = it { Some((*x0, *x1)) } else { None }).collect();
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            let inked: Vec<u32> = (0..img.width).filter(|x| (0..img.height).any(|y| img.pixel(*x, y)[0] < 128)).collect();
            let (first, last) = (inked[0] as f32, inked[inked.len() - 1] as f32);
            assert_eq!(ends.len(), 1);
            assert!((first - ends[0].0).abs() <= 1.0, "{style:?}: {first} and {ends:?}");
            assert!(last <= ends[0].1 + 0.5, "{style:?}: {last} and {ends:?}");
        }
    }

    /// Table Layout › Text Direction: a turned cell's text is painted running down the
    /// cell, not across it.
    #[test]
    fn turned_cell_text_is_painted_turned() {
        let _fonts = kition_doc_fonts::repository_fonts_only();
        use kition_doc_doc::props::TextDirection;
        let ink = |dir: TextDirection| {
            let mut d = Document::from_text("before\nafter");
            let mut t = kition_doc_doc::Table::new(1, 2, 400.0);
            t.rows[0].cells[0].blocks = vec![kition_doc_doc::para_block(kition_doc_doc::Paragraph::with_text("WWWWWWWWWWWW", Default::default()))];
            t.rows[0].cells[0].props.text_direction = dir;
            d.insert_block(kition_doc_doc::StoryRef::Body, &kition_doc_doc::Path::top(1), kition_doc_doc::Block::Table(t)).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            // Dark pixels inside the first cell (x 72..272, clear of its borders), well below
            // the first text line.
            (80..264).flat_map(|x| (140..190).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] < 128).count()
        };
        assert_eq!(ink(TextDirection::Horizontal), 0, "horizontal text stays in its line");
        assert!(ink(TextDirection::Down) > 30, "down");
        assert!(ink(TextDirection::Up) > 30, "up");
    }

    /// A shape with a path of its own casts the shadow of that path, and is drawn as without one.
    #[test]
    fn a_shape_with_its_own_path_casts_its_shadow() {
        use kition_doc_doc::drawing::{CustomPath, DrawingKind, Effects, Fill, Geom, Line, Shadow};
        use kition_doc_doc::para::{Float, InlineObject, Wrap};
        let draw = |fx: Effects| {
            let mut d = Document::from_text("");
            // The half of a 100 pt square below its diagonal, without a line.
            let path =
                CustomPath { width: 100.0, height: 100.0, d: "M 0 0 L 100 100 L 0 100 Z".into(), filled: true, stroked: true, ..Default::default() };
            let mut shape = InlineObject::new_shape(DrawingKind::Shape, Geom::Custom { paths: vec![path], source: None }, 100.0, 100.0);
            if let InlineObject::Shape { fill, stroke, effects, float, .. } = &mut shape {
                *fill = Fill::Solid(Rgb(0, 0, 255).into());
                *stroke = Line { fill: Some(Fill::None), ..Default::default() };
                *effects = fx;
                *float = Float { wrap: Wrap::InFrontOfText, ..Default::default() };
            }
            d.para_mut(kition_doc_doc::StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap().insert_object(0, shape, &Default::default()).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            // In the shape, beside its diagonal, and right of its foot.
            [(20, 80), (80, 40), (110, 95)].map(|(x, y)| img.pixel(72 + x, 72 + y))
        };
        let shadow = Shadow { distance: 20.0, angle: 0.0, blur: 0.0, ..Shadow::new(Rgb::BLACK.into()) };
        let blue = |px: [u8; 4]| px[2] > 200 && px[0] < 60;
        let [inside, beside, right] = draw(Effects::default());
        assert!(blue(inside) && beside[0] > 250 && right[0] > 250, "{inside:?} {beside:?} {right:?}");
        let [inside, beside, right] = draw(Effects { shadow: Some(shadow), ..Default::default() });
        assert!(blue(inside) && beside[0] > 250 && right[0] < 60 && right[2] < 60, "{inside:?} {beside:?} {right:?}");
    }

    /// Shape Effects: an outer shadow paints dark pixels beside the shape on the side it is
    /// cast to, and none on the other; a glow surrounds it.
    #[test]
    fn shape_shadow_is_cast_offset_from_the_shape() {
        use kition_doc_doc::drawing::{DrawingKind, Effects, Fill, Glow, Shadow};
        use kition_doc_doc::para::InlineObject;
        let draw = |fx: Effects| {
            let mut d = Document::from_text("");
            let mut shape = InlineObject::new_shape(DrawingKind::Shape, Geom::preset("rect"), 100.0, 60.0);
            if let InlineObject::Shape { fill, effects, .. } = &mut shape {
                *fill = Fill::Solid(Rgb(0, 0, 255).into());
                *effects = fx;
            }
            let at = kition_doc_doc::Pos { story: kition_doc_doc::StoryRef::Body, path: kition_doc_doc::Path::top(0), off: 0 };
            d.insert_object(&at, shape, &Default::default()).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            render_page(&d, &l.pages[0], 1.0, &RenderOptions::default())
        };
        let plain = draw(Effects::default());
        let blue = |img: &Rendered| {
            let px: Vec<(u32, u32)> = (0..612)
                .flat_map(|x| (0..400).map(move |y| (x, y)))
                .filter(|(x, y)| matches!(img.pixel(*x, *y), [r, _, b, _] if r < 40 && b > 200))
                .collect();
            let (x0, x1) = (px.iter().map(|p| p.0).min().unwrap(), px.iter().map(|p| p.0).max().unwrap());
            let (y0, y1) = (px.iter().map(|p| p.1).min().unwrap(), px.iter().map(|p| p.1).max().unwrap());
            (x0, y0, x1, y1)
        };
        let (x0, y0, x1, y1) = blue(&plain);
        assert!(x1 - x0 > 90 && y1 - y0 > 50, "{:?}", (x0, y0, x1, y1));
        // Grey (not white, not blue) pixels in a strip just outside an edge.
        let grey = |img: &Rendered, xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
            xs.flat_map(|x| ys.clone().map(move |y| (x, y)))
                .filter(|(x, y)| matches!(img.pixel(*x, *y), [r, g, b, _] if r < 200 && r == g && g == b))
                .count()
        };
        let right = |img: &Rendered| grey(img, x1 + 2..x1 + 6, y0 + 10..y1);
        let left = |img: &Rendered| grey(img, x0.saturating_sub(6)..x0.saturating_sub(2), y0 + 10..y1);
        assert_eq!((right(&plain), left(&plain)), (0, 0));
        let shadow = Shadow {
            blur: 2.0,
            distance: 8.0,
            angle: 0.0,
            rotate_with_shape: false,
            ..Shadow::new(kition_doc_doc::Color::from(Rgb::BLACK).with_alpha(0.7))
        };
        let img = draw(Effects { shadow: Some(shadow), ..Default::default() });
        assert_eq!(blue(&img), (x0, y0, x1, y1), "the shape itself is unchanged");
        assert!(right(&img) > 100, "shadow to the right: {}", right(&img));
        assert_eq!(left(&img), 0, "nothing on the left");
        let img = draw(Effects { glow: Some(Glow { color: Rgb(255, 0, 0).into(), size: 6.0 }), ..Default::default() });
        let reddish = |x: u32, y: u32| matches!(img.pixel(x, y), [r, g, _, _] if r > 200 && g < 200);
        assert!(reddish(x1 + 2, (y0 + y1) / 2) && reddish(x0 - 2, (y0 + y1) / 2), "glow on both sides");
    }

    #[test]
    fn a_donut_keeps_its_hole_and_a_see_through_fill_shows_the_paper() {
        use kition_doc_doc::drawing::{DrawingKind, Fill};
        use kition_doc_doc::para::InlineObject;
        let mut d = Document::from_text("");
        let mut shape = InlineObject::new_shape(DrawingKind::Shape, Geom::preset("donut"), 100.0, 100.0);
        if let InlineObject::Shape { fill, stroke, .. } = &mut shape {
            // Black at half opacity, no outline.
            let mut c = kition_doc_doc::Color::from(Rgb(0, 0, 0));
            c.alpha = Some(0.5);
            *fill = Fill::Solid(c);
            *stroke = kition_doc_doc::drawing::no_line(1.0);
        }
        let at = kition_doc_doc::Pos { story: kition_doc_doc::StoryRef::Body, path: kition_doc_doc::Path::top(0), off: 0 };
        d.insert_object(&at, shape, &Default::default()).unwrap();
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let rect = page_display(&d, &l.pages[0], &DisplayOptions::default())
            .iter()
            .find_map(|i| if let Draw::Shape { rect, .. } = i { Some(*rect) } else { None })
            .unwrap();
        let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
        let (cx, cy) = ((rect.x + rect.w / 2.0) as u32, (rect.y + rect.h / 2.0) as u32);
        assert_eq!(img.pixel(cx, cy), [255, 255, 255, 255], "the hole shows the paper");
        let ring = img.pixel(rect.x as u32 + 6, cy);
        assert!((110..150).contains(&ring[0]), "the ring is half see-through: {ring:?}");
    }

    #[test]
    fn a_gradient_fill_runs_from_its_first_colour_to_its_last() {
        use kition_doc_doc::drawing::{DrawingKind, Fill, GradientPath, GradientStop};
        use kition_doc_doc::para::InlineObject;
        let draw = |gradient: Gradient| {
            let mut d = Document::from_text("");
            let mut shape = InlineObject::new_shape(DrawingKind::Shape, Geom::preset("rect"), 200.0, 100.0);
            if let InlineObject::Shape { fill, .. } = &mut shape {
                *fill = Fill::Gradient(gradient);
            }
            let at = kition_doc_doc::Pos { story: kition_doc_doc::StoryRef::Body, path: kition_doc_doc::Path::top(0), off: 0 };
            d.insert_object(&at, shape, &Default::default()).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            render_page(&d, &l.pages[0], 1.0, &RenderOptions::default())
        };
        let stops = vec![GradientStop { pos: 0.0, color: Rgb(0, 0, 255).into() }, GradientStop { pos: 1.0, color: Rgb(255, 0, 0).into() }];
        // Down (90°): blue at the top, red at the bottom, a mix between.
        let img = draw(Gradient::linear(stops.clone(), 90.0));
        let shape: Vec<(u32, u32)> =
            (0..612).flat_map(|x| (0..400).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y) != [255, 255, 255, 255]).collect();
        let (x0, y0) = (shape.iter().map(|p| p.0).min().unwrap(), shape.iter().map(|p| p.1).min().unwrap());
        let (x1, y1) = (shape.iter().map(|p| p.0).max().unwrap(), shape.iter().map(|p| p.1).max().unwrap());
        let cx = (x0 + x1) / 2;
        let [tr, _, tb, _] = img.pixel(cx, y0 + 2);
        let [br, _, bb, _] = img.pixel(cx, y1 - 2);
        let [mr, _, mb, _] = img.pixel(cx, (y0 + y1) / 2);
        assert!(tb > 200 && tr < 50, "top {:?}", img.pixel(cx, y0 + 2));
        assert!(br > 200 && bb < 50, "bottom {:?}", img.pixel(cx, y1 - 2));
        assert!((80..180).contains(&mr) && (80..180).contains(&mb), "middle {:?}", img.pixel(cx, (y0 + y1) / 2));
        // From the centre: blue in the middle, toward red at the corners.
        let img = draw(Gradient::along(stops, GradientPath::Circle));
        let [cr, _, cb, _] = img.pixel(cx, (y0 + y1) / 2);
        let [kr, _, _, _] = img.pixel(x0 + 1, y0 + 1);
        assert!(cb > 200 && cr < 50 && kr > cr + 100, "centre {:?}, corner {:?}", img.pixel(cx, (y0 + y1) / 2), img.pixel(x0 + 1, y0 + 1));
    }

    #[test]
    fn stem_darkening_follows_the_macos_curve() {
        assert_eq!(stem_darkening(0.0), 0.0);
        assert_eq!(stem_darkening(f64::NAN), 0.0);
        assert_eq!(stem_darkening(-5.0), 0.0);
        // Small text grows in proportion to its pixel size...
        assert!((stem_darkening(10.0) - 10.0 * 0.0121 * 2.25 / 2.0).abs() < 1e-9);
        // ...body text on a Retina screen hits the 0.3 px cap...
        assert_eq!(stem_darkening(30.0), 0.3);
        assert_eq!(stem_darkening(72.0), 0.3);
        // ...and display sizes aren't darkened at all.
        assert_eq!(stem_darkening(72.5), 0.0);
    }

    /// Ink in a raster: the sum of how far each pixel is from white.
    fn ink(img: &Rendered) -> u64 {
        img.pixels.as_chunks::<4>().0.iter().map(|p| 255 - p[0] as u64).sum()
    }

    #[test]
    fn text_darkening_adds_ink_on_screen_only() {
        let d = Document::from_text("Marketing analytics lead with twelve years of measurement work.");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let plain = render_page(&d, &l.pages[0], 2.0, &RenderOptions::default());
        let dark = render_page(&d, &l.pages[0], 2.0, &RenderOptions { text_darkening: true, ..Default::default() });
        let (a, b) = (ink(&plain), ink(&dark));
        // About 0.3 px more on every edge of an 11 pt line at 2x: clearly more ink, not bold.
        assert!(b as f64 > a as f64 * 1.08 && (b as f64) < a as f64 * 1.6, "plain {a}, darkened {b}");
        // Off by default: exports and thumbnails are untouched.
        assert!(!RenderOptions::default().text_darkening);
    }

    #[test]
    fn hostile_scale_is_clamped() {
        let d = Document::new();
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let img = render_page(&d, &l.pages[0], f32::NAN, &RenderOptions::default());
        assert_eq!(img.width, 612);
        let big = render_page(&d, &l.pages[0], 1e9, &RenderOptions::default());
        assert!(big.width <= MAX_SIDE);
        assert!(decode_pixmap(b"not an image").is_none());
    }

    #[test]
    fn dimmed_header_image_renders() {
        let mut d = Document::from_text("body");
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let media = d.add_media(png, "png");
        let mut hp = kition_doc_doc::Paragraph::new();
        let obj = kition_doc_doc::para::InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media,
            w: 40.0,
            h: 40.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        };
        hp.insert_object(0, obj, &Default::default()).unwrap();
        let id = d.add_part(kition_doc_doc::PartKind::Header, vec![kition_doc_doc::para_block(hp)]);
        d.last_section.headers.default = Some(id);
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions { display: DisplayOptions { dim_header: true, ..Default::default() }, ..Default::default() };
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        assert!(!img.to_png().is_empty());
    }

    #[test]
    fn a_picture_fades_at_its_soft_edges_and_reflects_below_itself() {
        let draw = |effects: Effects| {
            let mut d = Document::from_text("");
            let mut png = Vec::new();
            // An opaque picture (effects are drawn on pictures without see-through pixels).
            image::RgbImage::from_pixel(4, 4, image::Rgb([200, 0, 0]))
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            let media = d.add_media(png, "png");
            let obj = kition_doc_doc::para::InlineObject::Image {
                stroke: Default::default(),
                effects,
                geometry: kition_doc_doc::drawing::rect(),
                media,
                w: 200.0,
                h: 100.0,
                alt: String::new(),
                float: Default::default(),
                crop: kition_doc_doc::drawing::NO_CROP,
                ole: None,
                adjust: Default::default(),
                uid: 0,
            };
            let at = kition_doc_doc::Pos { story: kition_doc_doc::StoryRef::Body, path: kition_doc_doc::Path::top(0), off: 0 };
            d.insert_object(&at, obj, &Default::default()).unwrap();
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let rect = page_display(&d, &l.pages[0], &DisplayOptions::default())
                .iter()
                .find_map(|i| if let Draw::Image { rect, .. } = i { Some(*rect) } else { None })
                .unwrap();
            (render_page(&d, &l.pages[0], 1.0, &RenderOptions::default()), rect)
        };
        let centre = |x: f32, y: f32, w: f32, h: f32| ((x + w / 2.0) as u32, (y + h / 2.0) as u32);
        // Soft edges: full colour inside, fading toward the outline.
        let (img, r) = draw(Effects { soft_edge: Some(10.0), ..Default::default() });
        let (x, y) = centre(r.x, r.y, r.w, r.h);
        assert_eq!(img.pixel(x, y)[1], 0, "the middle keeps its colour");
        let edge = img.pixel(x, r.y as u32 + 1);
        assert!(edge[1] > 100, "the edge fades: {edge:?}");
        // A reflection: a fading mirror image right below the picture, nothing further down.
        let mut fx = Effects { reflection: Some(Default::default()), ..Default::default() };
        if let Some(rf) = &mut fx.reflection {
            (rf.start_alpha, rf.end_alpha, rf.end_pos) = (0.5, 0.0, 0.5);
        }
        let (img, r) = draw(fx);
        let bottom = (r.y + r.h) as u32;
        let just_below = img.pixel(x, bottom + 2);
        assert!(just_below[0] > 200 && (80..200).contains(&just_below[1]), "half-strength red just below: {just_below:?}");
        assert_eq!(img.pixel(x, bottom + (r.h * 0.75) as u32), [255, 255, 255, 255], "faded out by half its height");
    }

    #[test]
    fn pictures_draw_with_their_colour_adjustments() {
        // A red picture in grey scale is drawn grey; washed out, light; at 40 % opacity, pale.
        let red = |adjust: PictureAdjust| {
            let mut d = Document::from_text("");
            let mut png = Vec::new();
            image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 0, 0, 255]))
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            let media = d.add_media(png, "png");
            let obj = kition_doc_doc::para::InlineObject::Image {
                stroke: Default::default(),
                effects: Default::default(),
                geometry: kition_doc_doc::drawing::rect(),
                media,
                w: 72.0,
                h: 72.0,
                alt: String::new(),
                float: Default::default(),
                crop: kition_doc_doc::drawing::NO_CROP,
                ole: None,
                adjust,
                uid: 0,
            };
            if let Some(kition_doc_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
                p.insert_object(0, obj, &Default::default()).unwrap();
            }
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            render_page(&d, &l.pages[0], 1.0, &RenderOptions::default()).pixel(108, 100)
        };
        let plain = red(PictureAdjust::default());
        assert!(plain[0] > 180 && plain[1] < 30, "{plain:?}");
        let gray = red(PictureAdjust { grayscale: true, ..Default::default() });
        assert!(gray[0] == gray[1] && gray[1] == gray[2] && gray[0] < 100, "{gray:?}");
        let washed = red(PictureAdjust { brightness: 0.7, contrast: -0.7, ..Default::default() });
        assert!(washed[1] > 180 && washed[0] > washed[1], "{washed:?}");
        let pale = red(PictureAdjust { opacity: 0.4, ..Default::default() });
        assert!(pale[1] > 130 && pale[0] > 220, "{pale:?}");
    }

    #[test]
    fn pictures_are_cut_to_their_outline() {
        // A red picture cut to an ellipse leaves its frame's corners white; uncut, they are red.
        let red = |geometry: Geom| {
            let mut d = Document::from_text("");
            let mut png = Vec::new();
            image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 0, 0, 255]))
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            let media = d.add_media(png, "png");
            let mut obj = kition_doc_doc::para::InlineObject::new_image(&media, 72.0, 72.0);
            if let kition_doc_doc::para::InlineObject::Image { geometry: g, .. } = &mut obj {
                *g = geometry;
            }
            if let Some(kition_doc_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
                p.insert_object(0, obj, &Default::default()).unwrap();
            }
            let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
            let r = kition_doc_layout::display::page_display(&d, &l.pages[0], &Default::default())
                .iter()
                .find_map(|i| if let Draw::Image { rect, .. } = i { Some(*rect) } else { None })
                .unwrap();
            let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
            let (cx, cy) = ((r.x + r.w / 2.0) as u32, (r.y + r.h / 2.0) as u32);
            (img.pixel(r.x as u32 + 3, r.y as u32 + 3), img.pixel(cx, cy))
        };
        let (corner, centre) = red(Geom::preset("rect"));
        assert!(corner[0] > 180 && corner[1] < 30 && centre[1] < 30, "{corner:?} {centre:?}");
        let (corner, centre) = red(Geom::preset("ellipse"));
        assert!(corner[1] > 240, "the corner is cut away: {corner:?}");
        assert!(centre[0] > 180 && centre[1] < 30, "{centre:?}");
    }

    #[test]
    fn pictures_draw_their_line_and_shadow() {
        // An opaque blue picture with a 4 pt red line and a sharp black shadow 6 pt down and right: red at
        // its edge, black beyond its bottom right corner, blue inside.
        let mut d = Document::from_text("");
        let mut png = Vec::new();
        image::RgbImage::from_pixel(8, 8, image::Rgb([0, 0, 200])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let media = d.add_media(png, "png");
        let shadow = kition_doc_doc::drawing::Shadow {
            distance: f64::from(6.0 * std::f32::consts::SQRT_2),
            angle: 45.0,
            rotate_with_shape: false,
            ..kition_doc_doc::drawing::Shadow::new(Rgb::BLACK.into())
        };
        let mut obj = kition_doc_doc::para::InlineObject::new_image(&media, 72.0, 72.0);
        if let kition_doc_doc::para::InlineObject::Image { stroke, effects, .. } = &mut obj {
            *stroke = kition_doc_doc::drawing::solid_line(Rgb(255, 0, 0).into(), 4.0);
            effects.shadow = Some(shadow);
        }
        if let Some(kition_doc_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
            p.insert_object(0, obj, &Default::default()).unwrap();
        }
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let r = kition_doc_layout::display::page_display(&d, &l.pages[0], &Default::default())
            .iter()
            .find_map(|i| if let Draw::Image { rect, .. } = i { Some(*rect) } else { None })
            .unwrap();
        let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
        let px = |x: f32, y: f32| img.pixel(x as u32, y as u32);
        let inside = px(r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert!(inside[2] > 180 && inside[0] < 30, "{inside:?}");
        let edge = px(r.x + r.w / 2.0, r.y + 0.5);
        assert!(edge[0] > 200 && edge[2] < 60, "the line: {edge:?}");
        let shade = px(r.right() + 4.0, r.bottom() + 4.0);
        assert!(shade[0] < 60 && shade[1] < 60 && shade[2] < 60, "the shadow: {shade:?}");
    }

    #[test]
    fn a_transparent_picture_casts_no_frame_shadow() {
        // A picture with see-through pixels: its shadow would follow them, not its frame, so no
        // shadow is drawn from the frame (the page beyond its corner stays white).
        let mut d = Document::from_text("");
        let mut png = Vec::new();
        image::RgbaImage::from_fn(8, 8, |x, _| if x < 4 { image::Rgba([0, 0, 200, 255]) } else { image::Rgba([0, 0, 0, 0]) })
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let media = d.add_media(png, "png");
        let shadow = kition_doc_doc::drawing::Shadow {
            distance: f64::from(6.0 * std::f32::consts::SQRT_2),
            angle: 45.0,
            rotate_with_shape: false,
            ..kition_doc_doc::drawing::Shadow::new(Rgb::BLACK.into())
        };
        let mut obj = kition_doc_doc::para::InlineObject::new_image(&media, 72.0, 72.0);
        if let kition_doc_doc::para::InlineObject::Image { stroke, effects, .. } = &mut obj {
            *stroke = kition_doc_doc::drawing::Line::default();
            effects.shadow = Some(shadow);
        }
        if let Some(kition_doc_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
            p.insert_object(0, obj, &Default::default()).unwrap();
        }
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let r = kition_doc_layout::display::page_display(&d, &l.pages[0], &Default::default())
            .iter()
            .find_map(|i| if let Draw::Image { rect, .. } = i { Some(*rect) } else { None })
            .unwrap();
        let img = render_page(&d, &l.pages[0], 1.0, &RenderOptions::default());
        let beyond = img.pixel((r.right() + 4.0) as u32, (r.bottom() + 4.0) as u32);
        assert!(beyond[0] > 240 && beyond[1] > 240, "no frame shadow: {beyond:?}");
    }

    #[test]
    fn dark_page_inverts_lightness() {
        assert_eq!(invert_lightness(Rgb::WHITE), Rgb::BLACK);
        assert_eq!(invert_lightness(Rgb::BLACK), Rgb::WHITE);
        // Pure hues keep their colour; dark blue turns light blue.
        assert_eq!(invert_lightness(Rgb(255, 0, 0)), Rgb(255, 0, 0));
        assert_eq!(invert_lightness(Rgb(0, 0, 0x80)), Rgb(0x7F, 0x7F, 0xFF));
        let d = Document::from_text("Hello Kition Doc");
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions { dark: true, ..Default::default() };
        assert_eq!(opts.ink(Rgb::WHITE), Rgb(DARK_PAPER, DARK_PAPER, DARK_PAPER));
        assert_eq!(opts.ink(Rgb::BLACK), Rgb::WHITE);
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        assert_eq!(img.pixel(5, 5), [DARK_PAPER, DARK_PAPER, DARK_PAPER, 255]);
        let light = (72..300).flat_map(|x| (72..100).map(move |y| (x, y))).filter(|(x, y)| img.pixel(*x, *y)[0] > 128).count();
        assert!(light > 30, "light {light}");
    }

    /// One EMF record: type, size, payload (a multiple of 4 bytes).
    fn emf_rec(typ: u32, payload: &[u8]) -> Vec<u8> {
        let mut v = typ.to_le_bytes().to_vec();
        v.extend(((8 + payload.len()) as u32).to_le_bytes());
        v.extend(payload);
        v
    }

    fn le32(vals: &[i32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// A 25 mm square EMF (device units 0.04 per 0.01 mm, so 100 device units) with a red rectangle over
    /// its right half.
    fn red_right_half_emf() -> Vec<u8> {
        let mut h = vec![0u8; 88];
        h[0..4].copy_from_slice(&1u32.to_le_bytes());
        h[4..8].copy_from_slice(&88u32.to_le_bytes());
        h[8..24].copy_from_slice(&le32(&[0, 0, 100, 100]));
        h[24..40].copy_from_slice(&le32(&[0, 0, 2500, 2500]));
        h[40..44].copy_from_slice(&0x464D_4520u32.to_le_bytes());
        h[72..88].copy_from_slice(&le32(&[1000, 1000, 250, 250]));
        let brush = emf_rec(39, &le32(&[1, 0, 0x0000_00FF, 0]));
        let select = emf_rec(37, &le32(&[1]));
        let rect = emf_rec(43, &le32(&[50, 0, 100, 100]));
        let eof = emf_rec(14, &[0; 12]);
        [h, brush, select, rect, eof].concat()
    }

    #[test]
    fn metafile_picture_is_drawn_as_vectors() {
        let mut d = Document::new();
        let media = d.add_media(red_right_half_emf(), "emf");
        let mut p = kition_doc_doc::Paragraph::new();
        let obj = kition_doc_doc::para::InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![kition_doc_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| match i {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a picture on the page");
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        let y = (rect.y + rect.h / 2.0) as u32;
        let right = img.pixel((rect.x + rect.w * 0.75) as u32, y);
        let left = img.pixel((rect.x + rect.w * 0.25) as u32, y);
        assert!(right[0] > 200 && right[1] < 60 && right[2] < 60, "right half should be red: {right:?}");
        assert!(left[..3].iter().all(|c| *c > 200), "left half should be paper, not the grey box: {left:?}");
    }

    #[test]
    fn cosmetic_metafile_pen_is_one_device_pixel_wide() {
        // MOVETO (0, 50), LINETO (100, 50) with the default cosmetic black pen: a hairline across the middle.
        let mut emf = red_right_half_emf()[..88].to_vec();
        emf.extend([emf_rec(27, &le32(&[0, 50])), emf_rec(54, &le32(&[100, 50])), emf_rec(14, &[0; 12])].concat());
        let mut d = Document::new();
        let media = d.add_media(emf, "emf");
        let mut p = kition_doc_doc::Paragraph::new();
        let obj = kition_doc_doc::para::InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![kition_doc_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| match i {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a picture on the page");
        let scale = 2.0;
        let img = render_page(&d, &l.pages[0], scale, &opts);
        let (x, y) = (((rect.x + rect.w / 2.0) * scale) as u32, ((rect.y + rect.h / 2.0) * scale) as u32);
        let darkest = (y - 3..=y + 3).map(|y| img.pixel(x, y)[0]).min().unwrap_or(255);
        // A 0.1 pt line would cover a fifth of a pixel (about 204); one device pixel covers at least half of one.
        assert!(darkest < 140, "the hairline should be clearly visible: {darkest}");
    }

    #[test]
    fn a_picture_missing_from_the_file_draws_nothing() {
        let mut d = Document::new();
        let mut p = kition_doc_doc::Paragraph::new();
        let obj = kition_doc_doc::para::InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media: "media/absent.png".into(),
            w: 100.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![kition_doc_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| if let Draw::Image { rect, .. } = i { Some(*rect) } else { None })
            .expect("a picture on the page");
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        assert_eq!(img.pixel((rect.x + rect.w / 2.0) as u32, (rect.y + rect.h / 2.0) as u32), [255, 255, 255, 255]);
    }

    #[test]
    fn unreadable_metafile_keeps_the_grey_box() {
        let mut d = Document::new();
        // The header alone has no records, so the metafile does not parse.
        let media = d.add_media(red_right_half_emf()[..88].to_vec(), "emf");
        let mut p = kition_doc_doc::Paragraph::new();
        let obj = kition_doc_doc::para::InlineObject::Image {
            stroke: Default::default(),
            effects: Default::default(),
            geometry: kition_doc_doc::drawing::rect(),
            media,
            w: 70.0,
            h: 70.0,
            alt: String::new(),
            float: Default::default(),
            crop: kition_doc_doc::drawing::NO_CROP,
            ole: None,
            adjust: Default::default(),
            uid: 0,
        };
        p.insert_object(0, obj, &Default::default()).unwrap();
        d.body = vec![kition_doc_doc::para_block(p)];
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        let opts = RenderOptions::default();
        let rect = page_display(&d, &l.pages[0], &opts.display)
            .iter()
            .find_map(|i| match i {
                Draw::Image { rect, .. } => Some(*rect),
                _ => None,
            })
            .expect("a picture on the page");
        let img = render_page(&d, &l.pages[0], 1.0, &opts);
        assert_eq!(img.pixel((rect.x + rect.w / 2.0) as u32, (rect.y + rect.h / 2.0) as u32), [0xD0, 0xD0, 0xD0, 255]);
    }

    #[test]
    fn shapes_have_paths() {
        let r = kurbo::Rect::new(0.0, 0.0, 10.0, 10.0);
        for k in ["rect", "ellipse", "star5", "heart", "rightArrow", "line"] {
            assert!(!shape_path(&Geom::preset(k), r).elements().is_empty());
        }
    }
}

#[cfg(test)]
mod cache_tests;

#[cfg(test)]
mod tests_character_scale;
