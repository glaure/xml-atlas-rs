# Architecture

XML Atlas opens XML files of hundreds of MiB in well under a second and stays responsive
while you scroll and type in them. Almost every design choice below follows from that, and
from one more goal: anything that rewrites a document changes only what the user asked for.

## Layers

![The layers: the window and the CLI over crates/mcp, all of them over crates/engine, over crates/xml. The window and the CLI also meet over a loopback connection for agents.](images/layers.svg)

A layer depends only on the layers below it. `crates/xml` knows nothing of documents or
edits; `crates/engine` knows nothing of egui, clap, tokio or MCP; `crates/mcp` speaks no
protocol (the CLI brings `rmcp`); the window does not link tokio.

**One implementation per command** (D4, `AGENTS.md` rule 4). Every operation a user can
ask for, in any front end, is a function in `crates/engine`, tested there. The window, the
CLI and the MCP tools call it and differ only in how they show the result. So the CLI is
also the test harness and the benchmark: `xml-atlas-cli stats` opens a file through exactly
the code the window uses.

The engine's results carry values, not sentences, wherever the window shows them: a
`CommandError` or a `StepName` is worded in the window's language by
`apps/xml-atlas/src/engine_words.rs`, and in English by the CLI and the MCP tools.

## The index (`crates/xml`)

There is no DOM. `xml_atlas_xml::index(src)` makes one pass over the bytes and writes one
`Node` per node into a single `Vec<Node>` (D2, D11):

- A `Node` is 32 bytes, checked at compile time: start and end offsets, the parent id, the
  number of nodes in its subtree (`descendants`), the start-tag length, the name length,
  the kind and a `folded` byte.
- Nodes are in document order, so the first child of `n` is `n + 1`, the next sibling is
  `n + 1 + descendants`, and a subtree is a contiguous run. Child count and depth are
  computed when asked. Ids are `u32` (`NodeId`); `ROOT` is 0, the document node.
- Names, attributes and text are byte ranges into the source, decoded only when something
  shows them (`crates/xml/src/decode.rs` decodes as far as a reader needs).
- Whitespace-only text between elements has no node. An element whose whole content is one
  text or CDATA section keeps it "folded" in the element instead of in a node of its own.
- `Index::error` and `more_errors` hold parse errors. Indexing never fails: it recovers and
  keeps going (D3, OPEN-10), so a broken file still opens, with markers.

Three readers build the same nodes, and tests hold them equal:

1. **The parallel scanner** (`parallel.rs`, D25): for well-formed UTF-8 documents of at
   least 4 MiB, the source is cut into chunks at start tags; each chunk is scanned on its
   own thread, then stitched in order. The line starts are found on another thread at the
   same time.
2. **The scanner** (`scan.rs`, D14): one thread, `memchr` and a short byte loop, for
   well-formed UTF-8.
3. **quick-xml**: everything the scanners are not sure of: any error, bytes that are not
   UTF-8, a DOCTYPE with an internal subset. It handles recovery.

`index` tries them in that order; a scanner that meets a doubt gives up and the next one
starts from the beginning. Since the cost of indexing is the open time, a change here is
measured ([Performance](performance.md)).

## The document (`crates/engine`, `Document`)

`Document` (`crates/engine/src/lib.rs`) is an open file:

- `src: Arc<Vec<u8>>`: the whole file as one contiguous buffer (D10). No rope, no piece
  table, no memory map (D11). Every reader takes a `&[u8]`.
- `index: Arc<Index>` and `line_starts: Vec<u64>`, the line index.
- `history: History`: undo and redo.
- `bookmarks`, the file's line ending, its encoding, the disk stamp for "changed on disk"
  (OPEN-14), and a `revision` counter that tells views their cached work is stale.

Other encodings are converted to UTF-8 when the file is read and back when it is saved
(D23, `encoding.rs`); the byte order mark and line endings are kept as they were.
`Document::save` writes atomically: a temporary file in the same folder, flushed, then
renamed over the target (D13, `save_atomic`).

## The edit path

Every change to the text is an `Edit` (`edit.rs`): byte ranges and the bytes that replace
them, applied with `Vec::splice`, and recorded as one step in `History` holding the bytes
it would put back. A change that touches the whole file, such as Format, moves the old
source into the history without copying it. Typing is grouped word by word (`Typing`,
TEXT-20).

After the bytes change, the index must follow. It does so without reading the whole file
when it can (D9, D19):

![The edit path: Document::apply changes the bytes, Index::update re-indexes locally; if the element is still well-formed the nodes are spliced in, otherwise a typed change keeps a stale index until a pause and any other change reads the whole document.](images/edit-path.svg)

1. `Document::apply` (or `apply_typed`, for what is typed, cut or pasted) splices the bytes
   and updates the line index in place.
2. `Index::update` re-indexes the innermost element that contains the change, or only the
   children the change touches.
3. If those bytes are still well-formed, their new nodes are spliced in, and the ids and
   offsets after them shift. The index records what it replaced (`NodeSplice`), and tree
   and grid rebuild only those rows.
4. If not, and the change was not typed, the whole document is read, and its errors are
   reported as on open.
5. If it was typed, `Index::keep_stale` keeps the old nodes, drops those over changed bytes
   and marks the element stale; the views show the last good state (TEXT-10). After a
   pause of `REPARSE_PAUSE` (0.5 s) the whole document is read: on the UI thread up to
   `REPARSE_INLINE_BYTES` (20 MiB), above it as a `ReparseJob` on a worker thread whose
   result is dropped if the text changed meanwhile.

Commands that work from the index (structured edits, Format, Compact) first make sure the
index is current (`Open::settle` in the window), so none of them sees a stale index.

Edits that rewrite a document follow `AGENTS.md` rule 7: they produce bytes that differ
from the source only where asked. Format (D12) is the model: it changes only whitespace
between tags, and only where that whitespace cannot be content.

## The window (`apps/xml-atlas`)

The window is [egui](https://github.com/emilk/egui) 0.37 on eframe, immediate mode (D1):
each frame, the code draws what is on screen from the current state. OpenGL (`glow`) is the
default renderer, `wgpu` the fallback when OpenGL fails (D21).

- `App` (`app.rs`) holds the window: tabs, settings, menus, dialogs, files being loaded,
  notices. `impl eframe::App for App` is the frame.
- `Open` (`app.rs`) is one tab: a `Document` plus everything the views remember about it:
  the selection, the tree's expansion, the grid, problems, the text views and their cursors,
  find and XPath state, the diagram, references, validation.
- **`Open::edit`** runs a change and rebuilds the views around the same elements: the
  selection and the expanded rows are found again by their position among their element
  siblings (FMT-8). `Open::command` wraps a structured edit: settle, refuse on a broken
  document, apply as one undo step, put a note in the status bar. `Open::type_edit` is the
  path for keys; it follows the `NodeSplice` so that tree and grid update only the replaced
  rows.
- A change by an agent (D28) goes through the same `Open::edit`, so it is one undo step and
  selected, like a menu command.

### Virtualized views

Per-frame work scales with what is on screen, never with the file (`AGENTS.md` rule 2, D5).

- **Tree** (`tree.rs` over `engine::tree`): a flat list of visible rows, rebuilt when
  expansion changes; what each row on screen shows is cached in `engine::tree_rows`.
- **Grid** (`grid.rs` over `engine::grid`): `Grid::build` finds rows and columns when the
  selection changes; cells are decoded only for rows on screen and kept while they stay
  there (`engine::grid_cells`). The table (`table.rs`) is virtualized sideways too (D42).
- **Text** (`text_view.rs`, `split_view.rs`): lays out only the visible lines; the
  highlighter (`highlight.rs`) works a line at a time. Long lines are laid out only around
  the view (TEXT-5). The editor is our own widget, not `egui::TextEdit`, which needs the
  whole document as one `String` (D19).
- **Scrolling** by whole rows (`scroll.rs`, `RowScroll`): an `f32` of pixels cannot address
  every line of a 300 MiB file (D16).
- Rows are painted directly, not as a widget each.

### Threads

The UI thread owns the documents. Work that may take long runs elsewhere and comes back
over a channel, waking the window with `request_repaint`:

| Work                                  | Where                                           |
|---------------------------------------|-------------------------------------------------|
| Opening a file                        | `App::start_loading`, a thread per file         |
| Indexing chunks, line starts          | `crates/xml/src/parallel.rs`, scoped threads    |
| Reading the document after typing     | `ReparseJob`, when above 20 MiB (D19)           |
| XPath queries                         | `xpath_bar.rs`                                  |
| Schema validation                     | `validation.rs`                                 |
| Watching files on disk                | `disk_watch.rs`; an idle window stays idle      |
| The update check and download         | `update.rs`, `installer.rs`                     |
| Agents' connections                   | `crates/mcp/src/bridge.rs`, `Listener`          |

A worker gets a copy or an `Arc` of what it needs and returns a result that is dropped if
the document changed meanwhile (the `revision`). Calls from agents are run on the UI thread
between frames, where the documents are.

## Agents (MCP)

`crates/mcp` holds the MCP tools (D27): `tools()` lists them with their JSON schemas,
`call()` runs one on a `Documents`, the trait for "the documents an agent has open".
Answers are kept small: lists in pages, long text cut at `MAX_TEXT` (64 KiB).

- **Files** (step 1): `xml-atlas-cli mcp` serves the tools over stdio with `rmcp` on a
  single-threaded tokio runtime (`apps/xml-atlas-cli/src/mcp.rs`); `Files` keeps the
  documents in memory until the session ends.
- **The window** (step 2, D28): with *Allow AI agents (MCP)* on, the window listens on
  `127.0.0.1` and writes `agent.json` (port, a 32-byte secret, process id) next to the
  settings file. `xml-atlas-cli mcp --window` reads it and forwards each call as one JSON
  line (`WindowClient`); `apps/xml-atlas/src/agent.rs` implements `Documents` over the tabs.
- **Folders** (D54): `Folders` (`crates/mcp/src/folders.rs`) holds the folders of `--root`
  and `--read-root`, resolved at the start; `call()` checks `open`, `save`, `save_as` and
  the schemas `problems` reads against them. In window mode each call carries them over the
  connection, and the window refuses a call without them. A tab the agent opened is marked
  (`Open::opened_by_agent`); one the user opened may be saved in place.

## Platform code

- **macOS** files from Finder arrive as an Apple event, which winit drops;
  `apps/xml-atlas/src/macos_open.rs` receives it. It is the one module allowed `unsafe`
  (D26); a test keeps it the only one. `unsafe_code` is `forbid` everywhere else.
- **Linux** desktop theme comes over D-Bus (`system_theme.rs`, `zbus`), since winit does
  not report it there.
- **Windows**: the program is a GUI-subsystem executable with its icon embedded by
  `apps/xml-atlas/build.rs`.

## Texts and languages

Every text the window shows is a method of `Lang` (`lang.rs`), generated at build time by
`apps/xml-atlas/build.rs` from `apps/xml-atlas/lang/<code>.toml` (D45, LANG-10 to LANG-14).
`en.toml` names every text; a text another language lacks falls back to English; a text
with wrong placeholders fails the build. The built-in guide (F1) is
`apps/xml-atlas/assets/help*.md`, compiled into the program. The CLI and the MCP tools
speak English only.
