//! `xml-atlas-cli validate` checks a file against an XML Schema (XSD-10).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SCHEMA: &str = "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\r\n\
    <xs:element name=\"Bestellung\"><xs:complexType><xs:sequence>\r\n\
    <xs:element name=\"Menge\" type=\"xs:positiveInteger\"/>\r\n\
    </xs:sequence></xs:complexType></xs:element>\r\n</xs:schema>\r\n";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xml-atlas-cli-validate-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("bestellung.xsd"), SCHEMA).unwrap();
    dir
}

fn document(dir: &Path, name: &str, location: &str, menge: &str) -> PathBuf {
    let file = dir.join(name);
    let named = if location.is_empty() {
        String::new()
    } else {
        format!(
            " xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
             xsi:noNamespaceSchemaLocation=\"{location}\""
        )
    };
    std::fs::write(
        &file,
        format!("\u{feff}<Bestellung{named}>\r\n  <Menge>{menge}</Menge>\r\n</Bestellung>\r\n"),
    )
    .unwrap();
    file
}

fn validate(dir: &Path, args: &[&Path]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
        .env("XML_ATLAS_SETTINGS", dir.join("config/settings.toml"))
        .arg("validate")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_valid_file_exits_with_0() {
    let dir = folder("valid");
    let file = document(&dir, "größe.xml", "bestellung.xsd", "3");
    let out = validate(&dir, &[&file]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.starts_with("valid against bestellung.xsd, in "),
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn errors_are_printed_with_their_line_and_column_and_exit_with_1() {
    let dir = folder("invalid");
    let file = document(&dir, "b.xml", "bestellung.xsd", "-3");
    let out = validate(&dir, &[&file]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(1), "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[0].starts_with(&format!("{}:2:3: Schema: ", file.display())),
        "{text}"
    );
    assert!(
        lines[1].starts_with("1 schema error against bestellung.xsd"),
        "{text}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_without_a_schema_exits_with_2_unless_one_is_given() {
    let dir = folder("none");
    let file = document(&dir, "b.xml", "", "x");
    let out = validate(&dir, &[&file]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8(out.stderr).unwrap().contains("--schema"));

    let out = Command::new(env!("CARGO_BIN_EXE_xml-atlas-cli"))
        .env("XML_ATLAS_SETTINGS", dir.join("config/settings.toml"))
        .arg("validate")
        .arg(&file)
        .arg("--schema")
        .arg(dir.join("bestellung.xsd"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_missing_schema_exits_with_2() {
    let dir = folder("missing");
    let file = document(&dir, "b.xml", "fehlt.xsd", "3");
    let out = validate(&dir, &[&file]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(2), "{text}");
    assert!(text.contains(":1:68: Schema fehlt.xsd not found"), "{text}");
    std::fs::remove_dir_all(&dir).unwrap();
}
