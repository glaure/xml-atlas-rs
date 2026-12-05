# Testing

## Where tests go

| What is tested                         | Where                                                        |
|----------------------------------------|--------------------------------------------------------------|
| The index                              | `#[cfg(test)] mod tests` in `crates/xml/src/*.rs`            |
| An engine command or module            | `mod tests` in its module in `crates/engine/src/`            |
| Real-world files                       | `crates/engine/tests/corpus.rs` over `crates/engine/tests/corpus/` |
| The MCP tools                          | `crates/mcp/tests/tools.rs`; the bridge in `tests/bridge.rs` |
| A CLI command end to end               | `apps/xml-atlas-cli/tests/<command>.rs`, which run the built binary |
| The MCP protocol                       | `apps/xml-atlas-cli/tests/mcp.rs`, which starts `xml-atlas-cli mcp` |
| Window state and views                 | `mod tests` in the module in `apps/xml-atlas/src/`           |
| Packaging                              | `packaging/linux/install-test.sh` (Docker), the release workflow |
| The manual's links                     | `xtask/tests/manual_links.rs`                                |

Since every command lives in the engine (`AGENTS.md` rule 4), most tests belong there. Test
the window only for what the window adds: that the selection follows an edit, that a view
asks only for what is on screen.

### Testing the window without a window

A tab is a plain struct. Build one from bytes and drive it:

```rust
let mut open = Open::new(
    Document::from_bytes("\u{feff}<r>\r\n<a/>\r\n</r>\r\n".into()),
    egui::Id::unique("test"),
);
open.edit(|doc| doc.apply(edit).map(|()| true)).unwrap();
```

To run drawing code, make an `egui::Context::default()` and call
`ctx.run_ui(egui::RawInput::default(), |ui| …)`, as the tests in `app.rs` do.

## Real-world input

A bug fix comes with a test that fails without the fix (`AGENTS.md` rule 6). Tests use real
input, not only ASCII: non-ASCII names and text (`Grüße`, `Länge`, Japanese), a byte order
mark, CRLF line endings. The synthetic benchmark fixture hid three bugs that the corpus
found (`docs/decisions.md`, "Review, 2026-11-14").

For anything that rewrites a document, test the saved bytes: they differ from the input
only where the change asked (`AGENTS.md` rule 7). Compare whole byte strings, not decoded
text.

## The corpus

`crates/engine/tests/corpus/` holds small files that each stand for a kind of real input:

| File                         | Stands for                                    |
|------------------------------|-----------------------------------------------|
| `utf8_bom_crlf.xml`          | Windows-written UTF-8                         |
| `utf8_no_declaration.xml`    | No XML declaration                            |
| `utf16le_bom.xml`, `utf16be_bom.xml` | UTF-16                                |
| `latin1.xml`, `windows1252.xml` | Single-byte encodings (D23)                |
| `namespaces.xml`             | Prefixes and default namespaces               |
| `doctype.xml`                | A DOCTYPE                                     |
| `tabs_and_mixed_content.xml` | Tabs, mixed content                           |
| `one_line.xml`               | A minified file                               |
| `malformed_unclosed.xml`     | A broken file (D3)                            |

`corpus.rs` runs the checks every well-formed file must pass (opens without error, Format
changes only whitespace, Compact round-trips) and adds its own per file; encoded files must
save as they were. To add a file, see the
[recipe](recipes.md#a-new-corpus-file). `.gitattributes` marks the folder `-text`, so git
never changes the files' line endings.

## Damaged input

A damaged file is a problem to report, never a crash or a hang: XML Atlas opens files from
anywhere, and typing passes through broken states. `crates/engine/tests/hostile.rs` damages
every corpus file in every way it knows: cut short at every byte, each byte replaced by
bytes the scanner treats specially, each bit flipped, and characters typed or deleted at
every place, so the incremental index sees them too. It also damages XPath expressions the
same way. Each damaged input goes through what the views and commands do with a document:
every node, the tree, the grid of every element, the lines, problems, Format, Compact, XPath
and the commands. A case that panics is listed by file, damage and panic message; a sweep
that runs past its deadline fails, naming the cases that were running.

The damage is systematic, so a failure repeats on every run. A normal run takes every fourth
of its 70 000 cases, still every kind of damage at every place; after a change to the parser,
the index or the edit path, run them all:

```sh
XML_ATLAS_HOSTILE=full cargo test -p xml-atlas-engine --test hostile
```

A panic the sweep finds is fixed with a named test of its own next to the code, as for
any bug. A new corpus file is swept without further work.

## Tests that check against a full rebuild

Incremental code is checked against the slow, obvious way. `Index::update` is checked
against `index()` of the new source over thousands of random edits of the corpus
(`crates/xml/src/lib.rs`); `tree::follow` and `Grid::follow` against building the tree and
grid again. A new shortcut in the edit path gets the same kind of test.

## Ignored tests

`#[ignore]` marks a test that cannot run in CI: today these are measurements that need a
generated fixture (`#[ignore = "measures; needs fixtures/orders.xml"]`). A test for a rule
that is not built yet may also be ignored, with the rule's id as the reason. Run them with:

```sh
cargo xtask gen-fixture --mib 100
cargo test --release -- --ignored --nocapture
```

## CI

`.github/workflows/ci.yml` runs on every pull request and every push to `main`, with
`RUSTFLAGS=-D warnings`:

| Job          | Runs on                          | Does                                               |
|--------------|----------------------------------|----------------------------------------------------|
| `lint`       | Ubuntu                           | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets` |
| `lint-macos` | macOS                            | `cargo clippy -p xml-atlas --all-targets`, for the macOS-only code |
| `test`       | Ubuntu, Windows, macOS           | `cargo test --workspace --all-targets`             |
| `msrv`       | Ubuntu, Rust 1.95                | `cargo check --workspace --all-targets`            |

Every cargo command runs with `--locked`, so a pull request that needs a change to
`Cargo.lock` must commit it. Each job has a time limit (`timeout-minutes`), so a test that
hangs fails the run instead of holding a runner for six hours. A newer push to a pull request
cancels its running check; a run on `main` always finishes. The cache is saved from `main`
only, and pull requests start from it.

Actions are pinned to a commit, with the version in a comment, so a moved tag cannot change
what runs. Dependabot (`.github/dependabot.yml`) opens one pull request a week when there are
new versions.

The release workflow also builds every package on a pull request that touches
`xtask/`, `packaging/` or the workflow itself ([Packaging](packaging.md)).
