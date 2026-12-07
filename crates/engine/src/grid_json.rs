//! The grid for JSON and TOML (`docs/spec/data.md`, DATA-9): the items of an array, or the
//! members of an object or table, as table rows. What TOML's headers add up to is put together
//! in `grid_toml`.
//!
//! [`JsonGrid::start`] finds the rows and the columns of the first [`COLUMN_SAMPLE`] of them;
//! [`JsonGrid::scan`] finds the columns of the rest a step at a time, so a long array shows
//! at once. Cells are read on demand for the rows on screen ([`JsonGrid::cells`]); sorting
//! reads one column of every row, once, on request.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;

use xml_atlas_xml::{NodeId, NodeKind, ROOT, toml_string_text};

use crate::tree::{child_count, item_index, json_unescape, scalar_text};
use crate::{DocKind, Document, grid_toml};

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
    /// TOML, in a grid of tables: the keys other headers add to a row's table.
    added: HashMap<NodeId, Vec<(String, NodeId)>>,
    /// TOML, in a grid of a table's keys: the name of a row that is such a header.
    names: HashMap<NodeId, String>,
    /// TOML: how many tables the array has whose first header is the node.
    arrays: HashMap<NodeId, usize>,
}

impl JsonGrid {
    /// The grid of the items or members of `parent`, with the columns of the first
    /// [`COLUMN_SAMPLE`] rows.
    pub fn start(doc: &Document, parent: NodeId) -> Self {
        let idx = &doc.index;
        let kind = idx.node(parent).kind;
        let mut added = HashMap::new();
        let mut names = HashMap::new();
        let mut arrays = HashMap::new();
        let members = || vec![JsonColumn::Key, JsonColumn::Value];
        let (shape, rows, columns) = match kind {
            NodeKind::Array => (Shape::Items, children(doc, parent), Vec::new()),
            NodeKind::Object => (Shape::Members, children(doc, parent), members()),
            NodeKind::TableArray => {
                let (rows, subs) = grid_toml::array_of(doc, parent);
                for (row, subs) in subs {
                    let keys = subs.into_iter().map(|sub| {
                        arrays.extend(sub.tables.map(|n| (sub.node, n)));
                        (sub.key, sub.node)
                    });
                    added.insert(row, keys.collect());
                }
                (Shape::Items, rows, Vec::new())
            }
            NodeKind::Table => {
                let mut rows = children(doc, parent);
                for sub in grid_toml::under(doc, parent) {
                    rows.push(sub.node);
                    arrays.extend(sub.tables.map(|n| (sub.node, n)));
                    names.insert(sub.node, sub.key);
                }
                (Shape::Members, rows, members())
            }
            _ => (Shape::Single, vec![parent], vec![JsonColumn::Value]),
        };
        let path = match kind {
            NodeKind::TableArray => grid_toml::header_path(doc, parent, false),
            _ => path(doc, parent),
        };
        let mut grid = Self {
            parent,
            path,
            shape,
            rows,
            columns,
            view: JsonView::default(),
            positions: Vec::new(),
            by_key: HashMap::new(),
            scanned: 0,
            added,
            names,
            arrays,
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
        for at in self.scanned..end {
            let row = self.rows[at];
            if !is_keyed(doc, row) {
                if !self.columns.contains(&JsonColumn::Value) {
                    self.columns.push(JsonColumn::Value);
                }
                continue;
            }
            let mut new: Vec<String> = Vec::new();
            for (key, _) in members(&self.added, doc, row) {
                if !self.by_key.contains_key(key.as_ref()) {
                    let column = self.columns.len() + new.len();
                    self.by_key.insert(key.clone().into_owned(), column);
                    new.push(key.into_owned());
                }
            }
            self.columns.extend(new.into_iter().map(JsonColumn::Member));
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

    /// Whether `node` is the row `row`, a value in it, or in TOML what a header adds to it.
    pub fn holds(&self, doc: &Document, row: NodeId, node: NodeId) -> bool {
        let parent = doc.index.node(node).parent;
        let of = |id| id == node || id == parent;
        of(row)
            || self
                .added
                .get(&row)
                .is_some_and(|keys| keys.iter().any(|&(_, id)| of(id)))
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
            .map(|&row| self.sort_key(doc, row, &sort.column))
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
        let mut cells = vec![
            Shown {
                cell: JsonCell::Absent,
                node: None,
            };
            self.columns.len()
        ];
        let keyed = is_keyed(doc, row);
        for (i, column) in self.columns.iter().enumerate() {
            match column {
                JsonColumn::Key => {
                    cells[i].cell = JsonCell::Text(self.row_name(doc, row));
                    cells[i].node = Some(row);
                }
                JsonColumn::Value if self.shape != Shape::Items || !keyed => {
                    cells[i] = self.shown(doc, row);
                }
                _ => {}
            }
        }
        if keyed && self.shape == Shape::Items {
            for (key, member) in members(&self.added, doc, row) {
                let Some(&at) = self.by_key.get(key.as_ref()) else {
                    continue;
                };
                // A key used twice shows the first (DATA-9).
                if cells[at].node.is_none() {
                    cells[at] = self.shown(doc, member);
                }
            }
        }
        cells
    }

    /// The name of a row of a grid of members.
    fn row_name(&self, doc: &Document, row: NodeId) -> String {
        match self.names.get(&row) {
            Some(name) => name.clone(),
            None => name(doc, row).into_owned(),
        }
    }

    /// The cell for a value.
    fn shown(&self, doc: &Document, id: NodeId) -> Shown {
        let kind = doc.index.node(id).kind;
        let cell = match (self.arrays.get(&id), kind) {
            (Some(&tables), _) => JsonCell::Items(tables),
            (None, NodeKind::Object | NodeKind::Table) => JsonCell::Members(child_count(doc, id)),
            (None, NodeKind::Array) => JsonCell::Items(child_count(doc, id)),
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

    /// What `column` of `row` sorts by.
    fn sort_key(&self, doc: &Document, row: NodeId, column: &JsonColumn) -> SortKey {
        let idx = &doc.index;
        let value = match column {
            JsonColumn::Key => return SortKey::Text(self.row_name(doc, row)),
            JsonColumn::Value => {
                Some(row).filter(|&r| self.shape != Shape::Items || !is_keyed(doc, r))
            }
            // Without the chain of `members`: a sort looks this up in every row.
            JsonColumn::Member(key) if is_keyed(doc, row) => idx
                .children(row)
                .find(|&m| name(doc, m) == key.as_str())
                .or_else(|| {
                    let added = self.added.get(&row)?;
                    added.iter().find(|(k, _)| k == key).map(|&(_, id)| id)
                }),
            JsonColumn::Member(_) => None,
        };
        let Some(id) = value else {
            return SortKey::Absent;
        };
        if let Some(&tables) = self.arrays.get(&id) {
            return SortKey::Size(tables);
        }
        let n = idx.node(id);
        let toml = doc.kind == DocKind::Toml;
        match n.kind {
            NodeKind::Object | NodeKind::Array | NodeKind::Table => {
                SortKey::Size(child_count(doc, id))
            }
            NodeKind::Null => SortKey::Null,
            NodeKind::False => SortKey::False,
            NodeKind::True => SortKey::True,
            NodeKind::Number => {
                let text = scalar_text(doc, id, 64);
                SortKey::Number(if toml {
                    grid_toml::number(&text)
                } else {
                    text.parse().unwrap_or(f64::NAN)
                })
            }
            _ => {
                let from = n.start as usize + n.head_len as usize;
                let to = (n.end as usize).min(from + CELL_CHARS * 4);
                let raw = &doc.src[from..to];
                SortKey::Text(match n.kind {
                    _ if toml => toml_string_text(raw),
                    _ => {
                        let inner = raw.strip_prefix(b"\"").unwrap_or(raw);
                        json_unescape(inner.strip_suffix(b"\"").unwrap_or(inner))
                    }
                })
            }
        }
    }
}

/// The keys of an object or a table and their values: the lines under it, then what other
/// headers add to it.
fn members<'a>(
    added: &'a HashMap<NodeId, Vec<(String, NodeId)>>,
    doc: &'a Document,
    row: NodeId,
) -> impl Iterator<Item = (Cow<'a, str>, NodeId)> {
    let written = doc.index.children(row).map(|m| (name(doc, m), m));
    let added = added.get(&row).map_or(&[][..], Vec::as_slice);
    written.chain(added.iter().map(|(k, id)| (Cow::from(k.as_str()), *id)))
}

/// Whether a row's cells are found by key.
fn is_keyed(doc: &Document, row: NodeId) -> bool {
    matches!(
        doc.index.node(row).kind,
        NodeKind::Object | NodeKind::Table | NodeKind::TableArray
    )
}

/// The name of a member.
fn name(doc: &Document, id: NodeId) -> Cow<'_, str> {
    let raw = &doc.src[doc.index.node(id).name_span()];
    match doc.kind {
        DocKind::Toml => grid_toml::key_name(raw),
        _ => key_text(raw),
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

/// Where a value is: in JSON as `$.orders[3].price`, with a key that is not a plain name
/// written `["a b"]`; in TOML as `fruit[1].name`.
pub fn path(doc: &Document, id: NodeId) -> String {
    if doc.kind == DocKind::Toml {
        return grid_toml::path(doc, id);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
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

    fn toml(src: &str) -> Document {
        Document::from_bytes_as(DocKind::Toml, src.as_bytes().to_vec())
    }

    /// The `n`th header of a TOML document.
    fn header(doc: &Document, n: usize) -> NodeId {
        doc.index
            .children(ROOT)
            .filter(|&id| {
                matches!(
                    doc.index.node(id).kind,
                    NodeKind::Table | NodeKind::TableArray
                )
            })
            .nth(n)
            .expect("a header")
    }

    fn names(grid: &JsonGrid) -> Vec<&str> {
        grid.columns
            .iter()
            .map(|c| match c {
                JsonColumn::Key => "key",
                JsonColumn::Value => "value",
                JsonColumn::Member(k) => k,
            })
            .collect()
    }

    const FRUIT: &str = r#"[[fruit]]
name = "apple"
"größe" = 1_000

[fruit.physical]
color = "red"

[[fruit.variety]]
name = "gala"

[fruit.variety.origin]
country = "NZ"

[[fruit.variety]]
name = "fuji"

[[ fruit ]]
'name' = "banana"
size.cm = 0x14

[[fruit.variety]]
name = "plantain"
"#;

    /// DATA-9: every `[[fruit]]` is a row, whichever is selected, with a byte order mark and
    /// CRLF too; sub-tables are keys of their item, and keys are one however written.
    #[test]
    fn an_array_of_tables_is_a_grid_of_its_tables() {
        let crlf = format!("\u{feff}{}", FRUIT.replace('\n', "\r\n"));
        for src in [FRUIT, crlf.as_str()] {
            let d = toml(src);
            assert!(d.index.error.is_none(), "{:?}", d.index.error);
            let grid = JsonGrid::start(&d, header(&d, 5));
            assert_eq!(grid.shape, Shape::Items);
            assert_eq!(grid.path, "fruit");
            assert_eq!(
                names(&grid),
                ["name", "\"größe\"", "physical", "variety", "size.cm"]
            );
            assert_eq!(
                table(&d, &grid),
                [
                    ["\"apple\"", "1_000", "{1}", "[2]", "-"],
                    ["\"banana\"", "-", "-", "[1]", "0x14"],
                ]
            );
        }
    }

    /// DATA-9: an array inside a table of an array is that table's alone, and the cell of a
    /// sub-table or sub-array leads to it.
    #[test]
    fn a_nested_array_of_tables_is_of_one_item() {
        let d = toml(FRUIT);
        let outer = JsonGrid::start(&d, header(&d, 0));
        let cells = outer.cells(&d, outer.rows[0]);
        let varieties = JsonGrid::start(&d, cells[3].node.expect("the first variety"));
        assert_eq!(varieties.path, "fruit[0].variety");
        assert_eq!(names(&varieties), ["name", "origin"]);
        assert_eq!(
            table(&d, &varieties),
            [["\"gala\"", "{1}"], ["\"fuji\"", "-"]]
        );
        let last = JsonGrid::start(&d, header(&d, 6));
        assert_eq!(last.path, "fruit[1].variety");
        assert_eq!(table(&d, &last), [["\"plantain\""]]);
        // A value of a row, and of a sub-table of it, is that row's.
        let color = d.index.children(cells[2].node.unwrap()).next().unwrap();
        assert!(outer.holds(&d, outer.rows[0], color));
        assert!(!outer.holds(&d, outer.rows[1], color));
        assert_eq!(path(&d, color), "fruit[0].physical.color");
    }

    /// DATA-9: a `[table]` shows its keys, then the tables other headers add to it, also ones
    /// that stand before it.
    #[test]
    fn a_table_shows_its_keys_and_sub_tables() {
        let d = toml(
            "[server.limits]\nmax = 1\n[server]\nhost = 'a'\ntls = { on = true }\n\
             [[server.route]]\n[server.route.match]\n[[server.route]]\n[other]\n",
        );
        assert!(d.index.error.is_none(), "{:?}", d.index.error);
        let grid = JsonGrid::start(&d, header(&d, 1));
        assert_eq!(grid.path, "server");
        assert_eq!(
            table(&d, &grid),
            [
                ["host", "'a'"],
                ["tls", "{1}"],
                ["limits", "{1}"],
                ["route", "[2]"]
            ]
        );
        let tls = JsonGrid::start(&d, grid.rows[1]);
        assert_eq!(tls.path, "server.tls");
        assert_eq!(table(&d, &tls), [["on", "true"]]);
    }

    /// DATA-9: TOML's numbers sort by value and its strings by what they say; a string over
    /// several lines takes one line of a cell.
    #[test]
    fn toml_values_sort_by_what_they_say() {
        let d =
            toml("a = [{v = 'b'}, {v = 0x10}, {v = 1_5}, {v = \"\"\"\na\nz\"\"\"}, {v = -inf}]\n");
        assert!(d.index.error.is_none(), "{:?}", d.index.error);
        let mut grid = JsonGrid::start(&d, root(&d).unwrap());
        grid.sort(
            &d,
            Some(JsonSort {
                column: JsonColumn::Member("v".into()),
                descending: false,
            }),
        );
        let shown: Vec<_> = table(&d, &grid).iter().map(|r| r[0].clone()).collect();
        assert_eq!(shown, ["-inf", "1_5", "0x10", "\"\"\" a z\"\"\"", "'b'"]);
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
        let orders = if matches!(
            doc.index.node(top).kind,
            NodeKind::Array | NodeKind::TableArray
        ) {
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
