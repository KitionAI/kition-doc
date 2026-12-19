//! What Kition keeps of a `.docx`'s comments that OOXML has no place for (where a comment mentions
//! someone, what a thread suggests): a custom XML part of Kition's own, `customXml/item<N>.xml`
//! holding `<kition xmlns="urn:kition:doc:1"><comments><comment paraId="…"><mention name="…"
//! start="…" length="…"/><suggest text="…" quote="…" outcome="…"/></comment></comments></kition>`
//! (a comment named by the `w14:paraId` of its last paragraph, as `commentsExtended` names it),
//! with its properties part (`itemProps<N>.xml`, a fixed `ds:itemID`), related from the main
//! document by a `customXml` relationship. This is where OOXML keeps a program's own data: it is
//! not shown, and other programs keep it when they save.
//!
//! The file carries no Kition identity and no user ids (document-data A1, KitCommon CM-C13): a
//! mention is written by its name only, and read back with its name as its person, until the
//! document's comments part gives back the person's id. A `<docId>` or a mention's `person` an
//! older file holds is not read.

use crate::package::{Package, rel_is};
use crate::xml::esc;

/// The namespace of Kition's part.
pub(crate) const NAMESPACE: &str = "urn:kition:doc:1";
/// The `customXml` relationship type.
pub(crate) const CUSTOM_XML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
/// The `customXmlProps` relationship type.
pub(crate) const CUSTOM_XML_PROPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXmlProps";
/// The content type of a custom XML properties part.
pub(crate) const CT_ITEM_PROPS: &str = "application/vnd.openxmlformats-officedocument.customXmlProperties+xml";
/// The fixed `ds:itemID` of Kition's part.
const ITEM_ID: &str = "{6B1F2C9E-5D3A-4C47-9E0B-4B697469306E}";

/// Most mentions read for one comment.
const MAX_MENTIONS: usize = 256;

/// Kition's part holding, for each comment by its paragraph id, where it mentions someone (by name)
/// and what it suggests.
pub(crate) fn part_xml(comments: &[(&str, &kition_doc_doc::Comment)]) -> Vec<u8> {
    let mut out = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}<kition xmlns="{NAMESPACE}">"#, "\n");
    let comments: Vec<_> = comments.iter().filter(|(_, c)| !c.mentions.is_empty() || c.suggest.is_some()).collect();
    if !comments.is_empty() {
        out.push_str("<comments>");
        for (para_id, c) in comments {
            out.push_str(&format!(r#"<comment paraId="{}">"#, esc(para_id)));
            for m in &c.mentions {
                out.push_str(&format!(r#"<mention name="{}" start="{}" length="{}"/>"#, esc(&m.name), m.start, m.length));
            }
            if let Some(suggest) = &c.suggest {
                out.push_str(&format!(r#"<suggest text="{}" quote="{}""#, esc(&suggest.text), esc(&suggest.quote)));
                if !suggest.outcome.is_empty() {
                    out.push_str(&format!(r#" outcome="{}""#, esc(&suggest.outcome)));
                }
                out.push_str("/>");
            }
            out.push_str("</comment>");
        }
        out.push_str("</comments>");
    }
    out.push_str("</kition>");
    out.into_bytes()
}

/// What Kition's part keeps of one comment: its paragraph id, who it mentions, what it suggests.
pub(crate) type CommentExtra = (String, Vec<kition_doc_doc::Mention>, Option<kition_doc_doc::Suggestion>);

/// What Kition's part `bytes` keeps of comments (nothing when they are not Kition's part).
pub(crate) fn read_comments(bytes: &[u8]) -> Vec<CommentExtra> {
    let Ok(root) = crate::xml::parse(bytes) else { return Vec::new() };
    if root.name != "kdoc:kition" {
        return Vec::new();
    }
    let number = |e: &crate::xml::El, name: &str| e.attr(name).and_then(|v| v.trim().parse::<u32>().ok());
    root.children("kdoc:comments")
        .flat_map(|list| list.children("kdoc:comment"))
        .filter_map(|c| {
            let para_id = c.attr("paraId")?.to_owned();
            let mentions = c
                .children("kdoc:mention")
                .take(MAX_MENTIONS)
                .filter_map(|m| {
                    let name = m.attr("name")?.to_owned();
                    // The file holds no user id: the name stands for the person until the comments
                    // part gives the id back.
                    Some(kition_doc_doc::Mention { person: name.clone(), name, start: number(m, "start")?, length: number(m, "length")? })
                })
                .collect();
            let suggest = c.child("kdoc:suggest").map(|e| kition_doc_doc::Suggestion {
                text: e.attr("text").unwrap_or("").to_owned(),
                quote: e.attr("quote").unwrap_or("").to_owned(),
                outcome: e.attr("outcome").filter(|o| matches!(*o, "accepted" | "rejected")).unwrap_or("").to_owned(),
            });
            Some((para_id, mentions, suggest))
        })
        .collect()
}

/// Kition's part in `pkg` (the main document's `customXml` relationship whose target is Kition's
/// part), its part name and bytes.
pub(crate) fn find_own<'p>(pkg: &'p Package, main_rels: &crate::package::Rels) -> Option<(String, &'p [u8])> {
    main_rels.list.iter().filter(|r| !r.external && rel_is(&r.kind, CUSTOM_XML)).find_map(|r| {
        let bytes = pkg.get(&r.target)?;
        crate::xml::parse(bytes).ok().filter(|root| root.name == "kdoc:kition").map(|_| (r.target.clone(), bytes))
    })
}

/// Kition's part's properties part.
pub(crate) fn props_xml() -> Vec<u8> {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>{}<ds:datastoreItem ds:itemID="{ITEM_ID}" xmlns:ds="http://schemas.openxmlformats.org/officeDocument/2006/customXml"><ds:schemaRefs><ds:schemaRef ds:uri="{NAMESPACE}"/></ds:schemaRefs></ds:datastoreItem>"#,
        "\n"
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_round_trips_and_refuses_other_parts() {
        let comment = kition_doc_doc::Comment {
            mentions: vec![kition_doc_doc::Mention { person: "user:bo".into(), name: "Bo".into(), start: 0, length: 3 }],
            ..Default::default()
        };
        let part = part_xml(&[("1A2B3C4D", &comment)]);
        let text = String::from_utf8_lossy(&part);
        assert!(!text.contains("user:bo") && !text.contains("docId"), "no user id, no document id: {text}");
        let read = read_comments(&part);
        assert_eq!(read.len(), 1);
        assert_eq!((read[0].1[0].person.as_str(), read[0].1[0].name.as_str()), ("Bo", "Bo"), "the name stands for the person");
        let old = br#"<kition xmlns="urn:kition:doc:1"><docId>0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b</docId><comments><comment paraId="1"><mention person="user:bo" name="Bo" start="0" length="3"/></comment></comments></kition>"#;
        assert_eq!(read_comments(old)[0].1[0].person, "Bo", "an older file's user id is not read");
        assert!(read_comments(br#"<b:Sources xmlns:b="http://schemas.openxmlformats.org/officeDocument/2006/bibliography"/>"#).is_empty());
        assert!(read_comments(br#"<kition xmlns="urn:other"><comments><comment paraId="1"/></comments></kition>"#).is_empty(), "another namespace");
        assert!(crate::xml::parse(&props_xml()).is_ok());
    }
}
