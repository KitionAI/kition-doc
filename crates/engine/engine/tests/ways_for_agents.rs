//! `kit.json` keeps some commands for the person and tells an agent what to use instead, with the
//! members to give. Those members are ones the command takes: it named several by words the kit no
//! longer has, and an agent that did as it was told was refused.

use kition_doc_engine::{Session, doc::Document};
use serde_json::{Map, Value, json};

/// The parameters `way` writes after the command, as JSON: a member it only names has no value
/// (`{"margins": {"top", "left"}}`), which is `null` here.
fn parameters(way: &str) -> Value {
    let mut out = String::new();
    let mut rest = way;
    let mut depth = 0;
    while let Some(c) = rest.chars().next() {
        let mut len = c.len_utf8();
        if c == '"' {
            len = rest[1..].find('"').unwrap() + 2;
        }
        out.push_str(&rest[..len]);
        let before = out[..out.len() - len].trim_end().chars().next_back();
        rest = &rest[len..];
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '"' if before != Some(':') && !rest.trim_start().starts_with(':') => out.push_str(": null"),
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    serde_json::from_str(&out).unwrap_or_else(|error| panic!("{way}: {out}: {error}"))
}

/// A value for each member the ways name without one: one the command changes something with, as a
/// member given nothing is passed over whatever it is called.
fn sample(member: &str) -> Value {
    match member {
        "border" => json!({ "style": "single", "width": 1 }),
        "borders" => json!({ "bottom": { "style": "single", "width": 1 } }),
        "shading" => json!({ "rgb": "#EEEEEE" }),
        "baseline" => json!(0.3),
        "scale" => json!(1.5),
        "fontSize" => json!(14),
        "position" | "spacing" => json!(2),
        "align" => json!("center"),
        "justifyBy" => json!("character"),
        "indentLeft" | "indentRight" | "indentFirstLine" | "spaceBefore" | "spaceAfter" => json!(6),
        "lineSpacing" => json!(1.5),
        "outlineLevel" | "dropCap" => json!(2),
        "tabs" => json!([{ "position": 100 }]),
        "eastAsianLineBreak" => json!(false),
        "hangingPunctuation" | "compressLineStartPunctuation" | "spaceEastAsianLatin" | "spaceEastAsianDigits" => json!(true),
        "top" | "bottom" | "left" | "right" => json!(60),
        "width" => json!(500),
        "height" => json!(700),
        "verticalAlign" => json!("center"),
        "pageNumberFormat" => json!("upperRoman"),
        "columnWidth" => json!(90),
        "cellInsets" => json!({ "left": 8 }),
        _ => panic!("`{member}` is named without a value: give it one here"),
    }
}

/// `named` with a value for each member that has none.
fn filled(named: &Value) -> Value {
    match named {
        Value::Object(members) => members
            .iter()
            .map(|(name, named)| (name.clone(), if named.is_null() { sample(name) } else { filled(named) }))
            .collect::<Map<_, _>>()
            .into(),
        given => given.clone(),
    }
}

#[test]
fn the_members_an_agent_is_told_to_use_are_taken() {
    let manifest: Value = serde_json::from_str(include_str!("../../../../kit.json")).unwrap();
    let ways = manifest["agent"]["editorOnly"].as_object().unwrap();
    let mut wrong = Vec::new();
    let mut taken = [0; 4];
    for (kept, way) in ways {
        let way = way.as_str().unwrap();
        // A word in angle brackets stands for one of the document's own.
        let Some((command, params)) = way.split_once(" {").filter(|_| !way.contains("\"<")) else { continue };
        let known = ["page.pageSetup", "paragraph.set", "format.set", "table.properties"];
        let Some(k) = known.iter().position(|known| *known == command) else { continue };
        let mut s = Session::new(Document::new());
        let mut run = |command: &str, params: &Value| s.run(command, params);
        run("text.insert", &json!({ "text": "Some words" })).unwrap();
        run("edit.selectAll", &json!({})).unwrap();
        if k == 3 {
            run("table.insert", &json!({ "rows": 2, "columns": 2 })).unwrap();
        }
        taken[k] += 1;
        if let Err(error) = run(command, &filled(&parameters(&format!("{{{params}")))) {
            wrong.push(format!("{kept}: {way}: {error}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(taken[0] >= 6 && taken[1] >= 30 && taken[2] >= 25 && taken[3] >= 3, "the ways that name members: {taken:?}");
}
