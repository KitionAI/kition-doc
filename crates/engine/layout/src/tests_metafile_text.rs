//! A metafile picture's lines of text (an EMF's text records, as in the icon and label of an
//! embedded file) are drawn as text over the picture, in its font, colour and alignment.
use super::*;
use kition_doc_doc::para::InlineObject;

/// One EMF record: type, size, payload padded to four bytes.
fn record(typ: u32, payload: &[u8]) -> Vec<u8> {
    let mut p = payload.to_vec();
    p.resize(p.len().next_multiple_of(4), 0);
    [typ.to_le_bytes().to_vec(), (8 + p.len() as u32).to_le_bytes().to_vec(), p].concat()
}

fn words(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A 25 x 12.5 mm EMF (100 x 50 device units) that writes `text` in red 宋体, 10 units high,
/// centred on its baseline at device point (50, 40).
fn label(text: &str) -> Vec<u8> {
    // Handle, height, width, escapement, orientation, weight; italic to pitch bytes; the face.
    let mut font = words(&[1, -10, 0, 0, 0, 400, 0, 0]);
    let mut face: Vec<u8> = "宋体".encode_utf16().flat_map(u16::to_le_bytes).collect();
    face.resize(64, 0);
    font.extend(face);
    let chars: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = words(&[0; 4]);
    out.extend(words(&[1, 0, 0]));
    out.extend(words(&[50, 40, (chars.len() / 2) as i32, 76, 0, 0, 0, 0, 0, 0]));
    out.extend(chars);
    let records = [
        record(82, &font),
        record(37, &words(&[1])),
        record(24, &words(&[0x0000_00FF])),
        record(22, &words(&[0x06 | 0x18])),
        record(84, &out),
        record(14, &[0; 12]),
    ]
    .concat();
    let mut header = words(&[1, 88, 0, 0, 100, 50, 0, 0, 2500, 1250, 0x464D_4520, 0x0001_0000]);
    // Size, records, handles, description, palette; the device's pixels and millimetres.
    header.extend(words(&[(88 + records.len()) as i32, 6, 2, 0, 0, 0, 1000, 500, 250, 125]));
    [header, records].concat()
}

#[test]
fn a_metafile_s_text_is_drawn_over_it_in_its_font_colour_and_alignment() {
    let mut d = Document::from_text("");
    d.media.insert("label.emf".into(), Arc::new(label("图标.docx")));
    // The picture at its own size: 25 x 12.5 mm.
    let (w, h) = (2500.0 * 72.0 / 2540.0, 1250.0 * 72.0 / 2540.0);
    let picture = InlineObject::Image {
        stroke: Default::default(),
        effects: Default::default(),
        geometry: kition_doc_doc::drawing::rect(),
        media: "label.emf".into(),
        w,
        h,
        alt: String::new(),
        float: Default::default(),
        crop: kition_doc_doc::drawing::NO_CROP,
        ole: None,
        adjust: Default::default(),
        uid: 0,
    };
    if let Some(Block::Para(p)) = d.body.get_mut(0).map(Arc::make_mut) {
        p.insert_object(0, picture, &Default::default()).unwrap();
    }
    let laid = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let draws = display::page_display(&d, &laid.pages[0], &Default::default());
    let (at, rect) = draws
        .iter()
        .enumerate()
        .find_map(|(i, it)| if let display::Draw::Image { rect, .. } = it { Some((i, *rect)) } else { None })
        .expect("the picture is drawn");
    let mut text = String::new();
    let (mut left, mut right) = (f32::MAX, f32::MIN);
    for it in &draws[at + 1..] {
        let display::Draw::Glyphs { size, glyphs, color, text: part, face, .. } = it else { continue };
        text.push_str(part);
        // 10 device units of a 100-unit-wide picture 70.87 points wide.
        assert!((size - 10.0 * w / 100.0).abs() < 0.01, "size {size}");
        assert_eq!(*color, Rgb(255, 0, 0));
        for &(gid, x, y) in glyphs {
            assert!((y - (rect.y + 40.0 * h / 50.0)).abs() < 0.01, "baseline {y}");
            left = left.min(x);
            right = right.max(x + face.advance(gid) as f32 * size / face.upem.max(1.0) as f32);
        }
    }
    assert_eq!(text, "图标.docx");
    // Centred on its reference point, the middle of the picture.
    assert!(((left + right) / 2.0 - (rect.x + w / 2.0)).abs() < 0.5, "{left}..{right} in {rect:?}");
}
