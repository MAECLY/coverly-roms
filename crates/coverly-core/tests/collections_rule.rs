//! Smart collection rules (tanda 3.3 spec K3–K5, §6.3), checked against
//! the conformance fixture the webview's evaluator also runs (K4).

use std::collections::BTreeMap;

use coverly_core::library::collections::{CollectionError, Eval, Rule, Subject};
use serde_json::Value;

const FIXTURE: &str = include_str!("fixtures/collections/rule-cases.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).unwrap()
}

fn subjects(doc: &Value) -> BTreeMap<String, Subject> {
    serde_json::from_value(doc["subjects"].clone()).unwrap()
}

fn ids(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect();
    out.sort();
    out
}

#[test]
fn shared_fixture_cases() {
    let doc = fixture();
    let subjects = subjects(&doc);
    let cases = doc["cases"].as_array().unwrap();
    assert!(cases.len() >= 20);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let rule = Rule::from_value(&case["rule"]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut matched = Vec::new();
        let mut unknown = Vec::new();
        for (id, s) in &subjects {
            match rule.eval(s) {
                Eval::Match => matched.push(id.clone()),
                Eval::Unknown => unknown.push(id.clone()),
                Eval::NoMatch => {}
            }
        }
        assert_eq!(matched, ids(&case["match"]), "{name}: match");
        assert_eq!(unknown, ids(&case["unknown"]), "{name}: unknown");
    }
}

#[test]
fn shared_fixture_invalid() {
    let doc = fixture();
    for case in doc["invalid"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let err = Rule::from_value(&case["rule"]).expect_err(name);
        assert!(
            matches!(err, CollectionError::BadRule(_)),
            "{name}: {err:?}"
        );
        assert_eq!(err.code(), case["error"].as_str().unwrap(), "{name}");
        // The same through the text parser.
        let text = case["rule"].to_string();
        assert!(Rule::parse(&text).is_err(), "{name}");
    }
}

#[test]
fn parse_roundtrip() {
    let json = r#"{"v":1,"all":[
        {"field":"system","in":["snes","gba"]},
        {"field":"region","in":["japan"],"not":true},
        {"field":"year","from":1990,"to":1999},
        {"field":"players","atLeast":2},
        {"field":"art","in":["missing-cover"]},
        {"field":"favorite","is":true}]}"#;
    let rule = Rule::parse(json).unwrap();
    let again = Rule::parse(&rule.to_json()).unwrap();
    assert_eq!(rule, again);
    assert!(rule.uses_art());
    assert!(rule.uses_facts());
    // `not: false` is the default and is left out when written.
    assert!(!rule.to_json().contains("\"not\":false"));
}

#[test]
fn genre_compares_nfc_case_insensitive() {
    let rule = Rule::parse("{\"v\":1,\"all\":[{\"field\":\"genre\",\"in\":[\"Accio\u{301}n\"]}]}")
        .unwrap();
    let s = Subject {
        system_id: "snes".into(),
        genres: vec!["acción".into()],
        location_id: "L".into(),
        ext: "sfc".into(),
        ..Subject::default()
    };
    assert_eq!(rule.eval(&s), Eval::Match);
}

#[test]
fn oversized_rule_text_is_refused() {
    let big = format!(
        "{{\"v\":1,\"all\":[{{\"field\":\"genre\",\"in\":[\"{}\"]}}]}}",
        "x".repeat(70_000)
    );
    assert!(matches!(
        Rule::parse(&big),
        Err(CollectionError::BadRule(_))
    ));
}

#[test]
fn tanda_c_fields_roundtrip_and_use_facts() {
    let json = r#"{"v":1,"all":[
        {"field":"tag","in":["t1"]},
        {"field":"variant","in":["hack","translation"],"not":true},
        {"field":"status","in":["played"]},
        {"field":"rating","atLeast":4},
        {"field":"played","withinDays":30}]}"#;
    let rule = Rule::parse(json).unwrap();
    assert_eq!(Rule::parse(&rule.to_json()).unwrap(), rule);
    assert!(rule.uses_facts());
    assert!(!rule.uses_art());
    // Tanda D adds `achievements` and `integrity`.
    assert_eq!(coverly_core::library::collections::RuleField::ALL.len(), 17);
}

#[test]
fn tanda_d_fields_roundtrip_and_use_facts() {
    let json = r#"{"v":1,"all":[
        {"field":"achievements","in":["pending"]},
        {"field":"integrity","in":["bad","missing"],"not":true}]}"#;
    let rule = Rule::parse(json).unwrap();
    assert_eq!(Rule::parse(&rule.to_json()).unwrap(), rule);
    assert!(rule.uses_facts());
    assert_eq!(rule.v, 1);
}
