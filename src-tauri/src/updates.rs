use crate::content_meta::{self, ContentMetadata};
use crate::error::{AppError, Result};
use crate::http::ensure_success;
use crate::models::Loader;
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use tauri::AppHandle;

const FOLDERS: [&str; 3] = ["mods", "resourcepacks", "shaderpacks"];
/// Garde-fou très large : les sections dépassent rarement quelques centaines de
/// fichiers et le contrôle est fait en lots, donc plus de plafond à 48.
const MAX_FILES: usize = 2000;
const HASH_BATCH: usize = 500;
const PROJECT_BATCH: usize = 100;
const CF_CONCURRENCY: usize = 4;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentUpdate {
    pub folder: String,
    pub file_name: String,
    pub project_id: String,
    pub project_title: String,
    pub provider: String,
    pub current_version: String,
    pub latest_version: String,
    pub latest_number: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedUpdate {
    pub file_name: String,
    pub reason: String,
    pub message: Option<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckReport {
    pub updates: Vec<ContentUpdate>,
    pub skipped: Vec<SkippedUpdate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRequest {
    pub file_name: String,
    pub project_id: String,
    pub provider: String,
    pub version_id: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFailure {
    pub project_id: String,
    pub file_name: String,
    pub message: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub updated: Vec<String>,
    pub failed: Vec<UpdateFailure>,
}

struct Candidate {
    folder: String,
    file_name: String,
    metadata: ContentMetadata,
}

/// Dossiers à contrôler pour une section donnée. `None` conserve le
/// comportement global du dialogue « Mises à jour ».
fn folders_for_kind(kind: Option<&str>) -> Vec<&'static str> {
    match kind {
        Some("mod") => vec!["mods"],
        Some("resourcepack") => vec!["resourcepacks"],
        Some("shader") => vec!["shaderpacks"],
        _ => FOLDERS.to_vec(),
    }
}

/// Fichiers actifs d'un dossier : les `.disabled` sont volontairement ignorés
/// (mettre à jour un contenu désactivé créerait un doublon actif) et seules les
/// extensions réellement distribuées sont retenues.
fn files_in_folder(directory: &Path, extension: &str) -> Vec<String> {
    let Ok(items) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for item in items.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.ends_with(".disabled") || !name.ends_with(extension) {
            continue;
        }
        if item.file_type().map(|kind| kind.is_dir()).unwrap_or(true) {
            continue;
        }
        files.push(name);
    }
    files.sort();
    files
}

fn target_loaders(loader: Loader, folder: &str) -> Vec<&'static str> {
    if folder == "mods" {
        vec![crate::providers::modrinth::loader_name(loader)]
    } else {
        vec!["minecraft"]
    }
}

fn tracked(metadata: &ContentMetadata) -> bool {
    matches!(
        metadata.provider.as_deref(),
        Some("modrinth") | Some("curseforge")
    ) && !metadata.project_id.trim().is_empty()
        && !metadata.version_id.trim().is_empty()
}

fn skip(file_name: &str, reason: &str, message: Option<String>) -> SkippedUpdate {
    SkippedUpdate {
        file_name: file_name.to_string(),
        reason: reason.to_string(),
        message,
    }
}

fn update_from(
    candidate: &Candidate,
    provider: &str,
    project_id: String,
    latest_version: String,
    latest_number: String,
) -> ContentUpdate {
    ContentUpdate {
        folder: candidate.folder.clone(),
        file_name: candidate.file_name.clone(),
        project_id,
        project_title: candidate.metadata.project_title.clone(),
        provider: provider.to_string(),
        current_version: candidate.metadata.version_id.clone(),
        latest_version,
        latest_number,
        icon_url: candidate.metadata.icon_url.clone(),
    }
}

#[tauri::command]
pub async fn check_content_updates(
    instance_id: String,
    kind: Option<String>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<UpdateCheckReport> {
    let instance = state.store.instance(&instance_id)?;
    if instance.loader == Loader::Horizon {
        return Ok(UpdateCheckReport::default());
    }
    let instance_dir = state.store.instance_dir(&instance_id);
    let folders = folders_for_kind(kind.as_deref());
    let mut report = UpdateCheckReport::default();

    // Métadonnées orphelines : le fichier n'existe plus, on nettoie.
    for folder in &folders {
        for (file_name, _) in content_meta::entries(&instance_dir, folder) {
            if !content_meta::exists(&instance_dir, folder, &file_name) {
                content_meta::remove(&instance_dir, folder, &file_name);
            }
        }
    }

    let mut files: Vec<(String, String)> = Vec::new();
    for folder in &folders {
        let directory = state.store.game_dir(&instance_id).join(folder);
        let extension = if *folder == "mods" { ".jar" } else { ".zip" };
        for file_name in files_in_folder(&directory, extension) {
            files.push((folder.to_string(), file_name));
        }
    }
    if files.len() > MAX_FILES {
        files.truncate(MAX_FILES);
        report.skipped.push(SkippedUpdate {
            file_name: String::new(),
            reason: "limit".into(),
            message: Some(MAX_FILES.to_string()),
        });
    }

    // Mods ajoutés à la main ou importés sans métadonnées : on tente de les
    // identifier par empreinte SHA-1 auprès de Modrinth avant de renoncer.
    let recovered = recover_metadata(&state, &instance_id, &files).await;

    let mut candidates = Vec::new();
    for (folder, file_name) in &files {
        let key = (folder.clone(), file_name.clone());
        let metadata = recovered
            .get(&key)
            .cloned()
            .or_else(|| content_meta::read(&instance_dir, folder, file_name));
        let Some(metadata) = metadata else {
            report.skipped.push(skip(file_name, "unidentified", None));
            continue;
        };
        if !tracked(&metadata) {
            report
                .skipped
                .push(skip(file_name, "unsupportedProvider", None));
            continue;
        }
        candidates.push(Candidate {
            folder: folder.clone(),
            file_name: file_name.clone(),
            metadata,
        });
    }

    let (modrinth, curseforge): (Vec<Candidate>, Vec<Candidate>) = candidates
        .into_iter()
        .partition(|candidate| candidate.metadata.provider.as_deref() == Some("modrinth"));
    check_modrinth(&state, &instance, &instance_id, modrinth, &mut report).await;
    check_curseforge(&state, &instance_id, curseforge, &mut report).await;

    report
        .updates
        .sort_by(|left, right| left.file_name.cmp(&right.file_name));
    report
        .skipped
        .sort_by(|left, right| left.file_name.cmp(&right.file_name));
    Ok(report)
}

async fn check_modrinth(
    state: &crate::AppState,
    instance: &crate::models::Instance,
    instance_id: &str,
    candidates: Vec<Candidate>,
    report: &mut UpdateCheckReport,
) {
    let mut by_folder: HashMap<String, Vec<Candidate>> = HashMap::new();
    for candidate in candidates {
        by_folder
            .entry(candidate.folder.clone())
            .or_default()
            .push(candidate);
    }
    for (folder, group) in by_folder {
        check_modrinth_folder(state, instance, instance_id, &folder, group, report).await;
    }
}

async fn check_modrinth_folder(
    state: &crate::AppState,
    instance: &crate::models::Instance,
    instance_id: &str,
    folder: &str,
    candidates: Vec<Candidate>,
    report: &mut UpdateCheckReport,
) {
    let mut by_hash: HashMap<String, Vec<Candidate>> = HashMap::new();
    for candidate in candidates {
        let path = state
            .store
            .game_dir(instance_id)
            .join(&candidate.folder)
            .join(&candidate.file_name);
        match crate::providers::cross::hashes_for(state, &path) {
            Ok(hashes) => by_hash.entry(hashes.sha1).or_default().push(candidate),
            Err(error) => report.skipped.push(skip(
                &candidate.file_name,
                "providerError",
                Some(error.to_string()),
            )),
        }
    }
    let hashes: Vec<String> = by_hash.keys().cloned().collect();
    let loaders = target_loaders(instance.loader, folder);
    let pinned = if folder == "mods" {
        crate::perf_bundle::pinned_mods(instance)
    } else {
        HashMap::new()
    };
    for chunk in hashes.chunks(HASH_BATCH) {
        let response = state
            .client
            .post("https://api.modrinth.com/v2/version_files/update")
            .json(&json!({
                "hashes": chunk,
                "algorithm": "sha1",
                "loaders": loaders,
                "game_versions": [instance.version_id],
            }))
            .send()
            .await;
        let parsed = match response {
            Ok(response) => {
                match ensure_success(response, "Recherche des mises à jour Modrinth").await {
                    Ok(response) => response.json::<HashMap<String, Value>>().await.ok(),
                    Err(_) => None,
                }
            }
            Err(_) => None,
        };
        let Some(versions) = parsed else {
            for hash in chunk {
                if let Some(items) = by_hash.remove(hash) {
                    for candidate in items {
                        report.skipped.push(skip(
                            &candidate.file_name,
                            "providerError",
                            Some("Modrinth n’a pas répondu".into()),
                        ));
                    }
                }
            }
            continue;
        };
        for (hash, version) in versions {
            let Some(items) = by_hash.remove(&hash) else {
                continue;
            };
            let latest_id = version["id"].as_str().unwrap_or_default();
            if latest_id.is_empty() {
                for candidate in items {
                    report
                        .skipped
                        .push(skip(&candidate.file_name, "noCompatibleVersion", None));
                }
                continue;
            }
            for candidate in items {
                if latest_id == candidate.metadata.version_id {
                    continue;
                }
                if let Some(pin) = pinned_version(state, instance_id, &candidate, &pinned) {
                    report
                        .skipped
                        .push(skip(&candidate.file_name, "pinnedByPack", Some(pin)));
                    continue;
                }
                let project_id = version["project_id"]
                    .as_str()
                    .unwrap_or(&candidate.metadata.project_id)
                    .to_string();
                let latest_number = version["version_number"]
                    .as_str()
                    .unwrap_or(latest_id)
                    .to_string();
                report.updates.push(update_from(
                    &candidate,
                    "modrinth",
                    project_id,
                    latest_id.to_string(),
                    latest_number,
                ));
            }
        }
    }
    for items in by_hash.into_values() {
        for candidate in items {
            report
                .skipped
                .push(skip(&candidate.file_name, "noCompatibleVersion", None));
        }
    }
}

/// Version imposée par le pack performance pour ce fichier, s'il y en a une.
fn pinned_version(
    state: &crate::AppState,
    instance_id: &str,
    candidate: &Candidate,
    pinned: &HashMap<String, String>,
) -> Option<String> {
    if pinned.is_empty() {
        return None;
    }
    let path = state
        .store
        .game_dir(instance_id)
        .join(&candidate.folder)
        .join(&candidate.file_name);
    crate::graphics::read_jar_mods(&path)
        .into_iter()
        .find_map(|module| pinned.get(&module.id.to_ascii_lowercase()).cloned())
}

async fn check_curseforge(
    state: &crate::AppState,
    instance_id: &str,
    candidates: Vec<Candidate>,
    report: &mut UpdateCheckReport,
) {
    for chunk in candidates.chunks(CF_CONCURRENCY) {
        let pending = chunk.iter().map(|candidate| async move {
            let latest = crate::providers::curseforge::latest_compatible(
                state,
                instance_id,
                &candidate.metadata.project_id,
            )
            .await;
            (candidate, latest)
        });
        for (candidate, latest) in join_all(pending).await {
            match latest {
                Ok(Some(latest)) => {
                    if latest.id == candidate.metadata.version_id {
                        continue;
                    }
                    report.updates.push(update_from(
                        candidate,
                        "curseforge",
                        candidate.metadata.project_id.clone(),
                        latest.id,
                        latest.version_number,
                    ));
                }
                Ok(None) => {
                    report
                        .skipped
                        .push(skip(&candidate.file_name, "noCompatibleVersion", None))
                }
                Err(error) => report.skipped.push(skip(
                    &candidate.file_name,
                    "providerError",
                    Some(error.to_string()),
                )),
            }
        }
    }
}

/// Identifie les fichiers sans métadonnées exploitables en comparant leur
/// empreinte SHA-1 aux versions publiées sur Modrinth (requêtes groupées, quel
/// que soit le nombre de fichiers).
async fn recover_metadata(
    state: &crate::AppState,
    instance_id: &str,
    files: &[(String, String)],
) -> HashMap<(String, String), ContentMetadata> {
    let instance_dir = state.store.instance_dir(instance_id);
    let mut pending: Vec<(String, String, String)> = Vec::new();
    for (folder, file_name) in files {
        if content_meta::read(&instance_dir, folder, file_name)
            .as_ref()
            .map(tracked)
            .unwrap_or(false)
        {
            continue;
        }
        let path = state
            .store
            .game_dir(instance_id)
            .join(folder)
            .join(file_name);
        if let Ok(hashes) = crate::providers::cross::hashes_for(state, &path) {
            pending.push((folder.clone(), file_name.clone(), hashes.sha1));
        }
    }
    if pending.is_empty() {
        return HashMap::new();
    }

    let hashes: Vec<String> = pending.iter().map(|(_, _, hash)| hash.clone()).collect();
    let mut versions: HashMap<String, Value> = HashMap::new();
    for chunk in hashes.chunks(HASH_BATCH) {
        let response = state
            .client
            .post("https://api.modrinth.com/v2/version_files")
            .json(&json!({ "hashes": chunk, "algorithm": "sha1" }))
            .send()
            .await;
        let Ok(response) = response else { continue };
        let Ok(response) = ensure_success(response, "Identification des contenus Modrinth").await
        else {
            continue;
        };
        if let Ok(found) = response.json::<HashMap<String, Value>>().await {
            versions.extend(found);
        }
    }
    if versions.is_empty() {
        return HashMap::new();
    }

    let mut project_ids: Vec<String> = versions
        .values()
        .filter_map(|version| version["project_id"].as_str().map(str::to_string))
        .collect();
    project_ids.sort();
    project_ids.dedup();
    let mut projects: HashMap<String, Value> = HashMap::new();
    for chunk in project_ids.chunks(PROJECT_BATCH) {
        let ids = json!(chunk).to_string();
        let response = state
            .client
            .get("https://api.modrinth.com/v2/projects")
            .query(&[("ids", ids)])
            .send()
            .await;
        let Ok(response) = response else { continue };
        let Ok(response) = ensure_success(response, "Fiches des contenus Modrinth").await else {
            continue;
        };
        if let Ok(found) = response.json::<Vec<Value>>().await {
            for project in found {
                if let Some(id) = project["id"].as_str() {
                    projects.insert(id.to_string(), project);
                }
            }
        }
    }

    let mut recovered = HashMap::new();
    for (folder, file_name, hash) in pending {
        let Some(version) = versions.get(&hash) else {
            continue;
        };
        let Some(project_id) = version["project_id"].as_str() else {
            continue;
        };
        let Some(version_id) = version["id"].as_str() else {
            continue;
        };
        let project = projects.get(project_id);
        let metadata = ContentMetadata {
            project_id: project_id.to_string(),
            project_title: project
                .and_then(|value| value["title"].as_str())
                .unwrap_or(project_id)
                .to_string(),
            version_id: version_id.to_string(),
            icon_url: project
                .and_then(|value| value["icon_url"].as_str())
                .map(str::to_string),
            provider: Some("modrinth".into()),
        };
        let _ = content_meta::write(&instance_dir, &folder, &file_name, &metadata);
        recovered.insert((folder, file_name), metadata);
    }
    recovered
}

#[tauri::command]
pub async fn apply_content_updates(
    instance_id: String,
    updates: Vec<UpdateRequest>,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<UpdateReport> {
    let mut report = UpdateReport::default();
    for update in updates {
        let result = match update.provider.as_str() {
            "modrinth" => {
                crate::providers::modrinth::install_modrinth(
                    update.project_id.clone(),
                    instance_id.clone(),
                    Some(update.version_id.clone()),
                    app.clone(),
                    &state,
                )
                .await
            }
            "curseforge" => {
                crate::providers::curseforge::install_curseforge(
                    update.project_id.clone(),
                    instance_id.clone(),
                    Some(update.version_id.clone()),
                    app.clone(),
                    &state,
                )
                .await
            }
            _ => Err(AppError::coded(
                "unknownProvider",
                "Fournisseur de contenu inconnu",
            )),
        };
        match result {
            Ok(entry) => report
                .updated
                .push(entry.project_title.unwrap_or(update.file_name)),
            Err(error) => report.failed.push(UpdateFailure {
                project_id: update.project_id,
                file_name: update.file_name,
                message: error.to_string(),
            }),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::{files_in_folder, folders_for_kind, target_loaders, tracked};
    use crate::content_meta::ContentMetadata;
    use crate::models::Loader;
    use std::fs;

    fn metadata(provider: Option<&str>, project_id: &str, version_id: &str) -> ContentMetadata {
        ContentMetadata {
            project_id: project_id.into(),
            project_title: "Project".into(),
            version_id: version_id.into(),
            icon_url: None,
            provider: provider.map(str::to_string),
        }
    }

    #[test]
    fn ignores_disabled_hidden_and_directories() {
        let directory = tempfile::tempdir().unwrap();
        let mods = directory.path();
        fs::create_dir_all(mods.join("folder.jar")).unwrap();
        fs::write(mods.join("sodium.jar"), b"jar").unwrap();
        fs::write(mods.join("sodium.jar.disabled"), b"jar").unwrap();
        fs::write(mods.join(".hidden.jar"), b"jar").unwrap();
        fs::write(mods.join("readme.txt"), b"text").unwrap();

        assert_eq!(
            files_in_folder(mods, ".jar"),
            vec!["sodium.jar".to_string()]
        );
    }

    #[test]
    fn limits_the_section_to_its_own_folder() {
        assert_eq!(folders_for_kind(Some("mod")), vec!["mods"]);
        assert_eq!(
            folders_for_kind(Some("resourcepack")),
            vec!["resourcepacks"]
        );
        assert_eq!(folders_for_kind(Some("shader")), vec!["shaderpacks"]);
        assert_eq!(folders_for_kind(None).len(), 3);
    }

    #[test]
    fn uses_the_instance_loader_for_mods_and_minecraft_for_packs() {
        assert_eq!(target_loaders(Loader::Fabric, "mods"), vec!["fabric"]);
        assert_eq!(target_loaders(Loader::Neoforge, "mods"), vec!["neoforge"]);
        assert_eq!(
            target_loaders(Loader::Fabric, "resourcepacks"),
            vec!["minecraft"]
        );
        assert_eq!(
            target_loaders(Loader::Fabric, "shaderpacks"),
            vec!["minecraft"]
        );
    }

    #[test]
    fn requires_a_supported_provider_and_identifiers() {
        assert!(tracked(&metadata(Some("modrinth"), "sodium", "abc")));
        assert!(tracked(&metadata(Some("curseforge"), "394468", "123")));
        assert!(!tracked(&metadata(None, "sodium", "abc")));
        assert!(!tracked(&metadata(Some("horizon"), "sodium", "abc")));
        assert!(!tracked(&metadata(Some("modrinth"), "", "abc")));
        assert!(!tracked(&metadata(Some("modrinth"), "sodium", "")));
    }
}
