# JSON and TOML documents

JSON and TOML files open in the same window as XML, with the same tabs, tree, text view and
grid. They are two more kinds of document (`docs/decisions.md`, D57). Nothing here is built.

```json
{ "id": 7, "tags": ["a", "b"], "price": 1.50, "note": null }
```

```toml
# the shop
[server]
port = 8080
hosts = ["a", "b"]
```

## Rules

Built so far: the reader, the engine's open, edit, problems and Format, and the window's JSON
tree, text, status bar and problems. The window is checked by tests that draw it headless,
not yet by eye on a real screen. TOML, the grid on arrays and tree edits are not built.

- **DATA-1** `[built]` A file opens as JSON when its name ends in `.json`, `.geojson`,
  `.jsonld` or `.webmanifest`, and as TOML when it ends in `.toml` or is named `Cargo.lock`,
  in any letter case. These are all strict JSON and TOML 1.0. The content is not sniffed.
  Every other name opens as XML, as before (OPEN-1); so does `.jsonc`, which needs
  comments (DATA-4). The kind is shown in the status bar.
- **DATA-2** `[built]` for JSON, except the problem for a file that is not UTF-8. Files are read and saved as for XML: a byte order mark, the line
  endings and the encoding are kept (OPEN-7, OPEN-8). A file that is not UTF-8 opens, with
  a problem that says JSON and TOML want UTF-8.
- **DATA-3** `[built]` A file with a syntax error still opens (OPEN-9, OPEN-10). Everything
  before the first error is shown, and the rest as far as it can be told apart. Each error
  is in the problems list (OPEN-13) with its line and column, and marked in the text. The
  list is updated after each pause in typing, as for XML.
- **DATA-4** `[built]` **Strict JSON.** What RFC 8259 allows and nothing more. A comment or a
  trailing comma is an error with a position. A key used twice in one object is a problem,
  not an error, and both members are shown. Several values one after another (JSON Lines)
  are an error after the first. A number is kept as it is written: `1.50` stays `1.50`,
  and a number too large for a double loses no digit.
- **DATA-5** `[planned]` **TOML** follows version 1.0. A key used twice, a table defined
  twice and a value of the wrong kind are errors with a position. Comments are kept, in
  the text and through every edit.
- **DATA-6** `[planned]` **The JSON tree.** The root row is the top value. An object's members
  are rows named by their key, in file order. An array's items are rows named `[0]`, `[1]`,
  and so on. An object or an array can be expanded; a row of one shows a grey hint, its
  size (`3 members`, `2 items`). A row of a string, number, `true`, `false` or `null` shows
  the value after the name, as it is written: strings in quotes and the rest without. The
  five kinds have each an icon and a colour from the theme (TREE-11), so a `"1"` and a `1`
  are told apart. XML Marker shows every value as a string (XM-70); this is on purpose
  different.
- **DATA-7** `[planned]` **The TOML tree** shows the file as it is laid out, not the nesting
  its keys describe. Rows for the key-value lines before the first table come first. Then each
  `[table]` header is a row at the top, named with its whole dotted name (`server.limits`),
  and each `[[table]]` header of an array of tables is a row of its own, under which its
  keys are rows. A dotted key (`a.b = 1`) is one row named `a.b`. An inline table and an
  array are rows that expand. Values are shown as in DATA-6, with a kind of their own for
  integer, float, boolean, string and date-time. Reason: the tree's rows stay in the order
  of the bytes, so that a row is one range of the file and each edit touches that range.
- **DATA-8** `[planned]` Selecting a row selects its range in the text view, and the text
  view's cursor selects its row, as for XML (TREE-5, TREE-6, TEXT-11).
- **DATA-9** `[planned]` **The grid.** Selecting an array of objects (JSON), or an array of
  tables (TOML), shows one row for each item and one column for each key that any item has,
  in order of first use. A cell shows a scalar value as in DATA-6, and a nested object or
  array as its size. Selecting anything else shows the members of the selected object as
  rows of name and value. The grid's sorting, column hiding and widths work as in GRID-1 to
  GRID-20 where they make sense. Editing in the grid is DATA-14.
- **DATA-10** `[planned]` Find and Find in all tabs search the text as for XML, and a hit selects its row
  in the tree (DATA-8).
- **DATA-11** `[built]` **Format and Indent** work on JSON: they change the white space
  between tokens and nothing else. Key order, the text of strings and numbers, and escapes
  such as `é` stay as written. The indent step is the one of Settings (format.md). TOML
  has neither, so that every comment and every blank line stays where it is; the commands
  are off for it, with the reason in their tooltip.
- **DATA-12** `[planned]` **Where the XML-only parts do not apply.** XPath, the diagram,
  References, the preview, schema validation and the compare view are off for these kinds,
  and their menu entries and tabs say why in a tooltip. Bookmarks, split view, Go to line,
  Find, undo and redo, and the tabs work as for XML.
- **DATA-13** `[planned]` **Step 1 edits only the text.** The tree and the grid show the data
  and select, but their commands that change the document (rename, delete, move, insert,
  edit a cell) are off, with the reason in their tooltip. Typing, paste, undo, redo and Save
  are as for XML; Save is atomic, and the bytes the user did not change stay as they were
  (AGENTS.md rule 7, EDIT-1 to EDIT-4).
- **DATA-14** `[planned]` **Step 2 edits in the tree and grid.** Each one is an engine edit,
  one undo step, that changes only the bytes it needs:
  - *Rename a key*: the key's text is replaced, quoted again as needed (`a b` in TOML becomes
    `"a b"`). A name that is already used in the same object is refused.
  - *Change a value*: typed as text and read as its kind. A string is quoted and escaped,
    not read as a number. A value that is not valid is refused and the document stays.
  - *Insert a member or an item*, and *Delete* one: the comma is added or removed with it
    (JSON), and the line with its comment (TOML).
  - Duplicate, and Move up and down, as in TREE-9 where they make sense.
  Whether a TOML table can be moved and how its dotted keys are renamed is settled in the
  second step's spec, with the first step's experience.
- **DATA-15** `[built]` for JSON. File > New has *New JSON* and *New TOML* next to New XML and New
  DTD (OPEN-22). Each opens an untitled tab, as XML Marker does (XM-69). The file's name is
  `Untitled.json` or `Untitled.toml`. New JSON holds `{}`, not an empty text: an empty text
  is an error and an empty tree, which is a poor start. The grey hint is not built.
- **DATA-16** `[planned]` **One implementation per command** (AGENTS.md rule 4): the readers
  and the edits are in `crates/engine` and the index crate, and the CLI's `stats` and `format` work on
  these files with the same code the window uses.
- **DATA-17** `[built]` **Speed** (AGENTS.md rule 1). The XML scanners, and so the
  benchmark, do not change. The JSON reader, with its recovery after an error and its check
  for repeated keys, indexes a 100 MiB file (245,884 orders, 5.4 million values, 7 runs,
  release build, Windows, one thread) in 274 ms, the median, 365 MiB/s, and holds 5.4 million
  nodes, 173 MB. Its limit is 300 ms for that file. The first version, without recovery and
  repeated keys, took 212 ms; the repeated-key check costs about 30 ms of the 274. XML's
  100 MiB fixture takes 49 ms on several threads, with 2.3 million nodes. After an edit a
  JSON document is read again whole, as there is no update in place for it yet: at 100 MiB
  that is 274 ms after each change, and in a small file nothing you can see. The limit for
  TOML is set when its reader is built. Opening such a file still shows the window at once
  (OPEN-2, OPEN-21), and a frame costs what is on screen, not the file (TREE-7).

## Acceptance tests

- Open `{"id":7,"tags":["a","b"],"price":1.50,"note":null}`: the root has four rows; `id`
  shows `7`, `tags` shows `2 items` and expands to `[0]` and `[1]`, `price` shows `1.50`,
  `note` shows `null`. `"7"` in place of `7` changes the row's icon.
- In JSON, type a comment: one error at its position, and the tree still shows the members.
- Open a JSON file with a BOM, CRLF line endings and `é` in a key: Format, then Ctrl+Z. The
  file is the same bytes. Format alone changes only the white space between tokens.
- In a TOML file with comments, open the tree and Save without a change: the file is the
  same bytes. Format is off.
- Open `[[item]]` twice and `[server]` once: the tree has the rows in file order, `item`
  twice, with the keys of each under it. Selecting the first `item` selects its lines.
- Select an array of three objects, two with key `a` and one with `b`: the grid has the
  columns `a`, `b` and three rows; an object without `b` has an empty cell.
- Open a file called `data.json` that holds XML: it is a JSON file with an error at the `<`.
- Step 2: rename a key to one used in the same object: refused, the document unchanged.
  Delete the last item of an array: the comma before it goes too, and Ctrl+Z restores it.

## Seen in the reference programs

- XM-69: File > New Json opens `Untitled.json` with a grey hint; the title gets `*` when typed
  in. Ours is DATA-15.
- XM-70: the tree shows every value as a string (`1` as `"1"`, `null` as `"null"`), the root is
  a single value, one error "Expecting [ or {" for text that is not JSON, and Indent adds
  spaces around the colon. Ours differ in DATA-6 and DATA-11 on purpose: the kinds are told
  apart, and Format changes only white space where it has to.
- XML Marker has no TOML.

## Decided

- The same index, a reader for each format (D57). (Owner.)
- One spec for both formats, JSON built first and TOML second. (Owner.)
- Text edits first, tree and grid edits second (DATA-13, DATA-14). (Owner.)
- Strict JSON, without comments and trailing commas (DATA-4). (Owner.)
- The TOML tree follows the file's layout (DATA-7). (Owner.)
- The grid on arrays is part of step 1 (DATA-9). (Owner.)
- A short built-in list of file names, no list in Settings (DATA-1). (Owner.)
- A JSON Schema check is not part of this work; it gets a spec of its own later. (Owner.)

## Questions

None open.
