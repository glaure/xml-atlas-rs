use super::*;
use crate::diff::compare;

/// The text as it is: what it declares about its encoding is not acted on again.
fn doc(text: &str) -> Document {
    Document::from_utf8(text.as_bytes().to_vec())
}

struct Merged {
    docs: [Document; 3],
    result: ThreeWay,
}

fn merge(base: &str, mine: &str, theirs: &str) -> Merged {
    let docs = [doc(base), doc(mine), doc(theirs)];
    let result = merge3(&docs[0], &docs[1], &docs[2]).unwrap();
    Merged { docs, result }
}

impl Merged {
    fn conflicts(&self) -> Vec<String> {
        self.result
            .conflicts()
            .map(|(_, e)| e.to_string())
            .collect()
    }

    /// The result as text, with `choices` for the conflicts in their order.
    fn with(&self, choices: &[Choice]) -> Result<String, Merge3Error> {
        let places: Vec<usize> = self.result.conflicts().map(|(i, _)| i).collect();
        assert_eq!(places.len(), choices.len(), "{:?}", self.conflicts());
        let map = places.into_iter().zip(choices.iter().copied()).collect();
        let [base, mine, theirs] = &self.docs;
        let edit = self.result.edit(base, mine, theirs, &map)?;
        let mut out = Document::from_utf8(mine.src.to_vec());
        if let Some(edit) = edit {
            out.apply(edit).unwrap();
        }
        Ok(String::from_utf8(out.src.to_vec()).unwrap())
    }
}

/// The result of a merge that has no conflict.
fn clean(base: &str, mine: &str, theirs: &str) -> String {
    merge(base, mine, theirs).with(&[]).unwrap()
}

fn same(a: &str, b: &str) -> bool {
    compare(&doc(a), &doc(b), &DiffOptions::default()).is_equal()
}

/// DIFF-25, DIFF-26: changes to different places are both in the result, which is mine
/// with theirs' parts: its byte order mark, line endings, indentation and quotes stay.
#[test]
fn separate_changes_keep_every_other_byte_of_mine() {
    let base = "<r>\n  <a k=\"1\">Größe</a>\n  <b>Maß</b>\n</r>\n";
    let mine = "\u{feff}<r>\r\n    <a k='2'>Größe</a>\r\n    <b>Maß</b>\r\n</r>\r\n";
    let theirs =
        "<r>\n\t<a k=\"1\">Größe</a>\n\t<b>Länge</b>\n\t<c x=\"ü\">\n\t\t<d/>\n\t</c>\n</r>\n";
    assert_eq!(
        clean(base, mine, theirs),
        "\u{feff}<r>\r\n    <a k='2'>Größe</a>\r\n    <b>Länge</b>\r\n    <c x=\"ü\">\r\n    \t<d/>\r\n    </c>\r\n</r>\r\n"
    );
    // The other way round gives the same document.
    assert!(same(&clean(base, theirs, mine), &clean(base, mine, theirs)));
    let kinds: Vec<_> = merge(base, mine, theirs)
        .result
        .entries
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        kinds,
        [
            "/r/a/@k: changed by mine",
            "/r/b/text(): changed by theirs",
            "/r/c: changed by theirs",
        ]
    );
}

/// DIFF-26: what only theirs laid out anew does not reach the result, and a change both
/// made alike is in it once.
#[test]
fn layout_stays_and_equal_changes_are_in_once() {
    let base = "<r><a k=\"1\">x</a></r>";
    let mine = "<r><a k=\"2\">y</a><new/></r>";
    let theirs = "<r>\n  <a   k='2'>y</a>\n  <new></new>\n</r>\n";
    let m = merge(base, mine, theirs);
    assert_eq!(m.with(&[]).unwrap(), mine);
    assert!(
        m.result.entries.iter().all(|e| e.origin == Origin::Both),
        "{:?}",
        m.result.entries
    );
    assert_eq!(m.result.entries.len(), 1);
    // Removed by both.
    assert_eq!(
        clean("<r><a/><b/></r>", "<r><b/></r>", "<r><b/></r>"),
        "<r><b/></r>"
    );
}

/// DIFF-27, DIFF-29: values both changed differently, and each choice.
#[test]
fn a_value_changed_by_both_is_a_conflict() {
    let base = "<r k=\"b\" gone=\"1\"><t>b</t><!--b--></r>";
    let mine = "<r k=\"m\" new=\"m\"><t>m</t><!--m--></r>";
    let theirs = "<r k=\"t\" gone=\"2\" new=\"t\"><t>t</t><!--t--></r>";
    let m = merge(base, mine, theirs);
    assert_eq!(
        m.conflicts(),
        [
            "/r/@k: changed by both",
            "/r/@gone: changed by both",
            "/r/@new: changed by both",
            "/r/t/text(): changed by both",
            "/r/comment(): changed by both",
        ]
    );
    use Choice::{Base, Mine, Theirs};
    assert_eq!(m.with(&[Mine; 5]).unwrap(), mine);
    assert!(same(&m.with(&[Theirs; 5]).unwrap(), theirs));
    assert!(same(&m.with(&[Base; 5]).unwrap(), base));
    assert!(matches!(
        m.result
            .edit(&m.docs[0], &m.docs[1], &m.docs[2], &HashMap::new()),
        Err(Merge3Error::Unresolved(5))
    ));
}

/// DIFF-27: an element one side removed and the other changed.
#[test]
fn removed_against_changed_is_a_conflict() {
    let base = "<r>\n  <a>1</a>\n  <b/>\n</r>\n";
    let changed = "<r>\n  <a>2</a>\n  <b/>\n</r>\n";
    let removed = "<r>\n  <b/>\n</r>\n";
    use Choice::{Base, Mine, Theirs};
    let m = merge(base, changed, removed);
    assert_eq!(m.conflicts(), ["/r/a: changed by mine, removed by theirs"]);
    assert_eq!(m.with(&[Mine]).unwrap(), changed);
    assert_eq!(m.with(&[Theirs]).unwrap(), removed);
    assert_eq!(m.with(&[Base]).unwrap(), base);
    let m = merge(base, removed, changed);
    assert_eq!(m.conflicts(), ["/r/a: removed by mine, changed by theirs"]);
    assert_eq!(m.with(&[Mine]).unwrap(), removed);
    assert_eq!(m.with(&[Theirs]).unwrap(), changed);
    assert_eq!(m.with(&[Base]).unwrap(), base);
}

/// DIFF-28: the orders of D49. Mine's attribute on order 1 never gets to order 2.
#[test]
fn a_change_never_lands_on_another_record() {
    let order = |id: &str, extra: &str, name: &str, total: &str| {
        format!("  <order{id}{extra}><customer>{name}</customer><total>{total}</total></order>\n")
    };
    let all = |orders: &[String]| format!("<orders>\n{}</orders>\n", orders.concat());
    let (one, two) = (" id=\"1\"", " id=\"2\"");
    let base = all(&[order(one, "", "Anna", "10"), order(two, "", "Bert", "20")]);
    let mine = all(&[
        order(one, " priority=\"high\"", "Anna", "10"),
        order(two, "", "Bert", "20"),
    ]);
    let theirs = all(&[order(two, "", "Bert", "25")]);
    let m = merge(&base, &mine, &theirs);
    assert_eq!(
        m.conflicts(),
        ["/orders/order[1]: changed by mine, removed by theirs"]
    );
    use Choice::{Mine, Theirs};
    assert_eq!(
        m.with(&[Mine]).unwrap(),
        mine.replace("<total>20", "<total>25")
    );
    assert_eq!(m.with(&[Theirs]).unwrap(), theirs);

    // Without ids nothing says which order is which: the element is one conflict, and
    // nothing in it is merged.
    let strip = |s: &str| s.replace(one, "").replace(two, "");
    let (base, mine, theirs) = (strip(&base), strip(&mine), strip(&theirs));
    let m = merge(&base, &mine, &theirs);
    assert_eq!(
        m.conflicts()[0],
        "/orders/order[1]: changed by both, and only its name says that it is the same element"
    );
    for choice in [Choice::Mine, Choice::Theirs, Choice::Base] {
        let mut choices = vec![Choice::Mine; m.conflicts().len()];
        choices[0] = choice;
        let out = m.with(&choices).unwrap();
        assert!(
            !out.contains("priority=\"high\"><customer>Bert"),
            "{choice:?}: {out}"
        );
    }
}

/// DIFF-28: an element with a name of its own among its siblings, or with an id that
/// all three share, is merged change by change.
#[test]
fn a_certain_pairing_is_merged_change_by_change() {
    let base = "<r><server host=\"a\" port=\"1\"/></r>";
    let mine = "<r><server host=\"b\" port=\"1\"/></r>";
    let theirs = "<r><server host=\"a\" port=\"2\"/></r>";
    assert_eq!(
        clean(base, mine, theirs),
        "<r><server host=\"b\" port=\"2\"/></r>"
    );
    for key in ["id", "xml:id"] {
        let items = |h: &str, p: &str| {
            format!("<r><s {key}=\"x\" host=\"{h}\" port=\"{p}\"/><s {key}=\"y\"/></r>")
        };
        assert_eq!(
            clean(&items("a", "1"), &items("b", "1"), &items("a", "2")),
            items("b", "2")
        );
    }
    // An id that two siblings have says nothing.
    let items =
        |h: &str, p: &str| format!("<r><s id=\"x\" host=\"{h}\" port=\"{p}\"/><s id=\"x\"/></r>");
    let m = merge(&items("a", "1"), &items("b", "1"), &items("a", "2"));
    assert_eq!(m.conflicts().len(), 1);
    assert!(
        m.conflicts()[0].contains("only its name"),
        "{:?}",
        m.conflicts()
    );
}

/// DIFF-28: the root elements are one another's, whatever their id says.
#[test]
fn the_root_elements_are_always_paired() {
    assert_eq!(
        clean(
            "<!--c--><r id=\"1\"><a/></r>",
            "<r id=\"1\" m=\"1\"><a/></r><!--c-->",
            "<!--c--><r id=\"2\"><a/></r>"
        ),
        "<r id=\"2\" m=\"1\"><a/></r><!--c-->"
    );
}

/// DIFF-30: different additions at one place, and each choice.
#[test]
fn different_additions_at_one_place_can_both_be_kept() {
    let base = "<r>\n  <a/>\n  <z/>\n</r>\n";
    let mine = "<r>\n  <a/>\n  <m n=\"1\"/>\n  <z/>\n</r>\n";
    let theirs = "<r>\n  <a/>\n  <t/>\n  <z/>\n</r>\n";
    let m = merge(base, mine, theirs);
    assert_eq!(m.conflicts(), ["/r: both added something different here"]);
    let with = |c| m.with(&[c]).unwrap();
    assert_eq!(with(Choice::Mine), mine);
    assert_eq!(with(Choice::Theirs), theirs);
    assert_eq!(with(Choice::Base), base);
    assert_eq!(
        with(Choice::BothMineFirst),
        "<r>\n  <a/>\n  <m n=\"1\"/>\n  <t/>\n  <z/>\n</r>\n"
    );
    assert_eq!(
        with(Choice::BothTheirsFirst),
        "<r>\n  <a/>\n  <t/>\n  <m n=\"1\"/>\n  <z/>\n</r>\n"
    );
    // What both added is in once; what only one added besides needs no choice.
    let theirs = "<r>\n  <a/>\n  <m n=\"1\"/>\n  <t/>\n  <z/>\n</r>\n";
    assert_eq!(clean(base, mine, theirs), theirs);
    // Into an element written `<a/>`, in both orders.
    let m = merge("<r><e/></r>", "<r><e><m/></e></r>", "<r><e><t/></e></r>");
    assert_eq!(
        m.with(&[Choice::BothTheirsFirst]).unwrap(),
        "<r><e><t/><m/></e></r>"
    );
    assert_eq!(
        clean("<r><e/></r>", "<r><e/></r>", "<r><e><t/><u/></e></r>"),
        "<r><e><t/><u/></e></r>"
    );
}

/// DIFF-26: theirs' insertions go after what is before them, also when mine removed that.
#[test]
fn insertions_find_their_place() {
    let base = "<r>\n  <a/>\n  <b/>\n  <c/>\n  <d/>\n</r>\n";
    let mine = "<r>\n  <a/>\n  <c/>\n  <d/>\n</r>\n";
    let theirs = "<r>\n  <a/>\n  <b/>\n  <c/>\n  <new/>\n  <d/>\n</r>\n";
    assert_eq!(
        clean(base, mine, theirs),
        "<r>\n  <a/>\n  <c/>\n  <new/>\n  <d/>\n</r>\n"
    );
    // Theirs removes what mine keeps and adds at the end.
    assert_eq!(
        clean(
            "<r>\n  <a/>\n  <b/>\n</r>\n",
            "<r>\n  <a k=\"1\"/>\n  <b/>\n</r>\n",
            "<r>\n  <a/>\n  <b/>\n  <e/>\n  <f/>\n</r>\n"
        ),
        "<r>\n  <a k=\"1\"/>\n  <b/>\n  <e/>\n  <f/>\n</r>\n"
    );
    // Text in an element is replaced by elements.
    assert!(same(
        &clean(
            "<r><a>text</a></r>",
            "<r><a>text</a></r>",
            "<r><a><b/><c/></a></r>"
        ),
        "<r><a><b/><c/></a></r>"
    ));
}

/// DIFF-25: text that theirs puts among mine's indented elements does not take the
/// indentation into it.
#[test]
fn indentation_does_not_become_text() {
    let base = "<r>\n  <e>\n    <a/>\n  </e>\n</r>\n";
    let theirs = "<r>\n  <e>text<a/></e>\n</r>\n";
    assert_eq!(clean(base, base, theirs), theirs);
    let mine = "<r>\n  <e k=\"1\">\n    <a/>\n  </e>\n</r>\n";
    let m = merge(base, mine, theirs);
    assert_eq!(m.conflicts(), ["/r/e: changed by both"]);
    assert_eq!(m.with(&[Choice::Theirs]).unwrap(), theirs);
    assert_eq!(m.with(&[Choice::Mine]).unwrap(), mine);
}

/// DIFF-37: the result is a document of its own, not saved and with nothing to undo, in
/// mine's encoding; its edit says where mine's bytes went. A locked one takes no edit.
#[test]
fn the_result_is_a_new_document() {
    let latin1 =
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<r><a/><t>Gr\xF6\xDFe</t></r>\n";
    let mine = Document::from_bytes(latin1.to_vec());
    let base = Document::from_bytes(latin1.to_vec());
    let theirs = Document::from_bytes(
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\n<r k=\"1\"><a/><t>Gr\xF6\xDFe</t></r>\n"
            .to_vec(),
    );
    let merged = merge3(&base, &mine, &theirs)
        .unwrap()
        .result(&base, &mine, &theirs, &HashMap::new())
        .unwrap();
    let mut result = merged.document;
    assert_eq!(result.encoded().unwrap(), theirs.encoded().unwrap());
    assert!(result.is_modified() && result.path.is_none());
    assert!(result.history.undo_label().is_none());
    // The text after the new attribute moved by its length.
    let edit = merged.edit.unwrap();
    let at = String::from_utf8_lossy(&mine.src).find("<t>").unwrap();
    assert_eq!(&result.src[edit.position_after(at)..][..3], b"<t>");
    assert_eq!(edit.position_after(0), 0);

    result.set_read_only(true);
    let typed = || Edit::new(StepName::Typing).replace(0..0, " ");
    assert!(matches!(
        result.apply(typed()),
        Err(crate::EditError::ReadOnly)
    ));
    assert!(matches!(
        result.apply_typed(typed()),
        Err(crate::EditError::ReadOnly)
    ));
    assert!(!result.convert_to_utf8() && result.encoding().is_some());
    result.set_read_only(false);
    result.apply(typed()).unwrap();
}

/// DIFF-31: theirs changed the declaration or the DOCTYPE: it is shown, and mine's stays.
#[test]
fn a_changed_declaration_or_doctype_is_not_lost_silently() {
    let base = "<?xml version=\"1.0\"?>\n<!DOCTYPE r SYSTEM \"a.dtd\">\n<r/>\n";
    let theirs =
        "<?xml version=\"1.0\" standalone=\"yes\"?>\n<!DOCTYPE r SYSTEM \"b.dtd\">\n<r/>\n";
    let m = merge(base, base, theirs);
    assert_eq!(
        m.conflicts(),
        [
            "XML declaration: theirs changed the XML declaration",
            "DOCTYPE: theirs changed the DOCTYPE"
        ]
    );
    assert!(
        m.result
            .conflicts()
            .all(|(_, e)| e.choices() == [Choice::Mine])
    );
    assert_eq!(m.with(&[Choice::Mine; 2]).unwrap(), base);
    assert!(matches!(
        m.with(&[Choice::Theirs, Choice::Mine]),
        Err(Merge3Error::NotOffered(_))
    ));
    // Changed by mine alone, or by both alike, or only in its line endings: no conflict.
    assert!(merge(base, theirs, base).conflicts().is_empty());
    assert!(merge(base, theirs, theirs).conflicts().is_empty());
    let crlf = base.replace('\n', "\r\n");
    assert!(merge(base, base, &crlf).conflicts().is_empty());
}

/// DIFF-32: the refusals.
#[test]
fn refusals() {
    let good = doc("<r/>");
    let broken = doc("<r><a></r>");
    for (docs, input) in [
        ([&broken, &good, &good], Input::Base),
        ([&good, &broken, &good], Input::Mine),
        ([&good, &good, &broken], Input::Theirs),
    ] {
        assert!(matches!(
            merge3(docs[0], docs[1], docs[2]),
            Err(Merge3Error::NotWellFormed(i)) if i == input
        ));
    }
    assert!(matches!(
        merge3(&good, &good, &doc("<s/>")),
        Err(Merge3Error::RootElement)
    ));
    // Theirs uses a prefix that mine took the declaration of away.
    let base = "<r xmlns:p=\"u\"><a/></r>";
    let m = merge(base, "<r><a/></r>", "<r xmlns:p=\"u\"><a><p:b/></a></r>");
    assert!(matches!(m.with(&[]), Err(Merge3Error::UndeclaredPrefix(p)) if p == "p"));
    // A declaration that theirs adds together with its use is taken with it.
    assert_eq!(
        clean("<r/>", "<r/>", "<r xmlns:p=\"u\"><p:b/></r>"),
        "<r xmlns:p=\"u\"><p:b/></r>"
    );
    // A prefix that mine used undeclared already is mine's own affair.
    assert_eq!(
        clean("<r><p:x/></r>", "<r><p:x/></r>", "<r k=\"1\"><p:x/></r>"),
        "<r k=\"1\"><p:x/></r>"
    );
    // Documents that are not those that were merged.
    let m = merge("<r/>", "<r/>", "<r k=\"1\"/>");
    assert!(matches!(
        m.result
            .edit(&m.docs[0], &good, &doc("<r/>"), &HashMap::new()),
        Err(Merge3Error::Stale)
    ));
}

/// Deep nesting does not overflow the stack, and its path is put together.
#[test]
fn deep_nesting_is_merged() {
    let deep = |t: &str| format!("{}{t}{}", "<a>".repeat(20_000), "</a>".repeat(20_000));
    assert_eq!(clean(&deep("x"), &deep("x"), &deep("y")), deep("y"));
}

/// Real-world files (a byte order mark, CRLF, mixed content, CDATA, namespaces, other
/// encodings): theirs changes the root's attributes and adds a child, mine removes its
/// first child. With the base as one side, the result is the other side.
#[test]
fn corpus_files() {
    const FILES: [&[u8]; 10] = [
        include_bytes!("../tests/corpus/utf8_bom_crlf.xml"),
        include_bytes!("../tests/corpus/utf8_no_declaration.xml"),
        include_bytes!("../tests/corpus/tabs_and_mixed_content.xml"),
        include_bytes!("../tests/corpus/namespaces.xml"),
        include_bytes!("../tests/corpus/doctype.xml"),
        include_bytes!("../tests/corpus/one_line.xml"),
        include_bytes!("../tests/corpus/latin1.xml"),
        include_bytes!("../tests/corpus/windows1252.xml"),
        include_bytes!("../tests/corpus/utf16le_bom.xml"),
        include_bytes!("../tests/corpus/utf16be_bom.xml"),
    ];
    for bytes in FILES {
        let base = Document::from_bytes(bytes.to_vec());
        let base = String::from_utf8(base.src.to_vec()).unwrap();
        let changed = |f: &dyn Fn(&Document) -> Edit| {
            let mut d = doc(&base);
            let edit = f(&d);
            d.apply(edit).unwrap();
            String::from_utf8(d.src.to_vec()).unwrap()
        };
        let theirs = changed(&|d| {
            let root = d.index.root_element().unwrap();
            let attribute = command::set_attribute(d, root, "added", "1 & 2 \"x\"").unwrap();
            let end = d.index.node(root).end as usize - d.index.name(&d.src, root).len() - 3;
            attribute.and(Edit::new(StepName::Typing).replace(end..end, "<fresh>Größe</fresh>"))
        });
        let mine = changed(&|d| {
            let root = d.index.root_element().unwrap();
            let first = d
                .index
                .children(root)
                .find(|&c| d.index.node(c).kind == NodeKind::Element)
                .unwrap();
            command::delete(d, first).unwrap()
        });
        // Taken whole from one side.
        assert!(same(&clean(&base, &base, &theirs), &theirs), "{base}");
        assert_eq!(clean(&base, &theirs, &base), theirs);
        assert_eq!(clean(&base, &theirs, &theirs), theirs);
        let both = clean(&base, &mine, &theirs);
        assert!(
            both.contains("added=") && both.contains("<fresh>Größe</fresh>"),
            "{both}"
        );
        assert!(same(&both, &clean(&base, &theirs, &mine)), "{both}");
        without_a_base(&mine, &theirs, &mut Chance(1), &base);
    }
}

// --- without a base --------------------------------------------------------------------

/// The merge of two documents, with `choose` giving the choice at each conflict.
fn two(
    mine: &str,
    theirs: &str,
    mut choose: impl FnMut(&Entry) -> Choice,
) -> (ThreeWay, Result<String, Merge3Error>) {
    let (m, t) = (doc(mine), doc(theirs));
    let result = merge2(&m, &t).unwrap();
    let choices = result.conflicts().map(|(i, e)| (i, choose(e))).collect();
    let out = result
        .result(&m, &m, &t, &choices)
        .map(|r| String::from_utf8(r.document.src.to_vec()).unwrap());
    (result, out)
}

/// DIFF-41: every difference is a conflict with mine and theirs for choices, and what is
/// taken goes into mine with mine's byte order mark, line endings and quotes.
#[test]
fn without_a_base_every_difference_is_a_conflict() {
    let mine = "\u{feff}<r>\r\n    <a k='Länge'/>\r\n    <mein/>\r\n    <b>1</b>\r\n</r>\r\n";
    let theirs = "<r>\n  <a k=\"Weite\"/>\n  <b>1</b>\n  <maß/>\n</r>\n";
    let (result, out) = two(mine, theirs, |_| Choice::Mine);
    assert_eq!(out.unwrap(), mine);
    let listed: Vec<String> = result.entries.iter().map(Entry::to_string).collect();
    assert_eq!(
        listed,
        [
            "/r/a/@k: mine and theirs differ",
            "/r/mein: only in mine",
            "/r/maß: only in theirs",
        ]
    );
    for entry in &result.entries {
        assert_eq!(entry.choices(), [Choice::Mine, Choice::Theirs]);
        assert!(entry.base.is_none());
    }
    // One of the three taken: only what only theirs has comes in.
    let (_, out) = two(mine, theirs, |e| match e.origin {
        Origin::Conflict(Conflict::OnlyInTheirs) => Choice::Theirs,
        _ => Choice::Mine,
    });
    assert_eq!(
        out.unwrap(),
        mine.replace("</b>\r\n", "</b>\r\n    <maß/>\r\n")
    );
    let (_, out) = two(mine, theirs, |_| Choice::Theirs);
    assert_eq!(
        out.unwrap(),
        "\u{feff}<r>\r\n    <a k='Weite'/>\r\n    <b>1</b>\r\n    <maß/>\r\n</r>\r\n"
    );
    // A conflict left open gives no result.
    let (m, t) = (doc(mine), doc(theirs));
    let none = merge2(&m, &t).unwrap().result(&m, &m, &t, &HashMap::new());
    assert!(matches!(none, Err(Merge3Error::Unresolved(3))));
}

/// DIFF-41 with DIFF-28: records whose `id` differ are not taken for one another; the
/// declaration stays mine's and is not listed (DIFF-2); what cannot be merged says why.
#[test]
fn without_a_base_ids_and_refusals() {
    let mine = "<?xml version=\"1.0\"?><r><o id=\"1\"><s>5</s></o></r>";
    let theirs = "<r><o id=\"2\"><s>7</s></o></r>";
    let (result, out) = two(mine, theirs, |_| Choice::Theirs);
    let listed: Vec<String> = result.entries.iter().map(Entry::to_string).collect();
    assert_eq!(listed, ["/r/o: only in theirs", "/r/o: only in mine"]);
    assert_eq!(out.unwrap(), format!("<?xml version=\"1.0\"?>{theirs}"));

    let refused = |a: &str, b: &str| merge2(&doc(a), &doc(b)).unwrap_err().to_string();
    assert_eq!(
        refused("<r>", "<r/>"),
        "The mine document is not well-formed"
    );
    assert_eq!(
        refused("<r/>", "<r>"),
        "The theirs document is not well-formed"
    );
    assert_eq!(
        refused("<r/>", "<s/>"),
        "The root elements do not have one name"
    );
}

/// The real-world files as above: taking all of theirs gives a document equal to theirs,
/// taking nothing gives mine's bytes.
fn without_a_base(mine: &str, theirs: &str, c: &mut Chance, at: &str) {
    let (_, out) = two(mine, theirs, |_| Choice::Mine);
    assert_eq!(out.unwrap_or_else(|e| panic!("{at}\n{e}")), mine, "{at}");
    let (_, out) = two(mine, theirs, |_| Choice::Theirs);
    let out = out.unwrap_or_else(|e| panic!("{at}\n{e}"));
    assert!(same(&out, theirs), "{at}\nresult {out:?}");
    for _ in 0..4 {
        let (result, out) = two(mine, theirs, |e| e.choices()[c.below(2)]);
        out.unwrap_or_else(|e| panic!("{at}\n{:?}\n{e}", result.entries));
    }
}

// --- documents made by chance ----------------------------------------------------------

/// A small generator of numbers that gives the same ones each run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % n
    }
}

#[derive(Clone)]
enum Node {
    Element(&'static str, Vec<(&'static str, usize)>, Vec<Node>),
    Text(usize),
    Comment(usize),
}

fn element(c: &mut Chance, depth: usize) -> Node {
    let name = ["a", "b", "c"][c.below(3)];
    let mut attributes = Vec::new();
    for key in ["id", "k", "l"] {
        if c.below(3) == 0 {
            attributes.push((key, c.below(4)));
        }
    }
    Node::Element(name, attributes, children(c, depth + 1))
}

fn children(c: &mut Chance, depth: usize) -> Vec<Node> {
    let n = if depth > 3 { 0 } else { c.below(5) };
    (0..n).map(|_| node(c, depth)).collect()
}

fn node(c: &mut Chance, depth: usize) -> Node {
    match c.below(8) {
        0 => Node::Text(c.below(4)),
        1 => Node::Comment(c.below(4)),
        _ => element(c, depth),
    }
}

/// Changes a few things somewhere in `nodes`.
fn mutate(c: &mut Chance, nodes: &mut Vec<Node>, depth: usize) {
    let mut i = 0;
    while i < nodes.len() {
        match c.below(14) {
            0 => {
                nodes.remove(i);
                continue;
            }
            1 => {
                let new = node(c, depth);
                nodes.insert(i, new);
                i += 1;
            }
            2 if i + 1 < nodes.len() => nodes.swap(i, i + 1),
            _ => {}
        }
        match &mut nodes[i] {
            Node::Element(_, attributes, below) => {
                if c.below(5) == 0 {
                    let key = ["id", "k", "l", "m"][c.below(4)];
                    match attributes.iter().position(|a| a.0 == key) {
                        Some(at) if c.below(2) == 0 => {
                            attributes.remove(at);
                        }
                        Some(at) => attributes[at].1 = c.below(6),
                        None => attributes.push((key, c.below(6))),
                    }
                }
                mutate(c, below, depth + 1);
            }
            Node::Text(v) | Node::Comment(v) => {
                if c.below(5) == 0 {
                    *v = c.below(6);
                }
            }
        }
        i += 1;
    }
    if depth <= 3 && c.below(8) == 0 {
        let new = node(c, depth);
        nodes.push(new);
    }
}

/// `nodes` as XML: on lines of their own, or all on one, as `pretty` says.
fn write(out: &mut String, nodes: &[Node], depth: usize, pretty: bool, newline: &str) {
    // Mixed content stays on one line, so that no whitespace becomes content.
    let pretty = pretty && !nodes.iter().any(|n| matches!(n, Node::Text(_)));
    for n in nodes {
        if pretty {
            out.push_str(newline);
            out.push_str(&"  ".repeat(depth));
        }
        match n {
            Node::Text(v) => out.push_str(["x", "Größe", "a &amp; b", "y\n  z", "5", "6"][*v]),
            Node::Comment(v) => out.push_str(&format!("<!--{v}-->")),
            Node::Element(name, attributes, below) => {
                out.push_str(&format!("<{name}"));
                for (key, value) in attributes {
                    out.push_str(&format!(" {key}=\"{value}\""));
                }
                if below.is_empty() {
                    out.push_str("/>");
                } else {
                    out.push('>');
                    write(out, below, depth + 1, pretty, newline);
                    if pretty && !below.iter().any(|n| matches!(n, Node::Text(_))) {
                        out.push_str(newline);
                        out.push_str(&"  ".repeat(depth));
                    }
                    out.push_str(&format!("</{name}>"));
                }
            }
        }
    }
}

fn text(c: &mut Chance, nodes: &[Node]) -> String {
    let (pretty, newline) = (c.below(4) != 0, ["\n", "\r\n"][c.below(2)]);
    let mut out = String::from("<r>");
    write(&mut out, nodes, 1, pretty, newline);
    if pretty && !nodes.iter().any(|n| matches!(n, Node::Text(_))) {
        out.push_str(newline);
    }
    out.push_str("</r>");
    out
}

/// Every element with its attributes, and every comment, in no particular order.
fn parts(text: &str) -> Vec<String> {
    let d = doc(text);
    let mut out: Vec<String> = (1..d.index.len() as NodeId)
        .filter_map(|id| match d.index.node(id).kind {
            NodeKind::Element => {
                let mut attributes = d.index.attributes(&d.src, id);
                attributes.sort();
                let name = String::from_utf8_lossy(d.index.name(&d.src, id)).into_owned();
                Some(format!("{name} {attributes:?}"))
            }
            NodeKind::Comment => {
                Some(String::from_utf8_lossy(d.index.raw(&d.src, id)).into_owned())
            }
            _ => None,
        })
        .collect();
    out.sort();
    out
}

/// Whatever is changed and chosen, there is a well-formed result or a clear refusal; with
/// the base for one side, or the same file for both, nothing is a conflict and the result
/// is the changed file.
#[test]
fn documents_made_by_chance() {
    let rounds = std::env::var("MERGE3_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3000u64);
    for round in 0..rounds {
        let mut c = Chance(round.wrapping_mul(0x9E37_79B9_7F4A_7C15) + 1);
        let base = children(&mut c, 1);
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        mutate(&mut c, &mut mine, 1);
        mutate(&mut c, &mut theirs, 1);
        let [base, mine, theirs] = [&base, &mine, &theirs].map(|n| text(&mut c, n));
        let at = format!("round {round}\nbase   {base:?}\nmine   {mine:?}\ntheirs {theirs:?}");
        if [&base, &mine, &theirs]
            .iter()
            .any(|t| doc(t).index.error.is_some())
        {
            // Two attributes of one name cannot come out of the generator.
            panic!("{at}");
        }

        let one = merge(&base, &base, &theirs);
        assert!(one.conflicts().is_empty(), "{at}\n{:?}", one.conflicts());
        let out = one.with(&[]).unwrap_or_else(|e| panic!("{at}\n{e}"));
        assert!(same(&out, &theirs), "{at}\nresult {out:?}");
        let other = merge(&base, &mine, &base);
        assert_eq!(
            other.with(&[]).unwrap_or_else(|e| panic!("{at}\n{e}")),
            mine,
            "{at}"
        );
        let alike = merge(&base, &mine, &mine);
        assert_eq!(
            alike.with(&[]).unwrap_or_else(|e| panic!("{at}\n{e}")),
            mine,
            "{at}"
        );

        without_a_base(&mine, &theirs, &mut c, &at);

        let m = merge(&base, &mine, &theirs);
        let conflicts: Vec<&Entry> = m.result.conflicts().map(|(_, e)| e).collect();
        for _ in 0..6 {
            let choices: Vec<Choice> = conflicts
                .iter()
                .map(|e| e.choices()[c.below(e.choices().len())])
                .collect();
            m.with(&choices)
                .unwrap_or_else(|e| panic!("{at}\n{choices:?}\n{:?}\n{e}", m.conflicts()));
        }
        // With the sides swapped, the same elements, attributes and comments are in the
        // result. Their order may differ where both sides moved things.
        if conflicts.is_empty() {
            let swapped = merge(&base, &theirs, &mine);
            if swapped.conflicts().is_empty() {
                let a = m.with(&[]).unwrap();
                let b = swapped.with(&[]).unwrap();
                assert_eq!(parts(&a), parts(&b), "{at}\n{a:?}\n{b:?}");
            }
        }
    }
}
