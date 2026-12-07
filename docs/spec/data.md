# JSON and TOML documents

JSON and TOML files open in the same window as XML, with the same tabs, tree, text view and
grid. They are two more kinds of document (`docs/decisions.md`, D57). The JSON side and the first step of the TOML side are built (see below).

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
not yet by eye on a real screen. The grid (DATA-9) is built for both. TOML has the same as
JSON, the comparison included (DATA-23). Both are edited in the tree and grid (DATA-14),
except for inserting.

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
- **DATA-5** `[built]` **TOML** follows version 1.0. A key used twice, a table defined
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
- **DATA-7** `[built]` **The TOML tree** shows the file as it is laid out, not the nesting
  its keys describe. Rows for the key-value lines before the first table come first. Then each
  `[table]` header is a row at the top, named with its whole dotted name (`server.limits`),
  and each `[[table]]` header of an array of tables is a row of its own, under which its
  keys are rows. A dotted key (`a.b = 1`) is one row named `a.b`. An inline table and an
  array are rows that expand. Values are shown as in DATA-6, with a kind of their own for
  integer, float, boolean, string and date-time. Reason: the tree's rows stay in the order
  of the bytes, so that a row is one range of the file and each edit touches that range.
  As built: a header row is named with its brackets (`[server]`, `[[products]]`) and shows
  how many keys it holds; a key is named as written, with its quotes and dots; comments are
  not rows. Integers and floats share the number kind; date-times have one of their own. A
  header or key that cannot be read still starts its row, and what follows it is read from
  the next line (DATA-3).
- **DATA-8** `[planned]` Selecting a row selects its range in the text view, and the text
  view's cursor selects its row, as for XML (TREE-5, TREE-6, TEXT-11).
- **DATA-9** `[built]` **The grid.** Selecting an array whose items are objects (JSON), or
  an array of tables (TOML), shows one row for each item and one column for each key that
  any item has, in order of first use, as GRID-2 and GRID-3 do for XML: the first 1,000 rows
  are looked at at once, the rest over the next frames, and a key met only far down gets its
  column at the end. A column `#` holds the item's number (`0`, `1`, …). An item that is not
  an object (a number, a string, a nested array) has its value in a column `value`, which
  exists only when some item needs it. A cell shows a scalar as in DATA-6, and an object or
  array as its size (`3 members`, `2 items`). A key an item lacks leaves its cell empty, which
  is not the same as `null`, shown as `null`. An item that uses one key twice shows the
  first; the problem list has the second (DATA-4).
  Selecting an array of scalars shows one row for each item (`#`, `value`). Selecting an
  object shows its members as rows of name and value (`#`, `key`, `value`). Selecting a
  scalar shows it as one row. Clicking a row or a cell selects its range in the text, and
  double-clicking a cell that holds an object or an array selects that value in the tree, so
  the grid then shows it (GRID-6, GRID-7). Sorting a column puts `null`, `false`, `true`,
  numbers (by value, as written), strings (by text), objects and arrays (by size) in that
  order; column hiding, widths, the cell pane and the row count work as in GRID-1 to
  GRID-20 where they make sense: hiding empty columns, and hiding the columns of an object's members, are not built. A row without the key sorts before all others. Per frame only the rows and columns in sight cost
  something (rule 2). Editing in the grid is DATA-14.
  Measured on the 100 MiB file of DATA-17 (245,884 rows, release build, Windows): the grid is
  shown in 27 ms, the columns of the other rows are found in 57 ms over 122 frames of under
  a millisecond, 50 rows of cells take 0.1 ms, and a sort by one column takes 102 ms.
  **In TOML** no tree row stands for an array of tables (DATA-7), so selecting any one
  `[[name]]` row shows all of them, scrolled to that one. An array inside another
  (`[[fruit.variety]]`) is that of one `[[fruit]]` only. What other headers add to a table
  (`[fruit.physical]`, `[[fruit.variety]]`) is a column of its item, or a row of its
  `[table]` after the keys, and double-clicking it goes there. A key is the same column
  however it is written (`name`, `"name"`, `'name'`); a dotted key is one column (`size.cm`).
  A value is shown as written, a string over several lines on one line; numbers sort by value
  (`0x10`, `1_000`, `inf`), strings by what they say, date-times by their text. The path above
  the grid is written `fruit[1].variety`. On the 100 MiB file of DATA-17 for TOML (486,932
  tables, release build, Windows, five runs) the grid is shown in 27 to 30 ms, the columns of
  the other rows are found in 130 to 153 ms over 242 frames, 50 rows of cells take under
  0.2 ms, and a sort by one column takes 204 to 231 ms.
- **DATA-10** `[planned]` Find and Find in all tabs search the text as for XML, and a hit selects its row
  in the tree (DATA-8).
- **DATA-11** `[built]` **Format and Indent** work on JSON: they change the white space
  between tokens and nothing else. Key order, the text of strings and numbers, and escapes
  such as `é` stay as written. The indent step is the one of Settings (format.md). TOML
  has neither, so that every comment and every blank line stays where it is; the commands
  are off for it, with the reason in their tooltip.
- **DATA-12** `[built]` for JSON and TOML **Where the XML-only parts do not apply.** XPath, the diagram,
  References, the preview and schema validation are off for these kinds, and their menu
  entries and tabs say why in a tooltip. The comparison works (DATA-18 to DATA-23). Bookmarks,
  split view, Go to line, Find, undo and redo, and the tabs work as for XML.
- **DATA-13** `[built]` **Editing the text.** Typing, paste, undo, redo and Save are as for
  XML; Save is atomic, and the bytes the user did not change stay as they were (AGENTS.md rule
  7, EDIT-1 to EDIT-4). The first step had this only.
- **DATA-14** `[built]`, except *Insert* **Edits in the tree and grid.** Each one is an engine
  edit, one undo step, that changes only the bytes it needs. A document with a syntax error
  refuses them, saying where it is.
  - *Change a value* (a string, number, `true`, `false`, `null` or date-time). In the tree by
    Enter, a double-click or the menus; in the grid by F2, a double-click or the cell's menu.
    A string is edited without its quotes and stays a string: `7` typed there is `"7"`. A TOML
    `'literal'` string stays one when the new text allows it. Another value takes any literal
    of its format, so `null` can become `5`, `true` or `"text"` typed with its quotes; an
    object or array cannot be typed. A value that is not valid is refused and the document
    stays. Confirming a field unchanged keeps the bytes, escapes included. A string with line
    breaks, or over 10,000 bytes, is changed in the text.
  - *Rename a key* (F2; an array item has no key, so F2 changes its value). A JSON key is
    typed as its text and escaped as needed; a TOML key or header name is typed as written,
    dotted names included, and quoted when it is no key (`a b` becomes `"a b"`). A name that
    is already used in the same object, or that would define something twice in TOML, is
    refused. Only the row renamed changes: `[server]` renamed leaves `[server.limits]` and
    dotted keys that start with `server` as they are.
  - *Delete*: a member or item with its comma (JSON); a key's line with the comment at its
    end, and an item of a multi-line array with its lines (TOML). A `[table]` or `[[table]]`
    goes with its keys, the tables under it wherever they stand, and the comment lines right
    above each; a comment at the very top of the file stays. The top value stays.
  - *Duplicate*: items of an array, and a `[[table]]` with the tables under it. A key or
    `[table]` is not copied: the name would be used twice.
  - *Move up and down*: members, items and key lines swap with their neighbour, a comment at
    the end of a line going with its key or item. A `[[table]]` swaps with the one before or
    after it in the same array, each with the tables under it; if another table stands in the
    middle of them, it is refused. A `[table]` is not moved.
  The selection follows what was moved or copied, and after a delete goes to what took its
  place, else the one before, else the parent. After an edit in the grid the grid stays, with
  the cell marked. Edit > Value holds the same commands.
  *Insert a member or an item* is not built, and so an empty cell of the grid cannot be
  filled; both are done in the text.
  Measured on a 100 MiB TOML file (522,786 tables, release build, Windows, three runs), before
  the document is read again (DATA-17): changing a value or deleting a key takes under 0.1 ms,
  deleting, copying or moving a table 8 to 35 ms, and a rename 340 to 425 ms, as it reads the
  file with the new name to see that nothing is defined twice.
- **DATA-15** `[built]` File > New has *New JSON* and *New TOML* next to New XML and New
  DTD (OPEN-22). Each opens an untitled tab, as XML Marker does (XM-69). The file's name is
  `Untitled.json` or `Untitled.toml`. New JSON holds `{}`, not an empty text: an empty text
  is an error and an empty tree, which is a poor start. The grey hint is not built.
  The dialogs that open a document start with the filter *All supported files*, every
  ending of XML, JSON and TOML, and offer each kind alone and *All files*. A dialog filters
  by ending, so `Cargo.lock` is shown through `.lock`, which shows other `.lock` files too.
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
  that is 274 ms after each change, and in a small file nothing you can see. The TOML
  reader indexes a 100 MiB file (486,932 `[[package]]` tables, 3.9 million nodes, 7 runs,
  release build, Windows, one thread) in 350 to 395 ms, the median of three such runs. Its
  limit is 450 ms for that file. Keys are compared as the bytes of the file, and no key or
  table is allocated on its own (AGENTS.md rule 2), except a quoted key with an escape; the
  first version, which did, took 1.18 s. Opening such a file still shows the window at once
  (OPEN-2, OPEN-21), and a frame costs what is on screen, not the file (TREE-7).

- **DATA-18** `[built]` **Comparing JSON and TOML.** *Tools > Compare with…*, *Compare with
  revision…* and *Compare tabs* work for two JSON or two TOML documents, and
  `xml-atlas-cli diff` and the MCP tools with them (DIFF-6, DIFF-8, DIFF-12, DIFF-13,
  DIFF-42 to DIFF-44). Documents of two different kinds are refused, saying so. The
  comparison is `diff::compare`, one implementation, which looks at the kind of the two
  documents.
- **DATA-19** `[built]` **What is compared.** The two files are compared as trees of
  values. The differences are: a member only on one side; an item only on one side; a scalar
  whose value differs; a value whose kind differs (`1` against `"1"`, an object against an
  array), which is one difference and is not looked into. Not differences (as DIFF-2): white
  space, line endings, a byte order mark, the order of an object's keys, and how a string is
  written (`"\u00e9"` equals `"é"`). Numbers are compared as written, so `1` and `1.0`
  differ: the file's number is not turned into another (D57). Strings are compared by their
  decoded text. A repeated key (DATA-4) is paired with the same key's occurrences on the
  other side in order of appearance.
- **DATA-20** `[built]` **Pairing.** The members of two objects are paired by key. The
  items of two arrays are paired as DIFF-3 pairs children: first the equal items by a
  longest common subsequence of their hashes, so an item inserted among equal ones is one
  addition; then, within a stretch between those, the items of the same kind, in order, so a
  changed item shows what changed inside it and not a removal and an addition. A moved item
  is a removal and an addition (DIFF-1). It is symmetric, and its cost is linear in the two
  files plus the bounded table of DIFF-3. `true` and `false` count as one kind, so
  `[true]` against `[false]` is one change. The differences are listed in the order of the
  left document; a part only on the right stands where it would go there.
  Measured on the 100 MiB file of DATA-17 against a copy with two changes (245,884 items each,
  release build, Windows, both sides hashed on a thread each): 370 ms the best of 5, 422 ms the
  median, without the reading of the two files.
- **DATA-21** `[built]` **The compare view.** As DIFF-9 and DIFF-10: each side is a JSON
  tree above its text, with a list of differences, F8 and Shift+F8, marks in the gutter and
  on the tree rows (`+`, `-`, `~`). The list names a difference by its path, written
  `$.orders[3].price`, with the old and the new value. A tree row of an object or array that
  holds a difference is marked too, so a closed branch shows that it has one. A member or an
  item only on one side has nothing to show on the other, which says so and goes to where it
  would be, as DIFF-9 says. Selecting a value in one tree selects its match in the other
  (DIFF-46). A document of the other kind is refused when the comparison starts, saying that
  the two are of different kinds; the reason is the engine's, in English, in every language
  of the window.
- **DATA-22** `[built]` **Reading only, in step 1.** Taking a difference over to the other
  side (DIFF-15 to DIFF-22), the three-way merge (DIFF-26 to DIFF-41) and `merge` and
  `merge3` are XML only until the second step; their entries say so in a tooltip. Both
  sides of a comparison with an open document are still editable as text, and the view
  compares again after a change (DIFF-19). TOML is read-only here in the same way.
- **DATA-23** `[built]` **What is compared in TOML** is the data the file describes, not its
  layout. A table written as `[a]`, as `a = { … }` or by dotted keys (`a.b = 1`) is the same
  table, and `[[a]]` headers are the items of an array, equal to `a = [ { … } ]`. Not
  differences: comments, white space, line endings, a byte order mark, the order of keys and
  tables, and how a key or a string is quoted or escaped. Integers are compared by value
  (`1_000`, `+1000` and `0x3E8` are one); floats as written, without `_` and a leading `+`,
  so `1.5` and `1.50` differ, as do `1` and `1.0`; dates and times as written, except that
  `T`, `t` and a space between date and time are one, and so are `Z` and `z`. Tables are
  paired and arrays paired as DATA-19 and DATA-20 do objects and arrays. A difference is
  named `server.port` or `products[1].name`. Its range is the line or the header that says
  it; a table covers its header, its keys and the sub-tables that follow it, and a table
  that a file spreads over several places is marked at the first. The view is DATA-21's, with
  TOML's tree on each side. A comment that changed is not shown as a difference.
  On the 100 MiB file of DATA-17 for TOML against a copy with two changes (release build,
  Windows) the comparison takes 0.80 to 0.99 s, the medians of four runs of 5, without the
  reading of the two files. Showing the match of a selected row (DIFF-46) puts both trees
  together again, about 4 ms for each MiB of a side, so it is done only in files up to
  16 MiB; in a larger one the other side stays where it is.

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
- Rename a key to one used in the same object: refused, the document unchanged. Delete the
  last item of an array: the comma before it goes too, and Ctrl+Z restores it.
- Change the string `"7"` to `8`: it is `"8"`. Change the number `7` to `abc`: refused.
- In TOML with comments, move the second of two `[[item]]` up: each keeps its keys, its
  sub-tables and the comment above it, and every other line stays.

- Compare `{"a":1,"b":[1,2,3]}` with `{"b":[1,2,3],"a":1}`: equal. With `{"a":"1","b":[1,3]}`:
  `$.a` differs in kind (`1` against `"1"`) and `$.b[1]` (`2`) is only on the left.
- Compare a file with its Format: equal. Compare `1.0` with `1`: one difference.
- Open an array of 1,000 objects of which one has an extra key: the grid has that key as its
  last column, and the cell is empty in the other rows.
- Select an object with members of every kind: the grid has the rows `#`, `key`, `value`; a
  double-click on a nested object selects it in the tree.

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
- Of the TOML tables only `[[items]]` move; renaming changes only the row named; a string
  stays a string, other values take any literal (DATA-14). (Owner.)
- Strict JSON, without comments and trailing commas (DATA-4). (Owner.)
- The TOML tree follows the file's layout (DATA-7). (Owner.)
- The grid on arrays is part of step 1 (DATA-9). (Owner.)
- A short built-in list of file names, no list in Settings (DATA-1). (Owner.)
- A JSON Schema check is not part of this work; it gets a spec of its own later. (Owner.)

## Questions

None open.
