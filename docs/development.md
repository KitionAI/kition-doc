# Development

How to build Kition Doc from source, run its tests, take the README's pictures and publish the
kit's package. To use Doc, start with the [README](../README.md).

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/` | The engine (Rust), in groups: `kdm`, `engine`, `formats`, `render`, `support`; compiled to WebAssembly for the editor |
| `bindings/` | The engine's two outlets: `wasm` (the in-page editor's engine, behind Kition's `KitDocument` contract) and `headless` (the `kition-doc` program for Kition's agent and the `kition` command line) |
| `web/` | The kit's editor (React, on kition-sdk's `@kition/sdk/editor`) |
| `agent/` | The agent guide and checks (KHP) |
| `conformance/` | The sample documents the conformance checks open (KHP) |
| `kit.json` | The kit manifest (KHP) |
| `features.yaml`, `cases/` | The feature catalogue and its cases ([quality.md](quality.md)) |
| `docs/` | Documents: entry documents at the first level, parity documents in `docs/parity/` |
| `assets/` | Fonts and hyphenation data the engine ships with; `readme/`: the README's pictures |
| `tools/` | The repository's own tools: `tools/xtask` (`cargo xtask`) |

## The contract

`bindings/wasm` compiles the engine to WebAssembly on kition-sdk's `kition-kit` crate, and the
editor runs it in a Web Worker. The engine contract and the Kition platform rules live in
kition-sdk (`docs/platform/kits/engine.md`, `docs/platform/reference/ui-protocol.md`), the agent
protocol in KHP ([kitharness/kitharness](https://github.com/kitharness/kitharness)); they change
there, not here. `kition-doc-kit` keeps passing `kition_kit::testing::check_contract`, and
`kit.json` passes kition-sdk's `tools/check-manifest.mjs`.

## What comes from where

Nothing is read, disassembled or copied from another vendor's word processor: nothing inside its
application bundle (file names and listings only), no files it produced, and none of its wording
beyond feature names. File formats come from public specifications: ECMA-376 / ISO 29500
(OOXML), [MS-DOC], the published RTF specification and OASIS ODF 1.3. No GPL, AGPL or LGPL code
is copied. What may be added as an asset is in [attribution.md](attribution.md).

## Build and test

```sh
cargo test --workspace
cargo build --release -p kition-doc                    # the headless kit: target/release/kition-doc
cd web && pnpm install && pnpm engine && pnpm test:flow
```

`pnpm engine` builds `bindings/wasm` into `web/public/engine` and copies fonts from a
kition-fonts checkout next to this repository (or the one `KITION_FONTS_DIR` names). `pnpm dev`
serves `dev.html`, the editor in a development host; `web/package.json` lists the other browser
tests (`test:drawing`, `test:chart`, `test:modes`, `test:export`, …).

Shipped code never panics: each production crate root denies `unwrap`, `expect`, `panic!` and
the like outside tests ([architecture.md](architecture.md), Never crash).

On your machine, run only the fast checks: `cargo fmt --all -- --check`, `cargo check -p
<touched crates> --all-targets`, `cargo xtask wasm` and `pnpm typecheck` in `web/`. The check every
change passes is the kit's CI run on GitHub (`.github/workflows/ci.yml`): clippy, `cargo test
--workspace`, `cargo xtask ci` and every `test:*` script of `web/` ([quality.md](quality.md)); a
change is done when the CI run of HEAD passes and HEAD is on `origin/main`. `cargo xtask --help`
lists the other tasks (`layers`, `assets`, `parity`, `render-pages`, …).

### Rewrite the committed documents

The conformance documents (`conformance/*.docx`) are written by the kit's own code, so a change to
what the engine writes is followed by writing them again (from the repository root). Set
`KITION_REPRODUCIBLE_IDS` (a number, the seed) for the command: the document model then counts its
document id, actors and object ids from it, and two runs write the same bytes:

```sh
KITION_REPRODUCIBLE_IDS=1794182400 cargo run -p kition-doc-kit --example checks -- conformance
```

It writes `basic.kdoc` too, the same document in Kition Doc's own format (the manifest's first
format, which `khp check` opens); `-- conformance basic.kdoc` writes it alone from the
`basic.docx` already there.

The ids are counted per process, so a test that writes a document this way runs alone
(`KITION_REPRODUCIBLE_IDS=1794182400 cargo test -p kition-doc-kit --test <test> -- --test-threads=1`).
The editor's sample, `web/public/sample/Sample.docx`, is written by `web/scripts/sample.mjs` from a
WebAssembly build (`pnpm engine` first).

### Write the comment samples

`examples/comment-samples` of `kition-doc-kit` writes Kition Doc's own `.docx` for each comment
scenario (threads, replies, resolving, edits, deletions, ranges across paragraphs and tables, in
notes, headers and footers, pasted text, CJK, emoji, RTL and XML special characters, a long body,
2,000 threads, commenter and editor sessions), one file per scenario, for a conformance checker
to read. Each scenario runs through the engine's commands; every file is opened again and must
list the threads it listed before the save. With `--inputs`, it writes no scenario: every `.docx`
in the folder is opened, given a reply on its first thread and saved under its own name.

```sh
cargo run -p kition-doc-kit --example comment-samples -- <out-dir> [scenario ...]
cargo run -p kition-doc-kit --example comment-samples -- <out-dir> --inputs <folder>
```

`tests/comment_samples.rs` runs the scenarios in-process (case `doc.review.comments/sample-matrix`).

### The headless kit for an agent

`kition`, the Kition command line (`npm install -g @kition/cli`), serves `kition-doc` as MCP tools
(`doc_inspect`, `doc_run`, `doc_check`, …) on a folder of documents, for any MCP client; `--kit`
names a development build instead of the kit store's:

```sh
cargo build --release -p kition-doc
kition mcp --workspace <folder> --kit target/release/kition-doc
```

[agent/guide.md](../agent/guide.md) explains the tools, and [writing-format.md](writing-format.md)
lists every command.

### The editor's dependencies

By default `pnpm install` in `web/` installs kition-sdk's `@kition/sdk` and Kition Tessera's
`@kition/tessera` from npm, at the versions the committed `web/pnpm-lock.yaml` pins, so the editor
needs no other checkout. Until their first release on the `@kition` scope, `web/package.json` names
them as npm aliases of the rehearsal copies (`npm:@kitionstage/sdk@...`,
`npm:@kitionstage/tessera@...`), so the code already imports the final names. To develop against
local checkouts instead, clone `kition-sdk` and `kition-tessera` next to this repository (or set
`KITION_SDK` and `KITION_TESSERA`), run `pnpm install` in each and build the two packages
(`pnpm build` in kition-sdk's `packages/sdk` and kition-tessera's `packages`: their
exports point at the built `dist/`), then run `KITION_LINK=1 pnpm install` in `web/`:
`web/.pnpmfile.cjs` links them. The linked install rewrites `web/pnpm-lock.yaml`; do not commit a
lockfile changed that way.

## Take the README pictures

[`web/scripts/readme-shots.mjs`](../web/scripts/readme-shots.mjs) takes the editor pictures in
`assets/readme/` with kition-sdk's shared runner (`tools/readme-shots/` there): the development
host in Classic mode, light theme, English, 1440 × 900 at device scale 2, on the kition-showcase
samples `magazine-feature` and `quarterly-business-report`. It needs kition-sdk and
kition-showcase checkouts next to this repository (or `KITION_SDK` and `KITION_SHOWCASE`), the
engine in `web/public/` (`pnpm engine`), and no HTTP proxy set:

```sh
cd web
node scripts/readme-shots.mjs                 # every picture, or name some: hero table
cd ../assets/readme
pngquant --quality 70-90 --force --ext .png hero.png styles.png table.png header.png columns.png
```

Each picture stays under 400 KB. The `made-*.png` pictures are copies of kition-showcase samples'
`thumb.png`. Every file in `assets/readme/` has a row in [attribution.md](attribution.md)
(`cargo xtask assets`).

## Publish

The kit is published on npm as `@kition/doc` (the editor package: the `doc-ui/` folder with
the editor, the engine and the fonts) and `@kition/doc-<platform>` (`kit.json` and the headless
`kition-doc` executable, for darwin-arm64, darwin-x64, linux-arm64, linux-x64 and win32-x64), as
kition-sdk's `tools/kit-npm.mjs` names them.
They are built on GitHub, never on a developer machine: the Package workflow
(`.github/workflows/package.yml`, which calls Kition's reusable `kit-package.yml`) builds the
commit it is started on, with `gh workflow run package.yml -R KitionAI/kition-doc`, and
publishes the packages npm lacks for the `version` in `kit.json`. A version is published once: bump
`version` in `kit.json` to publish a change. Releasing is a maintainer's step.
