//! Pack performance installable en un clic pour une instance Fabric donnée.
//!
//! Le manifeste `perf-bundle.json` (racine du dépôt) liste des profils
//! (`vulkan`, `vulkan-shaders`) et les mods Modrinth à installer, plus les jars
//! locaux Xaltar (XalVulkan, XalOptimizer) à copier depuis `<stockage>/local-mods/<version>/`.

use crate::error::{AppError, Result};
use crate::graphics;
use crate::models::{GraphicsMode, Instance, Loader};
use crate::providers::modrinth;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use tauri::AppHandle;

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

#[tauri::command]
pub fn perf_bundle_info(id: String, state: tauri::State<'_, crate::AppState>) -> Result<BundleInfo> {
    let instance = state.store.instance(&id)?;
    let bundle = bundle()?;
    let game_dir = state.store.game_dir(&id);
    let (ids, files) = installed_index(&game_dir);
    let profiles = bundle
        .profiles
        .iter()
        .map(|profile| {
            let flat = flatten(&bundle, &profile.key).unwrap_or_default();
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
                        installed: is_installed(entry, &ids, &files),
                    });
                }
            }
            ProfileInfo {
                key: profile.key.clone(),
                label: profile.label.clone(),
                description: profile.description.clone(),
                entries,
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
        })
        .collect();
    Ok(BundleInfo {
        supported: supports(&bundle, &instance),
        minecraft: instance.version_id.clone(),
        profiles,
        local,
        manual: bundle.manual.clone(),
        local_dir: local_dir(state.store.root(), &instance.version_id),
        excluded: graphics::partition_mods(
            &instance.version_id,
            &graphics::read_mods(&game_dir),
            false,
        )
        .1,
    })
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
    let mut slugs: Vec<String> = flat.required.iter().map(|entry| entry.slug.clone()).collect();
    for entry in &flat.optional {
        if optional.iter().any(|slug| slug == &entry.slug) {
            slugs.push(entry.slug.clone());
        }
    }
    if experimental {
        for entry in &flat.experimental {
            slugs.push(entry.slug.clone());
        }
    }

    let mut report = InstallReport::default();
    for slug in slugs {
        match modrinth::install_modrinth(slug.clone(), id.to_string(), None, app.clone(), state).await {
            Ok(entry) => report.installed.push(entry.file_name),
            Err(error) if error.message.contains("déjà installé") => report.skipped.push(slug),
            Err(error) => report.failed.push(format!("{slug} — {}", error.message)),
        }
    }

    let game_dir = state.store.game_dir(id);
    let source = state
        .store
        .root()
        .join("local-mods")
        .join(&instance.version_id);
    let mods_dir = game_dir.join("mods");
    for module in &bundle.local {
        let prefix = if module.file.is_empty() {
            module.id.to_ascii_lowercase()
        } else {
            module.file.to_ascii_lowercase()
        };
        let found = fs::read_dir(&source).ok().and_then(|entries| {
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
            continue;
        };
        if fs::create_dir_all(&mods_dir).is_err() {
            report.local_missing.push(module.name.clone());
            continue;
        }
        let Some(file_name) = path.file_name().map(|name| name.to_os_string()) else {
            report.local_missing.push(module.name.clone());
            continue;
        };
        match fs::copy(&path, mods_dir.join(file_name)) {
            Ok(_) => report.local_copied.push(module.name.clone()),
            Err(_) => report.local_missing.push(module.name.clone()),
        }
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
        crate::instances::clone_instance(&state.store, &id, "— XalPackPerf")?
    } else {
        if backup {
            let entry = crate::backup::create_zip(
                &state.store,
                &id,
                format!("Avant XalPackPerf ({profile})"),
            )?;
            backup_name = Some(entry.name);
        }
        source.clone()
    };

    let game_dir = state.store.game_dir(&target.id);
    let (_, excluded) =
        graphics::partition_mods(&target.version_id, &graphics::read_mods(&game_dir), strict);
    let jars = excluded_jar_files(&game_dir, &excluded);
    disable_jars(&game_dir, &jars)?;

    let report = install_profile(&target.id, &profile, &optional, experimental, app, &state).await?;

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

#[cfg(test)]
mod tests {
    use super::{bundle, disable_jars, excluded_jar_files, flatten, is_installed, local_dir, Entry};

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
    fn matches_installed_mods_by_id_or_file_name() {
        let entry = Entry {
            slug: "ferrite-core".into(),
            mod_id: "ferritecore".into(),
            name: "FerriteCore".into(),
            version: String::new(),
            note: String::new(),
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

