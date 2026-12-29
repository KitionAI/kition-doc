//! What the commands make of an object is there when the saved file is opened again: where a
//! floating object stands, the room its effects take, what kind of object it is, and the form of
//! an equation.

use kition_doc_engine::doc::para::{Anchor, Float, InlineObject};
use kition_doc_engine::doc::{Document, effects};
use kition_doc_engine::{Session, io};
use serde_json::{Value, json};

const NAME: &str = "saved.docx";

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A document of one paragraph, "Hello".
fn session() -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "Hello" }));
    s
}

/// The document of `s` saved as .docx and opened again.
fn reopened(s: &Session) -> Session {
    Session::new(io::open_bytes(NAME, &io::save_bytes(NAME, &s.doc).unwrap()).unwrap())
}

/// How the document's first drawing object is placed.
fn float(s: &Session) -> Float {
    let mut object = s.doc.shapes()[0].1.clone();
    *object.float_mut().unwrap()
}

/// The described objects' member `name`, in the order of the stack.
fn described(s: &mut Session, name: &str) -> Vec<Value> {
    run(s, "caret.set", json!({ "pos": { "story": "body", "path": [0], "off": 0 } }));
    let objects = run(s, "drawing.describe", json!({}))["objects"].clone();
    objects.as_array().unwrap().iter().map(|object| object[name].clone()).collect()
}

#[test]
fn a_picture_is_drawn_at_a_place_of_the_page() {
    let folder = std::env::temp_dir().join(format!("kition-doc-picture-at-a-place-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("square.png");
    image::RgbaImage::from_pixel(40, 40, image::Rgba([200, 30, 30, 255])).save(&path).unwrap();
    let mut s = session();
    let picture = json!({
        "kind": "picture", "picture": { "path": path.to_string_lossy() }, "placement": { "wrap": "tight" },
        "frame": { "x": 300, "y": 320, "width": 80, "height": 50 },
    });
    run(&mut s, "drawing.insert", picture);
    std::fs::remove_dir_all(&folder).unwrap();
    for s in [&mut reopened(&s), &mut s] {
        assert_eq!(described(s, "frame"), [json!({ "x": 300.0, "y": 320.0, "width": 80.0, "height": 50.0 })]);
        assert_eq!(described(s, "placement")[0]["wrap"], "tight");
    }
}

#[test]
fn effects_take_their_room_when_they_are_set() {
    let mut s = session();
    let id =
        run(&mut s, "drawing.insert", json!({ "geometry": { "preset": "ellipse" }, "frame": { "x": 100, "y": 200, "width": 90, "height": 60 } }));
    let shadow = json!({ "color": { "rgb": "#404040" }, "blur": 5, "distance": 4, "angle": 90 });
    let glow = json!({ "color": { "rgb": "#C00000" }, "size": 6 });
    run(&mut s, "drawing.format", json!({ "ids": [id["id"]], "effects": { "shadow": shadow, "glow": glow } }));
    let InlineObject::Shape { effects, .. } = s.doc.shapes()[0].1.clone() else { panic!("a shape") };
    let room = float(&s).effect;
    assert!(room == effects::extent(&effects) && room.iter().all(|side| *side >= 6.0), "{room:?}");
    assert_eq!(float(&reopened(&s)).effect, room);
    // Taken off, they leave none.
    run(&mut s, "drawing.format", json!({ "ids": [id["id"]], "effects": { "shadow": null, "glow": null } }));
    assert_eq!(float(&s).effect, [0.0; 4]);
}

#[test]
fn a_shape_with_text_is_opened_as_a_shape() {
    let mut s = session();
    for (index, preset) in ["hexagon", "roundRect", "trapezoid", "wave"].iter().enumerate() {
        let frame = json!({ "x": 100, "y": 200 + 100 * index, "width": 120, "height": 60 });
        run(&mut s, "drawing.insert", json!({ "geometry": { "preset": preset }, "frame": frame, "text": "Words" }));
    }
    run(&mut s, "drawing.insert", json!({ "kind": "textBox", "frame": { "x": 300, "y": 200, "width": 120, "height": 60 }, "text": "Words" }));
    let kinds = described(&mut s, "kind");
    assert_eq!((kinds.len(), kinds.iter().filter(|kind| **kind == "textBox").count()), (5, 1), "{kinds:?}");
    assert_eq!(described(&mut reopened(&s), "kind"), kinds);
}

#[test]
fn a_rectangle_with_text_is_opened_as_a_shape() {
    let mut s = session();
    for (index, geometry) in [json!({ "preset": "rect" }), json!({ "preset": "roundRect" })].into_iter().enumerate() {
        let frame = json!({ "x": 100, "y": 200 + 100 * index, "width": 120, "height": 60 });
        run(&mut s, "drawing.insert", json!({ "geometry": geometry, "frame": frame, "text": "Words" }));
    }
    run(&mut s, "drawing.insert", json!({ "kind": "textBox", "frame": { "x": 300, "y": 200, "width": 120, "height": 60 }, "text": "Words" }));
    let kinds = described(&mut s, "kind");
    assert_eq!(kinds, ["shape", "shape", "textBox"]);
    let mut again = reopened(&s);
    assert_eq!(described(&mut again, "kind"), kinds);
    assert_eq!(described(&mut reopened(&again), "kind"), kinds, "and saved once more");
}

#[test]
fn a_turned_box_is_opened_with_no_room_around_it() {
    for (rotation, width, height) in [(12.5, 80, 40), (30.0, 100, 50), (77.3, 91, 33), (90.0, 60, 60), (200.0, 144, 72)] {
        let mut s = session();
        run(&mut s, "textBox.insert", json!({ "width": width, "height": height }));
        let id = described(&mut s, "id")[0].clone();
        run(&mut s, "drawing.transform", json!({ "ids": [id], "frame": { "rotation": rotation } }));
        assert_eq!(float(&s).effect, [0.0; 4]);
        assert_eq!(float(&reopened(&s)).effect, [0.0; 4], "{width} by {height} turned by {rotation}");
    }
}

#[test]
fn an_object_that_starts_to_float_stays_at_its_line() {
    let mut s = session();
    run(&mut s, "text.lineBreak", json!({}));
    run(&mut s, "text.insert", json!({ "text": "on the second line " }));
    run(&mut s, "shape.insert", json!({ "kind": "ellipse", "width": 60, "height": 40 }));
    run(&mut s, "arrange.wrap", json!({ "wrap": "square" }));
    assert_eq!(float(&s).v_rel, Anchor::Line);
    let frame = described(&mut s, "frame");
    assert_eq!(described(&mut reopened(&s), "frame"), frame);
}

#[test]
fn an_equation_in_its_linear_format_is_opened_in_it() {
    let linear = |s: &Session| -> Vec<bool> {
        let objects = s.doc.body.iter().filter_map(|block| block.as_para()).flat_map(|p| p.objects.iter());
        objects.filter_map(|object| if let InlineObject::Equation { math, .. } = object { Some(math.linear) } else { None }).collect()
    };
    let mut s = Session::new(Document::new());
    run(&mut s, "equation.insert", json!({ "linear": "a/b", "edit": false }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "equation.insert", json!({ "linear": "x^2", "edit": false }));
    run(&mut s, "equation.convert", json!({ "to": "linear" }));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "equation.insert", json!({ "linear": "x+y", "edit": false }));
    assert_eq!(linear(&s), [false, true, false]);
    assert_eq!(linear(&reopened(&s)), [false, true, false]);
}

#[test]
fn an_envelopes_address_is_indented_as_the_file_holds_it() {
    let indents = |s: &Session| -> Vec<Option<f32>> { s.doc.body.iter().filter_map(|block| block.as_para()).map(|p| p.props.indent_left).collect() };
    for size in ["envelope10", "envelopeDl"] {
        let mut s = Session::new(Document::new());
        run(&mut s, "mailMerge.envelopes", json!({ "size": size, "delivery": "Ada Lin\n1 Quay Street", "return": "Harbour Office" }));
        let made = indents(&s);
        assert!(made.iter().flatten().any(|indent| *indent > 200.0), "{made:?}");
        assert_eq!(indents(&reopened(&s)), made, "{size}");
    }
}
