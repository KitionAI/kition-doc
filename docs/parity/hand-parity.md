# Hand parity: what a person's mouse, keys and input method do

The editor in `web/` with the gestures in `bindings/wasm`, checked in the development host
(`web/dev.html`) by real mouse and key events in Chromium and WebKit (`web/tests/hand/`). A real
trackpad, a real input method and copying between real applications are for a person to confirm.

This document is the yardstick for how Kition Doc answers a person's hand: clicks, drags, keys,
the input method, the clipboard, menus and dialogs. [`typing-parity.md`](typing-parity.md) is the
yardstick for what the typing commands do to the text (Enter, Backspace, Tab, lists, AutoCorrect); [`parity-checklist.md`](parity-checklist.md) counts which catalog features
have an engine command, which says nothing about whether a person can reach them. Where the
person's hand and the command an agent runs would differ, this document says so and why.

## The target

The editor by hand is compared with WPS Writer for Mac and, where WPS has no answer, with Word for
Mac; where neither says, Kition Doc keeps its own behaviour.

## Eight places that differ from WPS, and why

1. **Option+Left / Right go a word, Option+Up / Down a paragraph, Option+Backspace deletes a word.**
   WPS moves one character and has no word key at all; every Mac text field and Word go by words.
   In Chinese the words are the browser's (`Intl.Segmenter`).
2. **Delete at the end of the paragraph before a table does not pull that paragraph into the first
   cell** (WPS does): it changes the table's content without showing it. Word keeps it apart.
3. **Cmd+L on a left-aligned paragraph keeps it left-aligned** (WPS makes it justified):
   `format.alignLeft` is one command for the agent, the ribbon and the key.
4. **"- " and "* " at a paragraph's start still become bullets** (WPS: no), as
   `typing-parity.md` pins.
5. **Find stays a bar under the ribbon**, not WPS's small window: it does not cover the text
   either. Its behaviour is WPS's (Ctrl+H for Replace, Enter for the next match, the match scrolled
   into view and selected, Escape leaving it selected and the keyboard in the text).
6. **The zoom's 100 % is a point drawn as one CSS pixel**, which is the size a document opens at,
   as in WPS; Word's 100 % is 4/3 CSS pixels per point.
7. **Cmd+wheel zooms**, by WPS's step (10 points a notch, as Ctrl+wheel). WPS scrolls with it.
8. **The selection is the theme's colour**, not WPS's grey; a selected picture has no tint.

## A person's keys that differ from the command an agent runs

The commands keep their declared behaviour (the agent contract in `bindings/wasm/tests/` pins
them); the person's key path in `bindings/wasm/src/lib.rs` does the person's behaviour first.

| Key | A person | The command an agent runs |
|---|---|---|
| Tab at a paragraph's start (no indent yet, not a list, not a cell) | first-line indent of two characters | `text.tab` inserts a tab character |
| Backspace at the start of the paragraph after a table | nothing | `text.backspace` steps into the last cell |
| Backspace just after an inline picture | selects the picture; the next deletes it | `text.backspace` deletes it |
| Cmd+A with the caret in a table | selects the table; again, everything | `edit.selectAll` selects the story |
| Any key that edits, in Read Mode | nothing | runs (Read Mode is the person's view) |

Not changed, waiting for a maintainer (the declarations pin the Word behaviour): Cmd+B with the caret
inside a word and nothing selected formats the word (WPS: only what is typed next); Shift+Tab
in a table puts the caret at the previous cell's start (WPS selects its text); Match Current
Formatting pastes as Keep Text Only (Word keeps bold, italic and underline).

## The behaviours, by area

"Done" means a real-input browser test in `web/tests/hand/` holds it; the file is named.

| Area | Behaviour | State | Test |
|---|---|---|---|
| Opening | The keyboard is in the text at once; the caret is drawn | done | `focus.mjs`, `first-ten-minutes.mjs` s01 |
| Click | Glyph middle splits; right of a line, margins and the grey go to the line's end | done | `first-ten-minutes.mjs` s03 |
| Selection bar | Left margin: line, paragraph (2), everything (3), drag by lines | done | `clicks.mjs` |
| Drag | By characters, no threshold; past an edge the view scrolls on a timer, faster further out | done | `edge-scroll.mjs` |
| Multi-click | Word with its space; Chinese by words; paragraph with its mark; drag after a double click by words | done | `clicks.mjs`, `chinese.mjs` |
| Cmd+click | The paragraph's text; on a link, opens it | done | `clicks.mjs`, `stories.mjs` |
| Option+drag, Cmd+drag | Column block; a second block | not done | — |
| Keys | Cmd+Left / Right line ends, Cmd+Up / Down paragraphs, Page Down a screen keeping the place, Cmd+Page Down the next page | done | `mac-keys.mjs`, `keys.mjs` |
| Following | The view scrolls just enough to show the caret; scrolling alone leaves it, typing brings it back; the zoom never changes by itself | done | `follow.mjs`, `zoom.mjs`, `timed-task.mjs` |
| Undo | A run of typing is one step (AutoCorrect apart); Tab between cells none; each paste, drag, Replace All one | done | `keys.mjs`, `first-ten-minutes.mjs` s12 |
| Clipboard | System clipboard both ways (text, HTML, pictures); Cmd+Shift+C / V formatting; paste options after a paste, a change of option one more step | done | `clipboard.mjs`, `floating.mjs` |
| Dragging text | Moves, dashed bar, stays selected, one step; Cmd copies | done | `drag-text.mjs` |
| Format keys | Cmd+B / I / U; Cmd+] and Cmd+[ by the size list | done | `mac-keys.mjs` |
| Dialogs | Cmd+D Font, Option+Cmd+P Paragraph, Cmd+K Link; Cmd+Option+M new comment | done | `dialogs.mjs` |
| Format painter | One click once, double click held, Escape; pressed while held; on the Classic ribbon's Home tab | done | `cursors.mjs`, `first-ten-minutes.mjs` s21 |
| Lists | Enter, empty Enter, Backspace in three steps, Tab and Shift+Tab, "1. " | done | `first-ten-minutes.mjs` s17 |
| Tables | Tab selects, last Tab adds a row; blocks of cells by dragging; rows from the margin, columns from above, the table from its handle; Backspace empties, Delete removes a whole table; column borders dragged with a dashed preview | done | `table-select.mjs`, `table-resize.mjs` |
| Pictures | Round handles and a turn handle; corners keep the ratio (Shift frees it), Cmd from the centre; inline pictures move in the text; Layout Options beside | done | `picture.mjs` |
| Header and footer | Double click in and out; Escape stays | done | `stories.mjs` |
| Find | Ctrl+H, Enter for the next, each key searching from where the search began, scrolled into view, Escape keeps the match | done | `keys.mjs`, `follow.mjs` |
| Right-click | Text, cell and picture menus; the selection kept, outside it the caret moves first | done | `context-menu.mjs` |
| Floating toolbar | Over a mouse selection only | done | `floating.mjs` |
| Input method | Composed in place, underlined; the candidates under the line; Enter and Escape the input method's; one step per commit | done (DevTools input method) | `ime.mjs` |
| Zoom | Ctrl / Cmd+wheel and − / + by 10 points; presets and a field on the percentage; Cmd+0, Cmd+= and Cmd+- are formatting keys | done | `zoom.mjs` |
| Context tabs | A table's tabs show without switching; a picture's tab switches and back | done | `table-select.mjs`, `picture.mjs` |
| Status bar | Page, words (selected / total), zoom | line and column not done | — |
| Navigation pane | The headings on the left; a press goes to one | View › Navigation Pane: the headings by level, the one the caret is under selected; closed until asked for; headings are not dragged to move their text | `web/tests/hand/navigation.mjs` |
| Ruler | Character ruler | not done (its button is off the ribbon) | — |

The whole first ten minutes of someone used to WPS or Word (30 things) is
`web/tests/hand/first-ten-minutes.mjs`, and the counted task (an empty document to a saved page
with a heading, a bold word, a list and a filled table; and a two-page variant) is
`web/tests/hand/timed-task.mjs`: 46 actions, never stuck. What is still missing is in
[`../gaps.md`](../gaps.md), "What the hand still misses".
