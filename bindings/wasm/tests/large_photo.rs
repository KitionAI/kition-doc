//! What a photo takes of memory while it is decoded for the page. In a page the engine has a few
//! gigabytes at most, and memory it is not given ends it with the work not saved yet.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, Ordering};

use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use kition_convergence::CountingAlloc;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc::new();

const SIZE: (u32, u32) = (3000, 2000);

/// `work`'s answer and the most bytes held at once while it ran, beyond those held before.
fn peak<T>(work: impl FnOnce() -> T) -> (T, usize) {
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (before, done) = (ALLOC.live(), &done);
        let watch = scope.spawn(move || {
            let mut most = before;
            while !done.load(Ordering::Relaxed) {
                most = most.max(ALLOC.live());
            }
            most
        });
        let answer = work();
        done.store(true, Ordering::Relaxed);
        (answer, usize::try_from(watch.join().unwrap() - before).unwrap_or(0))
    })
}

fn encoded(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// The pixmap of `bytes` has the picture's own pixels, and is held beside what was decoded only.
#[test]
fn a_photo_is_held_twice_at_most_while_it_is_decoded() {
    let (w, h) = SIZE;
    let shade = |x: u32, y: u32| [(x % 251) as u8, (y % 241) as u8, 90];
    let photo = DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| Rgb(shade(x, y))));
    let clear = DynamicImage::ImageRgba8(RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b] = shade(x, y);
        Rgba([r, g, b, (x % 256) as u8])
    }));
    // Bytes a pixel: a photo's three and the pixmap's four; with transparency, four and four.
    for (picture, format, each) in [(&photo, ImageFormat::Jpeg, 7), (&photo, ImageFormat::Png, 7), (&clear, ImageFormat::Png, 8)] {
        let bytes = encoded(picture, format);
        let (pixmap, most) = peak(|| kition_doc_render::decode_pixmap(&bytes).unwrap());
        let pixels = (w * h) as usize;
        assert!(most < pixels * each + pixels, "{format:?}: {:.1} bytes a pixel", most as f64 / pixels as f64);

        let own = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!((u32::from(pixmap.width()), u32::from(pixmap.height())), SIZE);
        for (x, y) in [(0, 0), (1, 7), (777, 1234), (w - 1, h - 1)] {
            let Rgba([r, g, b, a]) = *own.get_pixel(x, y);
            let shown = pixmap.sample(x as u16, y as u16);
            let times = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            assert_eq!([shown.r, shown.g, shown.b, shown.a], [times(r), times(g), times(b), a], "{format:?} {x},{y}");
        }
    }
}
