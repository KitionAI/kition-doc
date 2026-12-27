//! The parameters of this kit's commands that name files or folders on disk (KHP A28), declared
//! as typed files in the commands' schemas (`kition_kit::files`): a host lends them, and a
//! headless kit keeps those commands from agents (the host opens, saves and exports documents).
//!
//! A document the kit serves is hosted ([`hosted`]): its engine session reaches files only
//! through the host (`kition_doc_engine::Session::for_host`), and starts no program. The kit's own
//! check ([`refuse_for_agent`]) keeps the commands that name files or start programs from anyone
//! but a person however the call arrives: directly, as a step of the object model's
//! `model.batch` or as a repeat (`edit.repeat`): the engine asks it before every command it runs.

use std::sync::atomic::{AtomicBool, Ordering};

use kition_doc_engine::Session;
use kition_doc_engine::disk::HostFiles;
use kition_doc_engine::doc::Document;
use kition_doc_engine::opened::Opened;
use kition_kit::files::FileParam;

/// Every file or folder parameter of the kit's commands.
pub const FILES: &[FileParam] = &[
    FileParam::read("mailMerge.editRecipients", "path", &["csv"]),
    FileParam::read("image.insert", "path", &[]),
    FileParam::write("file.save", "path", &[]),
    FileParam::read("mailMerge.recipients", "path", &[]),
    FileParam::create("mailMerge.finish", "path", &[]),
    FileParam::read("image.change", "path", &[]),
    FileParam::read("file.compare", "path", &[]),
    FileParam::read("file.combine", "path", &[]),
    FileParam::read("text.insertFromFile", "path", &[]),
    FileParam::read("file.open", "path", &[]),
    FileParam::create("file.saveAs", "path", &[]),
    FileParam::read("object.insert", "path", &[]),
];

/// Commands that name no file but start a program (Read Aloud's speech program): a hosted kit
/// refuses them, a served one does not list them, and the manifest's `agent.exclude` lists them
/// too, for the hosts that read it (KHP A45).
pub const AGENT_EXCLUDED: &[&str] = &["readAloud.open", "readAloud.playPause"];

/// Refuses `command` for anyone but a person (KHP A29, A45, A48): it names files or folders by
/// path or starts a program, and this kit works only on its workspace's files, through its host.
pub fn refuse_for_agent(command: &str) -> Result<(), String> {
    let names_files = FILES.iter().any(|file| file.command == command);
    if names_files || AGENT_EXCLUDED.contains(&command) {
        return Err(format!(
            "`{command}` reaches files by path or starts a program, and this kit works only on files of its workspace, through its \
             host: it is not available to the agent. The host opens, saves and exports the document (`file.export` answers PDF, \
             PNG or a Word document as data); a picture is drawing.insert {{\"kind\": \"picture\", \"picture\": {{\"path\"}}}} (a file of the \
             workspace), a mail merge list is data (`mailMerge.recipients {{\"rows\"}}`)"
        ));
    }
    Ok(())
}

/// Whether this process serves its documents for a host ([`serve_hosted`]).
static SERVED: AtomicBool = AtomicBool::new(false);

/// From now on, every document this process makes is hosted: its host owns every file (KHP A29,
/// A45, section 10.6), and the process draws with the fonts the kit brings and its host lends, never
/// those of the machine's font folders. `kition-doc` calls it before it serves anything. (In the page,
/// documents are always hosted.)
pub fn serve_hosted() {
    SERVED.store(true, Ordering::Relaxed);
    kition_doc_fonts::fonts_from_package();
}

/// Whether a host owns every file of the documents this process makes: in the page, and once
/// [`serve_hosted`] ran.
pub fn hosted() -> bool {
    cfg!(target_arch = "wasm32") || served()
}

/// Whether this native process serves its documents for a host ([`serve_hosted`]).
pub(crate) fn served() -> bool {
    SERVED.load(Ordering::Relaxed)
}

/// The files a hosted session reads: what the host lends (`kition_kit::host`).
const HOST_FILES: HostFiles = HostFiles { size: kition_kit::host::size, read: kition_kit::host::read };

/// `doc` as its save would read back, when served for a host's agents: what a
/// `.docx` reader keeps that the writer does not write (a paragraph mark's link to a bookmark the
/// file lacks) is dropped, and what the writer adds (an
/// empty note for a note reference whose note the file lacks, ids for paragraphs without one)
/// is there, so the document in memory is the one its next save holds and a reread of that save
/// finds nothing the agent was not told. Kept as it was when the round trip fails. With `file`, the
/// file it was read from, for the document it answers.
pub(crate) fn as_saved(name: &str, mut doc: Document, mut file: Opened) -> (Document, Opened) {
    let docx = name.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("docx"));
    if !served() || !docx {
        return (doc, file);
    }
    doc.ensure_tool_ids();
    // Twice: what the first save adds (an empty note) reads back as the writer then keeps it.
    for _ in 0..2 {
        match file.reread(&doc) {
            Ok(saved) => (doc, file) = saved,
            Err(_) => break,
        }
    }
    (doc, file)
}

/// The engine session of a document the kit makes: for the host when [`hosted`], and keeping the
/// commands [`refuse_for_agent`] names from anyone but a person.
pub(crate) fn session(mut doc: Document) -> Session {
    // Every paragraph and table row has its stable tool id from the start.
    doc.ensure_tool_ids();
    let mut session = if hosted() { Session::for_host(doc, HOST_FILES) } else { Session::new(doc) };
    session.agent_gate = Some(refuse_for_agent);
    session.stable_ids = true;
    // Served for a host's agents, an edit carries its save stamp in its receipt.
    session.stamp_edits = served();
    session
}

#[cfg(test)]
mod tests {
    use kition_doc_engine::kdm_model::kition_kit::kdm::OriginKind;
    use kition_kit::KitDocument;

    use super::*;

    /// The manifest keeps from agents (`agent.editorOnly`, with nothing instead) what the kit
    /// refuses them although it names no file; the kit refuses agents every command that names a
    /// file, and not the rest.
    #[test]
    fn the_manifest_excludes_what_the_kit_refuses_agents() {
        let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap_or_default();
        // The manifest keeps them from agents as the editor's commands, with no command instead.
        for command in AGENT_EXCLUDED {
            let instead = manifest["agent"]["editorOnly"][*command].as_str().unwrap_or_default();
            assert!(instead.starts_with("nothing"), "{command}: {instead}");
        }
        for command in AGENT_EXCLUDED.iter().chain(&["file.save", "file.saveAs", "image.insert", "mailMerge.recipients", "file.open"]) {
            assert!(refuse_for_agent(command).is_err(), "{command}");
        }
        for command in ["text.insert", "edit.repeat", "file.export", "readAloud.stop"] {
            assert!(refuse_for_agent(command).is_ok(), "{command}");
        }
        let refused = refuse_for_agent("file.save").err().unwrap_or_default();
        assert!(refused.contains("workspace") && refused.contains("file.export"), "{refused}");
    }

    /// Every step an agent runs passes the gate: directly and as the repeat of a person's command.
    #[test]
    fn every_step_an_agent_runs_passes_the_gate() {
        let dir = std::env::temp_dir().join(format!("kition-doc-gate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("{error}"));
        let target = dir.join("made.docx").to_string_lossy().into_owned();
        let notes = dir.join("notes.txt");
        std::fs::write(&notes, "Lent").unwrap_or_else(|error| panic!("{error}"));
        let mut doc = crate::DocDocument::create("Untitled.docx", 64, 64).unwrap_or_else(|error| panic!("{error}"));
        let agent = kition_doc_engine::Origin::agent("agent:test");
        assert!(doc.execute_as("file.saveAs", serde_json::json!({ "path": target }), &agent).is_err());
        assert!(!std::path::Path::new(&target).exists(), "the agent's save wrote nothing");
        // A person may save (here, with no host, on the file system).
        doc.execute("file.saveAs", serde_json::json!({ "path": target })).unwrap_or_else(|error| panic!("{error}"));
        assert!(std::path::Path::new(&target).is_file());
        // A person's command that names a file, repeated by an agent, is gated.
        doc.execute("text.insertFromFile", serde_json::json!({ "path": notes.to_string_lossy() })).unwrap_or_else(|error| panic!("{error}"));
        assert!(doc.execute_as("edit.repeat", serde_json::json!({}), &agent).is_err(), "a person's command repeated by an agent is gated");
        for kind in [OriginKind::Agent, OriginKind::Extension, OriginKind::System] {
            let origin = kition_doc_engine::Origin::new(kind, "test");
            assert!(doc.execute_as("readAloud.open", serde_json::json!({}), &origin).is_err(), "{kind:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Parameters whose names read like files but are not: ids, property paths, folders of the
    /// kit's own panels, in-memory data.
    const NOT_FILES: &[(&str, &str)] = &[("file.paragraph", "path"), ("paragraph.dialog", "path"), ("drawing.erase", "path")];

    #[test]
    fn every_file_parameter_is_declared() {
        let doc = crate::DocDocument::create("Untitled.docx", 64, 64).unwrap_or_else(|error| panic!("{error}"));
        let problems = kition_kit::files::check(&doc.commands(), FILES, NOT_FILES);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    /// An agent names a picture's file by its workspace path (KHP A29), which its host turns into
    /// the document's; the host knows it by the schema.
    #[test]
    fn the_file_of_an_inserted_picture_is_declared() {
        let doc = crate::DocDocument::create("Untitled.docx", 64, 64).unwrap_or_else(|error| panic!("{error}"));
        for commands in [doc.commands(), doc.agent_commands()] {
            let insert = commands.iter().find(|command| command.id == "drawing.insert").and_then(|command| command.schema.as_ref());
            let path = insert.map(|schema| schema["picture"]["properties"]["path"].clone()).unwrap_or_default();
            assert!(kition_kit::schema::names_file(&path) && path["access"] == "read", "{path}");
        }
    }
}
