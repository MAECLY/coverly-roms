//! GameTDB's own lists: what is read, and what a hostile file gets.

use std::io::{Cursor, Write};

use coverly_core::metadata::gametdb_xml::{reduce_zip, GametdbError, GametdbGame, GametdbLimits};
use zip::write::SimpleFileOptions;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/gametdb")
            .join(name),
    )
    .unwrap()
}

fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in entries {
        z.start_file(*name, SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn read(bytes: Vec<u8>) -> Result<Vec<GametdbGame>, GametdbError> {
    let mut out = Vec::new();
    reduce_zip(Cursor::new(bytes), &GametdbLimits::default(), &mut |g| {
        out.push(g);
        Ok(())
    })?;
    Ok(out)
}

fn read_xml(text: &str) -> Result<Vec<GametdbGame>, GametdbError> {
    read(zip_of(&[("list.xml", text)]))
}

fn date(g: &GametdbGame) -> Option<String> {
    g.date.map(|d| d.to_string())
}

#[test]
fn reads_names_dates_and_people() {
    let games = read_xml(&fixture("wii.xml")).unwrap();
    assert_eq!(games.len(), 3);
    let g = &games[0];
    assert_eq!(g.id, "RTKE01");
    assert_eq!(
        g.names,
        [
            ("EN".to_string(), "Test Karts & Friends".to_string()),
            ("FR".to_string(), "Karts d'essai".to_string())
        ]
    );
    assert_eq!(g.developer.as_deref(), Some("Sample Works"));
    assert_eq!(g.publisher.as_deref(), Some("Example Games"));
    assert_eq!(date(g).as_deref(), Some("2008-04-27"));
    assert_eq!(g.genres, ["racing", "party"]);
    assert_eq!(g.players, Some(4), "players at one console, not online");
    assert_eq!(g.rating, Some(("ESRB".into(), "E".into())));
    assert_eq!(g.languages, ["EN", "FR"]);
    assert_eq!(g.region.as_deref(), Some("NTSC-U"));
    assert_eq!(games[2].names[0].1, "テストの庭");
    for (file, id) in [("3ds.xml", "ATPE"), ("ps3.xml", "BLUS99901")] {
        assert_eq!(read_xml(&fixture(file)).unwrap()[0].id, id);
    }
}

#[test]
fn partial_date_keeps_its_precision() {
    let games = read_xml(&fixture("wii.xml")).unwrap();
    assert_eq!(date(&games[1]).as_deref(), Some("2008"));
    assert_eq!(date(&games[2]).as_deref(), Some("2003-11"));
}

#[test]
fn internal_subset_is_refused() {
    let bomb = r#"<!DOCTYPE datafile [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]><datafile><game><id>&b;</id></game></datafile>"#;
    assert!(matches!(read_xml(bomb), Err(GametdbError::Doctype)));
    let external = r#"<!DOCTYPE datafile SYSTEM "file:///etc/passwd"><datafile/>"#;
    assert!(matches!(read_xml(external), Err(GametdbError::Doctype)));
}

#[test]
fn custom_entity_is_refused() {
    let x = "<datafile><game><id>RTKE01</id><developer>&who;</developer></game></datafile>";
    assert!(matches!(read_xml(x), Err(GametdbError::Doctype)));
    let attr =
        r#"<datafile><game><id>RTKE01</id><rating type="&who;" value="E"/></game></datafile>"#;
    assert!(matches!(read_xml(attr), Err(GametdbError::Xml(_))));
}

#[test]
fn ratio_over_100_is_refused() {
    let line = "<x></x>".repeat(2_000_000);
    let bytes = zip_of(&[("list.xml", &format!("<datafile>{line}</datafile>"))]);
    assert!(bytes.len() * 100 < line.len());
    assert!(matches!(
        read(bytes),
        Err(GametdbError::TooLarge("unpacked size"))
    ));
}

#[test]
fn two_xml_entries_are_refused() {
    let bytes = zip_of(&[("a.xml", "<datafile/>"), ("b.XML", "<datafile/>")]);
    assert!(matches!(read(bytes), Err(GametdbError::NotOneXml)));
    let none = zip_of(&[("a.txt", "hello")]);
    assert!(matches!(read(none), Err(GametdbError::NotOneXml)));
}

#[test]
fn entry_name_with_dotdot_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let up = format!("../../..{}/evil.xml", dir.path().display());
    let bytes = zip_of(&[(up.as_str(), &fixture("ps3.xml"))]);
    assert_eq!(read(bytes).unwrap().len(), 1);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn depth_17_is_refused() {
    let nest = |n: usize| {
        let inner = "<a>".repeat(n) + &"</a>".repeat(n);
        format!("<datafile>{inner}</datafile>")
    };
    assert!(read_xml(&nest(15)).is_ok());
    assert!(matches!(
        read_xml(&nest(16)),
        Err(GametdbError::TooLarge("depth"))
    ));
}

#[test]
fn truncated_zip_is_an_error() {
    let mut bytes = zip_of(&[("list.xml", &fixture("wii.xml"))]);
    bytes.truncate(bytes.len() / 2);
    assert!(read(bytes).is_err());
    assert!(matches!(
        read_xml("<datafile><game><id>RTKE01</id>"),
        Err(GametdbError::Xml(_))
    ));
    assert!(read(b"<html>not found</html>".to_vec()).is_err());
}

#[test]
fn multibyte_text_at_the_cap_does_not_panic() {
    let title = "é".repeat(300);
    let x = format!(
        "<datafile><game><id>RTKE01</id><locale lang=\"EN\"><title>a{title}</title></locale></game></datafile>"
    );
    let games = read_xml(&x).unwrap();
    assert_eq!(games[0].names[0].1.chars().count(), 256);
    let long = format!(
        "<datafile><game><id>RTKE01</id><developer>{}</developer></game></datafile>",
        "é".repeat(40_000)
    );
    assert!(matches!(
        read_xml(&long),
        Err(GametdbError::TooLarge("one text"))
    ));
}

#[test]
fn an_id_that_is_not_letters_and_digits_is_left_out() {
    let x = "<datafile><game><id>../../x</id></game><game><id>RTKE01</id></game></datafile>";
    let ids: Vec<String> = read_xml(x).unwrap().into_iter().map(|g| g.id).collect();
    assert_eq!(ids, ["RTKE01"]);
}

#[test]
fn a_long_token_made_of_angle_brackets_is_refused() {
    let many = "<".repeat(200_000);
    for inside in [
        format!("<!--{many}-->"),
        format!("<developer><![CDATA[{many}]]></developer>"),
        format!("<rating type=\"{many}\" value=\"E\"/>"),
    ] {
        let x = format!("<datafile><game><id>RTKE01</id>{inside}</game></datafile>");
        assert!(
            matches!(read_xml(&x), Err(GametdbError::TooLarge("one text"))),
            "{}…",
            inside.chars().take(20).collect::<String>()
        );
    }
    // Short ones of the same kinds are read.
    let x = "<datafile><game><id>RTKE01</id><!-- a < b --><developer><![CDATA[<]]></developer></game></datafile>";
    assert_eq!(read_xml(x).unwrap().len(), 1);
}
