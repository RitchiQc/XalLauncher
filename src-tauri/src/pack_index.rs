use crate::error::{AppError, Result};
use crate::models::{ProgressEvent, ProjectCategory, ProjectHit};
use crate::providers::{curseforge, horizon, modrinth};
use crate::store::Store;
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub(crate) const MAX_PACK_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_INDEX_BYTES: u64 = 8 * 1024 * 1024;
const CACHE_TTL_SECONDS: u64 = 30 * 86_400;
const MAX_PACKS_PER_CALL: usize = 48;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedMod {
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// Manifeste d'un modpack analysé par un fournisseur.
pub struct PackScan {
    pub version_id: String,
    pub project_ids: Vec<String>,
    pub file_names: Vec<String>,
    pub blocked_mods: Vec<BlockedMod>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackInstallReport {
    pub instance: crate::models::Instance,
    pub skipped: Vec<BlockedMod>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackContents {
    pub provider: String,
    pub project_id: String,
    #[serde(default)]
    pub version_id: String,
    #[serde(default)]
    pub project_ids: Vec<String>,
    #[serde(default)]
    pub file_names: Vec<String>,
    #[serde(default)]
    pub unavailable: Option<String>,
    /// `restricted`, `quota`, `too_large` ou `error`.
    #[serde(default)]
    pub unavailable_kind: Option<String>,
    #[serde(default)]
    pub blocked_mods: Vec<BlockedMod>,
    pub resolved_at: String,
}

fn classify_unavailable(message: &str) -> &'static str {
    let lower = message.to_lowercase();
    if lower.contains("interdit") || lower.contains("restreinte") || lower.contains("distribution")
    {
        "restricted"
    } else if lower.contains("limite de requêtes") || lower.contains("429") {
        "quota"
    } else if lower.contains("trop volumineuse") {
        "too_large"
    } else {
        "error"
    }
}

fn cache_dir(store: &Store) -> PathBuf {
    store.root().join("cache").join("pack-contents")
}

pub(crate) fn work_dir(store: &Store) -> PathBuf {
    cache_dir(store).join("work")
}

fn safe_token(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
        })
        .take(64)
        .collect()
}

fn cache_file(store: &Store, provider: &str, project_id: &str) -> PathBuf {
    cache_dir(store).join(format!(
        "{}-{}.json",
        safe_token(provider),
        safe_token(project_id)
    ))
}

pub(crate) fn read_cached(store: &Store, provider: &str, project_id: &str) -> Option<PackContents> {
    let path = cache_file(store, provider, project_id);
    let fresh = std::fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|elapsed| elapsed.as_secs() < CACHE_TTL_SECONDS);
    if !fresh {
        return None;
    }
    let contents: PackContents = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    (contents.project_id == project_id && !contents.version_id.is_empty()).then_some(contents)
}

pub(crate) fn write_cached(store: &Store, contents: &PackContents) -> Result<()> {
    let path = cache_file(store, &contents.provider, &contents.project_id);
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("Dossier de cache invalide"))?;
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut temp, &serde_json::to_vec(contents)?)?;
    temp.persist(&path).map_err(|error| {
        AppError::new(format!("Écriture du cache des modpacks : {}", error.error))
    })?;
    Ok(())
}

async fn scan(state: &crate::AppState, provider: &str, project_id: &str) -> PackContents {
    let work = work_dir(&state.store);
    let _ = std::fs::create_dir_all(&work);
    let outcome = match provider {
        "curseforge" => {
            curseforge::pack::modpack_project_ids(&state.client, project_id, &work).await
        }
        "horizon" => horizon::modpack_project_ids(state, project_id, &work).await,
        _ => modrinth::modpack_project_ids(&state.client, project_id, &work).await,
    };
    let resolved_at = chrono::Utc::now().to_rfc3339();
    match outcome {
        Ok(manifest) => {
            let contents = PackContents {
                provider: provider.to_string(),
                project_id: project_id.to_string(),
                version_id: manifest.version_id,
                project_ids: manifest.project_ids,
                file_names: manifest.file_names,
                unavailable: None,
                unavailable_kind: None,
                blocked_mods: manifest.blocked_mods,
                resolved_at,
            };
            if let Err(error) = write_cached(&state.store, &contents) {
                tracing::warn!("Cache des modpacks : {error}");
            }
            contents
        }
        Err(error) => {
            let message = error.to_string();
            PackContents {
                provider: provider.to_string(),
                project_id: project_id.to_string(),
                version_id: String::new(),
                project_ids: Vec::new(),
                file_names: Vec::new(),
                unavailable_kind: Some(classify_unavailable(&message).to_string()),
                unavailable: Some(message),
                blocked_mods: Vec::new(),
                resolved_at,
            }
        }
    }
}

fn ensure_provider(provider: &str) -> Result<String> {
    let normalized = provider.trim().to_ascii_lowercase();
    if matches!(normalized.as_str(), "modrinth" | "curseforge" | "horizon") {
        Ok(normalized)
    } else {
        Err(AppError::new("Fournisseur de modpacks inconnu"))
    }
}

#[tauri::command]
pub async fn modpack_contents(
    provider: String,
    project_ids: Vec<String>,
    app: AppHandle,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PackContents>> {
    let provider = ensure_provider(&provider)?;
    let mut seen = HashSet::new();
    let targets: Vec<String> = project_ids
        .into_iter()
        .filter(|id| !id.trim().is_empty() && seen.insert(id.clone()))
        .take(MAX_PACKS_PER_CALL)
        .collect();
    let mut results = Vec::new();
    let mut pending = Vec::new();
    for id in targets {
        match read_cached(&state.store, &provider, &id) {
            Some(contents) => results.push(contents),
            None => pending.push(id),
        }
    }
    let total = pending.len() as u64;
    if total > 0 {
        let concurrency = state
            .store
            .settings()
            .map(|settings| settings.download_concurrency)
            .unwrap_or(4)
            .clamp(1, 4);
        let completed = Arc::new(AtomicU64::new(0));
        let state_ref: &crate::AppState = &state;
        let provider_ref: &str = &provider;
        let scanned: Vec<PackContents> = stream::iter(pending)
            .map(|id| {
                let app = &app;
                let completed = Arc::clone(&completed);
                async move {
                    let contents = scan(state_ref, provider_ref, &id).await;
                    let done = completed.fetch_add(1, Ordering::SeqCst) + 1;
                    let _ = app.emit(
                        "download-progress",
                        ProgressEvent {
                            operation: "pack-scan",
                            label: "Analyse des modpacks",
                            current: done,
                            total,
                        },
                    );
                    contents
                }
            })
            .buffer_unordered(concurrency)
            .collect()
            .await;
        results.extend(scanned);
    }
    Ok(results)
}

/// Renvoie tout le cache disque encore frais pour un fournisseur, en une passe.
/// Permet au frontend de réafficher instantanément les modpacks déjà analysés
/// (même après un redémarrage complet) sans relancer d'analyse.
#[tauri::command]
pub async fn list_pack_contents(
    provider: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<PackContents>> {
    let provider = ensure_provider(&provider)?;
    let dir = cache_dir(&state.store);
    let prefix = format!("{}-", safe_token(&provider));
    let mut results = Vec::new();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(results),
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Some(project_id) = rest.strip_suffix(".json") else {
            continue;
        };
        if let Some(contents) = read_cached(&state.store, &provider, project_id) {
            results.push(contents);
        }
    }
    Ok(results)
}

#[tauri::command]
pub async fn provider_projects(
    provider: String,
    ids: Vec<String>,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ProjectHit>> {
    let provider = ensure_provider(&provider)?;
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    match provider.as_str() {
        "curseforge" => curseforge::projects_by_ids(&state.client, &ids).await,
        "horizon" => horizon::projects_by_ids(&state, &ids).await,
        _ => modrinth::projects_by_ids(&state.client, &ids).await,
    }
}

#[tauri::command]
pub async fn list_categories(
    provider: String,
    project_type: String,
    state: tauri::State<'_, crate::AppState>,
) -> Result<Vec<ProjectCategory>> {
    let provider = ensure_provider(&provider)?;
    match provider.as_str() {
        "curseforge" => curseforge::list_categories(&state.client, &project_type).await,
        "horizon" => horizon::list_categories(&state, &project_type).await,
        _ => modrinth::list_categories(&state.client, &project_type).await,
    }
}

#[cfg(test)]
mod tests {
    use super::{cache_file, read_cached, write_cached, PackContents};
    use crate::store::Store;

    fn sample() -> PackContents {
        PackContents {
            provider: "modrinth".into(),
            project_id: "pack".into(),
            version_id: "v1".into(),
            project_ids: vec!["aaaa".into(), "bbbb".into()],
            file_names: Vec::new(),
            unavailable: None,
            unavailable_kind: None,
            blocked_mods: Vec::new(),
            resolved_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn caches_and_reads_pack_contents() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        write_cached(&store, &sample()).unwrap();
        let cached = read_cached(&store, "modrinth", "pack").unwrap();
        assert_eq!(
            cached.project_ids,
            vec!["aaaa".to_string(), "bbbb".to_string()]
        );
        assert_eq!(cached.version_id, "v1");
    }

    #[test]
    fn ignores_cache_of_another_provider() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        write_cached(&store, &sample()).unwrap();
        assert!(read_cached(&store, "curseforge", "pack").is_none());
        assert!(read_cached(&store, "modrinth", "other").is_none());
        assert!(cache_file(&store, "modrinth", "pack").exists());
    }

    #[test]
    fn sanitizes_cache_file_names() {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::temporary(directory.path());
        let path = cache_file(&store, "../evil", "a/b\\c");
        assert_eq!(path.file_name().unwrap().to_string_lossy(), "evil-abc.json");
    }
}
