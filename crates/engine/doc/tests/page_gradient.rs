//! A gradient page background: its second colour against the page colour, and how it runs across
//! the page.
use kition_doc_doc::drawing::rgb_of;
use kition_doc_doc::{PageGradient, Rgb};

fn gradient(color2: &str, angle: f32, focus: f32) -> PageGradient {
    PageGradient { color2: color2.into(), angle, focus }
}

#[test]
fn the_second_colour_lightens_or_darkens_the_page_colour_or_is_its_own() {
    let base = Rgb(0xE2, 0xF0, 0xD9);
    assert_eq!(gradient("fill lighten(24)", 0.0, 0.0).second(base), Rgb(252, 254, 251));
    assert_eq!(gradient("fill darken(128)", 0.0, 0.0).second(base), Rgb(113, 120, 109));
    assert_eq!(gradient("#102030", 0.0, 0.0).second(base), Rgb(0x10, 0x20, 0x30));
}

#[test]
fn a_gradient_runs_corner_to_corner_from_the_page_colour_easing_out() {
    let base = Rgb(0xE2, 0xF0, 0xD9);
    let g = gradient("fill lighten(24)", -135.0, 100.0).over(base, 595.0, 842.0);
    // From the top left corner to the bottom right one, in the page's proportions.
    assert!((g.angle - (595.0f64 / 842.0).atan().to_degrees()).abs() < 1e-3, "{}", g.angle);
    let (first, last) = (g.stops.first().unwrap(), g.stops.last().unwrap());
    assert_eq!((rgb_of(&first.color), rgb_of(&last.color)), (base, Rgb(252, 254, 251)));
    // Halfway it has come 0.71 of the way (a quarter sine wave).
    let mid = g.stops.iter().min_by(|a, b| (a.pos - 0.5).abs().total_cmp(&(b.pos - 0.5).abs())).unwrap();
    let k = (f32::from(rgb_of(&mid.color).0) - 226.0) / 26.0;
    let expected = (mid.pos as f32 * std::f32::consts::FRAC_PI_2).sin();
    assert!((k - expected).abs() < 0.05, "{k} {expected}");
    // A focus of 0 runs it the other way.
    let back = gradient("fill lighten(24)", -135.0, 0.0).over(base, 595.0, 842.0);
    assert_eq!(rgb_of(&back.stops[0].color), Rgb(252, 254, 251));
}
