//! A picture with a 3-D rotation is drawn as its camera shows it.
use super::*;
use kition_doc_doc::para::InlineObject;

/// What a 160 x 80 picture with the camera `camera` draws on its page, and where its box is.
fn picture(camera: &str) -> (Vec<display::Draw>, Rect) {
    let mut doc = Document::from_text("");
    doc.media.insert("dot.png".into(), Arc::new(vec![0]));
    let effects = kition_office_core::stored::Effects {
        raw3d: Some(format!(r#"<a:scene3d>{camera}<a:lightRig rig="threePt" dir="t"/></a:scene3d>"#)),
        ..Default::default()
    };
    let image = InlineObject::Image {
        stroke: Default::default(),
        effects,
        geometry: kition_doc_doc::drawing::rect(),
        media: "dot.png".into(),
        w: 160.0,
        h: 80.0,
        alt: String::new(),
        float: Default::default(),
        crop: kition_doc_doc::drawing::NO_CROP,
        ole: None,
        adjust: Default::default(),
        uid: 0,
    };
    doc.insert_object(&kition_doc_doc::Pos::body(0, 0), image, &Default::default()).unwrap();
    let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions::default());
    let draws = display::page_display(&doc, &laid.pages[0], &Default::default());
    let rect = find(&draws).expect("the picture is drawn");
    (draws, rect)
}

fn find(draws: &[display::Draw]) -> Option<Rect> {
    draws.iter().find_map(|draw| match draw {
        display::Draw::Image { rect, .. } => Some(*rect),
        display::Draw::Seen { items, .. } => find(items),
        _ => None,
    })
}

/// Where the camera's pieces show a point of the picture, by the piece it is in.
fn shown(draws: &[display::Draw], x: f32, y: f32) -> (f32, f32) {
    let pieces = draws.iter().find_map(|draw| if let display::Draw::Seen { pieces, .. } = draw { Some(pieces) } else { None }).expect("a camera");
    let inside = |clip: &Rect| x >= clip.x && x <= clip.right() && y >= clip.y && y <= clip.bottom();
    // The last piece there covers the others.
    let piece = pieces.iter().rev().find(|piece| piece.clip.as_ref().is_none_or(inside)).expect("a piece");
    let [a, b, c, d, e, f] = piece.place;
    (a * x + c * y + e, b * x + d * y + f)
}

#[test]
fn a_picture_is_drawn_as_its_camera_shows_it() {
    let (draws, rect) = picture(r#"<a:camera prst="isometricLeftDown"/>"#);
    let (cx, cy) = (rect.x + 80.0, rect.y + 40.0);
    let close = |at: (f32, f32), x: f32, y: f32| (at.0 - cx - x).abs() < 0.3 && (at.1 - cy - y).abs() < 0.3;
    // The left side is higher than the right one, and as tall as it.
    assert!(close(shown(&draws, rect.x, rect.y), -56.6, -65.2), "{:?}", shown(&draws, rect.x, rect.y));
    assert!(close(shown(&draws, rect.right(), rect.bottom()), 56.6, 65.2));
    assert!(close(shown(&draws, cx, cy), 0.0, 0.0));
}

#[test]
fn a_picture_in_perspective_is_drawn_in_pieces_that_meet() {
    let (draws, rect) = picture(r#"<a:camera prst="perspectiveFront"><a:rot lat="0" lon="2400000" rev="0"/></a:camera>"#);
    let (cx, cy) = (rect.x + 80.0, rect.y + 40.0);
    // The right side is nearer: 4.9 points more of it show than of the left one.
    for (x, y, to) in [(rect.x, rect.y, (-58.5, -38.1)), (rect.right(), rect.bottom(), (64.4, 42.0)), (rect.right(), rect.y, (64.4, -42.0))] {
        let at = shown(&draws, x, y);
        assert!((at.0 - cx - to.0).abs() < 0.5 && (at.1 - cy - to.1).abs() < 0.5, "{x} {y}: {at:?}, {cx} {cy}");
    }
    let Some(display::Draw::Seen { pieces, .. }) = draws.iter().find(|draw| matches!(draw, display::Draw::Seen { .. })) else { panic!() };
    assert!(pieces.len() > 1 && pieces.len() <= 256);
    // Each piece shows its corners where the next one does.
    let map = |place: &[f32; 6], x: f32, y: f32| (place[0] * x + place[2] * y + place[4], place[1] * x + place[3] * y + place[5]);
    for (a, b) in pieces.iter().zip(pieces.iter().skip(1)) {
        let (Some(clip), Some(next)) = (a.clip, b.clip) else { panic!() };
        if (clip.y - next.y).abs() < 0.01 {
            let y = (rect.y.max(clip.y) + rect.bottom().min(clip.bottom())) / 2.0;
            let (p, q) = (map(&a.place, next.x, y), map(&b.place, next.x, y));
            assert!((p.0 - q.0).abs() < 0.4 && (p.1 - q.1).abs() < 0.4, "{p:?} {q:?}");
        }
    }
}

#[test]
fn a_shadow_is_scaled_from_its_side_and_its_blur_is_not() {
    let shadow = kition_office_core::stored::Shadow {
        sx: 2.0,
        sy: 0.5,
        align: Some(kition_office_core::stored::RectAlign::Bottom),
        ..kition_office_core::stored::Shadow { blur: 10.0, distance: 30.0, angle: 90.0, ..kition_doc_doc::effects::default_shadow() }
    };
    let (place, bands, (across, down)) = display::shadow_look(&shadow, Rect { x: 100.0, y: 100.0, w: 80.0, h: 40.0 }, true);
    let at = place.transform_rect_bbox(kurbo::Rect::new(100.0, 100.0, 180.0, 140.0));
    assert!((at.x0 - 60.0).abs() < 0.01 && (at.x1 - 220.0).abs() < 0.01 && (at.y0 - 150.0).abs() < 0.01 && (at.y1 - 170.0).abs() < 0.01, "{at:?}");
    assert!((across * 2.0 - 1.0).abs() < 1e-6 && (down * 0.5 - 1.0).abs() < 1e-6 && bands.len() > 3);
}

#[test]
fn a_picture_without_a_turn_is_drawn_as_it_is() {
    for camera in [
        r#"<a:camera prst="orthographicFront"/>"#,
        r#"<a:camera prst="obliqueTopLeft"/>"#,
        "",
        r#"<a:camera prst="orthographicFront"><a:rot lat="0" lon="5400000" rev="0"/></a:camera>"#,
    ] {
        let (draws, _) = picture(camera);
        assert!(!draws.iter().any(|draw| matches!(draw, display::Draw::Seen { .. })), "{camera}");
    }
}
