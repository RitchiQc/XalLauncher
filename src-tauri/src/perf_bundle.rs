//! Pack performance installable en un clic pour une instance Fabric donnée.
//!
//! Le manifeste `perf-bundle.json` (racine du dépôt) liste des profils
//! (`vulkan`, `vulkan-shaders`) et les mods Modrinth à installer, plus les jars
//! locaux Xaltar (XalVulkan, XalOptimizer) à copier depuis `<stockage>/local-mods/<version>/`.

use crate::error::{AppError, Result};
use crate::graphics;
use crate::models::{GraphicsMode, Instance, InstanceInput, Loader, ProgressEvent};
use crate::providers::{curseforge, modrinth};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use tauri::{AppHandle, Emitter};

const BUNDLE_JSON: &str = include_str!("../../perf-bundle.json");

#[derive(Debug, Clone, Deserialize)]
struct Bundle {
    #[allow(dead_code)]
    schema: u32,
    #[allow(dead_code)]
    id: String,
    minecraft: Vec<String>,
    #[allow(dead_code)]
    loader: String,
    profiles: Vec<Profile>,
    #[serde(default)]
    local: Vec<LocalMod>,
    #[serde(default)]
    manual: Vec<ManualMod>,
}

#[derive(Debug, Clone, Deserialize)]
struct Profile {
    key: String,
    label: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    extends: Option<String>,
    #[serde(default)]
    required: Vec<Entry>,
    #[serde(default)]
    optional: Vec<Entry>,
    #[serde(default)]
    experimental: Vec<Entry>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    slug: String,
    #[serde(default)]
    mod_id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    note: String,
    #[serde(default = "default_provider")]
    provider: String,
}

fn default_provider() -> String {
    "modrinth".to_string()
}

impl Entry {
    fn is_curseforge(&self) -> bool {
        self.provider.eq_ignore_ascii_case("curseforge")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMod {
    id: String,
    name: String,
    #[serde(default)]
    file: String,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualMod {
    slug: String,
    name: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    note: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleEntry {
    slug: String,
    name: String,
    version: String,
    note: String,
    group: String,
    installed: bool,
    provider: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    key: String,
    label: String,
    description: String,
    entries: Vec<BundleEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleInfo {
    supported: bool,
    minecraft: String,
    profiles: Vec<ProfileInfo>,
    local: Vec<BundleEntry>,
    manual: Vec<ManualMod>,
    local_dir: String,
    /// Mods installés qui ne seront pas transférés (incompatibles Vulkan).
    excluded: Vec<graphics::ExcludedMod>,
    /// Clé CurseForge disponible pour installer les mods CurseForge du pack.
    curseforge_ready: bool,
}

/// Catalogue du pack sans instance (création d'une instance XalPackPerf).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BundleCatalog {
    minecraft: String,
    profiles: Vec<ProfileInfo>,
    local_dir: String,
    curseforge_ready: bool,
}

/// Rapport de conversion d'une instance en XalPackPerf.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConvertReport {
    pub instance: Instance,
    pub installed: Vec<String>,
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
    pub local_copied: Vec<String>,
    pub local_missing: Vec<String>,
    /// Mods écartés du transfert (non compatibles Vulkan).
    pub excluded: Vec<graphics::ExcludedMod>,
    /// Jars déplacés vers `mods-disabled/`.
    pub disabled_files: Vec<String>,
    pub backup: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    installed: Vec<String>,
    skipped: Vec<String>,
    failed: Vec<String>,
    local_copied: Vec<String>,
    local_missing: Vec<String>,
}

#[derive(Debug, Clone, Default)]
struct Flat {
    required: Vec<Entry>,
    optional: Vec<Entry>,
    experimental: Vec<Entry>,
}

fn bundle() -> Result<Bundle> {
    serde_json::from_str(BUNDLE_JSON)
        .map_err(|error| AppError::new(format!("Manifeste du pack performance invalide : {error}")))
}

fn merge(target: &mut Vec<Entry>, source: &[Entry]) {
    for entry in source {
        if !target.iter().any(|existing| existing.slug == entry.slug) {
            target.push(entry.clone());
        }
    }
}

/// Aplatit un profil en suivant la chaîne `extends` (parent d'abord).
fn flatten(bundle: &Bundle, key: &str) -> Result<Flat> {
    let mut chain = Vec::new();
    let mut current = Some(key.to_string());
    while let Some(name) = current {
        if chain.len() > 8 {
            return Err(AppError::new("Profils du pack performance en boucle"));
        }
        let profile = bundle
            .profiles
            .iter()
            .find(|profile| profile.key == name)
            .ok_or_else(|| AppError::new(format!("Profil de pack inconnu : {name}")))?;
        chain.push(profile);
        current = profile.extends.clone();
    }
    let mut flat = Flat::default();
    for profile in chain.iter().rev() {
        merge(&mut flat.required, &profile.required);
        merge(&mut flat.optional, &profile.optional);
        merge(&mut flat.experimental, &profile.experimental);
    }
    Ok(flat)
}

fn supports(bundle: &Bundle, instance: &crate::models::Instance) -> bool {
    instance.loader == Loader::Fabric
        && bundle
            .minecraft
            .iter()
            .any(|version| version == &instance.version_id)
}

fn emit_progress(app: &AppHandle, label: &str, current: u64, total: u64) {
    let _ = app.emit(
        "download-progress",
        ProgressEvent {
            operation: "perf",
            label,
            current,
            total,
        },
    );
}

fn collect_ids(entries: &[Entry], ids: &mut HashSet<String>) {
    for entry in entries {
        if !entry.mod_id.is_empty() {
            ids.insert(entry.mod_id.to_ascii_lowercase());
        }
        ids.insert(entry.slug.to_ascii_lowercase());
    }
}

/// Identifiants (mod id + slug) fournis par le pack : jamais écartés du transfert.
fn pack_mod_ids(bundle: &Bundle, profiles: &[String]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for key in profiles {
        if let Ok(flat) = flatten(bundle, key) {
            collect_ids(&flat.required, &mut ids);
            collect_ids(&flat.optional, &mut ids);
            collect_ids(&flat.experimental, &mut ids);
        }
    }
    for module in &bundle.local {
        ids.insert(module.id.to_ascii_lowercase());
    }
    ids
}

fn filter_excluded(
    excluded: Vec<graphics::ExcludedMod>,
    pack_ids: &HashSet<String>,
) -> Vec<graphics::ExcludedMod> {
    excluded
        .into_iter()
        .filter(|item| !pack_ids.contains(&item.id.to_ascii_lowercase()))
        .collect()
}

/// Identifiants de mods et noms de fichiers présents dans `mods/`.
fn installed_index(game_dir: &Path) -> (HashSet<String>, Vec<String>) {
    let ids = graphics::read_mods(game_dir)
        .into_iter()
        .map(|module| module.id.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    let files = fs::read_dir(game_dir.join("mods"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().to_ascii_lowercase())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    (ids, files)
}

fn is_installed(entry: &Entry, ids: &HashSet<String>, files: &[String]) -> bool {
    if !entry.mod_id.is_empty() && ids.contains(&entry.mod_id.to_ascii_lowercase()) {
        return true;
    }
    let compact = entry
        .slug
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    files.iter().any(|file| file.contains(&compact))
}

fn local_installed(local: &LocalMod, files: &[String]) -> bool {
    let prefix = if local.file.is_empty() {
        local.id.to_ascii_lowercase()
    } else {
        local.file.to_ascii_lowercase()
    };
    files.iter().any(|file| file.starts_with(&prefix))
}

fn local_dir(root: &Path, version_id: &str) -> String {
    root.join("local-mods")
        .join(version_id)
        .to_string_lossy()
        .into()
}

fn build_entries(flat: &Flat, index: Option<&(HashSet<String>, Vec<String>)>) -> Vec<BundleEntry> {
    let mut entries = Vec::new();
    for (group, list) in [
        ("required", &flat.required),
        ("optional", &flat.optional),
        ("experimental", &flat.experimental),
    ] {
        for entry in list {
            entries.push(BundleEntry {
                slug: entry.slug.clone(),
                name: entry.name.clone(),
                version: entry.version.clone(),
                note: entry.note.clone(),
                group: group.to_string(),
                installed: index.is_some_and(|(ids, files)| is_installed(entry, ids, files)),
                provider: entry.provider.clone(),
            });
        }
    }
    entries
}

#[tauri::command]
pub fn perf_bundle_info(id: String, state: tauri::State<'_, crate::AppState>) -> Result<BundleInfo> {
    let instance = state.store.instance(&id)?;
    let bundle = bundle()?;
    let game_dir = state.store.game_dir(&id);
    let (ids, files) = installed_index(&game_dir);
    let index = (ids, files.clone());
    let profiles = bundle
        .profiles
        .iter()
        .map(|profile| {
            let flat = flatten(&bundle, &profile.key).unwrap_or_default();
            ProfileInfo {
                key: profile.key.clone(),
                label: profile.label.clone(),
                description: profile.description.clone(),
                entries: build_entries(&flat, Some(&index)),
            }
        })
        .collect();
    let local = bundle
        .local
        .iter()
        .map(|module| BundleEntry {
            slug: module.id.clone(),
            name: module.name.clone(),
            version: String::new(),
            note: module.note.clone(),
            group: "local".to_string(),
            installed: local_installed(module, &files),
            provider: "local".to_string(),
        })
        .collect();
    let local_dir = local_dir(state.store.root(), &instance.version_id);
    let _ = fs::create_dir_all(&local_dir);
    let keys: Vec<String> = bundle.profiles.iter().map(|item| item.key.clone()).collect();
    let pack_ids = pack_mod_ids(&bundle, &keys);
    let (_, excluded) = graphics::partition_mods(
        &instance.version_id,
        &graphics::read_mods(&game_dir),
        false,
    );
    Ok(BundleInfo {
        supported: supports(&bundle, &instance),
        minecraft: instance.version_id.clone(),
        profiles,
        local,
        manual: bundle.manual.clone(),
        local_dir,
        excluded: filter_excluded(excluded, &pack_ids),
        curseforge_ready: crate::secrets::curseforge_key()
            .map(|key| key.is_some())
            .unwrap_or(false),
    })
}

#[tauri::command]
pub fn perf_bundle_catalog(state: tauri::State<'_, crate::AppState>) -> Result<BundleCatalog> {
    let bundle = bundle()?;
    let minecraft = bundle.minecraft.first().cloned().unwrap_or_default();
    let profiles = bundle
        .profiles
        .iter()
        .map(|profile| {
            let flat = flatten(&bundle, &profile.key).unwrap_or_default();
            ProfileInfo {
                key: profile.key.clone(),
                label: profile.label.clone(),
                description: profile.description.clone(),
                entries: build_entries(&flat, None),
            }
        })
        .collect();
    let local_dir = local_dir(state.store.root(), &minecraft);
    let _ = fs::create_dir_all(&local_dir);
    Ok(BundleCatalog {
        minecraft,
        profiles,
        local_dir,
        curseforge_ready: crate::secrets::curseforge_key()
            .map(|key| key.is_some())
            .unwrap_or(false),
    })
}

async fn install_entry(
    entry: &Entry,
    id: &str,
    app: &AppHandle,
    state: &crate::AppState,
) -> Result<crate::models::ContentEntry> {
    if !entry.is_curseforge() {
        return modrinth::install_modrinth(entry.slug.clone(), id.to_string(), None, app.clone(), state)
            .await;
    }
    let hit = curseforge::resolve_slug(state, &entry.slug, "mod")
        .await?
        .ok_or_else(|| AppError::new(format!("Projet CurseForge introuvable : {}", entry.slug)))?;
    if hit.distribution_blocked {
        return Err(AppError::new(format!(
            "L’auteur de {} interdit le téléchargement via l’API CurseForge : installez-le depuis curseforge.com",
            hit.title
        )));
    }
    curseforge::install_curseforge(hit.project_id, id.to_string(), None, app.clone(), state).await
}

fn copy_local(module: &LocalMod, source: &Path, mods_dir: &Path, report: &mut InstallReport) {
    let prefix = if module.file.is_empty() {
        module.id.to_ascii_lowercase()
    } else {
        module.file.to_ascii_lowercase()
    };
    let found = fs::read_dir(source).ok().and_then(|entries| {
        entries
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                name.starts_with(&prefix)
                    && path
                        .extension()
                        .map(|extension| extension.eq_ignore_ascii_case("jar"))
                        .unwrap_or(false)
            })
    });
    let Some(path) = found else {
        report.local_missing.push(module.name.clone());
        return;
    };
    if fs::create_dir_all(mods_dir).is_err() {
        report.local_missing.push(module.name.clone());
        return;
    }
    let Some(file_name) = path.file_name().map(|name| name.to_os_string()) else {
        report.local_missing.push(module.name.clone());
        return;
    };
    match fs::copy(&path, mods_dir.join(file_name)) {
        Ok(_) => report.local_copied.push(module.name.clone()),
        Err(_) => report.local_missing.push(module.name.clone()),
    }
}

async fn install_profile(
    id: &str,
    profile: &str,
    optional: &[String],
    experimental: bool,
    app: AppHandle,
    state: &crate::AppState,
) -> Result<InstallReport> {
    let instance = state.store.instance(id)?;
    let bundle = bundle()?;
    if !supports(&bundle, &instance) {
        return Err(AppError::new(format!(
            "Le pack performance n’est pas disponible pour Minecraft {} ({:?})",
            instance.version_id, instance.loader
        )));
    }
    let flat = flatten(&bundle, profile)?;
    let mut selected: Vec<&Entry> = flat.required.iter().collect();
    for entry in &flat.optional {
        if optional.iter().any(|slug| slug == &entry.slug) {
            selected.push(entry);
        }
    }
    if experimental {
        for entry in &flat.experimental {
            selected.push(entry);
        }
    }

    let mut report = InstallReport::default();
    let total = selected.len() as u64;
    emit_progress(&app, "Installation des mods du pack", 0, total.max(1));
    let mut done = 0u64;
    for entry in selected {
        match install_entry(entry, id, &app, state).await {
            Ok(installed) => report.installed.push(installed.file_name),
            Err(error) if error.message.contains("déjà installé") => {
                report.skipped.push(entry.slug.clone())
            }
            Err(error) => report.failed.push(format!("{} — {}", entry.slug, error.message)),
        }
        done += 1;
        emit_progress(&app, "Installation des mods du pack", done, total.max(1));
    }

    let game_dir = state.store.game_dir(id);
    let source = state
        .store
        .root()
        .join("local-mods")
        .join(&instance.version_id);
    let mods_dir = game_dir.join("mods");
    let local_total = bundle.local.len() as u64;
    emit_progress(&app, "Copie des jars locaux", 0, local_total.max(1));
    let mut local_done = 0u64;
    for module in &bundle.local {
        copy_local(module, &source, &mods_dir, &mut report);
        local_done += 1;
        emit_progress(&app, "Copie des jars locaux", local_done, local_total.max(1));
    }

    Ok(report)
}

/// Fichiers de `mods/` contenant au moins un mod écarté.
fn excluded_jar_files(game_dir: &Path, excluded: &[graphics::ExcludedMod]) -> Vec<String> {
    if excluded.is_empty() {
        return Vec::new();
    }
    graphics::read_mod_jars(game_dir)
        .into_iter()
        .filter(|jar| {
            jar.mods
                .iter()
                .any(|module| excluded.iter().any(|item| item.id == module.id))
        })
        .map(|jar| jar.file_name)
        .collect()
}

/// Déplace des jars de `mods/` vers `mods-disabled/` (réversible, non chargé par Fabric).
fn disable_jars(game_dir: &Path, files: &[String]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let mods_dir = game_dir.join("mods");
    let disabled_dir = game_dir.join("mods-disabled");
    fs::create_dir_all(&disabled_dir)?;
    for name in files {
        let source = mods_dir.join(name);
        if !source.is_file() {
            continue;
        }
        let destination = disabled_dir.join(name);
        if destination.exists() {
            let _ = fs::remove_file(&destination);
        }
        if fs::rename(&source, &destination).is_err() {
            fs::copy(&source, &destination)?;
            let _ = fs::remove_file(&source);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn install_perf_bundle(
    id: String,
    profile: String,
    optional: Vec<String>,
    experimental: bool,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<InstallReport> {
    install_profile(&id, &profile, &optional, experimental, app, &state).await
}

/// Transforme une instance existante en instance XalPackPerf : clone optionnel,
/// sauvegarde optionnelle, mise à l'écart des mods incompatibles Vulkan (déplacés
/// dans `mods-disabled/`), installation du pack puis réglages (Vulkan, performance).
#[tauri::command]
pub async fn convert_instance_to_perf(
    id: String,
    profile: String,
    optional: Vec<String>,
    experimental: bool,
    duplicate: bool,
    backup: bool,
    strict: bool,
    apply_settings: bool,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<ConvertReport> {
    let source = state.store.instance(&id)?;
    let bundle = bundle()?;
    if !supports(&bundle, &source) {
        return Err(AppError::new(format!(
            "Le pack performance n’est pas disponible pour Minecraft {} ({:?})",
            source.version_id, source.loader
        )));
    }
    flatten(&bundle, &profile)?;

    let mut backup_name = None;
    let target = if duplicate {
        emit_progress(&app, "Copie de l'instance", 0, 1);
        let store = state.store.clone();
        let source_id = id.clone();
        let app_clone = app.clone();
        tokio::task::spawn_blocking(move || {
            crate::instances::clone_instance_with_progress(
                &store,
                &source_id,
                "— XalPackPerf",
                &|current, total| {
                    emit_progress(&app_clone, "Copie de l'instance", current, total);
                },
            )
        })
        .await
        .map_err(|error| AppError::new(error.to_string()))??
    } else {
        if backup {
            emit_progress(&app, "Sauvegarde des mondes", 0, 1);
            let store = state.store.clone();
            let source_id = id.clone();
            let label = format!("Avant XalPackPerf ({profile})");
            let app_clone = app.clone();
            let entry = tokio::task::spawn_blocking(move || {
                crate::backup::create_zip_with_progress(
                    &store,
                    &source_id,
                    label,
                    Some(&mut |current, total| {
                        emit_progress(&app_clone, "Sauvegarde des mondes", current, total);
                    }),
                )
            })
            .await
            .map_err(|error| AppError::new(error.to_string()))??;
            backup_name = Some(entry.name);
        }
        source.clone()
    };

    emit_progress(&app, "Mise à l'écart des mods incompatibles", 0, 1);
    let game_dir = state.store.game_dir(&target.id);
    let (_, excluded) =
        graphics::partition_mods(&target.version_id, &graphics::read_mods(&game_dir), strict);
    let keys = vec![profile.clone()];
    let excluded = filter_excluded(excluded, &pack_mod_ids(&bundle, &keys));
    let jars = excluded_jar_files(&game_dir, &excluded);
    disable_jars(&game_dir, &jars)?;
    emit_progress(&app, "Mise à l'écart des mods incompatibles", 1, 1);

    let report =
        install_profile(&target.id, &profile, &optional, experimental, app.clone(), &state).await?;

    emit_progress(&app, "Application des réglages", 0, 1);
    let mut instance = target;
    if apply_settings {
        instance.modules.performance = true;
        let xalvulkan = report
            .local_copied
            .iter()
            .any(|name| name.eq_ignore_ascii_case("XalVulkan"));
        if graphics::supports_vulkan(&instance.version_id) || xalvulkan {
            instance.graphics_mode = GraphicsMode::Vulkan;
        }
        instance.perf_profile = Some(profile);
        let mut instances = state.store.instances()?;
        if let Some(existing) = instances.iter_mut().find(|item| item.id == instance.id) {
            *existing = instance.clone();
            state.store.save_instances(&instances)?;
        }
    }
    emit_progress(&app, "Application des réglages", 1, 1);

    Ok(ConvertReport {
        instance,
        installed: report.installed,
        skipped: report.skipped,
        failed: report.failed,
        local_copied: report.local_copied,
        local_missing: report.local_missing,
        excluded,
        disabled_files: jars,
        backup: backup_name,
    })
}

/// Crée une instance neuve XalPackPerf (Fabric + version du pack) et y installe le pack.
#[tauri::command]
pub async fn create_perf_instance(
    name: Option<String>,
    profile: String,
    optional: Vec<String>,
    experimental: bool,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<ConvertReport> {
    let bundle = bundle()?;
    let version = bundle
        .minecraft
        .first()
        .cloned()
        .ok_or_else(|| AppError::new("Manifeste du pack sans version Minecraft"))?;
    flatten(&bundle, &profile)?;
    emit_progress(&app, "Création de l'instance", 0, 1);
    let loaders = crate::versions::loader_versions(&state, Loader::Fabric, &version).await?;
    let loader_version = loaders
        .iter()
        .find(|item| item.stable)
        .or_else(|| loaders.first())
        .map(|item| item.version.clone())
        .ok_or_else(|| {
            AppError::new(format!(
                "Aucune version Fabric disponible pour Minecraft {version}"
            ))
        })?;
    let mut modules = crate::models::ModuleState::default();
    modules.performance = true;
    modules.performance_jvm = true;
    let input = InstanceInput {
        name: name
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "XalPackPerf".to_string()),
        version_id: version.clone(),
        loader: Loader::Fabric,
        loader_version: Some(loader_version),
        color: crate::models::default_color(),
        memory_min: crate::models::default_min_memory(),
        memory_max: crate::models::default_memory(),
        resolution_width: crate::models::default_width(),
        resolution_height: crate::models::default_height(),
        fullscreen: false,
        close_on_launch: false,
        java_path: None,
        java_major: None,
        jvm_arguments: String::new(),
        server_address: None,
        modules,
        graphics_mode: GraphicsMode::Auto,
    };
    let mut instance = crate::instances::create_instance_in_store(input, &state.store)?;
    emit_progress(&app, "Création de l'instance", 1, 1);

    let report =
        install_profile(&instance.id, &profile, &optional, experimental, app.clone(), &state).await?;

    emit_progress(&app, "Application des réglages", 0, 1);
    instance.modules.performance = true;
    instance.perf_profile = Some(profile);
    let xalvulkan = report
        .local_copied
        .iter()
        .any(|name| name.eq_ignore_ascii_case("XalVulkan"));
    if graphics::supports_vulkan(&instance.version_id) || xalvulkan {
        instance.graphics_mode = GraphicsMode::Vulkan;
    }
    let mut instances = state.store.instances()?;
    if let Some(existing) = instances.iter_mut().find(|item| item.id == instance.id) {
        *existing = instance.clone();
        state.store.save_instances(&instances)?;
    }
    emit_progress(&app, "Application des réglages", 1, 1);

    Ok(ConvertReport {
        instance,
        installed: report.installed,
        skipped: report.skipped,
        failed: report.failed,
        local_copied: report.local_copied,
        local_missing: report.local_missing,
        excluded: Vec::new(),
        disabled_files: Vec::new(),
        backup: None,
    })
}

/// Ouvre le dossier des jars locaux (`local-mods/<version>/`) dans l'explorateur.
#[tauri::command]
pub fn open_perf_local_dir(id: String, state: tauri::State<'_, crate::AppState>) -> Result<()> {
    let instance = state.store.instance(&id)?;
    let path = state
        .store
        .root()
        .join("local-mods")
        .join(&instance.version_id);
    fs::create_dir_all(&path)?;
    #[cfg(target_os = "windows")]
    std::process::Command::new("explorer").arg(&path).spawn()?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open").arg(&path).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open").arg(&path).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        bundle, disable_jars, excluded_jar_files, filter_excluded, flatten, is_installed, local_dir,
        pack_mod_ids, Entry,
    };

    #[test]
    fn manifest_parses_and_profiles_resolve() {
        let bundle = bundle().unwrap();
        assert!(bundle.minecraft.iter().any(|version| version == "1.21.11"));
        let flat = flatten(&bundle, "vulkan").unwrap();
        assert!(flat.required.iter().any(|entry| entry.slug == "sodium"));
        assert!(flat.experimental.iter().any(|entry| entry.slug == "c2me-fabric"));
        // Le profil shaders hérite du profil Vulkan et ajoute Iris.
        let shaders = flatten(&bundle, "vulkan-shaders").unwrap();
        assert!(shaders.required.iter().any(|entry| entry.slug == "sodium"));
        assert!(shaders.required.iter().any(|entry| entry.slug == "iris"));
        assert!(!shaders
            .required
            .iter()
            .any(|entry| entry.slug == "c2me-fabric"));
    }

    #[test]
    fn unknown_profile_is_rejected() {
        let bundle = bundle().unwrap();
        assert!(flatten(&bundle, "nope").is_err());
    }

    #[test]
    fn manifest_declares_curseforge_provider_for_modernfix() {
        let bundle = bundle().unwrap();
        let flat = flatten(&bundle, "vulkan").unwrap();
        let modernfix = flat
            .required
            .iter()
            .find(|entry| entry.slug == "modernfix")
            .expect("ModernFix doit être requis");
        assert!(modernfix.is_curseforge());
        assert!(bundle.manual.is_empty());
    }

    #[test]
    fn pack_mods_are_never_excluded() {
        let bundle = bundle().unwrap();
        let ids = pack_mod_ids(&bundle, &["vulkan".to_string()]);
        assert!(ids.contains("sodium"));
        let excluded = vec![crate::graphics::ExcludedMod {
            id: "sodium".into(),
            name: "Sodium".into(),
            version: "0.8.15".into(),
            reason: "needs_patch".into(),
        }];
        assert!(filter_excluded(excluded, &ids).is_empty());
    }

    #[test]
    fn matches_installed_mods_by_id_or_file_name() {
        let entry = Entry {
            slug: "ferrite-core".into(),
            mod_id: "ferritecore".into(),
            name: "FerriteCore".into(),
            version: String::new(),
            note: String::new(),
            provider: "modrinth".into(),
        };
        let ids: std::collections::HashSet<String> =
            ["ferritecore".to_string()].into_iter().collect();
        assert!(is_installed(&entry, &ids, &[]));

        let empty = std::collections::HashSet::new();
        assert!(is_installed(
            &entry,
            &empty,
            &["ferritecore-8.2.0-fabric.jar".to_string()]
        ));
        assert!(!is_installed(
            &entry,
            &empty,
            &["sodium-fabric-0.8.15+mc1.21.11.jar".to_string()]
        ));
    }

    #[test]
    fn local_dir_points_at_the_version_folder() {
        let path = local_dir(std::path::Path::new("C:/root"), "1.21.11");
        assert!(path.ends_with("local-mods\\1.21.11") || path.ends_with("local-mods/1.21.11"));
    }

    #[test]
    fn incompatible_jars_are_moved_to_mods_disabled() {
        use std::io::Write;
        let directory = tempfile::tempdir().unwrap();
        let game_dir = directory.path().join("game");
        let mods_dir = game_dir.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let voxy = mods_dir.join("voxy-0.4.0.jar");
        let writer = std::fs::File::create(&voxy).unwrap();
        let mut zip = zip::ZipWriter::new(writer);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"schemaVersion":1,"id":"voxy","version":"0.4.0"}"#)
            .unwrap();
        zip.finish().unwrap();
        let lithium = mods_dir.join("lithium-0.21.4.jar");
        std::fs::write(&lithium, b"not a jar").unwrap();

        let mods = crate::graphics::read_mods(&game_dir);
        let (_, excluded) = crate::graphics::partition_mods("26.2", &mods, false);
        assert_eq!(excluded.len(), 1);
        assert_eq!(excluded[0].id, "voxy");
        let files = excluded_jar_files(&game_dir, &excluded);
        assert_eq!(files, vec!["voxy-0.4.0.jar".to_string()]);
        disable_jars(&game_dir, &files).unwrap();
        assert!(!voxy.exists());
        assert!(game_dir.join("mods-disabled").join("voxy-0.4.0.jar").is_file());
        assert!(lithium.is_file());
    }
}

