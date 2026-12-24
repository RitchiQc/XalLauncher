mod auth;
mod backup;
mod branding;
mod browser;
mod content;
mod content_meta;
mod crash;
mod discord;
mod discord_conflicts;
mod download;
mod error;
mod gc_scan;
mod github;
mod graphics;
mod hang;
mod hardware;
mod horizon;
mod horizon_servers;
mod http;
mod instances;
mod java;
mod launch;
mod loaders;
mod models;
mod mod_scan;
mod modpacks;
mod modules;
mod options;
mod pack_index;
mod perf_bundle;
mod providers;
mod secrets;
mod servers;
mod skins;
mod storage;
mod store;
mod transfer;
mod updates;
mod verify;
mod versions;
mod zip_remote;

use std::collections::HashMap;
use std::process::Child;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::Manager;

pub struct AppState {
    pub store: store::Store,
    pub client: reqwest::Client,
    pub processes: Arc<Mutex<HashMap<String, Arc<Mutex<Child>>>>>,
    pub auth_cancel: AtomicBool,
    pub(crate) hash_cache: Mutex<HashMap<std::path::PathBuf, providers::cross::CachedHashes>>,
    pub discord: Arc<discord::Discord>,
}

impl AppState {
    fn new() -> Self {
        let store = store::Store::new().expect("Impossible d’initialiser le stockage XalLauncher");
        store.migrate_gc_default();
        store.migrate_performance_auto();
        let discord = Arc::new(discord::Discord::new(store.clone()));
        Self {
            store,
            client: http::client().expect("Impossible d’initialiser le client réseau"),
            processes: Arc::new(Mutex::new(HashMap::new())),
            auth_cancel: AtomicBool::new(false),
            hash_cache: Mutex::new(HashMap::new()),
            discord,
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter("xallauncher=info")
        .init();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppState::new())
        .setup(|app| {
            let root = app.state::<AppState>().store.root().to_path_buf();
            let _ = app.asset_protocol_scope().allow_directory(root, true);
            let store = app.state::<AppState>().store.clone();
            tauri::async_runtime::spawn_blocking(move || content_meta::migrate_all(&store));
            // Prend le créneau Rich Presence dès le démarrage : Discord ne retient que la
            // première application connectée, une session ouverte à l'ouverture d'un jeu
            // arrive trop tard face à Medal ou au CurseForge App.
            app.state::<AppState>().discord.bootstrap();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            store::get_settings,
            hardware::hardware_info,
            discord::discord_available,
            discord::discord_status,
            discord::discord_open_registered_games,
            discord_conflicts::discord_competitors,
            storage::storage_info,
            storage::change_storage_directory,
            storage::open_storage_folder,
            storage::restart_app,
            store::update_settings,
            auth::list_accounts,
            auth::begin_microsoft_login,
            auth::cancel_microsoft_login,
            browser::open_url_private,
            auth::remove_account,
            auth::refresh_account,
            auth::set_active_cape,
            skins::upload_skin,
            skins::reset_skin,
            versions::list_versions,
            versions::list_loader_versions,
            instances::list_instances,
            instances::create_instance,
            instances::update_instance,
            instances::duplicate_instance,
            instances::delete_instance,
            instances::open_instance_folder,
            instances::set_instance_icon,
            instances::instance_icon_path,
            graphics::instance_graphics_decision,
            launch::launch_instance,
            launch::stop_game,
            launch::force_kill_game,
            hang::capture_hang_dump,
            launch::running_games,
            launch::read_instance_log,
            gc_scan::read_gc_scan,
            providers::modrinth::search_modrinth,
            providers::modrinth::list_modrinth_versions,
            providers::modrinth::install_modrinth_project,
            providers::curseforge::search_curseforge,
            providers::curseforge::search_curseforge_by_slug,
            providers::curseforge::list_curseforge_versions,
            providers::curseforge::install_curseforge_project,
            providers::curseforge::curseforge_key_status,
            providers::curseforge::set_curseforge_api_key,
            providers::curseforge::clear_curseforge_api_key,
            providers::curseforge::test_curseforge_api_key,
            providers::curseforge::pack::install_curseforge_modpack,
            providers::curseforge::pack::inspect_curseforge_modpack,
            providers::horizon::search_horizon,
            providers::horizon::list_horizon_versions,
            providers::horizon::install_horizon_project,
            providers::horizon::install_horizon_modpack,
            providers::cross::cross_provider_matches,
            pack_index::modpack_contents,
            pack_index::list_pack_contents,
            pack_index::provider_projects,
            pack_index::list_categories,
            modules::gc_resolution,
            modules::performance_resolution,
            perf_bundle::perf_bundle_catalog,
            perf_bundle::perf_bundle_info,
            perf_bundle::scan_perf_mods,
            perf_bundle::restore_compatible_mods,
            perf_bundle::set_perf_selection,
            perf_bundle::install_perf_bundle,
            perf_bundle::convert_instance_to_perf,
            perf_bundle::create_perf_instance,
            perf_bundle::open_perf_local_dir,
            content::list_content,
            content::toggle_content,
            content::delete_content,
            content::import_content,
            content::import_contents,
            transfer::import::import_instance,
            transfer::import::import_instance_folder,
            transfer::export::export_instance,
            content::content_file_path,
            servers::list_servers,
            servers::upsert_server,
            servers::delete_server,
            servers::query_server,
            backup::list_backups,
            backup::create_backup,
            backup::restore_backup,
            backup::delete_backup,
            crash::diagnose_crash,
            verify::verify_instance,
            verify::repair_instance,
            updates::check_content_updates,
            updates::apply_content_updates,
            modpacks::import_modrinth_pack,
            modpacks::install_modrinth_modpack,
        ])
        .run(tauri::generate_context!())
        .expect("Erreur fatale de XalLauncher");
}
