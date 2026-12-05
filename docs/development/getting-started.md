# Getting started

From a fresh clone to a running window, passing tests and one benchmark run.

## Tools

- **Rust 1.95 or later** (`rust-version` in the workspace `Cargo.toml`; CI builds with
  exactly 1.95 as well as stable). Install it with [rustup](https://rustup.rs), with the
  `rustfmt` and `clippy` components.
- **git**, which the compare and merge features run (`crates/engine/src/git.rs`) and some
  of their tests need.
- Nothing else to build and test. CI builds on stock `ubuntu-latest`, `windows-latest` and
  `macos-latest` runners without installing extra packages. Packaging needs more; see
  [Packaging and releases](packaging.md).

## Build and run

```sh
cargo build                                       # the crates and both programs
cargo run -p xml-atlas -- path/to/file.xml        # the window
cargo run -p xml-atlas-cli -- --help              # the command line
```

`cargo build` and `cargo test` without `-p` cover `crates/*` and `apps/*`, the workspace's
`default-members`. `xtask` is left out; run it as `cargo xtask …` (an alias in
`.cargo/config.toml` that builds it in release).

Debug builds are usable: every dependency is built with `opt-level = 2` and the parser
crate with `opt-level = 3` (`[profile.dev.package…]` in `Cargo.toml`). Measure only with
`--release`, which also uses thin LTO and one codegen unit.

## Test

```sh
cargo test --workspace --all-targets
cargo fmt --all --check
cargo clippy --workspace --all-targets
```

These are what CI runs, with `RUSTFLAGS=-D warnings`: a warning fails the build. Clippy's
`print_stdout` and `print_stderr` lints are on: use `log` outside the CLI, xtask and tests.
See [Testing](testing.md) for where tests go.

## A big file

```sh
cargo xtask gen-fixture --mib 100                 # writes fixtures/orders.xml
cargo run --release -p xml-atlas-cli -- stats fixtures/orders.xml --repeat 5
cargo run --release -p xml-atlas -- fixtures/orders.xml
```

`gen-fixture` writes a synthetic order file of about the given size (`--out` for another
path). The `stats` line is the benchmark every change to the open path is measured with
([Performance](performance.md)). Generated fixtures are not committed;
`fixtures/orders.xsd` is, for trying validation.

## This manual as a Word document

```sh
cargo xtask manual-docx            # target/dist/xml-atlas-developer-manual.docx
cargo xtask manual-docx --split    # one document per chapter
```

It needs nothing but Rust and git (for the commit on the title page). The converter in
`xtask/src/manual.rs` reads only the Markdown this manual uses; anything else stops it with
the file and line. The contents list every chapter and section as links; Word, LibreOffice
and Wordcraft can update the table to add page numbers.

## API documentation

```sh
cargo doc --no-deps --open
```

builds the documentation of the crates from their `///` and `//!` comments and opens it.
It is not published: the crates are not libraries for others, and this manual with the
modules' `//!` comments is the overview.

## Logs

Both programs use `env_logger`. Nothing is logged unless you ask:

```sh
RUST_LOG=debug cargo run -p xml-atlas -- file.xml          # bash
$env:RUST_LOG="debug"; cargo run -p xml-atlas -- file.xml  # PowerShell
```

`RUST_LOG=xml_atlas_engine=debug` narrows it to one crate. On Windows the window is a GUI
program (`windows_subsystem = "windows"` in `apps/xml-atlas/src/main.rs`): log output
reaches you only when stderr is redirected, for example `… 2> log.txt`.

## Settings while developing

The window keeps its settings in `xml-atlas/settings.toml` in the system's configuration
folder: `%APPDATA%` on Windows, `~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME`
or `~/.config` on Linux (`crates/mcp/src/bridge.rs`, `settings_file`). Set
`XML_ATLAS_SETTINGS` to another file to keep a development build from changing your own
settings, or to start from the defaults:

```sh
XML_ATLAS_SETTINGS=/tmp/atlas-dev.toml cargo run -p xml-atlas
```

The rules files of References (`references/`) and the agents' `agent.json` live in the
same folder as the settings file.

## Your first change

1. Read [`AGENTS.md`](../../AGENTS.md): nine rules, short.
2. Skim [Architecture](architecture.md) up to "The edit path".
3. Pick something small: a `[gap]` rule in `docs/spec/`, or a `[built]` rule to confirm on
   screen and turn into `[done]` or `[gap]`.
4. Find the code from the rule's id: `git grep TEXT-26` finds both the spec and the modules
   that implement it.
5. Branch, write the failing test, fix it, run the three commands above, open a pull request
   ([Workflow](workflow.md)).
