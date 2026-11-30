# Diff

Compare two versions of an XML file and show what changed: two files on disk, or two revisions
of one file in git (`docs/decisions.md`, D47). The comparison is of structure, not of lines:
a file that Format or another editor only re-laid-out has no differences. Nothing here changes
a document (AGENTS.md, rule 7). Rules not built yet are `[planned]`.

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
  `&amp;`, CDATA against plain text). Text is compared with its inner whitespace as it is;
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
  *Close comparison*. Reading and comparing run on a thread; the view says so meanwhile, and
  says why when the file cannot be read.
- **DIFF-9** `[built]` Side by side: the left document and the right one, each as a tree
  above its text, with a list of the differences between them (a row each: sign, path, and
  the values of a change). Choosing a difference, or the next and previous one with **F8**
  and **Shift+F8** (going round at the ends), marks it in both texts, brings each to it and
  opens each tree up to it; a part that is only on one side has nothing to show on the other,
  which says so. Scrolling is linked at the chosen difference only, not line by line, as the
  sides differ in length. A click in a tree selects there, as in the document's own tree, and
  takes the difference's mark off the text.
- **DIFF-10** `[built]` Marks: green for a part only on the right, red for a part only on
  the left, yellow for a part that differs, in the text's gutter and on the tree's rows,
  each also with a sign (`+`, `-`, `~`), so that colour alone says nothing (as the themes do,
  WIN-12).
- **DIFF-11** `[built]` The compare view is read-only: typing, cutting and pasting do nothing
  (copying works). A difference is taken over to the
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

## Acceptance tests

- Open an indented file, Format it with other settings, compare the two: no differences.
- Change an attribute value, remove an element and add a comment: three differences, marked
  on both sides, and the next-difference key steps through them in document order.
- Compare a file that has CRLF, a byte order mark and non-ASCII text with a copy saved as
  UTF-16: no differences.
- In a repository, compare the file with its previous commit: the differences are those of
  that commit, and `git status` afterwards shows nothing changed.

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

## Decisions needed

None. DIFF-14 (owner, 2026-11-30): F8 and Shift+F8, as F7 is planned for *Reparse all*.

## Questions

- Is a text diff by line also wanted, as a switch, later? D47 leaves it out.
- Should a difference in an attribute's order ever be shown? DIFF-2 says never.
