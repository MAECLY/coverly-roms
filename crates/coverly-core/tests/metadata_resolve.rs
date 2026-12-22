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

mod resolution {
    use coverly_core::metadata::resolve::{pick_description, pick_release, priority};
    use coverly_core::metadata::{
        resolve, FieldId, FieldRow, FieldValue, PartialDate, ResolvePrefs, SourceId,
    };

    fn prefs(lang: &str, regions: &[&str]) -> ResolvePrefs {
        ResolvePrefs {
            ui_lang: lang.into(),
            regions: regions.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn list(items: &[&str]) -> FieldValue {
        FieldValue::List {
            items: items.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn text(s: &str) -> FieldValue {
        FieldValue::Text { text: s.into() }
    }

    fn row(field: FieldId, q: &str, source: SourceId, v: FieldValue) -> FieldRow {
        FieldRow::new(field, q, source, v, 100)
    }

    #[test]
    fn user_row_wins_over_every_source() {
        let rows = vec![
            row(
                FieldId::Developer,
                "",
                SourceId::Gametdb,
                list(&["Retro Studios"]),
            ),
            row(FieldId::Developer, "", SourceId::User, list(&["Retro"])),
        ];
        let out = resolve(&rows, &[], &prefs("es", &[]));
        let dev = out.iter().find(|f| f.field == FieldId::Developer).unwrap();
        assert_eq!(dev.value, Some(list(&["Retro"])));
        assert_eq!(dev.origin, Some(SourceId::User));
        assert!(dev.edited);
        assert_eq!(
            dev.alternatives,
            vec![(SourceId::Gametdb, list(&["Retro Studios"]))]
        );
    }

    #[test]
    fn user_null_is_empty_by_choice() {
        let rows = vec![
            row(
                FieldId::Publisher,
                "",
                SourceId::Gametdb,
                list(&["Nintendo"]),
            ),
            FieldRow {
                field: FieldId::Publisher,
                qualifier: String::new(),
                source: SourceId::User,
                value: None,
                fetched_at: 5,
            },
        ];
        let out = resolve(&rows, &[], &prefs("es", &[]));
        let p = out.iter().find(|f| f.field == FieldId::Publisher).unwrap();
        assert_eq!(p.value, None);
        assert_eq!(p.origin, Some(SourceId::User));
        assert!(p.edited);
        assert_eq!(p.fetched_at, Some(5));
    }

    #[test]
    fn source_order_follows_spec() {
        assert_eq!(
            priority(FieldId::Developer),
            &[
                SourceId::Gametdb,
                SourceId::Libretro,
                SourceId::Screenscraper,
                SourceId::Titledb,
                SourceId::Wikidata,
                SourceId::X360db,
                SourceId::Igdb
            ]
        );
        assert_eq!(priority(FieldId::Title)[0], SourceId::Nointro);
        assert_eq!(
            priority(FieldId::Rating),
            &[SourceId::Screenscraper, SourceId::Igdb]
        );
        assert!(priority(FieldId::SortTitle).is_empty());
    }

    #[test]
    fn priority_picks_first_source_with_a_value() {
        let rows = vec![
            row(FieldId::Genres, "", SourceId::Gametdb, list(&["Action"])),
            row(FieldId::Genres, "", SourceId::Libretro, list(&["Shooter"])),
        ];
        let out = resolve(&rows, &[], &prefs("en", &[]));
        let g = out.iter().find(|f| f.field == FieldId::Genres).unwrap();
        assert_eq!(g.origin, Some(SourceId::Libretro));
        assert!(!g.edited);
        assert_eq!(g.fetched_at, Some(100));
    }

    #[test]
    fn live_igdb_value_fills_only_gaps_and_is_marked_live() {
        let live = vec![row(
            FieldId::Genres,
            "",
            SourceId::Igdb,
            list(&["Adventure"]),
        )];
        let out = resolve(&[], &live, &prefs("en", &[]));
        let g = out.iter().find(|f| f.field == FieldId::Genres).unwrap();
        assert_eq!(g.origin, Some(SourceId::Igdb));
        assert!(g.live);

        let rows = vec![row(
            FieldId::Genres,
            "",
            SourceId::Libretro,
            list(&["Shooter"]),
        )];
        let out = resolve(&rows, &live, &prefs("en", &[]));
        let g = out.iter().find(|f| f.field == FieldId::Genres).unwrap();
        assert_eq!(g.origin, Some(SourceId::Libretro));
        assert!(!g.live);
        assert_eq!(g.alternatives, vec![(SourceId::Igdb, list(&["Adventure"]))]);
    }

    #[test]
    fn description_prefers_ui_language_then_english() {
        let rows = vec![
            row(
                FieldId::Description,
                "es",
                SourceId::Screenscraper,
                text("Hola"),
            ),
            row(FieldId::Description, "en", SourceId::Gametdb, text("Hello")),
        ];
        let out = resolve(&rows, &[], &prefs("es", &[]));
        assert_eq!(
            pick_description(&out, &prefs("es", &[])).as_deref(),
            Some("es")
        );
        assert_eq!(
            pick_description(&out, &prefs("fr", &[])).as_deref(),
            Some("en")
        );
        let only_ja = vec![row(
            FieldId::Description,
            "ja",
            SourceId::Screenscraper,
            text("こんにちは"),
        )];
        let out = resolve(&only_ja, &[], &prefs("es", &[]));
        assert_eq!(
            pick_description(&out, &prefs("es", &[])).as_deref(),
            Some("ja")
        );
        assert_eq!(pick_description(&[], &prefs("es", &[])), None);
    }

    #[test]
    fn release_prefers_user_regions() {
        let d = |s: &str| FieldValue::Date {
            date: PartialDate::parse(s).unwrap(),
        };
        let rows = vec![
            row(
                FieldId::ReleaseDate,
                "us",
                SourceId::Screenscraper,
                d("2002-11-17"),
            ),
            row(
                FieldId::ReleaseDate,
                "eu",
                SourceId::Screenscraper,
                d("2003-04-03"),
            ),
            row(
                FieldId::ReleaseDate,
                "jp",
                SourceId::Screenscraper,
                d("2003-02-28"),
            ),
        ];
        let out = resolve(&rows, &[], &prefs("es", &["eu", "us"]));
        assert_eq!(
            pick_release(&out, &prefs("es", &["eu", "us"])).as_deref(),
            Some("eu")
        );
        assert_eq!(pick_release(&out, &prefs("es", &[])).as_deref(), Some("us"));
    }

    #[test]
    fn sheet_uses_the_persons_region_order() {
        use coverly_core::identify::names::Region;
        use coverly_core::matching::{parse_region_order, region_codes};
        use coverly_core::sources::screenscraper::parse_sheet;
        let answer = serde_json::json!({
            "id": "7",
            "noms": [
                { "region": "us", "text": "Test Game" },
                { "region": "jp", "text": "Tesuto Gemu" },
            ],
            "dates": [
                { "region": "us", "text": "2003-02-01" },
                { "region": "eu", "text": "2003-05-01" },
                { "region": "jp", "text": "2002-12-20" },
            ],
        });
        let sheet = parse_sheet(&answer).unwrap();
        let shown = |order: &str, rom: &[Region]| {
            let regions = region_codes(&parse_region_order(order).unwrap(), rom);
            let (rows, _) = sheet.rows(0, &regions);
            let p = ResolvePrefs {
                regions,
                ..ResolvePrefs::default()
            };
            let out = resolve(&rows, &[], &p);
            let of = |f| out.iter().find(|r| r.field == f).unwrap();
            let Some(FieldValue::Text { text }) = &of(FieldId::Title).value else {
                panic!("no title");
            };
            (text.clone(), of(FieldId::ReleaseDate).qualifier.clone())
        };
        let japan = ("Tesuto Gemu".to_string(), "jp".to_string());
        let usa = ("Test Game".to_string(), "us".to_string());
        assert_eq!(shown("jp,usa,eu", &[]), japan);
        assert_eq!(shown("usa,eu,jp", &[]), usa);
        // The game's own region goes first where the order says so.
        assert_eq!(shown("rom,usa,eu,jp", &[Region::Japan]), japan);
        assert_eq!(shown("usa,rom,jp", &[Region::Japan]), usa);
        assert_eq!(shown("", &[]), usa, "no order: world, then USA");
    }

    #[test]
    fn a_date_of_the_person_goes_first() {
        let d = |s: &str| FieldValue::Date {
            date: PartialDate::parse(s).unwrap(),
        };
        let rows = vec![
            row(
                FieldId::ReleaseDate,
                "us",
                SourceId::Screenscraper,
                d("2003"),
            ),
            row(FieldId::ReleaseDate, "jp", SourceId::User, d("2002")),
        ];
        let out = resolve(&rows, &[], &prefs("es", &["us"]));
        let first = out.iter().find(|f| f.field == FieldId::ReleaseDate);
        assert_eq!(first.unwrap().qualifier, "jp");
    }

    #[test]
    fn every_field_is_listed_even_when_empty() {
        let out = resolve(&[], &[], &prefs("es", &[]));
        assert_eq!(out.len(), FieldId::ALL.len());
        assert!(out.iter().all(|f| f.value.is_none() && f.origin.is_none()));
    }
}
