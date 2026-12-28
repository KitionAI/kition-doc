//! What each command does, what each read command answers, and the parameter types the notation
//! cannot say (KHP A1/A5): `commands.json`, one entry per command id, merged into
//! [`KitCommand`]s after they are built. Checked by `kition_kit::testing::check_commands` in
//! `tests/commands.rs`.

use std::collections::HashMap;
use std::sync::OnceLock;

use kition_kit::KitCommand;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Entry {
    description: String,
    #[serde(default)]
    output: Option<Value>,
    /// Parameter schema nodes that replace the notation's, by parameter name.
    #[serde(default)]
    params: HashMap<String, Value>,
}

fn table() -> &'static HashMap<String, Entry> {
    static TABLE: OnceLock<HashMap<String, Entry>> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(include_str!("commands.json")).unwrap_or_default())
}

/// Read commands an agent is offered that answer nothing, and why.
pub const NO_OUTPUT: &[(&str, &str)] = &[];

/// Fills each command's description, output schema, and typed parameters from the table.
pub fn describe(commands: &mut [KitCommand]) {
    let table = table();
    for command in commands.iter_mut() {
        let Some(entry) = table.get(&command.id) else { continue };
        command.description.clone_from(&entry.description);
        if entry.output.is_some() {
            command.output_schema.clone_from(&entry.output);
        }
        if let Some(Value::Object(schema)) = command.schema.as_mut() {
            for (name, node) in &entry.params {
                schema.insert(name.clone(), node.clone());
            }
        }
    }
    // The commands on the selected object also take it by its id.
    for command in commands.iter_mut().filter(|command| kition_doc_engine::cmd::objects::TAKES_IDS.contains(&command.id.as_str())) {
        let ids = serde_json::json!({
            "type": "array",
            "items": { "type": "string" },
            "description": "the objects to act on, by the ids drawing.describe lists (as drawing.* take them); without it, the selected object"
        });
        match command.schema.as_mut() {
            Some(Value::Object(schema)) => {
                schema.insert("ids".to_owned(), ids);
            }
            Some(_) => {}
            None => command.schema = Some(serde_json::json!({ "ids": ids })),
        }
    }
}

/// The tool names a paragraph by id. The editor uses its position in the body.
pub fn paragraph_insert(commands: &mut [KitCommand]) {
    if let Some(insert) = commands.iter_mut().find(|c| c.id == "paragraph.insert") {
        insert.params = Some(
            r#"{"after"?: string, "before"?: string, "text": string} (give a body paragraph id such as para:1A2B3C4D in after or before)"#.into(),
        );
    }
}
