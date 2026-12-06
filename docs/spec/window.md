# Window

How the views are laid out, and how the window looks.

## Rules

- **WIN-1** `[done]` Below the menu, the tabs of the open documents (OPEN-5). The tree is on
  the left. View > Layout chooses what is on the right:
  *Text above grid* (the default), as in XML Marker (XM-1), or *Grid above text*. The change is
  immediate and keeps the open file. The find bar sits directly above the text when open
  (TEXT-12), and the problems list directly under it when there are problems (OPEN-13). The
  borders between the views can be dragged; each layout keeps its own grid height. The choice
  is remembered (WIN-3). View > Grid hides the grid, and its cell pane, so that the text and the
  reference preview (REF-5) have the room; the arrow keys then go to the tree. Remembered
  too. View > Diagram (Ctrl+Shift+D) shows the structure diagram in the grid's place, with a
  height of its own per layout, also while the grid is hidden (D36); remembered too. Grid and
  Diagram exclude each other, in View and in Settings: switching one on switches the other
  off, and both may be off (D37). Switching the diagram off brings back the grid it replaced.
  The cell pane can be chosen while the grid is shown. Its
  *Levels* control collapses it below a depth, and Find's match and XPath's results mark
  their boxes. *Export as SVG…* writes it as an image.
- **WIN-3** `[done]` Settings are remembered between sessions: the layout (WIN-1), attribute
  rows in the tree (TREE-1), whether the grid is shown (WIN-1), the Format options (FMT-10 to FMT-13), and Find's match case and
  whole word (TEXT-12), and the recent files (OPEN-12). They are kept in `xml-atlas/settings.toml` in the platform's
  configuration folder (`~/.config` on Linux, `%APPDATA%` on Windows, `~/Library/Application
  Support` on macOS); `XML_ATLAS_SETTINGS` can name another file. The file is written, atomically,
  whenever a setting changes, and not before; it is readable TOML. A missing file gives the
  defaults; a line that cannot be read is skipped, with a warning in the log, and the others
  still count.

  Also remembered (D38): the window's size and whether it was maximized (on macOS the size
  only; never its position, which Wayland does not tell), and each pane's share of the room
  it has, per layout for the grid and the diagram. A share changes only when its border is
  dragged, so neither what a pane holds nor a smaller window changes it, and a pane keeps its
  share when the window changes its size. The tree is 320 points wide until it is dragged.
  The problems and XPath results are never higher than their rows need. View > Layout > *Reset layout*,
  and Settings > Views > *Reset to defaults*, give the panes their first sizes again and
  leave the window as it is. A change of the window is written a second after it stops, or
  at exit.
- **WIN-2** `[done]` Light and dark theme. View > Theme chooses *Follow system* (the default),
  *Light* or *Dark*; the choice is remembered (WIN-3) and takes effect at once. Text colours
  (TEXT-2), tree icons (TREE-11), highlights, grid hatching and problem markers follow it.
  Following the system: on Linux the program asks the desktop's settings portal
  (`org.freedesktop.appearance`, `color-scheme`, answered by GNOME, KDE and others) and
  follows it while running, because the window library does not report the theme there; with
  no portal it falls back to dark and says why in the log. On Windows and macOS the window
  library reports the system theme. The Qt XML Atlas has the same choice (QT-12).
- **WIN-4** `[built]` A Help menu. *XML Atlas Help* (also F1) opens a window with a short
  guide: opening files, the tree, the grid, the text, Find and Replace, formatting, undo and
  saving, the keys, and where the settings are. The guide is built into the program, so it
  works offline; its text is `apps/xml-atlas/assets/help.md`, or `help.<code>.md` in translation
  (LANG-16), both kept up to date with the features. *About XML Atlas* opens a card in the
  middle of the window (owner, 2026-11-26):
  the program's icon, drawn as shapes so that it is sharp at every scale, the name, the
  version, what the program is, buttons that open the project page and the releases, *Copy
  version info* (the version, operating system and processor, for a bug report; it then
  says *Copied*) and *Check for updates now* (PKG-7, greyed out while a check runs; what
  it finds is told in the status bar), and below them its licenses and where the
  libraries' licenses are. It is in the window's language (LANG-1).
  *Check for updates now* asks for a newer version at once (PKG-7, D30).
- **WIN-5** `[built]` A toolbar under the menu, after XML Marker's (XM-58): New, Open, Save |
  Cut, Copy, Paste | Undo, Redo, Find, XPath | Drill Up, Drill Down, Format | Diagram (D36,
  switches View > Diagram), Compare tabs (DIFF-43), Expand tree on click (TREE-12; shown pressed while on). Each button does
  what its menu entry or key does and is greyed out when that is: Save without changes, Cut and
  Copy without a text selection, Undo and Redo with nothing to undo or redo, the rest without
  an open document (except New and Open). Resting the pointer on a button names it and its key.
  The icons are drawn as shapes in the button's text colour, as the tree's are (TREE-11), no
  images and no font symbols: egui 0.37 takes symbols missing from its own fonts from the
  system's, and Windows has no font it finds for New, Open, Copy, Drill Up, Drill Down and
  Format, so 1.0.0 showed boxes there (reported 2026-11-18). View > Toolbar shows or hides it,
  remembered (WIN-3). Not like XML Marker: no Locate in tree, as the tree follows the selection
  by itself, and the toolbar stays under the menu; egui cannot move it.
- **WIN-6** `[built]` *Allow AI agents (MCP)* in Settings (WIN-11; in the View menu until
  2026-11-18), off by default and remembered (WIN-3),
  lets an agent such as Claude Code work in the window through `xml-atlas-cli mcp --window`
  (`docs/decisions.md`, D28). While it is on, the window listens on `127.0.0.1` and writes
  the port and a secret to `agent.json` next to the settings file, readable only by the
  user; turning it off or closing the window removes the file. An agent's call runs between
  two frames: a change is one undo step, its tab is shown and the element it changed
  selected, and the status bar names it ("Agent: rename /r/b"); a refusal is shown as a
  warning. The status bar says "Agent connected" while one is. An agent may open files as
  tabs and save, but not close a tab with unsaved changes. Tried by the owner with Claude
  Code on Linux (2026-11-17).
- **WIN-7** `[built]` Every colour of the window is part of the theme: panels, menus, the
  text and grid backgrounds, text and weak text, separators, buttons, the selection, links,
  warnings and errors, the syntax colours (TEXT-2), the marked element and find matches
  (TEXT-6, TEXT-12), the grid's hatching (GRID-13), tree icons (TREE-11), problem markers
  (OPEN-13) and the signs of a comparison (DIFF-10); also corner rounding and spacing. Changing the theme changes all of them at
  once and costs nothing per frame. Every built-in theme passes a contrast check: 4.5:1 for
  text and syntax colours, 3:1 for weak text, on their backgrounds (`docs/decisions.md`, D29).
  So far (D29 steps 1 and 2): the colours are in one `Theme` in
  `apps/xml-atlas/src/theme.rs`, and a test checks the contrast of every built-in theme.
  Dark's weak text (2.66:1) and punctuation (4.36:1) and Classic Light's weak text (2.89:1)
  miss it and are kept as in 1.0 (owner, 2026-11-18). The signs of a comparison joined the
  theme with WIN-10; corner rounding and spacing are the theme's `Shape`, set by *Native*
  and in a file's `[shape]` part (WIN-10, WIN-16; D29 step 4.1).
- **WIN-8** `[built]` A softer Light: menus, toolbars and the status bar in a light grey
  (232), the tree, grid, cell pane and text a little lighter (247), darker separators (182)
  and text (45), so the views stand apart and the window glares less. It is the light variant
  of the *XML Atlas* style; 1.0's Light is the light variant of the *Classic* style (WIN-9).
  Until WIN-9, *Light style* in Settings (WIN-11) chose *Soft grey* (the default) or
  *Classic, as in 1.0*. The owner
  chose these from three candidates in the running program (2026-11-18): a light grey, a
  mid grey (220 and 244) and a warm paper tint. Dark stays as it is.
- **WIN-9** `[built]` A theme is two choices, both remembered (WIN-3): the *mode* of
  WIN-2 (Follow system, Light, Dark) and the *style*. Every style has a light and a dark
  variant; the mode picks which one shows. The styles, in this order:
  - *XML Atlas*, the default: Soft grey (WIN-8) and today's Dark.
  - *Classic, as in 1.0*: 1.0's Light and today's Dark.
  - *Native* (WIN-16): it looks like the system it runs on.
  - Each theme file (WIN-10), by its file name without `.toml`, in alphabetical order.

  The style replaces *Light style* (owner, 2026-12-05): a saved `light_style = "classic"`
  is read as the style Classic, and `light_style` is no longer written. Both choices are in
  Settings > Appearance, with examples (WIN-12), and in View > Theme (WIN-14), which also
  has *Save a copy of this theme* and *Open the themes folder* (WIN-10). A changed style
  takes effect at once and costs nothing per frame (WIN-7).
- **WIN-10** `[built]` Theme files: TOML in `themes/` next to the settings file (WIN-3),
  edited in a text editor; there is no editor in the window. Each `.toml` file there is a
  style (WIN-9). A file holds colours only (owner, 2026-12-05), in a `[light]` and a
  `[dark]` part, each colour as `"#rrggbb"` or `"#rrggbbaa"`, by these names:
  - the window: `panel` (menus, toolbars, status bar, dialogs), `view` (tree, grid, cell
    pane, text), `stripes` (every other row), `field` (text fields, scroll bar tracks),
    `separator`, `text`, `weak_text`, `button`, `button_hover`, `button_active`,
    `selection`, `selection_text`, `link`, `warning`, `error`;
  - the syntax (TEXT-2), also the tree's icons: `code`, `tag`, `attribute_name`,
    `attribute_value`, `comment`, `punctuation`;
  - the views: `selected_element` (TEXT-6), `marked_item` and `marked_item_outline`
    (TEXT-11), `text_selection`, `hatch` (GRID-13), `active_view` (TEXT-30), and the signs
    of a comparison, `added`, `removed`, `changed` (DIFF-10).

  A colour that is not in the file comes from the XML Atlas style's variant, except those
  that follow from others there: `selected_element`, `marked_item`, `marked_item_outline`,
  `text_selection` and `active_view` follow the file's `selection` and `selection_text`,
  and `hatch` its `weak_text`, as in the built-in styles. A missing part is the XML Atlas
  style's variant. A value that is not a colour, an unknown name or a file that is not
  TOML is left out the same way, with a warning in the log and on the status bar naming the
  file, the part and the name; the rest of the file still counts. The built-in styles'
  contrast check (WIN-7) does not apply to a file: its colours are the user's.

  *Save a copy of this theme* writes the shown style, both variants and every colour by
  name, to `themes/<style> copy.toml` (`copy 2`, `copy 3` when that exists), with a
  comment at the top that says what the file is and where the names are explained; it
  chooses that file as the style and shows the folder. *Open the themes folder* shows it,
  made first if there is none. The folder is read at start and again when the window gets
  the focus back: a new file is a new style, a changed one is read again and shown at once,
  and when the chosen file is gone the style is XML Atlas, with a warning in the log. Files
  are read then, never per frame. The help (WIN-4) describes the file.
  Since WIN-16 a file also has a `[shape]` part, the same for light and dark,
  with whole pixels from 0 to 24: `corner_radius` (buttons, fields, list rows),
  `window_corner_radius` (menus, dialogs, tooltips), `item_spacing_x`, `item_spacing_y`
  (between widgets) and `button_padding_x`, `button_padding_y` (inside a button). A number
  out of range or missing comes from the XML Atlas style, which keeps egui's own shape, as
  Classic does. *Save a copy of this theme* writes `[shape]` too.
- **WIN-16** `[built]` *Native*, a style (WIN-9) that looks like the system it runs on,
  as far as egui allows (`docs/decisions.md`, D29). Which system is decided at start:
  Windows gives *Windows 11*, macOS *macOS*, and Linux *Breeze* when `XDG_CURRENT_DESKTOP`
  names KDE, else *Adwaita* (GNOME and every other desktop). Each has a light and a dark
  variant and a shape (WIN-10's `[shape]`): its colours, corner rounding and spacing. They
  are our own choice, made by looking at the system and its published design guidelines
  (Fluent for Windows 11, Apple's Human Interface Guidelines, the GNOME and KDE guidelines);
  nothing of the systems' is copied, and no asset of theirs is used. The owner looks at
  each in the running program before it is released, as for WIN-8. Every Native variant
  passes WIN-7's contrast check with no exemption.

  The system's accent colour fills the selection and what follows it (the selected
  element, the marked item, the text selection, the active view, the focus), followed while
  running:
  - Windows: `AccentColor` in `HKCU\Software\Microsoft\Windows\DWM`, read at start and
    when the window gets the focus back.
  - Linux: `accent-color` in the settings portal's `org.freedesktop.appearance`, read and
    followed by the thread that follows light and dark (WIN-2). GNOME 47 and KDE Plasma 6
    answer it; a value outside 0 to 1 is none.
  - macOS `[built]`: `NSColor.controlAccentColor`, converted to sRGB and read as its red,
    green and blue, at start and when the window gets the focus back, as on Windows. It
    needs no `unsafe` (`docs/decisions.md`, D29, step 4.2). It is the colour the user chose
    in System Settings: red, orange, yellow, green, blue, purple, pink or graphite, and the
    system's blue for Multicolor. A component a hair outside 0 to 1 is taken as 0 or 1.

  Without an accent colour, the variant's own blue. The selection's text is black or white,
  whichever reads better; one of the two always has 4.5:1 (WIN-7) on any colour, so the
  accent is used as it is. The text selection behind the syntax colours is the accent
  tinted into the view, by 30% at most and less where a syntax colour would fall below 3:1
  on it. Native's example in Settings (WIN-12)
  shows this system's variant with the current accent. The system's UI font is WIN-17
  (owner, 2026-12-05: a step of its own).
- **WIN-17** `[built]` Native (WIN-16) uses the system's UI font for menus, toolbars,
  buttons, labels, dialogs and the status bar, as far as egui allows (`docs/decisions.md`,
  D29, step 4.3). The font of the text, the tree and the grid stays the user's (TEXT-25).
  - **Which font:** the one the system names as its UI font, found with `fontique`'s
    generic family `system-ui`: Segoe UI on Windows, the system font on macOS, and on Linux
    what the desktop's font configuration says for `system-ui`. It is read from the
    installed file when the program runs; nothing of it is bundled or copied, as the
    systems' own fonts may not be redistributed.
  - **Behind it:** egui's own proportional fonts stay behind it, for the characters it
    lacks, such as the check mark, the arrows and the symbols in the menus, and so does the
    font for the language's script (LANG-19), so Japanese is drawn with the system font's
    fallback as before. A font that is not found, cannot be read or has no letters leaves
    egui's fonts as they are, with a warning in the log.
  - **Only Native:** XML Atlas, Classic and a theme file keep egui's font. There is no
    setting of its own: choosing Native chooses its font, and any other style takes it
    away at once. Sizes stay egui's; the owner looks at the widths in the running program,
    as for WIN-16.
  - **Cost:** looking a family up among the system's fonts takes about 50 ms (TEXT-25), so
    it is never done on the window's thread: a thread looks it up and reads the file when
    Native is chosen, at start or later, and the window changes the font when it is ready;
    until then the window shows egui's font. The result is kept for the rest of the run.
    Per frame it costs nothing. Measured in the build: the lookup, the change of font, and
    the start-up time with Native chosen before and after.
- **WIN-18** `[planned]` On macOS the menus are the system's, at the top of the screen, not
  in the window (owner, 2026-11-17; `docs/decisions.md`, D55). Windows and Linux keep the
  menu bar in the window (WIN-14).
  - **The same menus:** the six menus of WIN-14 hold the same entries in the same order, in
    the window's language (LANG-1), with the same keys, greyed out where they do not apply,
    and checked where they are switches. A command done from a menu, from its key or from
    the toolbar takes the same path.
  - **What macOS adds,** as its guidelines ask: an application menu, *XML Atlas*, first on
    the left, with *About XML Atlas*, *Settings…* (Cmd+,), *Services*, *Hide XML Atlas*
    (Cmd+H), *Hide Others*, *Show All* and *Quit XML Atlas* (Cmd+Q). *About*, *Settings…*
    and *Quit* leave Help and File there, and nothing else moves. A *Window* menu with the
    system's *Minimize*, *Zoom* and *Bring All to Front* comes before Help, and Help is the
    system's, with its search field.
  - **One definition.** The entries are defined once, as data: the command, its label in
    each language, its key, and its state (applies, greyed out with a reason, checked). The
    window's menus draw them on Windows and Linux, the system's on macOS. A test checks
    that every entry of the data is in the window's menus and the other way round, in
    each of the five languages, so the two cannot differ.
  - **State.** The system's menu is built once, at start. A change of language, of what
    applies, of a check mark, of the recent files, and an entry that comes and goes (*Save
    as UTF-8*) is handed over when it happens: each frame compares the data with what was
    handed over last, and nothing else costs anything.
  - **Keys.** The system takes the keys of the menu's entries and answers with the same
    command. The clipboard entries go to the field or view that has the focus, as the keys
    do. The window has no menu bar of its own on macOS, so the toolbar is right under the
    title bar, and the keys that open a window menu (`menu_keys.rs`) do nothing there.
  - **What a system menu cannot do:** show a reason on hover. A greyed-out entry on macOS
    is greyed out without it; the Help says where the reasons are (WIN-14's table).
  - **Order of work:** (1, built) the entries as data, and the window's menus drawn from
    them, on every system, with no visible change; (2, built) the system's menu on macOS, with the
    application menu and the Window menu, and the events; (3) the owner looks at it on a
    Mac, with every menu open, in each language.

- **WIN-11** `[built]` *File > Settings…* (Ctrl+,; Cmd+, on macOS) opens a window with
  every remembered setting (WIN-3), in sections: *Appearance* (theme mode, style, the
  font of text, tree and grid, the toolbar), *Localization* (the language, LANG-6),
  *Views* (layout, attribute rows in the tree,
  whether a click in the text expands it (TREE-12), the grid, the cell pane, word wrap for the tabs not switched with Alt+Z), *References* (REF-12, with the preview and its tree, and the rules files, REF-13), *Schemas* (XSD-2), *Format* (as Tools > Format
  options…), *Updates* (PKG-7: on or off, when it last checked, *Check now*) and *AI agents* (WIN-6). The font's *Choose…* opens the font dialog (TEXT-25). A
  change applies and is saved at once, without OK and Cancel; each section has *Reset to
  defaults*. A test checks that every setting but the recent files and the find options is
  in a section, so a new setting cannot be left out.
  The View menu keeps word wrap, the layout, the grid, the cell pane, attribute rows,
  expanding on a click in the text, the toolbar and the theme mode, and Tools > References
  keeps references, their preview and its tree, as shortcuts to the same settings; *Allow AI
  agents* is only in Settings. Not in Settings: the recent files, window and pane sizes, the find
  options (`docs/decisions.md`, D31).
  How the window looks is WIN-15.
- **WIN-12** `[built]` Settings > Appearance shows how each theme looks: above each of
  *Follow system*, *Light*, *Dark*, *Soft grey* and *Classic* a small example window with
  menu, toolbar, tree, coloured text, the selected element, grid and status bar, in that
  theme's colours. *Follow system* is half light, half dark; it and *Light* show the chosen
  light style. A click on an example chooses it. The examples are drawn from the themes,
  not stored as images. On a screen too low for the section, it scrolls.
  Since WIN-9 the examples of *Soft grey* and *Classic* are those of the styles, one for
  each: XML Atlas, Classic and each theme file, in the variant the mode shows (Follow
  system: half light, half dark), so a file's example shows its colours. The examples of
  the modes show the chosen style.

- **WIN-15** `[built]` Settings looks like VS Code's settings (`docs/decisions.md`, D50):
  - *Window:* it stays a window over the main one, which can be moved and resized. It opens
    at about 80% of the main window's width and height, and never smaller than its least
    size. Its size is not remembered (D38).
  - *Search:* a field across the top, *Search settings*, which has the keys as soon as the window
    opens. Every word typed must appear, case ignored, in a setting's section, name or
    description, in the language shown. While the field has text, the page lists the
    matching settings of every section, each group under its section's title, and the
    list on the left shows only the sections that have a match; a click on one scrolls to
    its group. With no match the page says *No settings found*. Escape empties the field,
    and the section chosen before shows again.
  - *Sections:* the list on the left names them as plain text; the one shown is bold and
    marked. One section is shown at a time, under its title, as now.
  - *A setting* is a block. Its first line is the section in normal weight and the name in
    bold, *Views: **Word wrap in every tab***; built in the strong text colour, as egui's
    interface font has no bold face. Under it a description in weak text says what
    the setting does, and under that is its control, left-aligned and no wider than it needs.
    A block under the pointer gets a faint background. On/off settings are a checkbox with
    the description as its label; choices without pictures (the layout, the language)
    are a drop-down; the theme and the style keep their examples (WIN-12). The notes
    under today's sections become the descriptions of the settings they explain.
  - *Changed:* a setting that is not at its default has a 2-pixel accent bar along the
    left of its block. Its right-click menu has *Reset setting*, greyed out with the reason
    when it is at its default. *Reset to defaults* stays under each section. Changes apply and
    are saved at once, as now (WIN-11).
  - The settings, by section: *Appearance:* Theme, Style (WIN-9), Font (the font and size,
    *Choose…*), Toolbar. *Localization:* Language (LANG-6). *Views:* Layout, Attributes in
    the tree, Expand the tree on a click in the text, Grid, Cell pane, Diagram, Word wrap in
    every tab. *References:* Resolve references, Preview, Preview tree, Rules files (the
    list of REF-13 as one block). *Format:* Indent, Attributes in a tag line, Remove
    comments, Trim text. *Updates:* Check for newer versions (with when it last checked and
    *Check now*). *AI agents:* Allow AI agents (MCP).
- **WIN-13** `[built]` Keys in menus, context menus and tooltips (D37) are set to the right
  of the entry, aligned, and read as the platform names them: Cmd for Ctrl on macOS. Each
  label is made from the shortcut its handler takes (`apps/xml-atlas/src/keys.rs`). Ctrl+Q is
  File > Quit and asks as it does (OPEN-11). Ctrl+I is Tools > Format; a focused text field
  keeps it. The built-in guide and these specs write Ctrl.
- **WIN-14** `[built]` Six menus (D37). `>` is a submenu, `|` a separator.
  - *File*: New, Open, Open Recent> | Save, Save As, Save as UTF-8 | Close | Settings |
    Quit.
  - *Edit*: Undo, Redo | Cut, Copy, Paste, Select All | Find, Find next, Find previous,
    Find in element, Replace | Element> (Rename, Delete, Duplicate, Move up, Move down),
    which act on the selected element as its tree row's menu does (TREE-9), show it in the
    tree and give the tree the arrow keys.
  - *View*: Layout> (Grid above text, Text above grid, Reset layout) | Tree, Text, Grid,
    Diagram, Cell pane, Preview, Preview tree, Problems (WIN-19) | Attributes in the tree, Expand the tree on a click in the text, Collapse the tree
    | Word wrap, Formatted view (TEXT-24) | Toolbar, Font, Theme> (Follow system, Light,
    Dark | the styles of WIN-9 | Save a copy of this theme, Open the themes folder).
  - *Navigate*: Drill Up, Drill Down | Go to reference target, Go to line | Next tab,
    Previous tab | the bookmarks (TREE-15).
  - *Tools*: XPath, Compare with…, Compare tabs (DIFF-43), Compare with revision…, Merge
    files… | Format, Compact, Format options | References> (Resolve references,
    Preview, Preview tree, Rules files, which opens Settings > References).
  - *Help*: XML Atlas Help, Check for updates now, About XML Atlas.

  An entry that does not apply stays in its place, greyed out, and says why on hover. Go to
  reference target is greyed out while references are off or the file has no rules; whether
  the selection is a reference is said when it is chosen. The arrow keys move along the
  bar and into and out of the submenus (#167).
- **WIN-19** `[built]` Every view has a small ✕, always shown, in the corner of its header,
  and closing a view is the same as switching it off in View (owner, 2026-12-06; D38, item 6).
  - **Which views:** the tree, the text, the grid, the cell pane, the diagram, the reference
    preview and its tree (REF-5, REF-10), the problems list (OPEN-13) and the XPath results
    (XP-4). With several views of the text each has its ✕ in its header (TEXT-32) and it
    closes that view; with one view the ✕ sits left of the split button and closes the text.
    The XPath results' ✕ clears them; the next query brings them back.
  - **One switch.** The ✕ and the entry in View set the same setting, so they cannot differ:
    the ✕ unchecks the entry, and checking the entry brings the view back where it was, with
    the size it had. The setting is remembered (WIN-3).
  - **New entries.** View gets *Tree*, *Text* and *Problems*, next to Grid, Diagram and Cell
    pane. The XPath results come back with the next query, as they do now (XP-4). The preview
    and its tree are in Tools > References today and are listed in View as well.
  - **Cannot all go.** The text and the tree stay while the other is gone: closing one of
    the two greys the ✕ of the other and says why on hover. A document always has one of
    them to show.
  - **Closed problems.** With the problems list closed the status bar still shows the first
    error (OPEN-13); a click on it opens the list again and goes to that problem.
  - **Keys and accessibility.** The ✕ has a tooltip with the view's name (*Close Grid*), in
    the window's language (LANG-1), and takes the keyboard like any button. Arrow keys go
    to a view that is shown, as when it is switched off in View today (WIN-1).
  - **Settings.** Tree, Text and Problems are in Settings > Views as well, and *Reset to
    defaults* brings them back.
  - **Cost.** A closed view costs nothing per frame, as one switched off in View does today
    (rule 2 of AGENTS.md).

## Acceptance tests

- Choose Text above grid, turn off View > Attributes in the tree, choose Tabs in Tools > Format
  options, quit, start again: all three are as chosen.
- Drag the tree's, the grid's and the preview's borders, resize the window, quit, start again:
  all four are as left. Maximize, quit, start again: maximized, and un-maximizing gives the
  size from before. View > Layout > Reset layout: the panes' first sizes, the window unchanged.
- Open a file with problems, choose View > Layout > Text above grid: text on top, the
  problems list under it, the grid at the bottom; the selection is unchanged. Choose Grid above
  text: back as before.
- With the system in light mode, start XML Atlas: it is light. Switch View > Theme to Dark: the
  whole window turns dark at once, without reopening the file.
- With Follow system, switch the desktop between light and dark while XML Atlas runs: the
  window follows within a moment.
- In Settings > Appearance click the picture of Dark: the window turns dark. Click the
  picture of Classic: the pictures of Light and of Follow system's left half change with it.
- Open Settings and type `wrap`: Views: Word wrap in every tab is listed, under Views, and
  the list on the left shows Views only. Press Escape: the section from before is back.
  Type `zzz`: *No settings found*.
- In Settings > Views turn on Diagram: an accent bar appears at its left. Right-click it,
  *Reset setting*: the bar is gone and the grid is back. In German, the same search with
  `Zeilenumbruch` finds the same setting.
- Press F1: the help window opens, its text wraps with the window's width and scrolls. Help >
  About XML Atlas shows the version the package was built as; its links open in the browser.
- Turn on *Allow AI agents (MCP)* in Settings and connect Claude Code with `xml-atlas-cli mcp
  --window --root DIR` (D54); ask it to rename an element in the open file: the tab shows it renamed and
  selected, Ctrl+Z undoes it. Ask it to close the tab: refused while there are unsaved
  changes. Turn the setting off: `agent.json` is gone and the agent is told to turn it on.
- Click the ✕ of the grid: the grid and its cell pane are gone and View > Grid is unchecked.
  Check View > Grid: it is back with the height it had. Quit, start again: as left.
- Close the text: the tree stays and its ✕ is greyed out, with the reason on hover. View >
  Text brings the text back. Do the same with the tree.
- Close the problems list of a file with errors: the status bar still shows the first error,
  and a click on it opens the list and selects that problem.
- Turn off View > Toolbar, quit and start again: no toolbar. Turn it on: click a grid row,
  then Drill Up and Drill Down on the toolbar: the selection goes to the parent and back.
  Select text, Copy and Paste on the toolbar: pasted at the cursor.
- Choose Style Native with Follow system, switch the desktop between light and dark: the
  window follows, in Native's variants. On Windows or on GNOME 47, change the system's
  accent colour to a yellow and go back to the window: the selection takes it, and selected
  text can still be read. On KDE, Native is Breeze; on GNOME, Adwaita.
- Save a copy of Native, set `corner_radius = 0` in its `[shape]` part: buttons and fields
  have square corners. Write `corner_radius = 99`: the corners are as in XML Atlas, and the
  status bar names the line.
- With a settings file from before WIN-9 that has `light_style = "classic"`, start: the
  style is Classic, and the light window looks as in 1.0.
- In Light mode, View > Theme > Save a copy of this theme: a file `XML Atlas copy.toml`
  appears in the themes folder, which opens, and the style is that file; the window looks
  the same. Change `tag` in its `[light]` part in a text editor and go back to the window:
  the tags have the new colour, without choosing anything. Write `tag = "nonsense"`: the
  tags have the XML Atlas colour, and the status bar names the file, `[light]` and `tag`.
  Rename the file to `Größe.toml`: the style list has *Größe*, and Settings > Appearance
  shows its example. Delete it: the style is XML Atlas.

## Seen in the reference programs

- XML Marker: tree top left with the error list as a second tab, its Table Selection Browser
  bottom left, the text top right and its Tree Selection Browser (the grid) bottom right
  (XM-1). There is no theme setting.
- Qt XML Atlas: tree docked left, text in the middle, table docked below; a light and dark
  theme chosen in a dialog, by default following the system (QT-12).

## Decided

- Both layouts, switchable: today's and XML Marker's (WIN-1). (Owner, 2026-11-14.)
- Theme support: light, dark, and following the system (WIN-2). (Owner, 2026-11-14.)
- The default layout, until the user changes it: tree on the left, text at the top right,
  the grid below the text. (Owner, 2026-11-16.)
- Help holds a built-in guide and About, and later the check for a newer version (WIN-4,
  PKG-7). (Owner, 2026-11-17.)
- A toolbar after XML Marker's, without Locate in tree, fixed under the menu; File > New
  added for it (WIN-5, OPEN-22). (Owner, 2026-11-17.)
- Themes (D29): dark is good, light is too light next to it, users will want to change the
  colours, and a native look. A softer Light first; then a style next to the light/dark
  mode, Native as one style, theme files edited in a text editor (WIN-7 to WIN-10). The
  macOS menu bar at the top of the screen later, as its own decision. (Owner, 2026-11-17.)
- A close ✕ on every view (WIN-19), always shown, not only on hover. The text and the tree
  cannot both be closed. The problems list may be closed, and the status bar's first error
  opens it again; D38's *cannot be closed* is changed. The find, XPath and Go to line bars
  stay as they are. (Owner, 2026-12-06.)

## Questions

None open.
