# Schema validation

Checking a document against an XML Schema (XSD): an `order` without its `customer`, a
`quantity` of `-3` where the schema asks for a positive number, an attribute the schema does
not know. A well-formed document can still be wrong for the program that reads it; the schema
says what that program expects (`docs/decisions.md`, D51).

```xml
<?xml version="1.0" encoding="UTF-8"?>
<orders xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
        xsi:noNamespaceSchemaLocation="orders.xsd">
  <order id="1"><quantity>-3</quantity></order>
</orders>
```

Against a schema that wants a `customer` first in each `order` and a positive `quantity`, this
has two errors: one at `<order`, one at `<quantity`.

## Rules

- **XSD-1** `[done]` Which schema a document is validated against:
  1. The first schema in Settings > Schemas (XSD-2) that is switched on and whose *Use for*
     names the document. It is used in place of anything the document names.
  2. Otherwise, the schemas the root element names: `xsi:noNamespaceSchemaLocation`, and each
     pair of namespace and location in `xsi:schemaLocation`. A relative location is read
     from the document's folder. A new document that was never saved has no folder: only a
     schema from Settings or an absolute location applies. Locations named on elements
     other than the root are not followed.
  3. Otherwise, the document is not validated, and nothing says so but the status bar
     (XSD-6).

  The schemas each schema includes, imports or redefines are read too, relative to it. The
  schema of the `xml` namespace (`xml:lang`, `xml:space`) is built in. Nothing is looked
  for beside or above the document, and no catalog file is read (D41).
- **XSD-2** `[built]` Settings > Schemas lists schema files, each where it is on disk (not
  copied, so that its includes still find their files), with:
  - a checkbox: off, the schema is not used. A schema added with *Add…* is on;
  - *Use for*: patterns separated by `;`, as for rules files (REF-13). Empty names no
    document;
  - *Remove*, which takes it off the list and leaves the file.

  Under the list, *Web addresses*: each line maps the start of an address to a local folder
  or file, so `https://example.com/schemas/` read from `C:\schemas\example\` loads
  `https://example.com/schemas/order.xsd` from `C:\schemas\example\order.xsd` (XSD-8). And
  a switch *Validate against schemas*, on by default: off, nothing is validated and the
  status bar says nothing of schemas. The switch is kept in the settings file (WIN-3); the
  list and the addresses in `schemas.json` beside it, so that the CLI and the agents read
  the same list as the window (XSD-10, XSD-11).
- **XSD-3** `[built]` Validation runs by itself, on a thread of its own: after a document
  opens, after Settings > Schemas changes, and after each edit, once typing pauses as for
  the reference check (TEXT-22). It checks the text as it is in the window, saved or not. A
  new edit stops a run under way; the results of an older text are never shown. The window
  does not wait for it: scrolling, selecting and typing go on while it runs. The schemas
  are read once and kept until one of their files changes on disk or Settings > Schemas
  changes.
- **XSD-4** `[built]` Each validation error is a problem in the problems list (OPEN-13),
  marked in the text as the others are: `Line N, column C: Schema: message`, at the start
  tag of the element it is about, or at its attribute. *Schema:* and the messages of
  XSD-5 are translated (LANG-2); what the validator says of the document stays in English.
  At most 1,000 schema errors are listed; the last line says how many more there are. A
  document that is not well-formed is not validated: its parse errors are listed as now,
  and the status bar says it was not validated.
- **XSD-5** `[done]` A schema that cannot be used is a problem at the attribute that names
  it, or at the root element's start tag for a schema from Settings, naming the file or
  address and why: not found, not readable, not a valid schema (with its line), on the web
  and not mapped (XSD-8). The document is then validated against the rest, or not at all if
  nothing is left.
- **XSD-6** `[built]` The status bar says what happened, after the parse errors (OPEN-13):
  *Validating…* while it runs, *Valid (orders.xsd)*, *12 schema errors*, *Not validated:
  not well-formed*, or *No schema*. A click on it opens Settings > Schemas when there is no
  schema, otherwise selects the first schema error. Nothing is shown while *Validate
  against schemas* is off.
- **XSD-7** `[built]` Validation only reads. It does not add the default values a schema
  gives to attributes, does not change whitespace, and does not touch the document's bytes
  (`AGENTS.md` rule 7).
- **XSD-8** `[done]` Nothing is fetched from the network, whatever the scheme (`http`,
  `https`, `ftp`). An address is loaded only through a mapping of Settings > Schemas
  (XSD-2); one that no mapping covers is a problem (XSD-5): "`https://…/order.xsd` was not
  loaded: XML Atlas does not fetch schemas. Map the address to a local copy in Settings >
  Schemas."
- **XSD-9** `[done]` XSD 1.0, and XSD 1.1 where the schema asks for it with
  `vc:minVersion="1.1"`, assertions (`xs:assert`) included. Both as the W3C defines them.
- **XSD-10** `[done]` `xml-atlas-cli validate FILE [--schema XSD]...` prints each error as
  `FILE:LINE:COLUMN: message`, then how many there are and the time: `1 schema error
  against orders.xsd, in 2.1 ms`, or `valid against orders.xsd, in 2.1 ms`. Without `--schema` the
  schemas come as in XSD-1, from the same settings file. Its exit status is 0 when the
  document is valid, 1 when it is not, and 2 when it could not be validated (not
  well-formed, no schema, a schema that cannot be used).
- **XSD-11** `[built]` Agents (MCP) get the schema errors with the other problems in the
  `problems` tool, on files and on the open tabs (D28), each with its kind `schema` (the
  others have `parse`, `encoding` or `reference`). On an open tab they are the window's
  own, with a note while a run is under way. Tested on files; on the window by reading the
  code only.
- **XSD-12** `[done]` Cost. Opening a file does no more than before: validation starts
  after it opens, off the window's thread, and not at all for a document without a schema.
  The validator streams the text, so its memory does not grow with the file. Measured
  2026-12-03 on Linux (Ryzen, release build), `xml-atlas-cli validate fixtures/orders.xml
  --schema fixtures/orders.xsd`, five runs: 4.56 to 4.66 s for the 100 MiB fixture, median
  4.58 s, 1.4 s of it reading the text (a schema that skips all content); 10 MiB in 0.47 s.
  The most memory used, 280 MB, is what opening the file takes without validating it. A
  clean release build of the window and the CLI took 113 s against 98 s on `main`; the
  window grew from 33.2 to 38.9 MB, the CLI from 7.5 to 13.0 MB.

## How to check it

- The example above with an `orders.xsd` beside it: two errors in the problems list, one at
  `<order`, one at `<quantity`; the status bar says *2 schema errors*. Add the `customer`
  and type `3`: after the pause both go and it says *Valid (orders.xsd)*.
- The same file with a byte order mark, CRLF line endings and non-ASCII element names
  (`<Bestellung>`, `<数量>`): the same errors at the same lines and columns.
- Rename `orders.xsd` on disk: one problem at the `xsi:noNamespaceSchemaLocation`
  attribute, "not found". Add the schema in Settings > Schemas under its new name with
  *Use for* `orders*.xml`: validated again, without changing the document.
- A schema that imports `https://example.com/…`: a problem names the address; map it to a
  local folder in Settings: the problem goes. Nothing goes over the network (checked with
  the network off).
- Open the 100 MiB fixture with a schema and scroll and type at once while it validates: the
  window keeps responding, and the status bar says *Validating…* until it is done.
- `xml-atlas-cli validate` on a valid file exits with 0, on the example with 1, on a file
  without a schema with 2.

## Seen in the reference programs

Not looked at yet: whether XML Marker or the Qt XML Atlas validates against a schema.

## Decided

- Both the schema the document names and a list in Settings, the list first; validation by
  itself after each pause, on a thread; nothing fetched from the web, addresses mapped to
  local copies in Settings; the `xsd-schema` crate does the validating. (Owner, 2026-12-03,
  D51.)

## Questions

- Should the problems list be able to show only the schema errors, or hide them, when there
  are many?
- Should XSD-1's list also say which root element a schema is for, as a second way to pick
  it, beside *Use for*?

## RELAX NG

The same check against a RELAX NG schema (ISO/IEC 19757-2), in its XML syntax (`.rng`) and its
compact syntax (`.rnc`). Many document formats are defined this way (DocBook, TEI, DITA,
Atom, OpenDocument), often with no XSD. A feature request of the owner (2026-12-06);
nothing here is built, and the choice of validator is open (Questions).

```xml
<?xml version="1.0" encoding="UTF-8"?>
<?xml-model href="orders.rng" type="application/xml" schematypens="http://relaxng.org/ns/structure/1.0"?>
<orders>
  <order id="1"><quantity>-3</quantity></order>
</orders>
```

### Rules

The rules of XSD-2 to XSD-8 and XSD-10 to XSD-12 hold for RELAX NG as written, with *schema*
meaning either kind, so that there is one list, one status bar, one problems list and one
`validate` command. The rules below are what differs.

- **RNG-1** `[planned]` Which schema a document is validated against, in XSD-1's order:
  1. The first schema in Settings > Schemas (XSD-2) that is switched on and whose *Use for*
     names the document. A schema is an XSD or a RELAX NG schema; the file says which: `.xsd`,
     `.rng` (XML syntax) or `.rnc` (compact syntax), and for another extension the first
     element, `grammar` or `element` in `http://relaxng.org/ns/structure/1.0`, or `xs:schema`.
  2. Otherwise, the `xml-model` processing instructions before the root element
     (<https://www.w3.org/TR/xml-model/>) whose `schematypens` is
     `http://relaxng.org/ns/structure/1.0` (XML syntax), or `application/relax-ng-compact-syntax`
     as `type` (compact syntax); `href` is read from the document's folder as XSD-1 reads a
     location. An `xml-model` for XSD (`http://www.w3.org/2001/XMLSchema`) names an XSD and
     is used as one. One that names Schematron or another language is ignored, and is not a
     problem.
  3. Otherwise, the schemas the root element names (XSD-1, 2), then no validation.

  A document is validated against every schema it gets, XSD and RELAX NG alike, and each
  error is listed once, with the schema it is from.
- **RNG-2** `[planned]` A RELAX NG schema's `include` and `externalRef` are read as an XSD's
  `include` and `import` are: relative to the schema, from disk, never from the network
  (XSD-8). `href` of an address that Settings maps (XSD-2) loads the local copy; one that is
  not mapped is a problem (XSD-5). `datatypeLibrary`: the built-in types and the XML Schema
  datatypes (`http://www.w3.org/2001/XMLSchema-datatypes`), as in every RELAX NG validator;
  another library is a problem that names it, and its `data` and `value` patterns do not
  match.
- **RNG-3** `[planned]` Each error is a problem as in XSD-4, `Line N, column C: RELAX NG:
  message`, at the start tag of the element it is about, or at its attribute. *RELAX NG:* is
  translated (LANG-2); the validator's message stays in English. A RELAX NG validator knows
  an element is wrong when it meets it, not what would have been right: the message says
  what it found and, where the validator can tell, what it expected (`element "quantity"
  not allowed here; expected "customer"`). One error per element at most, so a missing
  `customer` is one problem, not one for every element after it.
- **RNG-4** `[planned]` Validation only reads (XSD-7). RELAX NG's annotations (default values
  in a `.rnc` file with `=`) are not applied to the document. A `.rnc` file is read, never
  written, and not converted to `.rng` or the other way: that is a different feature.
- **RNG-5** `[planned]` `xml-atlas-cli validate FILE [--schema FILE]...` takes `.rng` and
  `.rnc` files as it takes `.xsd` files (XSD-10); the MCP `problems` tool lists RELAX NG
  errors with the kind `schema` (XSD-11), so an agent does not need to know which language
  caught an error.
- **RNG-6** `[planned]` Cost. As XSD-12: nothing at open, nothing for a document with no
  schema, validation on a thread of its own, and the schema read once and kept until a file
  changes. The build measures the 100 MiB fixture against a RELAX NG schema written for it,
  and memory against the document's size, and reports before and after. If the validator
  needs the whole document as a tree, the window validates documents up to a size the build
  measures, and for a bigger one the status bar says *Not validated: too large for RELAX
  NG* (OPEN-13), instead of slowing the window or growing without bound.
- **RNG-7** `[planned]` Settings > Schemas (XSD-2) shows each schema's kind (*XSD*, *RELAX
  NG*, *RELAX NG compact*) next to its path; *Add…* takes `.xsd`, `.rng`, `.rnc`; the switch
  *Validate against schemas* covers both. `schemas.json` keeps the list as before: older
  versions of the program ignore an entry whose kind they do not know.

### How to check it

- The example above with an `orders.rng` beside it that wants a `customer` first in each
  `order` and a positive `quantity`: two errors, one at `<order`, one at `<quantity`; the
  status bar says *2 schema errors*. Add the `customer` and type `3`: after the pause it says
  *Valid (orders.rng)*.
- The same schema as `orders.rnc`: the same two errors at the same places.
- The same file with a byte order mark, CRLF line endings and non-ASCII element names
  (`<Bestellung>`, `<数量>`): the same errors at the same lines and columns.
- A document with both an `xml-model` for an `.rng` and `xsi:noNamespaceSchemaLocation` for
  an `.xsd`: validated against both; an error in each is listed once.
- An `.rnc` with an `include` of a file that is not there: one problem, naming the file.
  `externalRef` to `https://…`: a problem that says how to map it; nothing goes over the
  network.
- A schema with `datatypeLibrary="http://example.com/types"`: a problem names it.
- `xml-atlas-cli validate orders.xml --schema orders.rng` exits with 1 on the example, 0 on
  the fixed file, 2 when the schema is not valid RELAX NG.
- The RELAX NG test suite (James Clark's and Jing's `spectest.xml`, a few hundred cases):
  every case with a valid or invalid instance gives that answer. Reported with the number
  that run and any that do not, as XSD does with the W3C suite.

### Seen in the reference programs

Not looked at yet: whether XML Marker or the Qt XML Atlas validates against RELAX NG.

### Decided

- Nothing yet. Owner's request, 2026-12-06: *XML validation with RELAX NG*.

### Questions

- **The validator.** Three ways, none chosen:
  1. The `relax-ng` crate (MIT, 0.2.6, pure Rust, parser and validator, four dependencies:
     `regex`, `roxmltree`, `unicode-ident`). It reads a tree, so RNG-6's size limit would
     apply. Young, one author; its conformance has to be measured against the test suite
     before the owner decides, as `xsd-schema` was (D51).
  2. Our own validator on the index, as XPath was (D35): derivatives over the index with no
     tree, so the 100 MiB fixture needs no more memory than the window already uses. RELAX NG
     is a small language (about 30 patterns, the datatype library from `xsd-schema` for the
     types); the compact syntax is a second parser. Most work, best fit with *Speed is the
     product*.
  3. libxml2 through a crate: a C library to ship (D51 refused it for XSD).
  Recommendation: measure option 1 first, on the test suite and on the 100 MiB fixture,
  before choosing; take 2 only if it does not stream.
- **Compact syntax now or later?** `.rnc` is what people write by hand; `.rng` is what tools
  produce. The spec asks for both. Shipping `.rng` first and `.rnc` next is cheaper if the
  validator reads only one of them.
- **Schematron?** `xml-model` also names Schematron rules, often next to a RELAX NG schema
  (DITA, TEI). Out of scope here: RNG-1 ignores it. Say if it should be a feature of its own.
- **One list or two?** Settings > Schemas holds both kinds (RNG-7), because *Use for* works
  the same. Say if RELAX NG should have a list of its own.
