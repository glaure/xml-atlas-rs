//! What the `relaxng` crate does at its limits (D56, RNG-0 to RNG-3), before anything is
//! built on it: which errors stop it, what it refuses, and where it is wrong.
//!
//! These tests describe the crate, not XML Atlas. One that fails after an update of the crate
//! means that a limit moved: change `docs/spec/schema.md` and the code that works around it.
//! Not here, because it ends the process: an `.rng` nested a few thousand patterns deep
//! overflows the stack while it is compiled.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use relaxng::model::datatype::Errors;
use relaxng::model::{CompileResult, Compiler, Files, RelaxError, Syntax};
use relaxng::validator::{Explainer, Validator, ValidatorError, validate_slice};

const MIB: usize = 1 << 20;

/// An element with any attributes that holds text and `c` elements.
const LOOSE: &str = "start = element a { any, (text | element c { any, text })* }
any = attribute * { text }*";

/// Schema files by path, and every path the crate asked for.
#[derive(Default)]
struct Memory {
    files: HashMap<PathBuf, String>,
    asked: Rc<RefCell<Vec<PathBuf>>>,
}

impl Files for Memory {
    fn load(&self, name: &Path) -> Result<String, RelaxError> {
        self.asked.borrow_mut().push(name.to_path_buf());
        let missing = || RelaxError::Io(name.to_path_buf(), io::ErrorKind::NotFound.into());
        self.files.get(name).cloned().ok_or_else(missing)
    }
}

fn memory(files: &[(&str, &str)]) -> Memory {
    let files = files.iter().map(|(n, t)| (PathBuf::from(n), t.to_string()));
    Memory {
        files: files.collect(),
        ..Memory::default()
    }
}

/// Compiles the first of `files`.
fn compile(files: &[(&str, &str)]) -> Result<CompileResult, RelaxError> {
    Compiler::new(memory(files), Syntax::Auto).compile(Path::new(files[0].0))
}

fn panics(files: &[(&str, &str)]) -> bool {
    panic::catch_unwind(AssertUnwindSafe(|| compile(files).is_ok())).is_err()
}

/// The errors of `xml` against a compact schema: what it is about, the text there and what was
/// expected; or, for an error that stops the validator, `stopped:` and its message.
fn errors(schema: &str, xml: &str) -> Vec<String> {
    let model = compile(&[("s.rnc", schema)]).expect("schema").start;
    let found = RefCell::new(Vec::new());
    let sink = |explain: &Explainer<'_>, error: ValidatorError| {
        let line = match error {
            ValidatorError::NotAllowed {
                span,
                kind,
                expected,
            } => {
                // `diagnostic` copies the whole document for each error. It needs only the
                // schema for the expected names, so it is given an empty one.
                let empty = ValidatorError::NotAllowed {
                    span: 0..0,
                    kind,
                    expected,
                };
                let help = explain.diagnostic(String::new(), b"", &empty).1.pop();
                let text = &xml[span.start as usize..span.end as usize];
                format!("{kind} `{text}`: {}", help.unwrap().message)
            }
            error => format!("stopped: {error}"),
        };
        found.borrow_mut().push(line);
    };
    let mut validator = Validator::new(model, sink).expect("validator");
    let _ = validate_slice(&mut validator, xml.as_bytes());
    drop(validator);
    found.into_inner()
}

fn stops(schema: &str, xml: &str) -> bool {
    let errors = errors(schema, xml);
    errors.last().is_some_and(|e| e.starts_with("stopped: "))
}

/// The defect that matters: patterns the validator makes on the way get 16-bit numbers, and
/// when they run out it calls valid content an error. Many optional attributes, or children in
/// any order, in many combinations use them up.
#[test]
fn a_valid_document_gets_errors_when_the_pattern_numbers_run_out() {
    let names: Vec<_> = (0..30)
        .map(|i| format!("attribute e{i} {{ text }}?"))
        .collect();
    let schema = format!(
        "start = element r {{ element x {{ {} }}* }}",
        names.join(", ")
    );
    let record = |i: u64| {
        let bits = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20;
        let on = (0..30).filter(|j| bits >> j & 1 == 1);
        format!(
            "<x{}/>",
            on.map(|j| format!(" e{j}=''")).collect::<String>()
        )
    };
    for i in 0..200 {
        let alone = format!("<r>{}</r>", record(i));
        assert_eq!(errors(&schema, &alone), [""; 0], "each record is valid");
    }
    let document = |n| format!("<r>{}</r>", (0..n).map(record).collect::<String>());
    assert_eq!(errors(&schema, &document(50)), [""; 0]);
    let wrong = errors(&schema, &document(1000));
    assert!(!wrong.is_empty(), "fixed in the crate? See D56");
    assert!(wrong.iter().all(|e| !e.starts_with("stopped")));
}

#[test]
fn schema_errors_do_not_stop_it() {
    let schema = "start = element orders { element order { attribute id { xsd:positiveInteger },
        element customer { text }, element quantity { xsd:positiveInteger } }* }";
    let xml = "<orders>\r\n<order id='1'><quantity>1</quantity></order>\
        <order id='1'><customer/><quantity>-3</quantity></order><größe/></orders>";
    assert_eq!(
        errors(schema, xml),
        [
            "element-start `quantity`: Expected Element customer",
            "element-end `order`: Expected Element customer",
            // One wrong value is reported twice: the text, and the end of its element.
            "text `-3`: Remove this",
            "element-end `quantity`: Remove this",
            "element-start `größe`: Expected Element order",
        ]
    );
}

#[test]
fn errors_in_the_xml_stop_it() {
    for bad in [
        "<p:c/>",
        "<c x='1' x='2'/>",
        "<c></d>",
        "<c>",
        "<c x='<'/>",
        "<c 1x='1'/>",
        "&#xZ;",
        "]]>",
        "&nbsp;",
    ] {
        assert!(stops(LOOSE, &format!("<a>{bad}</a>")), "{bad}");
    }
}

#[test]
fn an_entity_of_the_doctype_stops_it_and_a_doctype_does_not() {
    let doctype = "<!DOCTYPE a [<!ENTITY e 'v'><!ATTLIST a x CDATA 'v'>]>";
    assert_eq!(errors(LOOSE, &format!("{doctype}<a/>")), [""; 0]);
    assert_eq!(errors(LOOSE, "<!DOCTYPE a SYSTEM 'a.dtd'><a/>"), [""; 0]);
    for root in ["<a>&e;</a>", "<a x='&e;'/>"] {
        assert_eq!(
            errors(LOOSE, &format!("{doctype}{root}")),
            ["stopped: The entity &e; is not defined"]
        );
    }
}

#[test]
fn long_values_and_many_attributes_stop_it() {
    let attribute = |n| format!("<a x='{}'/>", "v".repeat(n));
    assert_eq!(errors(LOOSE, &attribute(MIB)), [""; 0]);
    assert!(stops(LOOSE, &attribute(MIB + 1)));

    // Text the schema checks, also the white space between elements; `text` has no limit.
    let text = |c: &str, n| format!("<a>{}</a>", c.repeat(n));
    let typed = "start = element a { xsd:string }";
    assert_eq!(errors(typed, &text("v", MIB)), [""; 0]);
    assert!(stops(typed, &text("v", MIB + 1)));
    let children = "start = element a { element b { empty }* }";
    assert!(stops(children, &text(" ", MIB + 1)));
    let free = "start = element a { text }";
    assert_eq!(errors(free, &text("v", 3 * MIB)), [""; 0]);

    let attributes = |n| (0..n).map(|i| format!(" x{i}=''")).collect::<String>();
    assert_eq!(errors(LOOSE, &format!("<a{}/>", attributes(256))), [""; 0]);
    assert!(stops(LOOSE, &format!("<a{}/>", attributes(257))));
    assert!(stops(LOOSE, &format!("<a><{}/></a>", "n".repeat(1001))));
}

/// The caller has to take the byte order mark off, of the document and of an `.rnc`.
#[test]
fn a_byte_order_mark_is_an_error() {
    assert!(stops(LOOSE, "\u{feff}<a/>"));
    let bom = compile(&[("s.rnc", "\u{feff}start = element a { empty }")]);
    assert!(matches!(bom, Err(RelaxError::StartRuleNotDefined { .. })));
}

#[test]
fn an_unknown_datatype_library_is_an_error_that_names_it_if_it_is_used() {
    let rng = |body: &str| {
        format!(
            "<element name='a' xmlns='http://relaxng.org/ns/structure/1.0' \
             datatypeLibrary='http://example.com/types'>{body}</element>"
        )
    };
    let rnc = "datatypes t = \"http://example.com/types\"\nstart = element a { t:x }";
    for file in [
        ("s.rng", rng("<data type='x'/>")),
        ("s.rnc", rnc.to_string()),
    ] {
        let Err(RelaxError::DatatypeError(Errors::UnsupportedDatatypeLibrary {
            namespace, ..
        })) = compile(&[(file.0, &file.1)])
        else {
            panic!("{}", file.0);
        };
        assert_eq!(namespace, "http://example.com/types");
    }
    assert!(compile(&[("s.rng", &rng("<text/>"))]).is_ok());
}

/// A fixed value (`xsd:int "3"`) can have few of the XML Schema types.
#[test]
fn most_xsd_types_are_refused_for_a_fixed_value() {
    let value = |t: &str, v: &str| {
        compile(&[("s.rnc", &format!("start = element a {{ xsd:{t} \"{v}\" }}"))]).is_ok()
    };
    for t in ["string", "token", "Name", "QName"] {
        assert!(value(t, "en"), "{t}");
    }
    for (t, v) in [("NMTOKEN", "en"), ("NCName", "en"), ("int", "3")] {
        assert!(!value(t, v), "{t}");
        let any = format!("start = element a {{ xsd:{t} }}");
        assert!(compile(&[("s.rnc", &any)]).is_ok(), "{t} without a value");
    }
}

/// Valid RELAX NG that the crate does not finish: the caller needs `catch_unwind`.
#[test]
fn some_valid_schemas_panic() {
    let included = ("i.rnc", "start = a\na = element a { empty }");
    let div = "include \"i.rnc\" { div { a = element b { empty } } }";
    assert!(panics(&[("s.rnc", div), included]));
    let plain = "include \"i.rnc\" { a = element b { empty } }";
    assert!(!panics(&[("s.rnc", plain), included]));

    let external = "namespace x = \"urn:x\"\nstart = external \"i.rnc\" inherit = x";
    assert!(panics(&[
        ("s.rnc", external),
        ("i.rnc", "element a { empty }")
    ]));
    let inherit = "default namespace = inherit\nstart = element a { empty }";
    assert!(panics(&[("s.rnc", inherit)]));
}

/// Every file comes from us, so nothing is read from the network. An address is asked for
/// as a path below the schema's folder: the loader has to find it again (RNG-2).
#[test]
fn it_asks_for_every_file() {
    let files = memory(&[(
        "dir/s.rnc",
        "start = external \"https://example.com/x/y.rnc\"",
    )]);
    let asked = files.asked.clone();
    let result = Compiler::new(files, Syntax::Auto).compile(Path::new("dir/s.rnc"));
    assert!(matches!(result, Err(RelaxError::IncludeError(..))));
    let asked = asked.borrow();
    assert_eq!(asked.len(), 2);
    assert_eq!(
        asked[1],
        Path::new("dir").join("https://example.com/x/y.rnc")
    );
}
