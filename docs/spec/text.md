# Text view

The text view shows the source. The document's text is the truth; tree and grid are views
of it.

## Rules

- **TEXT-1** `[built]` The source is shown in a fixed-width font with line numbers.
- **TEXT-2** `[built]` Tag names, attribute names, attribute values, comments and punctuation
  have different colours, in light and dark themes.
- **TEXT-3** `[done]` Colours are right for comments, CDATA and attribute values that span
  several lines. Each line starts where the line above ended; the first line on screen asks the
  index which node holds its first byte (a binary search) and reads at most that start tag, so
  scrolling anywhere costs the same. Inside CDATA, `<` and quotes are text.
- **TEXT-4** `[built]` A tab is shown as four spaces.
- **TEXT-5** `[done]` Very long lines can be read to the end. A line longer than 4,000 bytes
  is laid out only where it is on screen, so a minified file of one huge line scrolls, is
  clicked and edited like any other. Find, the problems list, and a click in tree or grid,
  scroll sideways to what they show; a selected element without a mark inside it, to its
  `<`. Measured on a 10 MiB file of one line: counting its columns once
  10.7 ms; afterwards each frame under 1.5 ms, also at its end; a typed letter about 2 ms,
  with 2.3 to 3 ms for the frame that shows it.
- **TEXT-6** `[done]` The selected element is highlighted from its `<` to its last `>`, not by
  whole lines, as in XML Marker (XM-22). On lines in between, the highlight covers the text from
  the first to the last non-blank character.
- **TEXT-7** `[built]` Clicking a line selects the innermost element that contains the first
  non-blank character of that line.
- **TEXT-8** `[done]` Every line of a very large file can be reached by scrolling, and every
  wheel notch moves the view by the same amount. The view scrolls by whole lines plus the
  pixels of the top line out of sight, and draws its own scroll bars (`docs/decisions.md`,
  D16). Checked on the 300 MiB fixture (7,033,083 lines): Ctrl+End shows the last line,
  each wheel notch near the end moves 80 px as near the top, dragging the thumb reaches both
  ends. Line numbers stay in place while the text scrolls sideways.
- **TEXT-9** `[done]` The text can be edited: cursor, selection, clipboard, undo. Tree and
  grid follow shortly after each change. TEXT-16 to TEXT-22 say what that means; the design
  is `docs/decisions.md`, D19.
- **TEXT-10** `[done]` While the text is not well-formed, tree and grid keep showing the
  last good state for the broken part, and mark it: the broken element's tree row and its
  grid row are drawn in the error colour, and the problems list (OPEN-13) says where the
  error is. Structured edits stay refused until the text is well-formed again (EDIT-5 to
  EDIT-10). Typing on in the broken part works as anywhere else. The broken element is the
  innermost one whose `<` and end tag the typing left alone. It keeps its children, except
  those whose own bytes were changed (a child whose `<` was deleted goes until the text is
  read again); its own text shows as it is now. A file that was not well-formed when opened
  has no good state to keep: after the pause it shows what opening it would show.
- **TEXT-16** `[done]` Cursor and keys. A click puts the cursor where it was clicked, and
  still selects the element there (TEXT-7, TREE-12). Left and Right move by one character,
  Ctrl+Left and Ctrl+Right by one word; Up and Down by one line, keeping the column they
  started from; Home goes to the first non-blank character of the line, again to the start;
  End to the end of the line; Ctrl+Home and Ctrl+End to the start and end of the document;
  Page Up and Page Down by what fits on screen. Shift with any of them extends the selection.
  The view scrolls to keep the cursor visible. Moving the cursor with the keys does not move
  tree or grid (TREE-12).
- **TEXT-17** `[done]` Selection and typing. Dragging selects; Shift+click extends;
  double-click selects a word, triple-click the line; Ctrl+A, or Edit > Select All, selects
  all. Typing replaces the selection, or inserts at the cursor. Backspace and Delete remove the selection, or one
  character; Ctrl+Backspace and Ctrl+Delete one word. Enter inserts the file's line ending
  (CRLF in a CRLF file, as EDIT-5), followed by the indentation of the line it was pressed on.
  Tab inserts one indent as the Format options (FMT-10, FMT-15) give it: spaces, or a tab
  only when the options say to indent with tabs.
- **TEXT-18** `[done]` Clipboard: Edit > Cut, Copy and Paste, also Ctrl+X, Ctrl+C and
  Ctrl+V. Copy takes the selected text as UTF-8, with the file's line endings; a byte that is
  not valid UTF-8 goes to the clipboard as `�`, as the view shows it. Paste inserts the
  clipboard text with each line break written as the file's line ending, the one the file
  had last even when the text holds no line break any more (Select All, Cut, Paste gives the
  file back). Cut and Paste are one undo step each, never joined with typing (TEXT-20).
- **TEXT-19** `[done]` Input methods: dead keys, compose sequences and input method
  editors (Chinese, Japanese, Korean) work. While composing, the text being composed is shown
  underlined at the cursor, the part being worked on underlined more heavily; only what is
  committed goes into the document, as typing (TEXT-20). A click in the text, or leaving the
  text view, ends the composition without committing it. The input method's window opens at
  the cursor.
- **TEXT-20** `[done]` Undo while typing goes word by word (EDIT-1): a word typed after a
  space or punctuation starts a new undo step, so `Grüße, Welt` is undone as `Welt`, then
  `Grüße, `. A run of Backspace or Delete is one step. A step also ends when the cursor is
  moved by a click or a key, when typing turns into deleting or back, after a pause of one
  second, when the document is saved, and before any other command (Format, Replace, a
  structured edit). Undo and redo put the cursor where the change was.
- **TEXT-21** `[done]` Bytes are kept. Only the bytes typed, deleted or pasted change
  (`AGENTS.md`, rule 7). The cursor is never inside a UTF-8 character, never between the CR
  and LF of a CRLF line ending, and never before a byte order mark. A byte that is not valid
  UTF-8 is shown as `�`, counts as one character, and stays as it was unless it is deleted.
- **TEXT-22** `[done]` Speed while typing. Each key shows its change in the text at once,
  on the owner's file sizes (about 10 MiB) within one frame. Tree and grid catch up at once
  when the change stays inside one well-formed element; when it breaks one, they keep the
  last good state (TEXT-10) and the whole document is read again after a pause in typing of
  half a second, off the UI thread above 20 MiB. Tree and grid follow a key by the nodes it
  replaced, without being built again, so a key costs what it changes, not the size of the
  file. Measured in the app (release build, keys near the start of the file, the worst
  case): 1.4 to 2.3 ms on 10 MiB and 17 to 25 ms on 100 MiB, whether the key breaks an
  element or not. On 100 MiB that is moving the text after the key in memory (D10) and the
  index (7 to 13 ms); tree and grid add nothing measurable. A sorted grid is not sorted
  again while typing, so a row does not jump away under the cursor. Still open: copying
  the text for the worker thread costs 54 ms on 100 MiB, once per pause, on the UI thread.
- **TEXT-23** `[built]` Minified files. A file is minified when a line is longer than 4,000
  bytes (TEXT-5) and holds at least ten tags, so one long text or attribute value does not
  count. Such a file opens with word wrap on (TEXT-13) for its tab only; Alt+Z still turns
  it off there, and the setting for other files stays as it was. A notice above the views
  says the file is minified and offers Format (FMT-1), which is one undo step and saves
  nothing by itself, *Show formatted* (TEXT-24), and Dismiss. A file that is not well-formed gets the notice without
  Format (FMT-7). After a Format, from the notice or the Edit menu, the notice goes, and the
  tab wraps as the setting says. Undoing the Format brings neither back. Telling a minified
  file costs 1.8 ms on the 100 MiB fixture and 5.8 ms on 300 MiB (release build, once when
  the tab opens): line lengths come from the line index, and only long lines are searched.
- **TEXT-25** `[built]` View > Font… chooses the font, its style and its size of the views,
  so they read better: the text, the tree, the grid and the cell pane; menus and dialogs
  keep egui's font. Rows grow with the size. With the built-in font, tree and grid keep
  egui's proportional font at the chosen size; until something is chosen they look as
  before. The fonts listed are the system's monospaced ones, as the text view places
  characters by columns: a font counts when `i`, `M`, `0`, `<`,
  `"` and `W` are equally wide. *Hack (built in)*, egui's own, is the default, in Regular at
  13 pt. Style offers Regular, Bold, Italic and Bold Italic where the font has them. Size
  is 8 to 40 points. OK uses the choice, Cancel leaves it, Default goes back to Hack at 13.
  Characters the font lacks come from egui's monospaced fonts. The choice is remembered
  (WIN-3) with the font file it was found in, so starting costs no search: a start with a
  chosen font took 0.04 ms for it instead of about 50 ms (DejaVu Sans Mono Bold, this
  machine). A file that is gone, or now holds another family, is looked up again; a font
  not found leaves Hack and says so in the log. Listing the fonts takes about 0.6 s for this
  machine's 53 monospaced families, on a thread of its own while the dialog shows that it
  is looking. XML Marker has Options > Font (XM-2).
- **TEXT-11** `[done]` What is clicked inside the selection gets a second, outlined highlight
  of its own, inside the first (XM-37): a grid row or a cell that stands for a child element,
  and in the tree a text row or an attribute row (just its `name="value"`).
- **TEXT-12** `[done]` Find (Ctrl+F, or Edit > Find) opens a bar above the text with match
  case and whole word (XM-46). Enter or F3 finds the next match, Shift+Enter or Shift+F3 the
  previous one, and the search continues from the other end when it reaches one. The query is
  plain text; without match case, case is ignored by Unicode rules (`SÖHNE` finds `Söhne`).
  Whole word means the characters next to the match are not letters, digits or `_`. A match
  selects the element that contains it, so tree and grid follow, and is outlined in the text
  (TEXT-11). The bar shows how many matches the document has and, while a match it found is
  outlined, which one that is: `3 of 120 matches` (issue #102). Escape closes it. The CLI has
  the same search: `xml-atlas-cli find FILE TEXT [--match-case] [--whole-word] [--within
  PATH]`.
- **TEXT-14** `[done]` Replace and Replace All (XM-46): Ctrl+H, or Edit > Replace, opens the
  Find bar with a Replace row; the same options as Find. Replace replaces the outlined match
  and finds the next; when nothing is outlined, or the outlined text is no longer a match, it
  only finds, so the first press shows what the next replaces. Enter in the replacement field
  is Replace. Replace All replaces every match in the whole document, or with *In
  selection* only inside the text selected in the text view or, when none is, inside the
  element selected in tree or grid (its tags included); the text selection then covers the
  replaced text. Like Find, Replace
  works on the whole source, tags and attribute names too, and inserts the replacement as
  typed (the owner's choice, 2026-11-15). When that leaves the document not well-formed, the
  status bar says so, and the problems list shows where. Replace All is one undo step. The
  CLI has it too: `xml-atlas-cli replace FILE TEXT WITH [--match-case] [--whole-word]
  [--within PATH] [-o OUT]`, which refuses a result that is not well-formed.
- **TEXT-15** `[planned]` Regular expressions, and search by element name or attribute value.
- **TEXT-26** `[done]` Find in element: the tree's right-click menu of an element, Edit > Find
  in element…, or Ctrl+Shift+F on the selected element opens the Find bar keeping to that
  element, its tags included, and the bar says which (`in /orders/order[2]`). A match lies
  wholly inside it; the count and position (TEXT-12) are of its matches, and the search
  continues from its other end. A match still selects the element that contains it, and Find
  keeps to the element; edits move it with its element, and deleting it ends it. Replace All
  then replaces only inside it. The ✕ next to it, Ctrl+F, Edit > Find… and closing the bar
  return to the whole document. The CLI's `find --within PATH` and the agents' `find` with
  `within` do the same. Asked for in issue #104.
- **TEXT-27** `[done]` Go to line: Navigate > Go to line… or Ctrl+G opens a bar above the text with
  one field, hinted with the number of lines. `12` goes to the start of line 12 and `12:5` to
  its column 5, both from 1; columns are display columns as the status bar's are (TEXT-4), and
  past the end of a short line is its end. Enter moves the text cursor there, scrolls it into
  view and gives the keyboard back to the text; Escape closes the bar the same way. A number
  below 1, past the last line or not a number is not followed: the bar says why and stays
  open. When the document has an error the hint is its line, and Enter on an empty field goes
  there. The parsing is `text::go_to` in the engine. Moving the cursor does not select an
  element (TREE-12).
- **TEXT-13** `[done]` Word wrap: View > Word wrap, or Alt+Z, turns it on and off for every
  tab, remembered with the other settings; off at first. In a tab with a word wrap of its own
  (TEXT-23) the View entry reads *Word wrap in this tab* and switches only that tab;
  Settings has *Word wrap in every tab*. Lines wrap at the view's width,
  after a blank or before a `<`, at the last such place that fits; a word wider than the view
  is cut where the row is full. Blanks at a break stay at the end of the row, so each row
  starts with something visible. Rows count characters as the view does (TEXT-4, TEXT-21);
  wide characters such as CJK can reach a little past the edge. The line number is on a
  line's first row. Up and Down move by rows, keeping the column in the row; Page Up and Page
  Down by the rows on screen; Home and End stay on the whole line. The wheel moves row by
  row, also through a minified file's single line, and stops at the last row. The scroll bar
  counts lines, and rows within the line at the top, so it also scrolls a one-line file.
  A wrapped view does not scroll sideways. Find, the problems list, and a click in tree or
  grid go to the row where what they show starts, not to its line's first row. Only the lines on screen are wrapped each frame;
  a line longer than 4,000 bytes keeps its rows, and typing in it works out a few rows again,
  not the line. Measured on a 13 MiB file of one line (release build): wrapping it 22 to
  25 ms once (again when the view's width changes), then a typed letter about 0.1 ms and
  the text view's frame 0.19 ms median and 2.6 ms at most while scrolling; on the 100 MiB
  fixture 0.12 ms median, against 0.10 ms without wrap.
  A new width breaks a long line anew: a row is measured and searched as a whole when it is
  well-formed UTF-8 without tabs (the same rows as going character by character, tested),
  1.6 to 3.2 times faster than character by character (50 MiB of one line: 95 to 35 ms for
  ASCII, 92 to 57 ms with non-ASCII text once in 160 bytes; 1 MiB: 2.6 to 0.8 ms). With a line of 4 MiB or more the
  new width is held back until it has stayed the same for 150 ms, so resizing the window does
  not break the line at every width it passes; the rows are the old width's meanwhile.

### Split view (D44)

- **TEXT-28** `[built]` Split view: View > Split, and the text's right-click menu, offer
  *Split Up*, *Split Down*, *Split Left* and *Split Right*. Each halves the active view
  (TEXT-30) and puts the new view on that side: *Split Down* puts it below. Every view shows
  the tab's own document. A tab has at most 4 views; with 4 the commands are greyed out. Any
  view can be split again, in any direction, so views stand in rows and columns inside each
  other. The border between two views can be dragged; a view keeps at least 3 rows and 20
  columns of text. The commands have no keys. A split button, a frame halved, splits as in
  other editors: a click splits right, Alt+click down, and while Alt is held the button
  shows the frame halved across. With one view it sits in the text's top right corner,
  beside the scroll bar; with several, at the right of each view's header (TEXT-30).
- **TEXT-29** `[built]` A new view starts where the split one is: the same top line, the
  same sideways scroll, the same cursor and selection. After that each view has its own
  scroll position, cursor and text selection, and with word wrap its own rows, at its own
  width. Word wrap stays one choice per tab (TEXT-13, TEXT-23), for all its views.
- **TEXT-30** `[built]` The view last typed or clicked in is the *active* view; a new view
  is active. With more than one view, each has a header, as an editor's tab: the file's
  name, with ` *` while it has unsaved changes as in the tab bar, its ✕ (TEXT-32) and the
  split button. The active view's header is on the text's ground with a 2-pixel line across
  its top, in a colour each theme gives it; the others are on the window's ground, their
  name dimmed. A click in a header makes its view active. The tree, the grid, the problems list, Find, Replace, Go to
  line, the XPath results and the agents' changes (D28) act on the active view and scroll only
  it; so do the Edit menu's commands.
- **TEXT-31** `[built]` Shared by all views of a tab: the selected element and what is marked
  inside it (TEXT-6, TEXT-11), highlighted in every view that shows them; a click on a line in
  any view selects its element (TEXT-7). Text typed in one view shows at once in the others;
  each keeps the same text at its top line, as lines are added or removed above it, and its
  cursor stays on the same text. Undo and redo are one history per tab, and put the cursor in
  the active view.
- **TEXT-32** `[built]` With more than one view, each has a ✕ after the name in its header, and
  the right-click menu offers *Close view*. Closing a view gives its room to the other half
  of the split that made it; if it was active, the view that takes the room becomes active.
  The last view has no ✕.
- **TEXT-33** `[built]` The text's right-click menu holds Cut, Copy, Paste and Select All
  (TEXT-17, TEXT-18), the *Split* submenu, and with more than one view *Close view*. A
  right-click outside the text selection first moves the cursor there, as a left click does.
- **TEXT-34** `[built]` Only a document's own tab splits. In compare and merge tabs (DIFF-11,
  DIFF-36) *Split* is greyed out. The Find and Go to line bars, the minified notice and the
  problems list stay one per tab, above and below all of its views.
- **TEXT-35** `[built]` The split is not remembered after quitting; each tab keeps its own
  while the program runs.
- **TEXT-36** `[built]` Cost: with one view the text view does what it does today. Each further
  view draws only its own rows on screen, so a frame costs more with each view, never with
  the size of the file. Opening a file does no more work, and a split allocates nothing per
  line: the long lines' columns (TEXT-5) are counted once per tab, for all its views.
  Measured on the 100 MiB fixture (release build, 1280 × 820, the active view scrolling a
  line a frame, median of 100 frames): one view, with its split button, 82 to 85 µs, on
  `main` 80 to 84 µs; with headers, two views 147 to 156 µs, three 211 to 215 µs, four 209
  to 216 µs.

### Formatted view (D52)

- **TEXT-24** `[built]` A formatted view: View > Formatted view shows the tab's document
  indented, as Format would write it, without changing a byte of it. It is for a minified
  file above all, but works for any well-formed document. It is a choice per tab, for all
  its views, as word wrap is (TEXT-29). The minified notice (TEXT-23) offers *Show
  formatted*. Nothing turns it on by itself, and it is not remembered after quitting. While
  it is on, the View entry is checked and a notice above the views says *Formatted view: the
  file's text is not changed* with *Show the file's text*, which turns it off.
- **TEXT-37** `[done]` What it shows. The rows read as Format's result would, with the
  Format options in force (FMT-10, FMT-11, or the document's own, FMT-15), except that
  comments are always shown and text is never trimmed, whatever *Remove comments* and *Trim
  text* say (FMT-12, FMT-13): the view shows the file, not a cleaned copy. Each character
  shown is one of the file's own, in the file's order, but for the line breaks and indents
  the view adds where Format would add them; whitespace that Format would replace is not
  shown. Text, CDATA, mixed content and `xml:space="preserve"` are shown as they are in the
  file, with their own line breaks (FMT-2, FMT-3). A test formats the corpus with Format
  and checks that the view's rows are the same lines, with the default options and with
  tabs and one attribute per tag line. Colours are as in the text (TEXT-2,
  TEXT-3). Word wrap does not apply: Alt+Z and View > Word wrap are greyed out while the
  view is on, and a long row, such as a long text, scrolls sideways (TEXT-5).
- **TEXT-38** `[built]` It cannot be typed into. Typing, Enter, Backspace, Delete, Cut,
  Paste, Replace and the input method change nothing in it, and the first such key shows a
  note in the notice: *The formatted view cannot be edited*, with *Show the file's text* and
  *Format* (FMT-1, one undo step, after which the file's text is shown). Everything else
  that changes the document works as before, and the view follows: tree and grid edits,
  Format, Compact, undo and redo (one history, TEXT-31), and the agents' changes (D28).
  Selecting, Copy, Select All, Find, Go to line, the problems list, bookmarks and XPath
  work as in the file's text. This is the one exception to "no read-only mode" (Decided).
- **TEXT-39** `[built]` Line numbers. The gutter numbers the view's rows from 1, in a
  dimmer colour than the file's line numbers, so that they are not taken for them. The
  status bar, the problems list, Go to line (TEXT-27) and the CLI keep giving the file's
  line and column: in a file of one line, *Line 1, column 523,411*. Go to line goes to that
  place in the file and shows the row that holds it.
- **TEXT-40** `[built]` Positions. The cursor, the text selection and every mark stay byte
  offsets in the file (D19). A place in an added line break or indent is the file's
  position between the two nodes it separates. A click on a row selects the innermost
  element of its first non-blank character (TEXT-7). Tree, grid, Find and the problems list
  scroll the active view to the row with what they show, highlighted as in the text (TEXT-6,
  TEXT-11). Turning the view on or off keeps the selected element and the cursor, and the
  element at the top of the view stays at the top. Where one row ends at the byte the next
  starts at, as in a file of one line, that byte is shown at the start of the next row;
  Left from there goes to before the last character of the row above, and Right back.
- **TEXT-41** `[done]` Copy copies the selection as shown, with the added line breaks and
  indents, in the file's line-ending style (FMT-5; LF for a file of one line).
- **TEXT-42** `[built]` A document that is not well-formed has no formatted view, as it
  cannot be formatted (FMT-7): View > Formatted view is greyed out and says why on hover,
  and the minified notice does not offer it. If the document stops being well-formed while
  the view is on, by an undo or an agent's change, the tab goes back to the file's text and
  a note says why. The view does not come back by itself.
- **TEXT-43** `[built]` Only a document's own tab has it; in compare and merge tabs it is
  greyed out (TEXT-34).
- **TEXT-44** `[done]` Cost. Opening a file does no more than before. Turning the view on
  reads the index once and keeps, every 1,024th node that starts a row, the row that node
  starts on: not a row per node, and no formatted copy of the text. A frame finds the first
  node on screen through those marks and builds only the rows it shows (`AGENTS.md`
  rule 2). An edit made while the view is on (tree, grid, undo, an agent) makes the marks
  again for the whole document, not from the changed node on as first planned: it takes as
  long as turning the view on. Measured 2026-12-03 on Linux (Ryzen, release build), on the
  100 MiB fixture and on a compacted copy of it (one line), both 3,614,755 rows:
  - making the rows: 89 to 91 ms (median of 5, engine test `layout_cost`); turning the view
    on in the window the first time, with what it reads for the first time, 116 to 120 ms
    (`formatted_frame_cost`). The goal was under 100 ms: met when repeated, not the first
    time;
  - the marks take 37 KB (2,292 of them); the goal was under 10 MB;
  - the 60 rows of a screen are found in about 26 µs, the row of a byte in about 24 µs;
  - a frame scrolling a row at a time (1280 × 820, median of 100): 131 µs on both files,
    against 86 µs for the file's text of the fixture and 129 µs for the compacted copy's
    text, wrapped. The goal was within a few tenths of a millisecond: met.

## Acceptance tests

- Open a file whose comments contain umlauts and CJK characters: no crash, text is intact.
- Click line 1,000,000 of the 100 MiB fixture: the tree shows the element on that line.
- In a CRLF file with a byte order mark, Ctrl+H, find `total`, replace with `sum`: Enter
  outlines the first `total`, Enter again replaces it and the status bar warns that the
  document is no longer well-formed. Replace All replaces the other five; one Ctrl+Z undoes
  them, a second the first, and the file is byte for byte as before.
- Select one `order`, tick *In selected element*, Replace All: only that order's tags change.
- Open `crates/engine/tests/corpus/one_line.xml` and click row `b` in the grid: only
  `<b><c/><c/></b>` is outlined, inside the root's highlight.
- Click an attribute row in the tree: only that attribute's `name="value"` is outlined.
- In the 100 MiB fixture, find `Customer 49857`: the bar says 4 matches. Enter goes to line 6
  and selects that `name`, 1 of 4 matches; Shift+F3 then continues from the bottom to line
  2,060,923, 4 of 4 matches. A click in the grid leaves only 4 matches.
- Find `söhne` in `crates/engine/tests/corpus/utf8_bom_crlf.xml`: one match, `Söhne`.
- In the 100 MiB fixture, right-click `order` 100,000 in the tree > Find in element…, find
  `order`: 2 matches, its start and end tag; F3 three times goes 1, 2, then 1 of 2 matches,
  continued from the element's start. ✕: 422,768 matches.
- In `utf8_bom_crlf.xml`, put the cursor after `Söhne`, press Backspace twice and type `ne`:
  the text reads `Söhne` again, the file saves byte for byte as before, and one Ctrl+Z undoes
  the typing, a second the deleting.
- In the same file, Ctrl+Home, then Left: the cursor stays before the first `<`, after the
  byte order mark. End on a line, then Right: the cursor goes to the start of the next line in
  one step, over CR and LF.
- In the 100 MiB fixture, type `<` inside a customer's name: the letter appears at once, that
  order's tree row turns to the error colour, and the problems list names the line. Delete
  the `<`: within about a second tree and grid are as before, with the same row selected.
- Type `ü` with a dead key and `日本` with an input method: both arrive as typed.
- Open a minified file of one long line and press Alt+Z: it wraps at the view's width,
  coloured as without wrap. Ctrl+End shows its last row at the bottom; Up moves one row and
  keeps the column; typing a letter shows at once. Alt+Z again types no `z`. Select the last
  element in the tree: the text shows the row with its `<`, highlighted. Alt+Z, select the
  first element and then the last again: the line scrolls sideways to it.
- Open a minified file with word wrap off in View: it opens wrapped, with a notice that it is
  minified. Alt+Z unwraps it; another, formatted file in a second tab is not wrapped.
  Format in the notice: each element is on its own line, the notice is gone, and Ctrl+Z puts
  the one line back.
- In the 100 MiB fixture, put the cursor on line 1,000, then View > Split > Split Down: two
  views, both at line 1,000, the lower one marked active. Scroll the lower one to the end:
  the upper one stays. Click `order` 5 in the tree: only the lower view moves to it. Type a
  newline at line 10 in the upper view: the lower view shows the same text as before, one
  line number higher.
- Split three more times: the fourth split leaves *Split* greyed out. Close the views one by
  one with their ✕: the last view has none, and shows the text as before the splits.
- In `utf8_bom_crlf.xml`, split, select `Söhne` in one view and Ctrl+X: both views show the
  text without it; Ctrl+Z brings it back in both, and the file saves byte for byte as before.
- Open a compare tab: View > Split is greyed out.

- Compact the 100 MiB fixture into a new file with `xml-atlas-cli compact` and open it: the
  minified notice offers *Show formatted*. Click it: the text is indented as Format would
  make it, the gutter numbers rows, the tab has no ` *`. Type a letter: nothing is typed, and
  the notice says the view cannot be edited. Click `order` 100,000 in the tree: the view
  shows its row, highlighted, and the status bar says line 1 and its column. *Show the
  file's text*: the one long line, at the same element. Save: the file is byte for byte as
  before.
- In the formatted view of a minified copy of `utf8_bom_crlf.xml`, rename `Söhne`'s
  element in the tree: its row shows the new name; Ctrl+Z puts the old one back. Select two
  rows and copy: the clipboard holds them indented, with a line break between them.
- Break a minified file by typing `<` into its text: View > Formatted view is greyed out and
  says why.
- With the formatted view on, split the view: both views show rows, each scrolled on its
  own; close one, and the other is where it was.

## Seen in the reference programs

Details and limits in `reference.md`.

- XML Marker's text is editable and coloured, in a proportional font, without line numbers
  and without word wrap (XM-40). TEXT-1 differs on purpose; TEXT-13 adds wrap. The Qt XML
  Atlas has a fixed-width font and line numbers (QT-12).
- Moving the cursor in XML Marker moves nothing else; tree and grid follow on Ctrl+L (XM-41,
  XM-42). TEXT-7 and TREE-12 follow a click, not typing.
- XML Marker re-parses on every keystroke and the tree comes back collapsed with nothing
  selected (XM-44). The Qt XML Atlas does the same and comes back fully expanded (QT-8). That
  cannot work at 100 MiB, where indexing alone takes 0.3 s; TEXT-9 says "shortly after" and
  must keep selection and expansion.
- While the text is broken, XML Marker shows an error list and either a complete tree or an
  empty one, depending on the error (XM-11, XM-12). TEXT-10 asks for better.
- XML Marker highlights the selected element's exact extent, from `<` to `>`, with an outline;
  a click in the grid adds a second highlight inside it (XM-22, XM-37). TEXT-6 and TEXT-11
  follow.
- Find and Replace in XML Marker: whole word, match case, up or down, replace in selection or
  whole file, replace all. No regular expressions, no search in tree or grid (XM-46). The Qt
  XML Atlas finds plain text only (QT-9). TEXT-12 starts from XML Marker's set.
- XML Marker's text menu has structural commands: Insert Tag, Insert Attribute, Comment Out
  Selection, Mark Selection With Tag (XM-45). The owner does not use them.

## Decided

- Exact-extent highlight (TEXT-6) and a second highlight for the grid (TEXT-11).
- Find and Replace as in XML Marker first, more later (TEXT-12).
- Word wrap (TEXT-13).
- Daily editing is plain: type, cut, copy, paste. The structural commands of XM-45 are not
  needed.
- Cut, copy and paste are those of the text view, as in XML Marker; copying whole elements in
  tree and grid may come later. (Owner, 2026-11-15.)
- Enter keeps the line's indentation; Tab inserts one indent from the Format options, not a
  tab character. (Owner, 2026-11-15.)
- The text is editable as soon as a file opens; there is no read-only mode. (Owner,
  2026-11-15.) The formatted view is the one exception (TEXT-38). (Owner, 2026-12-03.)
- Undo goes word by word while typing (TEXT-20), as code editors do. (Owner, 2026-11-15.)
- A font, style and size for the text, the tree and the grid, monospaced fonts only
  (TEXT-25). (Owner, 2026-11-17: first the text view only, then all three, for
  readability.)
- Minified files open wrapped, with a notice that offers Format (TEXT-23); a formatted view
  that leaves the file as it is comes after 1.0 (TEXT-24). (Owner, 2026-11-17.)
- The formatted view cannot be typed into; it is turned on from View > Formatted view, for
  any well-formed document, or from the minified notice, never by itself; its gutter
  numbers its rows, and the status bar keeps the file's line and column (TEXT-24 to
  TEXT-44, D52). (Owner, 2026-12-03.)

## Questions

- Should each view of a split choose for itself, so that the file's text and the formatted
  view can be seen side by side? TEXT-24 makes it one choice per tab, as word wrap is.
- Should Copy in the formatted view copy the file's own bytes instead of what is shown
  (TEXT-41)?
- Should a setting open minified files in the formatted view, once it has been used for a
  while?
