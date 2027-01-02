//! Tauri shell of Coverly ROMs: a thin IPC layer over `coverly-core`.

pub mod dedupe;
pub mod device_bring;
pub mod device_choice;
pub mod device_copy;
pub mod device_follow;
pub mod device_kept;
pub mod device_out;
pub mod devices;
pub mod devices_overview;
pub mod error;
mod fullscreen;
pub mod integrations;
pub mod ipc;
pub mod jobs;
pub mod library;
pub mod library_db;
pub mod locations;
pub mod logging;
pub mod organize;
pub mod prefs;
pub mod profiles;
pub mod sources;
pub mod state;
pub mod storage;
pub mod update;

pub use coverly_core::credentials::keychain;
pub use ipc::{app_info, AppInfo, APP_NAME};

use coverly_core::paths::{config_dir, AppDirs};
use tauri::{Emitter, Manager};

/// Records an OS file drop under a token (part D D11, P-5) and tells the
/// webview its names, sizes and position: an Extras add copies only the
/// paths recorded here, never a path the webview sends.
fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    #[cfg(target_os = "macos")]
    if let tauri::WindowEvent::Resized(_) = event {
        fullscreen::keep_keys(window);
        return;
    }
    if let tauri::WindowEvent::Focused(true) = event {
        // Coming back to the app is when a drive was likely plugged in.
        if let Some(m) = window.try_state::<Monitor>() {
            if let Some(m) = m.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                m.wake();
            }
        }
        return;
    }
    if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, position }) = event {
        let Some(state) = window.try_state::<state::AppState>() else {
            return;
        };
        let dropped = state.extras_drop(
            paths.clone(),
            library::extras::DropPosition {
                x: position.x,
                y: position.y,
            },
        );
        let _ = window.emit(ipc::EXTRAS_DROP_EVENT, dropped);
    }
}

/// The location monitor, kept for the app's lifetime.
struct Monitor(std::sync::Mutex<Option<locations::LocationMonitor>>);

/// The app's managed state, for the monitor thread.
#[derive(Clone)]
pub(crate) struct AppHost(pub(crate) tauri::AppHandle);

impl locations::StateHost for AppHost {
    fn state(&self) -> &state::AppState {
        self.0.state::<state::AppState>().inner()
    }
}

/// Builds and runs the Tauri application.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let config = config_dir().ok_or("cannot find the app config folder")?;
            let dirs = AppDirs::resolve(None, None).ok_or("cannot find the app data folders")?;
            let state = state::AppState::new(config, jobs::FillConfig::new(dirs.cache, dirs.data))
                .with_credentials(std::sync::Arc::new(keychain::KeychainStore::new()));
            logging::init(&state.logs_dir(), state.settings().advanced.log_level);
            log::info!("Coverly ROMs {} started", env!("CARGO_PKG_VERSION"));
            // Staging folders of library imports a closed app never applied.
            coverly_core::library::export::remove_expired_staging(
                state.library_dir(),
                state::now_unix(),
            );
            let changed = app.handle().clone();
            state.on_achievements_changed(std::sync::Arc::new(move || {
                let _ = changed.emit(ipc::ACHIEVEMENTS_EVENT, ());
            }));
            let changed = app.handle().clone();
            state.on_integrations_changed(std::sync::Arc::new(move || {
                let _ = changed.emit(ipc::INTEGRATIONS_EVENT, ());
            }));
            app.manage(state);
            let emitter = app.handle().clone();
            let monitor = locations::LocationMonitor::start_with_devices(
                AppHost(app.handle().clone()),
                coverly_core::volumes::watch::os_watcher(),
                std::sync::Arc::new(move |event| {
                    let _ = emitter.emit(locations::LOCATIONS_EVENT, event);
                }),
                std::sync::Arc::new(ipc::TauriDeviceEvents(app.handle().clone())),
            );
            app.manage(Monitor(std::sync::Mutex::new(Some(monitor))));
            // The key comes from crates/coverly-core/updater.pub, never from
            // tauri.conf.json (which only holds CONF_PUBKEY_MARKER).
            let updates = update::UpdateManager::new(
                Box::new(update::PluginDriver::new(app.handle().clone())),
                coverly_core::update::release_pubkey().map(String::from),
                std::env::var(coverly_core::update::ENDPOINT_ENV)
                    .ok()
                    .filter(|v| !v.trim().is_empty()),
            );
            app.manage(updates);
            Ok(())
        })
        .on_window_event(on_window_event)
        .invoke_handler(tauri::generate_handler![
            ipc::app_info,
            ipc::window_fullscreen,
            ipc::set_window_fullscreen,
            integrations::integrations_view,
            integrations::integrations_status,
            integrations::check_service,
            integrations::test_integration,
            integrations::forget_integration,
            integrations::open_integration_help,
            ipc::open_library,
            ipc::recent_libraries,
            ipc::forget_recent_library,
            ipc::mounted_volumes,
            ipc::library_home,
            ipc::create_library,
            ipc::add_library_root,
            ipc::remove_library_root,
            ipc::locate_library_root,
            ipc::pick_library_root,
            ipc::open_library_root,
            ipc::open_my_library,
            ipc::refresh_location,
            ipc::probe_library_folder,
            ipc::create_library_structure,
            ipc::add_library_location,
            ipc::remove_library_location,
            ipc::list_devices,
            ipc::probe_device,
            ipc::add_device,
            ipc::update_device,
            ipc::device_card_file,
            ipc::forget_device,
            ipc::answer_device,
            ipc::read_device,
            ipc::stop_device_read,
            ipc::device_comparison,
            ipc::check_device_game,
            ipc::pair_device_game,
            ipc::pick_device_games,
            ipc::decide_device_games,
            ipc::device_choice,
            ipc::device_draft_space,
            ipc::take_device_draft,
            ipc::device_answers,
            ipc::set_device_rule,
            ipc::set_device_system_rule,
            ipc::set_device_system_goes,
            ipc::forget_device_system,
            ipc::forget_device_answers,
            ipc::set_device_item,
            ipc::game_on_devices,
            ipc::games_on_devices,
            ipc::devices_overview,
            ipc::plan_device_sync,
            ipc::apply_device_sync,
            ipc::plan_device_removal,
            ipc::apply_device_removal,
            ipc::plan_device_change,
            ipc::apply_device_change,
            ipc::plan_device_import,
            ipc::apply_device_import,
            ipc::plan_device_both,
            ipc::apply_device_both,
            ipc::kept_files,
            ipc::empty_kept_files,
            ipc::prefer_device_ra,
            ipc::close_device_sync,
            ipc::stop_device_sync,
            ipc::resume_device_sync,
            ipc::undo_device_sync,
            ipc::close_device_job,
            ipc::device_copy,
            ipc::eject_device,
            ipc::set_device_folder,
            ipc::device_templates,
            ipc::apply_device_template,
            ipc::save_device_template,
            ipc::delete_device_template,
            ipc::whole_library_space,
            ipc::take_whole_library,
            ipc::follow_device_collections,
            ipc::library_storage,
            ipc::set_main_location,
            ipc::set_location_rule,
            ipc::clear_location_rule,
            ipc::dismiss_disk_notice,
            ipc::location_problems,
            ipc::plan_move,
            ipc::apply_move,
            ipc::reclaim_suggestions,
            ipc::apply_reclaim,
            ipc::update_location_path,
            ipc::check_location_path,
            ipc::default_fresh_location,
            ipc::library_backups,
            ipc::restore_library_backup,
            ipc::library_settings,
            ipc::set_library_settings,
            ipc::read_art,
            ipc::identify_entry,
            ipc::reveal_entry,
            ipc::game_details,
            ipc::game_sheet,
            ipc::refresh_game_sheet,
            ipc::set_game_field,
            ipc::library_collections,
            ipc::library_game_facts,
            ipc::create_collection,
            ipc::update_collection,
            ipc::delete_collection,
            ipc::set_collection_members,
            ipc::order_collection,
            ipc::order_collections,
            ipc::convert_collection,
            ipc::set_showcase_shelves,
            ipc::undo_collection_change,
            ipc::export_collections,
            ipc::collection_export_conflicts,
            ipc::preview_collection_import,
            ipc::apply_collection_import,
            ipc::location_collection_count,
            ipc::library_tags,
            ipc::create_tag,
            ipc::rename_tag,
            ipc::delete_tag,
            ipc::tag_games,
            ipc::undo_tag_change,
            ipc::game_player,
            ipc::set_player_field,
            ipc::game_variants,
            ipc::set_game_variants,
            ipc::preview_play_import,
            ipc::apply_play_import,
            ipc::undo_play_import,
            ipc::ra_connect,
            ipc::achievement_badge,
            ipc::game_achievements,
            ipc::refresh_achievements,
            ipc::start_library_check,
            ipc::cancel_library_check,
            ipc::game_integrity,
            ipc::library_export_size,
            ipc::export_library,
            ipc::inspect_library_import,
            ipc::apply_library_import,
            ipc::undo_library_import,
            ipc::revert_game_field,
            ipc::set_game_ext_id,
            ipc::revert_game_ext_id,
            ipc::open_ext_id,
            ipc::read_kept_art,
            ipc::extras_list,
            ipc::extras_rename,
            ipc::extras_move,
            ipc::extras_trash,
            ipc::extras_set_tags,
            ipc::extras_forget,
            ipc::extras_category_create,
            ipc::extras_category_rename,
            ipc::extras_category_remove,
            ipc::extras_undo,
            ipc::extras_add_pick,
            ipc::extras_add_plan,
            ipc::extras_add_commit,
            ipc::extras_add_dropped,
            ipc::extras_add_cancel,
            ipc::extras_media,
            ipc::extras_read_text,
            ipc::extras_reveal,
            ipc::extras_open_external,
            ipc::set_default_revision,
            ipc::read_child_art,
            ipc::read_child_art_bytes,
            ipc::start_fill,
            ipc::check_fill_sources,
            ipc::fill_job,
            ipc::fill_job_items,
            ipc::decide_fill,
            ipc::run_fill,
            ipc::resume_fill,
            ipc::skip_fill_location,
            ipc::undo_library_structure,
            ipc::cancel_fill,
            ipc::candidate_art,
            ipc::undo_last_job,
            ipc::job_history,
            ipc::move_misplaced_covers,
            ipc::cancel_misplaced_covers,
            ipc::refresh_art_places,
            ipc::entry_candidates,
            ipc::entry_candidate_art,
            ipc::sgdb_games,
            ipc::set_sgdb_game,
            ipc::clear_entry_choice,
            ipc::set_entry_art,
            ipc::set_entry_art_from_file,
            ipc::remove_entry_art,
            ipc::library_images,
            ipc::count_library_images,
            ipc::library_image,
            ipc::library_image_thumb,
            ipc::remove_library_image,
            ipc::undo_remove_library_image,
            ipc::export_audit,
            ipc::export_job_report,
            ipc::get_settings,
            ipc::update_settings,
            ipc::reset_settings,
            ipc::open_config_folder,
            ipc::open_logs_folder,
            ipc::open_link,
            ipc::open_art_origin,
            ipc::open_credit,
            ipc::catalog_status,
            ipc::catalog_update,
            ipc::catalog_cancel,
            ipc::catalog_remove,
            ipc::catalog_icon,
            ipc::cache_usage,
            ipc::clear_cache,
            ipc::list_profiles,
            ipc::list_systems,
            ipc::save_profile,
            ipc::delete_profile,
            ipc::preview_profile,
            ipc::credential_status,
            ipc::set_credential,
            ipc::clear_credential,
            ipc::sources_info,
            ipc::test_source_key,
            ipc::search_entry_art,
            ipc::entry_search_art,
            ipc::set_entry_art_from_search,
            ipc::search_child_art,
            ipc::child_search_art,
            ipc::set_child_art_from_search,
            ipc::clear_identity_override,
            ipc::check_update,
            ipc::download_update,
            ipc::install_update,
            ipc::restart_app,
            ipc::probe_folder,
            ipc::organize_plan,
            ipc::organize_cancel,
            ipc::organize_export_plan,
            ipc::organize_child_thumb,
            ipc::organize_apply,
            ipc::organize_resume,
            ipc::organize_cancel_apply,
            ipc::organize_undo,
            ipc::dedupe_plan,
            ipc::dedupe_cancel,
            ipc::dedupe_regroup,
            ipc::dedupe_set_keeper,
            ipc::dedupe_skip_group,
            ipc::dedupe_skip_system,
            ipc::dedupe_reset_choices,
            ipc::dedupe_apply,
            ipc::dedupe_cancel_apply,
            ipc::dedupe_job,
            ipc::dedupe_art,
            ipc::dedupe_resume,
            ipc::dedupe_export_plan,
            ipc::reveal_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Coverly ROMs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_reports_name_and_versions() {
        let info = app_info();
        assert_eq!(info.name, "Coverly ROMs");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.core_version, coverly_core::VERSION);
    }

    #[test]
    fn app_info_names_the_platform() {
        let info = app_info();
        if ["macos", "windows", "linux"].contains(&std::env::consts::OS) {
            assert_eq!(info.platform, std::env::consts::OS);
        }
        assert!(!info.platform.is_empty());
    }

    #[test]
    fn list_systems_names_every_builtin_system_by_name() {
        let systems = ipc::list_systems();
        assert_eq!(
            systems.len(),
            coverly_core::systems::SystemDb::builtin().all().len()
        );
        let gba = systems.iter().find(|s| s.id == "gba").unwrap();
        assert_eq!(gba.name, "Game Boy Advance");
        let names: Vec<String> = systems.iter().map(|s| s.name.to_lowercase()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        let json = serde_json::to_value(gba).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "id": "gba",
                "name": "Game Boy Advance",
                "family": "handheld",
                "no_emulator": false,
                "pc_only": false
            })
        );
        let no_emulator: Vec<&str> = systems
            .iter()
            .filter(|s| s.no_emulator)
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(no_emulator, ["xboxseries"]);
        let family = |id: &str| systems.iter().find(|s| s.id == id).unwrap().family.clone();
        assert_eq!(family("ps2"), "console");
        assert_eq!(family("zxspectrum"), "computer");
        assert_eq!(family("mame"), "arcade");
        assert_eq!(family("wasm4"), "engine");
        let pc_only: Vec<&str> = systems
            .iter()
            .filter(|s| s.pc_only)
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(pc_only, ["typex"]);
        assert_eq!(family("typex"), "arcade");
        assert_eq!(family("cave3rd"), "arcade");
    }

    #[test]
    fn app_info_serializes_with_snake_case_fields() {
        let json = serde_json::to_value(app_info()).unwrap();
        assert_eq!(json["name"], "Coverly ROMs");
        assert!(json.get("core_version").is_some());
        assert_eq!(json["platform"], std::env::consts::OS);
    }
}
