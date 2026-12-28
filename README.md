<div align="center">

# Kition Doc

**Kition Doc: a word processor for .docx files, for people and AI agents**

Styles and lists · Tables · Headers and footers · Columns and page setup · Agent tools with checks · Embeds in your app

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-5645d4)](LICENSE)
[![npm: @kition/sdk/embed](https://img.shields.io/npm/v/@kition/sdk?label=%40kition%2Fsdk&color=5645d4)](https://www.npmjs.com/package/@kition/sdk)
[![KHP 202612](https://img.shields.io/badge/KHP-202612-5645d4)](https://github.com/kitharness/kitharness)
[![Engine: Rust](https://img.shields.io/badge/engine-Rust%20%2B%20WebAssembly-5645d4)](bindings/wasm)

[Use it in Kition](https://kition.ai) · [Embed it](#embed-it-in-your-app) · [Give it to your agent](#give-it-to-your-agent) · [Showcase](https://github.com/KitionAI/kition-showcase/tree/main/doc) · [Developer docs](https://developer.kition.ai) · [KHP](https://github.com/kitharness/kitharness)

</div>

A report is more than its words. It has styles, numbered lists, tables, headers and a page setup,
and many tools that open a `.docx` keep only part of that. Headings come back as bold text, a
table loses its widths, and the header is gone. An AI agent has it worse: it sees zipped XML, or
plain text that cannot hold a style.

Kition Doc is a word processor built around the `.docx` file. You work on pages, with a ribbon,
a styles gallery and real tables. An AI agent works on the same file through tools that run the
same engine and the same commands. It reads the paragraphs and tables, makes its change, and asks
the kit's check what still needs fixing.

<img src="assets/readme/hero.png" alt="The Doc editor on a magazine feature: a large serif headline, an italic standfirst, a drop cap, two justified columns and a red pull quote." width="100%" />

## What it does

### Why Doc

- **Your `.docx` stays a `.docx`.** Open it, edit it, save it back in the same format. Styles,
  lists, tables, headers and footers and page setup have round-trip tests across save and reopen.
- **Everything a long document needs.** Styles from a gallery, bullets and multilevel numbering,
  tables with merged cells and sorting, sections with columns, breaks and hyphenation.
- **See the pages you will print.** Doc lays the document out page by page, with margins,
  headers, footers and page numbers. Show the full ribbon, or the menus alone.
- **An agent works on the same file.** It reads the document's blocks, runs the commands the
  ribbon runs, and fixes what the check reports. Its edits can go to a draft that you review and
  merge.
- **Your files stay where they are.** Doc reads and writes only the files its host gives it, and
  starts no other program.
- **Open source, in Rust.** Apache-2.0, engine and editor. The engine is compiled to WebAssembly
  and runs in a Web Worker, off your page's main thread.

### See it

<table>
<tr>
<td width="50%"><img src="assets/readme/styles.png" alt="A quarterly report in the Doc editor: a heading is selected and the Styles gallery marks it as Heading 1." /><br /><b>Styles</b>: titles, headings and quotes are styles, so every heading in a document looks alike. Pick one from the gallery.</td>
<td width="50%"><img src="assets/readme/table.png" alt="A results table with a navy header row, the first cell of one row selected, and the Table Layout tab open above it." /><br /><b>Tables</b>: insert and delete rows and columns, merge and split cells, and size them from the Table Layout tab.</td>
</tr>
<tr>
<td width="50%"><img src="assets/readme/header.png" alt="The report's header line selected on the page, with the Header &amp; Footer tab open: different first page, odd and even pages, next and previous section." /><br /><b>Headers and footers</b>: edit them on the page, and add page numbers from the Insert tab.</td>
<td width="50%"><img src="assets/readme/columns.png" alt="The magazine feature with the Layout tab open and its Columns menu showing One, Two, Three, Left and Right." /><br /><b>Columns and page setup</b>: margins, paper size, orientation, columns, breaks and hyphenation, from the Layout tab.</td>
</tr>
</table>

### Made with Doc

<table>
<tr>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/doc/charity-impact-report"><img src="assets/readme/made-1.png" alt="A one-page charity impact report with a drop cap, three headline figures and a doughnut chart." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/doc/project-proposal"><img src="assets/readme/made-2.png" alt="The full-page green cover of a community solar garden project proposal." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/doc/kelp-research-paper"><img src="assets/readme/made-3.png" alt="A two-column research paper on kelp canopy recovery with a full-width abstract, a numbered equation and a results table." /></a></td>
<td width="25%"><a href="https://github.com/KitionAI/kition-showcase/tree/main/doc/recipe-card"><img src="assets/readme/made-4.png" alt="A recipe card on a tinted page, with ingredients in a narrow column and numbered method steps beside them." /></a></td>
</tr>
</table>

Every sample is built with Doc's own commands. [See all of them](https://github.com/KitionAI/kition-showcase/tree/main/doc).

### Formats

| Opens | Creates | Exports |
| --- | --- | --- |
| `.docx`, `.kdoc`, `.dotx`, `.dotm` (edits and saves them; a new document from a `.dotx` or `.dotm` is a `.docx`); `.html`, `.htm` (to read) | `.docx`, `.kdoc` | `.pdf`, `.png`, `.docx` |

## Quick start

### Use it in Kition

In Kition, a `.docx` file opens in this editor. Kition's agent edits the same file with the kit's
`doc_*` tools. [Download Kition](https://github.com/KitionAI/kition/releases/latest).

### Embed it in your app

Doc's editor is a static package you host yourself, mounted into your page with
[`@kition/sdk/embed`](https://www.npmjs.com/package/@kition/sdk). You keep the files and the users;
the editor reads and writes through the functions you give it.

1. Get the editor package from npm, `@kition/doc` (`npm pack @kition/doc`), and
   serve its `doc-ui/` folder as static files on its own origin, with the headers in the
   [embed reference](https://github.com/KitionAI/kition-sdk/blob/main/docs/platform/reference/embed.md).
2. Install the SDK and mount the editor:

```sh
npm install @kition/sdk
```

```ts
import { KitionEmbed } from '@kition/sdk/embed'

const editor = await KitionEmbed.mount(document.getElementById('doc')!, {
  kit: { id: 'kit.doc', url: 'https://kits.example.com/doc-ui/' }, // the package you host
  file: { id: 'q3-report', name: 'Q3 report.docx' },
  storage: {
    read: async (id) => api.read(id),                    // { bytes, version }
    write: async (id, bytes, { expectedVersion }) =>     // refuse a stale version
      api.write(id, bytes, expectedVersion),             // { version }
  },
})
```

Every save carries the version it read, so an edit made elsewhere is never written over. Identity
and permissions, co-editing, and an agent's draft reviewed in your page are in the
[embed guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/embed.md).

### Give it to your agent

The engine also runs headless, and `kition`, the Kition SDK's command line, serves it as MCP tools
(`doc_inspect`, `doc_run`, `doc_check`, …) on a folder of documents, for any MCP client. Nothing is
compiled: you need neither Rust nor the Kition app. Install `kition`, then connect your agent in the
folder:

```sh
npm install -g @kition/cli        # Node.js 20 or later; gives the kition command
kition agent add claude           # or codex, cursor: registers kition's MCP server
```

Without installing it:
`claude mcp add kition -- npx -y @kition/cli mcp --workspace "$PWD"`. Without Node.js, install
`kition` with `curl -fsSL https://unpkg.com/@kition/cli/dist/install.sh | sh`
(Windows: `irm https://unpkg.com/@kition/cli/dist/install.ps1 | iex`)
and run the same `kition agent add`.

`kition` holds no kit. The first time the agent opens a `.docx` file, through the `kit_inspect` tool
the server offers until Doc is installed, `kition` downloads Doc's headless executable into
`~/.kition/kits` and the doc tools appear. `kition kit install doc` downloads it ahead of time, and
`kition kit upgrade` moves it to the newest version. Claude Desktop, Cursor, Codex and the other
commands are in the SDK's
[agent guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/agent.md#connect-your-agent)
and [`kition` guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/cli.md). To run a
build of your own (working on the kit itself), see
[docs/development.md](docs/development.md#the-headless-kit-for-an-agent).

A real session on a copy of the showcase's quarterly report, abridged:

```text
> doc_inspect {"path":"report.docx","preview":false}
Opened `report.docx`: 692 × 1688
{…,"content":{"paragraphs":[{"id":"para:1F3542F4","index":0,"kind":"paragraph","style":"Title","text":"Third Quarter Report 2026"}, …
  {"id":"para:1ED1550A","index":16,"kind":"paragraph","style":"ListParagraph","text":"The board is asked to approve a third new store, in Castlewick, for opening in spring 2027."}],"total":17},
 "details":{…,"words":271},…,"revision":"yps1",…}

> doc_run {"path":"report.docx","basis":"yps1","steps":[
    {"command":"format.set","on":[{"para":"para:1ED1550A","start":22,"end":47}],"params":{"props":{"bold":true}}}]}
Ran 1 commands on `report.docx` (saved): 692 × 1688 Changes: objects 2 changed.
{…,"revision":"yps2","saved":true}

> doc_check {"path":"report.docx"}
Checked `report.docx`: no errors, no warnings, 3 notes.
{"diagnostics":[{"code":"doc.missing-alt-text","fix":{"command":"image.altText","params":{"ids":["shape:1"]}},
  "message":"A picture or chart has no alternative text: screen readers cannot describe it.",
  "severity":"info","target":{"objectId":"shape:1","part":"page:1"}}, …]}

> doc_run {"path":"report.docx","basis":"yps2","steps":[{"command":"image.altText",
    "params":{"ids":["shape:1"],"text":"Column chart of monthly revenue in 2025 and 2026, January to September; 2026 is higher every month."}}]}
Ran 1 commands on `report.docx` (saved): 692 × 1688 Changes: objects 2 changed; 0 new diagnostic(s), 1 resolved.
```

The agent bolded "approve a third new store" (characters 22 to 47 of the last paragraph), then gave
the revenue chart, `shape:1`, the alternative text the check asked for. The two notes left say that
two of the report's fonts are drawn with substitutes on this machine. The agent's guide is
[agent/guide.md](agent/guide.md).

## Maturity

Version 0.2.2026122821 · KHP 202612, conformance level `agent-ready`.

| Works today | Partly there | Not yet |
| --- | --- | --- |
| Typing, character and paragraph formatting<br />Styles, bullets and multilevel lists<br />Tables: rows, columns, merge and split, sorting<br />Headers, footers, page numbers and page setup<br />Agent tools that read, edit, check and fix, with drafts | Comments and tracked changes<br />Form fields (content controls): an agent fills, adds and edits them, saved in the `.docx`; no panel for them in the editor yet<br />Export to PDF and PNG; printing<br />Pictures, shapes, charts and equations<br />Table of contents, footnotes and citations<br />East Asian layout: line grids, punctuation compression, Chinese numbering | Laying out smart graphics (they show their stored drawing)<br />Shadow, glow, reflection and 3-D effects on text<br />Recolor, duotone and artistic effects on pictures |

Known gaps: [docs/gaps.md](docs/gaps.md). What's next: [docs/roadmap.md](docs/roadmap.md).

## Build and contribute

Build and test instructions are in [docs/development.md](docs/development.md). Read
[CONTRIBUTING.md](.github/CONTRIBUTING.md) before opening a pull request, and ask questions in
[Discussions](https://github.com/KitionAI/kition/discussions) or on [Discord](https://discord.gg/xKu4UZp3q8).

<!-- kition-family:begin (generated by kition-base from templates/community/repositories.json, its family; edit the data there, not this text) -->
## The Kition family

Kition is the open pro suite for AI: 16 kits, editors that people and AI agents use on the same files, and the products around them ([all repositories](https://github.com/KitionAI)).

| Product | What it is | Links |
| --- | --- | --- |
| Kition Desktop | The open pro suite for AI: 16 editors and an agent in one desktop app | [GitHub](https://github.com/KitionAI/kition) · [kition.ai](https://kition.ai) |
| Kition Showcase | Sample files for every kit | [GitHub](https://github.com/KitionAI/kition-showcase) · [kition.ai/showcase](https://kition.ai/showcase) |
| Kition SDK | Put Kition's editors in your product, and give the same files to your AI agent | [GitHub](https://github.com/KitionAI/kition-sdk) · [developer.kition.ai](https://developer.kition.ai) |
| `kition` command line | Install kits on demand and run them for your agent: `npx @kition/cli` | [developer.kition.ai](https://developer.kition.ai) · [Guide](https://github.com/KitionAI/kition-sdk/blob/main/docs/sdk/cli.md) |
| Kition One | A self-hosted team workspace built on Kition's kits, with real-time co-editing; in development | [one.kition.ai](https://one.kition.ai) |
| Kit Harness Protocol (KHP) | The open protocol by which an AI agent uses a kit | [GitHub](https://github.com/kitharness/kitharness) · [kitharness.org](https://kitharness.org) |
| Kition Base | What Kition's kits are built on: the engine contract, the data model, the protocols and the editor | [GitHub](https://github.com/KitionPkg/kition-base) |
| Kition Tessera | The design system for kits | [GitHub](https://github.com/KitionAI/kition-tessera) · [tessera.kition.ai](https://tessera.kition.ai) |
| Kition Universe | A 3D map of the kits and what they make | [GitHub](https://github.com/KitionAI/kition-universe) · [universe.kition.ai](https://universe.kition.ai) |
| Kition Resources | The open fonts and the recordings of instruments the editors use | [GitHub](https://github.com/KitionAI/kition-resources) |

| Product line | Kits |
| --- | --- |
| Office | [Note](https://github.com/KitionAI/kition-note) · [Table](https://github.com/KitionAI/kition-table) · [Board](https://github.com/KitionAI/kition-board) · **Doc** · [Sheet](https://github.com/KitionAI/kition-sheet) · [Slide](https://github.com/KitionAI/kition-slide) · [PDF](https://github.com/KitionAI/kition-pdf) · [HTML](https://github.com/KitionAI/kition-html) |
| Design | [Photo](https://github.com/KitionAI/kition-photo) · [Vector](https://github.com/KitionAI/kition-vector) · [Layout](https://github.com/KitionAI/kition-layout) · [Design](https://github.com/KitionAI/kition-design) |
| Media | [Film](https://github.com/KitionAI/kition-film) · [Motion](https://github.com/KitionAI/kition-motion) |
| Engineering | [CAD](https://github.com/KitionAI/kition-cad) · [Scene](https://github.com/KitionAI/kition-scene) |
<!-- kition-family:end -->

## License

Apache-2.0 ([LICENSE](LICENSE)). Third-party licenses and notices are listed in [NOTICE](NOTICE)
and [docs/attribution.md](docs/attribution.md).

Portions of this kit are derived from a project dual-licensed under MIT or Apache-2.0, used here under the MIT License and credited in [NOTICE](NOTICE).
