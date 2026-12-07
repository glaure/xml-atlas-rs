# XML Atlas Help

XML Atlas opens large XML files quickly and shows each as a tree, a grid and the source text.
All three show the same document, and a change in one shows in the others. JSON and TOML
files open in the same way.

## Opening files

- File > New (Ctrl+N) starts an untitled document; saving asks for its name.
- File > Open (Ctrl+O), drop files onto the window, or name them on the command line. On
  macOS, double-click them in Finder or drop them on the Dock icon.
- Each file opens in a tab of its own. Ctrl+Tab and Ctrl+Shift+Tab switch tabs, Ctrl+W
  closes one. File > Open Recent lists the last files.
- Files in other encodings than UTF-8 (Latin-1, UTF-16 and others) open as they are and are
  saved in their own encoding.
- A file that is not well-formed still opens. The problems list under the text names each
  error; click one to go there.
- When another program changes the open file, a notice above the views offers to reload it.
- A minified file, its elements on one long line, opens with word wrap on and a notice that
  offers to format it, or to show it formatted without changing it.

## JSON and TOML files

- A file ending in `.json`, `.geojson`, `.jsonld` or `.webmanifest` opens as JSON; one ending
  in `.toml`, and `Cargo.lock`, as TOML. File > New JSON and New TOML start an empty one.
- JSON is strict: a comment or a trailing comma is an error. A file with errors still opens.
- The tree of a TOML file follows its layout: each `[table]` and `[[table]]` is a row.
- Selecting an array of objects, or a `[[table]]`, shows a grid with a column for each key.
- In the tree, Enter or a double-click changes a value and F2 renames a key; Del, Ctrl+D and
  Alt+Shift+Up and Down delete, duplicate and move. Edit > Value has the same commands. In the
  grid, F2 or a double-click edits a cell.
- A string stays a string. Another value takes any value you type, such as `null`, `5` or
  `"text"` in quotes. New members and items are added in the text.
- Deleting a TOML table takes its keys, the tables under it and the comment right above it.
  Of the tables only `[[tables]]` can be duplicated and moved.
- Format and Compact work for JSON, not for TOML. XPath, the diagram, references, schemas,
  taking differences and merging are for XML only.
- Comparing two JSON or two TOML files compares their data: layout and the order of keys are
  not differences, and neither is a TOML comment.

## The menus

- File: new, open, save, close, Settings and quit.
- Edit: undo and redo, the clipboard, Find and Replace, and Element for Rename, Delete,
  Duplicate and Move up and down.
- View: the layout, which panes are shown, the tree's options, word wrap, split views, the
  toolbar, the font and the theme.
- Navigate: drill up and down, go to a reference's target or to a line, switch tabs, and
  bookmarks.
- Tools: XPath, Compare with and Compare with revision, Format and Compact, and
  References.
- An entry that does not apply is greyed out; resting the pointer on it says why.

## The toolbar

Under the menu: New, Open, Save, Cut, Copy, Paste, Undo, Redo, Find, XPath, Drill Up, Drill Down,
Format and Diagram. Resting the pointer on a button names it. View > Toolbar hides it.

## The tree

- Shows the elements, with attributes and text as rows of their own (View > Attributes in the
  tree turns attribute rows off).
- Click an element to select it: the grid shows its children, the text highlights it.
- Arrow keys move and expand; Home, End, Page Up and Page Down jump. Alt+Up and Alt+Down
  drill up to the parent and down into the selection.
- Right-click an element for Rename (F2), Delete (Del), Duplicate (Ctrl+D), and Move up and
  down (Alt+Shift+Up and Alt+Shift+Down). Edit > Element has the same commands.

## The grid

- Shows the selected element's children as rows. Their attributes (`@name`) and child
  elements are the columns. A cell that stands for child elements shows their name and count.
- An empty cell is an empty value; a hatched cell has no such attribute or child.
- Click a header to sort by that column; click again to reverse; `#` returns to document
  order. Right-click a header to hide columns.
- Double-click a row, or press Enter, to open it. Backspace goes back to the parent.
- Click a cell and press F2 to edit its value; one over 100,000 characters is edited in the
  text instead. The cell pane beside the grid shows the clicked cell in full, up to 100,000
  characters; *Copy whole value* copies a longer one (View turns the pane off).

## The diagram

- View > Diagram (Ctrl+Shift+D) shows the structure of the document in the grid's place: one
  box per path of element names, such as `orders/order/items/item`, with how many elements
  have it, the names of their attributes, and `text` when they hold text. It is read when you
  first show it, and again shortly after an edit.
- Click a box to select the first element with that path; click it again, or press F3, for
  the next one. The box of the element selected in the tree, grid or text is marked.
- The small circle right of a box collapses its children, and opens them again. Each tab
  remembers what is collapsed.
- Drag or use the wheel to move around; Ctrl+wheel zooms, Ctrl+0 goes back to 100 %.
- A document that nests one element in itself (sections in sections) has a path per depth;
  the diagram shows the first 2,000 paths and says when there are more.

## The text

- The source, with colours. Type in it as in any editor; tree and grid follow.
- Clicking a line selects its element in the tree.
- Alt+Z turns word wrap on and off. Very long lines can be read to the end either way.
- View > Formatted view shows the document indented, as Format would write it, without
  changing a byte of the file. It cannot be typed into: Show the file's text, in the notice
  above, goes back. The numbers beside it count its rows; the status bar still gives the
  file's line and column. Copy copies the rows as they are shown.
- View > Font… chooses the font, style and size of the text, the tree and the grid. Only
  monospaced fonts are listed.
- View > Split, or Split in the text's right-click menu, shows the document in a second view
  above, below, left or right of the one you used last: up to 4 views, each scrolled on its
  own. The split button in the text's top right corner does the same: a click splits right,
  Alt+click down. Each view then has a header with the file's name; the tree, the grid,
  Find and Go to line act on the view last clicked or typed in, whose header is
  highlighted. Drag the borders between views; the cross after the name closes a view.

## References

- For files with references of their own, described in rules files. Off until you turn on
  Tools > References > Resolve references.
- File > Settings > References lists the rules files. Import one or make a new one, switch it
  on and say in Use for which documents it is for: `catalog*.xml` by name, `*/XML/*catalog.xml`
  by path, `*` for every document. Of several for one document the upper one is used.
- A rules file lying beside an XML file is not used: import it.
- Edit (in that list) or Edit rules (in the preview) opens a rules file with a check below
  it: mistakes with their line, and how often each rule matches in the document shown.
  Insert adds a template at the cursor; Ctrl+S in the text saves the rules, not the document.
  The preview's header shows the check's result; click it to edit.
- An example: `{"includes": [{"element": "Include", "attribute": "src"}], "contexts":
  {"Shared": {"path": "/Doc/Shared"}}}` makes `<Include src="Shared:Parts"/>` stand for the
  `Parts` inside `/Doc/Shared`. `includes` names the elements that are references and the
  attribute that says where to; `contexts` gives the names before the colon a place.
- Then F12 goes to what the selected reference finds, and references that find nothing are
  listed as problems.
- Tools > References > Preview with references resolved shows the selected element resolved; Preview tree
  shows that as a tree. The file is never changed.

## Find and Replace

- Ctrl+F finds, Ctrl+H finds and replaces. Enter or F3 goes to the next match, Shift+Enter or
  Shift+F3 to the previous one. Match case and whole word are in the find bar.
- Replace inserts the replacement as typed, in tags and names too. When that breaks the
  document, the status bar says so and the problems list shows where; Ctrl+Z undoes it.
  Replace All is one undo step.

## XPath

- Tools > XPath (Ctrl+Shift+X) opens a query bar for an XPath 1.0 expression, such as
  `//order[@status='open']`, `count(//item)` or `//order[@id='42']/customer/name`. Enter
  runs it; the list button holds the expressions run before. In the empty field, Tab takes
  the example it shows. While you type, the bar says
  whether the expression is valid; a wrong one is framed in red, the place where it goes
  wrong is underlined, and the message says what is expected there.
- The nodes it selects are listed at the bottom with their line, path and value. Click one to
  go to it; F3 and Shift+F3 step through them while the bar is open. A number, text or
  true/false is shown in the bar.
- A long query shows a spinner; Stop ends it. After an edit, Enter runs the query again.
- Names without a prefix also match elements in the default namespace of the root element.
  Text that is only whitespace between elements is not a node.

## Schemas

- A document that names its XML Schema in `xsi:schemaLocation` or
  `xsi:noNamespaceSchemaLocation` is checked against it by itself: after it opens and after
  each pause in typing. A relative location is read from the document's folder.
- Errors go to the problems list, marked *Schema:*, at the element or attribute they are
  about. The status bar says *Valid*, how many schema errors there are, or *No schema*;
  click it to go to the first error, or to Settings > Schemas.
- Settings > Schemas lists schemas to use in place of the one a document names: Add… one,
  and give it the documents it is for under Use for, as for rules files. The first one
  that is on and names the document is used.
- Nothing is fetched from the web. A schema that imports `https://…` is read from a local
  copy: map the start of the address to a folder under Web addresses.
- `xml-atlas-cli validate FILE` does the same on the command line; `--schema` gives the
  schema.

## Comparing files

- Tools > Compare with… compares the document with another file by structure: layout is not
  a difference, so a file and its formatted copy have none. Whitespace between tags, the
  order of attributes, quotes, line endings, the encoding and how a character is written
  are ignored.
- Tools > Compare tabs (Ctrl+Shift+M) compares two open tabs: choose the second with
  Ctrl+click, or use Compare with in a tab's right-click menu. For XML, a difference can be
  taken in either direction.
- Tools > Compare with revision… compares the document with an earlier version of its file in
  git: pick the index, the file on disk or a commit from the list, newest first. Git is only
  read; nothing in the repository changes.
- The differences are listed on the left and marked in both trees and texts: a green plus for
  what only the right file has, a red minus for what only the left one has, an amber tilde for
  what changed. Click one, or press F8 and Shift+F8 for the next and the previous; the trees
  open up to it.
- Ignore comments and Ignore processing instructions, above the texts, leave those out and
  compare again.
- Scroll together, on by default, keeps both sides at the same place: scrolling one text
  scrolls the other, and an element chosen in one tree is chosen in the other too. Where a
  part is only on one side, the other side waits while it passes.
- Take from the other side makes the chosen difference in your document as it is there;
  Take all takes every difference in one step. Only your document changes: the other file or
  revision is only read. Each take can be undone, and the comparison follows your document.
  An element that only one side has is taken whole.
- Both texts are read only. Close comparison goes back to the document. The comparison
  belongs to its tab and closes with it.
- Tools > Merge files… merges two files into a new one: mine and theirs, and optionally the
  base, the earlier version both were changed from. The result is a new tab and starts as
  mine. Merging changes none of the files. Choose each file with its button, or type or paste its
  path; leave Base empty to merge two files.
- With a base it takes what only theirs changed; a conflict is where both changed the same.
- Without a base nothing says who changed what, so every difference is a conflict. All mine
  and All theirs resolve those that are still open at once.
- The files are side by side, with the result below. The changes and conflicts are listed on
  the left. The arrows go to the conflicts that are open, F8 and Shift+F8 through the whole
  list. Resolve a conflict with Base, Mine or Theirs; where both added something, Both
  keeps the two.
- While a conflict is open the result cannot be edited or saved. Then it can be edited by
  hand; undo your edits to change a choice again. Save result asks for a file and suggests
  mine's. The result may replace mine, after the system asks; it is never saved over the
  base or theirs.

## Merging with git

XML Atlas can be the program git runs to resolve a conflict in an XML file. It changes no git settings itself. In a repository, run these once (with `--global` for all your repositories):

- `git config merge.tool xml-atlas`
- `git config mergetool.xml-atlas.cmd 'xml-atlas --merge "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED"'`
- `git config mergetool.xml-atlas.trustExitCode true`

After a merge has stopped with a conflict, run `git mergetool` with the XML files, for example `git mergetool -- orders.xml`. Without a file name, git offers every conflicted file, also those that are not XML.

- A window of its own opens with the merge, also when XML Atlas runs already. Resolve the conflicts, press Save result, which writes the file git expects without asking, and close the window.
- Git takes the file as resolved only if the result was saved there. Close the window without saving, and the file stays in conflict.
- Where both branches added the file there is no base, and the two are merged without one. In a rebase, mine is the branch you rebase onto.
- `xml-atlas` has to be found on the PATH. On macOS give its whole path in the command, for example `/Applications/XML Atlas.app/Contents/MacOS/xml-atlas` in quotes. Git keeps a copy of the file with `.orig` after its name unless `mergetool.keepBackup` is `false`.

Git can also merge XML files by itself as it merges branches, where there is no conflict:

- `git config merge.xml-atlas.driver 'xml-atlas-cli merge3 %O %A %B -o %A'`
- In the file `.gitattributes` of the repository, add the line `*.xml merge=xml-atlas`.
- With a conflict the file is left as your branch has it, with nothing of the other branch in it, also none of the changes that had no conflict. Do not add it as it is: run `git mergetool`.

## Formatting

- Tools > Format (Ctrl+I) indents the document; it changes only whitespace between tags.
  Text, mixed content and `xml:space="preserve"` stay as they are.
- Tools > Compact puts the document on one line.
- Tools > Format options sets the indent, tabs, attributes per line, and whether to remove
  comments and trim text.
- Each of these is one undo step.

## Undo and saving

- Ctrl+Z undoes, Ctrl+Y or Ctrl+Shift+Z redoes, also after Format.
- Ctrl+S saves, Ctrl+Shift+S saves under another name. Saving is atomic: if it fails, the
  old file is still whole. Only what you changed is changed; the byte order mark and line
  endings stay.
- Closing a tab or the window with unsaved changes asks first.

## Keyboard

- Ctrl+N new, Ctrl+O open, Ctrl+S save, Ctrl+Shift+S save as, Ctrl+W close tab, Ctrl+Q quit
- Ctrl+Tab and Ctrl+Shift+Tab next and previous tab
- Ctrl+Z undo, Ctrl+Y or Ctrl+Shift+Z redo, Ctrl+I format
- Ctrl+F find, Ctrl+H replace, F3 and Shift+F3 next and previous match
- Ctrl+Shift+X XPath; with its bar open, F3 and Shift+F3 step through its results
- Ctrl+Shift+D diagram; after a click on a box, F3 goes to its next element
- Alt+Up and Alt+Down drill up and down; Alt+Shift+Up and Alt+Shift+Down move an element
- F2 rename (tree) or edit a cell (grid); Del delete; Ctrl+D duplicate
- F12 go to reference target; Alt+Z word wrap; F1 this help

On macOS, Cmd takes the place of Ctrl.

## AI agents

An agent such as Claude Code can work with XML files through XML Atlas, over the Model
Context Protocol (MCP):

- On files, without a window: `claude mcp add xml-atlas -- xml-atlas-cli mcp --root "$PWD"`.
- In this window, on the open tabs: turn on Allow AI agents (MCP) in File > Settings, then
  `claude mcp add xml-atlas-window -- xml-atlas-cli mcp --window --root "$PWD"`. Each change an agent
  makes is selected and named in the status bar, and Ctrl+Z undoes it. An agent cannot close
  a tab with unsaved changes.

Run the command in the folder the agent is to work in. An agent opens, saves and reads
schemas only inside the folders it is given: `--root` to read and write, `--read-root` to
read only, each as often as needed. A tab you opened it may save in place, wherever its file
is.

Agents read elements, tables of children, lines of text, Find matches, problems and XPath
results; they change text, attributes and names, delete, duplicate, move, replace, format,
undo and save.

## Settings

File > Settings… (Ctrl+,) shows every setting in one window: appearance, localization, views,
references, schemas, format options, updates and AI agents. A change applies at once. Appearance shows an example of
each theme; click one to use it.

The field at the top searches every section for a setting by its name or description;
Escape empties it. A setting that is not at its default has a bar at its left; right-click
it and choose Reset setting to put it back.

*Language / Sprache*, under Localization, chooses English (the default), German, French, Spanish, Japanese or
the system's language.

## Themes

A theme is a mode and a style. The mode, Follow system, Light or Dark, picks light or dark;
the style picks how each looks: XML Atlas (the default), Classic as in 1.0, Native, or a
theme file of your own. Native looks like your system: Windows 11, macOS, KDE's Breeze or
GNOME's Adwaita, and takes the system's accent colour for the selection on Windows, macOS and Linux. It also uses the system's own font for menus, buttons and labels; the text, the tree and the grid keep the font chosen in View > Font.
Both are in View > Theme and in Settings > Appearance.

View > Theme > Save a copy of this theme writes the theme shown to a file in the themes
folder, `themes/` next to `settings.toml`, chooses it and opens the folder. Edit the file in
a text editor: when you come back to XML Atlas, it reads the file again. The file's name is
the style's name. View > Theme > Open the themes folder opens the folder.

The file has a `[light]` and a `[dark]` part. Each line gives a colour by name, as
`"#rrggbb"`, or `"#rrggbbaa"` with transparency:

- The window: `panel` (menus, toolbars, status bar, dialogs), `view` (tree, grid, cell pane,
  text), `stripes`, `field` (text fields), `separator`, `text`, `weak_text`, `button`,
  `button_hover`, `button_active`, `selection`, `selection_text`, `link`, `warning`, `error`.
- The XML in the text, and the tree's icons: `code`, `tag`, `attribute_name`,
  `attribute_value`, `comment`, `punctuation`.
- The views: `selected_element`, `marked_item`, `marked_item_outline`, `text_selection`,
  `hatch` (grid cells a row lacks), `active_view` (the split text), and `added`, `removed`,
  `changed` (a comparison).

A `[shape]` part, the same for light and dark, gives corners and spacing in pixels from 0
to 24: `corner_radius`, `window_corner_radius`, `item_spacing_x`, `item_spacing_y`,
`button_padding_x` and `button_padding_y`.

A colour left out is XML Atlas's, and the selection's shades follow your `selection`. A line
that cannot be read is left out, and the status bar says which.

## Updates

Once a day XML Atlas asks GitHub for its latest release. When it is newer, the status bar
says so once, with a link to the download page; a Flatpak is updated with the software
centre or `flatpak update` instead. The request carries the program's version and nothing
else, and nothing is downloaded or installed unless you click. Without a network nothing is
shown. Help > Check for
updates now asks at once and also says when you have the latest version. Turn the daily
check off in File > Settings > Updates.

Where XML Atlas was installed from the `.deb`, the `.rpm`, the MSI for the current user or
the DMG, the notice also has Download and install…. It saves that package in your downloads
folder, once its SHA-256 is the one GitHub lists, and opens it with the system's installer,
which asks for any permission it needs. On Linux, restart XML Atlas when the installer has
finished. On Windows and macOS, click Close and install… first: XML Atlas asks about unsaved
changes, closes and opens the installer (on macOS, drag the app onto Applications). The zip
and an MSI installed for all users have the link only. Where no installer opens the package,
the download page opens instead.

The layout, theme, view options, text font, format options and recent files are remembered in
`xml-atlas/settings.toml` in the system's configuration folder. So are the sizes of the
window and of the panes; View > Layout > Reset layout gives the panes their first sizes again.
