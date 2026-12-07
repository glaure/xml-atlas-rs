# Codebase map

Where things are. Each module starts with a `//!` comment naming the rules (`TEXT-26`) and
decisions (`D35`) it serves, so `git grep TEXT-26` finds the spec and the code together.
This map is the overview; the `//!` comments are the detail.

## Repository

| Path                | What                                                                 |
|---------------------|----------------------------------------------------------------------|
| `crates/xml`        | `xml_atlas_xml`: the flat span index                                 |
| `crates/engine`     | `xml_atlas_engine`: `Document`, edits, every user-visible command    |
| `crates/mcp`        | `xml_atlas_mcp`: the MCP tools and the window bridge                 |
| `apps/xml-atlas`    | The egui window                                                      |
| `apps/xml-atlas-cli`| The command line, the benchmark, the MCP server                      |
| `xtask`             | `cargo xtask`: fixtures and packages                                 |
| `packaging/`        | Desktop entry, icons, WiX source, Linux install test                 |
| `fixtures/`         | Generated benchmark files (ignored by git) and `orders.xsd`          |
| `docs/spec/`        | What the program does, rule by rule                                  |
| `docs/decisions.md` | Why: decisions D1 onwards, with measurements                         |
| `docs/benchmarks.md`| Timings against XML Marker, and how they were taken                  |
| `docs/development/` | This manual                                                          |
| `.github/workflows` | `ci.yml` (lint, test on three systems, MSRV), `release.yml`          |

## `crates/xml`

| Module        | Job                                                                           |
|---------------|-------------------------------------------------------------------------------|
| `lib.rs`      | `Node`, `Index`, `index()`, quick-xml reading, error recovery, `Index::update` and `keep_stale` (D2, D3, D9, D11) |
| `scan.rs`     | Byte scanner for well-formed UTF-8 (D14)                                      |
| `parallel.rs` | The scanner in chunks on several threads, stitched (D25)                      |
| `decode.rs`   | Decoding text and attributes as far as a view needs                           |

## `crates/engine`

| Module           | Job                                                                        |
|------------------|----------------------------------------------------------------------------|
| `lib.rs`         | `Document`: open, apply, undo, reparse, save, line index, stats            |
| `edit.rs`        | `Edit`, `History`, `Typing`: changes and undo (D10)                        |
| `encoding.rs`    | Other encodings in and out (OPEN-8, D23)                                   |
| `disk.rs`        | Has the file changed on disk (OPEN-14)                                     |
| `text.rs`        | Cursor movement and the edits keys make (TEXT-16 to TEXT-21, D19)          |
| `wrap.rs`        | Word wrap: where lines break into rows (TEXT-13)                           |
| `tree.rs`        | The tree's rows (TREE-1)                                                   |
| `tree_rows.rs`   | What the tree's rows on screen show, cached (TREE-7)                       |
| `grid.rs`        | The grid: an element's children as rows and columns (GRID)                 |
| `grid_cells.rs`  | The grid's cells on screen, cached (GRID-9)                                |
| `command.rs`     | Structured edits: set text, attributes, rename, delete, duplicate, move; element paths (EDIT-5 to EDIT-10) |
| `command_data.rs` | The same for JSON and TOML: change a value, rename, delete, duplicate, move (DATA-14) |
| `find.rs`        | Find and replace (TEXT-12, TEXT-14)                                        |
| `format.rs`      | Format and Compact (FMT, D12)                                              |
| `formatted.rs`   | The formatted view's mapping, without changing the file (TEXT-24, D52)     |
| `problems.rs`    | The error list (OPEN-13)                                                   |
| `bookmarks.rs`   | Bookmarks that follow edits (TREE-15)                                      |
| `xpath/`         | XPath 1.0: `parse.rs`, `eval.rs` on the index (D35)                        |
| `schema.rs`      | XSD validation via `xsd-schema` (XSD, D51)                                 |
| `structure.rs`   | The structure diagram's paths (D36)                                        |
| `diff.rs`        | Structure diff (DIFF-1 to DIFF-7, D47)                                     |
| `merge.rs`       | Taking differences into a document (DIFF-15 to DIFF-21, D48)               |
| `merge3.rs`      | Three-way merge (DIFF-24 to DIFF-32, D49); tests in `merge3_tests.rs`      |
| `git.rs`         | Reading a file's history with the `git` program (DIFF-12, DIFF-13)         |
| `references.rs`, `references/check.rs` | Team-defined references and the rules file check (REF, D32, D39) |
| `repeat.rs`      | Repeated elements in a preview (REF-11, D34)                               |
| `rules_folder.rs`| The rules files in the configuration folder (REF-13, D41)                  |
| `rules_text.rs`  | Editing a rules file's text safely (REF-15)                                |

Tests: unit tests in each module; `tests/corpus.rs` over `tests/corpus/`.

## `crates/mcp`

| Module      | Job                                                                             |
|-------------|---------------------------------------------------------------------------------|
| `lib.rs`    | `Documents` trait, `Files`, `tools()`, `call()` (D27)                           |
| `bridge.rs` | `Listener` in the window, `WindowClient` in the CLI, the settings and `agent.json` paths (D28) |

Tests: `tests/tools.rs` (the tools on the corpus), `tests/bridge.rs` (the connection).

## `apps/xml-atlas-cli`

`main.rs` holds the `clap` commands: `stats`, `diff`, `merge`, `merge3`, `format`,
`compact`, `set-text`, `set-attribute`, `remove-attribute`, `rename`, `delete`,
`duplicate`, `move`, `references`, `preview`, `find`, `xpath`, `validate`, `structure`,
`replace`, `mcp`. `mcp.rs` serves the tools with `rmcp`. `cargo run -p xml-atlas-cli --
help` lists them with their options. Tests in `tests/` run the built binary.

## `apps/xml-atlas`

The frame and the tabs:

| Module            | Job                                                                       |
|-------------------|---------------------------------------------------------------------------|
| `main.rs`         | Start-up, renderer choice (D21), the `unsafe` guard test                  |
| `app.rs`          | `App` (the window), `Open` (a tab), loading, `Open::edit` / `command` / `type_edit` |
| `app/menus.rs`    | The menu bar (WIN-14, D37)                                                |
| `tabs.rs`         | The tabs (OPEN-5)                                                         |
| `command_line.rs` | Arguments: files, or a merge for git's merge tool (DIFF-34)               |
| `keys.rs`, `menu_keys.rs`, `nav.rs` | Shortcuts (WIN-13), Alt for the menu, arrow-key navigation (TREE-8) |

The views:

| Module                                | Job                                                       |
|---------------------------------------|-----------------------------------------------------------|
| `tree.rs`, `icons.rs`                 | The tree view and its row icons (TREE)                    |
| `grid.rs`, `table.rs`, `attribute_table.rs`, `cell_pane.rs` | The grid, the two-way virtualized table (D42), attributes above it (GRID-11), the cell pane (GRID-16) |
| `text_view.rs`, `split_view.rs`, `highlight.rs`, `scroll.rs` | The text editor, split views (D44), syntax colours, row scrolling (D16) |
| `formatted_view.rs`                   | The formatted view (TEXT-24, D52)                         |
| `problems_panel.rs`                   | The error list (OPEN-13)                                  |
| `diagram.rs`, `diagram_svg.rs`        | View > Diagram and its SVG export (D36)                   |
| `compare_view.rs`, `merge_view.rs`, `revision_picker.rs` | Compare, merge, pick a git revision (DIFF) |
| `ref_preview.rs`, `rules_editor.rs`, `rules_files.rs`, `rules_status.rs` | References (REF) |

Bars, windows and services:

| Module                                   | Job                                                    |
|------------------------------------------|--------------------------------------------------------|
| `find_bar.rs`, `goto_bar.rs`, `xpath_bar.rs` | Find (TEXT-12), Go to line (TEXT-27), XPath (D35)  |
| `validation.rs`                          | Schema validation in the background (D51)              |
| `bookmarks.rs`                           | Bookmark keys and marks (TREE-15)                      |
| `settings.rs`, `sizes.rs`                | Settings and pane sizes remembered (WIN-3)             |
| `settings_window.rs`                     | File > Settings (WIN-15, D50)                          |
| `theme.rs`, `theme_preview.rs`, `system_theme.rs`, `fonts.rs`, `zebra.rs` | Colours (D29), theme examples, Linux dark mode, fonts (TEXT-25), striped rows |
| `tool_icons.rs`                          | Toolbar icons (WIN-5)                                  |
| `lang.rs`, `engine_words.rs`             | The window's language (D45); engine values in words    |
| `help.rs`, `about.rs`                    | The built-in guide (F1), About                         |
| `disk_watch.rs`                          | Watching open files for changes (OPEN-14)              |
| `update.rs`, `installer.rs`              | Newer-version notice and installing it (D30, D43)      |
| `agent.rs`                               | Agents on the tabs (D28)                               |
| `macos_open.rs`                          | Files from Finder; the only `unsafe` (D26)             |

Build-time: `build.rs` generates `Lang` from `lang/*.toml` (through `lang/generate.rs`)
and embeds the Windows icon. `assets/` holds the guide in each language and the icon.

## `xtask`

`main.rs` (`gen-fixture`), `package.rs` (Linux `.deb`, `.rpm`), `windows.rs` (MSI, zip),
`macos.rs` (universal `.dmg`), `manual.rs` (this manual as Word documents, DEV-21 to
DEV-26). `tests/manual_links.rs` checks this manual's links and paths
(DEV-20).

## Where a feature lives

A feature usually has an engine module, a view in the window, a CLI command and an MCP
tool. Some examples:

| Feature          | Engine                | Window                         | CLI                      | MCP tool                 |
|------------------|-----------------------|--------------------------------|--------------------------|--------------------------|
| Open, stats      | `Document::open`      | `App::start_loading`           | `stats`                  | `open`                   |
| Structured edits | `command.rs`          | `tree.rs`, `grid.rs` via `Open::command` | `set-text`, `rename`, … | `set_text`, `rename`, … |
| JSON and TOML edits | `command_data.rs` | `tree.rs`, `json_grid.rs` via `Open::data_command` | – | – |
| Format, Compact  | `format.rs`           | `app/menus.rs` (Tools)         | `format`, `compact`      | `format`, `compact`      |
| Find, Replace    | `find.rs`             | `find_bar.rs`                  | `find`, `replace`        | `find`, `replace`        |
| XPath            | `xpath/`              | `xpath_bar.rs`                 | `xpath`                  | `xpath`                  |
| Validation       | `schema.rs`           | `validation.rs`                | `validate`               | `problems`               |
| Diagram          | `structure.rs`        | `diagram.rs`                   | `structure`              | —                        |
| Diff and merge   | `diff.rs`, `merge.rs`, `merge3.rs` | `compare_view.rs`, `merge_view.rs` | `diff`, `merge`, `merge3` | — |
| References       | `references.rs`       | `ref_preview.rs`               | `references`, `preview`  | —                        |
