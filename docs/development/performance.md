# Performance

Speed is the product (`AGENTS.md` rule 1). A change to the open path, the index or a view
must not make the benchmark slower, and its pull request reports the numbers before and
after.

## The budgets

- **Opening** costs about one pass over the bytes. No allocation per node, no decoded
  strings: names, attributes and text stay byte ranges until a view shows them (D2).
- **The index** stays at 32 bytes a node; a compile-time assertion in `crates/xml/src/lib.rs`
  holds it there (D11). The index, not the source, is the memory limit.
- **A frame** costs what is on screen, never what is in the file (`AGENTS.md` rule 2, D5).
  A view never walks the document, all children of an element, or all lines, while drawing.
  Work that depends on the size of the file happens once, when what the view shows changes
  (a new selection, an expansion), and is cached; the caches (`tree_rows`, `grid_cells`)
  keep only the rows on screen.
- **A key** while typing costs a local re-index, not a full one (D9, D19): about 0.7 ms on
  10 MiB and 15 ms on 100 MiB.
- **Long work** runs off the UI thread ([Architecture](architecture.md#threads)).

Signs that a change breaks a budget: a loop over `index.nodes`, `children()` or
`line_starts` inside a function called every frame; a `String` per row of a large list;
something that gets slower when you scroll to the end of a 300 MiB file.

## The benchmark

```sh
cargo xtask gen-fixture --mib 100          # fixtures/orders.xml, about 2.3 M elements
cargo build --release -p xml-atlas-cli
target/release/xml-atlas-cli stats fixtures/orders.xml --repeat 5
```

`stats` opens the file `--repeat` times through `Document::open`, the window's own path,
and prints the size, lines, nodes, index memory, the best open time split into read,
decode, index and line starts, the median, and the index speed in MiB/s.

For more sizes: `--mib 10 --out fixtures/orders-10.xml` and
`--mib 300 --out fixtures/orders-300.xml`. The owner's typical files are about 10 MiB;
300 MiB is the stress case.

## Comparing two builds

Open time moves by 20 to 60 ms with code layout alone, even when the open path did not
change (D18). So:

1. Build `main` and your branch in release into two folders (for example with
   `git worktree` and `--target-dir`).
2. Run `stats --repeat 5` on the same fixture, alternating: `main`, branch, `main`,
   branch, `main`, branch.
3. Report the range of each, not one number. A difference inside the spread is noise; a
   difference without a change to the open path is layout until shown otherwise.

Measure on a quiet machine with the file in the page cache (run once before measuring).

## Measuring the window

Times inside the window (a key, a frame, opening a tab) are measured with
`std::time::Instant` around the code in question and logged with `log::debug!`, or with an
`#[ignore]`d test that loads `fixtures/orders.xml` ([Testing](testing.md#ignored-tests)).
Launch-until-loaded times against XML Marker come from `tools/bench_open.py` (Linux) and
`tools/bench_windows.py` (Windows); [`docs/benchmarks.md`](../benchmarks.md) gives the
method and the results.

## Where the numbers go

- In the pull request: before and after, with the spread.
- In `docs/decisions.md`, when they decide something: under the decision, with the date
  and the machine.
- In `docs/benchmarks.md`, for a release: the comparison with XML Marker.
