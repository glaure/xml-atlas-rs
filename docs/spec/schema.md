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

- **XSD-1** `[planned]` Which schema a document is validated against:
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
- **XSD-2** `[planned]` Settings > Schemas lists schema files, each where it is on disk (not
  copied, so that its includes still find their files), with:
  - a checkbox: off, the schema is not used. A schema added with *Add…* is on;
  - *Use for*: patterns separated by `;`, as for rules files (REF-13). Empty names no
    document;
  - *Remove*, which takes it off the list and leaves the file.

  Under the list, *Web addresses*: each line maps the start of an address to a local folder
  or file, so `https://example.com/schemas/` read from `C:\schemas\example\` loads
  `https://example.com/schemas/order.xsd` from `C:\schemas\example\order.xsd` (XSD-8). And
  a switch *Validate against schemas*, on by default: off, nothing is validated and the
  status bar says nothing of schemas. The list, the addresses and the switch are kept in the
  settings file (WIN-3).
- **XSD-3** `[planned]` Validation runs by itself, on a thread of its own: after a document
  opens, after Settings > Schemas changes, and after each edit, once typing pauses as for
  the reference check (TEXT-22). It checks the text as it is in the window, saved or not. A
  new edit stops a run under way; the results of an older text are never shown. The window
  does not wait for it: scrolling, selecting and typing go on while it runs. The schemas
  are read once and kept until one of their files changes on disk or Settings > Schemas
  changes.
- **XSD-4** `[planned]` Each validation error is a problem in the problems list (OPEN-13),
  marked in the text as the others are: `Line N, column C: Schema: message`, at the start
  tag of the element it is about, or at its attribute. *Schema:* and the messages of
  XSD-5 are translated (LANG-2); what the validator says of the document stays in English.
  At most 1,000 schema errors are listed; the last line says how many more there are. A
  document that is not well-formed is not validated: its parse errors are listed as now,
  and the status bar says it was not validated.
- **XSD-5** `[planned]` A schema that cannot be used is a problem at the attribute that names
  it, or at the root element's start tag for a schema from Settings, naming the file or
  address and why: not found, not readable, not a valid schema (with its line), on the web
  and not mapped (XSD-8). The document is then validated against the rest, or not at all if
  nothing is left.
- **XSD-6** `[planned]` The status bar says what happened, after the parse errors (OPEN-13):
  *Validating…* while it runs, *Valid (orders.xsd)*, *12 schema errors*, *Not validated:
  not well-formed*, or *No schema*. A click on it opens Settings > Schemas when there is no
  schema, otherwise selects the first schema error. Nothing is shown while *Validate
  against schemas* is off.
- **XSD-7** `[planned]` Validation only reads. It does not add the default values a schema
  gives to attributes, does not change whitespace, and does not touch the document's bytes
  (`AGENTS.md` rule 7).
- **XSD-8** `[planned]` Nothing is fetched from the network, whatever the scheme (`http`,
  `https`, `ftp`). An address is loaded only through a mapping of Settings > Schemas
  (XSD-2); one that no mapping covers is a problem (XSD-5): "`https://…/order.xsd` was not
  loaded: XML Atlas does not fetch schemas. Map the address to a local copy in Settings >
  Schemas."
- **XSD-9** `[planned]` XSD 1.0, and XSD 1.1 where the schema asks for it with
  `vc:minVersion="1.1"`, assertions (`xs:assert`) included. Both as the W3C defines them.
- **XSD-10** `[planned]` `xml-atlas-cli validate FILE [--schema XSD]...` prints each error as
  `FILE:LINE:COLUMN: message`, then how many there are and the time. Without `--schema` the
  schemas come as in XSD-1, from the same settings file. Its exit status is 0 when the
  document is valid, 1 when it is not, and 2 when it could not be validated (not
  well-formed, no schema, a schema that cannot be used).
- **XSD-11** `[planned]` Agents (MCP) get the schema errors with the other problems in the
  `problems` tool, on files and on the open tabs (D28), each with its kind `schema`. On an
  open tab they are the window's own, with a note while a run is under way.
- **XSD-12** `[planned]` Cost. Opening a file does no more than before: validation starts
  after it opens, off the window's thread, and not at all for a document without a schema.
  The validator streams the text, so its memory does not grow with the file. Measured in the
  build's pull request on the 100 MiB fixture with a schema for it: the time to validate,
  the memory, the time to start the program and the size of the program before and after.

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
