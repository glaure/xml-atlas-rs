# Workflow

How a change gets from an idea to `main`.

## Rules before code

What XML Atlas does is written down before it is built, in [`docs/spec/`](../spec/README.md):
one file per area, one rule per behaviour, each with an id (`TEXT-26`) and a status:

| Status      | Means                                                                    |
|-------------|--------------------------------------------------------------------------|
| `[done]`    | Built, and confirmed by an automated test or a measurement               |
| `[built]`   | Built, known only from reading the code; check it on screen              |
| `[gap]`     | The code does something else or something poorer; the rule says what is right |
| `[planned]` | Decided, not built                                                       |

A rule describes what the user sees and does, not how the code works. Each area file ends
with what the reference programs do, what the owner decided, and open questions.

When building a feature means choosing between ways to do it, the choice goes into
[`docs/decisions.md`](../decisions.md) as a new entry `D<n>` at the end: what, why, what
was measured, what was not chosen, when to revisit. Old entries are never deleted; a
replaced one is marked superseded. The [recipes](recipes.md#a-new-decision-entry) show the
form.

Open choices wait under **Decisions needed** in the area file until the owner answers.

## Two pull requests per feature

A feature usually comes in two pull requests, as the history shows:

1. **The rules:** the spec file and, if needed, the decision. Titled after the feature with
   `: rules`, for example `Formatted view: rules (TEXT-24, TEXT-37 to TEXT-44, D52)`. The
   owner reviews and answers the questions here.
2. **The code:** the implementation and its tests, and the same rules' status changed from
   `[planned]` to `[built]` or `[done]`. Titled `Formatted view (TEXT-24, TEXT-37 to
   TEXT-44, D52)`.

A bug fix or a small change can be one pull request. If it changes behaviour, it changes
the rule too.

## Branches and pull requests

- `main` changes only through pull requests (`AGENTS.md` rule 9). Branch from `main` with a
  short name for the feature (`formatted-view`, `xsd-validation`).
- Commit and pull request titles name the feature and, in parentheses, the rule and
  decision ids it touches.
- CI must pass: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets` with
  warnings as errors, `cargo test --workspace --all-targets` on Linux, Windows and macOS,
  and a build with Rust 1.95 ([Testing](testing.md#ci)).

### What a pull request says

Only what ran (`AGENTS.md` rule 8):

- What was built, and which rules it covers.
- What was tested, and how: the tests added, and anything checked by hand on screen, on
  which system.
- **Before and after numbers** when the change touches the open path, the index or a view
  (`AGENTS.md` rule 1): `xml-atlas-cli stats fixtures/orders.xml --repeat 5`, in
  alternating rounds against `main` ([Performance](performance.md)).
- What could not be checked: a platform you did not have, an input method you could not
  install.

## The clean room

XML Atlas behaves like XML Marker in many ways, and is built without any of its code
(D7, `AGENTS.md` rule 3):

- **Allowed:** running XML Marker to see what it does and to time it, and writing down what
  you saw, in your own words, in `docs/spec/reference.md` with an `XM-` id.
- **Never:** copying, disassembling or decompiling it; using its code, icons, screenshots,
  help text or other assets.

A rule about XML Marker's behaviour goes in only after someone has seen it. Where XML Atlas
differs on purpose, the rule says so.

## Code style

From [`AGENTS.md`](../../AGENTS.md), in short:

- Rust 2024, `cargo fmt`, clippy clean.
- `log`, not `println!`, outside the CLI, xtask and tests.
- `thiserror` in the crates, `anyhow` in the programs.
- No `unsafe` except `apps/xml-atlas/src/macos_open.rs` (D26). A new `unsafe` needs a
  decision first.
- A file reads top to bottom: constants, types, public functions, private helpers.
- A module's `//!` comment says what it is for and names its rules and decisions.
- Check an API in the source of the pinned version before using it (`AGENTS.md` rule 5);
  the registry sources are under `~/.cargo/registry/src/`.

## Working with coding agents

`AGENTS.md` is also the agents' guide (`CLAUDE.md` includes it). Two habits it asks for:
take few screenshots, and only when a test, a log line or the saved bytes cannot show the
result; and hand searching and mechanical edits to a smaller model, keeping design and
changes to the index, the edit path and the views on the main one.
