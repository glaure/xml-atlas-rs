# Diff

Compare two versions of an XML file and show what changed: two files on disk, or two revisions
of one file in git (`docs/decisions.md`, D47). The comparison is of structure, not of lines:
a file that Format or another editor only re-laid-out has no differences. The comparison
changes nothing; only the merge commands (DIFF-15 to DIFF-23, D48) change the open document,
and keep every other byte as it was (AGENTS.md, rule 7). Rules not built yet are `[planned]`.

## Rules

### What is compared

- **DIFF-1** `[built]` Two documents are compared as trees of elements, attributes, text,
  comments and processing instructions. A difference is one of: an element, comment or
  processing instruction that is only on one side; text that differs; an attribute that is
  only on one side; an attribute whose value differs. A moved element is a removal and an
  addition; no move is looked for.
- **DIFF-2** `[built]` Layout is not a difference: whitespace between tags, indentation,
  line endings, a byte order mark, the encoding, the order of attributes, the quote
  character of a value, `<a/>` against `<a></a>`, and how a character is written (`&#233;`,
  `&amp;`, CDATA against plain text, a CRLF or CR in text against LF, as an XML parser reads
  them). Text is compared with its inner whitespace as it is;
  text of whitespace alone is not compared, as the index keeps none (`<a> </a>` equals
  `<a/>`). The XML declaration and the DOCTYPE are not compared either.
- **DIFF-3** `[built]` The children of two matched elements are paired in order, in two
  steps. First the children that are equal (same hash of their normalized content) by a
  longest common subsequence, so that an element inserted among equal ones is one addition
  and not a shifted list. Then, between those, the children of one kind and name, again by a
  longest common subsequence. The rest are additions and removals. Pairing looks at nothing
  else, not at an `id` attribute. It is symmetric: swapping the two files swaps additions
  and removals and changes nothing else. A stretch of changed children with more than
  4,000,000 pairs to try is paired by position in the second step, and not at all in the
  first, so that cost stays bounded; a very wide parent with many scattered changes may
  then show more differences than a smallest edit script would. Two different contents are
  taken to differ by a 64-bit hash, so one in 2^64 is missed.
- **DIFF-4** `[built]` Two options, off by default: *Ignore comments* and *Ignore
  processing instructions*, for files that carry a tool's stamp. The compare view has them
  as two check boxes above the texts; a change compares again on a thread, keeps the old
  list until the new one is there, and clears the selection.
- **DIFF-5** `[built]` A document with a parse error is compared as far as its index
  goes (OPEN-10), with the error shown; nothing is hidden because of it.

### Where it lives

- **DIFF-6** `[built]` One implementation in `crates/engine` (`diff::compare`): it takes two
  documents and returns the differences as values with the node's path and byte range on
  each side, and the changed values shortened, not as text; at most 10,000 of them unless
  asked for more, then it says it stopped. The GUI, `xml-atlas-cli diff A B` and, later, an
  MCP tool call it (AGENTS.md, rule 4). The CLI prints one difference per line, in English
  (`+` only in B, `-` only in A, `~` changed), and exits with 1 when there are differences
  and 0 when there are none; a file that cannot be read exits with 1 and says so on stderr.
  `--ignore-comments`, `--ignore-processing-instructions` and `--limit` are its options.
- **DIFF-7** `[built]` Speed: the cost is linear in the size of both files, and opening a
  file does not change (rules 1 and 2). The comparison adds one hash per element on each
  side, 8 bytes, and reads the two files on a thread each. Measured on `fixtures/orders.xml`
  (100 MiB, release build, 2026-11-30): 240 ms for the comparison after both files are open,
  equal files or a copy with other layout (no differences found), 0.55 s for the whole
  command; opening one file takes 151 ms as before. Elements that differ are paired and
  compared one by one, which is not measured yet.

### Two files

- **DIFF-8** `[built]` *Tools > Compare with…* picks a second file and opens the compare
  view for the active tab, as the tab's text is now, saved or not; the file is read, not
  opened as a tab, and is not changed. The view takes the place of the tab's own views until
  *Close comparison*. It belongs to that tab: another tab shows its own views, going back
  shows the comparison again, and closing the tab closes it. While it covers the views,
  their keys (moving and Delete in tree and grid, Find, Go to line, XPath, the diagram) do
  nothing. There is one comparison at a time. Reading and comparing run on a thread; the view says so meanwhile, and
  says why when the file cannot be read.
- **DIFF-9** `[built]` Side by side: the left document and the right one, each as a tree
  above its text, with a list of the differences between them (a row each: sign, path, and
  the values of a change). Choosing a difference, or the next and previous one with **F8**
  and **Shift+F8** (going round at the ends), marks it in both texts, brings each to it and
  opens each tree up to it; a part that is only on one side has nothing to show on the other,
  which says so and goes, text and tree, to where the part would be: after the part before
  it that both sides have. Scrolling is linked at the chosen difference only, not line by line, as the
  sides differ in length. A click in a tree selects there, as in the document's own tree, and
  takes the difference's mark off the text.
- **DIFF-10** `[built]` Marks: green for a part only on the right, red for a part only on
  the left, yellow for a part that differs, in the text's gutter and on the tree's rows,
  each also with a sign (`+`, `-`, `~`), so that colour alone says nothing (as the themes do,
  WIN-12).
- **DIFF-11** `[built]` The texts of the compare view are read-only: typing, cutting and
  pasting do nothing (copying works). The document changes only through the merge commands
  of DIFF-15 to DIFF-21. A difference is taken over to the
  other side only through the document's usual edit commands and their undo; the compare
  view merges nothing itself.

### Two revisions

- **DIFF-12** `[built]` For a document that has a file, *Tools > Compare with revision…*
  opens a window that lists *Index (staged)*, *File on disk* and the file's commits (the
  engine runs `git log --follow` for its name, so renames are followed; at most 500, newest
  first, each with its hash, date, author and first line of the message). The one chosen is
  the left side and the open document, as it is now, the right. `git` is found on the path.
  Without it, outside a repository, or for a file git does not know, the window says why
  (the entry itself is greyed only for a document without a file: it takes running git to
  know the rest, which a menu does not wait for). The revision's bytes come from
  `git cat-file blob`, as stored, with no line-ending or other filter. Only `rev-parse`,
  `log` and `cat-file` are run, with `GIT_OPTIONAL_LOCKS=0`; no file in the working tree, the
  index or the repository is touched, and a revision that begins with `-` or holds a line
  break is refused before git sees it.
- **DIFF-13** `[built]` The same from the CLI: `xml-atlas-cli diff FILE` compares the file's
  HEAD with the file on disk, `--rev X FILE` revision X with it, and `--rev X --rev Y FILE`
  two revisions; `X` is anything git names a commit by, taken for the file's current path.

### Two open tabs

Someone with two files open looks for a way to compare them, and does not expect to find the
second one again in a file dialog (`docs/decisions.md`, D53). These rules add that way, and
leave *Compare with…* (DIFF-8) as it is.

- **DIFF-42** `[built]` Two tabs can be chosen together: Ctrl+click (Cmd+click on macOS)
  on a second tab adds it to the active one, which stays active; Ctrl+click on a chosen tab
  takes it out again; a plain click chooses one tab as before. Chosen tabs are shown as
  chosen, the active one also as active. At most two are chosen: Ctrl+click on a third
  replaces the second. Closing a chosen tab leaves the other one chosen alone.
- **DIFF-43** `[built]` *Compare tabs* starts the comparison of the two chosen tabs. It
  is in three places, each doing the same: *Tools > Compare tabs*; a toolbar button after
  Diagram (WIN-5), an icon of two pages with an arrow between them; and in a tab's
  right-click menu, *Compare with* > a list of the other open tabs, which needs no Ctrl+click
  at all. *Compare tabs* is greyed out, saying why on hover (WIN-14), unless two tabs are
  chosen; a compare or merge tab, and a tab still opening, cannot be one of them. Its key is
  Ctrl+Shift+M (Cmd+Shift+M on macOS), set like the others (D37): free in the program
  (Ctrl+Shift+D is View > Diagram), and not Ctrl+Alt, which is AltGr on Windows and types
  characters on many layouts.
- **DIFF-44** `[built]` The comparison is a tab of its own, named *<left> ↔ <right>*, the
  left side the tab that was active, as in DIFF-8. Both documents' tabs stay as they were,
  with their own views, and can be edited, saved and closed; closing one of them closes the
  comparison. Each side is the tab's text as it is now, saved or not, and an edit in either
  tab compares again, on a thread, as DIFF-19 does for one side. Comparing the same two tabs
  again goes to the comparison that is there. Everything else is as DIFF-9 to DIFF-11: the
  trees, the list, F8, the marks, the options, the texts read only.
- **DIFF-45** `[built]` Both sides are open documents, so a difference can be taken in
  either direction (DIFF-15 to DIFF-23): *Take from <right>* changes the left tab and *Take
  from <left>* the right one, and *Take all* has a button each way. A take is an edit of
  that tab, one undo step there, every other byte kept (rule 7); nothing is written to disk
  until that tab is saved. Each side names its tab above it instead of *(this document)* and
  *(only read)*.
- **DIFF-46** `[built]` The two texts scroll together, and the two trees follow each
  other. Scrolling one text by wheel, scroll bar or keys scrolls the other to the same place:
  the differences are the anchors, a part only on one side keeps the other still while it
  passes, and between two anchors the other side moves by the same share of its own lines,
  as the sides' layout may differ (DIFF-2). Selecting an element in one tree selects its
  match in the other where there is one. A switch on the view's option line, *Scroll
  together*, on by default and remembered (WIN-3), turns this off; DIFF-9's linking at the
  chosen difference stays either way. This holds for every comparison, also of a file or a
  revision (DIFF-8, DIFF-12).
- **DIFF-47** `[built]` Speed: choosing tabs costs nothing; starting a comparison of two
  tabs costs what DIFF-7 says for two files without the reading. Scrolling together does per
  frame a search among the anchors (a binary search, not a walk over the differences) and
  nothing that grows with the file.

### Merging

Someone who compares two files often wants some of the differences in the other file too
(`docs/decisions.md`, D48). Only the open document changes; the other file or revision is
read and never written.

- **DIFF-15** `[done]` In a comparison that has the open document on one side (*Compare
  with…*, *Compare with revision…*), the document is the target and the other side the
  source. The compare view names which is which above each side, *(this document)* and
  *(only read)*, and *Take from <source>* applies the chosen
  difference to the document. With two revisions from the CLI, or two files none of which is
  a tab, there is no target and no merge.
- **DIFF-16** `[built]` What taking one difference does to the document, by the kind of
  difference (DIFF-1):

  | Difference | Taken from the source it |
  |---|---|
  | element, comment or processing instruction only in the source | inserts it |
  | the same only in the document | deletes it |
  | text that differs | replaces the text with the source's |
  | attribute only in the source | adds it, last in the start tag |
  | attribute only in the document | removes it |
  | attribute whose value differs | gives it the source's value |

  A moved element is a removal and an addition (DIFF-1), so taking both moves it.
- **DIFF-17** `[built]` Every other byte stays as it was (AGENTS.md, rule 7). What is
  inserted is the source's own bytes for that part, as written there, not a copy made from
  its values, with the target's line endings; a replaced text or value is written escaped
  as the document's own text is, and a CDATA section stays one where the new text allows it.
  Where the new neighbours stand on lines of their own, an inserted element, comment or
  processing instruction gets lines of its own with their indentation, and its inner lines
  move from the source's indentation to that, except where a line begins inside text, CDATA,
  a comment or an attribute value: that whitespace is content and stays. Without such
  neighbours it is put in place with no line break, and into an element written `<a/>` after
  the element is opened up (once, however many parts go in). Where it goes: after the element
  before it in the source if the document has that one (it is paired with it, DIFF-3), else at
  the start of its parent. Every difference is below an element that both documents have, so
  its place always exists.
- **DIFF-18** `[built]` Each take is one undo step of the document, named by what it does
  (*Take <b>*, *Take comment*, *Take text of <b>*, *Take k of <b>*), without the other file's
  name, which the engine does not know. *Take all* applies every difference in one undo step
  (*Take all (3 differences)*). Both are edits through the engine (rule 4):
  `merge::take`, `take_all` and `take_some`, the same functions for the window, the CLI and
  later the MCP server.
- **DIFF-19** `[done]` After a take the view compares again, on a thread (as for DIFF-4),
  with the document as it now is: the taken difference is gone, the selection goes to the
  next one. The document side of the view follows the tab, also for other edits made in it;
  the tab's own undo takes a merge back and the view follows that too. The first difference
  follows the last. After a change that was not a take, nothing is chosen. While the view
  compares again, the take buttons are off, and a take is applied only to the very text
  that was compared.
- **DIFF-20** `[built]` A take is refused with a reason, and nothing is changed, when the
  comparison no longer matches the documents (each keeps the length and a hash of its bytes
  from when it was compared), when either is not well-formed, when only some of the
  differences are listed (*take all*), when there is nothing to take, when the root elements
  differ in name (a document has one), and when an element taken from the source uses a
  namespace prefix that the document does not declare at that place or inside the element
  itself (the prefix is named).
- **DIFF-21** `[built]` The CLI: `xml-atlas-cli merge TARGET SOURCE` prints TARGET with
  every difference from SOURCE taken, in TARGET's encoding; `--take N` (repeatable, numbered
  as `diff` lists them from 1) takes only those; `-o FILE` writes the result atomically
  instead of printing it. TARGET is never changed unless `-o` names it. Exit code 0 when it
  merged (also when there was nothing to take: TARGET comes out as it was), 1 when it
  refused, with the reason on stderr.
- **DIFF-22** `[done]` Two buttons beside *Previous* and *Next*: *Take from <source>*, for
  the chosen difference, and *Take all*. Each has an icon before its text: an arrow, two
  for *Take all*, into a bar on the side of the document, so that it shows which way the
  parts go. A long name of the source is shortened on the
  button; its tooltip has it whole. They have no keys: F8 is taken, and a key that changes
  the document should not be a single unmodified one. A button that cannot be used is
  greyed and says why on hover (WIN-14); a take the engine refuses (DIFF-20) is said in the
  status bar, in the window's language. The options and the note about a cut list are on a
  line below the buttons.
- **DIFF-23** `[done]` An element that is only on one side is one difference with all of its
  content, and is taken whole. Its parts cannot be taken on their own.

### Three-way merge

Two people change copies of one file. A three-way merge takes the earlier version both
started from, the **base**, and the two changed files, **mine** and **theirs**, and makes a
new **result** with the changes of both (`docs/decisions.md`, D49). It is not DIFF-15 to
DIFF-23, which change an open document.

- **DIFF-24** `[done]` Merging only reads its inputs. The result is written to an output
  file, and no input is changed unless the result is saved there: by the CLI's `-o` (as in
  DIFF-21; git's merge driver does that, DIFF-33), or in the window **over mine**, which the
  result is made from. The window's Save refuses the files of the base and of theirs, by
  whatever path they are named.
- **DIFF-25** `[done]` The result starts as the bytes of mine, and only what is taken from
  theirs, or from the base where chosen, changes it, as a take does (DIFF-17): mine's
  encoding, byte order mark, line endings, layout, XML declaration and DOCTYPE stay, and so
  does every byte nothing is taken into. One case cannot be taken piece by piece: theirs
  puts text into an element whose content in mine is only elements or whitespace. The
  whitespace that lays mine out would become part of the text. Where mine did not change
  the element at all, it is taken from theirs whole; where mine changed anything in it, it
  is one conflict.
- **DIFF-26** `[done]` A **change** is a difference (DIFF-1) between the base and one side,
  and what counts as one is DIFF-2: what theirs changed in layout alone does not reach the
  result. That includes whitespace between elements, also where `xml:space="preserve"` makes
  it content, the order of attributes, quotes and how a character is written.
  - Changed by one side only: it is in the result, without asking.
  - Changed by both into equal content (DIFF-2): it is in the result once.
  - Changed by both in different ways: a **conflict** (DIFF-27).

  Changes to different attributes of one element, or to different children of one element,
  are separate changes, but see DIFF-28.
- **DIFF-27** `[done]` These are conflicts:
  - one attribute given different values, removed by one side and changed by the other, or
    added by both with different values;
  - one text, comment or processing instruction changed in different ways, or removed by one
    side and changed by the other;
  - an element removed by one side while the other changed anything in it. A moved or
    renamed element is a removal and an addition (DIFF-1), so a side that moved or renamed
    what the other changed is in conflict too. The addition is a change of its own, taken
    without asking, so keeping the changed element can leave both it and its moved or
    renamed copy in the result. No move is looked for (DIFF-1), so the merge cannot tell;
    the list of DIFF-36 shows the addition;
  - both sides adding something at one place that is not equal (DIFF-30). A side's
    additions may stand anywhere between the two parts around them that it shares with the
    base, as it may have removed what lay between; where the two sides' stretches touch,
    they are at one place.

  Where both sides moved or rewrote children of one element, the result has the changes of
  both, in an order that follows mine; with the sides swapped the order can differ.
- **DIFF-28** `[done]` Pairing must not make one element's change land on
  another. The comparison pairs changed children of one name in order (DIFF-3) and may take
  a removed element and its changed neighbour for one element that changed. Harmless when a
  person reads the list; in a merge it can move mine's change to another record without a
  conflict. So in a three-way merge:
  1. elements whose `xml:id` or `id` attribute differ are never paired;
  2. where an element has no such attribute, the parent has more than one child of its name
     in any of the three files, it is equal to its partner on neither side, and both sides
     changed it, the whole element is **one** conflict, with nothing in it merged.

  An `xml:id` or `id` counts as one only where all three have the same value and none of
  its siblings of that name has it too. An element with such a key, and an element whose
  name is the only one among its siblings in all three files, is merged change by change.
  The root elements are always paired. DIFF-3 stays as it is for comparing two files.
- **DIFF-29** `[done]` A conflict is resolved by choosing **mine** (the result keeps its
  bytes), **theirs** or **base** (that side's content is taken into the result). The result
  is made again from mine and all choices, so a choice can be changed.
- **DIFF-30** `[done]` Both sides adding different parts at one place is a
  conflict with two more choices: **both, mine first** and **both, theirs first**.
- **DIFF-31** `[done]` Nothing is lost without a word. The XML declaration and the DOCTYPE
  are not compared (DIFF-2). Where theirs' differ from the base's and from mine's, that is
  a conflict whose only choice is to keep mine, so that it is seen.
- **DIFF-32** `[done]` The merge is refused, with a reason, when a file cannot be read or
  is not well-formed, when the three root elements do not have one name, and when the
  result would use a namespace prefix it does not declare (the prefix is named). It lists
  every change: there is no limit as in DIFF-6. A result that mine's encoding cannot hold
  is refused on save as any document is (OPEN-8).

#### From the command line and git

- **DIFF-33** `[done]` `xml-atlas-cli merge3 BASE MINE THEIRS` prints the result;
  `-o FILE` writes it atomically instead. Exit code 0: merged without a conflict. 1: there
  are conflicts; each is listed on stderr with its path, and **nothing is printed or
  written**. 2: refused (DIFF-32). No conflict markers are ever written: they would
  usually make the XML invalid.
- **DIFF-34** `[done]` Git uses it in two ways, which the guide describes. XML Atlas
  changes no git configuration itself.
  - A **merge driver**, for merges without a conflict:

    ```
    # .gitattributes
    *.xml merge=xml-atlas

    # git config
    [merge "xml-atlas"]
        driver = xml-atlas-cli merge3 %O %A %B -o %A
    ```

    With conflicts, `%A` keeps mine's bytes and git marks the file as conflicted. **The file
    then holds nothing of theirs**, also none of the changes that had no conflict: adding it
    as it is drops them all. The guide says so, and to run the merge tool.
  - A **merge tool**, to resolve them in the window:

    ```
    [mergetool "xml-atlas"]
        cmd = xml-atlas --merge \"$BASE\" \"$LOCAL\" \"$REMOTE\" -o \"$MERGED\"
        trustExitCode = true
    ```

  Without a common ancestor (both sides added the file) git gives the merge tool an empty
  file for the base: `--merge` takes that as none and merges the two (DIFF-41). The merge
  driver's `merge3` refuses it, and git reports the conflict. In a rebase, git's *mine* is the branch rebased onto; the window names the files
  as given.

#### In the window

- **DIFF-35** `[done]` *Tools > Merge files…* asks for mine,
  theirs and, optionally, the base, with the active tab's file filled in as mine, and says
  that they are read as saved on disk. Without a base it is a merge of two files (DIFF-41);
  with the base's field empty it is that. Each file is chosen with a button or its path is
  typed or pasted into the field beside it, where it can be corrected; spaces around a path
  are not part of it, and Enter starts the merge. When the files cannot be merged, the
  window comes back with the paths and says why. `xml-atlas --merge BASE MINE THEIRS -o OUT` opens the same
  view with an output: `--merge` is the first argument and all six are needed, the paths
  are taken from where the program is started, and OUT may not be the base or theirs.
  A wrong command line is refused, said on stderr. Reading and merging run on a thread. Its system file dialogs are
  waited for on a thread too, so that the window goes on answering and the system does not
  call it not responding. The result is a new tab,
  *Merge of <mine>*, and each merge has its own; the view stands in the place of the tab's
  views for as long as the tab is there, also after saving. To see the result in tree and
  grid, close its tab and open the saved file; while the tab is there, opening that file
  shows it.
- **DIFF-36** `[done]` Base, mine and theirs side by side, the result below them, and a
  list of conflicts and of changes taken without asking, each marked as which, and from
  which side; a row the list cuts off is whole on hover. Base's text marks the conflicts,
  mine's and theirs' also what that side changed. Choosing an entry shows and highlights it
  in each of the four texts that has it, and says so above a file that does not; for a
  conflict the choices of DIFF-29 and DIFF-30 are shown above them, in the order of the
  panes: base, mine, theirs, then both. No element is
  highlighted otherwise. The next and previous **unresolved** conflict
  have buttons, and F8 and Shift+F8 step through the list as in DIFF-14. The header says how
  many conflicts are left.
- **DIFF-37** `[done]` The result is read only while conflicts are open. When
  all are resolved it can be edited by hand, with the usual commands and undo. From the
  first hand edit the choices are fixed; undoing back to before it frees them again. To
  resolve a conflict by hand, choose any side, then edit. The lock is the engine's, so
  that it holds against every command, and agents do not see a merge's tab. The result is
  edited in its text: tree, grid, Find, Go to line and XPath are not in the merge view,
  and their keys do nothing.
- **DIFF-38** `[done]` *Save result* is off, saying why, while a conflict is open; File >
  Save, Save As, their keys and the Save of the closing question are refused with the same
  reason. It writes to the output named at the start, or else asks for a file, in the
  system's dialog, which starts in mine's folder with mine's name (DIFF-24) and asks before
  it replaces a file. It writes atomically, and later saves go to that file, also after a choice is changed. A result that is not
  saved counts as modified, also one without conflicts or choices: closing it asks first.
  The merge keeps what it read: a choice changed after saving over mine is made from mine
  as it was. A tab that has mine open is told that its file changed (OPEN-14), and unsaved
  edits in it are no part of the merge.
- **DIFF-39** `[done]` Started with `--merge`, the program exits with 0 only when the
  merge's result was saved to OUT, and else with 1, so that git knows whether the file is
  merged: not for a wrong command line, files that cannot be merged, a window closed
  without saving, a result saved only elsewhere, or another document saved over OUT.
  Having saved it there, later changes that are discarded leave it 0: OUT holds a saved
  result. On macOS, quitting from the system's menu ends the process from inside the
  window's loop, so the exit code is set there too. It is a window of its own, also when
  XML Atlas runs already: it does not let agents in, whatever the setting says, which would
  take them from the other window, and does not look for a newer version by itself.
- **DIFF-40** `[done]` Speed: opening a file does not change (rules 1 and 2). The merge
  compares the base with each side, each on a thread, and its views draw only what is on
  screen. The engine's part, measured with `xml-atlas-cli merge3` on three files of about
  100 MiB made from `fixtures/orders.xml` (release build, Linux, 2026-11-30, three runs
  each, the whole command with reading and writing): the same file three times, 0.91 to
  0.94 s and 0.68 GB at peak; 846 changes, 2.3 to 2.4 s and 0.98 GB; 211,383 new
  attributes, 3.4 s and 1.04 GB; 21,139 new elements, 2.4 to 2.5 s and 1.0 GB; the same on
  one line, 2.3 s and 0.88 GB. With changes, part of the time reads the result to check it
  (DIFF-32); the command line reads it a second time when it applies it.

  The window, measured once with a test that draws it without a display (release build,
  the same machine, two files of about 100 MiB against their base, 211,383 changes of
  theirs and one conflict, before the base was shown as a third text; not measured again
  since, nor for a merge of two files): the merge's tab is there after 3.1 s, the longest frame until
  then 102 ms; a frame at rest takes 0.13 ms; after a choice the result is there again
  after 0.8 s, made on a thread, with a longest frame of 67 ms where it is put into the
  tab. A frame's cost does not follow the number of changes: the list draws the rows on
  screen, and the texts find their marks by halving.

#### Without a base

- **DIFF-41** `[done]` Two files can be merged with no base. Nothing then tells who changed
  what, so **every difference** between mine and theirs is a conflict, resolved with
  **mine** or **theirs**: something only theirs has comes in with theirs, something only
  mine has goes with theirs. The result starts as mine and takes theirs' parts as a take
  does (DIFF-25). Records whose `xml:id` or `id` differ are never paired (DIFF-28); its
  second rule needs a base and does not apply. The XML declaration and the DOCTYPE stay
  mine's and are not listed, as in a comparison (DIFF-2). The refusals of DIFF-32, the lock,
  the saving and the files that are never saved over are those of a merge with a base. The
  window shows mine and theirs side by side, and has *All mine* and *All theirs*, which
  resolve the conflicts that are still open and leave those already chosen. One
  implementation: `merge3::merge2`. `xml-atlas-cli merge3` still takes three files; for two,
  `merge` takes differences into a copy (DIFF-21).

## Order of work

1. These rules and D47. This step.
2. The engine's comparison and its tests (DIFF-1 to DIFF-7), with `xml-atlas-cli diff` for
   two files (DIFF-6). Built. Tests: a file and its Format are equal; non-ASCII text, a byte order
   mark and CRLF; each kind of difference; swapping the sides.
3. The compare view for two files (DIFF-8 to DIFF-11). Built: a window-wide view in
   place of the tab's views, with a tree above each text, both read only, their differences
   tinted and signed, and the options of DIFF-4. In a tree an element is marked when it lies
   inside a part that is only on its side, an attribute when a difference names it, a text
   when a difference overlaps it. With attribute rows turned off in the tree settings, an
   attribute's difference shows only in the text and the list.
4. Git revisions (DIFF-12, DIFF-13). Built: the engine's `git` module, `diff --rev` and the
   revision window. Tests run git in a repository of their own, and do nothing where git is
   not installed.
5. Merging (DIFF-15 to DIFF-23), D48. The rules and the decision, built. Then the engine's
   take of one difference, of some and of all, and `xml-atlas-cli merge`: built, with tests for
   each kind of difference in DIFF-16 in both directions, indentation and line endings, a
   byte order mark and non-ASCII text, undo, every refusal of DIFF-20, and a copy of each of
   ten real-world files (other encodings, mixed content, CDATA, namespaces) changed in three
   places taking and giving those changes until the two compare equal. Last, the compare
   view's buttons, and the view following the tab (DIFF-15, DIFF-19, DIFF-22): built, with
   tests that click the buttons in a window drawn without a display.
6. The merge into a new file (DIFF-24 to DIFF-41), D49, each a pull request or more:
   1. These rules and D49. This step; nothing is built.
   2. The engine's merge and its tests, and `xml-atlas-cli merge3` (DIFF-24 to DIFF-33).
      Built: `merge3::merge3` and `ThreeWay::edit`. Tests: the rules one by one, ten
      real-world files, and documents made by chance (3000 in each run; every merge with
      the base as one side gives the other, and every choice at every conflict gives a
      well-formed result or a refusal); `git merge` with the driver in a repository of its
      own.
   3. The window's view and *Tools > Merge files…* (DIFF-35 to DIFF-38, DIFF-40).
      Built, with tests that merge files in a window drawn without a display; the owner
      has tried it on a screen, which does not confirm every change made after that; those
      are checked by tests.
      The merge of two files (DIFF-41): built, in the engine and the window.
   4. `--merge`, the exit code and the guide's git settings (DIFF-34, DIFF-39), tried with
      `git merge` and `git mergetool` in a repository of its own. Built, with tests of the
      command line and of the merge tool's window drawn without a display. What `git
      mergetool` passes and does with the exit code was tried with a script in the
      program's place. With the program's own window a run on Linux, one conflict in a file
      with spaces and an umlaut in its name, ended with the resolved result staged;
      closing without saving is not tried with it, and nothing is on Windows or macOS.

7. Comparing two open tabs (DIFF-42 to DIFF-47), D53:
   1. These rules and D53. This step; nothing is built.
   2. Choosing two tabs and *Compare tabs* in its three places, the comparison as a tab of
      its own following both tabs (DIFF-42 to DIFF-44). Built, with tests in a window drawn
      without a display that Ctrl+click a tab and press Ctrl+Shift+M, use the tab's
      right-click menu and the Tools menu, edit each of the two tabs and close one; the
      toolbar's button is not clicked by a test.
   3. Taking in both directions (DIFF-45): the engine already takes into either document;
      the window's second pair of buttons and the undo of each tab. Built: with two tabs the
      buttons are *Take from <right>* and *Take all from <right>*, then *Take from <left>*
      and *Take all from <left>*, each pair with its arrows into its side. Tests click each
      way in a window drawn without a display, with non-ASCII text, a byte order mark and
      CRLF: the other tab is unchanged, Undo in the tab that took takes it back and the
      comparison follows.
   4. Scrolling together (DIFF-46, DIFF-47), with a frame time measured on two 100 MiB
      files before and after. Built: the anchors are made once per comparison, and an end
      with only blanks after it on its line stands at the start of the next, where a part on
      the other side starts. The side that follows is not taken for one the user scrolled on
      the next frame, so its end, kept inside its text a frame later with word wrap, does
      not pull the other side back. A tree follows the other through the elements both sides
      have, in order (`diff::counterpart`), so nothing is kept per element. Tests in a window
      drawn without a display scroll each side, with and without word wrap, past an order
      only one side has, with non-ASCII text, a byte order mark and CRLF; the follow of a
      tree is tested by selecting, not by a click. Measured with the ignored test
      `scroll_together_cost` on the 100 MiB fixture against itself with one order more, the
      left scrolling a line a frame: a median frame of 240.8 µs off and 239.8 µs on (max
      708 µs and 479.1 µs), release build, Windows.

## Acceptance tests

- Open an indented file, Format it with other settings, compare the two: no differences.
- Change an attribute value, remove an element and add a comment: three differences, marked
  on both sides, and the next-difference key steps through them in document order.
- Compare a file that has CRLF, a byte order mark and non-ASCII text with a copy saved as
  UTF-16: no differences.
- In a repository, compare the file with its previous commit: the differences are those of
  that commit, and `git status` afterwards shows nothing changed.
- Compare a document with a file that differs in an attribute, an element and a text, take
  each: the document now has them, every other byte as before, the list shrinks by one each
  time, and Undo takes the last one back. Take all on a copy: the two compare equal, and the
  other file is unchanged on disk.
- Three-way: change an attribute in mine and a text of another element in theirs, in files
  with a byte order mark, CRLF and non-ASCII text: no conflict, the result is mine with that
  text, every other byte as in mine. Swap the sides: the same changes are in the result.
- Both change one value differently: one conflict; each choice gives that side's value.
- Three-way, DIFF-28: the base has orders 1 and 2; mine adds `priority` to order 1; theirs
  removes order 1 and changes order 2's total. The result never has `priority` on order 2:
  there is a conflict on order 1 (removed against changed). The same files without `id`
  attributes: a conflict, nothing merged into the wrong order.
- With conflicts, `merge3 -o` leaves the output as it was and exits with 1.
- `git merge` with the driver: a clean merge is committed with the result; one with a
  conflict stops, and after `git mergetool` and Save the file holds the choices.

- Open `orders.xml` and a copy with one attribute changed. Ctrl+click the copy's tab: both
  are chosen, the toolbar's compare button is no longer greyed out; click it. A tab
  *orders.xml ↔ copy.xml* shows one difference, and both files' tabs are still there.
- In that comparison, take the difference into the copy: the copy's tab has unsaved changes,
  its Undo takes it back, `orders.xml` is unchanged; nothing is written to disk.
- Right-click a tab, *Compare with* > the other tab: the same comparison as with Ctrl+click.
- Compare a file with its Format at other settings (more lines) and scroll the left text
  to its end: the right one is at its end too, and at each difference passed both show it.

## Seen in the reference programs

Not looked at. Whether XML Marker or the Qt XML Atlas offer a comparison, and how they treat
attribute order and whitespace, is to observe before step 3 (clean room, rule 3).

## Decided

From D47 (owner, 2026-11-30): a comparison of structure, not of text (DIFF-1, DIFF-2); the
spec and the decision come first, with no code in this step.

Added in writing these rules, for the owner to object to: pairing by order and name with no
move detection (DIFF-1, DIFF-3); dropping only whitespace between elements (DIFF-2); the two
options (DIFF-4); the CLI's exit codes (DIFF-6); signs next to the colours (DIFF-10); a
read-only compare view (DIFF-11).

From D48 (owner, 2026-11-30): a merge changes the open document only, never the other
file or revision (DIFF-15); the first step is the rules and the decision, with no code.

Added in writing the merging rules, for the owner to object to: what each difference does
(DIFF-16); the source's own bytes are inserted, with the neighbours' indentation (DIFF-17);
one undo step per take and for take all (DIFF-18); the view follows the tab (DIFF-19); the
refusals, among them for an undeclared namespace prefix (DIFF-20); the CLI's form (DIFF-21).

Answered (owner, 2026-11-30), both as proposed: buttons without keys (DIFF-22); an element
taken whole (DIFF-23).

From D49 (owner, 2026-11-30): a base, mine and theirs, the result in a new file, the inputs
unchanged (DIFF-24); the result starts as mine (DIFF-25); one side's change taken, equal
changes once, different ones a conflict (DIFF-26); mine, theirs, base or an edit by hand
(DIFF-29, DIFF-37); the engine and `merge3` first, then the window, for git as merge driver
and merge tool (DIFF-33, DIFF-34); mine and theirs side by side with the result below, base
values at the chosen conflict (DIFF-36); no saving while a conflict is open, and no conflict
markers (DIFF-33, DIFF-38).

Answered (owner, 2026-11-30), all four as proposed: elements whose `xml:id` or `id` differ
are never paired, and without one an element paired only by name among several, changed by
both, is one conflict; other keys (`name`, `key`, or one the user sets) are not read
(DIFF-28). Both adding different things at one place is a conflict, with both in either
order as a choice (DIFF-30). A changed declaration or DOCTYPE in theirs is a conflict that
can only keep mine (DIFF-31). Editing the result comes after all conflicts are resolved,
and fixes the choices (DIFF-37); this is narrower than what was agreed before the rules.

Added in writing the three-way rules, for the owner to object to: layout changes of theirs
are not merged (DIFF-26); the kinds of conflict (DIFF-27); the refusals (DIFF-32); nothing
written by `merge3` with conflicts, and its exit codes (DIFF-33); the exit code of the
window (DIFF-39).

Changed after the first look at the window (owner, 2026-11-30): the choices stand in the
order of the panes (DIFF-36); and the base file is shown beside mine and theirs. As first agreed it was shown only as the base's part of the chosen
conflict.

Added in building `--merge`, for the owner to object to: an empty base is no base
(DIFF-34), where the rules first refused a merge without one, as there was no merge of two
files then; what counts as saved, and the window without agents or its own look for a
newer version (DIFF-39).

Changed (owner, 2026-11-30), as proposed: the result may be saved over mine, and the save
dialog starts with mine's file (DIFF-24, DIFF-38). First no input could be saved over.

Asked for after that (owner, 2026-11-30): paths that can be edited (DIFF-35); a merge of two files too, depending on whether
a third is chosen (DIFF-41). Added in building it, for the owner to object to: the third is
the base; every difference is a conflict; *All mine* and *All theirs*; the declaration and
the DOCTYPE left to mine without a word in the list; the CLI unchanged.

Added in building the merge's window, for the owner to object to: the result as a tab of
its own that stays a merge view (DIFF-35); no tree, grid, Find or XPath in it, and agents
not seeing it (DIFF-37); closing asks for every result not saved (DIFF-38).

Added in building the engine's merge, for the owner to object to: text among mine's laid
out elements (DIFF-25); when additions are at one place, and the order where both sides
moved things (DIFF-27); when an `id` counts as a key, and that the roots are always paired
(DIFF-28).

Added in building the buttons, for the owner to object to: the comparison belongs to its tab
and the tab's keys are off while it covers the views (DIFF-8); a long name shortened on the
button (DIFF-22); nothing chosen after a change that was not a take (DIFF-19).

From D53 (owner, 2026-12-05), each as proposed: the comparison of two tabs is a tab of its
own (DIFF-44); the compare view's texts stay read only, a document is edited in its own tab
(DIFF-11, DIFF-44); "synchronized" means the two sides scroll together (DIFF-46), and
splitting a side's text in a comparison stays greyed out (TEXT-34); the key is Ctrl+Shift+M
(DIFF-43), chosen 2026-12-05 after Ctrl+Shift+D turned out to be View > Diagram.

## Decisions needed

None.

## Questions

- Is a text diff by line also wanted, as a switch, later? D47 leaves it out.
- Should a difference in an attribute's order ever be shown? DIFF-2 says never.
