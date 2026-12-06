# Roadmap

The order follows `docs/decisions.md`, D15. Version 1.0 is everything here except the items
marked *after 1.0* (D20): all of 0.4 and the macOS package.

## 0.1: Viewer you can trust on real files

- [x] Flat span index, partial tree on parse errors
- [x] Background open, virtualized tree, grid and text views
- [x] Format that changes only layout whitespace (D12), atomic save (D13)
- [x] CLI stats and format, fixture generator
- [x] Baseline: XML Marker under wine on the same files (`docs/benchmarks.md`)
- [x] Baseline for interaction: scrolling, selecting, searching, against XML Marker on
      Windows (`docs/benchmarks.md`). No baseline for the Qt XML Atlas: it was much slower
      than XML Marker, so XML Marker is the one to beat (owner, 2026-11-16)
- [x] Start-up: 0.59 s and 193 MiB with a tiny file, slower and heavier than XML Marker.
      Now 0.30-0.33 s and 132 MiB with OpenGL instead of wgpu (D21)
- [x] Corpus of small real-world files as tests: byte order mark, CRLF, UTF-16, Latin-1, one
      huge line, deep nesting, namespaces, DOCTYPE (`crates/engine/tests/corpus/`)
- [x] Behaviour spec in `docs/spec/`: XML Marker and the Qt XML Atlas observed
      (`docs/spec/reference.md`); the owner's questions answered, none open
- [x] Find: match case, whole word, direction, F3 (TEXT-12); also `xml-atlas-cli find`
- [x] Error list with markers in the text (OPEN-13)
- [x] Tree: attribute and text rows, with a setting to hide attribute rows (TREE-1)
- [x] Tree: icons per kind of row (TREE-11)
- [x] Grid: attribute table of the selected element (GRID-11), nested children by name and
      count (GRID-12), absent and empty values told apart (GRID-13)
- [x] Grid: a column for every attribute and child of every row, not only of the first 1,000
      (GRID-3)
- [x] Text: highlight the element's exact extent (TEXT-6) and the clicked grid item (TEXT-11)
- [x] Encodings other than UTF-8: converted at open, saved back in their own (OPEN-8, D23)
- [x] Tokenizer prototype and decision (D14): a `memchr` scanner for well-formed UTF-8,
      quick-xml for the rest; opening 300 MiB 17 % faster
- [x] Error recovery after the first parse error (OPEN-10)
- [x] Integer scrolling for very tall views (D16): the text view; tree and grid stay within
      a float's precision at 1.0's sizes
- [x] Keyboard navigation in tree and grid (TREE-8, GRID-17); Drill Up and Drill Down (TREE-10)
- [x] Ask before closing with unsaved changes (OPEN-11)
- [x] CI: fmt and clippy on Linux; tests on Linux, Windows and macOS; build with Rust 1.95

## 0.2: Structured editing

- [x] Smaller index: 32-byte nodes (D11)
- [x] Smaller index: fold single text children (D11)
- [x] Edits on the one buffer, with undo and redo (D10, EDIT-1 to EDIT-3); Format and Compact
      keep the selection and expanded rows (FMT-8, FMT-9)
- [x] Index update of the changed element only (D9, EDIT-4); a worker thread when 1 GiB files
      are edited
- [x] Edit cells in the grid; rename, delete, duplicate and move elements in the tree
      (GRID-10, TREE-9)
- [x] Replace and Replace All (TEXT-14)
- [x] The edits in the engine and the CLI: set text, set and remove attributes, rename,
      delete, duplicate, move (EDIT-5 to EDIT-10)
- [x] Recent files (OPEN-12)
- [x] Light and dark theme, following the system by default (WIN-2)
- [x] Remember settings between sessions: layout, attribute rows, Format options, Find options
      (WIN-3)
- [x] Several documents at once, as tabs (OPEN-5)
- [x] Notice when the file changes on disk (OPEN-14)
- [x] Format settings: indent size, tabs or spaces, attributes per tag line (FMT-10, FMT-11);
      settings read from the document's own settings comment (FMT-15)
- [x] Format: remove comments, trim text (FMT-12, FMT-13); compact (FMT-14)
- [x] Grid: sort by column (GRID-14), hide columns (GRID-15)
- [x] Grid: second pane for the clicked cell, as an experiment to try (GRID-16)

## 0.3: Text editing

- [x] Editable text view: cursor, selection, clipboard, input methods; the tree follows a
      click but not typing (TREE-12). Rules TEXT-16 to TEXT-22, design and order of work in
      `docs/decisions.md`, D19; also integer scrolling (TEXT-8) and long lines (TEXT-5)
- [x] Highlighting across lines, driven by the index (it knows comment and CDATA spans) (TEXT-3)
- [x] Page very long lines (TEXT-5)
- [x] Word wrap (TEXT-13)
- [x] Minified-file mode: opens wrapped, a notice offers Format (TEXT-23)

## 0.4: Power features (after 1.0, D20)

- [x] XPath query panel: our own XPath 1.0 on the index, the window and the CLI's `xpath`
      (D35, XP-1 to XP-6)
- [x] XPath for agents: an MCP tool `xpath` (D35, XP-7)
- [x] Schema (XSD) validation: the schema the document names or one from Settings, checked by
      itself after each pause, errors in the problems list, `xml-atlas-cli validate` (D51,
      XSD-1 to XSD-12)
- [ ] RELAX NG validation: the `relaxng` crate behind one engine function, `.rng` first and
      `.rnc` in a second step, one problems list with a kind column (D56, RNG-0 to RNG-7).
      Spec and evaluation merged; the build is not started, and its first commit tests the
      crate at its limits
- [ ] Import other XML files: follow XInclude references (`docs/spec/open.md`)
- [x] References a rules file defines: go to target (F12), the ones that find nothing as
      problems, a preview with them resolved, and the CLI's `references` and `preview` (D32)
- [x] The resolved preview as a tree, in a pane right of the preview text (REF-10, D33)
- [x] References switched on and off as a whole, off by default (REF-12)
- [x] Repeated elements expanded in the preview; rules switched off in the file (REF-11, D34)
- [x] A diagram of the document's structure: one box per path, with counts, clicks both
      ways and collapsing (D36, step 1; issue #121)
- [x] The diagram's levels and the marks of Find and XPath (D36, step 2; issues #122, #123)
- [x] The diagram as an SVG file (D36, step 3; issue #124)
- [x] Diff between two files: side by side, with the differences marked in the text and the
      tree. Structure, not lines (D47, DIFF-1 to DIFF-11): the engine's comparison and
      `xml-atlas-cli diff`, and the compare view with the trees, the texts, the list and the
      options
- [x] Diff between git revisions of one file: the same view, with the revisions picked from
      the file's history; the engine calls `git`, the GUI and CLI use the engine (rule 4;
      DIFF-12, DIFF-13)
- [x] Merge parts of a diff: take some differences from the other file or revision into the
      open document, which is the only thing that changes (D48, DIFF-15 to DIFF-23). Each
      take is an edit through the engine, one undo step; the compare view's buttons,
      `xml-atlas-cli merge`; the view follows the tab
- [x] Merge of two files, or of three with their base, into a new file, also as git's merge
      driver and merge tool (D49, DIFF-24 to DIFF-41): the engine, `xml-atlas-cli merge3`,
      the window's view with *Tools > Merge files…*, `xml-atlas --merge` and the guide's
      git settings
- [ ] Memory-mapped open for files larger than RAM (D11)
- [ ] Grid: move rows in the file, copy and paste elements, copy the grid for a spreadsheet,
      reorder columns (GRID-21 to GRID-24)
- [ ] Grid: remember the column widths, also in the cell pane; they are lost on exit. Needs a
      spec ID, and a decision on what a width is kept by (today the parent element, for the
      session only)
- [x] Bug: a tree row's cost per frame followed the file (TREE-7): 4 s a frame for the
      attribute rows of an element with a 50 MiB value. Now rows are worked out when they
      come on screen or change, and read only as much of a value as they show
- [x] Bug: with word wrap on, a new width of the text view breaks long lines anew over all
      their length (TEXT-13): 130-140 ms a frame while resizing with one line of 50 MiB, 3 ms
      with 1 MiB, 0.2 ms with wrap off. A minified file opens with wrap on (TEXT-23). Now the
      line is broken 1.6-3.2 times faster (35-57 ms at 50 MiB), and with a line of 4 MiB or
      more a changing width is held back until it settles. Left: one 35-57 ms hitch when it
      settles on a 50 MiB line, and not measured in the window, only the engine
- [x] Bug: the grid's cost follows the number of columns (GRID-9): about 130 ms for the frame
      after an edit and 3 ms for each other one with 100,000 attributes on one element. The
      table is now virtualized sideways (D42), and a row finds its columns by name with one
      lookup for each of its attributes and children, not an allocation for each: a row of
      100,000 attributes takes 16 ms, not 33. The lookup is rebuilt only when the columns
      change, not after each edit. Left: an idle frame still compares the column list
      (0.7 ms at 100,000), and a row still builds a cell for every column, in sight or not
      (16 ms for a row that has them all); far from real files
- [x] Text: a formatted view of a minified file that leaves the file as it is (TEXT-24, TEXT-37 to TEXT-44, D52)
- [x] Help menu: a built-in guide (F1) and About with the version (WIN-4)
- [x] Toolbar after XML Marker's (WIN-5), and File > New (OPEN-22)
- [x] Font, style and size of the text, tree and grid (TEXT-25)
- [x] Themes, step 1 and 2: every colour in one theme; a softer Light, with 1.0's Light kept
      as *Classic* (D29, WIN-8)
- [x] Themes: an example of each in Settings > Appearance (WIN-12)
- [x] Themes: style next to mode, theme files the user can change and share, a native look
      with the system's accent colour and UI font (D29, WIN-9, WIN-10, WIN-16, WIN-17). Left:
      the owner's look at each Native variant and accent colour on Windows, macOS and Linux
- [x] Text: split view, with Split Up, Down, Left and Right, up to 4 views of the document
      (D44, #182; TEXT-28 to TEXT-36)
- [x] UI localization: English (default), German, French, Spanish and Japanese, a file per language, English
      where a text is missing (D45, D46, #183; LANG-1 to LANG-19). The window, the engine's
      messages and the guide are translated; native-speaker review is still pending

Decided 2026-11-22 (D37 to D41 in `docs/decisions.md`):

- [x] Bug: window and pane sizes were lost on exit; now remembered, with Reset layout
      (D38, WIN-3; #146)
- [x] Menus: aligned keys, Navigate and Tools menus, a shorter View (D37, WIN-13, WIN-14)
- [ ] macOS menu bar: the window's menus shown in the system's bar with `muda`, About,
      Settings and Quit in the application menu (D55, WIN-18). Steps 1 and 2 are built and
      tested; the AppKit code is only compiled, never run. Left: the owner's look on a Mac,
      in each language (step 3), then WIN-18 is marked built
- [x] Layout: a ✕ in the corner of every view, one switch with View (D38 item 6, WIN-19)
- [ ] Layout: the preview's position, Text/Tree/Both in its header, folding problems (D38)
- [ ] Layout, later: the cell pane's position, maximize a pane and F6, pictures of the
      layouts in Settings (D38)
- [x] References: rules files in the configuration folder, listed in Settings, each switched
      on and off, with a pattern for its documents; no search beside the document (D41,
      REF-13; #147)
- [x] References: a check of the rules files and an editor for them (D39, D41, REF-14, REF-15;
      #148)
- [x] References: the check's result in the preview's header, beside the file's name (D39,
      the rest of step 2; REF-16)
- [ ] References, later: rules from the selection and a JSON Schema (D39, step 4)

From XML Marker's 2.x change log (observe it, write the rules in `docs/spec/` first; each
needs a spec ID before work starts). Checked against the menus of XML Marker 2.2.0 (the
latest release, 2013) on 2026-11-21; the entries it adds to 1.x are below:

- [x] Bookmarks in text, tree and grid: set (Ctrl+F2), cycle (F2 in the text, F4 anywhere);
      they follow edits. Navigate menu: Toggle, Next, Last, Clear all (TREE-15)
- [ ] New Text and New Json in File > New, next to New DTD (OPEN-22 has New XML; XM-69)
- [ ] Save as with Encoding: a Save As that asks for the encoding, with and without BOM
      (OPEN-8, D23; XM-64 to XM-67). Do better than XML Marker: ask before characters are
      lost, and add no line break
- [ ] View > Line ending: show line breaks as marks in the text (CR, LF, CR LF, mixed); a
      display option only (XM-62)
- [ ] View > Stat: a panel with the time to start, load and parse (XM-63, XM-68); compare
      with `xml-atlas-cli stats`
- [x] Go to line (Ctrl+G) in the text view; also with the line of an error (TEXT-27)
- [ ] Branch selector: a box that shows the selected element as a path and selects another
      element when the path is edited (overlaps XPath; decide whether XPath answers it)
- [ ] Reparse all (F7): the manual form of the index rebuild after text edits (D19). In 2.2
      typing re-parses at once and Reparse showed no change (XM-72): find out what it is for
      before building it
- [ ] Option: the mouse wheel scrolls the tree instead of changing the selection (Options >
      Scroll wheel changes tree selection, on by default in 2.2)
- [ ] Parse this document as DTD (Options, XM-2): observe, then decide whether it is wanted
- [ ] Manual character encoding choice (Options > Character encoding) next to detection
      (OPEN-8); check that the saved file keeps its encoding. In 2.2 the choice changed
      nothing visible (XM-71): find out whether it re-reads or sets the save encoding
- [ ] Grid: a cell with attributes and one text shows the text, not the tag name; check
      against GRID-11 to GRID-13
- [ ] Test cases from 2.1's crash fixes: very large paste, typing in the tree with an
      empty document, deeply nested files, sorting numbers that start with 9
- [ ] Test case from 2.2: Format must never delete comments
- [ ] JSON and TOML: browse and edit them as document kinds, on the same index with a reader
      for each (D57). Decided: strict JSON, JSON first, text edits first and tree edits
      second. Next: a spec in `docs/spec/`. XML Marker shows every JSON value as a string and
      has one root (XM-70). Spec merged (`docs/spec/data.md`, DATA-1 to DATA-17). Built: the JSON
      reader in `crates/xml` with recovery and repeated keys, and in the engine the kind by
      file name, problems and Format and Compact; the CLI reads them. Left: the window (tree,
      text, grid, errors in words), then TOML
- [ ] JSON Schema check: validate a JSON file against a schema, and give the rules file of
      D39 (step 4) one. Later, as its own spec (owner, 2026-12-06)
- [ ] Plain text mode: the editor without highlighting or navigation (low priority; XM-69:
      no tree, no checks)

## Distribution and automation

- [x] Linux `.deb` (Ubuntu, Debian) and `.rpm` (RHEL, Fedora): `cargo xtask package`, built
      against glibc 2.34 (D22), installed and started on Ubuntu 22.04/24.04, Debian 12,
      Rocky Linux 9 and Fedora 43 by `packaging/linux/install-test.sh`
- [x] Windows MSI and zip: `cargo xtask package-windows` (PKG-10 to PKG-12) with WiX 5.0.2,
      installed for the current user and for all users on Windows 11, and 0.1.1 over 0.1.0
      (PKG-5)
- [x] Packages built by CI from a version tag into a draft release (`docs/spec/install.md`,
      PKG-1): first run with `v0.1.3`
- [ ] Windows signing with the employer's certificate, a manual step (PKG-13, PKG-14)
      (*after 1.0*; owner, 2026-11-17)
- [ ] Flatpak (PKG-32), after the `.deb` and `.rpm`
- [ ] macOS DMG (universal, Homebrew cask) with a manual signing and notarization step
      (*after 1.0*, D20): unsigned DMG built by the release workflow (PKG-20); left: opening
      files from Finder, signing (PKG-21), Homebrew cask (PKG-22)
- [x] Settings window: File > Settings… (WIN-11, D31), before the update notice
- [x] Settings in the style of VS Code: search, a block per setting, a marker for changed
      settings (WIN-15, D50)
- [x] Notice when a newer version is released, on by default, with Help > Check now (PKG-7,
      D30)
- [x] Download and install from that notice, through the system's installer (PKG-8, D43);
      still to try by hand: App Center, GNOME Software, Discover, Windows, macOS
- [ ] Bug, to confirm on Windows: the MSI opened over a copy installed for all users probably
      installs a second copy for the current user instead of replacing it (PKG-5, D43). Its
      *Install* button installs per user (`ALLUSERS=2`, `MSIINSTALLPERUSER=1`), and Windows
      Installer upgrades only within the same context. All users under *Advanced* may not
      help: the MSI looks for older versions before that dialog. Until fixed, *Download and
      install* gives such installs the link only (PKG-8)
- [x] MCP server on files: `xml-atlas-cli mcp` (D27, step 1)
- [x] MCP on the documents open in the window: `xml-atlas-cli mcp --window` (D28)
- [ ] Web build (WebAssembly)
