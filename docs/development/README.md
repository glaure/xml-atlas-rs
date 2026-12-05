# Developer manual

How XML Atlas is built, and how to work on it. For people and coding agents who change the
code. It assumes you know Rust; it does not assume you know this codebase, egui or XML
Marker.

What the program does is in [`docs/spec/`](../spec/README.md). Why it is built as it is,
with the measurements, is in [`docs/decisions.md`](../decisions.md) (cited here as `D9`,
`D25` and so on). The rules every contributor follows are in
[`AGENTS.md`](../../AGENTS.md). This manual ties them together; where they say something,
it links to them rather than repeating it. What this manual must hold is itself a spec:
[`docs/spec/developer_manual.md`](../spec/developer_manual.md).

## Chapters

Read them in this order the first time.

| Chapter                                    | What it covers                                                  |
|--------------------------------------------|-----------------------------------------------------------------|
| [Getting started](getting-started.md)      | Tools, build, run, test, fixtures, logs, your first change      |
| [Architecture](architecture.md)            | Layers, the index, the document, the edit path, views, threads  |
| [Codebase map](codebase.md)                | Every crate and module, and where each feature lives            |
| [Workflow](workflow.md)                    | Spec, decisions, branches, pull requests, the clean room        |
| [Testing](testing.md)                      | Where tests go, the corpus, real-world input, CI                |
| [Performance](performance.md)              | The benchmark, comparing builds, the budgets views keep         |
| [Recipes](recipes.md)                      | A new command, CLI subcommand, MCP tool, text, setting          |
| [Packaging and releases](packaging.md)     | Linux, Windows and macOS packages; making a release             |

## Where to start

- **Build and run it:** [Getting started](getting-started.md).
- **Fix a bug:** find the code in the [codebase map](codebase.md), write a test that fails
  ([Testing](testing.md)), then fix it. If the bug is in a rule, the rule's id is in the
  module's `//!` comment.
- **Add a feature:** [Workflow](workflow.md) first: the rules come before the code. Then
  the matching [recipe](recipes.md).
- **Touch the open path, the index or a view:** [Performance](performance.md) before you
  open the pull request.
- **Make a release:** [Packaging and releases](packaging.md).

## Keeping this manual true

Every path, type and command named here exists in the code. A pull request that moves,
renames or removes one of them, or changes a workflow described here, changes the manual
in the same pull request (DEV-18, DEV-19).
