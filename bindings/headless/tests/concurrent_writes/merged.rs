//! A paragraph merged into the one before it (Backspace at its start) keeps its record in the
//! KDM state, with a merge anchor, so that text typed into it concurrently stays with it; the
//! document no longer shows it on its own. A write that holds it by id is refused as `deleted`,
//! as for a paragraph deleted outright, and never as `changed`; a change that leaves it shown is
//! still `changed`.
use super::*;

/// Runs `steps` as another writer: in a second program that saves the file (`outside`), or
/// through the same server as another agent.
async fn others(f: &Fixture, outside: bool, steps: &[(&str, Value)]) {
    if outside {
        f.colleague(steps);
        return;
    }
    let mut steps = Value::Array(steps.iter().map(|(command, params)| json!({ "command": command, "params": params })).collect());
    f.as_colleague(&mut steps);
    let answer = tools::call_as(&f.kits, "doc_run", &json!({ "path": FILE, "steps": steps }), f.options, "test-colleague").await;
    assert!(matches!(answer, Some(Ok(_))), "{answer:?}");
}

fn reasons(error: &Value) -> Vec<String> {
    error["conflicts"].as_array().into_iter().flatten().filter_map(|c| c["reason"].as_str()).map(str::to_owned).collect()
}

#[tokio::test]
async fn a_write_on_a_paragraph_merged_into_the_one_before_it_is_refused_as_deleted() {
    let range =
        |b: usize, from: usize, to: usize| ("select.range", json!({ "anchor": { "block": b, "off": from }, "focus": { "block": b, "off": to } }));
    for outside in [false, true] {
        // Gamma (block 2) joined to Beta: the write on Gamma by its id is refused as deleted.
        for write in [
            json!({ "command": "format.set", "params": { "props": { "italic": true } } }),
            json!({ "command": "paragraph.set", "params": { "props": { "align": "center" } } }),
        ] {
            let f = Fixture::new(Guard::Premise);
            let gamma = f.blocks().await[2].0.clone();
            let basis = f.basis().await;
            others(&f, outside, &[range(2, 0, 0), ("text.backspace", json!({}))]).await;
            assert_eq!(body_texts(&mut f.disk())[1], "Beta three fourGamma five six");
            let before = std::fs::read(f.root.join(FILE)).unwrap();
            let mut step = write.clone();
            step["on"] = json!([gamma]);
            let error = f.run(Some(basis), json!([step])).await.unwrap_err();
            assert_eq!(error["error"]["code"], "conflict", "{error}");
            assert_eq!(reasons(&error), ["deleted"], "outside {outside}: {error}");
            assert_eq!(std::fs::read(f.root.join(FILE)).unwrap(), before, "a refused write changes nothing");
            f.close().await;
        }
        // Gamma still shown, some of its words made bold: the italic write is refused as changed.
        let f = Fixture::new(Guard::Premise);
        let gamma = f.blocks().await[2].0.clone();
        let basis = f.basis().await;
        others(&f, outside, &[range(2, 6, 10), ("format.bold", json!({}))]).await;
        let error =
            f.run(Some(basis), json!([{ "command": "format.set", "params": { "props": { "italic": true } }, "on": [gamma] }])).await.unwrap_err();
        assert_eq!(reasons(&error), ["changed"], "outside {outside}: {error}");
        f.close().await;
    }
}
