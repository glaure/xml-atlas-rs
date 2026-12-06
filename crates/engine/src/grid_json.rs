//! The grid for JSON (`docs/spec/data.md`, DATA-9): the items of an array, or the members of
//! an object, as table rows.
//!
//! [`JsonGrid::start`] finds the rows and the columns of the first [`COLUMN_SAMPLE`] of them;
//! [`JsonGrid::scan`] finds the columns of the rest a step at a time, so a long array shows
//! at once. Cells are read on demand for the rows on screen ([`JsonGrid::cells`]); sorting
//! reads one column of every row, once, on request.

use std::cmp::Ordering;
use std::collections::HashMap;

use xml_atlas_xml::{NodeId, NodeKind, ROOT};

use crate::Document;
use crate::tree::{child_count, item_index, json_unescape, scalar_text};

/// Rows [`JsonGrid::start`] looks at for columns before it returns.
pub const COLUMN_SAMPLE: usize = 1000;

/// A cell's text is cut at this many characters.
pub const CELL_CHARS: usize = 200;

/// What the rows are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// The items of an array: a column for each key of its objects.
    Items,
    /// The members of an object: the columns `key` and `value`.
    Members,
    /// A scalar: one row.
    Single,
}

/// One column of the grid, in the order it was first met.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JsonColumn {
    /// The key of a member, when the rows are members.
    Key,
    /// The value of an item or member that is not looked into by key.
    Value,
    /// A key of the objects that are the items.
    Member(String),
}

/// What a cell shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonCell {
    /// The row has no such key. Not the same as `null`.
    Absent,
    /// A member's key, with its escapes read.
    Text(String),
    /// A scalar as written (a string with its quotes), cut at [`CELL_CHARS`].
    Scalar { text: String, kind: NodeKind },
    /// An object, by its number of members.
    Members(usize),
    /// An array, by its number of items.
    Items(usize),
}

/// A cell and the value it stands for, which a click selects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub cell: JsonCell,
    pub node: Option<NodeId>,
}

/// A sort order. Rows with equal values stay in document order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonSort {
    pub column: JsonColumn,
    pub descending: bool,
}

/// How the grid is shown, kept by column so that it applies again after an edit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JsonView {
    pub sort: Option<JsonSort>,
    pub hidden: Vec<JsonColumn>,
}

/// Rows and columns for the items or members of one value.
#[derive(Clone, Debug)]
pub struct JsonGrid {
    /// The value whose items or members are the rows.
    pub parent: NodeId,
    /// Where `parent` is, as `$.orders[3]`.
    pub path: String,
    pub shape: Shape,
    /// The rows, in the order shown: document order unless sorted.
    pub rows: Vec<NodeId>,
    pub columns: Vec<JsonColumn>,
    view: JsonView,
    /// When sorted, the position of each row in document order; empty otherwise.
    positions: Vec<u32>,
    /// Column of each key met, by the key's text.
    by_key: HashMap<String, usize>,
    /// Rows looked at for columns, in document order of `rows` before sorting.
    scanned: usize,
}

impl JsonGrid {
    /// The grid of the items or members of `parent`, with the columns of the first
    /// [`COLUMN_SAMPLE`] rows.
    pub fn start(doc: &Document, parent: NodeId) -> Self {
        let idx = &doc.index;
        let kind = idx.node(parent).kind;
        let (shape, rows, columns) = match kind {
            NodeKind::Array => (Shape::Items, children(doc, parent), Vec::new()),
            NodeKind::Object => (
                Shape::Members,
                children(doc, parent),
                vec![JsonColumn::Key, JsonColumn::Value],
            ),
            _ => (Shape::Single, vec![parent], vec![JsonColumn::Value]),
        };
        let mut grid = Self {
            parent,
            path: path(doc, parent),
            shape,
            rows,
            columns,
            view: JsonView::default(),
            positions: Vec::new(),
            by_key: HashMap::new(),
            scanned: 0,
        };
        if shape != Shape::Items {
            grid.scanned = grid.rows.len();
        }
        grid.scan(doc, COLUMN_SAMPLE);
        grid
    }

    /// Looks at up to `rows` more rows for columns. Returns whether all have been looked at.
    pub fn scan(&mut self, doc: &Document, rows: usize) -> bool {
        if self.scanned >= self.rows.len() {
            return true;
        }
        let end = self.scanned.saturating_add(rows).min(self.rows.len());
        let idx = &doc.index;
        for at in self.scanned..end {
            let row = self.rows[at];
            if idx.node(row).kind != NodeKind::Object {
                if !self.columns.contains(&JsonColumn::Value) {
                    self.columns.push(JsonColumn::Value);
                }
                continue;
            }
            for member in idx.children(row) {
                let raw = &doc.src[idx.node(member).name_span()];
                let key = key_text(raw);
                if !self.by_key.contains_key(key.as_ref()) {
                    let column = self.columns.len();
                    self.by_key.insert(key.clone().into_owned(), column);
                    self.columns.push(JsonColumn::Member(key.into_owned()));
                }
            }
        }
        self.scanned = end;
        end >= self.rows.len()
    }

    /// Whether every row has been looked at for columns.
    pub fn scanned(&self) -> bool {
        self.scanned >= self.rows.len()
    }

    /// The number shown for row `i`: its place in the document, also when sorted.
    pub fn number(&self, i: usize) -> usize {
        self.positions.get(i).map_or(i, |&p| p as usize)
    }

    pub fn view(&self) -> &JsonView {
        &self.view
    }

    /// Sets the sort and the hidden columns, keeping those that still exist.
    pub fn set_view(&mut self, doc: &Document, view: JsonView) {
        self.view.hidden = view
            .hidden
            .into_iter()
            .filter(|c| self.columns.contains(c))
            .collect();
        self.sort(doc, view.sort.filter(|s| self.columns.contains(&s.column)));
    }

    pub fn is_hidden(&self, column: &JsonColumn) -> bool {
        self.view.hidden.contains(column)
    }

    pub fn hide(&mut self, column: &JsonColumn) {
        if !self.is_hidden(column) {
            self.view.hidden.push(column.clone());
        }
    }

    pub fn show(&mut self, column: &JsonColumn) {
        self.view.hidden.retain(|c| c != column);
    }

    pub fn show_all(&mut self) {
        self.view.hidden.clear();
    }

    /// Puts the rows in the order of a column, or back in document order. Reads that column
    /// of every row once.
    pub fn sort(&mut self, doc: &Document, sort: Option<JsonSort>) {
        // Back to document order first, so equal rows stay in it.
        if !self.positions.is_empty() {
            let mut back = vec![0; self.rows.len()];
            for (i, &p) in self.positions.iter().enumerate() {
                back[p as usize] = self.rows[i];
            }
            self.rows = back;
            self.positions.clear();
        }
        self.view.sort = sort.clone();
        let Some(sort) = sort else { return };
        let keys: Vec<SortKey> = self
            .rows
            .iter()
            .map(|&row| sort_key(doc, self.shape, row, &sort.column))
            .collect();
        let mut order: Vec<u32> = (0..self.rows.len() as u32).collect();
        order.sort_by(|&a, &b| {
            let o = keys[a as usize].cmp(&keys[b as usize]);
            if sort.descending { o.reverse() } else { o }
        });
        self.rows = order.iter().map(|&i| self.rows[i as usize]).collect();
        self.positions = order;
    }

    /// The cells of one row, a cell for each column and the value it stands for.
    pub fn cells(&self, doc: &Document, row: NodeId) -> Vec<Shown> {
        let idx = &doc.index;
        let mut cells = vec![
            Shown {
                cell: JsonCell::Absent,
                node: None,
            };
            self.columns.len()
        ];
        let is_object = idx.node(row).kind == NodeKind::Object;
        for (i, column) in self.columns.iter().enumerate() {
            match column {
                JsonColumn::Key => {
                    let raw = &doc.src[idx.node(row).name_span()];
                    cells[i].cell = JsonCell::Text(json_unescape(raw));
                    cells[i].node = Some(row);
                }
                JsonColumn::Value if self.shape != Shape::Items || !is_object => {
                    cells[i] = shown(doc, row);
                }
                _ => {}
            }
        }
        if is_object && self.shape == Shape::Items {
            for member in idx.children(row) {
                let raw = &doc.src[idx.node(member).name_span()];
                let Some(&at) = self.by_key.get(key_text(raw).as_ref()) else {
                    continue;
                };
                // A key used twice shows the first (DATA-9).
                if cells[at].node.is_none() {
                    cells[at] = shown(doc, member);
                }
            }
        }
        cells
    }
}

/// The rows of an array or an object: its items or members.
fn children(doc: &Document, parent: NodeId) -> Vec<NodeId> {
    match doc.index.child_elements(&doc.src, parent) {
        Some(list) => list.ids.clone(),
        None => doc.index.children(parent).collect(),
    }
}

/// The text of a key, with its escapes read when it has any.
pub(crate) fn key_text(raw: &[u8]) -> std::borrow::Cow<'_, str> {
    if raw.contains(&b'\\') {
        json_unescape(raw).into()
    } else {
        String::from_utf8_lossy(raw)
    }
}

/// The cell for a value.
fn shown(doc: &Document, id: NodeId) -> Shown {
    let kind = doc.index.node(id).kind;
    let cell = match kind {
        NodeKind::Object => JsonCell::Members(child_count(doc, id)),
        NodeKind::Array => JsonCell::Items(child_count(doc, id)),
        _ => JsonCell::Scalar {
            text: scalar_text(doc, id, CELL_CHARS),
            kind,
        },
    };
    Shown {
        cell,
        node: Some(id),
    }
}

/// Where a value is, as `$.orders[3].price`. A key that is not a plain name is written
/// `["a b"]`.
pub fn path(doc: &Document, id: NodeId) -> String {
    let idx = &doc.index;
    let mut parts = Vec::new();
    let mut at = id;
    while idx.node(at).parent != ROOT && at != ROOT {
        let n = idx.node(at);
        if n.head_len > 0 {
            parts.push(segment(&json_unescape(&doc.src[n.name_span()])));
        } else {
            parts.push(format!("[{}]", item_index(doc, at)));
        }
        at = n.parent;
    }
    parts.push("$".into());
    parts.reverse();
    parts.concat()
}

/// The step of a path to a member: `.key`, or `["a b"]` when the key is not a plain name.
pub(crate) fn segment(key: &str) -> String {
    let plain = !key.is_empty()
        && key.chars().all(|c| c.is_alphanumeric() || c == '_')
        && !key.starts_with(|c: char| c.is_ascii_digit());
    if plain {
        format!(".{key}")
    } else {
        format!("[{key:?}]")
    }
}

/// What a column of a row sorts by: `null`, `false`, `true`, numbers, strings, then
/// containers by size. A row without the key comes before all.
#[derive(Debug)]
enum SortKey {
    Absent,
    Null,
    False,
    True,
    Number(f64),
    Text(String),
    Size(usize),
}

impl SortKey {
    fn rank(&self) -> u8 {
        match self {
            Self::Absent => 0,
            Self::Null => 1,
            Self::False => 2,
            Self::True => 3,
            Self::Number(_) => 4,
            Self::Text(_) => 5,
            Self::Size(_) => 6,
        }
    }

    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            (Self::Size(a), Self::Size(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

fn sort_key(doc: &Document, shape: Shape, row: NodeId, column: &JsonColumn) -> SortKey {
    let idx = &doc.index;
    let value = match column {
        JsonColumn::Key => {
            let raw = &doc.src[idx.node(row).name_span()];
            return SortKey::Text(json_unescape(raw));
        }
        JsonColumn::Value => {
            Some(row).filter(|&r| shape != Shape::Items || idx.node(r).kind != NodeKind::Object)
        }
        JsonColumn::Member(key) => idx.children(row).find(|&m| {
            idx.node(row).kind == NodeKind::Object
                && key_text(&doc.src[idx.node(m).name_span()]) == key.as_str()
        }),
    };
    let Some(id) = value else {
        return SortKey::Absent;
    };
    let n = idx.node(id);
    match n.kind {
        NodeKind::Object | NodeKind::Array => SortKey::Size(child_count(doc, id)),
        NodeKind::Null => SortKey::Null,
        NodeKind::False => SortKey::False,
        NodeKind::True => SortKey::True,
        NodeKind::Number => {
            let text = scalar_text(doc, id, 64);
            SortKey::Number(text.parse().unwrap_or(f64::NAN))
        }
        _ => {
            let from = n.start as usize + n.head_len as usize + 1;
            let to = (n.end as usize).saturating_sub(1).max(from);
            SortKey::Text(json_unescape(&doc.src[from..to.min(from + CELL_CHARS * 4)]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DocKind;
    use crate::tree::root;

    fn json(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Json, src.as_bytes().to_vec())
    }

    fn text(cell: &JsonCell) -> String {
        match cell {
            JsonCell::Absent => "-".into(),
            JsonCell::Text(t) => t.clone(),
            JsonCell::Scalar { text, .. } => text.clone(),
            JsonCell::Members(n) => format!("{{{n}}}"),
            JsonCell::Items(n) => format!("[{n}]"),
        }
    }

    fn table(doc: &Document, grid: &JsonGrid) -> Vec<Vec<String>> {
        grid.rows
            .iter()
            .map(|&r| grid.cells(doc, r).iter().map(|s| text(&s.cell)).collect())
            .collect()
    }

    /// DATA-9: an array of objects has a column for each key, in order of first use, and a
    /// key an item lacks is empty, not `null`.
    #[test]
    fn an_array_of_objects_has_a_column_for_each_key() {
        let d = json(r#"[{"id": 1, "tags": ["a"], "o": {}}, {"id": 2, "x": null}, {"y": "é"}]"#);
        let grid = JsonGrid::start(&d, root(&d).unwrap());
        assert_eq!(grid.shape, Shape::Items);
        let names: Vec<_> = grid.columns.iter().map(|c| format!("{c:?}")).collect();
        assert_eq!(
            names,
            [
                r#"Member("id")"#,
                r#"Member("tags")"#,
                r#"Member("o")"#,
                r#"Member("x")"#,
                r#"Member("y")"#
            ]
        );
        assert_eq!(
            table(&d, &grid),
            [
                ["1", "[1]", "{0}", "-", "-"],
                ["2", "-", "-", "null", "-"],
                ["-", "-", "-", "-", "\"é\""],
            ]
        );
        assert_eq!(grid.path, "$");
    }

    /// DATA-9: items that are not objects have their value in a `value` column.
    #[test]
    fn items_that_are_not_objects_have_a_value_column() {
        let d = json(r#"[1, "two", [3, 4], {"k": true}]"#);
        let grid = JsonGrid::start(&d, root(&d).unwrap());
        assert_eq!(
            grid.columns,
            [JsonColumn::Value, JsonColumn::Member("k".into())]
        );
        assert_eq!(
            table(&d, &grid),
            [["1", "-"], ["\"two\"", "-"], ["[2]", "-"], ["-", "true"]]
        );
        let d = json("[1, 2]");
        let grid = JsonGrid::start(&d, root(&d).unwrap());
        assert_eq!(grid.columns, [JsonColumn::Value]);
    }

    /// DATA-9: an object shows its members as `key` and `value`; a scalar is one row.
    #[test]
    fn an_object_shows_its_members_and_a_scalar_one_row() {
        let d = json(r#"{"a\tb": 1, "n": {"x": 1, "y": 2}, "s": "t"}"#);
        let grid = JsonGrid::start(&d, root(&d).unwrap());
        assert_eq!(grid.shape, Shape::Members);
        assert_eq!(
            table(&d, &grid),
            [["a\tb", "1"], ["n", "{2}"], ["s", "\"t\""]]
        );
        let n = grid.rows[1];
        let inner = JsonGrid::start(&d, n);
        assert_eq!(inner.path, "$.n");
        assert_eq!(table(&d, &inner), [["x", "1"], ["y", "2"]]);
        let one = JsonGrid::start(&d, grid.rows[2]);
        assert_eq!(one.shape, Shape::Single);
        assert_eq!(table(&d, &one), [["\"t\""]]);
    }

    /// DATA-9: an item that uses a key twice shows the first.
    #[test]
    fn a_repeated_key_shows_the_first() {
        let d = json(r#"[{"a": 1, "a": 2}]"#);
        let grid = JsonGrid::start(&d, root(&d).unwrap());
        assert_eq!(table(&d, &grid), [["1"]]);
    }

    /// DATA-9: the first rows give the columns at once, the rest over later steps.
    #[test]
    fn a_long_array_finds_its_columns_in_steps() {
        let items: Vec<String> = (0..2500)
            .map(|i| {
                if i == 2000 {
                    r#"{"late": 1}"#.into()
                } else {
                    format!(r#"{{"i": {i}}}"#)
                }
            })
            .collect();
        let d = json(&format!("[{}]", items.join(",")));
        let mut grid = JsonGrid::start(&d, root(&d).unwrap());
        assert_eq!(grid.columns.len(), 1);
        assert!(!grid.scanned());
        while !grid.scan(&d, 500) {}
        assert_eq!(grid.columns[1], JsonColumn::Member("late".into()));
        assert_eq!(grid.rows.len(), 2500);
    }

    /// DATA-9: sorting puts null, false, true, numbers by value, strings by text, then
    /// containers by size; equal rows keep their order, and the numbers stay the document's.
    #[test]
    fn sorting_orders_by_kind_then_value() {
        let d = json(
            r#"[{"v": "b"}, {"v": 10}, {"v": [1, 2]}, {"v": null}, {"v": 9}, {"v": true}, {"w": 1}, {"v": "a"}, {"v": false}]"#,
        );
        let mut grid = JsonGrid::start(&d, root(&d).unwrap());
        let v = JsonColumn::Member("v".into());
        grid.sort(
            &d,
            Some(JsonSort {
                column: v.clone(),
                descending: false,
            }),
        );
        let shown: Vec<_> = table(&d, &grid).iter().map(|r| r[0].clone()).collect();
        assert_eq!(
            shown,
            [
                "-", "null", "false", "true", "9", "10", "\"a\"", "\"b\"", "[2]"
            ]
        );
        let numbers: Vec<_> = (0..9).map(|i| grid.number(i)).collect();
        assert_eq!(numbers, [6, 3, 8, 5, 4, 1, 7, 0, 2]);
        grid.sort(
            &d,
            Some(JsonSort {
                column: v,
                descending: true,
            }),
        );
        assert_eq!(text(&grid.cells(&d, grid.rows[0])[0].cell), "[2]");
        grid.sort(&d, None);
        assert_eq!(grid.number(3), 3);
        assert_eq!(text(&grid.cells(&d, grid.rows[0])[0].cell), "\"b\"");
    }

    /// The view survives a rebuild by column, and drops columns that are gone.
    #[test]
    fn the_view_is_kept_by_column() {
        let d = json(r#"[{"a": 2, "b": 1}, {"a": 1, "b": 2}]"#);
        let mut grid = JsonGrid::start(&d, root(&d).unwrap());
        grid.sort(
            &d,
            Some(JsonSort {
                column: JsonColumn::Member("a".into()),
                descending: false,
            }),
        );
        grid.hide(&JsonColumn::Member("b".into()));
        let view = grid.view().clone();
        let d2 = json(r#"[{"a": 5}, {"a": 3}]"#);
        let mut again = JsonGrid::start(&d2, root(&d2).unwrap());
        again.set_view(&d2, view);
        assert!(again.view().hidden.is_empty());
        assert_eq!(text(&again.cells(&d2, again.rows[0])[0].cell), "3");
    }

    /// The path of a value, with keys that are not plain names in brackets.
    #[test]
    fn a_path_names_keys_and_items() {
        let d = json(r#"{"orders": [{"a b": [0, {"x": 1}]}]}"#);
        let top = root(&d).unwrap();
        let orders = d.index.children(top).next().unwrap();
        let order = d.index.children(orders).next().unwrap();
        let ab = d.index.children(order).next().unwrap();
        let x = d
            .index
            .children(d.index.children(ab).nth(1).unwrap())
            .next()
            .unwrap();
        assert_eq!(path(&d, x), r#"$.orders[0]["a b"][1].x"#);
    }

    /// Times the grid of a large file: `XML_ATLAS_BENCH=path cargo test -p xml-atlas-engine
    /// --release grid_json::tests::measure -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a large file"]
    #[allow(clippy::print_stdout)]
    fn measure() {
        use std::time::Instant;
        let path = std::env::var("XML_ATLAS_BENCH").expect("XML_ATLAS_BENCH");
        let doc = Document::open(&path).unwrap();
        let top = root(&doc).unwrap();
        let orders = if doc.index.node(top).kind == NodeKind::Array {
            top
        } else {
            doc.index.children(top).next().unwrap()
        };
        let t = Instant::now();
        let mut grid = JsonGrid::start(&doc, orders);
        println!(
            "start: {:?}, {} rows, {} columns",
            t.elapsed(),
            grid.rows.len(),
            grid.columns.len()
        );
        let t = Instant::now();
        let mut steps = 0;
        while !grid.scan(&doc, 2000) {
            steps += 1;
        }
        println!(
            "scan the rest: {:?} in {steps} steps, {} columns",
            t.elapsed(),
            grid.columns.len()
        );
        let t = Instant::now();
        for &row in &grid.rows[..50] {
            grid.cells(&doc, row);
        }
        println!("50 rows of cells: {:?}", t.elapsed());
        let t = Instant::now();
        let column = grid.columns[1].clone();
        grid.sort(
            &doc,
            Some(JsonSort {
                column,
                descending: false,
            }),
        );
        println!("sort by one column: {:?}", t.elapsed());
    }
}
