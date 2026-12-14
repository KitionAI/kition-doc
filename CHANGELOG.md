# Changelog

## Unreleased

- A host can opt in to keeping review threads outside the document. Readers and editors
  can follow markers and start a discussion on selected text when permitted. Host discussions
  do not travel with the saved `.docx`. Existing Word comments remain readable. Without
  explicit opt-in, comments still belong to the file.
- In read-only sessions, Backspace in the text input no longer navigates away from the
  document in WebKit. This applies to every host.
- `comment.anchor` and `comment.locate` accept `space: "document"` for ranges that survive a new
  replica. The first ID names the body or a document part. Long selections include a digest
  so the entire range can be verified. A moved quote must have a unique match in the same story.
- `kit.json` adds `extras.protectFileComments` to make file comments read-only for the session.
- The manifest declares KHP 202612. The document format is unchanged.

## 0.2.2

- The editor uses Kition SDK 0.2.2. Agents use the same commands and data types in the editor and in headless sessions.

## 0.2.0

- Version 0.2.0: Kition's vocabulary unification is an incompatible change, so every Kition
  package moves from 0.1.x to 0.2.0 together. Protocol and format versions stay 1.

## 0.1.0

First public version.
