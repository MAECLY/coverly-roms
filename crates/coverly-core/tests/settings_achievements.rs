//! RetroAchievements settings, account keys and registry entry (tanda D
//! spec T3, T12, §6.3).

use coverly_core::credentials::CredentialKey;
use coverly_core::integrations::{self, Status, TestKind};
use coverly_core::settings::{DedupeSettings, KeepRule, RuleToggle, Settings};

#[test]
fn account_names_fixed() {
    let names: Vec<&str> = CredentialKey::ALL.iter().map(|k| k.account()).collect();
    assert_eq!(
        names,
        [
            "steamgriddb-api-key",
            "screenscraper-user",
            "screenscraper-password",
            "igdb-client-id",
            "igdb-client-secret",
            "retroachievements-user",
            "retroachievements-api-key",
        ]
    );
    assert_eq!(
        CredentialKey::parse("retroachievements-user"),
        Some(CredentialKey::RetroachievementsUser)
    );
}

#[test]
fn registry_ra_is_working_with_credit() {
    let ra = integrations::all()
        .iter()
        .find(|e| e.id == "retroachievements")
        .unwrap();
    assert_eq!(ra.status, Status::Working);
    assert_eq!(ra.test, Some(TestKind::Retroachievements));
    assert_eq!(ra.credits, ["retroachievements"]);
    assert_eq!(
        ra.fields.iter().map(|f| f.key).collect::<Vec<_>>(),
        [
            CredentialKey::RetroachievementsUser,
            CredentialKey::RetroachievementsApiKey
        ]
    );
    let mut s = Settings::default();
    assert!(!ra.enabled(&s), "off until turned on");
    s.sources.achievements.retroachievements = true;
    assert!(ra.enabled(&s));
}

#[test]
fn old_settings_file_reads_with_achievements_off() {
    let s: Settings = serde_json::from_str("{}").unwrap();
    assert!(!s.sources.achievements.retroachievements);
    assert!(s.sources.achievements.show_badges);
    let s: Settings = serde_json::from_str(r#"{"sources": {"metadata": {"igdb": true}}}"#).unwrap();
    assert!(!s.sources.achievements.retroachievements);
    assert!(s.sources.achievements.show_badges);
}

#[test]
fn normalise_appends_ra_rule_off_and_others_on() {
    let default = DedupeSettings::default();
    let ra = default
        .keep_rules
        .iter()
        .find(|t| t.rule == KeepRule::RaCompatible)
        .unwrap();
    assert!(!ra.on, "off by default");
    // A file written before tanda D lists the ten old rules only.
    let old: Vec<RuleToggle> = KeepRule::ALL
        .iter()
        .filter(|r| **r != KeepRule::RaCompatible && **r != KeepRule::Cover)
        .map(|r| RuleToggle {
            rule: *r,
            on: false,
        })
        .collect();
    let mut s = Settings::default();
    s.dedupe.keep_rules = old;
    s.normalise();
    let find = |r| s.dedupe.keep_rules.iter().find(|t| t.rule == r).unwrap().on;
    assert!(!find(KeepRule::RaCompatible), "appended off");
    assert!(find(KeepRule::Cover), "other missing rules appended on");
    assert_eq!(s.dedupe.keep_rules.len(), KeepRule::ALL.len());
}
