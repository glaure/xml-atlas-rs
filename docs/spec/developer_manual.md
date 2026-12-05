# Developer manual

The developer manual explains how XML Atlas is built and how to work on it. It lives in
`docs/development/`. This file says what the manual must hold and how it stays true.

Its readers are people and coding agents who change the code: someone who has cloned the
repository and wants to build it, find where a feature lives, add a command, or ship a
release. They know Rust; they do not know this codebase, egui or XML Marker.

Unlike the other area files, the "user" here is the developer. The rules describe what a
developer finds in the manual and can do with it, not what the program does.

## Rules

### Where it is and how it reads

- **DEV-1** `[built]` The manual is a set of Markdown files in `docs/development/`, one per
  chapter. `docs/development/README.md` is its entry: who it is for, the chapters in reading
  order with one line each, and where to start for the common tasks (build it, fix a bug,
  add a command, release).
- **DEV-2** `[built]` Chapters:

  | File                | Holds                                                                     |
  |---------------------|---------------------------------------------------------------------------|
  | `README.md`         | Entry and reading order (DEV-1)                                           |
  | `getting-started.md`| Tools, build, run, test, fixtures, logs, the first change                 |
  | `architecture.md`   | Layers, crates, the index, the document, the edit path, views, threads    |
  | `codebase.md`       | A map: each crate's and module's job, and where a feature lives           |
  | `workflow.md`       | Spec, decisions, branches, pull requests, what a pull request reports     |
  | `testing.md`        | Where tests go, the corpus, real-world input, ignored tests, CI           |
  | `performance.md`    | The benchmark, how to measure and compare, the budgets the views keep     |
  | `recipes.md`        | Step by step: a new command, CLI subcommand, MCP tool, text, setting      |
  | `packaging.md`      | Packages for Linux, Windows and macOS, and making a release               |

  A chapter may be split when it grows past about 600 lines; the entry then lists the parts.
- **DEV-28** `[built]` Diagrams are pictures, never text art drawn with box-drawing
  characters or ASCII. Each is an SVG file in `docs/development/images/`, written by hand
  or with any SVG editor, linked from the Markdown as `![What it shows](images/<name>.svg)`
  with alt text that says what it shows. An SVG has its own white background, so it reads
  the same in GitHub's light and dark themes, and uses only shapes, paths and text, no
  scripts, fonts or images of its own, so GitHub, browsers, Word and LibreOffice show it
  alike. The text around a diagram still explains it: the picture helps, it does not
  replace the words.
- **DEV-3** `[built]` The manual is written in the style of the rest of `docs/`: short plain
  sentences, British spelling, and no marketing. It says *why* where the reason is not
  obvious, by pointing to the decision (`D9`) or rule (`TEXT-20`) rather than repeating it.
- **DEV-4** `[built]` The manual does not copy what lives elsewhere. The behaviour is in
  `docs/spec/`, the reasons and measurements in `docs/decisions.md`, the numbers in
  `docs/benchmarks.md`, the rules for contributors in `AGENTS.md`, what comes next in
  `ROADMAP.md`. The manual explains how these fit together and links to them. Where it
  must state a fact that also lives there (a command, a threshold), it names the source.

### What it explains

- **DEV-5** `[built]` **Getting started** lets a newcomer, on Windows, Linux or macOS, go
  from a fresh clone to a running window, a passing `cargo test --workspace`, and a
  benchmark run on a generated fixture, with the minimum Rust version and the platform
  packages each step needs. It says how to turn on logging (`RUST_LOG`), where the
  settings file lives, and that `cargo doc --open` shows the API documentation locally.
- **DEV-6** `[built]` **Architecture** gives the layers and which may depend on which:
  `crates/xml` (index) under `crates/engine` (document and commands) under the front ends
  (`apps/xml-atlas`, `apps/xml-atlas-cli`, and `crates/mcp`, which both of them use). A
  diagram shows them. It names the rule that keeps them so: one implementation per command
  in the engine (D4, `AGENTS.md` rule 4).
- **DEV-7** `[built]` Architecture explains the flat index (D2, D11): a node of 32 bytes in
  one `Vec`, links as ids and subtree sizes, names and text as byte ranges decoded on demand,
  folded text; and how a document is read: the byte scanner on several threads (D14, D25),
  quick-xml for every document it gives up on, recovery after errors (D3, OPEN-10).
- **DEV-8** `[built]` Architecture explains `Document`: one contiguous `Vec<u8>` edited in
  place (D10), the line index, `Edit` and `History`, encodings converted at open and back
  at save (D23), atomic save (D13), and the local re-index after an edit with its fallbacks
  (D9, D19): the splice, the stale index while typing, the read after a pause, on a worker
  thread for large files.
- **DEV-9** `[built]` Architecture explains the window: `App`, a tab's `Open` and what it
  keeps, how a change goes through `Open::edit` so that selection and expansion follow by
  position (FMT-8), why the views are virtualized and painted by hand (D5, D42), integer
  scrolling (D16), and which work runs on other threads (loading, the read after typing,
  XPath, validation, disk watching, the update check, the agent bridge).
- **DEV-10** `[built]` Architecture explains the MCP server in its two steps (D27, D28): the
  tools over the `Documents` trait, `Files` for the CLI, the window's tabs through the
  loopback bridge and its secret.
- **DEV-11** `[built]` **The codebase map** lists every crate and, for each, its modules
  with one line on their job and the rule or decision ids they serve, so that a search for
  `TEXT-26` or `D35` and a look at the map both lead to the code. It also lists where a
  user-visible feature lives across the layers (for example XPath: `engine::xpath`,
  `xpath_bar.rs`, the `xpath` CLI command, the `xpath` tool).
- **DEV-12** `[built]` **Workflow** describes how a change is made: the rules first, in
  `docs/spec/` with ids and statuses, and a decision in `docs/decisions.md` when there is a
  choice to make; the owner answers open questions; the code then in its own pull request,
  which changes the rules' status. It gives the commit and pull request title style seen in
  the history (`Formatted view (TEXT-24, TEXT-37 to TEXT-44, D52)`), what a pull request
  reports (what ran, before and after numbers when the open path, the index or a view
  changed), and that `main` changes only through pull requests.
- **DEV-13** `[built]` Workflow restates the clean-room rule in one paragraph and links to
  D7: what may be observed of XML Marker, and what may never be used.
- **DEV-14** `[built]` **Testing** says where each kind of test goes: unit tests next to the
  code, the engine's corpus test over `crates/engine/tests/corpus/`, the CLI's tests that
  run the binary, the MCP protocol tests. It says that a bug fix comes with a test that
  fails without it, that tests use non-ASCII text, a byte order mark and CRLF, how a rule
  not built yet is an `#[ignore]`d test with its id, how to add a corpus file without git
  changing its line endings, and what CI runs on which platform.
- **DEV-15** `[built]` **Performance** says how to make the fixtures, run the benchmark,
  and compare two builds in alternating rounds with the spread reported (D18). It states
  the budgets a change keeps: per-frame work bound by what is on screen, no allocation per
  node on open, decoding on demand (`AGENTS.md` rule 2), and how to tell when a change
  breaks them.
- **DEV-16** `[built]` **Recipes** give the steps, with the files to touch, for: a new
  engine command used by the window, the CLI and the MCP tools; a new CLI subcommand; a new
  MCP tool; a new or changed text in the window, in every language (LANG-10 to LANG-14); a
  new setting remembered between sessions and shown in File > Settings; a new corpus file;
  a new view or panel in the window (where its state lives in `Open`, what it caches from
  frame to frame, the budgets of DEV-15); a new language for the window and its guide
  (`lang/<code>.toml`, `assets/help.<code>.md`, plural forms, LANG-10 to LANG-14); a new
  entry in `docs/decisions.md` (what, why, what was measured, what was not chosen, when to
  revisit). Each recipe ends with what to test.
- **DEV-17** `[built]` **Packaging** says how each package is built (`cargo xtask package`,
  `package-windows`, `package-macos`), what each needs installed and pinned, how a version
  tag makes a draft release, and what the release workflow checks. It points to
  `docs/spec/install.md` for what the packages must do.

### Keeping it true

- **DEV-18** `[built]` Every path, type, function, command and flag the manual names exists
  in the code at the time it is written. Names are checked against the source, not recalled
  (`AGENTS.md` rule 5).
- **DEV-19** `[built]` A pull request that moves, renames or removes something the manual
  names, or changes a workflow it describes, changes the manual in the same pull request.
- **DEV-20** `[done]` A test checks that every relative link in `docs/development/`
  leads to a file that exists, and every `crates/…` or `apps/…` path it names exists, so
  that DEV-18 and DEV-19 do not rest on memory alone. It runs with `cargo test` and comes in
  the same pull request as the manual.
- **DEV-27** `[built]` The manual is easy to find: the main `README.md` lists
  `docs/development/` in its Layout table, and `AGENTS.md` points people and agents to it
  before they start. Both come in the same pull request as the manual.

### As Word documents

- **DEV-21** `[planned]` One command writes the manual as Word documents (`.docx`):
  `cargo xtask manual-docx`. By default it writes one document,
  `target/dist/xml-atlas-developer-manual.docx`, with the chapters in the order of the
  entry (DEV-1). `--split` writes one document per chapter instead, named after the
  chapter's file (`architecture.docx`). `--out` names another folder.
- **DEV-22** `[planned]` The Markdown in `docs/development/` stays the only source. The
  Word documents are made from it, never committed, and never edited by hand: a change goes
  into the Markdown and the documents are made again.
- **DEV-23** `[planned]` The documents keep what the Markdown shows:
  - headings as Word's heading styles, so Word's navigation pane and a table of contents
    work; the single document starts with a title page (name, version from the workspace
    `Cargo.toml`, the commit it was made from) and a table of contents on a page of its own;
  - an XML-themed look: the title page is a picture of an XML document about the manual
    (product, version, chapters, commit) in an editor window, with syntax colours; every
    other page has a header `<xml-atlas:manual>` with the current chapter as
    `<chapter name="…"/>`, and a footer with the version and commit and the page as
    `<page n="3" of="42"/>`; each chapter starts on a new page; pages are A4;
  - tables as Word tables, with the header row repeated on each page;
  - code blocks and inline code in a monospaced font; long lines wrap rather than run off
    the page;
  - the diagrams (DEV-28) as pictures at the width of the text, sharp at any zoom: each
    as SVG, with a PNG copy of at least three times its size for programs that cannot
    show SVG (seen: LibreOffice shows the SVG, Wordcraft only a PNG);
  - lists, bold, italics, and non-ASCII text as written.
- **DEV-24** `[planned]` Links work in the documents. A link to another chapter goes to that
  chapter's heading inside the single document, or to the other `.docx` with `--split`. A
  link to any other file of the repository (`docs/spec/text.md`, `AGENTS.md`) becomes a
  link to that file on GitHub, at the commit the document was made from, so it shows the
  text the manual was written against. Links to the web stay as they are.
- **DEV-25** `[planned]` The command runs on Windows, Linux and macOS. What it needs besides
  Rust is named in `getting-started.md`; when that is missing, the command says what to
  install and stops without writing a half document.
- **DEV-26** `[planned]` Making the documents twice from the same commit gives the same
  content (no time stamps in the text), so that two versions can be compared.

## Acceptance tests

- Someone new to the project, on a clean machine, follows `getting-started.md` alone and
  gets the window open, the tests passing and one `stats` run. Nothing they needed was
  missing.
- Starting from `codebase.md`, find the code of: Format, the grid's columns, Find within an
  element (TEXT-26), the XPath panel, the agent bridge. Each takes one lookup.
- Following the "new engine command" recipe adds a command that the window, the CLI and the
  MCP tools all offer, with its tests, and nothing outside the files the recipe names.
- Every link in `docs/development/` resolves: `xtask/tests/manual_links.rs` (DEV-20).
- `cargo xtask manual-docx` on Windows and on Linux: the document opens in Word and in
  LibreOffice without a repair prompt; the navigation pane lists every chapter; the layers
  diagram in the architecture chapter shows as a picture; a link to another chapter jumps
  there; a link to `AGENTS.md` opens it on GitHub at the commit named on the title page.

## Seen in the reference programs

None: the manual is about our own code. XML Marker has no developer documentation, and the
Qt XML Atlas has only its README.

## Decided

- The manual lives in `docs/development/`, the rules for it here, in the same form as the
  other area files (owner, 2026-12-05).
- The manual can be made as Word documents (DEV-21 to DEV-26) (owner, 2026-12-05).
- Only the manual is made as Word documents; `docs/spec/` and `docs/decisions.md` stay
  Markdown (owner, 2026-12-05).
- The Word documents are made on demand only. CI and the release workflow do not make
  them, so neither needs the converter (owner, 2026-12-05).
- The codebase map (DEV-11) is written by hand, not generated from the `//!` comments.
  DEV-19 and the link check (DEV-20) keep it true (owner, 2026-12-05).
- `cargo doc` output is not published: the crates are not libraries for others, and the
  manual with the `//!` comments is enough. Getting started mentions `cargo doc --open`
  (DEV-5) (owner, 2026-12-05).
- Nine chapters, as DEV-2 lists them (owner, 2026-12-05).
- Diagrams are SVG files, not text art (DEV-28) (owner, 2026-12-05).
- The link check (DEV-20) is built with the manual, not later (owner, 2026-12-05).
- Recipes also for a new view or panel, a new language and a new decision entry (DEV-16)
  (owner, 2026-12-05).
- The manual is listed in `docs/spec/README.md`, the main `README.md` and `AGENTS.md`
  (DEV-27) (owner, 2026-12-05).

## Decisions needed

- **How the `.docx` is made.**
  - *Pandoc*, run by the xtask command: mature, handles every rule above, a reference
    document gives the styles. Costs an external program each developer installs.
  - *Rust in xtask*: read the Markdown with a Markdown crate and write the `.docx` with a
    Word crate. Nothing to install, in keeping with a pure-Rust project (D1), but more code
    to write and keep, and a table of contents Word fills in only when the document is
    opened.
  - Recommended: Pandoc, as this is a tool for developers and the conversion is not part of
    the program.
  - Waits for the owner to check Pandoc's output (3.14) against DEV-23 and DEV-24.

## Questions

None open.
