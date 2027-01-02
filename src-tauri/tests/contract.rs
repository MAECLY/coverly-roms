//! The wire contract shared with `src/ipc/types.ts`: Rust must serialise
//! exactly `src/ipc/contract.sample.json`.

use coverly_core::credentials::CredentialKey;
use coverly_core::fill::search::{Answered, SearchOutcome, SearchSource, SearchSummary};
use coverly_core::identify::names::Region;
use coverly_core::identify::IdMethod;
use coverly_core::jobs::ItemErrorKind;
use coverly_core::matching::{PickReason, StrategyKind};
use coverly_core::plan::{Counts, Decision, PlanNote};
use coverly_core::profiles::Media;
use coverly_core::progress::{Ending, PauseKind, Phase, Tally};
use coverly_core::sources::{KeyCheck, MatchKind, SourceTrouble, TroubleKind, Votes};
use coverly_core::volumes::Volume;
use coverly_core::write::OverwritePolicy;
use coverly_roms_lib::error::IpcError;
use coverly_roms_lib::jobs::view::{
    ActionKind, CandidateView, CoversView, DecisionIn, EntriesUpdatedEvent, ExportFormat,
    FillRequest, GapView, HistoryLocationView, ItemFilter, ItemOutcomeView, JobHistoryView,
    JobItemView, JobLocationView, JobProgressEvent, JobProgressView, JobState, JobTotalsView,
    JobView, OfflineView, OutcomeKind, PartStateView, PauseLocationView, PauseView, PendingOf,
    PlanSummaryView, SourceAnswerView, SystemCountsView, UndoView,
};
use coverly_roms_lib::library::identify::IdentityView;
use coverly_roms_lib::library::images::{LibraryImage, RemovedImage};
use coverly_roms_lib::library::misplaced::{
    ArtPlacesView, CoversProgressEvent, MisplacedView, MovedCoversView,
};
use coverly_roms_lib::library::refresh::EntryArtUpdate;
use coverly_roms_lib::library::view::{
    ArtMark, ArtMarks, ChildView, DemoView, EntryView, FolderCountsView, GameContent,
    LibrarySettingsView, LibraryView, NewerView, ProfileView, RecentView, ScanProgressEvent,
    SystemView, WarningView,
};
use coverly_roms_lib::sources::SourceInfoView;
use coverly_roms_lib::update::{
    UpdateCheckView, UpdateInstallView, UpdateOfferView, UpdateProgressEvent,
};
use serde_json::{json, Value};

/// Every ending, in declaration order.
const ALL_ENDINGS: [Ending; 9] = [
    Ending::Found,
    Ending::FoundPartly,
    Ending::Nothing,
    Ending::NotSearched,
    Ending::Filled,
    Ending::Replaced,
    Ending::NoArt,
    Ending::Failed,
    Ending::Kept,
];

/// Fails to compile when a new ending is added, so the list above (and the
/// TypeScript union) gets it too.
#[allow(dead_code)]
fn every_ending_is_listed(e: Ending) {
    match e {
        Ending::Found
        | Ending::FoundPartly
        | Ending::Nothing
        | Ending::NotSearched
        | Ending::Filled
        | Ending::Replaced
        | Ending::NoArt
        | Ending::Failed
        | Ending::Kept => {}
    }
}

/// Every item error kind, in declaration order.
const ALL_ITEM_ERROR_KINDS: [ItemErrorKind; 9] = [
    ItemErrorKind::NoArt,
    ItemErrorKind::Network,
    ItemErrorKind::Decode,
    ItemErrorKind::WriteDenied,
    ItemErrorKind::DiskFull,
    ItemErrorKind::NameInvalid,
    ItemErrorKind::OutsideRoot,
    ItemErrorKind::VolumeGone,
    ItemErrorKind::Io,
];

/// Fails to compile when a new kind is added, so the list above (and the
/// TypeScript union) gets it too.
#[allow(dead_code)]
fn every_item_error_kind_is_listed(k: ItemErrorKind) {
    match k {
        ItemErrorKind::NoArt
        | ItemErrorKind::Network
        | ItemErrorKind::Decode
        | ItemErrorKind::WriteDenied
        | ItemErrorKind::DiskFull
        | ItemErrorKind::NameInvalid
        | ItemErrorKind::OutsideRoot
        | ItemErrorKind::VolumeGone
        | ItemErrorKind::Io => {}
    }
}

#[test]
fn rust_serialises_the_shared_sample() {
    let view = LibraryView {
        generation: 3,
        root: "/Volumes/SD".into(),
        name: "SD".into(),
        profile: ProfileView {
            id: "anbernic-stock".into(),
            name: "Anbernic stock".into(),
            media: vec![Media::Cover],
            detected: true,
            evidence: vec!["anbernic/ folder".into()],
            fitted: false,
            gamelist: false,
        },
        systems: vec![SystemView {
            index: 0,
            folder: "SFC".into(),
            dir: "ROMS/SFC".into(),
            system_id: Some("snes".into()),
            name: "Super Nintendo".into(),
            roms: 1,
            location_dirs: None,
        }],
        entries: vec![EntryView {
            id: 0,
            system: 0,
            rel_path: "ROMS/SFC/Zelda (USA).sfc".into(),
            dir: "ROMS/SFC".into(),
            name: "Zelda (USA)".into(),
            ext: "sfc".into(),
            size: 1_048_576,
            mtime: 1_700_000_000,
            regions: vec![Region::Usa],
            art: ArtMarks::legacy(ArtMark::Present, ArtMark::Unsupported, ArtMark::Unsupported),
            location: 0,
            game_id: None,
            added: None,
            content: GameContent::default(),
        }],
        warnings: vec![WarningView {
            path: "/Volumes/SD/ROMS/BAD".into(),
            message: "permission denied".into(),
        }],
        scan_ms: 42,
        loose_files: 3,
        revision_defaults: [(
            "snes:star courier (usa)".to_string(),
            "ROMS/SFC/Star Courier (USA) (Rev 1).sfc".to_string(),
        )]
        .into(),
        library: None,
        locations: Vec::new(),
    };
    let actual = json!({
        "library_view": view,
        "scan_progress": ScanProgressEvent { generation: 3, done: 1, total: 2, folder: "SFC".into(), roms: 1 },
        "recent": RecentView {
            path: "/Volumes/SD".into(),
            name: "SD".into(),
            profile_id: "anbernic-stock".into(),
            roms: 1,
            opened_at: 1_700_000_000,
            available: true,
        },
        "library_settings": LibrarySettingsView { ignored_dirs: vec!["bios".into()] },
        "identity": IdentityView {
            canonical: Some("Legend of Zelda, The (USA)".into()),
            method: IdMethod::Hash,
            confidence: 1.0,
            title: "Legend of Zelda, The".into(),
            regions: vec![Region::Usa],
            offline: false,
        },
        "job_view": JobView {
            id: 4,
            generation: 3,
            state: JobState::Paused,
            progress: Some(JobProgressView { phase: Phase::Apply, done: 2, total: 5, label: "Zelda (USA)".into(), asking: None }),
            paused: Some(PauseView {
                phase: Phase::Apply,
                kind: PauseKind::Volume,
                detail: "the location's drive was disconnected: /Volumes/TinyExt/Arcade".into(),
                location: Some(PauseLocationView { id: "loc-tiny".into(), label: "TinyExt".into() }),
            }),
            plan: Some(PlanSummaryView {
                totals: Counts { auto: 3, review: 1, none: 1, not_searched: 1 },
                per_system: vec![SystemCountsView { folder: "SFC".into(), auto: 3, review: 1, none: 1, not_searched: 1 }],
                warnings: vec![],
                offline: vec![OfflineView { id: "loc-card".into(), label: "CARD".into(), entries: 12 }],
                troubles: vec![
                    SourceTrouble { source: "steamgriddb".into(), kind: TroubleKind::MissingKey },
                    SourceTrouble { source: "screenscraper".into(), kind: TroubleKind::NotInBuild },
                    SourceTrouble { source: "libretro".into(), kind: TroubleKind::NotResponding },
                ],
                search: SearchSummary {
                    outcome: SearchOutcome::Partial,
                    sources: vec![
                        SearchSource {
                            source: "libretro".into(),
                            answered: Answered::Some,
                            trouble: Some(TroubleKind::NotResponding),
                            asked_at: Some(1_792_130_640),
                        },
                        SearchSource {
                            source: "steamgriddb".into(),
                            answered: Answered::Nothing,
                            trouble: Some(TroubleKind::MissingKey),
                            asked_at: None,
                        },
                    ],
                    catalogues: vec!["gametdb".into()],
                    not_searched: 7,
                    not_offered: 2,
                },
            }),
            decided: 1,
            skipped: 0,
            ready: 1,
            journals: vec!["20261016T050401Z-1bfb-0000".into(), "20261016T050409Z-1bfc-0000".into()],
            locations: vec![
                JobLocationView { id: Some("loc-main".into()), label: "Macintosh HD".into(), state: PartStateView::Done },
                JobLocationView { id: Some("loc-tiny".into()), label: "TinyExt".into(), state: PartStateView::Paused },
            ],
            locations_written: vec!["loc-main".into()],
            result: Some(JobTotalsView {
                filled: 2,
                from: vec!["libretro".into(), "steamgriddb".into()],
                replaced: 1,
                not_searched: vec![GapView { sources: vec!["libretro".into(), "steamgriddb".into()], count: 5 }],
                not_searched_in: vec![GapView { sources: vec!["libretro".into()], count: 2 }],
                review: 1,
                failed: 1,
                no_art: 4,
                with_key: vec![GapView { sources: vec!["steamgriddb".into()], count: 3 }],
                not_offered: 2,
                skipped: 1,
                existing: 1,
                not_done: 6,
                covers: Some(CoversView { games: 9, filled: 2 }),
            }),
            error: None,
        },
        "job_item": JobItemView {
            index: 0,
            entry_id: Some(0),
            folder: "SFC".into(),
            name: "Zelda (USA)".into(),
            media: Media::Cover,
            action: ActionKind::Review,
            confidence: Some(0.5),
            note: Some(PlanNote::UnreleasedVariant),
            none_reason: None,
            candidates: vec![CandidateView {
                index: 0,
                source: "libretro".into(),
                name: "Zelda (USA) (Beta)".into(),
                regions: vec![Region::Usa],
                kind: MatchKind::TitleExact,
                score: 95,
                confidence: 0.5,
                votes: Some(Votes { up: 8, down: 1 }),
                origin: Some("game 5248 · grid 80211".into()),
                reason: Some(PickReason::Votes { score: 7, next: 2 }),
                has_thumb: false,
                style: None,
                size: None,
                animated: false,
                author: None,
                language: None,
                asset_id: None,
            }],
            replaces_existing: false,
            decision: Some(Decision::Pick { candidate: 0 }),
            outcome: Some(ItemOutcomeView {
                status: OutcomeKind::Failed,
                error: Some(ItemErrorKind::WriteDenied),
                message: Some("write denied".into()),
            }),
        },
        "source_answer": SourceAnswerView { source: "screenscraper".into(), answers: false, trouble: Some(TroubleKind::Exhausted), asked_at: 1_792_130_640 },
        "job_progress": JobProgressEvent { job: 4, phase: Phase::Gather, done: 1, total: 5, label: "Zelda (USA)".into(), asking: Some("libretro".into()),
            tally: Tally { found: 1, not_searched: 2, filled: 3, replaced: 4, no_art: 5, failed: 6 },
            landed: ALL_ENDINGS.to_vec(),
            troubles: vec![SourceTrouble { source: "libretro".into(), kind: TroubleKind::NotResponding }],
        },
        "entries_updated": EntriesUpdatedEvent {
            generation: 3,
            entries: vec![EntryArtUpdate {
                id: 0,
                art: ArtMarks::legacy(ArtMark::Present, ArtMark::Unsupported, ArtMark::Unsupported),
                addons: None,
            }],
        },
        "undo": UndoView { job: "20261016T050401Z-1bfb-0000".into(), removed: 2, restored: 1, kept: 0, entries: vec![] },
        "history_item": JobHistoryView {
            moved: None,
            reclaimed: None,
            device: None,
            job: "20261016T050401Z-1bfb-0000".into(),
            root: "/Volumes/SD".into(),
            created_at: "2026-10-16T05:04:01Z".into(),
            entries: 3,
            complete: true,
            undone: false,
            kind: coverly_core::write::JobKind::Fill,
            undoable: true,
            game: None,
            group: Some("20261016T050400Z-9f2a".into()),
            location: Some(HistoryLocationView { id: "loc-tiny".into(), label: "TinyExt".into() }),
        },
        "path_check": coverly_roms_lib::library_db::PathCheckView {
            found: 197,
            sampled: 200,
            accepted: true,
            old_path: "/Volumes/TinyExt/Arcade".into(),
            new_path: "/Volumes/TinyExt 1/Arcade".into(),
            same_volume: false,
            volume_label: Some("NO NAME".into()),
        },
        "structure_undo": coverly_roms_lib::library_db::StructureUndoView { removed: 2, kept: 1 },
        "error": IpcError::NotFound("/Volumes/SD".into()),
        "item_error_kinds": ALL_ITEM_ERROR_KINDS,
        "source_info": SourceInfoView { id: "steamgriddb".into(), built: true, needs: vec![CredentialKey::SteamgriddbApiKey], ready: false },
        "key_checks": [KeyCheck::Ok, KeyCheck::Invalid, KeyCheck::Missing, KeyCheck::Offline, KeyCheck::RateLimited, KeyCheck::Unavailable],
        "update_check_available": UpdateCheckView::Available {
            current: "0.1.0".into(),
            offer: UpdateOfferView { version: "0.2.0".into(), notes: Some("Faster scans.".into()), date: Some("2026-10-16T00:00:00Z".into()) },
        },
        "update_check_up_to_date": UpdateCheckView::UpToDate { current: "0.2.0".into(), latest: "0.2.0".into() },
        "update_check_skipped": UpdateCheckView::Skipped,
        "update_progress": UpdateProgressEvent { downloaded: 512, total: Some(1024) },
        "update_install": UpdateInstallView { restart_required: true },
        "volume": Volume { path: "/Volumes/SD".into(), name: "SD".into() },
        "art_marks_all": ArtMarks {
            cover_wide: Some(ArtMark::Present),
            cover_square: Some(ArtMark::Missing),
            background: Some(ArtMark::Missing),
            logo: Some(ArtMark::Kept),
            icon: Some(ArtMark::Present),
            marquee: Some(ArtMark::Missing),
            box_back: Some(ArtMark::Present),
            box_spine: Some(ArtMark::Missing),
            box_3d: Some(ArtMark::Present),
            physical: Some(ArtMark::Missing),
            bezel: Some(ArtMark::Kept),
            ..ArtMarks::legacy(ArtMark::Present, ArtMark::Missing, ArtMark::Unsupported)
        },
        "art_marks_legacy": ArtMarks::legacy(ArtMark::Present, ArtMark::Unsupported, ArtMark::Unsupported),
        "gallery_candidate": coverly_roms_lib::jobs::view::CandidateView {
            index: 3,
            source: "steamgriddb".into(),
            name: "Golden Sun".into(),
            regions: vec![],
            kind: MatchKind::TitleExact,
            score: 95,
            confidence: 0.5,
            votes: Some(Votes { up: 12, down: 0 }),
            origin: Some("game 5248 · grid 7001 · 800x310 custom".into()),
            reason: None,
            has_thumb: true,
            style: Some("custom".into()),
            size: Some((800, 310)),
            animated: true,
            author: Some("Pixel Smith".into()),
            language: Some("en".into()),
            asset_id: Some(7001),
        },
        "sgdb_game": coverly_roms_lib::state::SgdbGameView { id: 5248, name: "Golden Sun".into(), year: Some(2001), verified: true, current: true },
        "library_images": [
            LibraryImage {
                entry: 0,
                slot: Media::CoverWide,
                mine: true,
                before: false,
                source: Some("steamgriddb".into()),
                added_at: Some(1_766_100_200),
                width: Some(920),
                height: Some(430),
                bytes: Some(48_213),
                format: Some("png".into()),
            },
            LibraryImage { entry: 2, before: true, ..LibraryImage::default() },
        ],
        "removed_image": RemovedImage { entries: vec![], ticket: 3, in_jobs: true },
        "pick_reasons": [PickReason::Only, PickReason::Consensus { count: 3, next: 1 }, PickReason::SourceOrder { source: "libretro".into() }, PickReason::EmbeddedFirst, PickReason::Region { rom: true }, PickReason::User],
    });
    if std::env::var_os("COVERLY_PRINT_SAMPLE").is_some() {
        println!("{}", serde_json::to_string_pretty(&actual).unwrap());
    }
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    // The settings samples are checked by `settings_samples_match_rust`.
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(value, &expected[key.as_str()], "sample `{key}`");
    }
}

#[test]
fn rust_reads_the_shared_requests() {
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let one: FillRequest = serde_json::from_value(req["fill_request"].clone()).unwrap();
    assert_eq!(one.entry_ids, Some(vec![0, 2]));
    assert_eq!(one.strategy, StrategyKind::RomRegion);
    assert_eq!(one.overwrite, OverwritePolicy::Never);
    assert!(one.refresh_sources.is_empty(), "may be left out");
    assert!(one.pending.is_none());
    let all: FillRequest = serde_json::from_value(req["fill_request_all"].clone()).unwrap();
    assert_eq!(all.entry_ids, None);
    assert_eq!(all.media, vec![Media::Cover, Media::Title]);
    assert_eq!(all.overwrite, OverwritePolicy::Backup);
    assert_eq!(all.refresh_sources, vec!["libretro"]);
    assert_eq!(
        all.pending,
        Some(PendingOf {
            job: 4,
            sources: vec!["libretro".into()],
        })
    );
    let decisions: Vec<DecisionIn> = serde_json::from_value(req["decisions"].clone()).unwrap();
    assert_eq!(
        decisions,
        vec![
            DecisionIn {
                index: 0,
                decision: Decision::Accept
            },
            DecisionIn {
                index: 1,
                decision: Decision::Pick { candidate: 2 }
            },
            DecisionIn {
                index: 2,
                decision: Decision::Skip
            },
        ]
    );
    let slots: Vec<coverly_core::art::children::ChildMedia> =
        serde_json::from_value(req["child_media"].clone()).unwrap();
    assert_eq!(
        slots,
        [
            coverly_core::art::children::ChildMedia::Icon,
            coverly_core::art::children::ChildMedia::Banner
        ]
    );
    let filters: Vec<ItemFilter> = serde_json::from_value(req["item_filters"].clone()).unwrap();
    assert_eq!(filters.len(), 4);
    let formats: Vec<ExportFormat> = serde_json::from_value(req["export_formats"].clone()).unwrap();
    assert_eq!(formats, vec![ExportFormat::Csv, ExportFormat::Json]);
    let opts: coverly_roms_lib::state::CandidateOpts =
        serde_json::from_value(req["candidate_opts"].clone()).unwrap();
    assert_eq!((opts.page, opts.style.as_deref()), (Some(1), Some("white")));
    let by_id: coverly_roms_lib::state::SgdbGamePick =
        serde_json::from_value(req["sgdb_game_pick_id"].clone()).unwrap();
    assert_eq!(
        by_id,
        coverly_roms_lib::state::SgdbGamePick::Id { id: 5248 }
    );
    let by_steam: coverly_roms_lib::state::SgdbGamePick =
        serde_json::from_value(req["sgdb_game_pick_steam"].clone()).unwrap();
    assert_eq!(
        by_steam,
        coverly_roms_lib::state::SgdbGamePick::Steam {
            steam: "620".into()
        }
    );
    let media: Vec<Media> = serde_json::from_value(req["art_media"].clone()).unwrap();
    assert_eq!(media, Media::ALL);
}

/// The profile and keychain shapes added in M5 (Task 11 moves them into
/// the shared sample files).
#[test]
fn profile_views_and_keychain_errors_keep_their_wire_shape() {
    use coverly_core::profiles::custom::ProfileFile;
    use coverly_roms_lib::profiles::{ProfileInfoView, ProfilePreviewView};

    let onion = coverly_core::profiles::builtin_profiles()
        .into_iter()
        .find(|p| p.id == "onion")
        .unwrap();
    let view = serde_json::to_value(ProfileInfoView::of(&onion, true)).unwrap();
    assert_eq!(view["builtin"], json!(true));
    assert!(view["mirror_subdirs"].is_boolean());
    let back: ProfileFile = serde_json::from_value(view["profile"].clone()).unwrap();
    assert_eq!(back.id, "onion");
    let preview = ProfilePreviewView {
        paths: [("cover".to_string(), "Roms/GBA/Imgs/Zelda.png".to_string())].into(),
        errors: Vec::new(),
    };
    assert_eq!(
        serde_json::to_value(preview).unwrap(),
        json!({ "paths": { "cover": "Roms/GBA/Imgs/Zelda.png" }, "errors": [] })
    );
    assert_eq!(
        serde_json::to_value(IpcError::KeychainUnavailable).unwrap(),
        json!({ "code": "keychain-unavailable" })
    );
    assert_eq!(
        serde_json::to_value(IpcError::KeychainFailed("denied".into())).unwrap(),
        json!({ "code": "keychain-failed", "detail": "denied" })
    );
}

#[test]
fn settings_samples_match_rust() {
    use coverly_core::credentials::{CredentialKey, CredentialStore, MemoryStore};
    use coverly_core::profiles::custom::ProfileFile;
    use coverly_core::settings::{
        FieldError, FieldErrorCode, LoadNotice, LoadReport, Settings, RANGES,
    };
    use coverly_roms_lib::prefs::SettingsView;
    use coverly_roms_lib::profiles::ProfileInfoView;

    let sample: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    // Through the text form, as on the wire: `to_value` widens the f32
    // thresholds (0.9 → 0.8999999761581421) while `to_string` prints the
    // shortest f32 form ("0.9") that the UI receives.
    let wire: Value =
        serde_json::from_str(&serde_json::to_string(&Settings::default()).unwrap()).unwrap();
    assert_eq!(wire, sample["settings"]);
    assert_eq!(serde_json::to_value(RANGES).unwrap(), sample["ranges"]);
    let e = FieldError {
        field: "network.timeout_secs".into(),
        code: FieldErrorCode::Range,
        min: Some(5.0),
        max: Some(300.0),
    };
    assert_eq!(serde_json::to_value(e).unwrap(), sample["field_error"]);
    let report = LoadReport {
        notice: Some(LoadNotice::Fixed),
        backup: Some("/config/settings.json.bak-1".into()),
        fixed: vec!["network.timeout_secs".into()],
    };
    let found = coverly_core::archive::external::FoundTool {
        tool: coverly_core::archive::Tool::SevenZip,
        path: "/opt/homebrew/bin/7zz".into(),
        version: "24.08".into(),
        rar5: true,
    };
    let mut view =
        serde_json::to_value(SettingsView::new(Settings::default(), &report).with_tools(&[found]))
            .unwrap();
    let view = view.as_object_mut().unwrap();
    view.remove("settings");
    let tools = view.remove("external_tools_found").unwrap();
    assert_eq!(tools, sample["settings_external_tools_found"]);
    assert_eq!(Value::Object(view.clone()), sample["settings_view_meta"]);
    let store = MemoryStore::default();
    store.set(CredentialKey::SteamgriddbApiKey, "x").unwrap();
    assert_eq!(
        serde_json::to_value(coverly_core::credentials::status(&store)).unwrap(),
        sample["credential_status"]
    );
    let info: ProfileFile =
        serde_json::from_value(sample["profile_info"]["profile"].clone()).unwrap();
    let view = ProfileInfoView::of(&info.to_profile(), false);
    assert_eq!(serde_json::to_value(view).unwrap(), sample["profile_info"]);
    let builtins: Vec<ProfileInfoView> = coverly_core::profiles::builtin_profiles()
        .iter()
        .map(|p| ProfileInfoView::of(p, true))
        .collect();
    assert_eq!(
        serde_json::to_value(builtins).unwrap(),
        sample["builtin_profiles"]
    );
    // Game folders spec D2: the library profile is a built-in, on.
    let library = sample["builtin_profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["profile"]["id"] == "coverly-library")
        .expect("coverly-library in the built-ins");
    assert_eq!(library["profile"]["game_folders"], json!(true));
}

#[test]
fn settings_requests_deserialize() {
    use coverly_core::credentials::CredentialKey;
    use coverly_core::profiles::custom::PreviewExample;
    use coverly_core::settings::Settings;
    use coverly_roms_lib::prefs::LinkId;

    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let s = Settings::default()
        .with_patch(&req["settings_patch"], &[])
        .unwrap();
    assert_eq!(s.network.timeout_secs, 60);
    assert_eq!(s.safety.backup_dir, None);
    // Game folders spec D1: one override set, `null` clears another.
    assert_eq!(
        s.organize.game_folders,
        [("coverly-library".to_string(), false)].into()
    );
    for id in req["link_ids"].as_array().unwrap() {
        serde_json::from_value::<LinkId>(id.clone()).unwrap();
    }
    for k in req["credential_keys"].as_array().unwrap() {
        assert!(CredentialKey::parse(k.as_str().unwrap()).is_some());
    }
    serde_json::from_value::<PreviewExample>(req["preview_example"].clone()).unwrap();
}

/// One organise plan with an automatic, a review and a left item.
fn organize_plan_sample() -> coverly_core::organize::OrganizePlan {
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::organize::{
        Counts as OrganizeCounts, ItemKind, ItemNote, LeftReason, NameMode, OrganizeAction,
        OrganizeItem, OrganizePlan, PlanWarning, RenameReason, SourceFp, TransferMode,
    };
    let item = |id: usize, source: &str, action: OrganizeAction| OrganizeItem {
        id,
        sources: vec![source.into()],
        kind: ItemKind::Archive,
        size: 4_194_304,
        fps: vec![SourceFp {
            size: 4_194_304,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: None,
        set_targets: vec![],
        system_id: None,
        folder: None,
        confidence: 0.0,
        method: None,
        why: vec![],
        alternatives: vec![],
        rename: None,
        notes: vec![],
        companions: vec![],
        catalogue_name: None,
        transfer: Default::default(),
        disc: None,
        title_id: None,
        content_id: None,
        playlist: None,
        title_source: None,
        action,
        game: None,
        read_at: None,
        own_folder: None,
    };
    let auto = OrganizeItem {
        target: Some("/Users/me/ROMs-Downloaded/ROMS/GBA/Tetris Worlds (USA).zip".into()),
        system_id: Some("gba".into()),
        folder: Some("GBA".into()),
        confidence: 1.0,
        method: Some(IdLevel::Hash),
        why: vec![Evidence::new(
            IdLevel::Hash,
            "gba",
            1.0,
            "CRC 1A2B3C4D in No-Intro GBA",
        )],
        rename: Some(RenameReason::Collision {
            name: "Tetris Worlds (USA) (2).zip".into(),
        }),
        catalogue_name: Some("Tetris Worlds (USA)".into()),
        ..item(0, "Tetris Worlds (USA).zip", OrganizeAction::Auto)
    };
    let review = OrganizeItem {
        system_id: Some("gb".into()),
        folder: Some("GB".into()),
        confidence: 0.5,
        method: Some(IdLevel::Extension),
        why: vec![Evidence::new(IdLevel::Extension, "gb", 0.5, ".gb")],
        alternatives: vec![("gbc".into(), 0.25)],
        notes: vec![ItemNote::NoFolderOnDevice {
            folder: "GB".into(),
        }],
        ..item(1, "Tetris 2.zip", OrganizeAction::Review)
    };
    let left = item(
        2,
        "Tetris Attack.zip.crdownload",
        OrganizeAction::Left {
            reason: LeftReason::PartialDownload,
        },
    );
    OrganizePlan {
        import: None,
        source_root: "/Users/me/ROMs-Downloaded".into(),
        target_root: "/Users/me/ROMs-Downloaded".into(),
        roms_dir: "/Users/me/ROMs-Downloaded/ROMS".into(),
        layout: "anbernic-stock".into(),
        mode: TransferMode::Move,
        names: NameMode::Keep,
        items: vec![auto, review, left],
        counts: OrganizeCounts {
            roms: 2,
            systems: 2,
            auto: 1,
            review: 1,
            left: 1,
            junk: 1,
            other_files: 0,
            deep_folders: 0,
            bytes: 8_388_608,
            set_aside: 0,
            in_library: 0,
            same_in_source: 0,
        },
        sorted_folders: vec![],
        deep_folders: vec![],
        other_files: vec![],
        warnings: vec![PlanWarning::CatalogueMissing {
            system: "gb".into(),
        }],
        broad_root: false,
        fat32: false,
        move_allowed: true,
        target_detected: None,
        created_at: "2026-10-17T10:32:00Z".into(),
        duplicates: vec![],
        set_aside_trash: false,
        updates: 0,
        integration_notices: Vec::new(),
        on_taken: Default::default(),
        target_anchor: None,
        translated: Vec::new(),
        emulator_roots: Vec::new(),
        save_places: Vec::new(),
        save_systems: Vec::new(),
    }
}

/// A disc game in a 7z named `.zip`, extracted into the system folder
/// (the real case's PS1 archive, archives spec §1).
fn organize_extract_item_sample() -> coverly_core::organize::OrganizeItem {
    use coverly_core::dedupe::source::{DiscId, DiscIdSource};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::organize::{
        ArchiveAfter, ExtractEntry, ExtractSource, ItemKind, ItemNote, OrganizeAction,
        OrganizeItem, SheetCheck, SourceFp, Transfer,
    };
    let entry = |index: usize, name: &str, size: u64, crc32: u32| ExtractEntry {
        index,
        name: format!("Next Tetris, The (USA)/{name}"),
        size,
        crc32: Some(crc32),
        target: format!("ROMS/PS/{name}").into(),
    };
    OrganizeItem {
        id: 3,
        sources: vec!["Next Tetris, The.zip".into()],
        kind: ItemKind::Archive,
        size: 197_012_345,
        fps: vec![SourceFp {
            size: 197_012_345,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("/Users/me/ROMs-Downloaded/ROMS/PS/Next Tetris, The (USA).cue".into()),
        set_targets: vec![],
        system_id: Some("psx".into()),
        folder: Some("PS".into()),
        confidence: 0.75,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(
            IdLevel::Header,
            "psx",
            0.75,
            "SYSTEM.CNF BOOT + licence text",
        )],
        alternatives: vec![],
        rename: None,
        notes: vec![ItemNote::ContainerMismatch {
            ext: "zip".into(),
            actual: "7z".into(),
        }],
        companions: vec![],
        catalogue_name: None,
        transfer: Transfer::Extract {
            entries: vec![
                entry(0, "Next Tetris, The (USA).cue", 1_214, 0x0A1B_2C3D),
                entry(
                    1,
                    "Next Tetris, The (USA) (Track 01).bin",
                    385_000_000,
                    0x1122_3344,
                ),
                entry(
                    2,
                    "Next Tetris, The (USA) (Track 02).bin",
                    20_748_279,
                    0x5566_7788,
                ),
            ],
            bytes: 405_749_493,
            archive_after: ArchiveAfter::Trash,
            source: ExtractSource::Builtin,
            sheet_check: SheetCheck::Read,
            m3u: None,
            folder_game: false,
        },
        disc: Some(DiscId {
            serials: vec!["SLUS-00862".into()],
            disc_no: None,
            volume: None,
            source: DiscIdSource::SystemCnf,
        }),
        title_id: None,
        content_id: None,
        playlist: None,
        title_source: None,
        action: OrganizeAction::Auto,
        game: None,
        read_at: None,
        own_folder: None,
    }
}

#[test]
fn archive_and_disc_views_match_the_shared_sample() {
    use coverly_core::organize::{ItemOutcome, ItemStatus, OrganizePhase, OrganizeReport};
    use coverly_core::write::UndoReport;
    use coverly_roms_lib::organize::view::OrganizeProgressEvent;

    let job = "20261024T091500Z-1bfb-0002";
    let actual = json!({
        "organize_extract_item": organize_extract_item_sample(),
        "organize_progress_extract": OrganizeProgressEvent {
            plan_id: 3,
            phase: OrganizePhase::Extract {
                item: 3,
                bytes_done: 104_857_600,
                bytes_total: 405_749_493,
                entries_done: 4,
                entries_total: 12,
            },
            done: 0,
            total: 1,
        },
        "organize_report_extracted": OrganizeReport {
            job: Some(job.into()),
            moved: 0,
            copied: 0,
            extracted: 1,
            skipped: 0,
            failed: 0,
            set_aside: 0,
            items: vec![ItemOutcome {
                item: 3,
                status: ItemStatus::ExtractedKept,
                targets: vec![
                    "/Users/me/ROMs-Downloaded/ROMS/PS/Next Tetris, The (USA).cue".into(),
                ],
                licences_left: Vec::new(),
                companions_left: Vec::new(),
                in_use: Vec::new(),
            }],
            paused: None,
            pause_reason: None,
            resumable_items: vec![],
            extras_saved: vec![],
            extras_unwritten: vec![],
            originals_renamed: vec![],
        },
        "organize_undo_archive_lost": UndoReport {
            job: job.into(),
            removed: vec![],
            restored: vec![],
            skipped_modified: vec![],
            skipped_occupied: vec![],
            dirs_removed: vec![],
            dirs_kept: vec!["/Users/me/ROMs-Downloaded/ROMS/GB".into()],
            archive_lost: vec!["/Users/me/ROMs-Downloaded/Next Tetris, The.zip".into()],
        },
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn organise_views_match_the_shared_sample() {
    use coverly_core::organize::{
        ItemOutcome, ItemStatus as OrganizeItemStatus, OrganizePhase, OrganizeReport, SkipReason,
    };
    use coverly_core::write::{JobKind, UndoReport};
    use coverly_roms_lib::organize::view::{
        FolderProbeView, OrganizeJobState, OrganizeJobView, OrganizePlanView,
        OrganizeProgressEvent, OrganizeUndoView,
    };

    let job = "20261017T103200Z-1bfb-0000";
    let progress = OrganizeProgressEvent {
        plan_id: 3,
        phase: OrganizePhase::Apply,
        done: 1,
        total: 2,
    };
    let actual = json!({
        "folder_probe": FolderProbeView {
            rom_like: 17,
            partial_downloads: 3,
            cloud_only: 0,
            sorted_folders: vec![],
            writable: true,
            broad_root: false,
            truncated: false,
        },
        "organize_plan_view": OrganizePlanView { plan_id: 3, plan: organize_plan_sample(), drop_rest: Some(coverly_roms_lib::organize::view::DropRestView { count: 1, folder: "/Users/me/Desktop/More".into() }), rule_legs: vec![coverly_core::organize::RuleLeg { root_id: "019f3a4b-0000-7000-8000-000000000003".into(), systems: vec!["ps2".into()], items: 2, bytes: 9_400_000_000 }] },
        "organize_progress": progress,
        "organize_job": OrganizeJobView {
            job: Some(job.into()),
            plan_id: 3,
            state: OrganizeJobState::Paused,
            progress: None,
            report: Some(OrganizeReport {
                job: Some(job.into()),
                moved: 1,
                copied: 0,
                extracted: 0,
                skipped: 1,
                failed: 0,
                set_aside: 0,
                items: vec![
                    ItemOutcome {
                        item: 0,
                        status: OrganizeItemStatus::Moved,
                        targets: vec!["/Users/me/ROMs-Downloaded/ROMS/GBA/Tetris Worlds (USA).zip".into()],
                        licences_left: Vec::new(),
                        companions_left: Vec::new(),
                        in_use: Vec::new(),
                    },
                    ItemOutcome {
                        item: 1,
                        status: OrganizeItemStatus::Skipped { reason: SkipReason::NotDecided },
                        targets: vec![],
                        licences_left: Vec::new(),
                        companions_left: Vec::new(),
                        in_use: Vec::new(),
                    },
                ],
                paused: Some(PauseKind::Volume),
                pause_reason: Some(ItemErrorKind::DiskFull),
                resumable_items: vec![],
                extras_saved: vec![],
                extras_unwritten: vec![],
                originals_renamed: vec![],
            }),
            target_root: "/Users/me/ROMs-Downloaded".into(),
            layout: "anbernic-stock".into(),
            error: None,
        },
        "organize_job_applying": OrganizeJobView {
            job: None,
            plan_id: 3,
            state: OrganizeJobState::Applying,
            progress: Some(progress),
            report: None,
            target_root: "/Users/me/ROMs-Downloaded".into(),
            layout: "anbernic-stock".into(),
            error: None,
        },
        "organize_job_failed": OrganizeJobView {
            job: None,
            plan_id: 3,
            state: OrganizeJobState::Failed,
            progress: None,
            report: None,
            target_root: "/Users/me/ROMs-Downloaded".into(),
            layout: "anbernic-stock".into(),
            error: Some(IpcError::NoSpace("8473027/1000".into())),
        },
        "organize_undo": OrganizeUndoView {
            report: vec![UndoReport {
                job: job.into(),
                removed: vec![],
                restored: vec!["/Users/me/ROMs-Downloaded/Tetris Worlds (USA).zip".into()],
                skipped_modified: vec![],
                skipped_occupied: vec![],
                dirs_removed: vec!["/Users/me/ROMs-Downloaded/ROMS/GBA".into()],
                dirs_kept: vec![],
                archive_lost: vec![],
            }],
            brought: Vec::new(),
            later_jobs: vec![JobHistoryView {
                moved: None,
                reclaimed: Some(2),
                device: None,
                job: "20261017T104500Z-1bfb-0001".into(),
                root: "/Users/me/ROMs-Downloaded".into(),
                created_at: "2026-10-17T10:45:00Z".into(),
                entries: 1,
                complete: true,
                undone: false,
                kind: JobKind::Fill,
                undoable: true,
                game: None,
                group: None,
                location: None,
            }],
        },
        "organize_errors": [
            IpcError::NoPlan,
            IpcError::LaterJobs("20261017T104500Z-1bfb-0001".into()),
            IpcError::NoSpace("8473027/1000".into()),
            IpcError::LargeTransfer {
                bytes: 187_420_000_000,
                items: 3,
                copies: true,
                free: Some(412_100_000_000),
                volume: "TinyExt".into(),
                huge: vec![coverly_core::organize::apply::HugeItem {
                    item: 4,
                    name: "CUSA00900".into(),
                    system: "ps4".into(),
                    bytes: 61_000_000_000,
                    extract: false,
                    followers: vec![5],
                }],
                rest: 126_420_000_000,
            },
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn rust_reads_the_shared_organise_requests() {
    use coverly_core::organize::{
        Choice, Decision as OrganizeDecision, EmulatorChoice, EmulatorId, NameMode, TransferMode,
    };
    use coverly_core::settings::OrganizeDedupeMode;
    use coverly_roms_lib::organize::view::OrganizeRequest;

    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let full: OrganizeRequest = serde_json::from_value(req["organize_request"].clone()).unwrap();
    assert_eq!(full.source, "/Users/me/ROMs-Downloaded");
    assert_eq!(full.layout.as_deref(), Some("anbernic-stock"));
    assert_eq!(full.target.as_deref(), Some("/Volumes/SD"));
    assert_eq!(full.flat, Some(false));
    assert_eq!(full.mode, Some(TransferMode::Copy));
    assert_eq!(full.names, Some(NameMode::Catalogue));
    assert_eq!(full.offline, Some(true));
    assert!(full.rescan);
    assert_eq!(full.duplicates, Some(OrganizeDedupeMode::Report));
    assert_eq!(full.game_folders, Some(true));
    assert_eq!(
        full.emulators,
        std::collections::BTreeMap::from([
            (
                "ps4".to_string(),
                EmulatorChoice::Emulator(EmulatorId::Shadps4)
            ),
            ("snes".to_string(), EmulatorChoice::None),
        ])
    );
    let bare: OrganizeRequest =
        serde_json::from_value(req["organize_request_bare"].clone()).unwrap();
    assert_eq!(bare.source, "/Users/me/ROMs-Downloaded");
    assert_eq!(bare.layout, None);
    assert_eq!(bare.duplicates, None);
    assert_eq!(bare.game_folders, None);
    assert!(bare.emulators.is_empty());
    assert!(
        !bare.rescan,
        "a request reuses the kept survey unless asked"
    );
    let confirm: coverly_core::organize::apply::LargeConfirm =
        serde_json::from_value(req["organize_confirm"].clone()).unwrap();
    assert_eq!(
        confirm,
        coverly_core::organize::apply::LargeConfirm {
            bytes: 126_420_000_000,
            items: vec![4, 7],
        }
    );
    let links: Vec<coverly_core::credits::CreditLink> =
        serde_json::from_value(req["credit_links"].clone()).unwrap();
    assert_eq!(
        links,
        [
            coverly_core::credits::CreditLink::Site,
            coverly_core::credits::CreditLink::License
        ]
    );
    let decisions: Vec<OrganizeDecision> =
        serde_json::from_value(req["organize_decisions"].clone()).unwrap();
    assert_eq!(
        decisions,
        vec![
            OrganizeDecision {
                item: 1,
                choice: Choice::Accept
            },
            OrganizeDecision {
                item: 2,
                choice: Choice::Assign {
                    system: "gbc".into()
                }
            },
            OrganizeDecision {
                item: 3,
                choice: Choice::Leave
            },
        ]
    );
}

/// A duplicates plan of one Game Boy Advance group: the copy named `(1)`
/// goes to the quarantine with its save.
fn dedupe_plan_sample() -> coverly_core::dedupe::DedupePlan {
    use coverly_core::dedupe::{
        ArtSeen, DedupePlan, DupGroup, GroupAction, KeepReason, Member, MemberFacts, PlayedSeen,
        Relation, SavesSeen, TagSource, Totals, Travel, TravelKind, UnitKind, UnitRef,
    };
    use coverly_core::identify::names::{DumpFlags, ModClass, ReleaseClass};
    let member = |id: usize, path: &str, mtime_ns: i64, dest: Option<&str>| Member {
        id,
        unit: UnitRef {
            primary: path.into(),
            files: vec![path.into()],
            kind: UnitKind::Single,
            mtime_ns,
            in_library: true,
            mtimes_ns: Vec::new(),
            holds_children: false,
        },
        relation: Relation::Exact,
        size: 4_194_304,
        sums: Vec::new(),
        travels: Vec::new(),
        stays: Vec::new(),
        saves_seen: Vec::new(),
        dest: dest.map(Into::into),
        catalogue_name: Some("Tetris Worlds (USA)".into()),
        serials: Vec::new(),
        confidence: 1.0,
        gamelist: None,
        art_leaves: Default::default(),
        facts: MemberFacts::default(),
    };
    // The keeper carries every fact, so the sample pins each key's
    // spelling; the extra has none and is written without `facts`.
    let mut keeper = member(
        0,
        "/Volumes/SD/ROMS/GBA/Tetris Worlds (USA).gba",
        1_700_000_000_000_000_000,
        None,
    );
    keeper.facts = MemberFacts {
        tags_from: Some(TagSource::Catalogue),
        regions: vec![Region::Usa],
        languages: vec!["en".into()],
        revision: Some("Rev 1".into()),
        class: Some(ReleaseClass::Beta),
        flags: DumpFlags {
            verified: true,
            ..DumpFlags::default()
        },
        flags_from: Some(TagSource::FileName),
        modification: Some(ModClass::Translation),
        modification_from: Some(TagSource::FileName),
        other: vec!["Virtual Console".into()],
        saves: Some(SavesSeen {
            count: 1,
            last_ns: 1_700_000_050_000_000_000,
        }),
        played: Some(PlayedSeen {
            count: 4,
            last: Some("20260102T101010".into()),
        }),
        art: vec![ArtSeen {
            media: Media::Cover,
            path: "/Volumes/SD/ROMS/GBA/Imgs/Tetris Worlds (USA).png".into(),
            size: 12_288,
        }],
    };
    let mut extra = member(
        1,
        "/Volumes/SD/ROMS/GBA/Tetris Worlds (USA) (1).gba",
        1_700_000_100_000_000_000,
        Some("/Volumes/SD/_Duplicados/GBA/Tetris Worlds (USA) (1).gba"),
    );
    extra.travels.push(Travel {
        from: "/Volumes/SD/ROMS/GBA/Tetris Worlds (USA) (1).sav".into(),
        kind: TravelKind::Save,
    });
    DedupePlan {
        root: "/Volumes/SD".into(),
        roms_dir: "/Volumes/SD/ROMS".into(),
        quarantine: "/Volumes/SD/_Duplicados".into(),
        same_volume: true,
        removable: true,
        profile_id: "anbernic-stock".into(),
        groups: vec![DupGroup {
            id: 4_503_599_627_370_495,
            system: "gba".into(),
            title: "Tetris Worlds (USA)".into(),
            keeper: 0,
            reason: KeepReason::CatalogueName {
                name: "Tetris Worlds (USA)".into(),
            },
            runner_up: Some((1, KeepReason::Tie)),
            members: vec![keeper, extra],
            action: GroupAction::Act,
            tie: false,
            choice_dropped: false,
            basis: None,
        }],
        totals: Totals {
            groups: 1,
            extras: 1,
            bytes: 4_194_304,
            conflicts: 0,
            by_system: [("gba".to_string(), (1, 1, 4_194_304))].into(),
        },
        ..DedupePlan::default()
    }
}

#[test]
fn dedupe_contract_samples_match_views() {
    use coverly_core::dedupe::{
        DedupeItemStatus, DedupeOutcome, DedupePhase, DedupeReport, DedupeSkip,
    };
    use coverly_roms_lib::dedupe::view::{
        DedupeEventPhase, DedupeJobState, DedupeJobView, DedupePlanView, DedupeProgressEvent,
    };

    let job = "20261025T101500Z-1bfb-0003";
    let progress = DedupeProgressEvent {
        plan_id: 5,
        phase: DedupeEventPhase::Plan(DedupePhase::Fingerprints),
        done: 40,
        total: 631,
    };
    let applying = DedupeProgressEvent {
        plan_id: 5,
        phase: DedupeEventPhase::Apply,
        done: 1,
        total: 1,
    };
    let job_view = |state, report, error| DedupeJobView {
        job: Some(job.into()),
        plan_id: 5,
        state,
        progress: None,
        report,
        root: "/Volumes/SD".into(),
        quarantine: "/Volumes/SD/_Duplicados".into(),
        trash: false,
        error,
    };
    let actual = json!({
        "dedupe_plan_view": DedupePlanView {
            plan_id: 5,
            plan: dedupe_plan_sample(),
            trash_available: false,
        },
        "dedupe_progress": progress,
        "dedupe_progress_apply": applying,
        "dedupe_job": job_view(
            DedupeJobState::Done,
            Some(DedupeReport {
                job: Some(job.into()),
                outcomes: vec![
                    DedupeOutcome {
                        group: 4_503_599_627_370_495,
                        member: 1,
                        status: DedupeItemStatus::Quarantined {
                            to: "/Volumes/SD/_Duplicados/GBA/Tetris Worlds (USA) (1).gba".into(),
                        },
                        files: vec![
                            "/Volumes/SD/_Duplicados/GBA/Tetris Worlds (USA) (1).gba".into(),
                            "/Volumes/SD/_Duplicados/GBA/Tetris Worlds (USA) (1).sav".into(),
                        ],
                    },
                    DedupeOutcome {
                        group: 17,
                        member: 2,
                        status: DedupeItemStatus::Skipped { reason: DedupeSkip::Conflict },
                        files: vec![],
                    },
                ],
                bytes_out: 4_194_304,
                art_left: vec![],
                paused: None,
                resumable: vec![],
                notes: vec![],
            }),
            None,
        ),
        "dedupe_job_applying": DedupeJobView {
            job: None,
            state: DedupeJobState::Applying,
            progress: Some(applying),
            ..job_view(DedupeJobState::Applying, None, None)
        },
        "dedupe_job_failed": DedupeJobView {
            job: None,
            ..job_view(
                DedupeJobState::Failed,
                None,
                Some(IpcError::NoSpace("4194304/1000".into())),
            )
        },
        "dedupe_errors": [
            IpcError::NoDedupePlan,
            IpcError::KeeperRequired("duplicates group 17 would keep no copy".into()),
            IpcError::QuarantineInSystemFolder("/Volumes/SD/ROMS/GBA/dups".into()),
            IpcError::UndoUnfinished("/Volumes/SD/ROMS/GB/Tetris.gb".into()),
            IpcError::UndoInUse("/Volumes/SD/_Duplicados/PS1/Quest (Disc 2).iso".into()),
            IpcError::DedupePlanChanged,
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn rust_reads_the_shared_dedupe_requests() {
    use coverly_core::dedupe::QuarantineChoice;
    use coverly_core::settings::{DedupeLevel, KeepRule, RuleToggle};
    use coverly_roms_lib::dedupe::view::DedupeRequest;

    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let full: DedupeRequest = serde_json::from_value(req["dedupe_request"].clone()).unwrap();
    assert_eq!(full.profile.as_deref(), Some("anbernic-stock"));
    assert_eq!(
        full.levels,
        Some(vec![DedupeLevel::Exact, DedupeLevel::Format])
    );
    assert_eq!(full.one_game_one_rom, Some(false));
    assert_eq!(
        full.rules,
        Some(vec![
            RuleToggle {
                rule: KeepRule::HasSave,
                on: true
            },
            RuleToggle {
                rule: KeepRule::Cover,
                on: false
            },
        ])
    );
    assert_eq!(full.systems, Some(vec!["gba".into(), "psx".into()]));
    assert_eq!(full.offline, Some(true));
    assert_eq!(
        full.quarantine,
        Some(QuarantineChoice::Folder {
            path: "/Users/me/Duplicados".into()
        })
    );
    assert_eq!(
        full.forced_keepers,
        ["/Volumes/SD/ROMS/GBA/Tetris Worlds (USA).gba"]
    );
    assert!(full.reset_choices);
    let bare: DedupeRequest = serde_json::from_value(req["dedupe_request_bare"].clone()).unwrap();
    assert_eq!(bare, DedupeRequest::default());
    let trash: DedupeRequest = serde_json::from_value(req["dedupe_request_trash"].clone()).unwrap();
    assert_eq!(trash.quarantine, Some(QuarantineChoice::Trash));
}

#[test]
fn organise_set_aside_views_match_the_shared_sample() {
    use coverly_core::dedupe::{KeepReason, Relation};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::organize::{
        Companion, Counts, ItemKind, ItemOutcome, ItemStatus, LeftReason, OrganizeAction,
        OrganizeItem, OrganizeReport, SourceFp, Transfer,
    };

    let item = OrganizeItem {
        id: 4,
        sources: vec!["Tetris (1).gb".into()],
        kind: ItemKind::File,
        size: 32_768,
        fps: vec![SourceFp {
            size: 32_768,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: None,
        set_targets: vec![],
        system_id: Some("gb".into()),
        folder: Some("GB".into()),
        confidence: 1.0,
        method: Some(IdLevel::Hash),
        why: vec![Evidence::new(IdLevel::Hash, "gb", 1.0, "CRC in the GB DAT")],
        alternatives: vec![],
        rename: None,
        notes: vec![],
        companions: vec![Companion {
            source: "Tetris (1).sav".into(),
            target: "_Duplicados/Tetris (1).sav".into(),
            licence: false,
            child_art: false,
        }],
        catalogue_name: Some("Tetris (World) (Rev 1)".into()),
        transfer: Transfer::AsIs,
        disc: None,
        title_id: None,
        content_id: None,
        playlist: None,
        title_source: None,
        action: OrganizeAction::SetAside {
            keeper: "ROMS/GB/Tetris (World) (Rev 1).gb".into(),
            relation: Relation::Exact,
            reason: KeepReason::InLibrary,
            dest: "_Duplicados/Tetris (1).gb".into(),
        },
        game: None,
        read_at: None,
        own_folder: None,
    };
    let actual = json!({
        "organize_set_aside_item": item,
        "organize_in_library_reason": LeftReason::InLibrary {
            path: "ROMS/GB/Tetris (World) (Rev 1).gb".into(),
            relation: Relation::Version,
        },
        "organize_counts_set_aside": Counts {
            roms: 1,
            systems: 1,
            auto: 1,
            set_aside: 1,
            in_library: 2,
            bytes: 32_768,
            ..Counts::default()
        },
        "organize_report_extras": OrganizeReport {
            job: Some("20261114T120000Z-1bfb-0005".into()),
            moved: 2,
            extras_saved: vec![
                "/Users/me/ROMs/PS3/Resistance (USA)/Extras/extras.broken-20261114-120000.json"
                    .into(),
            ],
            extras_unwritten: vec!["/Users/me/ROMs/PS3/Tidewalker/Extras".into()],
            originals_renamed: vec!["/Users/me/pile/Boy (1).gb".into()],
            ..OrganizeReport::default()
        },
        "organize_report_set_aside": OrganizeReport {
            job: Some("20261025T111500Z-1bfb-0004".into()),
            set_aside: 2,
            items: vec![
                ItemOutcome {
                    item: 4,
                    status: ItemStatus::Quarantined,
                    targets: vec!["/Users/me/ROMs-Downloaded/_Duplicados/Tetris (1).gb".into()],
                    licences_left: Vec::new(),
                    companions_left: Vec::new(),
                    in_use: Vec::new(),
                },
                ItemOutcome {
                    item: 5,
                    status: ItemStatus::Trashed,
                    targets: vec![],
                    licences_left: Vec::new(),
                    companions_left: Vec::new(),
                    in_use: Vec::new(),
                },
            ],
            ..OrganizeReport::default()
        },
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn system_families_and_folder_games_match_the_shared_sample() {
    use coverly_core::organize::LeftReason;
    use coverly_roms_lib::ipc::list_systems;

    let systems = list_systems();
    let pick: Vec<_> = [
        "ps2",
        "gba",
        "zxspectrum",
        "mame",
        "wasm4",
        "xboxseries",
        "typex",
    ]
    .iter()
    .map(|id| systems.iter().find(|s| s.id == *id).unwrap().clone())
    .collect();
    let actual = json!({
        "system_infos": pick,
        "organize_folder_game_reason": LeftReason::FolderGame {
            system: "doom".into(),
            folder: "prboom".into(),
        },
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Systems batch 2 (spec §10): a game folder with its title id and the
/// new notes, the new reasons and the plan's update count.
#[test]
fn systems_batch_2_items_match_the_shared_sample() {
    use coverly_core::consoles::{IdSource, TitleIdRef};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::identify::sniff::NotARom;
    use coverly_core::organize::{
        ItemKind, ItemNote, LeftReason, OrganizeAction, OrganizeItem, SourceFp, Transfer,
    };

    let folder = OrganizeItem {
        id: 7,
        sources: vec!["Demon's Souls (BLUS-30443)".into()],
        kind: ItemKind::Folder,
        size: 23_410_000_000,
        fps: vec![SourceFp {
            size: 23_410_000_000,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("ps3/Demon's Souls (BLUS-30443).ps3".into()),
        set_targets: vec![],
        system_id: Some("ps3".into()),
        folder: Some("ps3".into()),
        confidence: 0.95,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(IdLevel::Header, "ps3", 0.95, "PARAM.SFO")],
        alternatives: vec![],
        rename: None,
        notes: vec![
            ItemNote::FolderSuffix {
                name: "Demon's Souls (BLUS-30443).ps3".into(),
                layout: "ES-DE".into(),
            },
            ItemNote::Update {
                of: "Demon's Souls".into(),
            },
            ItemNote::Dlc {
                of: "Demon's Souls".into(),
            },
            ItemNote::EncryptedContent {
                emulator: "Azahar".into(),
            },
            ItemNote::InstallFirst {
                emulator: "RPCS3".into(),
            },
            ItemNote::FolderNotShown {
                folder: "a2600".into(),
                shown_as: "atari2600".into(),
                layout: "ES-DE".into(),
            },
            ItemNote::FormatNotShown {
                ext: "cia".into(),
                layout: "ES-DE".into(),
            },
        ],
        companions: vec![],
        catalogue_name: None,
        transfer: Transfer::AsIs,
        disc: None,
        title_id: Some(TitleIdRef {
            id: "BLUS30443".into(),
            source: IdSource::ParamSfo,
        }),
        content_id: None,
        playlist: None,
        title_source: None,
        action: OrganizeAction::Auto,
        game: None,
        read_at: None,
        own_folder: None,
    };
    let sources: Vec<IdSource> = vec![
        IdSource::ParamSfo,
        IdSource::MetaXml,
        IdSource::AppXml,
        IdSource::DefaultXbe,
        IdSource::DefaultXex,
        IdSource::CnmtXml,
        IdSource::TicketName,
        IdSource::FileName,
        IdSource::Header,
        IdSource::ParamJson,
        IdSource::MicrosoftGameConfig,
        IdSource::AppxManifest,
        IdSource::NcaCatalog,
        IdSource::Tmd,
        IdSource::Npdm,
        IdSource::Xbe,
        IdSource::Xex,
        IdSource::SelfHeader,
        IdSource::Pbp,
    ];
    let mut plan = organize_plan_sample();
    plan.updates = 2;
    // Through the text form, as on the wire (f32 0.95 prints as "0.95").
    let folder: Value = serde_json::from_str(&serde_json::to_string(&folder).unwrap()).unwrap();
    let actual = json!({
        "organize_folder_item": folder,
        "organize_id_sources": sources,
        "organize_batch2_reasons": [
            LeftReason::KeyMaterial,
            LeftReason::EmulatorData { folder: "ux0".into() },
            LeftReason::NotARom { what: NotARom::Installer },
            LeftReason::NotARom { what: NotARom::Model3d },
            LeftReason::NotARom { what: NotARom::PcGameData },
        ],
        "organize_plan_updates": serde_json::to_value(&plan).unwrap()["updates"],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
    // Absent when there is none, as every older plan.
    assert!(serde_json::to_value(organize_plan_sample()).unwrap()["updates"].is_null());
}

/// Systems batch 3 (spec §10): a PS4 folder with its content id and the
/// new notes, the new reasons and the large-transfer warning.
#[test]
fn systems_batch_3_items_match_the_shared_sample() {
    use coverly_core::consoles::{IdSource, TitleIdRef};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::identify::sniff::NotARom;
    use coverly_core::organize::{
        ItemKind, ItemNote, LeftReason, OrganizeAction, OrganizeItem, PlanWarning, SourceFp,
        Transfer,
    };

    let folder = OrganizeItem {
        id: 3,
        sources: vec!["Bloodborne (CUSA00900)".into()],
        kind: ItemKind::Folder,
        size: 48_000_000_000,
        fps: vec![SourceFp {
            size: 48_000_000_000,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("ps4/DLC/CUSA00900/Bloodborne (CUSA00900)".into()),
        set_targets: vec![],
        system_id: Some("ps4".into()),
        folder: Some("ps4".into()),
        confidence: 0.95,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(IdLevel::Header, "ps4", 0.95, "param.sfo")],
        alternatives: vec![],
        rename: None,
        notes: vec![
            ItemNote::ExtractFirst,
            ItemNote::NoEmulator,
            ItemNote::ProEnhanced,
            ItemNote::DlcFolder {
                layout: "Batocera".into(),
            },
        ],
        companions: vec![],
        catalogue_name: None,
        transfer: Transfer::AsIs,
        disc: None,
        title_id: Some(TitleIdRef {
            id: "CUSA00900".into(),
            source: IdSource::ParamSfo,
        }),
        content_id: Some("UP9000-CUSA00900_00-BLOODBORNE000000".into()),
        playlist: None,
        title_source: None,
        action: OrganizeAction::Auto,
        game: None,
        read_at: None,
        own_folder: None,
    };
    let folder: Value = serde_json::from_str(&serde_json::to_string(&folder).unwrap()).unwrap();
    let actual = json!({
        "organize_batch3_item": folder,
        "organize_batch3_reasons": [
            LeftReason::GameOverlay { of: "Bloodborne".into() },
            LeftReason::NotARom { what: NotARom::ConsoleSystem },
        ],
        "organize_batch3_warnings": [
            PlanWarning::LargeTransfer { bytes: 12_000_000_000, items: 2 },
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Adjustments (spec §10): game parts, declined items, the new notes and
/// the console kinds, parts and title sources.
#[test]
fn adjustment_values_match_the_shared_sample() {
    use coverly_core::consoles::{IdSource, PartKind, TitleIdRef, TitleKind, TitleSource};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::organize::{
        Choice, Companion, Decision, ItemKind, ItemNote, LeftReason, OrganizeAction, OrganizeItem,
        Playlist, SourceFp, Transfer,
    };

    // A cartridge the optional catalogue named through its NCA ids (D6, D7).
    let cartridge = OrganizeItem {
        id: 1,
        sources: vec!["Cartridge.xci".into()],
        kind: ItemKind::File,
        size: 5_600_000_000,
        fps: vec![SourceFp {
            size: 5_600_000_000,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("switch/Cartridge.xci".into()),
        set_targets: vec![],
        system_id: Some("switch".into()),
        folder: Some("switch".into()),
        confidence: 0.95,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(IdLevel::Header, "switch", 0.95, "HEAD")],
        alternatives: vec![],
        rename: None,
        notes: vec![],
        companions: vec![],
        catalogue_name: Some("Super Mario Odyssey".into()),
        transfer: Transfer::AsIs,
        disc: None,
        title_id: Some(TitleIdRef {
            id: "0100000000010000".into(),
            source: IdSource::NcaCatalog,
        }),
        content_id: None,
        playlist: None,
        title_source: Some(TitleSource::Titledb),
        action: OrganizeAction::Auto,
        game: None,
        read_at: None,
        own_folder: None,
    };
    let cartridge: Value =
        serde_json::from_str(&serde_json::to_string(&cartridge).unwrap()).unwrap();

    let actual = json!({
        "adjustments_catalogue_item": cartridge,
        "adjustments_reasons": [
            LeftReason::GamePart {
                part: PartKind::ExeFs,
                system: "switch".into(),
                title_id: None,
            },
            LeftReason::GamePart {
                part: PartKind::Backup,
                system: "psvita".into(),
                title_id: Some("PCSE00120".into()),
            },
            LeftReason::NotConfirmed,
            LeftReason::OtherLocation { root_id: Some("019f3a4b-0000-7000-8000-000000000003".into()) },
            LeftReason::OtherLocation { root_id: None },
        ],
        "adjustments_notes": [
            ItemNote::Homebrew,
            ItemNote::Vita7z,
            ItemNote::MissingDisc { n: 2 },
            ItemNote::EncryptedName,
            ItemNote::ArchiveGames { count: 2 },
            ItemNote::Ps4OrVita,
            ItemNote::ArchiveCaseCollision,
            ItemNote::DiscSet,
        ],
        // A 3DS product code's unknown region letter (part C §5, P-1).
        "region_letter_note": ItemNote::RegionLetterUnknown { letter: 'T' },
        // A child's own art that stays, and one that follows (part C D10 d).
        "child_art_note": ItemNote::ChildArtStays { count: 2 },
        "child_art_companion": Companion {
            source: "Pokemon Y/DLC/.media/Pack-icon.png".into(),
            target: "3DS/Pokemon Y/DLC/.media/Pokemon Y - Pack-icon.png".into(),
            licence: false,
            child_art: true,
        },
        "adjustments_playlist": Playlist {
            path: "ROMS/Saturn/Grandia (Japan).m3u".into(),
            discs: vec![
                "ROMS/Saturn/Grandia (Japan) (Disc 1).cue".into(),
                "ROMS/Saturn/Grandia (Japan) (Disc 2).cue".into(),
            ],
        },
        "adjustments_decisions": [Decision {
            item: 4,
            choice: Choice::Decline,
        }],
        "adjustments_part_kinds": [
            PartKind::ExeFs,
            PartKind::Nca,
            PartKind::Library,
            PartKind::TitleMeta,
            PartKind::Module,
            PartKind::Backup,
        ],
        "adjustments_title_kinds": [
            TitleKind::Base,
            TitleKind::Update,
            TitleKind::Dlc,
            TitleKind::Demo,
            TitleKind::Homebrew,
            TitleKind::System,
            TitleKind::Unknown,
        ],
        "adjustments_title_sources": [
            TitleSource::Header,
            TitleSource::Titledb,
            TitleSource::Nlib,
            TitleSource::FileName,
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Game folders (spec D16, §10): an update in its game folder with a
/// licence beside it, the fixed-folder reason, the new notes, renames and
/// not-a-ROM values, every fixed folder and every role.
#[test]
fn game_folder_values_match_the_shared_sample() {
    use coverly_core::consoles::{FixedFolder, IdSource, TitleIdRef};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::identify::names::Region;
    use coverly_core::identify::sniff::NotARom;
    use coverly_core::organize::{
        Companion, GameLink, GameRole, ItemKind, ItemNote, LeftReason, OrganizeAction,
        OrganizeItem, RenameReason, SourceFp, Transfer,
    };

    let mut link = GameLink::new(GameRole::Update);
    link.version = Some("1.5".into());
    link.region = Some(Region::Europe);
    link.of = Some(1);
    link.folder = Some("3DS/Pokemon Y".into());
    link.newest_here = true;
    let update = OrganizeItem {
        id: 2,
        sources: vec!["pky-update.cia".into()],
        kind: ItemKind::File,
        size: 300_000_000,
        fps: vec![SourceFp {
            size: 300_000_000,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("3DS/Pokemon Y/Updates/Pokemon Y (v1.5).cia".into()),
        set_targets: vec![],
        system_id: Some("3ds".into()),
        folder: Some("3DS".into()),
        confidence: 0.95,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(IdLevel::Header, "3ds", 0.95, "CIA")],
        alternatives: vec![],
        rename: Some(RenameReason::GameFolder {
            from: "pky-update.cia".into(),
        }),
        notes: vec![ItemNote::Update {
            of: "Pokemon Y".into(),
        }],
        companions: vec![Companion {
            source: "pky-update.tik".into(),
            target: "3DS/Pokemon Y/Updates/Pokemon Y (v1.5).tik".into(),
            licence: true,
            child_art: false,
        }],
        catalogue_name: None,
        transfer: Transfer::AsIs,
        disc: None,
        title_id: Some(TitleIdRef {
            id: "0004000E00055E00".into(),
            source: IdSource::Header,
        }),
        content_id: None,
        playlist: None,
        title_source: None,
        game: Some(link),
        action: OrganizeAction::Auto,
        read_at: None,
        own_folder: None,
    };
    let update: Value = serde_json::from_str(&serde_json::to_string(&update).unwrap()).unwrap();
    let actual = json!({
        "game_folder_item": update,
        "game_folder_reasons": [
            LeftReason::GameFolderContent {
                folder: FixedFolder::Mods,
                of: "Pokemon Y".into(),
            },
            LeftReason::NotARom { what: NotARom::EmulatorCache },
            LeftReason::NotARom { what: NotARom::EmulatorConfig },
            LeftReason::NotARom { what: NotARom::Music },
            LeftReason::LicenceOf {
                of: "Resistance.pkg".into(),
            },
        ],
        "game_folder_notes": [
            ItemNote::DemoOf { of: "Pokemon Y".into() },
            ItemNote::BaseMissing,
        ],
        "game_folder_fixed_folders": [
            FixedFolder::Updates,
            FixedFolder::Dlc,
            FixedFolder::Mods,
            FixedFolder::Cheats,
            FixedFolder::Extras,
            FixedFolder::Saves,
        ],
        "game_folder_roles": [
            GameRole::Base,
            GameRole::Update,
            GameRole::Dlc,
            GameRole::Demo,
            GameRole::Mod,
            GameRole::Cheat,
            GameRole::Extra,
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Mods spec D16, §12: a plan holding an addon row, the new reasons and
/// notes and a translated layout reads back as it was saved (a paused
/// job's `jobs/<job>.plan.json`), and a plan saved before part B, without
/// `translated` or `target_anchor`, still reads.
#[test]
fn a_plan_with_addons_and_a_translated_layout_round_trips() {
    use coverly_core::organize::{
        ItemNote, LeftReason, OrganizeAction, OrganizeItem, OrganizePlan, TranslatedGameView,
    };

    let sample: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    let mut plan = organize_plan_sample();
    let addon: OrganizeItem = serde_json::from_value(sample["addon_item"].clone()).unwrap();
    assert!(addon.game.as_ref().unwrap().addon.is_some());
    plan.items.push(addon);
    let reasons: Vec<LeftReason> = serde_json::from_value(sample["addon_reasons"].clone()).unwrap();
    let notes: Vec<ItemNote> = serde_json::from_value(sample["addon_notes"].clone()).unwrap();
    for (n, reason) in reasons.iter().enumerate() {
        let mut item = plan.items[0].clone();
        item.id = 10 + n;
        item.action = OrganizeAction::Left {
            reason: reason.clone(),
        };
        item.notes = notes.clone();
        plan.items.push(item);
    }
    let game: TranslatedGameView =
        serde_json::from_value(sample["translated_game"].clone()).unwrap();
    plan.translated = vec![game];

    let text = serde_json::to_string(&plan).unwrap();
    let back: OrganizePlan = serde_json::from_str(&text).unwrap();
    assert_eq!(back, plan);
    let wire: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(wire["translated"], json!([sample["translated_game"]]));

    let mut old = serde_json::to_value(organize_plan_sample()).unwrap();
    let fields = old.as_object_mut().unwrap();
    assert!(!fields.contains_key("translated"), "left out when empty");
    assert!(!fields.contains_key("target_anchor"), "left out when none");
    fields.remove("emulator_roots");
    let old: OrganizePlan = serde_json::from_value(old).unwrap();
    assert!(old.translated.is_empty());
    assert_eq!(old.target_anchor, None);
}

/// Fail to compile when an addon, emulator or translate value is added,
/// so `addon_values_match_the_shared_sample` (and the TypeScript unions)
/// get it too (mods spec D10, D16).
#[allow(dead_code, clippy::too_many_arguments)]
fn every_addon_value_is_listed(
    kind: coverly_core::addons::AddonKind,
    format: coverly_core::addons::AddonFormat,
    via: coverly_core::addons::LinkVia,
    fit: coverly_core::addons::HeaderFit,
    why: coverly_core::addons::UnlinkedWhy,
    emulator: coverly_core::organize::EmulatorId,
    not: coverly_core::organize::NotSupportedWhy,
    note: coverly_core::organize::TranslateNote,
    to: coverly_core::organize::PlacementTo,
) {
    use coverly_core::addons::{AddonFormat as F, AddonKind, HeaderFit, LinkVia, UnlinkedWhy};
    use coverly_core::organize::{EmulatorId as E, NotSupportedWhy, PlacementTo, TranslateNote};
    match kind {
        AddonKind::Patch | AddonKind::Cheat | AddonKind::Mod => {}
    }
    match format {
        F::Bps
        | F::Ups
        | F::Ips
        | F::Xdelta
        | F::Ppf
        | F::Aps
        | F::RetroArchCht
        | F::FceuxCht
        | F::DuckStationCht
        | F::Pnach
        | F::DolphinIni
        | F::PpssppIni
        | F::CtrCheats
        | F::SwitchCheats
        | F::Pchtxt
        | F::Rpcs3Patch
        | F::Shadps4Cheat
        | F::Shadps4Patch
        | F::XeniaPatch
        | F::Vita3kPatch
        | F::MelonDsCheats
        | F::MgbaCheats
        | F::DesmumeCheats
        | F::CodeText
        | F::TexturePack
        | F::DolphinGraphicMod
        | F::Riivolution
        | F::LayeredFs
        | F::SwitchMod
        | F::ExefsPatches
        | F::CemuGraphicPack
        | F::VitaRepatch
        | F::MesenHdPack
        | F::Msu1
        | F::XeniaPlugin
        | F::N64HiresTextures
        | F::Shadps4Mods => {}
    }
    match via {
        LinkVia::SourceCrc
        | LinkVia::Dat
        | LinkVia::Name
        | LinkVia::Readme
        | LinkVia::Key
        | LinkVia::Folder => {}
    }
    match fit {
        HeaderFit::Matches | HeaderFit::NeedsHeaderless | HeaderFit::NeedsHeadered => {}
    }
    match why {
        UnlinkedWhy::NoMatch
        | UnlinkedWhy::Several { .. }
        | UnlinkedWhy::Many { .. }
        | UnlinkedWhy::NoKey
        | UnlinkedWhy::Budget
        | UnlinkedWhy::Partial => {}
    }
    // `EmulatorId::ALL` feeds the sample: this keeps it whole.
    match emulator {
        E::Shadps4
        | E::Rpcs3
        | E::Azahar
        | E::Cemu
        | E::Vita3k
        | E::Ryujinx
        | E::YuzuFamily
        | E::RetroArch
        | E::DuckStation
        | E::Pcsx2
        | E::Dolphin
        | E::Ppsspp
        | E::Xenia
        | E::Flycast
        | E::Mesen => {}
    }
    match not {
        NotSupportedWhy::Rpcs3Mods
        | NotSupportedWhy::VitaRepatch
        | NotSupportedWhy::SeveralPatches
        | NotSupportedWhy::OlderUpdate
        | NotSupportedWhy::ConfigExists => {}
    }
    match note {
        TranslateNote::InstallInEmulator { .. }
        | TranslateNote::ExtractFirst
        | TranslateNote::NotSupported { .. }
        | TranslateNote::HeaderMismatch { .. }
        | TranslateNote::PointEmulatorHere { .. }
        | TranslateNote::PatchNotApplied { .. } => {}
    }
    match to {
        PlacementTo::System { .. } | PlacementTo::EmulatorData { .. } | PlacementTo::Library => {}
    }
}

/// Mods spec D10, D16: an addon row, the new reasons and notes, every
/// emulator id and why, and a translated layout use the spellings the
/// webview's union types name.
#[test]
fn addon_values_match_the_shared_sample() {
    use coverly_core::addons::{
        AddonFormat, AddonKind, AddonLink, HeaderFit, LinkVia, UnlinkedWhy,
    };
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::organize::{
        EmulatorId, GameLink, GameRole, ItemKind, ItemNote, LeftReason, NotSupportedWhy,
        OrganizeAction, OrganizeItem, PlacementTo, PlacementView, SourceFp, Transfer,
        TranslateNote, TranslatedGameView,
    };

    let mut link = GameLink::new(GameRole::Cheat);
    link.of = Some(0);
    link.folder = Some("PS1/Crash Bandicoot (USA)".into());
    link.addon = Some(AddonLink {
        kind: AddonKind::Cheat,
        format: AddonFormat::DuckStationCht,
        key_text: "SCUS-94900".into(),
        via: LinkVia::Key,
        header: None,
    });
    let cheat = OrganizeItem {
        id: 1,
        sources: vec!["SCUS-94900.cht".into()],
        kind: ItemKind::File,
        size: 2_048,
        fps: vec![SourceFp {
            size: 2_048,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("PS1/Crash Bandicoot (USA)/Cheats/SCUS-94900.cht".into()),
        set_targets: vec![],
        system_id: Some("psx".into()),
        folder: Some("PS1".into()),
        confidence: 0.95,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(IdLevel::Header, "psx", 0.95, "SCUS-94900")],
        alternatives: vec![],
        rename: None,
        notes: vec![ItemNote::CheatOf {
            of: "Crash Bandicoot".into(),
        }],
        companions: vec![],
        catalogue_name: None,
        transfer: Transfer::AsIs,
        disc: None,
        title_id: None,
        content_id: None,
        playlist: None,
        title_source: None,
        game: Some(link),
        action: OrganizeAction::Auto,
        read_at: None,
        own_folder: None,
    };
    let cheat: Value = serde_json::from_str(&serde_json::to_string(&cheat).unwrap()).unwrap();
    let actual = json!({
        "addon_item": cheat,
        "addon_reasons": [
            LeftReason::AddonUnlinked {
                kind: AddonKind::Patch,
                format: AddonFormat::Ips,
                why: UnlinkedWhy::NoKey,
            },
            LeftReason::AddonUnlinked {
                kind: AddonKind::Mod,
                format: AddonFormat::CemuGraphicPack,
                why: UnlinkedWhy::Several { count: 2 },
            },
            LeftReason::AddonUnlinked {
                kind: AddonKind::Cheat,
                format: AddonFormat::Rpcs3Patch,
                why: UnlinkedWhy::Many { count: 400 },
            },
            LeftReason::AddonNameTaken {
                at: "PS1/Crash Bandicoot (USA)/Cheats".into(),
            },
            LeftReason::AddonNoPlace {
                kind: AddonKind::Mod,
            },
            LeftReason::AddonForEmulator {
                emulator: "DuckStation".into(),
                path: "cheats/SCUS-94900.cht".into(),
            },
            LeftReason::NotSupported {
                emulator: "RPCS3".into(),
                why: NotSupportedWhy::Rpcs3Mods,
            },
            LeftReason::PatchNotApplied {
                emulator: "RetroArch".into(),
            },
        ],
        "addon_notes": [
            ItemNote::ModOf { of: "Zelda".into() },
            ItemNote::PatchOf { of: "Zelda".into() },
            ItemNote::CheatOf { of: "Zelda".into() },
            ItemNote::HeaderMismatch {
                needs: HeaderFit::NeedsHeaderless,
            },
            ItemNote::PointEmulatorHere {
                emulator: "shadPS4".into(),
                folder: "addcont".into(),
            },
        ],
        "addon_kinds": [AddonKind::Patch, AddonKind::Cheat, AddonKind::Mod],
        "addon_formats": [
            AddonFormat::Bps,
            AddonFormat::Ups,
            AddonFormat::Ips,
            AddonFormat::Xdelta,
            AddonFormat::Ppf,
            AddonFormat::Aps,
            AddonFormat::RetroArchCht,
            AddonFormat::FceuxCht,
            AddonFormat::DuckStationCht,
            AddonFormat::Pnach,
            AddonFormat::DolphinIni,
            AddonFormat::PpssppIni,
            AddonFormat::CtrCheats,
            AddonFormat::SwitchCheats,
            AddonFormat::Pchtxt,
            AddonFormat::Rpcs3Patch,
            AddonFormat::Shadps4Cheat,
            AddonFormat::Shadps4Patch,
            AddonFormat::XeniaPatch,
            AddonFormat::Vita3kPatch,
            AddonFormat::MelonDsCheats,
            AddonFormat::MgbaCheats,
            AddonFormat::DesmumeCheats,
            AddonFormat::CodeText,
            AddonFormat::TexturePack,
            AddonFormat::DolphinGraphicMod,
            AddonFormat::Riivolution,
            AddonFormat::LayeredFs,
            AddonFormat::SwitchMod,
            AddonFormat::ExefsPatches,
            AddonFormat::CemuGraphicPack,
            AddonFormat::VitaRepatch,
            AddonFormat::MesenHdPack,
            AddonFormat::Msu1,
            AddonFormat::XeniaPlugin,
            AddonFormat::N64HiresTextures,
            AddonFormat::Shadps4Mods,
        ],
        "addon_vias": [
            LinkVia::SourceCrc,
            LinkVia::Dat,
            LinkVia::Name,
            LinkVia::Readme,
            LinkVia::Key,
            LinkVia::Folder,
        ],
        "header_fits": [
            HeaderFit::Matches,
            HeaderFit::NeedsHeaderless,
            HeaderFit::NeedsHeadered,
        ],
        "emulator_ids": EmulatorId::ALL,
        "not_supported_whys": [
            NotSupportedWhy::Rpcs3Mods,
            NotSupportedWhy::VitaRepatch,
            NotSupportedWhy::SeveralPatches,
            NotSupportedWhy::OlderUpdate,
            NotSupportedWhy::ConfigExists,
        ],
        "unlinked_whys": [
            UnlinkedWhy::NoMatch,
            UnlinkedWhy::Several { count: 3 },
            UnlinkedWhy::Many { count: 400 },
            UnlinkedWhy::NoKey,
            UnlinkedWhy::Budget,
            UnlinkedWhy::Partial,
        ],
        "translated_game": TranslatedGameView {
            system: "ps4".into(),
            base: Some(0),
            emulator: EmulatorId::Shadps4,
            placements: vec![
                PlacementView {
                    from: "Bloodborne/CUSA00900".into(),
                    to: PlacementTo::System {
                        path: "CUSA00900".into(),
                    },
                    note: None,
                },
                PlacementView {
                    from: "Bloodborne/Updates/CUSA00900-patch".into(),
                    to: PlacementTo::System {
                        path: "CUSA00900-UPDATE".into(),
                    },
                    note: None,
                },
                PlacementView {
                    from: "Bloodborne/DLC/dlc.pkg".into(),
                    to: PlacementTo::Library,
                    note: Some(TranslateNote::ExtractFirst),
                },
                PlacementView {
                    from: "Bloodborne/Cheats/CUSA00900_01.09.json".into(),
                    to: PlacementTo::EmulatorData {
                        path: "cheats/CUSA00900_01.09.json".into(),
                    },
                    note: None,
                },
                PlacementView {
                    from: "Bloodborne/DLC/CUSA00900-DLC".into(),
                    to: PlacementTo::System {
                        path: "addcont/CUSA00900/CUSA00900-DLC".into(),
                    },
                    note: Some(TranslateNote::PointEmulatorHere {
                        emulator: EmulatorId::Shadps4,
                        folder: "addcont".into(),
                    }),
                },
            ],
        },
        "translate_notes": [
            TranslateNote::InstallInEmulator {
                emulator: EmulatorId::Rpcs3,
            },
            TranslateNote::ExtractFirst,
            TranslateNote::NotSupported {
                emulator: EmulatorId::RetroArch,
                why: NotSupportedWhy::SeveralPatches,
            },
            TranslateNote::HeaderMismatch {
                needs: HeaderFit::NeedsHeadered,
            },
            TranslateNote::PointEmulatorHere {
                emulator: EmulatorId::Ryujinx,
                folder: "DLC".into(),
            },
            TranslateNote::PatchNotApplied {
                emulator: EmulatorId::RetroArch,
            },
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn catalogue_statuses_match_the_shared_sample() {
    use coverly_core::catalog::CatalogStatus;

    let actual = json!({
        "catalog_statuses": [
            CatalogStatus::Off,
            CatalogStatus::Pending,
            CatalogStatus::Downloading {
                done: 12_582_912,
                total: Some(91_750_400),
            },
            CatalogStatus::Downloading {
                done: 1_048_576,
                total: None,
            },
            CatalogStatus::Ready {
                count: 17_342,
                updated: "2026-10-30".into(),
                fallback: false,
            },
            CatalogStatus::Ready {
                count: 16_904,
                updated: "2026-10-30".into(),
                fallback: true,
            },
            CatalogStatus::FailedOld {
                updated: "2026-10-23".into(),
            },
            CatalogStatus::FailedNone,
            CatalogStatus::Rejected,
            CatalogStatus::RemoveFailed,
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Every `State`, in declaration order; fails to compile when one is added.
#[allow(dead_code)]
fn every_integration_state_is_listed(s: coverly_core::integrations::State) {
    use coverly_core::integrations::State as S;
    match s {
        S::Off
        | S::Unavailable
        | S::NotConfigured
        | S::Saved
        | S::Connected
        | S::Error
        | S::Quota => {}
    }
}

/// Every `ServiceState`; fails to compile when one is added.
#[allow(dead_code)]
fn every_service_state_is_listed(s: coverly_core::integrations::status::ServiceState) {
    use coverly_core::integrations::status::ServiceState as S;
    match s {
        S::AppRejected
        | S::NotInBuild
        | S::Off
        | S::Keychain
        | S::NotSetUp
        | S::LimitedDaily
        | S::Limited
        | S::Refused
        | S::Down
        | S::Offline
        | S::Partial
        | S::Ok
        | S::Unchecked => {}
    }
}

const SERVICE_STATES: [coverly_core::integrations::status::ServiceState; 13] = {
    use coverly_core::integrations::status::ServiceState as S;
    [
        S::AppRejected,
        S::NotInBuild,
        S::Off,
        S::Keychain,
        S::NotSetUp,
        S::LimitedDaily,
        S::Limited,
        S::Refused,
        S::Down,
        S::Offline,
        S::Partial,
        S::Ok,
        S::Unchecked,
    ]
};

#[test]
fn integration_views_match_the_shared_sample() {
    use coverly_core::gather::CATALOGUES_ID;
    use coverly_core::integrations::status::{ServiceState, ServiceStatus};
    use coverly_core::integrations::{
        Input, KeychainKind, Notice, Problem, Reason, SsQuota, State,
    };
    use coverly_core::sources::{SourceTrouble, TroubleKind};
    use coverly_roms_lib::integrations::{FieldView, IntegrationView, ServiceCheck, TestResult};

    let status = |state| ServiceStatus {
        state,
        since: None,
        at: None,
        fresh_until: None,
        missing: None,
        closed: false,
        answered_at: None,
    };

    let field = |key, set| FieldView { key, set };
    let view = |id: &str, enabled, fields, state| IntegrationView {
        id: id.into(),
        enabled,
        built: true,
        fields,
        state,
        reason: None,
        checked_at: None,
        quota: None,
        quota_at: None,
        status: status(ServiceState::Unchecked),
    };
    let used_up = SsQuota {
        requests_today: 20_000,
        max_requests_per_day: 20_000,
        max_threads: 1,
        ..SsQuota::default()
    };
    let ss = |set| {
        vec![
            field(CredentialKey::ScreenscraperUser, set),
            field(CredentialKey::ScreenscraperPassword, set),
        ]
    };
    let actual = json!({
        "integration_views": [
            IntegrationView {
                reason: Some(Reason::Check(KeyCheck::Invalid)),
                checked_at: Some(1_793_577_600),
                ..view("steamgriddb", true, vec![field(CredentialKey::SteamgriddbApiKey, true)], State::Error)
            },
            IntegrationView {
                checked_at: Some(1_793_577_600),
                quota: Some(used_up),
                quota_at: Some(1_793_577_660),
                ..view("screenscraper", true, ss(true), State::Quota)
            },
            view("switch-catalog", false, vec![], State::Off),
            IntegrationView {
                reason: Some(Reason::Missing(Input::ApiKey)),
                ..view("steamgriddb", true, vec![field(CredentialKey::SteamgriddbApiKey, false)], State::NotConfigured)
            },
            IntegrationView {
                reason: Some(Reason::Keychain(KeychainKind::Locked)),
                ..view("screenscraper", true, ss(false), State::Error)
            },
            view("updates", true, vec![], State::Saved),
            IntegrationView {
                status: ServiceStatus {
                    since: Some(1_793_577_600),
                    at: Some(1_793_577_660),
                    fresh_until: Some(1_793_578_560),
                    closed: true,
                    answered_at: Some(1_793_570_000),
                    ..status(ServiceState::Down)
                },
                ..view("screenscraper", true, ss(true), State::Connected)
            },
            IntegrationView {
                status: ServiceStatus {
                    since: Some(1_793_577_600),
                    at: Some(1_793_577_600),
                    fresh_until: Some(1_793_578_500),
                    missing: Some(2),
                    ..status(ServiceState::Partial)
                },
                ..view("libretro", true, vec![], State::Connected)
            },
        ],
        "service_states": SERVICE_STATES,
        "service_checks": [
            ServiceCheck { asked: true, wait: None },
            ServiceCheck { asked: false, wait: Some(42) },
        ],
        "integration_states": [
            State::Off,
            State::Unavailable,
            State::NotConfigured,
            State::Saved,
            State::Connected,
            State::Error,
            State::Quota,
        ],
        "keychain_kinds": [
            KeychainKind::Unavailable,
            KeychainKind::Locked,
            KeychainKind::Denied,
            KeychainKind::Failed,
        ],
        "integration_test_result": TestResult {
            verdict: KeyCheck::Ok,
            quota: Some(SsQuota {
                requests_today: 1234,
                max_requests_per_day: 20_000,
                max_threads: 1,
                errors_today: Some(37),
                max_errors_per_day: Some(2_000),
            }),
        },
        "integration_test_result_bare": TestResult { verdict: KeyCheck::Invalid, quota: None },
        "source_troubles": [
            SourceTrouble { source: "steamgriddb".into(), kind: TroubleKind::MissingKey },
            SourceTrouble { source: "steamgriddb".into(), kind: TroubleKind::Auth },
            SourceTrouble { source: "screenscraper".into(), kind: TroubleKind::Exhausted },
            SourceTrouble { source: "libretro".into(), kind: TroubleKind::NotResponding },
            SourceTrouble { source: "screenscraper".into(), kind: TroubleKind::NotInBuild },
            SourceTrouble { source: "steamgriddb".into(), kind: TroubleKind::Limited },
            SourceTrouble { source: CATALOGUES_ID.into(), kind: TroubleKind::Offline },
            SourceTrouble { source: "screenscraper".into(), kind: TroubleKind::Closed },
            SourceTrouble { source: "screenscraper".into(), kind: TroubleKind::AppRejected },
        ],
        "integration_notices": [
            Notice { integration: "steamgriddb".into(), problem: Problem::Missing },
            Notice { integration: "screenscraper".into(), problem: Problem::Rejected },
            Notice { integration: "screenscraper".into(), problem: Problem::Quota },
            Notice { integration: "switch-catalog".into(), problem: Problem::Off },
        ],
    });
    if std::env::var_os("COVERLY_PRINT_SAMPLE").is_some() {
        println!("{}", serde_json::to_string_pretty(&actual).unwrap());
    }
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Addon views D2: a game with every content field, an orphan linked to
/// it, a demo of it and a folder game that is its own game folder; the plain retro entry of `library_view` keeps its
/// shape (no content field at all).
#[test]
fn game_content_entries_match_the_shared_sample() {
    use coverly_core::art::children::{ChildArtMarks, ChildOrigin};
    use coverly_core::game_folder::ChildRole;

    let entry = |id: u32, rel: &str, name: &str, content: GameContent| EntryView {
        id,
        system: 1,
        rel_path: rel.into(),
        dir: rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap(),
        name: name.into(),
        ext: "nsp".into(),
        size: 2_000_000,
        mtime: 1_700_000_000,
        regions: vec![],
        art: ArtMarks::legacy(ArtMark::Present, ArtMark::Unsupported, ArtMark::Unsupported),
        location: 0,
        game_id: None,
        added: None,
        content,
    };
    let game = entry(
        10,
        "switch/Tidewalker/Tidewalker (Rev 1) (v1.0.0).nsp",
        "Tidewalker (Rev 1) (v1.0.0)",
        GameContent {
            children: vec![
                ChildView {
                    index: 1,
                    rel_path: "switch/Tidewalker/Updates/Tidewalker (v1.0.2).nsp".into(),
                    name: "Tidewalker (v1.0.2)".into(),
                    role: ChildRole::Update,
                    version: Some("1.0.2".into()),
                    size: 300_000,
                    mtime: 1_700_000_100,
                    art: ChildArtMarks {
                        icon: true,
                        banner: false,
                        icon_origin: Some(ChildOrigin::Package),
                        banner_origin: None,
                    },
                },
                ChildView {
                    index: 0,
                    rel_path: "switch/Tidewalker/DLC/Tidewalker - Reef Pack.nsp".into(),
                    name: "Tidewalker - Reef Pack".into(),
                    role: ChildRole::Dlc,
                    version: None,
                    size: 50_000,
                    mtime: 1_700_000_200,
                    art: ChildArtMarks::default(),
                },
            ],
            version_group: Some("switch:tidewalker".into()),
            revision: Some("Rev 1".into()),
            version: Some("1.0.0".into()),
            installed: Some("1.0.2".into()),
            newer_elsewhere: Some(NewerView {
                entry: 11,
                version: "1.3.0".into(),
            }),
            addons: Some(FolderCountsView {
                mods: 1,
                cheats: 2,
                extras: 3,
                saves: 0,
                capped: true,
            }),
            ..GameContent::default()
        },
    );
    let orphan = entry(
        11,
        "switch/Tidewalker (Update)/Updates/Tidewalker (v1.3.0).nsp",
        "Tidewalker (v1.3.0)",
        GameContent {
            orphan: Some(ChildRole::Update),
            orphan_of: Some(10),
            version: Some("1.3.0".into()),
            ..GameContent::default()
        },
    );
    let demo = entry(
        12,
        "switch/Tidewalker (Demo).nsp",
        "Tidewalker (Demo)",
        GameContent {
            demo: Some(DemoView {
                of: Some(10),
                of_name: Some("Tidewalker (Rev 1) (v1.0.0)".into()),
            }),
            ..GameContent::default()
        },
    );
    // A folder game that is its own game folder (Columns keeps it in place).
    let folder = entry(
        13,
        "switch/Coral Drift",
        "Coral Drift",
        GameContent {
            addons: Some(FolderCountsView {
                mods: 0,
                cheats: 1,
                extras: 0,
                saves: 0,
                capped: false,
            }),
            folder_root: true,
            ..GameContent::default()
        },
    );
    let actual = json!({ "game_content_entries": [game, orphan, demo, folder] });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Part C D3, D11 b: the game panel's lazy facts (every field) and what
/// «Leer el arte incluido» answers.
#[test]
fn game_panel_answers_match_the_shared_sample() {
    use coverly_core::art::children::{ChildArtMarks, SkipWhy};
    use coverly_core::catalog::latest::{LatestKnown, LatestSource};
    use coverly_core::consoles::ctr_region::Certainty;
    use coverly_core::consoles::TitleKind;
    use coverly_core::game_folder::ChildRole;
    use coverly_roms_lib::library::details::{ChildDetailView, GameDetailsView, RegionVerdictView};
    use coverly_roms_lib::library::view::{ChildArtReadView, ChildSkipView};

    let details = GameDetailsView {
        request: 4,
        title_id: Some("0004000000055E00".into()),
        product_code: Some("CTR-P-AXXT".into()),
        region: Some(RegionVerdictView {
            letter: "S".into(),
            code: "CTR-P-AXXS".into(),
            region: Some(Region::Europe),
            country: Some(Region::Spain),
            certainty: Certainty::Certain,
        }),
        latest: Some(LatestKnown {
            version: "1.3.0".into(),
            source: LatestSource::TitleDb,
        }),
        latest_installed: Some(false),
        children: vec![
            ChildDetailView {
                index: 0,
                title_id: Some("0004000E00055E00".into()),
                kind: Some(TitleKind::Update),
            },
            ChildDetailView {
                index: 1,
                title_id: None,
                kind: None,
            },
        ],
    };
    let bare = GameDetailsView {
        request: 5,
        ..GameDetailsView::default()
    };
    let read = ChildArtReadView {
        job: Some("20261113-120000-ab12".into()),
        written: 1,
        skipped: vec![ChildSkipView {
            index: 1,
            why: SkipWhy::NoArtInClear,
        }],
        children: vec![ChildView {
            index: 0,
            rel_path: "ROMS/3DS/Lantern Harbor/DLC/Lantern Harbor - Pack.cia".into(),
            name: "Lantern Harbor - Pack".into(),
            role: ChildRole::Dlc,
            version: None,
            size: 64,
            mtime: 1_700_000_000,
            art: ChildArtMarks {
                icon: true,
                banner: false,
                icon_origin: Some(coverly_core::art::children::ChildOrigin::Package),
                banner_origin: None,
            },
        }],
    };
    let nothing = ChildArtReadView {
        job: None,
        written: 0,
        skipped: vec![],
        children: vec![],
    };
    let actual = json!({
        "game_details": details,
        "game_details_bare": bare,
        "child_art_read": read,
        "child_art_read_nothing": nothing,
        "child_skip_reasons": [
            SkipWhy::KeyMaterial,
            SkipWhy::NoArtInClear,
            SkipWhy::Exists,
            SkipWhy::PathTooLong,
            SkipWhy::ReadOnly,
            SkipWhy::Refused,
        ],
        "region_certainties": [Certainty::Certain, Certainty::Likely, Certainty::Unknown],
        "unknown_child": IpcError::UnknownChild(3),
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn extras_views_match_the_shared_sample() {
    use coverly_core::extras::index::IndexState;
    use coverly_core::extras::{CategoryRef, ExtraFormat, ExtraType, ExtrasCategory, Provenance};
    use coverly_core::write::JobKind;
    use coverly_roms_lib::library::extras::{
        CategoryView, ExtraFileView, ExtrasView, MissingView, Playable, Writability,
    };

    let slot = |c: ExtrasCategory, present: bool, count: u32| CategoryView {
        category: CategoryRef::Fixed(c),
        present,
        count,
        link: false,
        sync: None,
    };
    let view = ExtrasView {
        entry_id: 7,
        rev: 12,
        game_folder: true,
        index: IndexState::Ok,
        writable: Writability::Yes,
        categories: vec![
            CategoryView {
                sync: Some(false),
                ..slot(ExtrasCategory::Soundtrack, true, 1)
            },
            slot(ExtrasCategory::Manuals, false, 0),
            slot(ExtrasCategory::Artwork, false, 0),
            slot(ExtrasCategory::Videos, false, 0),
            slot(ExtrasCategory::Themes, true, 1),
            slot(ExtrasCategory::Guides, false, 0),
            CategoryView {
                category: CategoryRef::User("Remixes".into()),
                present: true,
                count: 0,
                link: false,
                sync: None,
            },
            CategoryView {
                category: CategoryRef::Root,
                present: true,
                count: 1,
                link: false,
                sync: None,
            },
        ],
        files: vec![
            ExtraFileView {
                index: 0,
                category: CategoryRef::Fixed(ExtrasCategory::Soundtrack),
                path: "Soundtrack/01 Opening.flac".into(),
                name: "01 Opening.flac".into(),
                kind: ExtraType::Audio,
                provenance: Provenance::User,
                format: None,
                tags: vec!["tema del jefe final".into()],
                size: 31_457_280,
                link: false,
                playable: Playable::Inline,
            },
            ExtraFileView {
                index: 1,
                category: CategoryRef::Fixed(ExtrasCategory::Themes),
                path: "Themes/Resistance Theme.p3t".into(),
                name: "Resistance Theme.p3t".into(),
                kind: ExtraType::Other,
                provenance: Provenance::Official,
                format: Some(ExtraFormat::Ps3P3t),
                tags: vec![],
                size: 2_097_152,
                link: false,
                playable: Playable::RevealOnly,
            },
            ExtraFileView {
                index: 2,
                category: CategoryRef::Root,
                path: "track01.spc".into(),
                name: "track01.spc".into(),
                kind: ExtraType::Audio,
                provenance: Provenance::User,
                format: Some(ExtraFormat::Spc),
                tags: vec![],
                size: 66_048,
                link: false,
                playable: Playable::External,
            },
        ],
        missing: vec![MissingView {
            index: 0,
            category: CategoryRef::Fixed(ExtrasCategory::Videos),
            path: "Videos/intro.mp4".into(),
            name: "intro.mp4".into(),
            kind: ExtraType::Video,
            provenance: Provenance::Official,
            tags: vec!["intro".into()],
            size: 99,
        }],
        capped: false,
        system: "ps3".into(),
        manual_inside: false,
        trash: true,
    };
    let bare = ExtrasView {
        entry_id: 8,
        rev: 13,
        game_folder: false,
        index: IndexState::Absent,
        writable: Writability::ReadOnly,
        categories: vec![],
        files: vec![],
        missing: vec![],
        capped: false,
        system: "3ds".into(),
        manual_inside: true,
        trash: false,
    };
    let history = JobHistoryView {
        moved: None,
        reclaimed: None,
        device: None,
        job: "20261114T120000Z-1bfb-0000".into(),
        root: "/Volumes/SD".into(),
        created_at: "2026-11-14T12:00:00Z".into(),
        entries: 2,
        complete: true,
        undone: false,
        kind: JobKind::Extras,
        undoable: true,
        game: Some("Resistance (USA)".into()),
        group: None,
        location: None,
    };
    let actual = json!({
        "extras_view": view,
        "extras_view_bare": bare,
        "extras_index_states": [
            IndexState::Ok,
            IndexState::Absent,
            IndexState::Malformed { bad_records: 2, unreadable: None },
            IndexState::Newer { version: 2 },
        ],
        "extras_writabilities": [
            Writability::Yes,
            Writability::ReadOnly,
            Writability::Busy,
            Writability::Newer,
        ],
        "extras_playables": [Playable::Inline, Playable::External, Playable::RevealOnly],
        "extras_errors": [
            IpcError::ExtrasChanged,
            IpcError::ExtrasNewer,
            IpcError::ExtrasRefused { why: "taken".into() },
        ],
        "history_item_extras": history,
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn extras_write_views_match_the_shared_sample() {
    use coverly_core::extras::index::IndexState;
    use coverly_core::extras::ops::{ExtrasError, ExtrasNote};
    use coverly_core::extras::{CategoryRef, ExtrasCategory, NameRefusal, TagRefusal};
    use coverly_roms_lib::library::extras::{
        ExtrasUndone, ExtrasView, ExtrasWriteView, Writability,
    };

    let listing = ExtrasView {
        entry_id: 7,
        rev: 14,
        game_folder: true,
        index: IndexState::Ok,
        writable: Writability::Yes,
        categories: vec![],
        files: vec![],
        missing: vec![],
        capped: false,
        system: "ps3".into(),
        manual_inside: false,
        trash: true,
    };
    let write = ExtrasWriteView {
        job: Some("20261114T120000Z-1bfb-0001".into()),
        listing: listing.clone(),
        notes: vec![
            ExtrasNote::MalformedSaved {
                file: "extras.broken-20261114-120000.json".into(),
            },
            ExtrasNote::SetAside {
                folder: ".coverly-trash/20261114T120000Z-1bfb-0001".into(),
            },
            ExtrasNote::StaysNoTrash {
                name: "boss.mp3".into(),
            },
            ExtrasNote::TrashFailed {
                name: "intro.mp4".into(),
            },
            ExtrasNote::FolderKept {
                folder: "Remixes".into(),
            },
            ExtrasNote::RenamedDup {
                name: "boss (2).mp3".into(),
            },
        ],
    };
    let nothing = ExtrasWriteView {
        job: None,
        listing: listing.clone(),
        notes: vec![],
    };
    let undone = ExtrasUndone {
        job: "20261114T120000Z-1bfb-0001".into(),
        removed: 0,
        restored: 2,
        kept: 1,
        listing,
        updated: None,
    };
    let updated = EntriesUpdatedEvent {
        generation: 3,
        entries: vec![EntryArtUpdate {
            id: 7,
            art: ArtMarks::legacy(ArtMark::Present, ArtMark::Missing, ArtMark::Unsupported),
            addons: Some(FolderCountsView {
                mods: 0,
                cheats: 1,
                extras: 4,
                saves: 0,
                capped: false,
            }),
        }],
    };
    let refusals: Vec<IpcError> = [
        ExtrasError::Name(NameRefusal::Empty),
        ExtrasError::Name(NameRefusal::TooLong),
        ExtrasError::Name(NameRefusal::NotPortable),
        ExtrasError::Name(NameRefusal::Dot),
        ExtrasError::Name(NameRefusal::Reserved),
        ExtrasError::Name(NameRefusal::Taken),
        ExtrasError::Name(NameRefusal::PathTooLong),
        ExtrasError::Tags(TagRefusal::Empty),
        ExtrasError::Tags(TagRefusal::TooLong),
        ExtrasError::Tags(TagRefusal::TooMany),
        ExtrasError::IndexUnreadable,
        ExtrasError::NoTrash,
        ExtrasError::TooMany,
        ExtrasError::Link("Soundtrack/link.mp3".into()),
    ]
    .into_iter()
    .map(IpcError::from)
    // Viewing, opening and adding refuse with their own reasons.
    .chain(
        coverly_roms_lib::error::extras_refusal::ACCESS
            .into_iter()
            .map(|why| IpcError::ExtrasRefused { why: why.into() }),
    )
    .collect();
    let actual = json!({
        "extras_write": write,
        "extras_write_nothing": nothing,
        "extras_undone": undone,
        "entries_updated_addons": updated,
        "extras_refusals": refusals,
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }

    // What the webview sends: categories as the listing names them.
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let refs: Vec<CategoryRef> =
        serde_json::from_value(req["extras_category_refs"].clone()).unwrap();
    assert_eq!(
        refs,
        [
            CategoryRef::Fixed(ExtrasCategory::Soundtrack),
            CategoryRef::User("Remixes".into()),
            CategoryRef::Root,
        ]
    );
}

/// Adds from a picker or an OS drop (part D D11, D13): plans by index and
/// drops by token, never a path; background progress and end.
#[test]
fn extras_add_views_match_the_shared_sample() {
    use coverly_core::extras::ops::ExtrasNote;
    use coverly_core::extras::{CategoryRef, ExtraType, ExtrasCategory, RipTags};
    use coverly_roms_lib::library::extras::{
        AddChoice, AddEnd, AddFileView, AddFinishedEvent, AddPlanView, AddProgressEvent,
        AddStarted, DropEvent, DropPosition, DroppedItem, ExtrasView, ExtrasWriteView, Writability,
    };

    let plan = AddPlanView {
        plan: 3,
        entry_id: 7,
        files: vec![
            AddFileView {
                index: 0,
                name: "01 Opening.spc".into(),
                size: 66_048,
                kind: ExtraType::Audio,
                category: ExtrasCategory::Soundtrack,
                rip: Some(RipTags {
                    game: Some("Super Metroid".into()),
                    title: Some("Opening".into()),
                    ..RipTags::default()
                }),
            },
            AddFileView {
                index: 1,
                name: "manual.pdf".into(),
                size: 1_200_000,
                kind: ExtraType::Document,
                category: ExtrasCategory::Manuals,
                rip: None,
            },
        ],
        total: 1_266_048,
        keys: 2,
        hidden: 1,
        too_many: false,
    };
    let listing = ExtrasView {
        entry_id: 7,
        rev: 15,
        game_folder: true,
        index: coverly_core::extras::index::IndexState::Ok,
        writable: Writability::Yes,
        categories: vec![],
        files: vec![],
        missing: vec![],
        capped: false,
        system: "snes".into(),
        manual_inside: false,
        trash: true,
    };
    let write = ExtrasWriteView {
        job: Some("20261114T120000Z-1bfb-0002".into()),
        listing,
        notes: vec![
            ExtrasNote::Sanitised {
                names: vec!["a_b.mp3".into()],
            },
            ExtrasNote::KeysSkipped { n: 2 },
            ExtrasNote::HiddenSkipped { n: 1 },
            ExtrasNote::Cancelled { copied: 3 },
        ],
    };
    let actual = json!({
        "extras_add_plan": plan,
        "extras_add_started_done": AddStarted::Done { write: write.clone() },
        "extras_add_started_background": AddStarted::Background { add: 3, n: 12, total: 4_000_000_000u64 },
        "extras_add_progress": AddProgressEvent { entry_id: 7, add: 3, i: 3, n: 12, done: 1_200_000_000, total: 4_000_000_000 },
        "extras_added_done": AddFinishedEvent { entry_id: 7, add: 3, end: AddEnd::Done { write } },
        "extras_added_failed": AddFinishedEvent {
            entry_id: 7,
            add: 4,
            end: AddEnd::Failed { error: IpcError::ExtrasRefused { why: "too-many".into() } },
        },
        "extras_drop": DropEvent {
            token: 9,
            position: DropPosition { x: 812.0, y: 430.5 },
            items: vec![
                DroppedItem { name: "01 Opening.flac".into(), size: 31_457_280, is_dir: false },
                DroppedItem { name: "Scans".into(), size: 0, is_dir: true },
            ],
        },
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }

    // What the dialog sends: a category per chosen file of the plan.
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let choices: Vec<AddChoice> =
        serde_json::from_value(req["extras_add_choices"].clone()).unwrap();
    assert_eq!(
        choices,
        [
            AddChoice {
                index: 0,
                category: CategoryRef::Fixed(ExtrasCategory::Soundtrack),
            },
            AddChoice {
                index: 1,
                category: CategoryRef::User("Escaneos".into()),
            },
        ]
    );
}

/// Part D in Organizar and the viewer: an extra row, its reasons and
/// notes, the extras vocabularies, a granted media file and a text view.
#[test]
fn extras_organize_and_media_values_match_the_shared_sample() {
    use coverly_core::addons::LinkVia;
    use coverly_core::extras::{ExtraFormat, ExtraType, ExtrasCategory, Provenance};
    use coverly_core::identify::evidence::{Evidence, IdLevel};
    use coverly_core::organize::plan::ExtraLink;
    use coverly_core::organize::{
        GameLink, GameRole, ItemKind, ItemNote, LeftReason, OrganizeAction, OrganizeItem, SourceFp,
        Transfer,
    };
    use coverly_roms_lib::library::extras_media::{MediaKind, MediaView, TextEncoding, TextView};

    let mut link = GameLink::new(GameRole::Extra);
    link.of = Some(0);
    link.folder = Some("PS3/Tidewalker (USA)".into());
    link.extra = Some(ExtraLink {
        category: ExtrasCategory::Themes,
        format: ExtraFormat::Ps3P3t,
        provenance: Provenance::Official,
        via: LinkVia::Key,
        content_type: None,
        rip: None,
    });
    let extra = OrganizeItem {
        id: 1,
        sources: vec!["Tidewalker Theme.p3t".into()],
        kind: ItemKind::File,
        size: 2_097_152,
        fps: vec![SourceFp {
            size: 2_097_152,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        target: Some("PS3/Tidewalker (USA)/Extras/Themes/Tidewalker Theme.p3t".into()),
        set_targets: vec![],
        system_id: Some("ps3".into()),
        folder: Some("PS3".into()),
        confidence: 0.95,
        method: Some(IdLevel::Header),
        why: vec![Evidence::new(IdLevel::Header, "ps3", 0.95, "BCUS98174")],
        alternatives: vec![],
        rename: None,
        notes: vec![ItemNote::ExtraOf {
            category: ExtrasCategory::Themes,
            of: "Tidewalker".into(),
            format: ExtraFormat::Ps3P3t,
            content_type: None,
        }],
        companions: vec![],
        catalogue_name: None,
        transfer: Transfer::AsIs,
        disc: None,
        title_id: None,
        content_id: None,
        playlist: None,
        title_source: None,
        game: Some(link),
        action: OrganizeAction::Auto,
        read_at: None,
        own_folder: None,
    };
    let extra: Value = serde_json::from_str(&serde_json::to_string(&extra).unwrap()).unwrap();
    let actual = json!({
        "extra_item": extra,
        "extra_reasons": [
            LeftReason::ExtraWithoutGame {
                category: ExtrasCategory::Soundtrack,
            },
            LeftReason::ExtrasIndexNewer,
        ],
        "extra_notes": [
            ItemNote::ExtraOf {
                category: ExtrasCategory::Themes,
                of: "Tidewalker".into(),
                format: ExtraFormat::Ps3ThemePkg,
                content_type: Some(9),
            },
            ItemNote::ExtraRip {
                of: "Super Metroid".into(),
                format: ExtraFormat::Spc,
                tag: "Super Metroid".into(),
            },
            ItemNote::ExtrasBackupFirst,
        ],
        "extras_categories": ExtrasCategory::ALL,
        "extra_types": [
            ExtraType::Audio,
            ExtraType::Video,
            ExtraType::Image,
            ExtraType::Document,
            ExtraType::Other,
        ],
        "extra_formats": [
            ExtraFormat::Ps3P3t,
            ExtraFormat::Ps3ThemePkg,
            ExtraFormat::Ps3AvatarPkg,
            ExtraFormat::VitaThemePkg,
            ExtraFormat::PspPtf,
            ExtraFormat::X360Theme,
            ExtraFormat::X360Gamerpic,
            ExtraFormat::X360Avatar,
            ExtraFormat::X360Video,
            ExtraFormat::N3dsSoundtrackCia,
            ExtraFormat::Spc,
            ExtraFormat::Nsf,
            ExtraFormat::Gbs,
            ExtraFormat::Vgm,
            ExtraFormat::Psf,
        ],
        "extras_media": MediaView {
            src_path: "/Volumes/SD/PS3/Tidewalker (USA)/Extras/Soundtrack/01 Opening.flac".into(),
            mime: "audio/flac".into(),
            kind: MediaKind::Audio,
        },
        "extras_media_kinds": [MediaKind::Audio, MediaKind::Video, MediaKind::Image, MediaKind::Pdf],
        "extras_text": TextView {
            text: "Tidewalker\n".into(),
            truncated: false,
            encoding: TextEncoding::Cp437,
        },
        "extras_text_encodings": [TextEncoding::Utf8, TextEncoding::Cp437, TextEncoding::Latin1],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// The tag rule the webview mirrors (D20): every case of the shared table
/// gives the same tags, or the same refusal, in Rust.
#[test]
fn extras_tag_cases_match_rust() {
    use coverly_core::extras::normalize_tags;

    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let cases = req["extras_tag_cases"].as_array().unwrap();
    assert!(cases.len() >= 5);
    for case in cases {
        let input: Vec<String> = serde_json::from_value(case["input"].clone()).unwrap();
        let got = match normalize_tags(&input) {
            Ok(tags) => json!({ "tags": tags }),
            Err(why) => json!({ "refused": why }),
        };
        let mut want = case.clone();
        want.as_object_mut().unwrap().remove("input");
        assert_eq!(got, want, "tags {input:?}");
    }
}

fn misplaced_sample() -> MisplacedView {
    MisplacedView {
        profile: "ES-DE".into(),
        games: 640,
        pictures: 812,
        left: 3,
        bytes: 96_000_000,
        from: "downloaded_media/a2600/covers".into(),
        to: "downloaded_media/atari2600/covers".into(),
        more_folders: 4,
        fitted: true,
    }
}

/// The library views (library spec §7.2): Inicio's home, a root, an
/// import, a backup, the offline fields of a library view and the new
/// error codes.
fn library_samples() -> Value {
    use coverly_core::library::import::{ImportCounts, ImportMode, ImportStatus};
    use coverly_core::library::RootState;
    use coverly_roms_lib::error::BackupRef;
    use coverly_roms_lib::library::view::{LibraryRootRef, LocationDir, LocationView, SystemView};
    use coverly_roms_lib::library_db::{
        BackupView, ImportView, LibraryHomeView, LibraryRefView, RootView, ShelfSystem,
    };

    let online = RootView {
        id: "6f1c".into(),
        label: Some("Macintosh HD".into()),
        path: "/Users/me/Documents/ROMS".into(),
        state: RootState::Online,
        main: true,
        games: 7473,
        bytes: 1_250_000_000_000,
        last_scan_at: Some(1_766_052_000),
        candidates: Vec::new(),
        writable: true,
    };
    let offline = RootView {
        id: "9a2e".into(),
        label: Some("TinyExt".into()),
        path: "/Volumes/TinyExt/Arcade".into(),
        state: RootState::Offline,
        main: false,
        games: 3,
        bytes: 3_000_000,
        last_scan_at: Some(1_765_900_000),
        candidates: Vec::new(),
        writable: false,
    };
    let ambiguous = RootView {
        id: "c3d4".into(),
        label: Some("SD".into()),
        path: "/Volumes/SD/ROMS".into(),
        state: RootState::Ambiguous,
        main: false,
        games: 12,
        bytes: 40_000_000,
        last_scan_at: None,
        candidates: vec!["/Volumes/SD/ROMS".into(), "/Volumes/SD 1/ROMS".into()],
        writable: false,
    };
    let import = ImportView {
        id: "b7e1".into(),
        mode: ImportMode::Copy,
        status: ImportStatus::Done,
        job: Some("20261218T101500Z-1a2b-0001".into()),
        root_id: Some("6f1c".into()),
        source: "/Volumes/ANBERNIC".into(),
        counts: Some(ImportCounts {
            copied: 41,
            moved: 0,
            in_library: 3,
            skipped: 1,
            failed: 0,
        }),
        started_at: 1_766_052_100,
        finished_at: Some(1_766_052_160),
    };
    let home = LibraryHomeView {
        library: Some(LibraryRefView {
            id: "a1b2".into(),
            name: "Mi biblioteca".into(),
            layout: "coverly-library".into(),
        }),
        roots: vec![online, offline, ambiguous],
        systems: vec![
            ShelfSystem {
                id: "ps4".into(),
                games: 812,
            },
            ShelfSystem {
                id: "snes".into(),
                games: 640,
            },
        ],
        recent_imports: vec![import],
        suggestion: None,
    };
    let empty = LibraryHomeView {
        suggestion: Some("/Users/me/Documents/ROMS".into()),
        ..LibraryHomeView::default()
    };
    json!({
        "library_home": home,
        "library_home_empty": empty,
        "library_backup": BackupView {
            name: "library-20261218-101500.sqlite3".into(),
            created_at: 1_766_052_900,
            bytes: 409_600,
        },
        "library_root_ref": LibraryRootRef { id: "9a2e".into(), name: "Mi biblioteca".into() },
        "library_location": LocationView {
            index: 1,
            id: Some("9a2e".into()),
            label: "TinyExt".into(),
            path: "/Volumes/TinyExt/Arcade".into(),
            main: false,
            state: RootState::Offline,
            read_at: Some(1_765_900_000),
            games: 3,
            loose_files: 0,
            writable: false,
            other_covers: Some(coverly_roms_lib::library::view::OtherCovers {
                layout: "anbernic-stock".into(),
                name: "Anbernic (stock)".into(),
                games: 812,
            }),
            misplaced: Some(misplaced_sample()),
            new_catalogue: true,
        },
        "covers_moved": MovedCoversView {
            job: Some("20261224T101500Z-1bfb-0000".into()),
            moved: 812,
            left: 3,
            cancelled: false,
            stopped: Some(IpcError::DiskFull),
            places: ArtPlacesView { entries: vec![], locations: vec![] },
        },
        "covers_progress": CoversProgressEvent { done: 40, total: 812 },
        "library_system_merged": SystemView {
            index: 0,
            folder: "SFC".into(),
            dir: "SFC".into(),
            system_id: Some("snes".into()),
            name: "Super Nintendo".into(),
            roms: 4,
            location_dirs: Some(vec![
                LocationDir { location: 0, dir: "SFC".into() },
                LocationDir { location: 1, dir: "snes".into() },
            ]),
        },
        "library_errors": [
            IpcError::LibraryCorrupt { backup: Some(BackupRef {
                name: "library-20261218-101500.sqlite3".into(),
                created_at: 1_766_052_900,
            }) },
            IpcError::LibraryCorrupt { backup: None },
            IpcError::LibraryNewer { backup: Some(BackupRef {
                name: "library-20261218-101500.sqlite3".into(),
                created_at: 1_766_052_900,
            }) },
            IpcError::LibraryNewer { backup: None },
            IpcError::LibraryBusy,
            IpcError::LibraryExists,
            IpcError::RootInvalid { why: "nested".into() },
            IpcError::RootHasGames,
            IpcError::RootMismatch,
            IpcError::RootMissing,
            IpcError::RootAmbiguous,
            IpcError::SourceInsideLibrary,
            IpcError::LibraryInsideSource,
            IpcError::RootReadOnly,
            IpcError::ImportRunning,
        ],
    })
}

#[test]
fn library_views_match_the_shared_sample() {
    let actual = library_samples();
    if std::env::var_os("COVERLY_PRINT_SAMPLE").is_some() {
        println!("{}", serde_json::to_string_pretty(&actual).unwrap());
    }
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn rust_reads_the_shared_import_request() {
    use coverly_roms_lib::organize::view::OrganizeRequest;
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let import: OrganizeRequest =
        serde_json::from_value(req["organize_request_import"].clone()).unwrap();
    assert_eq!(import.source, "/Volumes/ANBERNIC");
    assert_eq!(import.import.unwrap().root_id, "6f1c");
    assert_eq!(
        import.mode,
        Some(coverly_core::organize::TransferMode::Copy)
    );
    assert_eq!(import.drop, None);
    // A drop on an empty system (library A.2 D52) names its drop token.
    let drop: OrganizeRequest =
        serde_json::from_value(req["organize_request_drop"].clone()).unwrap();
    assert_eq!(drop.drop, Some(7));
    assert_eq!(drop.import.unwrap().root_id, "6f1c");
}

#[test]
fn game_sheet_views_match_the_shared_sample() {
    use coverly_core::metadata::sheet::{AlternativeView, ExtIdView, KeptArtView, SheetFieldView};
    use coverly_core::metadata::{
        FieldId, FieldValue, GameIdKind, PartialDate, SourceId, SourceNote,
    };
    use coverly_core::profiles::Media;
    use coverly_roms_lib::library::sheet::{ArtOriginView, GameSheetView, ReadonlyReason};

    let text = |s: &str| FieldValue::Text { text: s.into() };
    let list = |items: &[&str]| FieldValue::List {
        items: items.iter().map(|s| s.to_string()).collect(),
    };
    let row = |field, value: Option<FieldValue>, origin: Option<SourceId>, edited| SheetFieldView {
        field,
        qualifier: String::new(),
        value,
        origin,
        edited,
        fetched_at: Some(1_766_100_000),
        alternatives: vec![],
        live: false,
    };
    let mut fields = vec![
        row(
            FieldId::Title,
            Some(text("Lantern Harbor")),
            Some(SourceId::Nointro),
            false,
        ),
        SheetFieldView {
            alternatives: vec![AlternativeView {
                source: SourceId::Gametdb,
                value: list(&["Harbor Works"]),
            }],
            ..row(
                FieldId::Developer,
                Some(list(&["Tidal Studio"])),
                Some(SourceId::User),
                true,
            )
        },
        row(
            FieldId::ReleaseDate,
            Some(FieldValue::Date {
                date: PartialDate::new(2003, Some(11), None).unwrap(),
            }),
            Some(SourceId::Gametdb),
            false,
        ),
        row(
            FieldId::Players,
            Some(FieldValue::Players { min: 1, max: 4 }),
            Some(SourceId::Libretro),
            false,
        ),
        SheetFieldView {
            live: true,
            fetched_at: None,
            ..row(
                FieldId::Rating,
                Some(FieldValue::Score { score: 81 }),
                Some(SourceId::Igdb),
                false,
            )
        },
        row(
            FieldId::Series,
            Some(FieldValue::Series {
                name: "Harbor".into(),
                number: Some("2".into()),
            }),
            Some(SourceId::Screenscraper),
            false,
        ),
        row(FieldId::Description, None, Some(SourceId::User), true),
    ];
    fields.push(SheetFieldView {
        fetched_at: None,
        ..row(FieldId::Genres, None, None, false)
    });
    let ext_ids = vec![
        ExtIdView {
            kind: GameIdKind::Screenscraper,
            value: Some("19533".into()),
            origin: Some(SourceId::Screenscraper),
            edited: false,
            link: true,
        },
        ExtIdView {
            kind: GameIdKind::Store,
            value: None,
            origin: None,
            edited: false,
            link: false,
        },
    ];
    let sheet = GameSheetView {
        request: 4,
        game_id: Some("g-7f3a".into()),
        editable: true,
        readonly_reason: None,
        fields,
        ext_ids,
        serial: Some("GTSE01".into()),
        title_id: None,
        gathered_at: Some(1_766_100_000),
        refreshed_at: Some(1_766_100_060),
        notes: [
            (SourceId::Gametdb, SourceNote::Ok),
            (SourceId::Igdb, SourceNote::Off),
            (SourceId::Screenscraper, SourceNote::Offline),
            (SourceId::Libretro, SourceNote::NotFound),
            (SourceId::Titledb, SourceNote::Error),
        ]
        .into_iter()
        .collect(),
        kept_art: vec![KeptArtView {
            slot: Media::Logo,
            source: "steamgriddb".into(),
            asset_id: Some(7001),
            author: Some("lantern".into()),
            size: Some((1600, 600)),
            chosen_at: Some(1_766_100_100),
            language: Some("en".into()),
            bytes: Some(48_213),
            animated: false,
            stored: true,
        }],
        art_origins: vec![
            ArtOriginView {
                slot: Media::Cover,
                source: "gametdb".into(),
                author: None,
                language: Some("en".into()),
                format: "jpg".into(),
                size: (160, 224),
                bytes: 24_576,
                written_at: 1_766_100_200,
                changed: false,
                link: true,
            },
            ArtOriginView {
                slot: Media::Logo,
                source: "steamgriddb".into(),
                author: Some("lantern".into()),
                language: None,
                format: "png".into(),
                size: (1600, 600),
                bytes: 90_112,
                written_at: 1_766_100_210,
                changed: true,
                link: false,
            },
        ],
    };
    let offline = GameSheetView {
        request: 5,
        game_id: Some("g-7f3a".into()),
        editable: false,
        readonly_reason: Some(ReadonlyReason::Offline),
        fields: vec![],
        ext_ids: vec![],
        serial: None,
        title_id: None,
        gathered_at: None,
        refreshed_at: None,
        notes: Default::default(),
        kept_art: vec![],
        art_origins: vec![],
    };
    let actual = json!({
        "game_sheet": sheet,
        "game_sheet_offline": offline,
        "game_sheet_readonly_reasons": [
            ReadonlyReason::Offline,
            ReadonlyReason::NotInLibrary,
            ReadonlyReason::UnknownSystem,
        ],
        "game_sheet_errors": [
            IpcError::BadField("players".into()),
            IpcError::BadExtId("wikidata".into()),
            IpcError::NoGameId,
            IpcError::ArtStoreFull,
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

#[test]
fn rust_reads_the_shared_sheet_values() {
    use coverly_core::metadata::FieldValue;
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let values: Vec<FieldValue> =
        serde_json::from_value(req["sheet_field_values"].clone()).unwrap();
    assert_eq!(values.len(), 6);
    assert_eq!(values[3], FieldValue::Players { min: 1, max: 4 });
}

/// Collections and the Vitrina (tanda 3.3 spec §7.1).
fn collections_samples() -> Value {
    use coverly_core::library::collections::exchange::MatchMethod;
    use coverly_core::library::collections::{
        CollectionKind, CollectionSort, GameFacts, SortDir, SortField, SystemKey,
    };
    use coverly_roms_lib::library::collections::{
        CollectionChange, CollectionView, CollectionsView, ExportReportView, ImportItemView,
        ImportListView, ImportPreviewView, ShelfView,
    };
    let name_asc = CollectionSort::default();
    let favorites = CollectionView {
        id: "c-fav".into(),
        kind: CollectionKind::System,
        system_key: Some(SystemKey::Favorites),
        name: String::new(),
        icon: None,
        color: None,
        cover_game_id: None,
        sort: name_asc,
        rule: None,
        rule_unreadable: false,
        pinned: false,
        position: 0,
        members: Some(vec!["g-1".into()]),
    };
    let manual = CollectionView {
        id: "c-rpg".into(),
        kind: CollectionKind::Manual,
        system_key: None,
        name: "RPG pendientes".into(),
        icon: Some("trophy".into()),
        color: Some("chart-2".into()),
        cover_game_id: Some("g-2".into()),
        sort: CollectionSort {
            field: SortField::Manual,
            dir: SortDir::Asc,
        },
        rule: None,
        rule_unreadable: false,
        pinned: true,
        position: 2,
        members: Some(vec!["g-2".into(), "g-1".into()]),
    };
    let smart = CollectionView {
        id: "c-snes".into(),
        kind: CollectionKind::Smart,
        system_key: None,
        name: "Sin portada de SNES".into(),
        icon: None,
        color: None,
        cover_game_id: None,
        sort: CollectionSort {
            field: SortField::Year,
            dir: SortDir::Desc,
        },
        rule: Some(json!({"v": 1, "all": [
            {"field": "system", "in": ["snes"]},
            {"field": "art", "in": ["missing-cover"]},
            {"field": "favorite", "is": true},
            {"field": "region", "in": ["japan"], "not": true},
            {"field": "year", "from": 1990, "to": 1999},
            {"field": "players", "atLeast": 2}
        ]})),
        rule_unreadable: false,
        pinned: false,
        position: 3,
        members: None,
    };
    let newer = CollectionView {
        id: "c-new".into(),
        name: "De una versión nueva".into(),
        rule: None,
        rule_unreadable: true,
        position: 4,
        ..smart.clone()
    };
    let view = CollectionsView {
        collections: vec![favorites, manual, smart, newer],
        shelves: vec![
            ShelfView {
                key: "recent".into(),
                collection_id: None,
                sort: CollectionSort {
                    field: SortField::Added,
                    dir: SortDir::Desc,
                },
                position: 0,
            },
            ShelfView {
                key: "c:c-rpg".into(),
                collection_id: Some("c-rpg".into()),
                sort: name_asc,
                position: 1,
            },
        ],
    };
    let facts: std::collections::BTreeMap<String, GameFacts> = [
        (
            "g-1".to_string(),
            GameFacts {
                genres: vec!["RPG".into()],
                year: Some(1995),
                players_max: Some(1),
                languages: vec!["en".into(), "ja".into()],
                ..GameFacts::default()
            },
        ),
        ("g-2".to_string(), GameFacts::default()),
    ]
    .into_iter()
    .collect();
    let preview = ImportPreviewView {
        token: "import-1-0000abcd".into(),
        collections: vec![ImportListView {
            name: "RPG".into(),
            final_name: Some("RPG (2)".into()),
            system_key: None,
            smart: false,
            items: vec![
                ImportItemView {
                    label: "Chrono Trigger (USA)".into(),
                    path: Some("%ROMPATH%/snes/Chrono Trigger (USA).sfc".into()),
                    game_id: Some("g-1".into()),
                    method: Some(MatchMethod::Path),
                    ticked: true,
                    title: Some("Chrono Trigger (USA)".into()),
                },
                ImportItemView {
                    label: "Super Metroid".into(),
                    path: None,
                    game_id: Some("g-2".into()),
                    method: Some(MatchMethod::Name),
                    ticked: false,
                    title: Some("Super Metroid (Japan)".into()),
                },
                ImportItemView {
                    label: "Nope".into(),
                    path: Some("/x/Nope.sfc".into()),
                    game_id: None,
                    method: None,
                    ticked: false,
                    title: None,
                },
            ],
            skipped: 1,
        }],
        skipped: 1,
    };
    let entry = EntryView {
        id: 0,
        system: 0,
        rel_path: "snes/Chrono Trigger (USA).sfc".into(),
        dir: "snes".into(),
        name: "Chrono Trigger (USA)".into(),
        ext: "sfc".into(),
        size: 4_194_304,
        mtime: 1_700_000_000,
        regions: vec![Region::Usa],
        art: ArtMarks::legacy(ArtMark::Present, ArtMark::Missing, ArtMark::Missing),
        location: 1,
        game_id: Some("g-1".into()),
        added: Some(1_766_100_000),
        content: GameContent::default(),
    };
    json!({
        "library_entry_with_game": entry,
        "collections_view": view.clone(),
        "collection_change": CollectionChange { view, undo: 17 },
        "game_facts": facts,
        "import_preview": preview,
        "export_report": ExportReportView {
            files: vec!["/Users/me/Desktop/custom-RPG.cfg".into()],
            games: 12,
            skipped_offline: 3,
            skipped_no_folder: 1,
            skipped_bad_path: 0,
            renamed: 1,
        },
        "collection_errors": [
            IpcError::BadCollectionName,
            IpcError::CollectionExists,
            IpcError::BadRule("year: from after to".into()),
            IpcError::SystemCollection,
            IpcError::NotManual,
            IpcError::NotSmart,
            IpcError::UnknownCollection,
            IpcError::BadCollectionStyle,
            IpcError::UnknownGame("g-9".into()),
            IpcError::ImportFormat("not UTF-8".into()),
            IpcError::ImportExpired,
            IpcError::UndoExpired,
            IpcError::BadShelf,
            IpcError::ForbiddenDir,
            IpcError::LocationOffline { volume: "TinyExt".into() },
        ],
    })
}

/// Tags, player state, variants and play import (tanda C spec §7.2).
fn player_samples() -> Value {
    use coverly_core::library::collections::exchange::MatchMethod;
    use coverly_core::library::collections::{GameFacts, PlayFacts};
    use coverly_core::library::play::{PlayField, PlaySource};
    use coverly_core::library::variants::{Variant, VariantSource};
    use coverly_roms_lib::library::player::{
        PlayApplyView, PlayItemView, PlayOtherView, PlayPreviewView, PlayerFieldView, PlayerView,
        VariantOtherView, VariantsView,
    };
    use coverly_roms_lib::library::tags::{TagChange, TagView};
    let tags = vec![
        TagView {
            id: "t-1".into(),
            name: "Con amigos".into(),
        },
        TagView {
            id: "t-2".into(),
            name: "Difícil".into(),
        },
    ];
    let facts: std::collections::BTreeMap<String, GameFacts> = [(
        "g-1".to_string(),
        GameFacts {
            genres: vec!["RPG".into()],
            tags: vec!["t-2".into()],
            variants: vec!["translation".into()],
            play: Some(PlayFacts {
                status: "completed".into(),
                rating: Some(5),
                last_played: Some(1_796_242_509),
                play_time: Some(45_600),
                play_count: Some(9),
            }),
            ..GameFacts::default()
        },
    )]
    .into_iter()
    .collect();
    let field = |field, value: Value, source, others| PlayerFieldView {
        field,
        value,
        source,
        others,
    };
    let player = PlayerView {
        fields: vec![
            field(
                PlayField::Status,
                json!("completed"),
                Some(PlaySource::User),
                vec![PlayOtherView {
                    source: PlaySource::Esde,
                    value: json!("played"),
                }],
            ),
            field(PlayField::Rating, json!(5), Some(PlaySource::User), vec![]),
            field(PlayField::Notes, Value::Null, None, vec![]),
            field(
                PlayField::PlayTime,
                json!(45_600),
                Some(PlaySource::Retroarch),
                vec![PlayOtherView {
                    source: PlaySource::Esde,
                    value: json!(5_400),
                }],
            ),
            field(
                PlayField::LastPlayed,
                json!(1_796_242_509),
                Some(PlaySource::Esde),
                vec![],
            ),
            field(
                PlayField::PlayCount,
                Value::Null,
                Some(PlaySource::User),
                vec![],
            ),
        ],
        editable: true,
        offline_volume: None,
    };
    let offline_player = PlayerView {
        fields: vec![field(PlayField::Status, json!("not-played"), None, vec![])],
        editable: false,
        offline_volume: Some("TinyExt".into()),
    };
    let variants = VariantsView {
        variants: vec![],
        source: VariantSource::User,
        others: vec![VariantOtherView {
            source: VariantSource::Scan,
            variants: vec![Variant::Hack, Variant::NotGame],
        }],
    };
    let preview = PlayPreviewView {
        token: "play-1-0000abcd".into(),
        items: vec![
            PlayItemView {
                label: "Chrono Trigger".into(),
                path: Some("./Chrono Trigger (USA).sfc".into()),
                game_id: Some("g-1".into()),
                title: Some("Chrono Trigger (USA)".into()),
                method: Some(MatchMethod::Path),
                ticked: true,
                offline: false,
                play_time: None,
                last_played: Some(1_796_242_509),
                play_count: Some(9),
                history_rank: None,
            },
            PlayItemView {
                label: "Metroid Fusion (Europe)".into(),
                path: None,
                game_id: Some("g-3".into()),
                title: Some("Metroid Fusion (Europe)".into()),
                method: Some(MatchMethod::Name),
                ticked: false,
                offline: true,
                play_time: Some(3_600),
                last_played: None,
                play_count: None,
                history_rank: Some(1),
            },
            PlayItemView {
                label: "Untouched".into(),
                path: Some("./Untouched (USA).sfc".into()),
                game_id: None,
                title: None,
                method: None,
                ticked: false,
                offline: false,
                play_time: None,
                last_played: None,
                play_count: Some(1),
                history_rank: None,
            },
        ],
        skipped: 2,
        offline: 1,
        local_time_note: true,
    };
    json!({
        "tag_list": tags.clone(),
        "tag_change": TagChange { tags, undo: 4 },
        "game_facts_c": facts,
        "player_view": player,
        "player_view_offline": offline_player,
        "variants_view": variants,
        "play_preview": preview,
        "play_apply": PlayApplyView { applied: 12, offline_skipped: 1, undo: 3 },
        "player_errors": [
            IpcError::BadTagName,
            IpcError::TagExists,
            IpcError::UnknownTag,
            IpcError::TooManyTags,
            IpcError::BadPlayValue,
            IpcError::BadVariant,
        ],
    })
}

#[test]
fn player_views_match_the_shared_sample() {
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    let actual = player_samples();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Prints the tanda C samples (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn print_player_samples() {
    println!(
        "{}",
        serde_json::to_string_pretty(&player_samples()).unwrap()
    );
}

#[test]
fn collection_views_match_the_shared_sample() {
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    let actual = collections_samples();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Prints the collection samples (run with `--ignored --nocapture` to
/// refresh the shared file by hand).
#[test]
#[ignore]
fn print_collection_samples() {
    println!(
        "{}",
        serde_json::to_string_pretty(&collections_samples()).unwrap()
    );
}

#[test]
fn rust_reads_the_shared_collection_requests() {
    use coverly_roms_lib::library::collections::{
        CollectionPatchIn, ExportOptions, ImportTarget, ShelfInput,
    };
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let patch: CollectionPatchIn = serde_json::from_value(req["collection_patch"].clone()).unwrap();
    assert_eq!(patch.name.as_deref(), Some("RPG"));
    assert_eq!(patch.icon, Some(None), "null clears the icon");
    assert_eq!(patch.color, None, "absent leaves the color");
    assert_eq!(patch.pinned, Some(true));
    assert!(patch.rule.is_some());
    let shelves: Vec<ShelfInput> = serde_json::from_value(req["showcase_shelves"].clone()).unwrap();
    assert_eq!(shelves.len(), 2);
    assert_eq!(shelves[1].collection_id.as_deref(), Some("c-rpg"));
    let targets: Vec<ImportTarget> = serde_json::from_value(req["import_targets"].clone()).unwrap();
    assert_eq!(targets[0].exclude, vec!["g-2".to_string()]);
    assert_eq!(targets[1].into.as_deref(), Some("c-rpg"));
    let opts: ExportOptions = serde_json::from_value(req["export_options"].clone()).unwrap();
    assert_eq!(opts.rom_path.as_deref(), Some("/userdata/roms"));
}

/// The tanda C requests have the shapes the commands take.
#[test]
fn rust_reads_the_shared_player_requests() {
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let tag = &req["tag_games"];
    assert!(tag["games"].is_array() && tag["add"].is_array() && tag["remove"].is_array());
    let set = &req["player_field_set"];
    let field = coverly_core::library::play::PlayField::parse(set["field"].as_str().unwrap())
        .expect("a known field");
    assert!(coverly_core::library::play::PlayValue::from_json(field, &set["value"]).is_some());
    assert_eq!(set["mode"], "set");
    assert!(req["player_field_clear"]["value"].is_null());
    for k in req["game_variants_set"]["variants"].as_array().unwrap() {
        assert!(coverly_core::library::variants::Variant::parse(k.as_str().unwrap()).is_some());
    }
    assert!(req["game_variants_revert"]["variants"].is_null());
    let preview = &req["play_import_preview"];
    assert!(coverly_core::library::play::import::PlayImportKind::parse(
        preview["kind"].as_str().unwrap()
    )
    .is_some());
    let minutes = preview["utc_offset_minutes"].as_i64().unwrap();
    assert!((-840..=840).contains(&minutes));
    let apply = &req["play_import_apply"];
    assert!(apply["token"].is_string() && apply["exclude"].is_array());
    assert!(apply["include"].is_array());
}

#[test]
fn rust_reads_the_shared_library_d_requests() {
    use coverly_roms_lib::library::integrity::ScopeArg;
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let start = &req["library_check_start"];
    for scope in start["scopes"].as_array().unwrap() {
        serde_json::from_value::<ScopeArg>(scope.clone()).expect("a scope Rust reads");
    }
    for k in ["integrity", "ra", "download_dats"] {
        assert!(start[k].is_boolean(), "{k}");
    }
}

/// RetroAchievements, the library check and the library copy (tanda D
/// spec §7.1, §7.2).
fn library_d_samples() -> Value {
    use coverly_roms_lib::library::achievements::{
        AchievementView, AchievementsView, LastUnlockView, RaConnected,
    };
    let full = AchievementsView {
        account: true,
        enabled: true,
        state: "has-achievements".into(),
        ra_game_id: Some(1446),
        ra_title: Some("Super Mario Bros.".into()),
        source: Some("hash"),
        total: Some(32),
        points_total: Some(340),
        earned: Some(12),
        earned_hardcore: Some(8),
        points_earned: Some(150),
        points_earned_hardcore: Some(90),
        last_unlock: Some(LastUnlockView {
            title: "First Steps".into(),
            badge_url: Some("https://media.retroachievements.org/Badge/12345.png".into()),
            at: 1_766_000_000,
        }),
        compatible: None,
        achievements: Some(vec![
            AchievementView {
                id: 1,
                title: "First Steps".into(),
                description: "Clear 1-1".into(),
                points: 5,
                badge_url: Some("https://media.retroachievements.org/Badge/12345.png".into()),
                earned_at: Some(1_766_000_000),
                earned_hardcore_at: None,
            },
            AchievementView {
                id: 2,
                title: "Warp Zone".into(),
                description: "Find a warp zone".into(),
                points: 10,
                badge_url: None,
                earned_at: None,
                earned_hardcore_at: None,
            },
        ]),
        resolved_at: Some(1_765_990_000),
        progress_at: Some(1_766_000_100),
        hashed: true,
        offline: false,
    };
    let version = AchievementsView {
        account: true,
        enabled: true,
        state: "unsupported-version".into(),
        ra_game_id: Some(1446),
        ra_title: Some("Super Mario Bros.".into()),
        source: Some("hash"),
        total: Some(32),
        points_total: Some(340),
        compatible: Some(vec!["Super Mario Bros. (World)".into()]),
        resolved_at: Some(1_765_990_000),
        offline: true,
        ..AchievementsView::default()
    };
    let none = AchievementsView {
        state: "not-hashed".into(),
        ..AchievementsView::default()
    };
    use coverly_core::library::check::{CheckPhase, CheckSummary};
    use coverly_roms_lib::library::integrity::{
        CheckDoneEvent, CheckProgressEvent, CheckStarted, IntegrityFileView, IntegrityView,
    };
    let bad = IntegrityView {
        status: Some("bad"),
        reason: Some("dat-mismatch"),
        dat: Some("dat/Nintendo - Super Nintendo Entertainment System.dat".into()),
        dat_game: Some("Chrono Test (USA)".into()),
        checked_at: Some(1_766_000_000),
        stale: false,
        files: vec![IntegrityFileView {
            rel_path: "SFC/Chrono Test (USA).sfc".into(),
            state: "mismatch",
            crc32: Some("1a2b3c4d".into()),
            expected_crc32: Some("deadbeef".into()),
        }],
    };
    let stale = IntegrityView {
        status: Some("good"),
        reason: Some("dat-match"),
        dat: Some("dat/Nintendo - Super Nintendo Entertainment System.dat".into()),
        dat_game: Some("Chrono Test (USA)".into()),
        checked_at: Some(1_766_000_000),
        stale: true,
        files: vec![
            IntegrityFileView {
                rel_path: "PS1/Disc (USA).cue".into(),
                state: "ok",
                crc32: None,
                expected_crc32: None,
            },
            IntegrityFileView {
                rel_path: "PS1/Disc (USA).bin".into(),
                state: "changed",
                crc32: None,
                expected_crc32: None,
            },
        ],
    };
    let unchecked = IntegrityView {
        files: vec![IntegrityFileView {
            rel_path: "GBA/Zelda.gba".into(),
            state: "unknown",
            crc32: None,
            expected_crc32: None,
        }],
        ..IntegrityView::default()
    };
    use coverly_roms_lib::library::export::{
        ImportAppliedView, ImportCountsView, ImportLocationView, LibraryExportView,
        LibraryImportPreviewView,
    };
    let preview = LibraryImportPreviewView {
        token: "0123456789abcdef0123456789abcdef".into(),
        library_name: "Mi biblioteca".into(),
        created_at: 1_766_000_000,
        app_version: "0.9.0".into(),
        counts: ImportCountsView {
            games: 812,
            locations: 3,
            collections: 5,
            tags: 4,
            art: 640,
        },
        locations: vec![
            ImportLocationView {
                id: "r-1".into(),
                label: "TinyExt".into(),
                games: 700,
                state: "connected",
                path: None,
            },
            ImportLocationView {
                id: "r-2".into(),
                label: "SD".into(),
                games: 100,
                state: "found",
                path: Some("/Volumes/SD/Roms".into()),
            },
            ImportLocationView {
                id: "r-3".into(),
                label: "System".into(),
                games: 12,
                state: "offline",
                path: None,
            },
        ],
        art_bad: 1,
        devices: Some(3),
        devices_here: 2,
    };
    json!({
        "library_export": LibraryExportView {
            path: "/Users/me/Desktop/Mi biblioteca.coverly-library".into(),
            bytes: 48_000_000,
            games: 812,
            art: 640,
            devices: Some(3),
        },
        "library_import_preview": preview,
        "library_import_applied": ImportAppliedView {
            rebound: 1,
            offline: 1,
            art_copied: 639,
            art_skipped: 1,
            aside: Some(
                "/Users/me/Library/Application Support/coverly/library/library.sqlite3.replaced-1766000100"
                    .into(),
            ),
        },
        "integrity_view_bad": bad,
        "integrity_view_stale": stale,
        "integrity_view_unchecked": unchecked,
        "check_started": CheckStarted { task: 3 },
        "check_progress": CheckProgressEvent {
            task: 3,
            done: 41,
            total: 812,
            current: Some("SFC/Chrono Test (USA).sfc".into()),
            phase: CheckPhase::Files,
        },
        "check_done": CheckDoneEvent {
            task: 3,
            summary: CheckSummary {
                checked: 800,
                good: 700,
                bad: 4,
                unknown: 96,
                offline_skipped: 12,
                ra_hashed: 0,
                cancelled: false,
            },
            ra_error: Some("offline"),
        },
        "achievements_view": full,
        "achievements_view_version": version,
        "achievements_view_none": none,
        "ra_connected": RaConnected { name: "MaxMilyin".into() },
        "library_d_errors": [
            IpcError::BadKey,
            IpcError::Offline,
            IpcError::RateLimited,
            IpcError::NoRaAccount,
            IpcError::Busy,
            IpcError::LibraryNotEmpty,
            IpcError::ExportTooLarge("too many images".into()),
            IpcError::FileUnreadable("SFC/Chrono Test (USA).sfc".into()),
        ],
    })
}

#[test]
fn library_d_views_match_the_shared_sample() {
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in library_d_samples().as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Prints the tanda D samples (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn print_library_d_samples() {
    println!(
        "{}",
        serde_json::to_string_pretty(&library_d_samples()).unwrap()
    );
}

#[test]
fn storage_views_match_the_shared_sample() {
    use coverly_core::library::moves::{MoveRefusal, MovedUnit, RefusedGame};
    use coverly_core::library::reclaim::{ReclaimItem, ReclaimKind};
    use coverly_core::library::sizes::{Part, PartSize};
    use coverly_core::library::snapshot::GameKind;
    use coverly_core::library::storage::{
        DiskNotice, GameStorage, LocationRule, LocationStorage, Misplaced, ProblemFile, Problems,
        StorageView, SystemStorage,
    };
    use coverly_core::library::{RootState, RootStatus};
    use coverly_core::organize::apply::{HugeItem, LargeTransfer};
    use coverly_core::volumes::DiskSpace;
    use coverly_roms_lib::jobs::view::MovedHistoryView;
    use coverly_roms_lib::storage::{MoveLegView, MovePreviewView, StorageScreenView};

    let parts = vec![PartSize {
        part: Part::Base,
        bytes: 1000,
        files: 1,
        shared: 0,
    }];
    let view = StorageScreenView {
        storage: StorageView {
            locations: vec![LocationStorage {
                root: RootStatus {
                    id: "r1".into(),
                    volume_id: "uuid:A".into(),
                    weak: false,
                    position: 0,
                    last_path: "/Volumes/TinyExt/ROMs".into(),
                    label: Some("TinyExt".into()),
                    path: None,
                    state: RootState::Offline,
                    main: true,
                    games: 1,
                    bytes: 1000,
                    last_scan_at: Some(1_700_000_000),
                    candidates: vec![],
                },
                label: "TinyExt".into(),
                games: 1,
                games_bytes: 1000,
                other_bytes: Some(500),
                disk: Some(DiskSpace {
                    total: 4000,
                    free: 2500,
                }),
                disk_seen_at: Some(1_700_000_000),
                shares_disk_with: vec!["r2".into()],
                parts: parts.clone(),
                unmeasured: 0,
                writable: false,
            }],
            games: vec![GameStorage {
                id: "g1".into(),
                title: "Aurora Tales".into(),
                system_id: "switch".into(),
                root_id: "r1".into(),
                rel_path: "Switch/Aurora Tales".into(),
                kind: GameKind::Folder,
                bytes: 1000,
                parts: parts.clone(),
                measured: true,
            }],
            systems: vec![SystemStorage {
                system_id: "switch".into(),
                root_id: "r1".into(),
                games: 1,
                bytes: 1000,
                parts,
            }],
            notices: vec![DiskNotice {
                volume_id: "uuid:A".into(),
                roots: vec!["r1".into(), "r2".into()],
            }],
        },
        rules: vec![LocationRule {
            system_id: "switch".into(),
            root_id: "r2".into(),
        }],
        misplaced: vec![Misplaced {
            system_id: "switch".into(),
            to: "r2".into(),
            games: vec!["g1".into()],
        }],
        without_trash: Vec::new(),
    };
    let refused = |why| RefusedGame {
        game_id: "g2".into(),
        title: "Night Harbor".into(),
        why,
    };
    let preview = MovePreviewView {
        plan_id: 9,
        to: "r2".into(),
        legs: vec![MoveLegView {
            from: "r1".into(),
            games: vec![MovedUnit {
                game_id: "g1".into(),
                item: 0,
                from_rel: "Switch/Aurora Tales".into(),
                to_rel: "Switch/Aurora Tales".into(),
                unit_from: "Switch/Aurora Tales".into(),
                unit_to: "Switch/Aurora Tales".into(),
                size: 12_000_000_000,
            }],
        }],
        refused: vec![
            refused(MoveRefusal::Taken {
                path: "Switch/Night Harbor".into(),
            }),
            refused(MoveRefusal::Changed),
            refused(MoveRefusal::Missing),
            refused(MoveRefusal::Offline {
                label: "TinyExt".into(),
            }),
            refused(MoveRefusal::ReadOnly {
                label: "TinyExt".into(),
            }),
            refused(MoveRefusal::SameLocation),
            refused(MoveRefusal::Halfway),
            refused(MoveRefusal::Symlink),
            refused(MoveRefusal::TooBigFat32 {
                file: "game.nsp".into(),
            }),
            refused(MoveRefusal::Licence {
                files: vec!["a.tik".into()],
            }),
        ],
        along: vec!["Bright Circuit".into()],
        bytes: 12_000_000_000,
        free: Some(20_000_000_000),
        needed: 12_000_000_000,
        enough: true,
        gamelist_systems: vec!["snes".into()],
        large: Some(LargeTransfer {
            bytes: 12_000_000_000,
            items: 1,
            copies: false,
            free: Some(20_000_000_000),
            volume: "TinyExt".into(),
            huge: vec![HugeItem {
                item: 0,
                name: "Aurora Tales".into(),
                system: "switch".into(),
                bytes: 12_000_000_000,
                extract: false,
                followers: vec![],
            }],
            rest: 0,
        }),
    };
    let file = ProblemFile {
        game_id: "g1".into(),
        title: "Aurora Tales".into(),
        rel_path: "Switch/Aurora Tales/a.nsp".into(),
        size: 1000,
        since: 1_700_000_000,
    };
    let actual = json!({
        "storage_view": view,
        "storage_move_preview": preview,
        "storage_problems": Problems { missing: vec![file.clone()], changed: vec![file] },
        "storage_reclaim": [
            ReclaimItem {
                id: "u1".into(),
                kind: ReclaimKind::OldUpdate,
                root_id: "r1".into(),
                game_id: "g1".into(),
                title: "Aurora Tales".into(),
                system_id: "switch".into(),
                files: vec!["Switch/Aurora Tales/Updates/Aurora [v1.0.1].nsp".into()],
                bytes: 300,
                folder: false,
                version: Some("1.0.1".into()),
                kept: "Switch/Aurora Tales/Updates/Aurora [v1.0.2].nsp".into(),
                licences: vec![],
            },
            ReclaimItem {
                id: "d1".into(),
                kind: ReclaimKind::Demo,
                root_id: "r1".into(),
                game_id: "g3".into(),
                title: "Aurora Tales Demo".into(),
                system_id: "ps3".into(),
                files: vec!["PS3/Aurora Tales Demo".into()],
                bytes: 300,
                folder: true,
                version: None,
                kept: "PS3/Aurora Tales".into(),
                licences: vec!["PS3/Aurora Tales Demo/LICDIR/demo.rap".into()],
            },
        ],
        "storage_parts": [
            Part::Base, Part::Updates, Part::Dlc, Part::Demo, Part::Mods, Part::Cheats,
            Part::Extras, Part::Art,
        ],
        "storage_plan_location": coverly_core::dedupe::PlanLocation {
            root_id: "r1".into(),
            label: "TinyExt".into(),
            root: "/Volumes/TinyExt/ROMs".into(),
            roms_dir: "/Volumes/TinyExt/ROMs".into(),
            quarantine: "/Volumes/TinyExt/ROMs/_Duplicados".into(),
            same_volume: true,
            removable: true,
        },
        "storage_moved": MovedHistoryView { from: "Macintosh HD".into(), to: "TinyExt".into(), games: 12 },
        "storage_errors": [
            IpcError::LocationReadOnly { label: "TinyExt".into() },
            IpcError::LocationBusy { label: "TinyExt".into() },
            IpcError::DiskUnconfirmed { path: "/Volumes/TinyExt/ROMs".into() },
            IpcError::DiskHasLocation {
                id: "r1".into(),
                label: "TinyExt".into(),
                path: "/Volumes/TinyExt/ROMs".into(),
            },
        ],
    });
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in actual.as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Devices (devices spec §13): a card per state, a question per reason, a
/// row per state and proof.
fn device_samples() -> Value {
    use coverly_core::devices::answers::{
        Answers, OwnAnswer, SystemAnswers, SystemEmulator, SystemPart,
    };
    use coverly_core::devices::card_file::CardState;
    use coverly_core::devices::choice::{ChoicePart, From, Goes, Picked, Resolved, Take};
    use coverly_core::devices::compare::Proof;
    use coverly_core::devices::detect::Marker;
    use coverly_core::devices::draft::{Choice, ChoiceGame, ChoiceItem, DraftSpace, GameOn};
    use coverly_core::devices::follow::{Followed, FollowedCollection};
    use coverly_core::devices::overview::{Cell, Line};
    use coverly_core::devices::parts::{Fit, Item};
    use coverly_core::devices::space::Space;
    use coverly_core::devices::store::SystemPatch;
    use coverly_core::devices::template::{Change, Exceptions, Offer, Offers, Template};
    use coverly_core::devices::view::{
        Both, Decided, Decision, DeviceRow, DeviceRows, RowSide, Status, Tally, Will,
    };
    use coverly_core::devices::{ArtPlace, CardWant};
    use coverly_core::library::collections::SystemKey;
    use coverly_core::translate::NotSupportedWhy;
    use coverly_roms_lib::device_choice::{ByCollection, GameOnDevice};
    use coverly_roms_lib::devices::{
        Answer, CardFileAction, CardFileView, DeviceCard, DeviceReadEvent, DeviceState,
        DeviceVolume, DevicesView, PlaceView, ProbeView, ProfileChoice, QuestionOption,
        QuestionView, Step,
    };
    use coverly_roms_lib::devices_overview::{
        OnDevice, OnDevicesView, OverviewDevice, OverviewView,
    };
    use std::collections::BTreeMap;

    let place = PlaceView {
        role: "roms".into(),
        emulator: String::new(),
        rel_path: "roms".into(),
    };
    let system = SystemPatch {
        system_id: "psx".into(),
        folder: Some("PS1".into()),
        ..SystemPatch::default()
    };
    let no_file = CardFileView {
        want: CardWant::Off,
        state: Some(CardState::Absent),
        written_at: None,
        bytes: Some(0),
        problem: None,
        examples: vec![],
    };
    let card_file = CardFileView {
        want: CardWant::On,
        state: Some(CardState::Ok),
        written_at: Some(1_700_000_000),
        bytes: Some(1_600_000),
        ..no_file.clone()
    };
    let files: Vec<CardFileView> = [
        (CardWant::Ask, Some(CardState::Absent), None),
        (CardWant::On, Some(CardState::Gone), Some("failed")),
        (CardWant::On, Some(CardState::Ok), Some("full")),
        (CardWant::On, Some(CardState::Damaged), Some("read-only")),
        (CardWant::On, Some(CardState::Newer), None),
        (CardWant::On, Some(CardState::Foreign), None),
        (CardWant::Off, None, None),
    ]
    .into_iter()
    .map(|(want, state, problem)| CardFileView {
        want,
        state,
        problem: problem.map(str::to_string),
        ..no_file.clone()
    })
    .collect();
    let card = |id: &str, state| DeviceCard {
        id: id.into(),
        nickname: "RG Rotate".into(),
        icon: "handheld".into(),
        profile_id: "batocera".into(),
        state,
        path: Some("/Volumes/CARD".into()),
        games: 220,
        free: Some(1_500_000_000),
        total: Some(64_000_000_000),
        last_read_at: Some(1_700_000_000),
        connected_since: Some(1_700_000_100),
        answered: false,
        question: None,
        unknown_folders: vec![],
        skipped_links: vec![],
        unread_files: vec![],
        unread_library: vec![],
        problem: None,
        places: vec![place.clone()],
        systems: vec![],
        card_file: card_file.clone(),
        job: None,
        not_kept: vec![],
    };
    let question = |why: &str| QuestionView {
        why: why.into(),
        path: "/Volumes/CARD".into(),
        found: None,
        sample: None,
        options: vec![QuestionOption {
            device_id: "d1".into(),
            nickname: "RG Rotate".into(),
            last_seen_at: Some(1_700_000_000),
        }],
    };
    let changed = QuestionView {
        found: Some(12),
        sample: Some(64),
        ..question("changed-a-lot")
    };
    let view = DevicesView {
        devices: vec![
            DeviceCard {
                answered: true,
                unknown_folders: vec!["Mis juegos".into()],
                skipped_links: vec!["Roms/GB".into()],
                job: Some(coverly_roms_lib::device_copy::DeviceJobCard {
                    job: "20261225-101500-000000000".into(),
                    task: coverly_roms_lib::device_copy::Task::Copy,
                    done: 7,
                    of: 12,
                    undoing: false,
                    pictures: false,
                    pictures_left: 0,
                    not_begun: 0,
                }),
                not_kept: vec!["Copper Fields".into()],
                unread_files: vec!["Roms/GBA/A.gba".into()],
                unread_library: vec!["PS1/B.chd".into()],
                problem: Some(IpcError::DeviceManyMissing {
                    missing: 60,
                    before: 220,
                }),
                systems: vec![system.clone()],
                card_file: CardFileView {
                    examples: vec!["Aurora Tales".into()],
                    ..card_file.clone()
                },
                ..card("d1", DeviceState::Connected)
            },
            DeviceCard {
                path: None,
                free: None,
                total: None,
                last_read_at: None,
                connected_since: None,
                ..card("d2", DeviceState::Offline)
            },
            DeviceCard {
                question: Some(changed.clone()),
                ..card("d3", DeviceState::NeedsAnswer)
            },
            card("d4", DeviceState::Reading),
        ],
        volumes: vec![DeviceVolume {
            path: "/Volumes/CARD2".into(),
            label: "CARD2".into(),
            total: Some(64_000_000_000),
            profile_id: Some("muos".into()),
            boot: false,
            games_first: true,
        }],
        looks: 4,
    };
    let probe = ProbeView {
        path: "/Volumes/CARD2".into(),
        name: "muOS".into(),
        profile_ids: vec!["muos".into()],
        because: vec![Marker::Muos],
        choices: vec![ProfileChoice {
            id: "muos".into(),
            name: "muOS".into(),
            tried: Some("RG40XX H".into()),
        }],
        boot: false,
        places: vec![place],
        games: 40,
        systems: 3,
        unknown_folders: vec!["Mis juegos".into()],
        same_profile: 1,
        refused: Some("same-id".into()),
        same_as: Some("d1".into()),
        looks_like_library: false,
        android: false,
        card_file: CardState::Ok,
        read_only: false,
    };
    let side = |id: &str| RowSide {
        id: id.into(),
        title: "Aurora Tales".into(),
        rel_path: "gba/Aurora Tales.gba".into(),
        format: "gba".into(),
        files: 1,
        bytes: 1000,
        incomplete: false,
    };
    let proofs = [
        Some(Proof::Full),
        Some(Proof::Declared),
        Some(Proof::Title),
        Some(Proof::Prefix),
        None,
    ];
    let goes = [
        Goes::Picked,
        Goes::AsIs,
        Goes::Collection,
        Goes::Everything,
        Goes::WithItsGame,
        Goes::Refused,
        Goes::SystemNo,
        Goes::No,
    ];
    let will = [
        Will::Decide,
        Will::Complete,
        Will::Nothing,
        Will::Copy,
        Will::Held,
    ];
    let mut said = (goes.into_iter().cycle()).zip(will.into_iter().cycle());
    let rows: Vec<DeviceRow> = (Status::ALL.into_iter().zip(proofs.into_iter().cycle()))
        .map(|(status, proof)| (status, proof, said.next().unwrap()))
        .map(|(status, proof, (goes, will))| DeviceRow {
            in_doubt: false,
            goes,
            will,
            going: Vec::new(),
            both: (will == Will::Decide).then_some(Both::SameName),
            missing: (will == Will::Complete)
                .then(|| Item {
                    part: ChoicePart::Dlc,
                    rel: "DLC/Extra.nsp".into(),
                    bytes: 2000,
                    version: Some("65536".into()),
                    newest: true,
                    fit: Fit::Goes,
                    on_device: Some(false),
                })
                .into_iter()
                .collect(),
            instead: (will == Will::Nothing).then(|| "Aurora Tales (Rev 2)".into()),
            for_ra: (will == Will::Copy).then(|| "Aurora Tales (Rev 3)".into()),
            held_since: (will == Will::Held).then_some(1_700_000_000),
            changed_both: status == Status::Changed,
            was_in_library: status == Status::OnlyDevice,
            stays: (will == Will::Copy)
                .then(|| Item {
                    part: ChoicePart::Updates,
                    rel: "Updates/v2.wua".into(),
                    bytes: 3000,
                    version: Some("2".into()),
                    newest: true,
                    fit: Fit::InstalledInEmulator,
                    on_device: Some(false),
                })
                .into_iter()
                .collect(),
            brings: Tally {
                updates: 0,
                dlc: usize::from(will == Will::Complete),
                mods: 0,
            },
            all_updates: false,
            alone: false,
            collection: (goes == Goes::Collection).then(|| "c1".into()),
            status,
            told: status,
            proof,
            whole: status == Status::Same,
            all_read: false,
            read_at: Some(1_700_000_000),
            from_card: proof == Some(Proof::Prefix),
            system_id: "gba".into(),
            library: (status != Status::OnlyDevice).then(|| side("g1")),
            device: (status != Status::OnlyLibrary).then(|| side("dg1")),
            odd_sheet: false,
            by_user: false,
            library_offline: false,
            unread_library: (status == Status::Unchecked).then(|| "gba/B.gba".into()),
            unread_device: None,
            also_on: vec!["RG SP".into()],
        })
        .collect();
    let stays: BTreeMap<_, _> = [
        Fit::InstalledInEmulator,
        Fit::ExtractFirst,
        Fit::NotSupported(NotSupportedWhy::OlderUpdate),
        Fit::NoEmulator,
        Fit::InArchive,
        Fit::NotOnDiscs,
        Fit::OtherRom,
        Fit::OtherThere,
        Fit::NotSame,
        Fit::NotKnown,
    ]
    .into_iter()
    .map(|f| {
        let tally = Tally {
            updates: 1,
            dlc: 2,
            mods: 1,
        };
        (f.key(), tally)
    })
    .collect();
    let read = DeviceReadEvent {
        id: "d1".into(),
        step: Step::Games,
        system: Some("gba".into()),
        done: 3,
        total: 10,
        finished: false,
        error: None,
    };
    let mut alone = Line::new(None, "gba".into(), "Hack".into(), vec![Cell::OnlyDevice]);
    alone.device_game = Some("dg1".into());
    json!({
        "devices_view": view,
        "device_questions": [
            question("alike"),
            question("other-card"),
            changed,
            question("id-and-content-disagree"),
            question("shared-id"),
            question("empty"),
            question("maybe-copy"),
            question("older-copy"),
            question("other-branch"),
            question("imported"),
        ],
        "device_card_files": files,
        "device_card_file_actions": [
            CardFileAction::Create, CardFileAction::Update, CardFileAction::Delete,
            CardFileAction::Off,
        ],
        "device_probe": probe,
        "device_markers": [
            Marker::Knulli, Marker::Batocera, Marker::Muos, Marker::EsDe, Marker::RetroArch,
            Marker::Onion, Marker::MinUi, Marker::GarlicOs, Marker::AnbernicStock,
            Marker::Contents,
        ],
        "device_rows": DeviceRows {
            total: rows.len(),
            counts: Status::ALL.into_iter().map(|s| (s, 1)).collect(),
            systems: vec![("gba".into(), rows.len())],
            rows,
            to_copy: 2,
            to_update: 2,
            lacking: 1,
            to_decide: 2,
            held: 1,
            takeable: 7,
            brings: Tally {
                updates: 3,
                dlc: 2,
                mods: 1,
            },
            stays: stays.clone(),
            all_updates: 1,
            chosen: 4,
            with_each: vec![
                (ChoicePart::Updates, Take::Latest),
                (ChoicePart::Dlc, Take::All),
            ],
            space: Space {
                games: 4,
                adds: 6_000_000,
                art: 1_000_000,
                art_place: Some(ArtPlace::Card),
                need: 50_000_000,
                free: Some(40_000_000),
                total: Some(64_000_000_000),
                short_by: 10_000_000,
                systems: vec![("gba".into(), 6_000_000)],
                sure: true,
                waiting: 2,
            },
            followed: Followed::of(vec![
                FollowedCollection {
                    id: "c1".into(),
                    name: "Para el tren".into(),
                    games: 12,
                    ..FollowedCollection::default()
                },
                FollowedCollection {
                    id: "c2".into(),
                    system_key: Some(SystemKey::Favorites),
                    unknown: 3,
                    pending: true,
                    ..FollowedCollection::default()
                },
            ]),
            stamp: "3f".into(),
            outdated: false,
        },
        "device_art_places": [ArtPlace::Card, ArtPlace::Internal, ArtPlace::Unknown],
        "device_both": [Both::Yes, Both::SameName, Both::CheckFirst, Both::Broken],
        "device_decided": Decided { done: 3, left: 1, seen: Some("40".into()) },
        "device_picked": Picked {
            games: 38,
            freed: 2,
            refused: 1,
            kept_own: 3,
            to_copy: 30,
            to_update: 2,
            waiting: 4,
            stays,
            all_updates: 1,
            seen: None,
            ids: Vec::new(),
        },
        "game_on_devices": [GameOnDevice {
            device_id: "d1".into(),
            nickname: "Mi Anbernic".into(),
            by: Some(ByCollection {
                name: String::new(),
                system_key: Some(SystemKey::Favorites),
            }),
            on: GameOn {
                goes: Some(Goes::Collection),
                will: Will::Copy,
                there: false,
                collection: Some("c1".into()),
                own: true,
                alone: false,
                parts: vec![(
                    ChoicePart::Dlc,
                    Resolved {
                        take: Take::No,
                        from: From::Game,
                    },
                )],
                items: vec![ChoiceItem {
                    item: Item {
                        part: ChoicePart::Mods,
                        rel: "Mods/Spanish.ips".into(),
                        bytes: 300,
                        version: None,
                        newest: false,
                        fit: Fit::Goes,
                        on_device: Some(false),
                    },
                    take: true,
                }],
                gone: vec!["DLC/Extra.nsp".into()],
                mods_away: false,
                system_id: "switch".into(),
                system_says: true,
                unsure: false,
                instead: Some("A (Rev 1)".into()),
                held_since: Some(1_760_000_000),
                art_place: Some(ArtPlace::Card),
            },
        }],
        "games_on_devices": OnDevicesView {
            devices: vec![OnDevice {
                id: "d1".into(),
                nickname: "Mi Anbernic".into(),
                icon: "handheld".into(),
                read: true,
                on: vec!["g1".into()],
                maybe: vec!["g2".into()],
                skipped_links: vec!["roms/gba".into()],
                unknown_folders: vec!["Mis juegos".into()],
            }],
        },
        "devices_overview": OverviewView {
            token: 4,
            devices: vec![OverviewDevice {
                id: "d1".into(),
                nickname: "Mi Anbernic".into(),
                icon: "handheld".into(),
                last_read_at: None,
                maybe: 1,
                unsettled: 2,
                skipped_links: vec!["roms/gba".into()],
                unknown_folders: vec!["Mis juegos".into()],
                off: vec!["nes".into()],
            }],
            rows: vec![
                Line::new(
                    Some("g1".into()),
                    "gba".into(),
                    "A".into(),
                    vec![Cell::NeverRead],
                ),
                alone,
            ],
            total: 1,
            systems: vec![("gba".into(), 1)],
        },
        "overview_cells": Cell::ALL,
        "device_rules": Answers {
            take_all: false,
            prefer_ra: true,
            parts: vec![(
                ChoicePart::Updates,
                Resolved {
                    take: Take::Latest,
                    from: From::Normal,
                },
            )],
            systems: vec![SystemAnswers {
                system_id: "switch".into(),
                games: 12,
                goes: false,
                parts: vec![SystemPart {
                    part: ChoicePart::Updates,
                    says: Resolved {
                        take: Take::No,
                        from: From::System,
                    },
                    games: 3,
                    why: Some("no-emulator"),
                }],
                own: vec![(ChoicePart::Updates, Take::No)],
            }],
            own: vec![OwnAnswer {
                id: "g1".into(),
                title: "A".into(),
                system_id: "gba".into(),
                refused: false,
                parts: vec![(ChoicePart::Dlc, Take::No)],
                items: 2,
            }],
            emulators: vec![SystemEmulator {
                system_id: "switch".into(),
                said: None,
                may_be: vec![("eden", "Eden")],
                games: 3,
            }],
        },
        "device_draft_space": DraftSpace {
            space: Space {
                games: 1,
                adds: 1_000,
                art: 0,
                art_place: None,
                need: 2_000,
                free: None,
                total: None,
                short_by: 0,
                systems: vec![],
                sure: false,
                waiting: 0,
            },
            others: 38,
        },
        "device_choice": Choice {
            games: vec![ChoiceGame {
                id: "g1".into(),
                title: "A".into(),
                system_id: "gba".into(),
                bytes: 8_000_000,
                there: false,
                goes: Goes::No,
                own: true,
                art: Take::All,
                art_bytes: 300_000,
                items: vec![ChoiceItem {
                    item: Item {
                        part: ChoicePart::Dlc,
                        rel: "DLC/Extra.nsp".into(),
                        bytes: 90_000_000,
                        version: None,
                        newest: true,
                        fit: Fit::Goes,
                        on_device: Some(false),
                    },
                    take: false,
                }],
                stays: vec![],
                sure_newest: true,
            }],
            off: 1,
            systems: vec![("gba".into(), vec![(ChoicePart::Dlc, Take::No)])],
            normal: [From::Normal, From::Device, From::System, From::Game]
                .into_iter()
                .map(|from| (ChoicePart::Dlc, Resolved { take: Take::No, from }))
                .collect(),
            art_place: Some(ArtPlace::Card),
        },
        "device_read_events": [
            read.clone(),
            DeviceReadEvent {
                finished: true,
                system: None,
                error: Some(IpcError::DeviceNotConnected),
                ..read
            },
        ],
        "device_templates": Offers {
            templates: vec![Offer {
                template: Template {
                    id: "small-card".into(),
                    name: "Small card".into(),
                    built_in: true,
                    parts: vec![(ChoicePart::Dlc, Take::No)],
                },
                changes: vec![Change {
                    part: ChoicePart::Dlc,
                    before: Take::All,
                    after: Take::No,
                }],
            }],
            exceptions: Exceptions {
                systems: vec!["gba".into()],
                games: 2,
            },
        },
        "device_steps": [
            Step::Waiting, Step::Listing, Step::Games, Step::Contents, Step::Checking,
        ],
        "device_answers": [
            Answer::ItIs, Answer::ItIsAnother, Answer::ItWasNot, Answer::Confirm,
            Answer::AcceptMissing,
        ],
        "device_errors": [
            IpcError::DeviceNotConnected,
            IpcError::DeviceNeedsAnswer,
            IpcError::DeviceIncomplete {
                folders: vec!["roms/gba".into()],
                links: vec!["roms/gba".into()],
            },
            IpcError::DeviceChanged,
            IpcError::DeviceIsLibrary,
            IpcError::DeviceNotAllowed { why: "home".into() },
            IpcError::DeviceBadFolder { folder: "../PS1".into() },
            IpcError::DeviceManyMissing { missing: 60, before: 220 },
            IpcError::DeviceCardFile { why: "read-only".into() },
            IpcError::DeviceChoiceChanged,
            IpcError::DeviceTemplateExists,
            IpcError::DeviceReadOnly,
            IpcError::DeviceJobWaiting,
            IpcError::DeviceListLost,
            IpcError::DeviceWasUndoing,
            IpcError::DeviceInUse { by: Some("Finder".into()) },
            IpcError::DeviceNotEjected,
            IpcError::DeviceDiskStays { why: "library".into() },
        ],
        "device_decisions": [Decision::KeepTheirs, Decision::Both, Decision::Anyway],
        "history_device": coverly_roms_lib::jobs::view::DeviceHistoryView {
            nickname: "RG Rotate".into(),
            task: coverly_roms_lib::device_copy::Task::Remove,
            id: Some("d1".into()),
            games: 7,
            of: 12,
            undoing: false,
            pictures: false,
            not_kept: false,
        },
        "device_copy": device_copy_samples(),
        "device_out": device_out_samples(),
        "device_bring": device_bring_samples(),
    })
}

/// Bringing games of a device to the library, and both directions (devices
/// spec §9 and V36).
fn device_bring_samples() -> Value {
    use coverly_core::devices::both::{Answer, Conflict, Shown};
    use coverly_core::devices::bring::{NotBrought, NotBroughtGame, Stays};
    use coverly_core::devices::bring_job::{BringPaused, OnlyCopy};
    use coverly_core::devices::bring_undo::StaysHere;
    use coverly_core::devices::plan::DevicePlan;
    use coverly_roms_lib::device_bring::{
        BackQuestion, BothView, BringEnd, BringGame, BringList, BringPlace, BringView, BroughtBack,
        KeptBack, NotCame, NotStarted,
    };
    use coverly_roms_lib::device_copy::{
        CopyAnswer, CopyEnd, CopyKind, CopyState, DeviceCopyView, Task,
    };

    let root_id = || "r1".to_string();
    let path = || "SNES/Copper Fields.sfc".to_string();
    let file = || "Copper Fields.sfc".to_string();
    let whys = vec![
        NotBrought::InLibrary {
            root_id: root_id(),
            path: path(),
        },
        NotBrought::MayBeThere { file: Some(file()) },
        NotBrought::OtherFormat {
            root_id: root_id(),
            path: path(),
        },
        NotBrought::OddSheet,
        NotBrought::Incomplete { file: None },
        NotBrought::NameTaken { path: path() },
        NotBrought::BadName { file: file() },
        NotBrought::TooBig { file: file() },
        NotBrought::FolderFull,
        NotBrought::Licence,
        NotBrought::Unreadable,
        NotBrought::Link,
        NotBrought::Changed,
        NotBrought::NotThere,
        NotBrought::NoLocation,
        NotBrought::LocationOffline { root_id: root_id() },
        NotBrought::LocationReadOnly { root_id: root_id() },
        NotBrought::OtherFiles { files: 3 },
        NotBrought::NoFolder,
        NotBrought::NoGame,
    ];
    let list = BringList {
        games: vec![BringGame {
            id: "dg1".into(),
            title: "Copper Fields".into(),
            system: "snes".into(),
            root_id: root_id(),
            to: "SNES/Copper Fields (2).sfc".into(),
            files: 1,
            bytes: 2_097_152,
            other_name: true,
            incomplete: false,
            is_parts: false,
            may_need: 0,
        }],
        bytes: 2_097_152,
        left: (whys.into_iter())
            .map(|why| NotBroughtGame {
                id: "dg2".into(),
                title: "Aurora Tales".into(),
                system: "ps3".into(),
                why,
            })
            .collect(),
        stays: Stays {
            saves: 2,
            licences: 1,
            bios: 0,
        },
        places: vec![BringPlace {
            root_id: root_id(),
            label: "Disco".into(),
            path: "/Volumes/Disco/Games".into(),
            needed: 2_118_124,
            free: Some(64_000_000_000),
        }],
        large: false,
    };
    let view = BringView {
        token: "5".into(),
        plan: list.clone(),
    };
    let both = BothView {
        token: "6".into(),
        copy: DevicePlan {
            storage: "s1".into(),
            games: Vec::new(),
            pictures: Vec::new(),
            lists: Vec::new(),
            by_ra: Vec::new(),
            bad_lists: Vec::new(),
            unsaved_lists: Vec::new(),
            console_unseen: false,
            art: Default::default(),
            left: Vec::new(),
            never: Default::default(),
            space: Default::default(),
            stamp: "50".into(),
        },
        bring: BringList::default(),
        conflicts: vec![Shown {
            id: "dg1".into(),
            library: Some("g1".into()),
            title: "Copper Fields".into(),
            system: "snes".into(),
            conflict: Conflict::Changed,
            offers: vec![Answer::Leave, Answer::BringOtherName, Answer::PutBack],
            answer: Answer::Leave,
            not_brought: Some(NotBrought::NameTaken { path: path() }),
        }],
        other_covers: 3,
        dropped: vec!["dg9".into()],
        question: None,
        large: false,
        tried: true,
    };
    let copy = DeviceCopyView {
        id: "d1".into(),
        nickname: "RG Rotate".into(),
        kind: CopyKind::Copy,
        task: Task::Bring,
        both: true,
        state: CopyState::Ended,
        game: 2,
        games: 3,
        title: "Copper Fields".into(),
        bytes: 1_000,
        total: 1_000,
        end: Some(CopyEnd {
            job: "20270102-101500-000000000".into(),
            task: Task::Bring,
            bring: Some(Box::new(BringEnd {
                jobs: vec!["20270102-101500-000000000".into()],
                of: 3,
                done: vec!["Copper Fields".into()],
                left: vec![NotCame {
                    title: "Aurora Tales".into(),
                    why: NotBrought::Changed,
                }],
                had: 1,
                only_copies: vec![OnlyCopy {
                    id: "dg3".into(),
                    title: "Lunar Harbor".into(),
                    files: vec!["GBA/Lunar Harbor.gba".into()],
                }],
                waiting: 1,
                not_begun: 1,
                paused: Some(BringPaused::Full { root_id: root_id() }),
                library: Some("Disco".into()),
                unread: true,
                not_started: Some(NotStarted::Changed),
                error: Some(IpcError::DeviceNotConnected),
                back: Some(BroughtBack {
                    nickname: "RG Rotate".into(),
                    gone: vec!["Copper Fields".into()],
                    kept: vec![KeptBack {
                        title: "Aurora Tales".into(),
                        why: StaysHere::OnlyCopy,
                    }],
                    not_there: 1,
                    waits: vec!["Lunar Harbor".into()],
                    away: true,
                    unread: false,
                }),
                later: 1,
            })),
            ..CopyEnd::default()
        }),
        error: None,
    };
    json!({
        "view": view,
        "answers": [
            CopyAnswer::<BringView>::Started,
            CopyAnswer::Expired { plan: Box::new(view.clone()) },
            CopyAnswer::<BringView>::Kept,
            CopyAnswer::<BringView>::AskBack {
                token: "7".into(),
                question: BackQuestion {
                    nickname: "RG Rotate".into(),
                    games: 12,
                    away: true,
                    later: vec!["20270102-111500-000000000".into()],
                },
            },
        ],
        "both": both,
        "copy": copy,
        "pauses": [
            BringPaused::Card, BringPaused::Library { root_id: root_id() },
            BringPaused::Full { root_id: root_id() }, BringPaused::Denied { root_id: root_id() },
            BringPaused::ComputerFull, BringPaused::Stopped,
        ],
        "not_started": [NotStarted::CopyStopped, NotStarted::Changed, NotStarted::Stopped],
        "stays_here": [StaysHere::OnlyCopy, StaysHere::Changed, StaysHere::Unknown],
        "conflicts": Conflict::ALL,
        "said": Answer::ALL,
    })
}

/// Taking games off a device and changing their version (devices spec
/// §11.6), and what the computer keeps of them (§11.7).
fn device_out_samples() -> Value {
    use coverly_core::devices::change::{
        ApartWhy, ChangePlan, NotChanged, NotChangedGame, Order, PlannedChange,
    };
    use coverly_core::devices::copy::CopyWhy;
    use coverly_core::devices::keep::Emptied;
    use coverly_core::devices::plan::{LeftOut, PlannedFile, PlannedGame};
    use coverly_core::devices::put_back::{BackWhy, NewWhy};
    use coverly_core::devices::removal::{
        KeepWhy, NotOut, NotOutGame, OutCounts, OutFile, PlannedOut, RemovalPlan, Stays, StaysWhy,
        Sure,
    };
    use coverly_core::devices::remove::OutWhy;
    use coverly_roms_lib::device_copy::CopyAnswer;
    use coverly_roms_lib::device_kept::{KeptCard, KeptGame};
    use coverly_roms_lib::device_out::{ChangeView, RemovalView};

    let out = PlannedOut {
        id: "dg1".into(),
        game: Some("g1".into()),
        title: "Copper Fields".into(),
        system: "snes".into(),
        rel: "roms/snes/Copper Fields.sfc".into(),
        is_folder: false,
        files: vec![OutFile {
            rel: "roms/snes/Copper Fields.sfc".into(),
            size: 2_097_152,
            mtime_ns: 1_700_000_000_000_000_000,
        }],
        dirs: Vec::new(),
        pictures: Vec::new(),
        stays: [
            StaysWhy::Save,
            StaysWhy::Licence,
            StaysWhy::Bios,
            StaysWhy::Shared {
                title: "Aurora Tales".into(),
            },
            StaysWhy::Unknown,
        ]
        .into_iter()
        .map(|why| Stays {
            rel: "roms/snes/Copper Fields.srm".into(),
            why,
        })
        .collect(),
        in_list: None,
        sure: Sure::Same,
        library_cut: false,
    };
    let not_out = [
        NotOut::NotThere,
        NotOut::UnknownFiles {
            count: 3,
            names: vec!["mine.dat".into()],
        },
        NotOut::Nothing,
        NotOut::Unreadable,
        NotOut::MayBeLibrary,
        NotOut::NoRoomToKeep { bytes: 900 },
    ];
    let not_changed = [
        NotChanged::NotAnother,
        NotChanged::Out {
            why: NotOut::Unreadable,
        },
        NotChanged::New {
            why: LeftOut::Offline {
                root_id: "r1".into(),
            },
        },
        NotChanged::NoRoom { needs: 9, free: 4 },
    ];
    let removal = RemovalView {
        token: "3".into(),
        plan: RemovalPlan {
            storage: "s1".into(),
            games: vec![
                out.clone(),
                PlannedOut {
                    sure: Sure::Compare,
                    stays: Vec::new(),
                    ..out.clone()
                },
                PlannedOut {
                    sure: Sure::Keep {
                        why: KeepWhy::NotInLibrary,
                    },
                    stays: Vec::new(),
                    ..out.clone()
                },
            ],
            left: (not_out.into_iter())
                .map(|why| NotOutGame {
                    id: "dg2".into(),
                    title: "Aurora Tales".into(),
                    system: "ps3".into(),
                    why,
                })
                .collect(),
            counts: OutCounts {
                same: 1,
                compare: 1,
                keep: 1,
                only: 1,
            },
            frees: 6_291_456,
            keeps: 2_097_152,
            may_keep: 2_097_152,
            computer_free: Some(64_000_000_000),
            lists_stay: vec![("snes".into(), CopyWhy::UnsavedList)],
            stamp: "41".into(),
        },
        question: None,
    };
    let change = ChangeView {
        token: "4".into(),
        plan: ChangePlan {
            storage: "s1".into(),
            changes: [
                Order::Both,
                Order::OldFirst {
                    why: ApartWhy::NoRoom,
                },
                Order::OldFirst {
                    why: ApartWhy::SameFolder,
                },
            ]
            .into_iter()
            .map(|order| PlannedChange {
                out: PlannedOut {
                    stays: Vec::new(),
                    ..out.clone()
                },
                new: PlannedGame {
                    in_list: None,
                    of: Default::default(),
                    game: "g1".into(),
                    title: "Copper Fields".into(),
                    system: "snes".into(),
                    files: vec![PlannedFile {
                        root_id: "r1".into(),
                        from: "SNES/Copper Fields (Rev 1).sfc".into(),
                        to: "roms/snes/Copper Fields (Rev 1).sfc".into(),
                        size: 2_097_152,
                        mtime_ns: 1_700_000_000_000_000_000,
                        entry: None,
                    }],
                    new_folder: None,
                    renamed: None,
                    warn: Vec::new(),
                },
                pictures: Vec::new(),
                order,
                other_format: false,
                listed: None,
            })
            .collect(),
            left: (not_changed.into_iter())
                .map(|why| NotChangedGame {
                    id: "dg2".into(),
                    title: "Aurora Tales".into(),
                    system: "ps3".into(),
                    why,
                })
                .collect(),
            lists_stay: Vec::new(),
            stamp: "42".into(),
        },
        question: None,
    };
    json!({
        "removal": removal,
        "removal_answers": [
            CopyAnswer::<RemovalView>::Started,
            CopyAnswer::Expired { plan: Box::new(removal.clone()) },
        ],
        "change": change,
        "keep_whys": [
            KeepWhy::NotInLibrary, KeepWhy::Offline, KeepWhy::Differs, KeepWhy::Incomplete,
            KeepWhy::NotApart,
        ],
        "out_whys": [
            OutWhy::Changed, OutWhy::InUse, OutWhy::MayBeLibrary, OutWhy::LibraryChanged,
            OutWhy::NoRoomToKeep, OutWhy::NotKept, OutWhy::CardRefused,
        ],
        "back_whys": [
            BackWhy::NameTaken, BackWhy::Nowhere, BackWhy::Away { root_id: "r1".into() },
            BackWhy::CardRefused, BackWhy::NewStays { why: NewWhy::Changed },
            BackWhy::NewStays { why: NewWhy::OnlyCopy },
            BackWhy::NewStays { why: NewWhy::Waiting },
            BackWhy::NewStays { why: NewWhy::InUse },
        ],
        "kept": [KeptCard {
            job: "20261225T101500Z-9e72-0011".into(),
            device: Some("d1".into()),
            nickname: Some("RG Rotate".into()),
            games: vec![KeptGame {
                title: "Copper Fields".into(),
                system: "snes".into(),
                bytes: 2_097_152,
                only_copy: true,
            }],
            bytes: 2_097_160,
            only_bytes: 2_097_160,
            lost: 1,
            unnamed: 1,
            paused: false,
            undone: false,
            created_at: Some("2026-12-25T10:15:00Z".into()),
        }],
        "emptied": Emptied { files: 2, bytes: 900 },
    })
}

/// Copying to a device (devices spec §11.4).
fn device_copy_samples() -> Value {
    use coverly_core::devices::change::ChangeWhy;
    use coverly_core::devices::copy::{CopyWhy, Paused};
    use coverly_core::devices::leave::CardFace;
    use coverly_core::devices::plan::{
        ByRa, DevicePlan, LeftGame, LeftOut, NeverTally, NoPictures, PackedEntry, PictureTally,
        PlannedFile, PlannedGame, Warn,
    };
    use coverly_core::devices::put_back::{BackWhy, NewWhy, StaysOff};
    use coverly_core::devices::remove::OutWhy;
    use coverly_core::devices::space::Space;
    use coverly_roms_lib::device_copy::{
        CopyAnswer, CopyEnd, CopyKind, CopyPlan, CopyQuestion, CopyState, DeviceCopyView,
        NotCopied, NotTaken, Task,
    };

    let question = CopyQuestion {
        nickname: "RG Rotate".into(),
        face: CardFace {
            name: Some("ROMS".into()),
            total: Some(64_000_000_000),
            free: Some(18_200_000_000),
            games: vec!["Aurora Tales".into()],
        },
        task: Task::Copy,
        undo: None,
        pictures: 0,
        only_covers: true,
        sure: false,
    };
    let file = |text: &str| text.to_string();
    let left = [
        LeftOut::Hidden { ext: "cia".into() },
        LeftOut::NoFolder,
        LeftOut::AskFolder {
            proposed: "SNES".into(),
        },
        LeftOut::TooBig {
            file: file("a.iso"),
        },
        LeftOut::BadName {
            file: file("a?.gba"),
        },
        LeftOut::NameTaken {
            path: file("roms/a.gba"),
        },
        LeftOut::NameInCopy {
            path: file("roms/a.gba"),
        },
        LeftOut::FolderFull,
        LeftOut::Incomplete { file: None },
        LeftOut::Licence,
        LeftOut::NeedsExtracting,
        LeftOut::Encrypted,
        LeftOut::NotOneGame,
        LeftOut::Unreadable,
        LeftOut::Offline {
            root_id: "r1".into(),
        },
        LeftOut::Missing,
        LeftOut::Held,
        LeftOut::ToDecide,
    ];
    let plan = CopyPlan {
        token: "1".into(),
        plan: DevicePlan {
            storage: "s1".into(),
            games: vec![PlannedGame {
                in_list: None,
                of: Default::default(),
                game: "g1".into(),
                title: "Copper Fields".into(),
                system: "snes".into(),
                files: vec![PlannedFile {
                    root_id: "r1".into(),
                    from: "SNES/Copper Fields.zip".into(),
                    to: "roms/snes/Copper Fields.sfc".into(),
                    size: 2_097_152,
                    mtime_ns: 1_700_000_000_000_000_000,
                    entry: Some(PackedEntry {
                        index: 0,
                        name: "Copper Fields.sfc".into(),
                        crc32: Some(7),
                        packed: 1_048_576,
                    }),
                }],
                new_folder: None,
                renamed: Some("Copper Fields.sfc".into()),
                warn: vec![
                    Warn::ShowsNotKnown,
                    Warn::NotOnAndroid { ext: "zso".into() },
                    Warn::Extracted,
                ],
            }],
            pictures: Vec::new(),
            lists: vec!["snes".into()],
            by_ra: vec![ByRa {
                game: "g1".into(),
                title: "Copper Fields".into(),
                system: "snes".into(),
                instead_of: "Copper Fields (Rev 1)".into(),
            }],
            bad_lists: vec!["gba".into()],
            unsaved_lists: vec!["nes".into()],
            console_unseen: true,
            art: PictureTally {
                covers: 1,
                others: 2,
                taken: 3,
                without: 4,
                offered: 5,
                none: Some(NoPictures::Memory),
            },
            left: (left.into_iter())
                .map(|why| LeftGame {
                    game: "g2".into(),
                    title: "Aurora Tales".into(),
                    system: "3ds".into(),
                    why,
                })
                .collect(),
            never: NeverTally {
                licences: 2,
                bios: 1,
                saves: 0,
            },
            space: Space {
                games: 1,
                adds: 2_097_152,
                need: 12_582_912,
                free: Some(18_200_000_000),
                total: Some(64_000_000_000),
                sure: true,
                ..Space::default()
            },
            stamp: "40".into(),
        },
        question: Some(question.clone()),
        large: false,
        tried: false,
    };
    let view = DeviceCopyView {
        id: "d1".into(),
        nickname: "RG Rotate".into(),
        kind: CopyKind::Copy,
        task: Task::Copy,
        both: false,
        state: CopyState::Running,
        game: 3,
        games: 12,
        title: "Copper Fields".into(),
        bytes: 1_000,
        total: 2_000,
        end: None,
        error: None,
    };
    json!({
        "tasks": [Task::Copy, Task::Remove, Task::Change, Task::Bring],
        "plan": plan,
        "answers": [
            CopyAnswer::<CopyPlan>::Started,
            CopyAnswer::Expired { plan: Box::new(plan.clone()) },
            CopyAnswer::<CopyPlan>::Ask {
                token: "2".into(),
                question: CopyQuestion { undo: Some(7), pictures: 5, sure: true, ..question },
            },
            CopyAnswer::<CopyPlan>::NotDoneHere { there: 1, of: 6 },
        ],
        "views": [
            view.clone(),
            DeviceCopyView { state: CopyState::Finishing, ..view.clone() },
            DeviceCopyView {
                kind: CopyKind::Undo,
                state: CopyState::Ended,
                end: Some(CopyEnd {
                    job: "20261225-101500-000000000".into(),
                    of: 12,
                    done: vec!["Copper Fields".into()],
                    not_taken: vec![
                        NotTaken {
                            title: "Lunar Harbor".into(),
                            why: ChangeWhy::Out { why: OutWhy::InUse },
                        },
                        NotTaken {
                            title: "Copper Fields".into(),
                            why: ChangeWhy::Copy { why: CopyWhy::Missing },
                        },
                        NotTaken {
                            title: "Aurora Tales".into(),
                            why: ChangeWhy::NoRoom,
                        },
                    ],
                    kept: 1,
                    stayed: vec!["Roms/GBA/A.gba".into()],
                    not_back: vec![StaysOff {
                        title: "Lunar Harbor".into(),
                        system: "gba".into(),
                        why: BackWhy::NewStays { why: NewWhy::OnlyCopy },
                    }],
                    failed: vec![NotCopied {
                        title: "Aurora Tales".into(),
                        why: CopyWhy::ReadBack,
                    }],
                    left: 4,
                    paused: Some(Paused::Library { root_id: "r1".into() }),
                    library: Some("Disco".into()),
                    pictures: 9,
                    pictures_failed: vec![NotCopied {
                        title: "Copper Fields".into(),
                        why: CopyWhy::Unreadable,
                    }],
                    pictures_left: 2,
                    pictures_kept: vec!["Ember Harbor".into()],
                    lists_failed: vec![NotCopied {
                        title: "gba".into(),
                        why: CopyWhy::BadList,
                    }],
                    lists_kept: vec![NotCopied {
                        title: "snes".into(),
                        why: CopyWhy::UnsavedList,
                    }],
                    ..CopyEnd::default()
                }),
                ..view.clone()
            },
            DeviceCopyView {
                state: CopyState::Ended,
                error: Some(IpcError::DeviceNotConnected),
                ..view
            },
        ],
        "pauses": [
            Paused::Card, Paused::CardFailed, Paused::Full, Paused::ReadOnly,
            Paused::ComputerFull, Paused::Library { root_id: "r1".into() }, Paused::Stopped,
        ],
        "whys": [
            CopyWhy::Missing, CopyWhy::Changed, CopyWhy::Unreadable, CopyWhy::NameTaken,
            CopyWhy::BadName, CopyWhy::TooBig, CopyWhy::FolderFull, CopyWhy::ReadBack, CopyWhy::BadList,
            CopyWhy::UnsavedList, CopyWhy::NoBackup,
        ],
    })
}

#[test]
fn device_views_match_the_shared_sample() {
    let expected: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.sample.json")).unwrap();
    for (key, value) in device_samples().as_object().unwrap() {
        assert_eq!(
            value,
            &expected[key.as_str()],
            "sample `{key}`:\n{}",
            serde_json::to_string_pretty(value).unwrap()
        );
    }
}

/// Prints the device samples (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn print_device_samples() {
    println!(
        "{}",
        serde_json::to_string_pretty(&device_samples()).unwrap()
    );
}

#[test]
fn rust_reads_the_shared_device_requests() {
    use coverly_core::devices::choice::{ChoicePart, Take};
    use coverly_core::devices::draft::Draft;
    use coverly_core::devices::overview::{Only, OverviewQuery};
    use coverly_core::devices::view::{Decision, RowsQuery, Status, Todo};
    use coverly_roms_lib::device_choice::ChoiceOf;
    use coverly_roms_lib::devices::{
        AddDevice, Answer, CardFileAction, DecideGames, DeviceChange, PickGames,
    };
    let req: Value =
        serde_json::from_str(include_str!("../../src/ipc/contract.requests.json")).unwrap();
    let add: AddDevice = serde_json::from_value(req["device_add"].clone()).unwrap();
    assert_eq!(add.places[0].role, "roms");
    assert_eq!(add.systems[0].folder.as_deref(), Some("PS1"));
    assert!(add.other_card && !add.is_copy && !add.other_folder && add.card_file);
    let change: DeviceChange = serde_json::from_value(req["device_update"].clone()).unwrap();
    assert_eq!(change.nickname.as_deref(), Some("RG SP"));
    assert!(change.profile_id.is_none() && change.places.is_empty());
    let query: RowsQuery = serde_json::from_value(req["device_rows_query"].clone()).unwrap();
    assert_eq!(query.status, Some(Status::OnlyLibrary));
    assert_eq!((query.offset, query.limit, query.by_size), (200, 200, true));
    assert_eq!((query.todo, query.chosen), (None, false));
    let lists: Vec<OverviewQuery> =
        serde_json::from_value(req["devices_overview_queries"].clone()).unwrap();
    let only: Vec<Only> = lists.iter().map(|q| q.only.clone()).collect();
    let all = [
        Only::All,
        Only::In("d1".into()),
        Only::Nowhere,
        Only::OnlyOnDevices,
        Only::Different,
    ];
    assert_eq!(only, all);
    assert_eq!(
        (lists[0].system.as_deref(), &*lists[0].text),
        (Some("gba"), "a")
    );
    let todos: Vec<Todo> = serde_json::from_value(req["device_todos"].clone()).unwrap();
    let all = [
        Todo::ToCopy,
        Todo::ToUpdate,
        Todo::Lacking,
        Todo::ToDecide,
        Todo::Held,
    ];
    assert_eq!(todos, all);
    let named: PickGames = serde_json::from_value(req["device_pick_games"].clone()).unwrap();
    assert!(named.take && named.filter.is_none());
    assert_eq!(named.games, ["g1"]);
    assert_eq!(named.answer.parts, [(ChoicePart::Updates, Take::Latest)]);
    assert_eq!(named.answer.items, [("DLC/Extra.nsp".into(), false)]);
    let all: PickGames = serde_json::from_value(req["device_pick_filter"].clone()).unwrap();
    let filter = all.filter.unwrap();
    assert!(!all.take && all.games.is_empty());
    assert_eq!(
        (filter.stamp.as_str(), filter.query.todo),
        ("3f", Some(Todo::ToCopy))
    );
    assert_eq!(filter.except, ["g2"]);
    let one: DecideGames = serde_json::from_value(req["device_decide_games"].clone()).unwrap();
    assert_eq!((one.games.len(), one.filter), (1, None));
    assert_eq!(one.seen.map(|f| f.stamp).as_deref(), Some("3f"));
    assert_eq!(one.decision, Decision::KeepTheirs);
    let all: DecideGames = serde_json::from_value(req["device_decide_filter"].clone()).unwrap();
    assert_eq!(all.filter.map(|f| f.stamp).as_deref(), Some("3f"));
    assert_eq!(all.decision, Decision::Both);
    let of: ChoiceOf = serde_json::from_value(req["device_choice_games"].clone()).unwrap();
    assert_eq!((of.games.len(), of.filter), (1, None));
    let of: ChoiceOf = serde_json::from_value(req["device_choice_filter"].clone()).unwrap();
    assert_eq!(of.filter.map(|f| f.stamp).as_deref(), Some("3f"));
    let draft: Draft = serde_json::from_value(req["device_draft"].clone()).unwrap();
    assert_eq!(draft.games, ["g1", "g2"]);
    assert_eq!(draft.all, [(ChoicePart::Dlc, Take::No)]);
    assert_eq!(draft.own[0].1.items, [("DLC/Extra.nsp".into(), true)]);
    assert!(draft.next && !draft.keep);
    let rule = &req["device_rule"];
    let part: ChoicePart = serde_json::from_value(rule["part"].clone()).unwrap();
    assert_eq!(part, ChoicePart::Extras("manuals".into()));
    let take: Option<Take> = serde_json::from_value(rule["take"].clone()).unwrap();
    assert_eq!(take, Some(Take::All));
    let answers: Vec<Answer> = serde_json::from_value(req["device_answers"].clone()).unwrap();
    assert_eq!(answers.len(), 5);
    let actions: Vec<CardFileAction> =
        serde_json::from_value(req["device_card_file_actions"].clone()).unwrap();
    assert_eq!(actions.len(), 4);
    let job: coverly_roms_lib::device_copy::JobRequest =
        serde_json::from_value(req["device_job"].clone()).unwrap();
    assert!(job.only_what_matches && job.token.as_deref() == Some("2"));
    let out = |key: &str| -> coverly_roms_lib::device_out::OutGames {
        serde_json::from_value(req[key].clone()).unwrap()
    };
    let named = out("device_out_games");
    assert_eq!(named.games, ["dg1"]);
    assert!(named.only_known && named.filter.is_none());
    let all = out("device_out_filter");
    assert_eq!(all.except, ["dg2"]);
    assert!(!all.only_known && all.filter.unwrap().there);

    use coverly_core::devices::both::{Answer as Said, Conflict};
    use coverly_roms_lib::device_bring::{BothAnswers, BringGames};
    let named: BringGames = serde_json::from_value(req["device_bring_games"].clone()).unwrap();
    assert_eq!(named.of.games, ["dg1"]);
    assert_eq!(named.also_incomplete, ["dg1"]);
    assert!(named.of.filter.is_none() && named.other_name.is_empty());
    let all: BringGames = serde_json::from_value(req["device_bring_filter"].clone()).unwrap();
    assert_eq!(all.of.filter.unwrap().status, Some(Status::OnlyDevice));
    assert_eq!(
        (all.of.except, all.other_name),
        (vec!["dg2".into()], vec!["dg3".into()])
    );
    let said: BothAnswers = serde_json::from_value(req["device_both_answers"].clone()).unwrap();
    assert_eq!(said.of_kind[&Conflict::OnlyDevice], Said::Bring);
    assert_eq!(said.of_game["dg1"], Said::BringOtherName);
    assert!(said.seen.unwrap()[&Conflict::OnlyDevice].contains("dg1"));
}
