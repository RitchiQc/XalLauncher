//! Pack performance installable en un clic pour une instance Fabric donnée.
//!
//! Le manifeste `perf-bundle.json` (racine du dépôt) liste des profils
//! (`vulkan`, `vulkan-shaders`) et les mods Modrinth à installer, plus les jars
//! locaux Xaltar (XalVulkan, XalOptimizer) à copier depuis `<stockage>/local-mods/<version>/`.

use crate::download::{download_file_with_checksum, Checksum};
use crate::error::{AppError, Result};
use crate::github;
use crate::graphics;
use crate::mod_scan::{self, ModScanResult};
use crate::models::{GraphicsMode, Instance, InstanceInput, Loader, ProgressEvent};
use crate::providers::{curseforge, modrinth};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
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
    /// Version minimale de Fabric Loader exigée par le pack.
    #[serde(default, alias = "min_loader")]
    min_loader: Option<String>,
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
    /// Composition GL → Vulkan 1:1 demandée par ce profil.
    #[serde(default)]
    compose: bool,
    /// Profil en Vulkan natif XalVulkan (Blaze3D + Sodium-Vulkan).
    #[serde(default)]
    native_vulkan: bool,
    /// Profil temporairement désactivé dans l'interface.
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    disabled_reason: String,
    /// Avertissement affiché pour ce profil (ex. perte de FPS attendue).
    #[serde(default)]
    warning: String,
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
    /// Identifiant fabric du mod (`mod_id` dans le manifeste, `modId` en JSON).
    #[serde(default, alias = "mod_id")]
    mod_id: String,
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    note: String,
    #[serde(default = "default_provider")]
    provider: String,
    /// Slugs de mods du pack incompatibles avec cette entrée (exclusivité).
    #[serde(default)]
    conflicts: Vec<String>,
    /// Version Modrinth exacte à installer (épingle un mod sur une version précise).
    #[serde(default, alias = "version_id")]
    version_id: Option<String>,
    /// Versions Modrinth imposées aux autres mods quand cette entrée est retenue.
    #[serde(default)]
    pins: HashMap<String, String>,
    /// Version minimale de Java exigée par ce mod (ex. C2ME : 25).
    #[serde(default, alias = "min_java")]
    min_java: Option<u32>,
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
    /// Dépôt GitHub (`propriétaire/nom`) d'où télécharger le jar.
    #[serde(default)]
    repo: String,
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
    /// Dépôt GitHub source pour les jars locaux (vide pour les mods).
    repo: String,
    /// Slugs incompatibles (exclusivité des optionnels).
    conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    key: String,
    label: String,
    description: String,
    compose: bool,
    native_vulkan: bool,
    disabled: bool,
    disabled_reason: String,
    warning: String,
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
    /// Mods optionnels du pack cochés pour cette instance.
    selected_optional: Vec<String>,
    /// Mods expérimentaux (alpha) activés pour cette instance.
    selected_experimental: bool,
    /// Profil du pack enregistré sur l'instance (`perfProfile`).
    selected_profile: Option<String>,
    /// Version de Fabric Loader de l'instance.
    loader_version: Option<String>,
    /// Version minimale de Fabric Loader exigée par le pack et les mods installés.
    min_loader: Option<String>,
    loader_ok: bool,
    /// Version de Java exigée par les mods installés.
    required_java: u32,
    java_ok: bool,
}

/// Prérequis du pack ajustés automatiquement (loader, Java) et réparations.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRequirements {
    pub loader_before: Option<String>,
    pub loader_after: Option<String>,
    pub loader_required: Option<String>,
    pub java_before: Option<u32>,
    pub java_after: Option<u32>,
    pub java_required: Option<u32>,
    /// Mods réinstallés à la version attendue (pins ou version du manifeste).
    pub repaired: Vec<String>,
    /// Jars en double écartés vers `mods-disabled/`.
    pub deduplicated: Vec<String>,
    pub warnings: Vec<String>,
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
    /// Mods écartés car incompatibles avec un autre mod retenu.
    pub conflicts: Vec<String>,
    /// Conflits `breaks` détectés entre mods installés (avertissements).
    pub warnings: Vec<String>,
    pub backup: Option<String>,
    /// Prérequis ajustés automatiquement après l'installation.
    pub requirements: Option<PackRequirements>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    installed: Vec<String>,
    skipped: Vec<String>,
    failed: Vec<String>,
    local_copied: Vec<String>,
    local_missing: Vec<String>,
    /// Mods écartés car incompatibles avec un autre mod retenu.
    conflicts: Vec<String>,
    /// Jars déplacés vers `mods-disabled/` parce qu'en conflit avec un mod retenu.
    disabled: Vec<String>,
    /// Conflits `breaks` détectés entre mods installés (avertissements).
    warnings: Vec<String>,
    /// Prérequis ajustés automatiquement après l'installation.
    requirements: Option<PackRequirements>,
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

fn version_parts(version: &str) -> Vec<u64> {
    version
        .trim()
        .split('.')
        .map(|piece| {
            piece
                .chars()
                .take_while(|character| character.is_ascii_digit())
                .collect::<String>()
        })
        .take_while(|piece| !piece.is_empty())
        .filter_map(|piece| piece.parse().ok())
        .collect()
}

/// `Some(parts)` seulement si la chaîne contient au moins un nombre.
fn version_parts_opt(version: &str) -> Option<Vec<u64>> {
    let parts = version_parts(version);
    (!parts.is_empty()).then_some(parts)
}

fn compare_versions(left: &[u64], right: &[u64]) -> std::cmp::Ordering {
    let length = left.len().max(right.len());
    for index in 0..length {
        let first = left.get(index).copied().unwrap_or(0);
        let second = right.get(index).copied().unwrap_or(0);
        if first != second {
            return first.cmp(&second);
        }
    }
    std::cmp::Ordering::Equal
}

fn version_at_least(current: &str, required: &[u64]) -> bool {
    compare_versions(&version_parts(current), required) != std::cmp::Ordering::Less
}

fn format_parts(parts: &[u64]) -> String {
    parts
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

fn max_parts(first: Option<Vec<u64>>, second: Option<Vec<u64>>) -> Option<Vec<u64>> {
    match (first, second) {
        (Some(left), Some(right)) => Some(if compare_versions(&left, &right).is_lt() {
            right
        } else {
            left
        }),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

/// Borne inférieure d'une exigence Fabric (`">=0.20.0"`, `"~0.20.1"`, `["^1", ">=2"]`).
fn requirement_bound(value: &serde_json::Value) -> Option<Vec<u64>> {
    let texts: Vec<&str> = match value {
        serde_json::Value::String(text) => vec![text.as_str()],
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(|item| item.as_str())
            .collect::<Vec<_>>(),
        _ => return None,
    };
    let mut best: Option<Vec<u64>> = None;
    for text in texts {
        for token in text.split_whitespace() {
            if token.starts_with('<') {
                continue;
            }
            let body = token
                .trim_start_matches(">=")
                .trim_start_matches("<=")
                .trim_start_matches('>')
                .trim_start_matches('=')
                .trim_start_matches('~')
                .trim_start_matches('^');
            if body.is_empty() || body == "*" {
                continue;
            }
            let parts = version_parts(body);
            if parts.is_empty() {
                continue;
            }
            best = max_parts(best, Some(parts));
        }
    }
    best
}

fn fabric_manifest(path: &Path) -> Option<serde_json::Value> {
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut raw = archive.by_name("fabric.mod.json").ok()?;
    let mut content = String::new();
    std::io::Read::read_to_string(&mut raw, &mut content).ok()?;
    serde_json::from_str(&content).ok()
}

/// Exigences minimales déclarées par les mods installés (`fabric.mod.json`) :
/// version de Fabric Loader et version de Java.
pub(crate) fn jar_requirements(game_dir: &Path) -> (Option<Vec<u64>>, Option<u64>) {
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return (None, None);
    };
    let mut loader: Option<Vec<u64>> = None;
    let mut java: Option<u64> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_jar = path
            .extension()
            .map(|extension| extension.eq_ignore_ascii_case("jar"))
            .unwrap_or(false);
        if !is_jar {
            continue;
        }
        let Some(value) = fabric_manifest(&path) else {
            continue;
        };
        let Some(depends) = value.get("depends").and_then(|item| item.as_object()) else {
            continue;
        };
        if let Some(found) = depends.get("fabricloader").and_then(requirement_bound) {
            loader = max_parts(loader, Some(found));
        }
        if let Some(found) = depends.get("java").and_then(requirement_bound) {
            let major = found.first().copied().unwrap_or(0);
            if major > 0 {
                java = Some(java.map_or(major, |current| current.max(major)));
            }
        }
    }
    (loader, java)
}

/// Garde-fou au lancement : un mod installé exige un loader ou un Java plus récent.
pub(crate) fn check_requirements(
    instance: &Instance,
    game_dir: &Path,
    java_major: u64,
) -> Result<()> {
    let (loader, java) = jar_requirements(game_dir);
    if let Some(required) = loader {
        if instance.loader == Loader::Fabric {
            let current = instance.loader_version.clone().unwrap_or_default();
            if !current.is_empty() && !version_at_least(&current, &required) {
                return Err(AppError::new(format!(
                    "Un mod installé exige Fabric Loader {} ou supérieur (instance en {current}). Modifiez l’instance (Version du modloader) ou relancez l’installation du pack performance.",
                    format_parts(&required)
                )));
            }
        }
    }
    if let Some(required) = java {
        if java_major < required {
            return Err(AppError::new(format!(
                "Un mod installé exige Java {required} ou supérieur (Java {java_major} sélectionné). Choisissez Java {required} dans Modifier l’instance ou relancez l’installation du pack performance.",
            )));
        }
    }
    Ok(())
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


/// Profil en Vulkan natif XalVulkan (Blaze3D + Sodium-Vulkan).
fn profile_native_vulkan(bundle: &Bundle, key: &str) -> bool {
    bundle
        .profiles
        .iter()
        .find(|profile| profile.key == key)
        .is_some_and(|profile| profile.native_vulkan)
}

/// Profil en Vulkan natif XalVulkan (accessible au lanceur).
pub(crate) fn is_native_vulkan_profile(key: &str) -> bool {
    bundle()
        .ok()
        .is_some_and(|bundle| profile_native_vulkan(&bundle, key))
}

/// Raison de désactivation d'un profil (lui-même ou un parent `extends`).
fn profile_disabled_reason(bundle: &Bundle, key: &str) -> Option<String> {
    let mut current = Some(key.to_string());
    let mut depth = 0;
    while let Some(name) = current {
        if depth > 8 {
            break;
        }
        depth += 1;
        let Some(profile) = bundle.profiles.iter().find(|profile| profile.key == name) else {
            break;
        };
        if profile.disabled {
            let reason = profile.disabled_reason.trim();
            return Some(if reason.is_empty() {
                format!("Le profil {} est temporairement désactivé", profile.label)
            } else {
                reason.to_string()
            });
        }
        current = profile.extends.clone();
    }
    None
}

fn ensure_profile_enabled(bundle: &Bundle, key: &str) -> Result<()> {
    if let Some(reason) = profile_disabled_reason(bundle, key) {
        return Err(AppError::new(reason));
    }
    Ok(())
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

/// Minuscules sans séparateurs : `Cull-Fewer_Leaves` → `cullfewerleaves`.
fn compact(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn is_installed(entry: &Entry, ids: &HashSet<String>, files: &[String]) -> bool {
    if !entry.mod_id.is_empty() && ids.contains(&entry.mod_id.to_ascii_lowercase()) {
        return true;
    }
    let compact_slug = compact(&entry.slug);
    if compact_slug.is_empty() {
        return false;
    }
    files
        .iter()
        .any(|file| compact(file).contains(&compact_slug) || file.contains(&compact_slug))
}

/// Préfixe de fichier d'un jar local (`xalvulkan`, `xaloptimizer`).
fn local_prefix(module: &LocalMod) -> String {
    if module.file.is_empty() {
        module.id.to_ascii_lowercase()
    } else {
        module.file.to_ascii_lowercase()
    }
}

fn local_installed(local: &LocalMod, files: &[String]) -> bool {
    let prefix = local_prefix(local);
    files
        .iter()
        .any(|file| file.starts_with(&prefix) && file.ends_with(".jar"))
}

/// Versions Minecraft acceptées par un jar local : `1.21.11`, et `26.1` pour `26.1.x`.
fn local_targets(version_id: &str) -> Vec<String> {
    let mut targets = vec![version_id.to_string()];
    let parts: Vec<&str> = version_id.split('.').collect();
    if parts.len() == 3
        && parts[0]
            .parse::<u32>()
            .map(|major| major >= 26)
            .unwrap_or(false)
    {
        targets.push(format!("{}.{}", parts[0], parts[1]));
    }
    targets
}

/// `true` pour `xalvulkan-0.11.1+1.21.11.jar` (hors sources/dev/javadoc).
fn matches_local_jar(name: &str, prefix: &str, version_id: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with(prefix) || !lower.ends_with(".jar") {
        return false;
    }
    if ["-sources.jar", "-dev.jar", "-javadoc.jar"]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
    {
        return false;
    }
    local_targets(version_id)
        .iter()
        .any(|target| lower.ends_with(&format!("+{}.jar", target.to_ascii_lowercase())))
}

fn jar_version_key(name: &str, prefix: &str) -> Vec<u64> {
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix(prefix).unwrap_or(&lower);
    let rest = rest.trim_start_matches('-');
    let main = rest
        .split('+')
        .next()
        .unwrap_or(rest)
        .trim_end_matches(".jar");
    main.split('.')
        .map(|part| {
            part.chars()
                .take_while(|character| character.is_ascii_digit())
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .collect()
}

/// Jar le plus récent correspondant au préfixe et à la version Minecraft.
fn find_local_jar(dir: &Path, prefix: &str, version_id: &str) -> Option<PathBuf> {
    let mut candidates: Vec<(Vec<u64>, PathBuf)> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .map(|name| matches_local_jar(&name.to_string_lossy(), prefix, version_id))
                .unwrap_or(false)
        })
        .map(|path| {
            let key = jar_version_key(
                &path.file_name().unwrap_or_default().to_string_lossy(),
                prefix,
            );
            (key, path)
        })
        .collect();
    candidates.sort_by(|left, right| right.0.cmp(&left.0));
    candidates.into_iter().next().map(|(_, path)| path)
}

fn local_dir(root: &Path, version_id: &str) -> String {
    root.join("local-mods")
        .join(version_id)
        .to_string_lossy()
        .into()
}

/// Supprime du cache `local-mods/<version>/` les anciennes versions du même mod local
/// (même préfixe et même cible Minecraft), en conservant le jar sélectionné.
fn cleanup_old_local_jars(cache_dir: &Path, prefix: &str, version_id: &str, keep: &Path) {
    let keep_name = keep.file_name().map(|name| name.to_string_lossy().to_string());
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if Some(&name) == keep_name.as_ref() {
            continue;
        }
        if matches_local_jar(&name, prefix, version_id) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Purge les archives ZIP GitHub des anciens jars locaux (le jar extrait reste dans local-mods).
fn cleanup_old_local_archives(root: &Path, prefix: &str) {
    let dir = root.join("cache").join("github");
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if lower.starts_with(prefix) && lower.ends_with(".zip") {
            let _ = fs::remove_file(path);
        }
    }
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
                repo: String::new(),
                conflicts: entry.conflicts.clone(),
            });
        }
    }
    entries
}

#[tauri::command]
pub fn perf_bundle_info(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<BundleInfo> {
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
                compose: profile.compose,
                native_vulkan: profile.native_vulkan,
                disabled: profile.disabled,
                disabled_reason: profile.disabled_reason.clone(),
                warning: profile.warning.clone(),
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
            repo: module.repo.clone(),
            conflicts: Vec::new(),
        })
        .collect();
    let local_dir = local_dir(state.store.root(), &instance.version_id);
    let _ = fs::create_dir_all(&local_dir);
    let keys: Vec<String> = bundle
        .profiles
        .iter()
        .map(|item| item.key.clone())
        .collect();
    let pack_ids = pack_mod_ids(&bundle, &keys);
    let (_, excluded) =
        graphics::partition_mods(&instance.version_id, &graphics::read_mods(&game_dir), false);
    let (jar_loader, jar_java) = jar_requirements(&game_dir);
    let required_loader = max_parts(
        bundle.min_loader.as_deref().and_then(version_parts_opt),
        jar_loader.clone(),
    );
    let default_java = crate::modules::default_java_major(&instance.version_id) as u32;
    let required_java = default_java.max(jar_java.unwrap_or(0) as u32);
    let loader_ok = required_loader
        .as_ref()
        .map(|required| {
            instance
                .loader_version
                .as_deref()
                .is_some_and(|current| version_at_least(current, required))
        })
        .unwrap_or(true);
    let java_ok = instance.java_major.unwrap_or(default_java) >= required_java;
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
        selected_optional: instance.perf_optional.clone(),
        selected_experimental: instance.perf_experimental,
        selected_profile: instance.perf_profile.clone(),
        loader_version: instance.loader_version.clone(),
        min_loader: required_loader.as_ref().map(|parts| format_parts(parts)),
        loader_ok,
        required_java,
        java_ok,
    })
}

/// Enregistre l'état On/Off des mods optionnels et expérimentaux pour une instance.
#[tauri::command]
pub fn set_perf_selection(
    id: String,
    optional: Vec<String>,
    experimental: bool,
    state: tauri::State<'_, crate::AppState>,
) -> Result<()> {
    let bundle = bundle()?;
    let selected = sanitize_optional(&optional, &optional_slugs(&bundle));
    let mut instances = state.store.instances()?;
    let Some(instance) = instances.iter_mut().find(|item| item.id == id) else {
        return Err(AppError::new("Instance introuvable"));
    };
    instance.perf_optional = selected;
    instance.perf_experimental = experimental;
    state.store.save_instances(&instances)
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
                compose: profile.compose,
                native_vulkan: profile.native_vulkan,
                disabled: profile.disabled,
                disabled_reason: profile.disabled_reason.clone(),
                warning: profile.warning.clone(),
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

/// Versions Modrinth imposées par les entrées retenues (version_id + pins).
fn selection_overrides(selected: &[&Entry]) -> HashMap<String, String> {
    let mut overrides: HashMap<String, String> = HashMap::new();
    for entry in selected {
        let pinned = entry
            .version_id
            .clone()
            .or_else(|| entry.pins.get(&entry.slug).cloned());
        if let Some(version_id) = pinned {
            overrides.entry(entry.slug.clone()).or_insert(version_id);
        }
    }
    for entry in selected {
        for (slug, version_id) in &entry.pins {
            overrides
                .entry(slug.clone())
                .or_insert_with(|| version_id.clone());
        }
    }
    overrides
}

async fn install_entry(
    entry: &Entry,
    id: &str,
    app: &AppHandle,
    state: &crate::AppState,
    version_id: Option<&str>,
) -> Result<crate::models::ContentEntry> {
    if !entry.is_curseforge() {
        return modrinth::install_modrinth(
            entry.slug.clone(),
            id.to_string(),
            version_id.map(str::to_string),
            app.clone(),
            state,
        )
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

/// Copie un jar local dans `mods/` en retirant les versions précédentes du même mod.
fn copy_local(module: &LocalMod, source: &Path, mods_dir: &Path, report: &mut InstallReport) {
    let prefix = local_prefix(module);
    if fs::create_dir_all(mods_dir).is_err() {
        report.local_missing.push(module.name.clone());
        return;
    }
    let Some(file_name) = source.file_name().map(|name| name.to_os_string()) else {
        report.local_missing.push(module.name.clone());
        return;
    };
    let new_name = file_name.to_string_lossy().to_ascii_lowercase();
    if let Ok(entries) = fs::read_dir(mods_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with(&prefix) && name.ends_with(".jar") && name != new_name {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    match fs::copy(source, mods_dir.join(file_name)) {
        Ok(_) => report.local_copied.push(module.name.clone()),
        Err(_) => report.local_missing.push(module.name.clone()),
    }
}

async fn release_checksum(
    state: &crate::AppState,
    release: &github::Release,
    file_name: &str,
) -> Option<Checksum> {
    let sums = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case("SHA256SUMS"))?;
    let text = github::asset_text(&state.client, &sums.url).await.ok()?;
    github::checksum_from_sums(&text, file_name).map(Checksum::Sha256)
}

fn jar_in_archive(archive: &Path, prefix: &str, version_id: &str) -> Result<String> {
    let file = fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    (0..zip.len())
        .find_map(|index| {
            let entry = zip.by_index(index).ok()?;
            let name = Path::new(entry.name().ok()?.as_ref())
                .file_name()?
                .to_string_lossy()
                .to_string();
            matches_local_jar(&name, prefix, version_id).then_some(name)
        })
        .ok_or_else(|| {
            AppError::new(format!(
                "Aucun jar pour Minecraft {version_id} dans {}",
                archive.display()
            ))
        })
}

fn extract_archive_entry(archive: &Path, file_name: &str, destination: &Path) -> Result<()> {
    let file = fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for index in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name() else {
            continue;
        };
        let matches = Path::new(name.as_ref())
            .file_name()
            .map(|name| name.to_string_lossy() == file_name)
            .unwrap_or(false);
        if !matches {
            continue;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        if destination.exists() {
            let _ = fs::remove_file(destination);
        }
        let mut output = fs::File::create(destination)?;
        std::io::copy(&mut entry, &mut output)?;
        return Ok(());
    }
    Err(AppError::new(format!(
        "Jar {file_name} absent de {}",
        archive.display()
    )))
}

fn validate_local_jar(path: &Path, expected_id: &str, file_name: &str) -> Result<()> {
    let declared = graphics::read_jar_mods(path)
        .into_iter()
        .any(|module| module.id.eq_ignore_ascii_case(expected_id));
    if declared {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    Err(AppError::new(format!(
        "{file_name} ne déclare pas le mod {expected_id}"
    )))
}

/// Télécharge le jar du mod local depuis la dernière release GitHub qui le fournit
/// (asset jar direct, sinon jar extrait de l'archive zip de la release).
async fn github_local_jar(
    state: &crate::AppState,
    module: &LocalMod,
    prefix: &str,
    version_id: &str,
    cache_dir: &Path,
    app: &AppHandle,
) -> Result<PathBuf> {
    let releases = github::releases(&state.client, &module.repo, 10).await?;
    if releases.is_empty() {
        return Err(AppError::new(format!(
            "Aucune release GitHub publiée pour {}",
            module.repo
        )));
    }
    let mut ordered: Vec<&github::Release> =
        releases.iter().filter(|item| !item.prerelease).collect();
    ordered.extend(releases.iter().filter(|item| item.prerelease));
    let label = format!("Téléchargement de {} (GitHub)", module.name);
    for release in ordered {
        if let Some(asset) = release
            .assets
            .iter()
            .find(|asset| matches_local_jar(&asset.name, prefix, version_id))
        {
            let destination = cache_dir.join(&asset.name);
            let checksum = release_checksum(state, release, &asset.name).await;
            download_file_with_checksum(
                &state.client,
                &asset.url,
                &destination,
                checksum.as_ref(),
                Some(app),
                "perf",
                &label,
            )
            .await?;
            validate_local_jar(&destination, &module.id, &asset.name)?;
            return Ok(destination);
        }
        if let Some(asset) = release.assets.iter().find(|asset| {
            let name = asset.name.to_ascii_lowercase();
            name.starts_with(prefix) && name.ends_with(".zip")
        }) {
            let archive = state
                .store
                .root()
                .join("cache")
                .join("github")
                .join(asset.name.replace(['/', '\\'], "_"));
            let checksum = release_checksum(state, release, &asset.name).await;
            download_file_with_checksum(
                &state.client,
                &asset.url,
                &archive,
                checksum.as_ref(),
                Some(app),
                "perf",
                &label,
            )
            .await?;
            let jar_name = jar_in_archive(&archive, prefix, version_id)?;
            let destination = cache_dir.join(&jar_name);
            extract_archive_entry(&archive, &jar_name, &destination)?;
            validate_local_jar(&destination, &module.id, &jar_name)?;
            return Ok(destination);
        }
    }
    Err(AppError::new(format!(
        "Aucune release de {} ne fournit de jar pour Minecraft {version_id}",
        module.repo
    )))
}

/// Jar local prêt à copier : cache `<stockage>/local-mods/<version>/` ou GitHub Releases.
async fn ensure_local_jar(
    state: &crate::AppState,
    module: &LocalMod,
    version_id: &str,
    app: &AppHandle,
) -> Result<PathBuf> {
    let prefix = local_prefix(module);
    let cache_dir = state.store.root().join("local-mods").join(version_id);
    let _ = fs::create_dir_all(&cache_dir);
    let selected = if module.repo.trim().is_empty() {
        find_local_jar(&cache_dir, &prefix, version_id).ok_or_else(|| {
            AppError::new(format!(
                "{} : déposez le jar dans {}",
                module.name,
                cache_dir.display()
            ))
        })?
    } else {
        match github_local_jar(state, module, &prefix, version_id, &cache_dir, app).await {
            Ok(path) => path,
            Err(error) => {
                tracing::warn!("{} : GitHub indisponible ({error})", module.name);
                find_local_jar(&cache_dir, &prefix, version_id).ok_or(error)?
            }
        }
    };
    cleanup_old_local_jars(&cache_dir, &prefix, version_id, &selected);
    cleanup_old_local_archives(state.store.root(), &prefix);
    Ok(selected)
}

/// Retire de `mods-disabled/` les doublons d'un mod désormais installé dans `mods/`.
fn cleanup_disabled_duplicates(game_dir: &Path) {
    let disabled = game_dir.join("mods-disabled");
    if !disabled.is_dir() {
        return;
    }
    let installed: HashSet<String> = graphics::read_mods(game_dir)
        .into_iter()
        .map(|module| module.id.to_ascii_lowercase())
        .collect();
    if installed.is_empty() {
        return;
    }
    let Ok(entries) = fs::read_dir(&disabled) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_jar = path
            .extension()
            .map(|extension| extension.eq_ignore_ascii_case("jar"))
            .unwrap_or(false);
        if !is_jar {
            continue;
        }
        if graphics::read_jar_mods(&path)
            .iter()
            .any(|module| installed.contains(&module.id.to_ascii_lowercase()))
        {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Slugs optionnels connus du manifeste (toutes offres de profils confondues).
fn optional_slugs(bundle: &Bundle) -> HashSet<String> {
    bundle
        .profiles
        .iter()
        .filter_map(|profile| flatten(bundle, &profile.key).ok())
        .flat_map(|flat| flat.optional.into_iter().map(|entry| entry.slug))
        .collect()
}

/// Ne conserve que les slugs optionnels connus, sans doublon, dans l'ordre reçu.
fn sanitize_optional(optional: &[String], known: &HashSet<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    optional
        .iter()
        .filter(|slug| known.contains(*slug) && seen.insert((*slug).clone()))
        .cloned()
        .collect()
}

fn declares_conflict(entry: &Entry, other: &str) -> bool {
    entry.conflicts.iter().any(|slug| slug == other)
}

fn conflicting(first: &Entry, second: &Entry) -> bool {
    declares_conflict(first, &second.slug) || declares_conflict(second, &first.slug)
}

/// Entrées retenues + slugs écartés pour cause de conflit déclaré.
/// Entre deux mods en conflit, on conserve celui qui **ne déclare pas** le `breaks`
/// (ex. More Culling face à Cull Fewer Leaves qui déclare `breaks: moreculling *`).
fn select_entries<'a>(
    flat: &'a Flat,
    optional: &[String],
    experimental: bool,
) -> (Vec<&'a Entry>, Vec<String>) {
    let mut candidates: Vec<&Entry> = flat.required.iter().collect();
    for entry in &flat.optional {
        if optional.iter().any(|slug| slug == &entry.slug) {
            candidates.push(entry);
        }
    }
    if experimental {
        for entry in &flat.experimental {
            candidates.push(entry);
        }
    }
    let mut kept: Vec<&Entry> = Vec::new();
    let mut dropped: Vec<String> = Vec::new();
    for entry in candidates {
        let Some(index) = kept
            .iter()
            .position(|existing| conflicting(entry, existing))
        else {
            kept.push(entry);
            continue;
        };
        let existing = kept[index];
        if declares_conflict(entry, &existing.slug) && !declares_conflict(existing, &entry.slug) {
            dropped.push(entry.slug.clone());
        } else if declares_conflict(existing, &entry.slug)
            && !declares_conflict(entry, &existing.slug)
        {
            dropped.push(existing.slug.clone());
            kept.remove(index);
            kept.push(entry);
        } else {
            dropped.push(entry.slug.clone());
        }
    }
    (kept, dropped)
}

/// Déplace vers `mods-disabled/` les jars des mods écartés pour conflit (jamais supprimés).
fn disable_conflicting_entries(game_dir: &Path, dropped: &[String]) -> Vec<String> {
    if dropped.is_empty() {
        return Vec::new();
    }
    let targets: HashSet<String> = dropped
        .iter()
        .map(|slug| slug.to_ascii_lowercase())
        .collect();
    let mut files: Vec<String> = Vec::new();
    for jar in graphics::read_mod_jars(game_dir) {
        let by_id = jar
            .mods
            .iter()
            .any(|module| targets.contains(&module.id.to_ascii_lowercase()));
        let by_name = targets
            .iter()
            .any(|slug| compact(&jar.file_name).contains(&compact(slug)));
        if (by_id || by_name) && !files.contains(&jar.file_name) {
            files.push(jar.file_name);
        }
    }
    if let Err(error) = disable_jars(game_dir, &files) {
        tracing::warn!("Déplacement des mods en conflit ignoré : {error}");
        return Vec::new();
    }
    files
}

/// Conflits inconditionnels (`breaks: "*"`) déclarés par les mods installés.
pub(crate) fn breaks_conflicts(game_dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(game_dir.join("mods")) else {
        return Vec::new();
    };
    let mut installed: Vec<(String, Vec<String>)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let is_jar = path
            .extension()
            .map(|extension| extension.eq_ignore_ascii_case("jar"))
            .unwrap_or(false);
        if !is_jar {
            continue;
        }
        let Some(value) = fabric_manifest(&path) else {
            continue;
        };
        let id = value["id"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if id.is_empty() {
            continue;
        }
        let breaks = value["breaks"]
            .as_object()
            .map(|map| {
                map.iter()
                    .filter(|(_, requirement)| requirement.as_str() == Some("*"))
                    .map(|(slug, _)| slug.to_ascii_lowercase())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        installed.push((id, breaks));
    }
    let ids: HashSet<String> = installed.iter().map(|(id, _)| id.clone()).collect();
    let mut warnings: Vec<String> = Vec::new();
    for (id, breaks) in &installed {
        for broken in breaks {
            if broken != id && ids.contains(broken) {
                warnings.push(format!("{id} est déclaré incompatible avec {broken}"));
            }
        }
    }
    warnings.sort();
    warnings.dedup();
    warnings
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
    ensure_profile_enabled(&bundle, profile)?;
    let flat = flatten(&bundle, profile)?;
    let optional = sanitize_optional(optional, &optional_slugs(&bundle));
    let (selected, conflicts) = select_entries(&flat, &optional, experimental);
    let mut report = InstallReport {
        conflicts,
        ..Default::default()
    };
    let total = selected.len() as u64;
    let overrides = selection_overrides(&selected);
    emit_progress(&app, "Installation des mods du pack", 0, total.max(1));
    let mut done = 0u64;
    for entry in selected {
        let pinned = overrides.get(&entry.slug).map(String::as_str);
        match install_entry(entry, id, &app, state, pinned).await {
            Ok(installed) => report.installed.push(installed.file_name),
            Err(error) if error.message.contains("déjà installé") => {
                report.skipped.push(entry.slug.clone())
            }
            Err(error) => report
                .failed
                .push(format!("{} — {}", entry.slug, error.message)),
        }
        done += 1;
        emit_progress(&app, "Installation des mods du pack", done, total.max(1));
    }

    let game_dir = state.store.game_dir(id);
    let mods_dir = game_dir.join("mods");
    let local_total = bundle.local.len() as u64;
    emit_progress(&app, "Jars locaux (GitHub Releases)", 0, local_total.max(1));
    let mut local_done = 0u64;
    for module in &bundle.local {
        match ensure_local_jar(state, module, &instance.version_id, &app).await {
            Ok(path) => copy_local(module, &path, &mods_dir, &mut report),
            Err(error) => {
                tracing::warn!("Jar local {} indisponible : {error}", module.name);
                report.local_missing.push(module.name.clone());
            }
        }
        local_done += 1;
        emit_progress(
            &app,
            "Jars locaux (GitHub Releases)",
            local_done,
            local_total.max(1),
        );
    }
    cleanup_disabled_duplicates(&game_dir);
    report.disabled = disable_conflicting_entries(&game_dir, &report.conflicts);
    for file in quarantine_incompatible(&game_dir, profile) {
        if !report.disabled.contains(&file) {
            report.disabled.push(file);
        }
    }
    report.warnings = breaks_conflicts(&game_dir);

    Ok(report)
}

/// `true` si la version déclarée par le jar correspond à celle du manifeste
/// (`0.2.0+beta.7.228+1.21.11` correspond à `0.2.0+beta.7.228`).
fn version_matches(installed: &str, declared: &str) -> bool {
    let declared = declared.trim();
    if declared.is_empty() {
        return true;
    }
    let installed = installed.trim();
    installed.eq_ignore_ascii_case(declared) || installed.starts_with(declared)
}

/// Mods dont la version est imposée par le pack (id de mod → version Modrinth).
pub(crate) fn pinned_mods(instance: &Instance) -> HashMap<String, String> {
    let mut pinned = HashMap::new();
    let Ok(bundle) = bundle() else {
        return pinned;
    };
    let Some(profile) = instance.perf_profile.as_deref() else {
        return pinned;
    };
    let Ok(flat) = flatten(&bundle, profile) else {
        return pinned;
    };
    let optional = sanitize_optional(&instance.perf_optional, &optional_slugs(&bundle));
    let (selected, _) = select_entries(&flat, &optional, instance.perf_experimental);
    let overrides = selection_overrides(&selected);
    for entry in &selected {
        if let Some(version_id) = overrides.get(&entry.slug) {
            if !entry.mod_id.is_empty() {
                pinned.insert(entry.mod_id.to_ascii_lowercase(), version_id.clone());
            }
            pinned.insert(entry.slug.to_ascii_lowercase(), version_id.clone());
        }
    }
    pinned
}

/// Index des mods déclarés dans `mods/` : id → (fichier, version).
fn jar_mod_ids(game_dir: &Path) -> HashMap<String, Vec<(String, String)>> {
    let mut index: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for jar in graphics::read_mod_jars(game_dir) {
        for module in &jar.mods {
            index
                .entry(module.id.to_ascii_lowercase())
                .or_default()
                .push((jar.file_name.clone(), module.version.clone()));
        }
    }
    for list in index.values_mut() {
        list.sort();
        list.dedup();
    }
    index
}

async fn upgrade_loader(
    state: &crate::AppState,
    instance: &Instance,
    required: &[u64],
) -> Result<String> {
    let versions =
        crate::versions::loader_versions(state, Loader::Fabric, &instance.version_id).await?;
    let picked = versions
        .iter()
        .find(|item| item.stable && version_at_least(&item.version, required))
        .or_else(|| versions.iter().find(|item| item.stable))
        .or_else(|| {
            versions
                .iter()
                .find(|item| version_at_least(&item.version, required))
        })
        .or_else(|| versions.first())
        .ok_or_else(|| {
            AppError::new(format!(
                "Aucune version Fabric disponible pour Minecraft {}",
                instance.version_id
            ))
        })?;
    Ok(picked.version.clone())
}

/// Remet une instance XalPackPerf dans un état jouable immédiatement : versions
/// imposées par le pack réinstallées, jars en double écartés, Fabric Loader et
/// Java relevés au minimum exigé par le manifeste et les mods installés.
pub(crate) async fn finalize_pack(
    state: &crate::AppState,
    app: &AppHandle,
    instance_id: &str,
    profile: &str,
    optional: &[String],
    experimental: bool,
) -> Result<PackRequirements> {
    let instance = state.store.instance(instance_id)?;
    let bundle = bundle()?;
    if !supports(&bundle, &instance) {
        return Ok(PackRequirements::default());
    }
    let flat = flatten(&bundle, profile)?;
    let optional = sanitize_optional(optional, &optional_slugs(&bundle));
    let (selected, _) = select_entries(&flat, &optional, experimental);
    let overrides = selection_overrides(&selected);
    let game_dir = state.store.game_dir(instance_id);
    let instance_dir = state.store.instance_dir(instance_id);
    let mut requirements = PackRequirements::default();
    let mut fresh_files: HashSet<String> = HashSet::new();
    let metas = crate::content_meta::entries(&instance_dir, "mods");
    let index = jar_mod_ids(&game_dir);
    let pinned_file = |version_id: &str| {
        metas
            .iter()
            .find(|(file, meta)| {
                meta.version_id == version_id
                    && crate::content_meta::exists(&instance_dir, "mods", file)
            })
            .map(|(file, _)| file.clone())
    };

    // 1. Versions imposées (pins) et versions déclarées par le manifeste.
    for entry in &selected {
        let mod_id = entry.mod_id.to_ascii_lowercase();
        match overrides.get(&entry.slug).map(String::as_str) {
            Some(version_id) => {
                if let Some(file) = pinned_file(version_id) {
                    fresh_files.insert(file);
                    continue;
                }
                match install_entry(entry, instance_id, app, state, Some(version_id)).await {
                    Ok(installed) => {
                        fresh_files.insert(installed.file_name);
                        requirements.repaired.push(entry.name.clone());
                    }
                    Err(error) if error.message.contains("déjà installé") => {
                        if let Some(file) = pinned_file(version_id) {
                            fresh_files.insert(file);
                        }
                    }
                    Err(error) => requirements
                        .warnings
                        .push(format!("{} : {}", entry.name, error.message)),
                }
            }
            None => {
                let mismatch: Vec<String> = index
                    .get(&mod_id)
                    .into_iter()
                    .flatten()
                    .filter(|(_, version)| !version_matches(version, &entry.version))
                    .map(|(file, _)| file.clone())
                    .collect();
                if mismatch.is_empty() {
                    for (file, _) in index.get(&mod_id).into_iter().flatten() {
                        fresh_files.insert(file.clone());
                    }
                    continue;
                }
                for file in &mismatch {
                    crate::content_meta::remove(&instance_dir, "mods", file);
                }
                if let Err(error) = disable_jars(&game_dir, &mismatch) {
                    tracing::warn!("Retrait des versions obsolètes ignoré : {error}");
                }
                match install_entry(entry, instance_id, app, state, None).await {
                    Ok(installed) => {
                        fresh_files.insert(installed.file_name);
                        requirements.repaired.push(entry.name.clone());
                    }
                    Err(error) if error.message.contains("déjà installé") => {}
                    Err(error) => requirements
                        .warnings
                        .push(format!("{} : {}", entry.name, error.message)),
                }
            }
        }
    }

    dedupe_pack_jars(&game_dir, &selected, &fresh_files, &mut requirements);
    apply_requirements(
        state,
        instance,
        &bundle,
        &selected,
        &game_dir,
        &mut requirements,
    )
    .await?;
    Ok(requirements)
}

/// Un seul jar par mod du pack : les doublons partent dans `mods-disabled/`.
fn dedupe_pack_jars(
    game_dir: &Path,
    selected: &[&Entry],
    fresh_files: &HashSet<String>,
    requirements: &mut PackRequirements,
) {
    let index = jar_mod_ids(game_dir);
    let mut extras: Vec<String> = Vec::new();
    for entry in selected {
        let Some(jars) = index.get(&entry.mod_id.to_ascii_lowercase()) else {
            continue;
        };
        let names: Vec<String> = jars.iter().map(|(file, _)| file.clone()).collect();
        if names.len() <= 1 {
            continue;
        }
        let version_of = |wanted: &str| {
            jars.iter()
                .find(|(file, _)| file == wanted)
                .map(|(_, version)| version.as_str())
                .unwrap_or("")
        };
        let keep = names
            .iter()
            .find(|file| fresh_files.contains(*file))
            .or_else(|| {
                names
                    .iter()
                    .find(|file| version_matches(version_of(file), &entry.version))
            })
            .unwrap_or(&names[0])
            .clone();
        for file in names {
            if file != keep && !extras.contains(&file) {
                extras.push(file);
            }
        }
    }
    if extras.is_empty() {
        return;
    }
    match disable_jars(game_dir, &extras) {
        Ok(()) => requirements.deduplicated = extras,
        Err(error) => {
            tracing::warn!("Dédoublonnage des mods ignoré : {error}");
            requirements
                .warnings
                .push(format!("Doublons non déplacés : {error}"));
        }
    }
}

/// Relève Fabric Loader et Java au minimum exigé par le manifeste et les jars.
async fn apply_requirements(
    state: &crate::AppState,
    instance: Instance,
    bundle: &Bundle,
    selected: &[&Entry],
    game_dir: &Path,
    requirements: &mut PackRequirements,
) -> Result<()> {
    let (jar_loader, jar_java) = jar_requirements(game_dir);
    let required_loader = max_parts(
        bundle.min_loader.as_deref().and_then(version_parts_opt),
        jar_loader,
    );
    let default_java = crate::modules::default_java_major(&instance.version_id);
    let manifest_java = selected
        .iter()
        .filter_map(|entry| entry.min_java)
        .max()
        .map(u64::from)
        .unwrap_or(0);
    let required_java = default_java.max(jar_java.unwrap_or(0)).max(manifest_java);
    let mut instance = instance;
    requirements.loader_before = instance.loader_version.clone();
    requirements.loader_required = required_loader.as_ref().map(|parts| format_parts(parts));
    requirements.java_before = Some(instance.java_major.unwrap_or(default_java as u32));
    requirements.java_required = Some(required_java as u32);
    if instance.loader == Loader::Fabric {
        if let Some(required) = &required_loader {
            let current = instance.loader_version.clone().unwrap_or_default();
            if current.is_empty() || !version_at_least(&current, required) {
                match upgrade_loader(state, &instance, required).await {
                    Ok(version) => instance.loader_version = Some(version),
                    Err(error) => requirements
                        .warnings
                        .push(format!("Fabric Loader non mis à jour : {}", error.message)),
                }
            }
        }
    }
    if u64::from(instance.java_major.unwrap_or(default_java as u32)) < required_java {
        if instance.java_path.is_some() {
            requirements.warnings.push(format!(
                "Java personnalisé trop ancien : Java {required_java} requis par les mods installés."
            ));
        } else {
            instance.java_major = Some(required_java as u32);
        }
    }
    requirements.loader_after = instance.loader_version.clone();
    requirements.java_after = Some(instance.java_major.unwrap_or(default_java as u32));
    let mut instances = state.store.instances()?;
    if let Some(stored) = instances.iter_mut().find(|item| item.id == instance.id) {
        stored.loader_version = instance.loader_version.clone();
        stored.java_major = instance.java_major;
        state.store.save_instances(&instances)?;
    }
    Ok(())
}


/// Fichiers de `mods/` contenant au moins un mod écarté.
#[cfg(test)]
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

/// IDs jamais chargés sur un profil Vulkan (indépendamment du scan de jars).
fn profile_blocked_ids(bundle: &Bundle, profile: &str) -> HashSet<String> {
    let mut blocked: HashSet<String> = ["voxy", "distanthorizons"]
        .iter()
        .map(|id| id.to_string())
        .collect();
    if profile_native_vulkan(bundle, profile) {
        blocked.insert("iris".to_string());
    }
    blocked
}

/// IDs fournis par le pack (manifeste du profil + jars locaux Xaltar) : jamais mis en quarantaine.
fn profile_pack_ids(bundle: &Bundle, profile: &str) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Ok(flat) = flatten(bundle, profile) {
        for entry in flat
            .required
            .iter()
            .chain(flat.optional.iter())
            .chain(flat.experimental.iter())
        {
            let id = if entry.mod_id.is_empty() {
                &entry.slug
            } else {
                &entry.mod_id
            };
            ids.insert(id.to_ascii_lowercase());
            ids.insert(entry.slug.to_ascii_lowercase());
        }
    }
    for module in &bundle.local {
        ids.insert(module.id.to_ascii_lowercase());
    }
    ids.insert("xallib".to_string());
    ids
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuarantineEntry {
    file: String,
    mod_id: String,
    reason: String,
    evidence: Vec<String>,
}

fn write_quarantine_manifest(game_dir: &Path, entries: &[QuarantineEntry]) {
    if entries.is_empty() {
        return;
    }
    let disabled_dir = game_dir.join("mods-disabled");
    if fs::create_dir_all(&disabled_dir).is_err() {
        return;
    }
    let path = disabled_dir.join("xal-quarantine.json");
    let mut existing: Vec<QuarantineEntry> = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    for entry in entries {
        existing.retain(|item| item.file != entry.file);
        existing.push(entry.clone());
    }
    if let Ok(json) = serde_json::to_vec_pretty(&existing) {
        let _ = fs::write(path, json);
    }
}

/// Scan réel des jars du dossier `mods/` avec le statut ajusté au profil :
/// bloqués, exceptions du pack, avertissements ou incompatibles.
pub(crate) fn scan_mods_for_profile(game_dir: &Path, profile: &str) -> Vec<ModScanResult> {
    let Ok(bundle) = bundle() else {
        return Vec::new();
    };
    let blocked = profile_blocked_ids(&bundle, profile);
    let pack = profile_pack_ids(&bundle, profile);
    mod_scan::scan_mods(game_dir)
        .into_iter()
        .map(|scan| {
            let id = scan.mod_id.to_ascii_lowercase();
            if blocked.contains(&id) {
                scan.to_result("blocked".to_string(), format!("Bloqué sur le profil {profile}"))
            } else if pack.contains(&id) && scan.verdict != "compatible" {
                scan.to_result(
                    "exception".to_string(),
                    "Mod du pack XalPackPerf (autorisé)".to_string(),
                )
            } else {
                scan.to_result(scan.verdict.clone(), scan.reason.clone())
            }
        })
        .collect()
}

/// Quarantaine par preuves : seuls les mods bloqués pour le profil ou détectés
/// incompatibles par le scan (hors mods du pack) partent dans `mods-disabled/`,
/// avec fermeture sur les dépendances obligatoires. Réversible, jamais supprimé.
fn quarantine_incompatible(game_dir: &Path, profile: &str) -> Vec<String> {
    let Ok(bundle) = bundle() else {
        return Vec::new();
    };
    let scans = mod_scan::scan_mods(game_dir);
    if scans.is_empty() {
        return Vec::new();
    }
    let blocked = profile_blocked_ids(&bundle, profile);
    let pack = profile_pack_ids(&bundle, profile);
    let mut moved_ids: HashSet<String> = HashSet::new();
    let mut reasons: HashMap<String, QuarantineEntry> = HashMap::new();
    for scan in &scans {
        let id = scan.mod_id.to_ascii_lowercase();
        if blocked.contains(&id) {
            moved_ids.insert(id.clone());
            reasons.insert(
                id,
                QuarantineEntry {
                    file: scan.file_name.clone(),
                    mod_id: scan.mod_id.clone(),
                    reason: format!("Bloqué sur le profil {profile}"),
                    evidence: scan.evidence.clone(),
                },
            );
        } else if !pack.contains(&id) && scan.verdict == "incompatible" {
            moved_ids.insert(id.clone());
            reasons.insert(
                id,
                QuarantineEntry {
                    file: scan.file_name.clone(),
                    mod_id: scan.mod_id.clone(),
                    reason: scan.reason.clone(),
                    evidence: scan.evidence.clone(),
                },
            );
        }
    }
    if moved_ids.is_empty() {
        return Vec::new();
    }
    loop {
        let mut changed = false;
        for scan in &scans {
            let id = scan.mod_id.to_ascii_lowercase();
            if moved_ids.contains(&id) {
                continue;
            }
            if let Some(dep) = scan.depends.iter().find(|dep| moved_ids.contains(*dep)) {
                moved_ids.insert(id.clone());
                reasons.insert(
                    id,
                    QuarantineEntry {
                        file: scan.file_name.clone(),
                        mod_id: scan.mod_id.clone(),
                        reason: format!("Dépend de {dep}, écarté aussi"),
                        evidence: Vec::new(),
                    },
                );
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let files: Vec<String> = scans
        .iter()
        .filter(|scan| moved_ids.contains(&scan.mod_id.to_ascii_lowercase()))
        .map(|scan| scan.file_name.clone())
        .collect();
    let entries: Vec<QuarantineEntry> = reasons.into_values().collect();
    match disable_jars(game_dir, &files) {
        Ok(()) => {
            write_quarantine_manifest(game_dir, &entries);
            for entry in &entries {
                tracing::info!(
                    "XalPackPerf ({profile}) : {} écarté — {} ({})",
                    entry.file,
                    entry.reason,
                    entry.evidence.join("; ")
                );
            }
            files
        }
        Err(error) => {
            tracing::warn!("Quarantaine des mods ignorée : {error}");
            Vec::new()
        }
    }
}

/// Remet dans `mods/` les jars de `mods-disabled/` compatibles avec le profil
/// (scan non incompatible ou mod du pack, hors bloqués) dont les dépendances
/// obligatoires sont présentes ou restaurées ensemble.
fn restore_compatible(game_dir: &Path, profile: &str) -> Vec<String> {
    let Ok(bundle) = bundle() else {
        return Vec::new();
    };
    let blocked = profile_blocked_ids(&bundle, profile);
    let pack = profile_pack_ids(&bundle, profile);
    let disabled_dir = game_dir.join("mods-disabled");
    let mods_dir = game_dir.join("mods");
    let Ok(entries) = fs::read_dir(&disabled_dir) else {
        return Vec::new();
    };
    let mut candidates: Vec<(String, mod_scan::ScannedJar)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.to_ascii_lowercase().ends_with(".jar") {
                return None;
            }
            let scan = mod_scan::scan_jar_at(&entry.path(), name.clone())?;
            let id = scan.mod_id.to_ascii_lowercase();
            if blocked.contains(&id) {
                return None;
            }
            let allowed = pack.contains(&id) || scan.verdict != "incompatible";
            allowed.then_some((name, scan))
        })
        .collect();
    candidates.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    let mut available: HashSet<String> = mod_scan::scan_mods(game_dir)
        .into_iter()
        .map(|scan| scan.mod_id.to_ascii_lowercase())
        .collect();
    loop {
        let candidate_ids: HashSet<String> = candidates
            .iter()
            .map(|(_, scan)| scan.mod_id.to_ascii_lowercase())
            .collect();
        let fabric_api_present = available.contains("fabric-api")
            || candidate_ids.contains("fabric-api");
        let mut changed = false;
        candidates.retain(|(_, scan)| {
            let present = scan.depends.iter().all(|dep| {
                available.contains(dep)
                    || candidate_ids.contains(dep)
                    || (fabric_api_present && dep.starts_with("fabric-"))
            });
            if !present {
                changed = true;
            }
            present
        });
        if !changed {
            break;
        }
    }
    let mut restored = Vec::new();
    let _ = fs::create_dir_all(&mods_dir);
    for (name, scan) in candidates {
        let source = disabled_dir.join(&name);
        let destination = mods_dir.join(&name);
        if destination.exists() {
            continue;
        }
        let moved = fs::rename(&source, &destination).is_ok()
            || (fs::copy(&source, &destination).is_ok() && fs::remove_file(&source).is_ok());
        if moved {
            available.insert(scan.mod_id.to_ascii_lowercase());
            restored.push(name);
        }
    }
    if !restored.is_empty() {
        let manifest = disabled_dir.join("xal-quarantine.json");
        if let Ok(raw) = fs::read_to_string(&manifest) {
            if let Ok(mut entries) = serde_json::from_str::<Vec<QuarantineEntry>>(&raw) {
                entries.retain(|entry| !restored.contains(&entry.file));
                if let Ok(json) = serde_json::to_vec_pretty(&entries) {
                    let _ = fs::write(&manifest, json);
                }
            }
        }
    }
    restored
}

#[tauri::command]
pub fn scan_perf_mods(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ModScanResult>> {
    let instance = state.store.instance(&id)?;
    let profile = instance.perf_profile.as_deref().unwrap_or("vulkan");
    let game_dir = state.store.game_dir(&id);
    Ok(scan_mods_for_profile(&game_dir, profile))
}

#[tauri::command]
pub fn restore_compatible_mods(
    id: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<String>> {
    let instance = state.store.instance(&id)?;
    let profile = instance.perf_profile.as_deref().unwrap_or("vulkan");
    let game_dir = state.store.game_dir(&id);
    let restored = restore_compatible(&game_dir, profile);
    if !restored.is_empty() {
        tracing::info!(
            "XalPackPerf ({profile}) : mods restaurés : {}",
            restored.join(", ")
        );
    }
    Ok(restored)
}

/// Applique la quarantaine par preuves du profil PerfPack avant lancement.
pub(crate) fn enforce_perf_compatibility(instance: &Instance, game_dir: &Path) -> Vec<String> {
    let Some(profile) = instance.perf_profile.as_deref() else {
        return Vec::new();
    };
    let moved = quarantine_incompatible(game_dir, profile);
    if !moved.is_empty() {
        tracing::info!(
            "XalPackPerf ({profile}) : mods déplacés dans mods-disabled : {}",
            moved.join(", ")
        );
    }
    moved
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
    let mut report =
        install_profile(&id, &profile, &optional, experimental, app.clone(), &state).await?;
    report.requirements =
        Some(finalize_pack(&state, &app, &id, &profile, &optional, experimental).await?);
    Ok(report)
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
    ensure_profile_enabled(&bundle, &profile)?;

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
    let (_, known_excluded) =
        graphics::partition_mods(&target.version_id, &graphics::read_mods(&game_dir), true);
    let keys = vec![profile.clone()];
    let excluded = filter_excluded(known_excluded, &pack_mod_ids(&bundle, &keys));
    let mut disabled_files = quarantine_incompatible(&game_dir, &profile);
    emit_progress(&app, "Mise à l'écart des mods incompatibles", 1, 1);

    let report = install_profile(
        &target.id,
        &profile,
        &optional,
        experimental,
        app.clone(),
        &state,
    )
    .await?;

    emit_progress(&app, "Application des réglages", 0, 1);
    let mut instance = target;
    let selected_optional = sanitize_optional(&optional, &optional_slugs(&bundle));
    instance.modules.performance = true;
    instance.graphics_mode = GraphicsMode::Vulkan;
    instance.perf_profile = Some(profile.clone());
    instance.perf_optional = selected_optional;
    instance.perf_experimental = experimental;
    let mut instances = state.store.instances()?;
    if let Some(existing) = instances.iter_mut().find(|item| item.id == instance.id) {
        *existing = instance.clone();
        state.store.save_instances(&instances)?;
    }
    emit_progress(&app, "Application des réglages", 1, 1);
    let requirements = finalize_pack(
        &state,
        &app,
        &instance.id,
        &instance
            .perf_profile
            .clone()
            .unwrap_or_else(|| profile.clone()),
        &instance.perf_optional.clone(),
        experimental,
    )
    .await?;
    let instance = state.store.instance(&instance.id)?;

    for file in &report.disabled {
        if !disabled_files.contains(file) {
            disabled_files.push(file.clone());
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
        disabled_files,
        conflicts: report.conflicts,
        warnings: report.warnings,
        backup: backup_name,
        requirements: Some(requirements),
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
    ensure_profile_enabled(&bundle, &profile)?;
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
        graphics_mode: GraphicsMode::Vulkan,
    };
    let mut instance = crate::instances::create_instance_in_store(input, &state.store)?;
    emit_progress(&app, "Création de l'instance", 1, 1);

    let report = install_profile(
        &instance.id,
        &profile,
        &optional,
        experimental,
        app.clone(),
        &state,
    )
    .await?;

    emit_progress(&app, "Application des réglages", 0, 1);
    instance.modules.performance = true;
    instance.perf_profile = Some(profile.clone());
    instance.perf_optional = sanitize_optional(&optional, &optional_slugs(&bundle));
    instance.perf_experimental = experimental;
    instance.graphics_mode = GraphicsMode::Vulkan;
    let mut instances = state.store.instances()?;
    if let Some(existing) = instances.iter_mut().find(|item| item.id == instance.id) {
        *existing = instance.clone();
        state.store.save_instances(&instances)?;
    }
    emit_progress(&app, "Application des réglages", 1, 1);
    let requirements = finalize_pack(
        &state,
        &app,
        &instance.id,
        &instance
            .perf_profile
            .clone()
            .unwrap_or_else(|| profile.clone()),
        &instance.perf_optional.clone(),
        experimental,
    )
    .await?;
    let instance = state.store.instance(&instance.id)?;

    Ok(ConvertReport {
        instance,
        installed: report.installed,
        skipped: report.skipped,
        failed: report.failed,
        local_copied: report.local_copied,
        local_missing: report.local_missing,
        excluded: Vec::new(),
        disabled_files: report.disabled,
        conflicts: report.conflicts,
        warnings: report.warnings,
        backup: None,
        requirements: Some(requirements),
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
        breaks_conflicts, bundle, check_requirements, cleanup_disabled_duplicates,
        cleanup_old_local_archives, cleanup_old_local_jars,
        dedupe_pack_jars, disable_conflicting_entries, disable_jars, ensure_profile_enabled,
        excluded_jar_files,
        filter_excluded, find_local_jar, flatten, is_installed, jar_requirements, local_dir,
        matches_local_jar, pack_mod_ids, pinned_mods, profile_native_vulkan, quarantine_incompatible,
        restore_compatible, requirement_bound, sanitize_optional, scan_mods_for_profile,
        select_entries, selection_overrides, version_at_least,
        version_matches,
        version_parts, Entry, PackRequirements,
    };

    fn test_instance(
        loader_version: &str,
        java_major: Option<u32>,
        optional: &[&str],
    ) -> crate::models::Instance {
        serde_json::from_value(serde_json::json!({
            "id": "i",
            "name": "n",
            "versionId": "1.21.11",
            "loader": "fabric",
            "loaderVersion": loader_version,
            "color": "#fff",
            "memoryMin": 512,
            "memoryMax": 4096,
            "resolutionWidth": 1280,
            "resolutionHeight": 720,
            "fullscreen": false,
            "closeOnLaunch": false,
            "createdAt": "2026-01-01T00:00:00Z",
            "javaMajor": java_major,
            "perfProfile": "vulkan",
            "perfOptional": optional,
        }))
        .unwrap()
    }

    fn write_mod_jar(path: &std::path::Path, body: &str) {
        use std::io::Write;
        let writer = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(writer);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    /// Jar synthétique avec une classe dont le pool de constantes contient `utf8`.
    fn write_mod_jar_with_class(
        path: &std::path::Path,
        body: &str,
        class_path: &str,
        utf8: &str,
    ) {
        use std::io::Write;
        let writer = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(writer);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
        let mut class = vec![0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65];
        class.extend_from_slice(&3u16.to_be_bytes());
        class.push(1);
        class.extend_from_slice(&(utf8.len() as u16).to_be_bytes());
        class.extend_from_slice(utf8.as_bytes());
        class.push(7);
        class.extend_from_slice(&1u16.to_be_bytes());
        zip.start_file(class_path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&class).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn manifest_parses_and_profiles_resolve() {
        let bundle = bundle().unwrap();
        assert!(bundle.minecraft.iter().any(|version| version == "1.21.11"));
        let flat = flatten(&bundle, "vulkan").unwrap();
        assert!(flat.required.iter().any(|entry| entry.slug == "sodium"));
        assert!(flat
            .experimental
            .iter()
            .any(|entry| entry.slug == "c2me-fabric"));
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
    fn manifest_uses_modernfix_mvus_and_pins_sodium_0812() {
        let bundle = bundle().unwrap();
        let flat = flatten(&bundle, "vulkan").unwrap();
        let modernfix = flat
            .required
            .iter()
            .find(|entry| entry.slug == "modernfix-mvus")
            .expect("ModernFix-mVUS doit être requis");
        assert!(!modernfix.is_curseforge());
        assert_eq!(modernfix.mod_id, "modernfix");
        assert_eq!(modernfix.version_id.as_deref(), Some("QrRIY2rV"));
        let sodium = flat
            .required
            .iter()
            .find(|entry| entry.slug == "sodium")
            .expect("Sodium doit être requis");
        assert_eq!(sodium.version_id.as_deref(), Some("NFkjnzWE"));
        assert_eq!(sodium.version, "0.8.12+mc1.21.11");
        let extra = flat
            .required
            .iter()
            .find(|entry| entry.slug == "sodium-extra")
            .expect("Sodium Extra doit être requis");
        assert_eq!(extra.version_id.as_deref(), Some("zmsIDdn6"));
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
            version_id: None,
            pins: std::collections::HashMap::new(),
            min_java: None,
            conflicts: Vec::new(),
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
    fn matches_mods_whose_id_uses_separators() {
        // Le jar déclare `cull-fewer-leaves`, le slug est `cull-fewer-leaves`.
        let entry = Entry {
            slug: "cull-fewer-leaves".into(),
            mod_id: "cull-fewer-leaves".into(),
            name: "Cull Fewer Leaves".into(),
            version: String::new(),
            note: String::new(),
            provider: "modrinth".into(),
            version_id: None,
            pins: std::collections::HashMap::new(),
            min_java: None,
            conflicts: Vec::new(),
        };
        let empty = std::collections::HashSet::new();
        assert!(is_installed(
            &entry,
            &empty,
            &["cull-fewer-leaves-1.1.2+1.21.11-fabric.jar".to_string()]
        ));
        // Ancien manifeste (`cullfewerleaves`) : le repli par nom de fichier doit encore matcher.
        let legacy = Entry {
            mod_id: "cullfewerleaves".into(),
            ..entry.clone()
        };
        assert!(is_installed(
            &legacy,
            &empty,
            &["cull-fewer-leaves-1.1.2+1.21.11-fabric.jar".to_string()]
        ));
    }

    #[test]
    fn manifest_mod_ids_are_lowercase_and_unambiguous() {
        let bundle = bundle().unwrap();
        let cull = flatten(&bundle, "vulkan")
            .unwrap()
            .optional
            .into_iter()
            .find(|entry| entry.slug == "cull-fewer-leaves")
            .expect("Cull Fewer Leaves doit être optionnel");
        assert_eq!(cull.mod_id, "cull-fewer-leaves");
        for entry in bundle.local {
            assert!(
                !entry.repo.trim().is_empty(),
                "{} doit avoir un dépôt GitHub",
                entry.name
            );
        }
    }

    #[test]
    fn matches_local_jar_names_for_the_game_version() {
        assert!(matches_local_jar(
            "xalvulkan-0.11.1+1.21.11.jar",
            "xalvulkan",
            "1.21.11"
        ));
        assert!(!matches_local_jar(
            "xalvulkan-0.11.1+1.21.11-sources.jar",
            "xalvulkan",
            "1.21.11"
        ));
        assert!(!matches_local_jar(
            "xalvulkan-0.11.1+26.1.jar",
            "xalvulkan",
            "1.21.11"
        ));
        assert!(matches_local_jar(
            "xalvulkan-0.11.1+26.1.jar",
            "xalvulkan",
            "26.1.1"
        ));
        assert!(!matches_local_jar(
            "xalvulkan-0.11.1+26.2.jar",
            "xalvulkan",
            "26.1"
        ));
    }

    #[test]
    fn finds_newest_local_jar_and_ignores_other_versions() {
        let directory = tempfile::tempdir().unwrap();
        for name in [
            "xalvulkan-0.9.0+1.21.11.jar",
            "xalvulkan-0.11.1+1.21.11.jar",
            "xalvulkan-0.10.0+1.21.11.jar",
            "xalvulkan-0.12.0+1.21.11-sources.jar",
            "xalvulkan-0.12.0+1.21.11-dev.jar",
            "xalvulkan-0.12.0+26.1.jar",
            "xaloptimizer-0.3.0+1.21.11.jar",
        ] {
            std::fs::write(directory.path().join(name), b"jar").unwrap();
        }
        let found = find_local_jar(directory.path(), "xalvulkan", "1.21.11")
            .expect("un jar XalVulkan 1.21.11 doit être trouvé");
        assert_eq!(
            found.file_name().unwrap().to_string_lossy(),
            "xalvulkan-0.11.1+1.21.11.jar"
        );
    }

    #[test]
    fn removes_disabled_duplicates_already_installed() {
        use std::io::Write;
        let directory = tempfile::tempdir().unwrap();
        let game_dir = directory.path().join("game");
        let mods_dir = game_dir.join("mods");
        let disabled_dir = game_dir.join("mods-disabled");
        std::fs::create_dir_all(&mods_dir).unwrap();
        std::fs::create_dir_all(&disabled_dir).unwrap();
        let write_jar = |path: &std::path::Path, id: &str| {
            let writer = std::fs::File::create(path).unwrap();
            let mut zip = zip::ZipWriter::new(writer);
            zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                format!(r#"{{"schemaVersion":1,"id":"{id}","version":"1.0"}}"#).as_bytes(),
            )
            .unwrap();
            zip.finish().unwrap();
        };
        write_jar(&mods_dir.join("sodium-fabric-0.8.15.jar"), "sodium");
        write_jar(&disabled_dir.join("sodium-fabric-0.8.15.jar"), "sodium");
        write_jar(&disabled_dir.join("voxy-0.4.0.jar"), "voxy");

        cleanup_disabled_duplicates(&game_dir);
        assert!(!disabled_dir.join("sodium-fabric-0.8.15.jar").exists());
        assert!(disabled_dir.join("voxy-0.4.0.jar").exists());
    }

    #[test]
    fn local_dir_points_at_the_version_folder() {
        let path = local_dir(std::path::Path::new("C:/root"), "1.21.11");
        assert!(path.ends_with("local-mods\\1.21.11") || path.ends_with("local-mods/1.21.11"));
    }

    #[test]
    fn cleanup_old_local_jars_keeps_selected_and_other_targets() {
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path().join("local-mods").join("1.21.11");
        std::fs::create_dir_all(&cache).unwrap();
        for name in [
            "xalvulkan-0.19.68+1.21.11.jar",
            "xalvulkan-0.19.70+1.21.11.jar",
            "xalvulkan-0.19.71+1.21.11.jar",
            "xalvulkan-0.19.72+1.21.11.jar",
            "xalvulkan-0.19.72+26.1.jar",
            "xaloptimizer-0.3.4+1.21.11.jar",
            "notes.txt",
        ] {
            std::fs::write(cache.join(name), b"jar").unwrap();
        }
        let keep = cache.join("xalvulkan-0.19.72+1.21.11.jar");
        cleanup_old_local_jars(&cache, "xalvulkan", "1.21.11", &keep);
        for removed in [
            "xalvulkan-0.19.68+1.21.11.jar",
            "xalvulkan-0.19.70+1.21.11.jar",
            "xalvulkan-0.19.71+1.21.11.jar",
        ] {
            assert!(!cache.join(removed).exists(), "{removed} doit etre supprime");
        }
        for kept in [
            "xalvulkan-0.19.72+1.21.11.jar",
            "xalvulkan-0.19.72+26.1.jar",
            "xaloptimizer-0.3.4+1.21.11.jar",
            "notes.txt",
        ] {
            assert!(cache.join(kept).is_file(), "{kept} doit etre conserve");
        }

        let github = directory.path().join("cache").join("github");
        std::fs::create_dir_all(&github).unwrap();
        std::fs::write(github.join("xalvulkan-v0.19.71.zip"), b"zip").unwrap();
        std::fs::write(github.join("xaloptimizer-v0.3.4.zip"), b"zip").unwrap();
        cleanup_old_local_archives(directory.path(), "xalvulkan");
        assert!(!github.join("xalvulkan-v0.19.71.zip").exists());
        assert!(github.join("xaloptimizer-v0.3.4.zip").is_file());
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
        assert!(game_dir
            .join("mods-disabled")
            .join("voxy-0.4.0.jar")
            .is_file());
        assert!(lithium.is_file());
    }

    #[test]
    fn manifest_declares_cull_fewer_leaves_conflict() {
        let bundle = bundle().unwrap();
        let flat = flatten(&bundle, "vulkan").unwrap();
        let cull = flat
            .optional
            .iter()
            .find(|entry| entry.slug == "cull-fewer-leaves")
            .expect("Cull Fewer Leaves doit être optionnel");
        assert_eq!(cull.conflicts, vec!["moreculling".to_string()]);
    }

    #[test]
    fn selects_moreculling_over_cull_fewer_leaves() {
        let bundle = bundle().unwrap();
        let flat = flatten(&bundle, "vulkan").unwrap();
        let both = vec!["cull-fewer-leaves".to_string(), "moreculling".to_string()];
        let (kept, dropped) = select_entries(&flat, &both, false);
        let slugs: Vec<&str> = kept.iter().map(|entry| entry.slug.as_str()).collect();
        assert!(slugs.contains(&"moreculling"));
        assert!(!slugs.contains(&"cull-fewer-leaves"));
        assert_eq!(dropped, vec!["cull-fewer-leaves".to_string()]);

        // Un seul des deux sélectionné : conservé tel quel.
        let only_cull = vec!["cull-fewer-leaves".to_string()];
        let (kept, dropped) = select_entries(&flat, &only_cull, false);
        assert!(kept.iter().any(|entry| entry.slug == "cull-fewer-leaves"));
        assert!(dropped.is_empty());
    }

    #[test]
    fn sanitizes_unknown_or_duplicate_optional_slugs() {
        let known: std::collections::HashSet<String> =
            ["moreculling".to_string(), "debugify".to_string()]
                .into_iter()
                .collect();
        let selected = sanitize_optional(
            &[
                "moreculling".to_string(),
                "inconnu".to_string(),
                "moreculling".to_string(),
                "debugify".to_string(),
            ],
            &known,
        );
        assert_eq!(
            selected,
            vec!["moreculling".to_string(), "debugify".to_string()]
        );
    }

    #[test]
    fn conflicting_installed_jar_is_moved_to_mods_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let game_dir = directory.path().join("game");
        let mods_dir = game_dir.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        write_mod_jar(
            &mods_dir.join("cull-fewer-leaves-1.1.2+1.21.11-fabric.jar"),
            r#"{"schemaVersion":1,"id":"cull-fewer-leaves","version":"1.1.2"}"#,
        );
        write_mod_jar(
            &mods_dir.join("moreculling-fabric-1.21.11-1.6.2.jar"),
            r#"{"schemaVersion":1,"id":"moreculling","version":"1.6.2"}"#,
        );

        let moved = disable_conflicting_entries(&game_dir, &["cull-fewer-leaves".to_string()]);
        assert_eq!(
            moved,
            vec!["cull-fewer-leaves-1.1.2+1.21.11-fabric.jar".to_string()]
        );
        assert!(!mods_dir
            .join("cull-fewer-leaves-1.1.2+1.21.11-fabric.jar")
            .exists());
        assert!(game_dir
            .join("mods-disabled")
            .join("cull-fewer-leaves-1.1.2+1.21.11-fabric.jar")
            .is_file());
        assert!(mods_dir
            .join("moreculling-fabric-1.21.11-1.6.2.jar")
            .is_file());
    }

    #[test]
    fn reports_only_wildcard_breaks_between_installed_mods() {
        let directory = tempfile::tempdir().unwrap();
        let game_dir = directory.path().join("game");
        let mods_dir = game_dir.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        write_mod_jar(
            &mods_dir.join("cull-fewer-leaves-1.1.2+1.21.11-fabric.jar"),
            r#"{"schemaVersion":1,"id":"cull-fewer-leaves","version":"1.1.2","breaks":{"moreculling":"*"}}"#,
        );
        write_mod_jar(
            &mods_dir.join("moreculling-fabric-1.21.11-1.6.2.jar"),
            r#"{"schemaVersion":1,"id":"moreculling","version":"1.6.2","breaks":{"sodium":"<=0.6.6"}}"#,
        );
        write_mod_jar(
            &mods_dir.join("sodium-fabric-0.8.15.jar"),
            r#"{"schemaVersion":1,"id":"sodium","version":"0.8.15"}"#,
        );

        let warnings = breaks_conflicts(&game_dir);
        assert_eq!(
            warnings,
            vec!["cull-fewer-leaves est déclaré incompatible avec moreculling".to_string()]
        );
    }

    #[test]
    fn sodium_is_pinned_for_every_selection() {
        let bundle = bundle().unwrap();
        let flat = flatten(&bundle, "vulkan").unwrap();
        let voxy = flat
            .optional
            .iter()
            .find(|entry| entry.slug == "voxy")
            .expect("Voxy doit être optionnel");
        assert_eq!(voxy.version_id.as_deref(), Some("H3w2nVdU"));

        for selection in [vec!["moreculling".to_string()], vec!["voxy".to_string()]] {
            let (selected, _) = select_entries(&flat, &selection, false);
            let overrides = selection_overrides(&selected);
            assert_eq!(
                overrides.get("sodium").map(String::as_str),
                Some("NFkjnzWE")
            );
            assert_eq!(
                overrides.get("sodium-extra").map(String::as_str),
                Some("zmsIDdn6")
            );
        }
    }

    #[test]
    fn instances_without_perf_selection_use_defaults() {
        let raw = r##"{"id":"i","name":"n","versionId":"1.21.11","loader":"fabric","color":"#fff","memoryMin":512,"memoryMax":4096,"resolutionWidth":1280,"resolutionHeight":720,"fullscreen":false,"closeOnLaunch":false,"createdAt":"2026-01-01T00:00:00Z","perfProfile":"vulkan"}"##;
        let instance: crate::models::Instance = serde_json::from_str(raw).unwrap();
        assert!(instance.perf_optional.is_empty());
        assert!(!instance.perf_experimental);
        assert_eq!(instance.perf_profile.as_deref(), Some("vulkan"));
    }

    #[test]
    fn manifest_declares_minimum_loader_and_java() {
        let bundle = bundle().unwrap();
        assert_eq!(bundle.min_loader.as_deref(), Some("0.20.1"));
        let flat = flatten(&bundle, "vulkan").unwrap();
        let c2me = flat
            .experimental
            .iter()
            .find(|entry| entry.slug == "c2me-fabric")
            .expect("C2ME doit être expérimental");
        assert_eq!(c2me.min_java, Some(25));
    }

    #[test]
    fn compares_versions_and_requirements() {
        assert!(version_at_least("0.20.1", &version_parts("0.20.0")));
        assert!(!version_at_least("0.19.3", &version_parts("0.20.1")));
        assert!(version_at_least("0.20.0", &version_parts("0.20")));
        assert_eq!(
            requirement_bound(&serde_json::json!(">=0.20.0")),
            Some(vec![0, 20, 0])
        );
        assert_eq!(
            requirement_bound(&serde_json::json!([">=21", "<25"])),
            Some(vec![21])
        );
        assert_eq!(requirement_bound(&serde_json::json!("*")), None);
        assert!(version_matches(
            "0.2.0+beta.7.228+1.21.11",
            "0.2.0+beta.7.228"
        ));
        assert!(!version_matches("0.8.14+mc1.21.11", "0.8.15+mc1.21.11"));
    }

    #[test]
    fn reads_requirements_from_installed_jars() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        write_mod_jar(
            &mods.join("xalvulkan-0.11.1+1.21.11.jar"),
            r#"{"schemaVersion":1,"id":"xalvulkan","version":"0.11.1+1.21.11","depends":{"fabricloader":">=0.20.0","java":">=21"}}"#,
        );
        write_mod_jar(
            &mods.join("c2me-0.4.0-alpha.0.28+1.21.11.jar"),
            r#"{"schemaVersion":1,"id":"c2me","version":"0.4.0-alpha.0.28+1.21.11","depends":{"fabricloader":">=0.19.5","java":">=25"}}"#,
        );
        let (loader, java) = jar_requirements(directory.path());
        assert_eq!(loader, Some(vec![0, 20, 0]));
        assert_eq!(java, Some(25));
    }

    #[test]
    fn check_requirements_rejects_outdated_loader_and_java() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        write_mod_jar(
            &mods.join("xalvulkan-0.11.1+1.21.11.jar"),
            r#"{"schemaVersion":1,"id":"xalvulkan","version":"0.11.1+1.21.11","depends":{"fabricloader":">=0.20.0","java":">=25"}}"#,
        );
        let old = test_instance("0.19.3", Some(21), &[]);
        assert!(check_requirements(&old, directory.path(), 21).is_err());
        let fixed = test_instance("0.20.1", Some(25), &[]);
        assert!(check_requirements(&fixed, directory.path(), 25).is_ok());
    }

    #[test]
    fn pins_sodium_and_sodium_extra_for_all_perf_instances() {
        for optional in [&[][..], &["voxy"][..]] {
            let instance = test_instance("0.20.1", None, optional);
            let pinned = pinned_mods(&instance);
            assert_eq!(pinned.get("sodium").map(String::as_str), Some("NFkjnzWE"));
            assert_eq!(
                pinned.get("sodium-extra").map(String::as_str),
                Some("zmsIDdn6")
            );
        }
    }

    #[test]
    fn duplicate_pack_jars_are_moved_to_mods_disabled() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        write_mod_jar(
            &mods.join("sodium-fabric-0.8.12+mc1.21.11.jar"),
            r#"{"schemaVersion":1,"id":"sodium","version":"0.8.12+mc1.21.11"}"#,
        );
        write_mod_jar(
            &mods.join("sodium-fabric-0.8.14+mc1.21.11.jar"),
            r#"{"schemaVersion":1,"id":"sodium","version":"0.8.14+mc1.21.11"}"#,
        );
        let bundle = bundle().unwrap();
        let flat = flatten(&bundle, "vulkan").unwrap();
        let sodium = flat
            .required
            .iter()
            .find(|entry| entry.slug == "sodium")
            .unwrap();
        let fresh: std::collections::HashSet<String> =
            ["sodium-fabric-0.8.12+mc1.21.11.jar".to_string()]
                .into_iter()
                .collect();
        let mut requirements = PackRequirements::default();
        dedupe_pack_jars(directory.path(), &[sodium], &fresh, &mut requirements);
        assert_eq!(
            requirements.deduplicated,
            vec!["sodium-fabric-0.8.14+mc1.21.11.jar".to_string()]
        );
        assert!(mods.join("sodium-fabric-0.8.12+mc1.21.11.jar").is_file());
        assert!(!mods.join("sodium-fabric-0.8.14+mc1.21.11.jar").exists());
        assert!(directory
            .path()
            .join("mods-disabled")
            .join("sodium-fabric-0.8.14+mc1.21.11.jar")
            .is_file());
    }

    #[test]
    fn native_vulkan_profile_and_shaders_profile_is_disabled() {
        let bundle = bundle().unwrap();
        assert!(profile_native_vulkan(&bundle, "vulkan"));
        assert!(!profile_native_vulkan(&bundle, "vulkan-shaders"));
        assert!(ensure_profile_enabled(&bundle, "vulkan").is_ok());
        assert!(ensure_profile_enabled(&bundle, "vulkan-shaders").is_err());
    }

    #[test]
    fn quarantine_scans_gl_usage_and_keeps_compatible_mods() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        write_mod_jar_with_class(
            &mods.join("sodium-fabric-0.8.12.jar"),
            r#"{"schemaVersion":1,"id":"sodium","version":"0.8.12+mc1.21.11"}"#,
            "net/caffeinemc/Renderer.class",
            "com/mojang/blaze3d/opengl/GlDevice",
        );
        write_mod_jar_with_class(
            &mods.join("xalvulkan-0.19.67+1.21.11.jar"),
            r#"{"schemaVersion":1,"id":"xalvulkan","version":"0.19.67+1.21.11"}"#,
            "org/xaltar/xalvulkan/GlHook.class",
            "org/lwjgl/opengl/GL11",
        );
        write_mod_jar(
            &mods.join("iris-1.10.8.jar"),
            r#"{"schemaVersion":1,"id":"iris","version":"1.10.8+mc1.21.11"}"#,
        );
        write_mod_jar(
            &mods.join("voxy-0.2.16.jar"),
            r#"{"schemaVersion":1,"id":"voxy","version":"0.2.16-beta"}"#,
        );
        write_mod_jar(
            &mods.join("voicechat-2.6.27.jar"),
            r#"{"schemaVersion":1,"id":"voicechat","version":"2.6.27"}"#,
        );
        write_mod_jar_with_class(
            &mods.join("single-gl-1.0.jar"),
            r#"{"schemaVersion":1,"id":"single-gl","version":"1.0.0"}"#,
            "pkg/Tool.class",
            "org/lwjgl/opengl/GL11",
        );
        write_mod_jar_with_class(
            &mods.join("resourcify-like-1.0.jar"),
            r#"{"schemaVersion":1,"id":"resourcify-like","version":"1.0.0"}"#,
            "pkg/Renderer.class",
            "com/mojang/blaze3d/opengl/GlTexture",
        );
        write_mod_jar_with_class(
            &mods.join("malilib-like-1.0.jar"),
            r#"{"schemaVersion":1,"id":"malilib-like","version":"1.0.0"}"#,
            "pkg/RenderUtils.class",
            "com/mojang/blaze3d/opengl/GlDevice",
        );
        write_mod_jar(
            &mods.join("litematica-like-1.0.jar"),
            r#"{"schemaVersion":1,"id":"litematica-like","version":"1.0.0","depends":{"malilib-like":"*"}}"#,
        );
        let moved = quarantine_incompatible(directory.path(), "vulkan");
        assert_eq!(moved.len(), 5);
        for kept in [
            "sodium-fabric-0.8.12.jar",
            "xalvulkan-0.19.67+1.21.11.jar",
            "voicechat-2.6.27.jar",
            "single-gl-1.0.jar",
        ] {
            assert!(mods.join(kept).is_file(), "{kept} doit rester chargé");
        }
        let disabled = directory.path().join("mods-disabled");
        for moved_file in [
            "iris-1.10.8.jar",
            "voxy-0.2.16.jar",
            "resourcify-like-1.0.jar",
            "malilib-like-1.0.jar",
            "litematica-like-1.0.jar",
        ] {
            assert!(!mods.join(moved_file).exists());
            assert!(disabled.join(moved_file).is_file());
        }
        assert!(disabled.join("xal-quarantine.json").is_file());
        let scans = scan_mods_for_profile(directory.path(), "vulkan");
        assert_eq!(
            scans.iter().find(|scan| scan.mod_id == "single-gl").unwrap().verdict,
            "warning"
        );
        assert_eq!(
            scans.iter().find(|scan| scan.mod_id == "voicechat").unwrap().verdict,
            "compatible"
        );
    }

    #[test]
    fn restore_brings_back_compatible_disabled_mods_only() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path().join("mods");
        let disabled = directory.path().join("mods-disabled");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(&disabled).unwrap();
        write_mod_jar(
            &mods.join("fabric-api-0.141.7.jar"),
            r#"{"schemaVersion":1,"id":"fabric-api","version":"0.141.7"}"#,
        );
        write_mod_jar(
            &mods.join("sodium-fabric-0.8.12.jar"),
            r#"{"schemaVersion":1,"id":"sodium","version":"0.8.12+mc1.21.11"}"#,
        );
        write_mod_jar(
            &disabled.join("voicechat-2.6.27.jar"),
            r#"{"schemaVersion":1,"id":"voicechat","version":"2.6.27","depends":{"fabric-api":"*"}}"#,
        );
        write_mod_jar(
            &disabled.join("krypton-0.2.10.jar"),
            r#"{"schemaVersion":1,"id":"krypton","version":"0.2.10"}"#,
        );
        write_mod_jar(
            &disabled.join("voxy-0.2.16.jar"),
            r#"{"schemaVersion":1,"id":"voxy","version":"0.2.16-beta"}"#,
        );
        write_mod_jar_with_class(
            &disabled.join("malilib-like-1.0.jar"),
            r#"{"schemaVersion":1,"id":"malilib-like","version":"1.0.0"}"#,
            "pkg/RenderUtils.class",
            "com/mojang/blaze3d/opengl/GlDevice",
        );
        write_mod_jar(
            &disabled.join("litematica-like-1.0.jar"),
            r#"{"schemaVersion":1,"id":"litematica-like","version":"1.0.0","depends":{"malilib-like":"*"}}"#,
        );
        let mut restored = restore_compatible(directory.path(), "vulkan");
        restored.sort();
        assert_eq!(
            restored,
            vec![
                "krypton-0.2.10.jar".to_string(),
                "voicechat-2.6.27.jar".to_string()
            ]
        );
        assert!(mods.join("krypton-0.2.10.jar").is_file());
        assert!(mods.join("voicechat-2.6.27.jar").is_file());
        for still in ["voxy-0.2.16.jar", "malilib-like-1.0.jar", "litematica-like-1.0.jar"] {
            assert!(disabled.join(still).is_file());
            assert!(!mods.join(still).exists());
        }
    }
}
