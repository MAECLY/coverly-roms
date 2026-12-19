//! The game sheet's field model (tanda B spec §6.1, §6.4) and the
//! resolution of each field by source priority (§6.3, B1, B2).

use coverly_core::metadata::{validate, FieldId, FieldValue, GameIdKind, PartialDate};

#[test]
fn partial_date_parses_and_prints() {
    assert_eq!(
        PartialDate::parse("2002-11-17").unwrap().to_string(),
        "2002-11-17"
    );
    assert_eq!(
        PartialDate::parse("2002-11").unwrap().to_string(),
        "2002-11"
    );
    assert_eq!(PartialDate::parse("2002").unwrap().to_string(), "2002");
    assert!(PartialDate::parse("2002-13").is_none());
    assert!(PartialDate::parse("2002-02-30").is_none());
    assert!(PartialDate::parse("0003").is_none()); // 1970..=2100 only
    assert!(PartialDate::parse("２００２").is_none()); // never slices bytes
    assert!(PartialDate::parse("2002-1-").is_none());
    assert!(PartialDate::parse("").is_none());
}

#[test]
fn validate_bounds_each_field() {
    assert!(validate(FieldId::Players, "", FieldValue::Players { min: 0, max: 4 }).is_err());
    assert!(validate(FieldId::Players, "", FieldValue::Players { min: 2, max: 1 }).is_err());
    assert!(validate(
        FieldId::Players,
        "",
        FieldValue::Players { min: 1, max: 65 }
    )
    .is_err());
    assert!(validate(FieldId::Rating, "", FieldValue::Score { score: 101 }).is_err());
    assert!(validate(
        FieldId::Title,
        "",
        FieldValue::Text {
            text: "a".repeat(257)
        }
    )
    .is_err());
    assert!(validate(
        FieldId::Developer,
        "",
        FieldValue::List {
            items: (0..9).map(|i| format!("Studio {i}")).collect()
        }
    )
    .is_err());
    let v = validate(
        FieldId::Title,
        "",
        FieldValue::Text {
            text: "  Metroid\u{7}  ".into(),
        },
    )
    .unwrap();
    assert_eq!(
        v,
        FieldValue::Text {
            text: "Metroid".into()
        }
    );
    assert!(validate(
        FieldId::AgeRating,
        "nope",
        FieldValue::Text { text: "T".into() }
    )
    .is_err());
    assert!(validate(
        FieldId::AgeRating,
        "esrb",
        FieldValue::Text { text: "T".into() }
    )
    .is_ok());
    assert!(validate(
        FieldId::Description,
        "es",
        FieldValue::Text {
            text: "x".repeat(8000)
        }
    )
    .is_ok());
    assert!(validate(
        FieldId::Description,
        "ES",
        FieldValue::Text {
            text: "hola".into()
        }
    )
    .is_err());
    // A value of the wrong kind for the field.
    assert!(validate(FieldId::Developer, "", FieldValue::Score { score: 3 }).is_err());
    // A qualifier on a field that has none.
    assert!(validate(FieldId::Title, "en", FieldValue::Text { text: "x".into() }).is_err());
    // Lists drop empty and repeated items; an empty list is refused.
    assert_eq!(
        validate(
            FieldId::Genres,
            "",
            FieldValue::List {
                items: vec!["Action".into(), " ".into(), "Action".into(), "RPG".into()]
            }
        )
        .unwrap(),
        FieldValue::List {
            items: vec!["Action".into(), "RPG".into()]
        }
    );
    assert!(validate(FieldId::Genres, "", FieldValue::List { items: vec![] }).is_err());
    assert!(validate(
        FieldId::ReleaseDate,
        "eu",
        FieldValue::Date {
            date: PartialDate::parse("2002-11").unwrap()
        }
    )
    .is_ok());
    assert!(validate(
        FieldId::ReleaseDate,
        "europe",
        FieldValue::Date {
            date: PartialDate::parse("2002").unwrap()
        }
    )
    .is_err());
}

#[test]
fn field_values_have_a_stable_wire_shape() {
    let v = FieldValue::Date {
        date: PartialDate::parse("2002-11-17").unwrap(),
    };
    assert_eq!(
        serde_json::to_string(&v).unwrap(),
        r#"{"kind":"date","date":"2002-11-17"}"#
    );
    let back: FieldValue = serde_json::from_str(r#"{"kind":"players","min":1,"max":4}"#).unwrap();
    assert_eq!(back, FieldValue::Players { min: 1, max: 4 });
    assert!(serde_json::from_str::<FieldValue>(r#"{"kind":"date","date":"2002-13"}"#).is_err());
    assert_eq!(FieldId::parse("release-date"), Some(FieldId::ReleaseDate));
    assert_eq!(FieldId::SortTitle.as_str(), "sort-title");
    assert_eq!(FieldId::ALL.len(), 13);
}

#[test]
fn ext_id_kinds_validate() {
    assert_eq!(GameIdKind::Wikidata.validate(" q42 "), Some("Q42".into()));
    assert_eq!(GameIdKind::Wikidata.validate("42"), None);
    assert_eq!(GameIdKind::Igdb.validate("12a"), None);
    assert_eq!(GameIdKind::Igdb.validate("1942"), Some("1942".into()));
    assert_eq!(GameIdKind::Steam.validate("1234567890123"), None); // > 12 digits
    assert_eq!(GameIdKind::Steam.validate("٣٤"), None); // non-ASCII digits
    assert_eq!(
        GameIdKind::Store.validate("9nblggh4r315"),
        Some("9NBLGGH4R315".into())
    );
    assert_eq!(GameIdKind::Store.validate("9nblggh4r31"), None);
    assert_eq!(
        GameIdKind::parse("retroachievements"),
        Some(GameIdKind::Retroachievements)
    );
    assert_eq!(GameIdKind::ALL.len(), 7);
}
